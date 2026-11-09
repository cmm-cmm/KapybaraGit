//! Last status read of each repository, for the first frame after startup only; every Git write
//! reads fresh. Ported from `src/cache.ts`.

use super::write_private;
use crate::error::Result;
use crate::git::status::RepoStatus;
use crate::time::{now_iso, now_millis, parse_iso};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    let saved_at = now_iso();
    let repos: serde_json::Map<String, Value> =
        roots.iter().filter_map(|root| snapshots.get(root).map(|status| (root.clone(), json!({"savedAt": saved_at, "status": status.borrow()})))).collect();
    write_private(&cache_path(config_file), &(serde_json::to_string(&json!({"version": 1, "repos": repos})).unwrap_or_default() + "\n"))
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
}
