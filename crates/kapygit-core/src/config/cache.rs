//! Last status read of each repository, for the first frame after startup only; every Git write
//! reads fresh. Ported from `src/cache.ts`.

use super::write_private;
use crate::error::Result;
use crate::git::status::RepoStatus;
use crate::time::{now_iso, now_millis, parse_iso};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

const MAX_AGE_MS: i64 = 24 * 60 * 60 * 1000;

pub fn cache_path(config_file: &Path) -> PathBuf {
    PathBuf::from(format!("{}.cache.json", config_file.display()))
}

/// Snapshots for `roots` saved less than a day ago. A missing or corrupt cache is empty.
pub fn load_status_cache(config_file: &Path, roots: &[String], now: i64) -> HashMap<String, RepoStatus> {
    let mut snapshots = HashMap::new();
    let Ok(text) = std::fs::read_to_string(cache_path(config_file)) else { return snapshots };
    let Ok(data) = serde_json::from_str::<Value>(&text) else { return snapshots };
    if data.get("version") != Some(&json!(1)) {
        return snapshots;
    }
    let Some(repos) = data.get("repos").and_then(Value::as_object) else { return snapshots };
    for root in roots {
        let Some(entry) = repos.get(root) else { continue };
        let age = entry.get("savedAt").and_then(Value::as_str).and_then(parse_iso).map(|saved| now - saved);
        if !age.is_some_and(|age| (0..=MAX_AGE_MS).contains(&age)) {
            continue;
        }
        let Some(status) = entry.get("status").and_then(|value| serde_json::from_value::<RepoStatus>(value.clone()).ok()) else { continue };
        if &status.path == root {
            snapshots.insert(root.clone(), status);
        }
    }
    snapshots
}

pub fn load_status_cache_now(config_file: &Path, roots: &[String]) -> HashMap<String, RepoStatus> {
    load_status_cache(config_file, roots, now_millis())
}

pub fn save_status_cache<S: std::borrow::Borrow<RepoStatus>>(config_file: &Path, snapshots: &HashMap<String, S>, roots: &[String]) -> Result<()> {
    write_private(&cache_path(config_file), &cache_text(snapshots, roots, &now_iso()))
}

/// The text of the cache file. Written straight to text, without building a JSON tree first:
/// with many repositories the tree costs more than the writing itself.
fn cache_text<S: std::borrow::Borrow<RepoStatus>>(snapshots: &HashMap<String, S>, roots: &[String], saved_at: &str) -> String {
    let repos: Vec<(&str, &RepoStatus)> = roots.iter().filter_map(|root| snapshots.get(root).map(|status| (root.as_str(), status.borrow()))).collect();
    let file = CacheFile { version: 1, repos: CacheRepos { saved_at, repos } };
    serde_json::to_string(&file).unwrap_or_default() + "\n"
}

#[derive(serde::Serialize)]
struct CacheFile<'a> {
    version: u32,
    repos: CacheRepos<'a>,
}

/// The `repos` object of the cache file, in the order of the workspace.
struct CacheRepos<'a> {
    saved_at: &'a str,
    repos: Vec<(&'a str, &'a RepoStatus)>,
}

#[derive(serde::Serialize)]
struct CacheEntry<'a> {
    #[serde(rename = "savedAt")]
    saved_at: &'a str,
    status: &'a RepoStatus,
}

impl serde::Serialize for CacheRepos<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.repos.len()))?;
        for (root, status) in &self.repos {
            map.serialize_entry(root, &CacheEntry { saved_at: self.saved_at, status })?;
        }
        map.end()
    }
}

/// What [`CacheWriter`] is asked to do.
enum Request {
    /// Keep only `present` (in this order); add or replace `changed`.
    Update { present: Vec<String>, changed: Vec<(String, RepoStatus)> },
    /// Answer once everything sent before is written.
    Flush(mpsc::Sender<()>),
}

/// Writes the status cache on a thread of its own, so the interface never waits for the disk.
/// It keeps its own copy of the snapshots: each update carries only what changed, and updates
/// that arrive while a write runs are folded into one write of the newest state.
#[derive(Clone)]
pub struct CacheWriter {
    sender: mpsc::Sender<Request>,
    error: Arc<Mutex<Option<String>>>,
}

impl CacheWriter {
    /// `delay` stretches every write, for tests that reproduce slow disks.
    pub fn new(config_file: &Path, delay: Duration) -> CacheWriter {
        let (sender, receiver) = mpsc::channel::<Request>();
        let error = Arc::new(Mutex::new(None));
        let file = config_file.to_path_buf();
        let failed = error.clone();
        thread::Builder::new()
            .name("kapygit-cache".into())
            .spawn(move || {
                let mut order: Vec<String> = Vec::new();
                let mut kept: HashMap<String, RepoStatus> = HashMap::new();
                while let Ok(first) = receiver.recv() {
                    let mut waiting = Vec::new();
                    let mut dirty = false;
                    let mut next = Some(first);
                    while let Some(request) = next {
                        match request {
                            Request::Update { present, changed } => {
                                kept.retain(|root, _| present.contains(root));
                                kept.extend(changed);
                                order = present;
                                dirty = true;
                            }
                            Request::Flush(reply) => waiting.push(reply),
                        }
                        next = receiver.try_recv().ok();
                    }
                    if dirty {
                        thread::sleep(delay);
                        let result = save_status_cache(&file, &kept, &order);
                        *failed.lock().unwrap_or_else(|poison| poison.into_inner()) = result.err().map(|error| error.to_string());
                    }
                    for reply in waiting {
                        let _ = reply.send(());
                    }
                }
            })
            .expect("start the cache writer");
        CacheWriter { sender, error }
    }

    /// Queues a write: `present` are the repositories with a snapshot, in order; `changed` holds
    /// the snapshots that differ from the previous update.
    pub fn update(&self, present: Vec<String>, changed: Vec<(String, RepoStatus)>) {
        let _ = self.sender.send(Request::Update { present, changed });
    }

    /// Waits up to `timeout` for every queued write; false when it did not finish in time.
    pub fn flush(&self, timeout: Duration) -> bool {
        let (reply, answer) = mpsc::channel();
        self.sender.send(Request::Flush(reply)).is_ok() && answer.recv_timeout(timeout).is_ok()
    }

    /// The error of the latest write, once.
    pub fn take_error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|poison| poison.into_inner()).take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_fresh_matching_snapshots_and_ignores_stale_or_corrupt_ones() {
        let dir = std::env::temp_dir().join(format!("kapygit-cache-{}", std::process::id()));
        let file = dir.join("config.json");
        let status = RepoStatus {
            changes: Default::default(),
            path: "/r".into(),
            branch: "dev".into(),
            dirty: 0,
            operation: String::new(),
            merging: None,
            common_dir: None,
            branches: Vec::new(),
            remotes: vec!["origin".into()],
            read_at: None,
        };
        let snapshots = HashMap::from([("/r".to_string(), status.clone())]);
        save_status_cache(&file, &snapshots, &["/r".into(), "/missing".into()]).unwrap();
        assert_eq!(load_status_cache(&file, &["/r".into()], now_millis()).get("/r"), Some(&status));
        assert!(load_status_cache(&file, &["/r".into()], now_millis() + MAX_AGE_MS + 1000).is_empty());
        std::fs::write(cache_path(&file), "{broken").unwrap();
        assert!(load_status_cache(&file, &["/r".into()], now_millis()).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_cache_text_matches_the_json_tree_it_replaces() {
        let snapshots: HashMap<String, RepoStatus> =
            [("/b", "dev"), ("/a", "main"), ("/c", "release/1.0")].iter().map(|(root, branch)| (root.to_string(), snapshot(root, branch))).collect();
        let roots: Vec<String> = ["/b", "/missing", "/a", "/c"].iter().map(|root| root.to_string()).collect();
        let saved_at = "2026-12-13T00:00:00.000Z";
        let repos: serde_json::Map<String, Value> =
            roots.iter().filter_map(|root| snapshots.get(root).map(|status| (root.clone(), json!({"savedAt": saved_at, "status": status})))).collect();
        let tree = serde_json::to_string(&json!({"version": 1, "repos": repos})).unwrap() + "\n";
        assert_eq!(cache_text(&snapshots, &roots, saved_at), tree);
    }

    fn snapshot(path: &str, branch: &str) -> RepoStatus {
        RepoStatus {
            changes: Default::default(),
            path: path.into(),
            branch: branch.into(),
            dirty: 0,
            operation: String::new(),
            merging: None,
            common_dir: None,
            branches: Vec::new(),
            remotes: Vec::new(),
            read_at: None,
        }
    }

    #[test]
    fn the_writer_folds_updates_into_the_newest_state_and_flushes_it() {
        let dir = std::env::temp_dir().join(format!("kapygit-cache-writer-{}", std::process::id()));
        let file = dir.join("config.json");
        let writer = CacheWriter::new(&file, Duration::from_millis(50));
        let roots = |list: &[&str]| list.iter().map(|root| root.to_string()).collect::<Vec<_>>();
        writer.update(roots(&["/a", "/b"]), vec![("/a".into(), snapshot("/a", "one")), ("/b".into(), snapshot("/b", "dev"))]);
        // Sent while the first write sleeps: only what changed, and /b no longer has a snapshot.
        writer.update(roots(&["/a"]), vec![("/a".into(), snapshot("/a", "two"))]);
        writer.update(roots(&["/a", "/c"]), vec![("/c".into(), snapshot("/c", "main"))]);
        assert!(writer.flush(Duration::from_secs(5)));
        let saved = load_status_cache_now(&file, &roots(&["/a", "/b", "/c"]));
        assert_eq!(saved.get("/a").map(|s| s.branch.as_str()), Some("two"));
        assert_eq!(saved.get("/c").map(|s| s.branch.as_str()), Some("main"));
        assert!(!saved.contains_key("/b"));
        assert_eq!(writer.take_error(), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
