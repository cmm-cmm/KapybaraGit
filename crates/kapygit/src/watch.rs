//! Watches the Git directory of every repository so the Workspace updates as soon as a commit,
//! checkout, fetch, stage or branch change happens elsewhere (another terminal, an editor).
//!
//! Only `.git` is watched, never the work tree: watching every folder of a large checkout costs
//! one OS watch per directory. Edits to tracked files are still picked up by the periodic
//! refresh. Events are gathered for [`DEBOUNCE`] and reported once per repository, with the time
//! of the latest event: a status read that started after that time already shows the change, so
//! the change does not need another read (an operation of the app itself re-reads the repository
//! as soon as it ends, before the watcher reports what it wrote).
//!
//! Lock files (`*.lock`) and reflogs (`logs/`) are ignored: every ref update renames a lock into
//! place, which already reports the ref itself.

use notify::{RecursiveMode, Watcher};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const DEBOUNCE: Duration = Duration::from_millis(150);

/// What one repository needs watched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    pub root: String,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

impl Watched {
    /// `(path, recursive)` pairs to register.
    fn targets(&self) -> Vec<(PathBuf, RecursiveMode)> {
        let mut targets = vec![(self.git_dir.clone(), RecursiveMode::NonRecursive), (self.common_dir.join("refs"), RecursiveMode::Recursive)];
        if self.common_dir != self.git_dir {
            targets.push((self.common_dir.clone(), RecursiveMode::NonRecursive));
        }
        if self.common_dir.join("reftable").is_dir() {
            targets.push((self.common_dir.join("reftable"), RecursiveMode::NonRecursive));
        }
        targets
    }
}

/// The repositories a changed `path` belongs to (linked worktrees share refs, so a ref change
/// reports every worktree of that repository).
pub fn roots_for(path: &Path, watched: &[Watched]) -> Vec<String> {
    if path.extension().is_some_and(|ext| ext == "lock") {
        return Vec::new();
    }
    let mut roots: Vec<String> = Vec::new();
    for w in watched {
        // Judged inside the Git directory only: a folder named `logs` above the repository (or a
        // branch named `logs`) is not a reflog.
        let Ok(inside) = path.strip_prefix(&w.git_dir).or_else(|_| path.strip_prefix(&w.common_dir)) else { continue };
        if !is_reflog(inside) && !roots.contains(&w.root) {
            roots.push(w.root.clone());
        }
    }
    roots
}

/// `logs/…` of a Git directory, or `worktrees/<name>/logs/…` of a common directory.
fn is_reflog(inside: &Path) -> bool {
    let mut parts = inside.components().map(|part| part.as_os_str());
    match parts.next() {
        Some(first) if first == "logs" => true,
        Some(first) if first == "worktrees" => parts.nth(1).is_some_and(|part| part == "logs"),
        _ => false,
    }
}

#[derive(Default)]
struct Shared {
    watched: Vec<Watched>,
    /// Each changed path with the time its event arrived.
    changed: Vec<(PathBuf, Instant)>,
}

pub struct RepoWatcher {
    watcher: notify::RecommendedWatcher,
    shared: Arc<(Mutex<Shared>, Condvar)>,
    active: HashMap<String, Watched>,
}

impl RepoWatcher {
    /// `report` receives the repositories that changed, each with the time of its latest event,
    /// at most once per [`DEBOUNCE`].
    pub fn new(report: impl Fn(Vec<(String, Instant)>) + Send + 'static) -> notify::Result<RepoWatcher> {
        let shared: Arc<(Mutex<Shared>, Condvar)> = Arc::default();
        let events = shared.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            if matches!(event.kind, notify::EventKind::Access(_)) {
                return;
            }
            let (lock, condvar) = &*events;
            let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let now = Instant::now();
            state.changed.extend(event.paths.into_iter().map(|path| (path, now)));
            condvar.notify_one();
        })?;
        let debounce = shared.clone();
        std::thread::Builder::new()
            .name("kapygit-watch".into())
            .spawn(move || {
                let (lock, condvar) = &*debounce;
                loop {
                    {
                        let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        while state.changed.is_empty() {
                            state = condvar.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner());
                        }
                    }
                    std::thread::sleep(DEBOUNCE);
                    let roots: BTreeMap<String, Instant> = {
                        let mut state = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        let changed = std::mem::take(&mut state.changed);
                        let mut roots = BTreeMap::new();
                        for (path, at) in &changed {
                            for root in roots_for(path, &state.watched) {
                                let latest = roots.entry(root).or_insert(*at);
                                *latest = (*latest).max(*at);
                            }
                        }
                        roots
                    };
                    if !roots.is_empty() {
                        report(roots.into_iter().collect());
                    }
                }
            })
            .map_err(|error| notify::Error::generic(&error.to_string()))?;
        Ok(RepoWatcher { watcher, shared, active: HashMap::new() })
    }

    /// Watches exactly `repos`: new ones are added, removed or moved ones dropped. A path that
    /// cannot be watched (network drive, too many watches) is skipped; the periodic refresh still
    /// covers it.
    pub fn sync(&mut self, repos: Vec<Watched>) {
        let wanted: HashMap<String, Watched> = repos.into_iter().map(|w| (w.root.clone(), w)).collect();
        if self.active.len() == wanted.len() && self.active.iter().all(|(root, w)| wanted.get(root) == Some(w)) {
            return;
        }
        let stale: Vec<String> = self.active.iter().filter(|(root, w)| wanted.get(*root) != Some(*w)).map(|(root, _)| root.clone()).collect();
        for root in stale {
            if let Some(old) = self.active.remove(&root) {
                for (path, _) in old.targets() {
                    let _ = self.watcher.unwatch(&path);
                }
            }
        }
        for (root, watched) in wanted {
            if self.active.contains_key(&root) {
                continue;
            }
            let mut ok = false;
            for (path, mode) in watched.targets() {
                ok |= self.watcher.watch(&path, mode).is_ok();
            }
            if ok {
                self.active.insert(root, watched);
            }
        }
        let mut state = self.shared.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // Events carry real paths (a repository reached through a symlink is reported under its
        // target): match both the configured and the resolved form of every directory.
        state.watched = self
            .active
            .values()
            .flat_map(|w| {
                let resolve = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                let real = Watched { root: w.root.clone(), git_dir: resolve(&w.git_dir), common_dir: resolve(&w.common_dir) };
                if real == *w { vec![w.clone()] } else { vec![w.clone(), real] }
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn maps_changes_to_repositories_and_ignores_locks_and_reflogs() {
        let a = Watched { root: "/w/a".into(), git_dir: "/w/a/.git".into(), common_dir: "/w/a/.git".into() };
        let linked = Watched { root: "/w/b".into(), git_dir: "/w/a/.git/worktrees/b".into(), common_dir: "/w/a/.git".into() };
        let all = [a, linked];
        assert_eq!(roots_for(Path::new("/w/a/.git/HEAD"), &all), vec!["/w/a", "/w/b"]);
        assert_eq!(roots_for(Path::new("/w/a/.git/refs/heads/dev"), &all), vec!["/w/a", "/w/b"]);
        assert!(roots_for(Path::new("/w/a/.git/refs/heads/dev.lock"), &all).is_empty());
        assert!(roots_for(Path::new("/w/a/.git/logs/HEAD"), &all).is_empty());
        assert!(roots_for(Path::new("/elsewhere/HEAD"), &all).is_empty());
        assert!(roots_for(Path::new("/w/a/.git/worktrees/b/logs/HEAD"), &all).is_empty());
    }

    #[test]
    fn a_folder_or_branch_named_logs_is_not_a_reflog() {
        let api = Watched { root: "/w/logs/api".into(), git_dir: "/w/logs/api/.git".into(), common_dir: "/w/logs/api/.git".into() };
        let all = [api];
        assert_eq!(roots_for(Path::new("/w/logs/api/.git/HEAD"), &all), vec!["/w/logs/api"]);
        assert_eq!(roots_for(Path::new("/w/logs/api/.git/refs/heads/dev"), &all), vec!["/w/logs/api"]);
        assert_eq!(roots_for(Path::new("/w/logs/api/.git/refs/heads/logs"), &all), vec!["/w/logs/api"]);
        // The repository's own reflogs and lock files are still left out.
        assert!(roots_for(Path::new("/w/logs/api/.git/logs/HEAD"), &all).is_empty());
        assert!(roots_for(Path::new("/w/logs/api/.git/logs/refs/heads/dev"), &all).is_empty());
        assert!(roots_for(Path::new("/w/logs/api/.git/HEAD.lock"), &all).is_empty());
    }

    #[test]
    fn reports_a_ref_change_once() {
        let dir = std::env::temp_dir().join(format!("kapygit-watch-{}", std::process::id()));
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        let (sender, receiver) = channel();
        let before = Instant::now();
        let mut watcher = RepoWatcher::new(move |roots: Vec<(String, Instant)>| sender.send(roots).unwrap()).unwrap();
        watcher.sync(vec![Watched { root: "repo".into(), git_dir: git_dir.clone(), common_dir: git_dir.clone() }]);
        std::fs::write(git_dir.join("refs/heads/topic.lock"), "x").unwrap();
        std::fs::rename(git_dir.join("refs/heads/topic.lock"), git_dir.join("refs/heads/topic")).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/topic\n").unwrap();
        let reported = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(reported.iter().map(|(root, _)| root.as_str()).collect::<Vec<_>>(), vec!["repo"]);
        // The time of the latest event: after the writes began, before the report arrived.
        assert!(reported[0].1 >= before && reported[0].1 <= Instant::now());
        // Everything above arrived inside one debounce window.
        assert!(receiver.recv_timeout(DEBOUNCE * 3).is_err());
        watcher.sync(Vec::new());
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/dev\n").unwrap();
        assert!(receiver.recv_timeout(DEBOUNCE * 3).is_err(), "unwatched repositories report nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
