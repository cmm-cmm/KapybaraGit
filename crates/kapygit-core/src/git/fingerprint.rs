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
        // Files pulled in with `include.path` / `includeIf.*.path` (one level deep) count too.
        let included: Vec<PathBuf> = files.iter().flat_map(|file| included_files(file)).collect();
        files.extend(included);
        files
    }
    /// What the Git graph shows: refs and configuration, `HEAD` and the linked worktrees.
    pub fn graph_files(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let (mut files, mut trees) = self.ref_files();
        files.push(self.git_dir.join("HEAD"));
        trees.push(self.common_dir.join("worktrees"));
        (files, trees)
    }
    /// Files and directories that hold refs, plus the configuration (upstreams).
    pub fn ref_files(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut files = self.config_files();
        files.push(self.common_dir.join("packed-refs"));
        files.push(self.common_dir.join("reftable").join("tables.list"));
        (files, vec![self.common_dir.join("refs"), self.common_dir.join("reftable")])
    }
}

/// The `path` values of `[include]` and `[includeIf "…"]` sections of a Git config file,
/// resolved the way Git does (`~/` from the home directory, relative to the including file).
pub fn included_files(config: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(config) else { return Vec::new() };
    let mut result = Vec::new();
    let mut in_include = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            let section = line.trim_start_matches('[').to_ascii_lowercase();
            in_include = section.starts_with("include]") || section.starts_with("includeif ") || section.starts_with("includeif\"");
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if !in_include || !key.trim().eq_ignore_ascii_case("path") {
            continue;
        }
        let value = value.trim().trim_matches('"');
        let path = match value.strip_prefix("~/") {
            Some(rest) => match std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                Some(home) => PathBuf::from(home).join(rest),
                None => continue,
            },
            None => config.parent().map(|dir| dir.join(value)).unwrap_or_else(|| PathBuf::from(value)),
        };
        result.push(path);
    }
    result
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
    /// Whole Git graph reads, keyed by reference, limit and file filter.
    graphs: HashMap<String, Cached<std::sync::Arc<dyn std::any::Any + Send + Sync>>>,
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

/// The operation markers [`Layout::markers`] lists; all of them live in the worktree's own Git
/// directory (`git rev-parse --git-path` agrees, linked worktrees included).
pub const OPERATIONS: [&str; 6] = ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply", "BISECT_LOG"];

/// `path` with `.` and `..` removed without touching the file system (`git rev-parse` prints
/// normalized paths, and the watcher matches event paths by prefix).
fn normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.push("..");
                } else {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The layout read from the files Git itself reads, without starting `git rev-parse`: `.git` is
/// the Git directory or a `gitdir:` file pointing at it, and a `commondir` file inside it names
/// the shared directory of a linked worktree. `None` whenever anything is unusual (relative
/// `cwd`, `GIT_DIR`, no `HEAD`, an unreadable file): the caller then asks Git.
pub fn read_layout(cwd: &Path) -> Option<Layout> {
    if !cwd.is_absolute() || std::env::var_os("GIT_DIR").is_some() || std::env::var_os("GIT_COMMON_DIR").is_some() {
        return None;
    }
    let dot_git = cwd.join(".git");
    let meta = std::fs::symlink_metadata(&dot_git).ok()?;
    let git_dir = if meta.is_dir() {
        dot_git
    } else if meta.is_file() && meta.len() < 4096 {
        let content = std::fs::read_to_string(&dot_git).ok()?;
        let target = content.strip_prefix("gitdir:")?.trim_end_matches(['\r', '\n']).trim_start();
        if target.is_empty() || target.contains('\n') {
            return None;
        }
        normalize(&cwd.join(target))
    } else {
        return None;
    };
    if !git_dir.join("HEAD").is_file() {
        return None;
    }
    let common_dir = match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(content) => {
            let shared = content.trim_end_matches(['\r', '\n']);
            if shared.is_empty() || shared.contains('\n') {
                return None;
            }
            normalize(&git_dir.join(shared))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => git_dir.clone(),
        Err(_) => return None,
    };
    if !common_dir.join("refs").is_dir() && !common_dir.join("reftable").is_dir() {
        return None;
    }
    let markers = OPERATIONS.iter().map(|name| (*name, git_dir.join(name))).collect();
    Some(Layout { common_dir, git_dir, markers })
}

/// Whether `refs/heads/<branch>` exists, from the loose ref or `packed-refs`. `None` when that
/// cannot be told from files (reftable, unreadable `packed-refs`).
pub fn branch_exists(layout: &Layout, branch: &str) -> Option<bool> {
    if layout.common_dir.join("reftable").is_dir() {
        return None;
    }
    if layout.common_dir.join("refs/heads").join(branch).is_file() {
        return Some(true);
    }
    let packed = match std::fs::read_to_string(layout.common_dir.join("packed-refs")) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    let wanted = format!("refs/heads/{branch}");
    Some(packed.lines().any(|line| line.split_once(' ').is_some_and(|(_, name)| name == wanted)))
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

/// A Git graph read reused while refs, configuration, `HEAD` and worktrees are unchanged.
pub fn graph<T: Clone + Send + Sync + 'static>(layout: &Layout, cwd: &Path, key: &str, read: impl FnOnce() -> crate::Result<T>) -> crate::Result<T> {
    graph_with(layout, cwd, key, &[], read)
}

/// Like [`graph`], and the files in `extra` must be unchanged too (the stash reflog for the
/// Stash page: dropping an older stash changes only that file).
pub fn graph_with<T: Clone + Send + Sync + 'static>(
    layout: &Layout,
    cwd: &Path,
    key: &str,
    extra: &[PathBuf],
    read: impl FnOnce() -> crate::Result<T>,
) -> crate::Result<T> {
    let (mut files, trees) = layout.graph_files();
    files.extend_from_slice(extra);
    stored(cwd, key, &files, &trees, read)
}

/// A read that depends only on the configuration files (identity), reused while they are
/// unchanged.
pub fn config<T: Clone + Send + Sync + 'static>(layout: &Layout, cwd: &Path, key: &str, read: impl FnOnce() -> crate::Result<T>) -> crate::Result<T> {
    stored(cwd, key, &layout.config_files(), &[], read)
}

fn stored<T: Clone + Send + Sync + 'static>(
    cwd: &Path,
    key: &str,
    files: &[PathBuf],
    trees: &[PathBuf],
    read: impl FnOnce() -> crate::Result<T>,
) -> crate::Result<T> {
    let signature = Signature::capture(files, trees);
    let hit = with_entry(cwd, |entry| entry.graphs.get(key).and_then(|cached| cached.get(&signature)));
    if let Some(value) = hit.and_then(|value| value.downcast_ref::<T>().cloned()) {
        return Ok(value);
    }
    let value = read()?;
    if let Some(signature) = signature {
        let stored: std::sync::Arc<dyn std::any::Any + Send + Sync> = std::sync::Arc::new(value.clone());
        with_entry(cwd, |entry| {
            if entry.graphs.len() > 8 {
                entry.graphs.clear();
            }
            entry.graphs.insert(key.to_string(), Cached { signature, at: Instant::now(), value: stored })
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
        open_for_times(path).unwrap().set_modified(old).unwrap();
    }

    /// A handle that may change `path`'s timestamps, for files and directories alike.
    #[cfg(windows)]
    fn open_for_times(path: &Path) -> std::io::Result<std::fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
        // Windows opens a directory only with backup semantics.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        std::fs::File::options().access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path)
    }
    #[cfg(not(windows))]
    fn open_for_times(path: &Path) -> std::io::Result<std::fs::File> {
        std::fs::File::options().write(true).open(path).or_else(|_| std::fs::File::open(path))
    }

    #[test]
    fn include_paths_are_found_in_include_sections_only() {
        let dir = std::env::temp_dir().join(format!("kapygit-include-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config");
        std::fs::write(
            &config,
            "[core]\n\tpath = not-this\n[include]\n\tpath = extra.conf\n[includeIf \"gitdir:~/work/\"]\n\tpath = \"/abs/work.conf\"\n[user]\n\tname = x\n",
        )
        .unwrap();
        // An absolute value replaces the directory; on Windows it keeps the drive (`C:/abs/work.conf`).
        let absolute = Path::new("/abs/work.conf");
        assert_eq!(included_files(&config), vec![dir.join("extra.conf"), dir.join(absolute)]);
        let _ = std::fs::remove_dir_all(&dir);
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
