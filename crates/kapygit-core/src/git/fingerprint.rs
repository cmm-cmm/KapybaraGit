//! Cheap change detection for the periodic status read.
//!
//! The Workspace re-reads every repository every few seconds. Most of those reads find nothing
//! new, yet each one used to start four `git` processes. This module lets [`super::status`]
//! skip the reads whose answer is fully determined by files it can `stat`:
//!
//! - the Git directory layout (`--git-common-dir`, `--git-path MERGE_HEAD`…) is resolved once per
//!   repository and kept while the work tree's `.git` entry stays the same kind (and, for a
//!   `gitdir:` file, has the same content);
//! - `git remote` is reused while the configuration files are unchanged;
//! - `for-each-ref` (branches, upstreams, ahead/behind) is reused while every ref store and the
//!   configuration are unchanged.
//!
//! `git status` itself always runs: edits in the work tree leave no trace in `.git`.
//!
//! Safeguards: a file modified less than [`RACY`] ago never counts as unchanged (coarse
//! timestamps), and every cached answer expires after [`MAX_AGE`] so that changes the signature
//! cannot see (an `include.path` file, a ref written by a tool that preserves timestamps) show
//! up within that time. Writes never use this cache: they call [`super::status::status`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// A change younger than this is treated as "maybe changed again within the same tick".
pub const RACY: Duration = Duration::from_secs(2);
/// Upper bound on how long a cached answer is reused.
pub const MAX_AGE: Duration = Duration::from_secs(120);

/// The observable state of a set of files and directories: modification time and size of each,
/// `None` for a missing one. Equal signatures mean "nothing Git would read has changed".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature(Vec<Option<(SystemTime, u64)>>);

impl Signature {
    /// Stats `paths` and, for each directory in `trees`, every directory below it.
    /// Returns `None` when something changed too recently to be trusted.
    pub fn capture(paths: &[PathBuf], trees: &[PathBuf]) -> Option<Signature> {
        let now = SystemTime::now();
        let mut entries = Vec::new();
        let mut push = |path: &Path| -> bool {
            match std::fs::metadata(path) {
                Ok(meta) => {
                    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    if now.duration_since(modified).map(|age| age < RACY).unwrap_or(true) {
                        return false;
                    }
                    entries.push(Some((modified, meta.len())));
                }
                Err(_) => entries.push(None),
            }
            true
        };
        for path in paths {
            if !push(path) {
                return None;
            }
        }
        for tree in trees {
            // Loose refs are written to a lock file and renamed into place, which touches the
            // directory that holds them; nested directories are walked one by one.
            let mut stack = vec![tree.clone()];
            while let Some(dir) = stack.pop() {
                if !push(&dir) {
                    return None;
                }
                let Ok(read) = std::fs::read_dir(&dir) else { continue };
                let mut children: Vec<PathBuf> =
                    read.filter_map(|entry| entry.ok()).filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect();
                children.sort();
                stack.extend(children.into_iter().rev());
            }
        }
        Some(Signature(entries))
    }
}

/// Where Git keeps the state of one work tree, as `git rev-parse` reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub common_dir: PathBuf,
    /// The worktree-specific Git directory (equal to `common_dir` for a main work tree).
    pub git_dir: PathBuf,
    /// `(operation name, absolute path)` for each in-progress marker.
    pub markers: Vec<(&'static str, PathBuf)>,
}

impl Layout {
    /// Files whose change can change `git remote` or the upstream of a branch.
    pub fn config_files(&self) -> Vec<PathBuf> {
        let mut files = vec![self.common_dir.join("config"), self.git_dir.join("config.worktree")];
        files.extend(global_config_files());
        files
    }
    /// Files and directories that hold refs, plus the configuration (upstreams).
    pub fn ref_files(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut files = self.config_files();
        files.push(self.common_dir.join("packed-refs"));
        files.push(self.common_dir.join("reftable").join("tables.list"));
        (files, vec![self.common_dir.join("refs"), self.common_dir.join("reftable")])
    }
}

/// User and system configuration files, following the variables Git itself reads.
fn global_config_files() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let home = var("HOME").or_else(|| var("USERPROFILE"));
    let mut files = Vec::new();
    match var("GIT_CONFIG_GLOBAL") {
        Some(file) => files.push(file),
        None => {
            if let Some(home) = &home {
                files.push(home.join(".gitconfig"));
            }
            match var("XDG_CONFIG_HOME") {
                Some(xdg) => files.push(xdg.join("git").join("config")),
                None => {
                    if let Some(home) = &home {
                        files.push(home.join(".config").join("git").join("config"));
                    }
                }
            }
        }
    }
    files.push(var("GIT_CONFIG_SYSTEM").unwrap_or_else(|| PathBuf::from("/etc/gitconfig")));
    files
}

struct Cached<T> {
    signature: Signature,
    at: Instant,
    value: T,
}

impl<T: Clone> Cached<T> {
    fn get(&self, signature: &Option<Signature>) -> Option<T> {
        (signature.as_ref() == Some(&self.signature) && self.at.elapsed() < MAX_AGE).then(|| self.value.clone())
    }
}

#[derive(Default)]
struct Entry {
    /// What the work tree's `.git` entry was when the layout was resolved.
    layout: Option<(String, Layout)>,
    remotes: Option<Cached<Vec<String>>>,
    /// Keyed by what was asked (`for-each-ref` arguments).
    refs: HashMap<String, Cached<String>>,
}

static CACHE: Mutex<Option<HashMap<PathBuf, Entry>>> = Mutex::new(None);

fn with_entry<T>(cwd: &Path, f: impl FnOnce(&mut Entry) -> T) -> T {
    let mut guard = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    f(guard.get_or_insert_with(HashMap::new).entry(cwd.to_path_buf()).or_default())
}

/// `.git` is a directory (main work tree) or a `gitdir:` file (linked worktree, submodule);
/// the layout follows from which one it is and what the file says. `None`: no `.git` here
/// (`GIT_DIR`, a bare repository…), so nothing is cached.
fn dot_git_key(cwd: &Path) -> Option<String> {
    let path = cwd.join(".git");
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if meta.is_dir() {
        Some("dir".into())
    } else if meta.is_file() && meta.len() < 4096 {
        std::fs::read_to_string(&path).ok().map(|content| format!("file:{content}"))
    } else {
        None
    }
}

/// The cached layout when the work tree's `.git` entry is unchanged and the Git directory exists.
pub fn layout(cwd: &Path) -> Option<Layout> {
    if std::env::var_os("GIT_DIR").is_some() || std::env::var_os("GIT_COMMON_DIR").is_some() {
        return None;
    }
    let current = dot_git_key(cwd)?;
    with_entry(cwd, |entry| match &entry.layout {
        Some((key, layout)) if *key == current && layout.git_dir.is_dir() && layout.common_dir.is_dir() => Some(layout.clone()),
        _ => None,
    })
}

pub fn store_layout(cwd: &Path, layout: Layout) {
    if let Some(key) = dot_git_key(cwd) {
        with_entry(cwd, |entry| entry.layout = Some((key, layout)));
    }
}

/// `git remote` output reused while the configuration is unchanged.
pub fn remotes(layout: &Layout, cwd: &Path, read: impl FnOnce() -> crate::Result<Vec<String>>) -> crate::Result<Vec<String>> {
    let signature = Signature::capture(&layout.config_files(), &[]);
    if let Some(value) = with_entry(cwd, |entry| entry.remotes.as_ref().and_then(|cached| cached.get(&signature))) {
        return Ok(value);
    }
    let value = read()?;
    if let Some(signature) = signature {
        with_entry(cwd, |entry| entry.remotes = Some(Cached { signature, at: Instant::now(), value: value.clone() }));
    }
    Ok(value)
}

/// Ref listing output (`key` names the question) reused while refs and configuration are
/// unchanged. The signature is taken before the read, so a change during the read invalidates
/// the stored answer next time.
pub fn refs(layout: &Layout, cwd: &Path, key: &str, read: impl FnOnce() -> crate::Result<String>) -> crate::Result<String> {
    let (files, trees) = layout.ref_files();
    let signature = Signature::capture(&files, &trees);
    if let Some(value) = with_entry(cwd, |entry| entry.refs.get(key).and_then(|cached| cached.get(&signature))) {
        return Ok(value);
    }
    let value = read()?;
    if let Some(signature) = signature {
        with_entry(cwd, |entry| {
            // Targets change rarely; keep the map from growing without bound.
            if entry.refs.len() > 8 {
                entry.refs.clear();
            }
            entry.refs.insert(key.to_string(), Cached { signature, at: Instant::now(), value: value.clone() })
        });
    }
    Ok(value)
}

/// Drops everything known about `cwd` (after a failed read).
pub fn forget(cwd: &Path) {
    with_entry(cwd, |entry| *entry = Entry::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn age(path: &Path) {
        let old = SystemTime::now() - Duration::from_secs(60);
        std::fs::File::options().write(true).open(path).or_else(|_| std::fs::File::open(path)).unwrap().set_modified(old).unwrap();
    }

    #[test]
    fn signature_sees_new_nested_directories_and_ignores_fresh_changes() {
        let dir = std::env::temp_dir().join(format!("kapygit-fingerprint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("refs/heads")).unwrap();
        std::fs::write(dir.join("packed-refs"), "x").unwrap();
        // Fresh files are never trusted.
        assert!(Signature::capture(&[dir.join("packed-refs")], &[]).is_none());
        for path in ["packed-refs", "refs/heads", "refs"] {
            age(&dir.join(path));
        }
        let before = Signature::capture(&[dir.join("packed-refs"), dir.join("missing")], &[dir.join("refs")]).unwrap();
        assert_eq!(Signature::capture(&[dir.join("packed-refs"), dir.join("missing")], &[dir.join("refs")]).unwrap(), before);
        std::fs::create_dir_all(dir.join("refs/heads/feature")).unwrap();
        age(&dir.join("refs/heads/feature"));
        age(&dir.join("refs/heads"));
        assert_ne!(Signature::capture(&[dir.join("packed-refs"), dir.join("missing")], &[dir.join("refs")]).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
