//! Branch list, Git graph, tags, commit details and file diffs, ported from `src/git-graph.ts`.
//! Everything here only reads.

use super::refs::is_sha;
use super::runner::{Overflow, git, git_limited, git_read, joined};
use super::status::read_working_state;
use crate::error::{Error, Result};
use crate::t;
use crate::time::now_iso;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BranchKind {
    Local,
    Remote,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphBranch {
    pub reference: String,
    pub name: String,
    pub kind: BranchKind,
    pub sha: String,
    pub current: bool,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub remote: Option<String>,
    pub worktree: Option<String>,
    pub merged: Option<bool>,
    pub upstream_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphCommit {
    pub sha: String,
    pub short_sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: String,
    pub decorations: String,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRow {
    pub graph: String,
    pub sha: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TagKind {
    Annotated,
    Lightweight,
}
impl TagKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TagKind::Annotated => "annotated",
            TagKind::Lightweight => "lightweight",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphTag {
    pub reference: String,
    pub name: String,
    pub sha: String,
    pub object_sha: String,
    pub kind: TagKind,
    pub tagger: String,
    pub date: String,
    pub subject: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphData {
    pub root: PathBuf,
    pub reference: Option<String>,
    pub limit: usize,
    pub limited: bool,
    pub current_branch: String,
    pub head_sha: String,
    pub dirty: u32,
    pub branches: Vec<GraphBranch>,
    pub rows: Vec<GraphRow>,
    pub commits: Vec<GraphCommit>,
    pub tags: Vec<GraphTag>,
    pub file_path: Option<String>,
    pub read_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitData {
    pub root: PathBuf,
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub parents: Vec<String>,
    pub body: String,
    pub files: Vec<ChangedFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffKind {
    Meta,
    Hunk,
    Context,
    Add,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub file: ChangedFile,
    pub lines: Vec<DiffLine>,
    pub binary: bool,
    pub additions: u32,
    pub deletions: u32,
}

const LONG: u64 = 30_000;

pub fn read_tags(root: &Path) -> Result<Vec<GraphTag>> {
    let format =
        "--format=%(refname)%00%(objectname)%00%(*objectname)%00%(objecttype)%00%(*objecttype)%00%(taggername)%00%(taggerdate:iso-strict)%00%(subject)%00";
    let output = git_limited(root, &["for-each-ref", "--sort=refname", format, "refs/tags/"], LONG, 8_000_000, Overflow::Error)?;
    let fields: Vec<&str> = output.split('\0').collect();
    let mut tags = Vec::new();
    let mut i = 0;
    while i + 7 < fields.len() {
        let reference = fields[i].strip_prefix("\r\n").or_else(|| fields[i].strip_prefix('\n')).unwrap_or(fields[i]).to_string();
        let (object_sha, peeled_sha, kind, peeled_kind, tagger, date, subject) =
            (fields[i + 1], fields[i + 2], fields[i + 3], fields[i + 4], fields[i + 5], fields[i + 6], fields[i + 7]);
        i += 8;
        let mut sha = if kind == "commit" {
            Some(object_sha.to_string())
        } else if peeled_kind == "commit" {
            Some(peeled_sha.to_string())
        } else {
            None
        };
        if kind == "tag" && peeled_kind == "tag" {
            match git(root, &["rev-parse", "--verify", &format!("{reference}^{{commit}}")]) {
                Ok(value) => sha = Some(value),
                Err(Error::Git { .. }) => {}
                Err(other) => return Err(other),
            }
        }
        let Some(sha) = sha.filter(|sha| is_sha(sha)) else { continue };
        let Some(name) = reference.strip_prefix("refs/tags/") else { continue };
        tags.push(GraphTag {
            name: name.to_string(),
            reference: reference.clone(),
            sha,
            object_sha: object_sha.to_string(),
            kind: if kind == "tag" { TagKind::Annotated } else { TagKind::Lightweight },
            tagger: tagger.to_string(),
            date: date.to_string(),
            subject: if kind == "tag" { subject.to_string() } else { String::new() },
        });
    }
    Ok(tags)
}

fn track_count(track: &str, word: &str) -> u32 {
    track.find(word).and_then(|at| track[at + word.len()..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(0)
}

/// The graph for `reference` (all refs when `None`), reused while nothing it shows changed on disk
/// ([`super::fingerprint`]); the working tree state is always read again.
pub fn read_graph(root: &Path, reference: Option<&str>, requested_limit: usize, file_path: Option<&str>) -> Result<GraphData> {
    let layout = super::fingerprint::layout(root).or_else(|| {
        let layout = super::fingerprint::read_layout(root)?;
        super::fingerprint::store_layout(root, layout.clone());
        Some(layout)
    });
    let Some(layout) = layout else { return read_graph_uncached(root, reference, requested_limit, file_path) };
    let key = format!("{reference:?}\u{0}{requested_limit}\u{0}{file_path:?}");
    let mut computed = false;
    let mut data = super::fingerprint::graph(&layout, root, &key, || {
        computed = true;
        read_graph_uncached(root, reference, requested_limit, file_path)
    })?;
    if computed {
        // `read_graph_uncached` just read the working tree in parallel with the graph.
        return Ok(data);
    }
    let state = read_working_state(root)?;
    if state.head_sha != data.head_sha || state.branch != data.current_branch {
        // HEAD moved without a visible file change (same-second write): read everything again.
        super::fingerprint::forget(root);
        return read_graph_uncached(root, reference, requested_limit, file_path);
    }
    data.dirty = state.dirty;
    data.read_at = now_iso();
    Ok(data)
}

fn read_graph_uncached(root: &Path, reference: Option<&str>, requested_limit: usize, file_path: Option<&str>) -> Result<GraphData> {
    let limit = requested_limit.clamp(20, 1000);
    let max_count = format!("--max-count={}", limit + 1);
    let mut args: Vec<&str> = vec![
        "--literal-pathspecs",
        "log",
        "--graph",
        "--topo-order",
        "--decorate=short",
        "--no-color",
        "--no-show-signature",
        &max_count,
        "--pretty=format:%x1e%H%x00%h%x00%P%x00%an%x00%aI%x00%D%x00%s%x1f",
    ];
    // `--all` already includes HEAD, detached or not, so the log does not wait for the status.
    // Stashes have a page of their own: their internal commits ("WIP on", "index on", "untracked
    // files on") would only crowd the history, so `refs/stash` is left out of `--all`.
    match reference {
        Some(reference) => args.push(reference),
        None => args.extend(["--exclude=refs/stash", "--all"]),
    }
    args.push("--");
    if let Some(file) = file_path {
        args.push(file);
    }
    // Every read at once: none needs another's answer.
    let (raw_refs, raw_remotes, tags, state, trees, merged_output, log) = std::thread::scope(|scope| {
        let refs = super::runner::spawn(scope, || {
            git_read(
                root,
                &[
                    "for-each-ref",
                    "--sort=refname",
                    "--format=%(refname)%09%(objectname)%09%(upstream)%09%(upstream:track,nobracket)%09%(symref)",
                    "refs/heads/",
                    "refs/remotes/",
                ],
            )
        });
        let remotes = super::runner::spawn(scope, || git(root, &["remote"]));
        let tags = super::runner::spawn(scope, || read_tags(root));
        let trees = super::runner::spawn(scope, || git_read(root, &["worktree", "list", "--porcelain", "-z"]));
        let merged = super::runner::spawn(scope, || git_read(root, &["for-each-ref", "--merged=HEAD", "--format=%(refname)", "refs/heads/"]));
        let log = super::runner::spawn(scope, || git_limited(root, &args, LONG, 8_000_000, Overflow::Error));
        let state = read_working_state(root);
        (joined(refs), joined(remotes), joined(tags), state, joined(trees), joined(merged), joined(log))
    });
    let (raw_refs, raw_remotes, tags, state) = (raw_refs?, raw_remotes?, tags?, state?);
    let mut remote_names: Vec<&str> = raw_remotes.lines().filter(|line| !line.is_empty()).collect();
    remote_names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let mut branches: Vec<GraphBranch> = Vec::new();
    for line in raw_refs.lines().filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let field = |index: usize| fields.get(index).copied().unwrap_or("");
        if !field(4).is_empty() {
            continue;
        }
        let full = field(0);
        let kind = if full.starts_with("refs/heads/") { BranchKind::Local } else { BranchKind::Remote };
        let name = full.trim_start_matches(if kind == BranchKind::Local { "refs/heads/" } else { "refs/remotes/" }).to_string();
        let remote =
            if kind == BranchKind::Remote { remote_names.iter().find(|remote| name.starts_with(&format!("{remote}/"))).map(|r| r.to_string()) } else { None };
        let upstream_ref = field(2).to_string();
        let upstream = upstream_ref.strip_prefix("refs/remotes/").or_else(|| upstream_ref.strip_prefix("refs/heads/")).unwrap_or(&upstream_ref).to_string();
        branches.push(GraphBranch {
            reference: full.to_string(),
            current: kind == BranchKind::Local && name == state.branch,
            name,
            kind,
            sha: field(1).to_string(),
            upstream,
            ahead: track_count(field(3), "ahead "),
            behind: track_count(field(3), "behind "),
            remote,
            worktree: None,
            merged: None,
            upstream_ref,
        });
    }
    // `b2` before `b10`; local refs still come before remote ones (`refs/heads/` < `refs/remotes/`).
    branches.sort_by(|a, b| crate::text::natural_cmp(&a.reference, &b.reference));
    if let Some(reference) = reference
        && !branches.iter().any(|branch| branch.reference == reference)
    {
        return Err(Error::refused(t!("Nhánh đã bị xóa hoặc ref không hợp lệ. Nhấn r để tải lại.")));
    }
    let mut result = GraphData {
        root: root.to_path_buf(),
        reference: reference.map(str::to_string),
        limit,
        current_branch: state.branch.clone(),
        head_sha: state.head_sha.clone(),
        dirty: state.dirty,
        branches,
        tags,
        file_path: file_path.map(str::to_string),
        read_at: now_iso(),
        ..GraphData::default()
    };
    if state.head_sha.is_empty() && result.branches.is_empty() && result.tags.is_empty() {
        return Ok(result);
    }
    let trees = trees?;
    let merged_output = if state.head_sha.is_empty() { String::new() } else { merged_output? };
    let output = log?;
    let merged: HashSet<&str> = merged_output.lines().collect();
    let branch_refs: HashSet<String> = result.branches.iter().map(|branch| branch.reference.clone()).collect();
    let mut occupied: HashMap<String, String> = HashMap::new();
    let mut tree_path = String::new();
    for field in trees.split('\0') {
        if let Some(path) = field.strip_prefix("worktree ") {
            tree_path = path.to_string();
        } else if let Some(branch) = field.strip_prefix("branch ") {
            occupied.insert(branch.to_string(), tree_path.clone());
        }
    }
    for branch in result.branches.iter_mut().filter(|branch| branch.kind == BranchKind::Local) {
        branch.worktree = occupied.get(&branch.reference).cloned();
        branch.merged = Some(if !branch.upstream_ref.is_empty() && branch_refs.contains(&branch.upstream_ref) {
            branch.ahead == 0
        } else {
            merged.contains(branch.reference.as_str())
        });
    }
    for line in output.split('\n') {
        let Some(marker) = line.find('\x1e') else {
            if !line.is_empty() {
                result.rows.push(GraphRow { graph: line.to_string(), sha: None });
            }
            continue;
        };
        if result.commits.len() == limit {
            result.limited = true;
            break;
        }
        let body = &line[marker + 1..];
        let body = body.strip_suffix('\x1f').unwrap_or(body);
        let fields: Vec<&str> = body.split('\0').collect();
        if fields.len() < 7 || !is_sha(fields[0]) {
            return Err(Error::refused(t!("Không đọc được dữ liệu Git graph. Thử tải lại với ít commit hơn.")));
        }
        result.commits.push(GraphCommit {
            sha: fields[0].to_string(),
            short_sha: fields[1].to_string(),
            parents: if fields[2].is_empty() { Vec::new() } else { fields[2].split(' ').map(str::to_string).collect() },
            author: fields[3].to_string(),
            date: fields[4].to_string(),
            decorations: fields[5].to_string(),
            subject: fields[6..].join("\0"),
        });
        result.rows.push(GraphRow { graph: line[..marker].to_string(), sha: Some(fields[0].to_string()) });
    }
    Ok(result)
}

/// `name-status -z` output: `R100\0old\0new\0M\0path\0…`.
pub fn parse_changed_files(output: &str) -> Result<Vec<ChangedFile>> {
    let fields: Vec<&str> = output.split('\0').collect();
    let mut files = Vec::new();
    let mut i = 0;
    while i < fields.len() && !fields[i].is_empty() {
        let status = fields[i].to_string();
        i += 1;
        if status.starts_with('R') || status.starts_with('C') {
            let (Some(old), Some(new)) = (fields.get(i), fields.get(i + 1)) else { return Err(Error::refused(t!("Không đọc được danh sách file."))) };
            files.push(ChangedFile { status, old_path: Some(old.to_string()), path: new.to_string() });
            i += 2;
        } else {
            let Some(path) = fields.get(i) else { return Err(Error::refused(t!("Không đọc được danh sách file."))) };
            files.push(ChangedFile { status, old_path: None, path: path.to_string() });
            i += 1;
        }
    }
    Ok(files)
}

fn hunk_start(text: &str) -> Option<(u32, u32)> {
    let rest = text.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix('+')?;
    let (new, rest) = rest.split_once(' ')?;
    if !rest.starts_with("@@") {
        return None;
    }
    let number = |part: &str| -> Option<u32> {
        let digits = part.split(',').next()?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if let Some(count) = part.split(',').nth(1)
            && (count.is_empty() || !count.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        digits.parse().ok()
    };
    Some((number(old)?, number(new)?))
}

pub fn parse_diff(output: &str, file: &ChangedFile) -> FileDiff {
    let mut diff = FileDiff { file: file.clone(), lines: Vec::new(), binary: false, additions: 0, deletions: 0 };
    let (mut old_line, mut new_line, mut in_hunk) = (0u32, 0u32, false);
    for text in output.split('\n') {
        if let Some((old, new)) = hunk_start(text) {
            old_line = old;
            new_line = new;
            in_hunk = true;
            diff.lines.push(DiffLine { kind: DiffKind::Hunk, text: text.to_string(), old_line: None, new_line: None });
        } else if in_hunk && let Some(rest) = text.strip_prefix('+') {
            diff.lines.push(DiffLine { kind: DiffKind::Add, text: rest.to_string(), old_line: None, new_line: Some(new_line) });
            new_line += 1;
            diff.additions += 1;
        } else if in_hunk && let Some(rest) = text.strip_prefix('-') {
            diff.lines.push(DiffLine { kind: DiffKind::Delete, text: rest.to_string(), old_line: Some(old_line), new_line: None });
            old_line += 1;
            diff.deletions += 1;
        } else if in_hunk && let Some(rest) = text.strip_prefix(' ') {
            diff.lines.push(DiffLine { kind: DiffKind::Context, text: rest.to_string(), old_line: Some(old_line), new_line: Some(new_line) });
            old_line += 1;
            new_line += 1;
        } else {
            if text.starts_with("Binary files ") || text.starts_with("GIT binary patch") {
                diff.binary = true;
            }
            if !text.is_empty() {
                diff.lines.push(DiffLine { kind: DiffKind::Meta, text: text.to_string(), old_line: None, new_line: None });
            }
        }
    }
    diff
}

/// Commits and file diffs read before: their content never changes for a SHA, so going back to a
/// commit, or opening one the graph already prefetched, needs no Git at all.
type Cache<K, V> = std::sync::Mutex<Option<HashMap<K, V>>>;
/// A file of a commit: root, SHA, file index, word diff.
type DiffKey = (PathBuf, String, usize, bool);
static COMMITS: Cache<(PathBuf, String), CommitData> = std::sync::Mutex::new(None);
static DIFFS: Cache<DiffKey, FileDiff> = std::sync::Mutex::new(None);
const CACHED: usize = 256;

fn remember<K: std::hash::Hash + Eq, V: Clone>(cache: &Cache<K, V>, key: K, value: &V) {
    let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
    let map = cache.get_or_insert_with(Default::default);
    if map.len() >= CACHED {
        map.clear();
    }
    map.insert(key, value.clone());
}

fn recall<K: std::hash::Hash + Eq, V: Clone>(cache: &Cache<K, V>, key: &K) -> Option<V> {
    cache.lock().unwrap_or_else(|poison| poison.into_inner()).as_ref().and_then(|map| map.get(key).cloned())
}

pub fn read_commit(root: &Path, sha: &str) -> Result<CommitData> {
    if !is_sha(sha) {
        return Err(Error::refused(t!("SHA commit không hợp lệ.")));
    }
    let key = (root.to_path_buf(), sha.to_string());
    if let Some(data) = recall(&COMMITS, &key) {
        return Ok(data);
    }
    let data = read_commit_uncached(root, sha)?;
    remember(&COMMITS, key, &data);
    Ok(data)
}

fn read_commit_uncached(root: &Path, sha: &str) -> Result<CommitData> {
    // The metadata and the files against the first parent at once; a root commit has no parent
    // (`sha^1` fails) and is listed against the empty tree instead.
    let first_parent = format!("{sha}^1");
    let files_args = ["diff-tree", "--no-commit-id", "--name-status", "-r", "-z", "--find-renames", first_parent.as_str(), sha, "--"];
    let (raw, files) = std::thread::scope(|scope| {
        let files = super::runner::spawn(scope, || git_limited(root, &files_args, LONG, 4_000_000, Overflow::Error));
        let raw = git_limited(
            root,
            &["show", "--no-patch", "--no-show-signature", "--format=%H%x00%s%x00%an%x00%ae%x00%aI%x00%P%x00%B", sha, "--"],
            LONG,
            2_000_000,
            Overflow::Error,
        );
        (raw, joined(files))
    });
    let raw = raw?;
    let fields: Vec<&str> = raw.split('\0').collect();
    if fields.len() < 7 || !is_sha(fields[0]) {
        return Err(Error::refused(t!("Đối tượng được chọn không phải commit hợp lệ.")));
    }
    let mut result = CommitData {
        root: root.to_path_buf(),
        sha: fields[0].to_string(),
        short_sha: fields[0][..8].to_string(),
        subject: fields[1].to_string(),
        author: fields[2].to_string(),
        email: fields[3].to_string(),
        date: fields[4].to_string(),
        parents: if fields[5].is_empty() { Vec::new() } else { fields[5].split(' ').map(str::to_string).collect() },
        body: fields[6..].join("\0"),
        files: Vec::new(),
    };
    let files = match (files, result.parents.is_empty()) {
        (Ok(files), false) => files,
        (_, true) => git_limited(
            root,
            &["diff-tree", "--root", "--no-commit-id", "--name-status", "-r", "-z", "--find-renames", sha, "--"],
            LONG,
            4_000_000,
            Overflow::Error,
        )?,
        (Err(error), false) => return Err(error),
    };
    result.files = parse_changed_files(&files)?;
    Ok(result)
}

pub fn diff_paths(file: &ChangedFile) -> Vec<String> {
    let mut paths: Vec<String> = file.old_path.iter().cloned().collect();
    if !paths.contains(&file.path) {
        paths.push(file.path.clone());
    }
    paths
}

pub fn read_file_diff(root: &Path, sha: &str, file_index: usize, word: bool) -> Result<FileDiff> {
    let key = (root.to_path_buf(), sha.to_string(), file_index, word);
    if let Some(diff) = recall(&DIFFS, &key) {
        return Ok(diff);
    }
    let diff = read_file_diff_uncached(root, sha, file_index, word)?;
    remember(&DIFFS, key, &diff);
    Ok(diff)
}

fn read_file_diff_uncached(root: &Path, sha: &str, file_index: usize, word: bool) -> Result<FileDiff> {
    let commit = read_commit(root, sha)?;
    let Some(file) = commit.files.get(file_index).cloned() else { return Err(Error::refused(t!("File không nằm trong commit đã chọn."))) };
    let paths = diff_paths(&file);
    let mut shared = vec!["--no-color", "--no-ext-diff", "--no-textconv", "--find-renames", "--unified=3"];
    if word {
        shared.push("--word-diff=plain");
    }
    let mut args: Vec<&str> = vec!["--literal-pathspecs"];
    match commit.parents.first() {
        Some(parent) => {
            args.push("diff");
            args.extend(&shared);
            args.extend([parent.as_str(), commit.sha.as_str(), "--"]);
        }
        None => {
            args.extend(["show", "--format=", "--root"]);
            args.extend(&shared);
            args.extend(["--no-show-signature", commit.sha.as_str(), "--"]);
        }
    }
    args.extend(paths.iter().map(String::as_str));
    let output = git_limited(root, &args, LONG, 4_000_000, Overflow::Error)?;
    Ok(parse_diff(&output, &file))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_hunks_with_line_numbers_and_binary_markers() {
        let file = ChangedFile { path: "a.txt".into(), old_path: None, status: "M".into() };
        let diff = parse_diff("diff --git a/a b/a\n@@ -3,2 +3,3 @@ head\n ctx\n-old\n+new\n+more\nBinary files a and b differ\n", &file);
        assert_eq!((diff.additions, diff.deletions, diff.binary), (2, 1, true));
        assert_eq!(diff.lines[2], DiffLine { kind: DiffKind::Context, text: "ctx".into(), old_line: Some(3), new_line: Some(3) });
        assert_eq!(diff.lines[4].new_line, Some(4));
        assert_eq!(hunk_start("@@ -1 +1 @@"), Some((1, 1)));
        assert_eq!(hunk_start("@@ -x +1 @@"), None);
    }
    #[test]
    fn parses_renames_and_plain_entries() {
        let files = parse_changed_files("R100\0old.txt\0new.txt\0M\0b.txt\0").unwrap();
        assert_eq!(files[0].old_path.as_deref(), Some("old.txt"));
        assert_eq!(files[1].path, "b.txt");
        assert!(parse_changed_files("R100\0old.txt").is_err());
        assert_eq!(track_count("ahead 3, behind 12", "behind "), 12);
    }
}
