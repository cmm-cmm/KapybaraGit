//! Read-only inspectors (tags, working tree, stash, reflog, worktrees, submodules, conflicts)
//! and ref comparison, ported from `src/git-inspect.ts`.

use super::graph::{ChangedFile, CommitData, FileDiff, diff_paths, parse_changed_files, parse_diff, read_tags};
use super::refs::is_sha;
use super::runner::{Overflow, git, git_limited, git_read, joined};
use crate::error::{Error, Result};
use crate::t;
use crate::time::now_iso;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub sha: String,
    pub branch: String,
    pub bare: bool,
    pub locked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectItem {
    pub id: String,
    pub label: String,
    pub lines: Vec<String>,
    pub sha: Option<String>,
    pub object_sha: Option<String>,
    pub path: Option<String>,
    pub staged: bool,
    pub conflict: bool,
    pub stamp: Option<String>,
    /// Working tree items only: what changed in the index and in the work tree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<WorkingChange>,
    /// Tag items only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<TagInfo>,
    /// Stash items only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stash: Option<StashInfo>,
}

/// What the Stash page shows of one stash.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashInfo {
    /// The branch it was saved on; empty when the subject does not say.
    pub branch: String,
    pub message: String,
    pub date: String,
    pub author: String,
    /// Tracked files it changed.
    pub files: Vec<String>,
    /// New files it holds (`git stash -u`).
    pub untracked: Vec<String>,
    /// Its files the work tree has changed now: applying it may conflict on these.
    pub overlap: Vec<String>,
}

/// What the Tags page shows of one tag.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    /// `annotated` or `lightweight`.
    pub kind: String,
    pub date: String,
    pub tagger: String,
    pub subject: String,
    /// The tagged commit is in HEAD's history.
    pub contained: bool,
    /// For the newest tag HEAD contains: commits since it (`git describe`).
    pub head_distance: Option<u32>,
}

/// What changed up to `tag`: the commits since `previous` (the release before it), or its whole
/// history for the first tag, newest first, at most 300.
pub fn tag_changes(root: &Path, tag: &str, previous: Option<&str>) -> Result<String> {
    let range = match previous {
        Some(previous) => format!("refs/tags/{previous}..refs/tags/{tag}"),
        None => format!("refs/tags/{tag}"),
    };
    let log = git_limited(
        root,
        &["log", "--no-decorate", "--no-color", "--date=short", "--format=%h  %ad  %an  %s", "-n", "300", &range, "--"],
        LONG,
        4_000_000,
        Overflow::Error,
    )?;
    let count = log.lines().filter(|line| !line.is_empty()).count();
    let header = match previous {
        Some(previous) => t!("Thay đổi {0} → {1}: {2} commit", previous, tag, count),
        None => t!("Lịch sử tới {0} (tag đầu tiên): {1} commit", tag, count),
    };
    let body = if count == 0 { t!("Không có commit mới so với tag trước.") } else { log };
    Ok(format!("{header}\n\n{body}"))
}

/// Newest version first: `v1.10.0` before `v1.9.2`, then names that are not versions by name.
pub fn version_order(a: &str, b: &str) -> std::cmp::Ordering {
    fn version(name: &str) -> Option<Vec<u64>> {
        let core = name.trim_start_matches(['v', 'V']);
        let core = core.split(['-', '+']).next()?;
        let parts: Option<Vec<u64>> = core.split('.').map(|part| part.parse().ok()).collect();
        parts.filter(|parts| !parts.is_empty())
    }
    match (version(a), version(b)) {
        (Some(x), Some(y)) => y.cmp(&x).then_with(|| {
            // A pre-release (`-rc1`) comes after its release.
            let pre = |name: &str| name.contains('-');
            pre(a).cmp(&pre(b)).then_with(|| crate::text::natural_cmp(b, a))
        }),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => crate::text::natural_cmp(a, b),
    }
}

/// Lines added and removed; `None` for a binary file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct LineCount {
    pub added: u32,
    pub removed: u32,
}

/// Where a working tree item belongs, in the order the list shows the groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkingGroup {
    Conflict,
    Staged,
    /// Staged, then changed again in the work tree.
    Partial,
    Unstaged,
    Untracked,
}

/// One changed path of `git status`, with the line counts of each side.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkingChange {
    /// `X` and `Y` of `git status --porcelain`: index side, work tree side.
    pub index: char,
    pub worktree: char,
    pub staged_lines: Option<LineCount>,
    pub unstaged_lines: Option<LineCount>,
    pub binary: bool,
    pub renamed_from: Option<String>,
}

impl WorkingChange {
    pub fn conflict(&self) -> bool {
        CONFLICTS.contains(&format!("{}{}", self.index, self.worktree).as_str())
    }
    pub fn group(&self) -> WorkingGroup {
        let staged = self.index != ' ' && self.index != '?';
        let unstaged = self.worktree != ' ' && self.worktree != '?';
        if self.conflict() {
            WorkingGroup::Conflict
        } else if self.index == '?' {
            WorkingGroup::Untracked
        } else if staged && unstaged {
            WorkingGroup::Partial
        } else if staged {
            WorkingGroup::Staged
        } else {
            WorkingGroup::Unstaged
        }
    }
    /// What Git did to the path, in words: the index side when staged, else the work tree side.
    pub fn kind(&self) -> String {
        let code = if self.index != ' ' && self.index != '?' { self.index } else { self.worktree };
        match code {
            _ if self.conflict() => t!("xung đột"),
            'M' => t!("sửa"),
            'A' => t!("thêm"),
            'D' => t!("xóa"),
            'R' => t!("đổi tên"),
            'C' => t!("sao chép"),
            'T' => t!("đổi loại"),
            '?' => t!("mới"),
            _ => code.to_string(),
        }
    }
}

/// `git diff --numstat -z` → path → line count (`None` for a binary file). A rename is keyed
/// by its new path.
pub fn parse_numstat(output: &str) -> std::collections::HashMap<String, Option<LineCount>> {
    let mut counts = std::collections::HashMap::new();
    let fields: Vec<&str> = output.split('\0').collect();
    let mut index = 0;
    while index < fields.len() {
        let field = fields[index];
        index += 1;
        let mut parts = field.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let path = if path.is_empty() {
            // A rename: the old and the new path follow as their own fields.
            index += 2;
            fields.get(index - 1).copied().unwrap_or_default()
        } else {
            path
        };
        let count = match (added.parse(), removed.parse()) {
            (Ok(added), Ok(removed)) => Some(LineCount { added, removed }),
            _ => None,
        };
        counts.insert(path.to_string(), count);
    }
    counts
}

/// Lines of a new, untracked file; `None` when it looks binary or is too large to count cheaply.
fn untracked_lines(path: &Path) -> Option<LineCount> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 2_000_000 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let lines = bytecount_lines(&bytes);
    Some(LineCount { added: lines, removed: 0 })
}

fn bytecount_lines(bytes: &[u8]) -> u32 {
    let newlines = bytes.iter().filter(|byte| **byte == b'\n').count() as u32;
    newlines + u32::from(!bytes.is_empty() && !bytes.ends_with(b"\n"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InspectKind {
    Tags,
    Working,
    Stash,
    Reflog,
    Worktrees,
    Submodules,
    Conflicts,
}

impl InspectKind {
    pub const ALL: [InspectKind; 7] = [
        InspectKind::Tags,
        InspectKind::Working,
        InspectKind::Stash,
        InspectKind::Reflog,
        InspectKind::Worktrees,
        InspectKind::Submodules,
        InspectKind::Conflicts,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            InspectKind::Tags => "tags",
            InspectKind::Working => "working",
            InspectKind::Stash => "stash",
            InspectKind::Reflog => "reflog",
            InspectKind::Worktrees => "worktrees",
            InspectKind::Submodules => "submodules",
            InspectKind::Conflicts => "conflicts",
        }
    }
    pub fn parse(value: &str) -> Option<InspectKind> {
        InspectKind::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectData {
    pub root: PathBuf,
    pub kind: InspectKind,
    pub items: Vec<InspectItem>,
    pub read_at: String,
    pub branch: String,
    /// Changed paths of the work tree (Stash only, read with the stashes): what a new stash
    /// would take, and what an applied one may collide with.
    pub working: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub root: PathBuf,
    pub from: String,
    pub to: String,
    pub from_sha: String,
    pub to_sha: String,
    pub data: CommitData,
}

const LONG: u64 = 30_000;

pub fn commit_sha(root: &Path, reference: &str) -> Result<String> {
    if reference.is_empty() || reference.starts_with('-') || reference.chars().any(|c| (c as u32) < 0x20) {
        return Err(Error::refused(t!("Ref không hợp lệ.")));
    }
    git(root, &["rev-parse", "--verify", "--end-of-options", &format!("{reference}^{{commit}}")])
}

pub fn compare_refs(root: &Path, from: &str, to: &str) -> Result<Comparison> {
    let from_sha = commit_sha(root, from)?;
    let to_sha = commit_sha(root, to)?;
    let output = git_limited(
        root,
        &["diff", "--no-ext-diff", "--no-textconv", "--name-status", "-z", "--find-renames", &from_sha, &to_sha, "--"],
        LONG,
        4_000_000,
        Overflow::Error,
    )?;
    let files = parse_changed_files(&output)?;
    let data = CommitData {
        root: root.to_path_buf(),
        sha: to_sha.clone(),
        short_sha: to_sha.chars().take(8).collect(),
        subject: format!("{from} → {to}"),
        author: t!("So sánh hai ref"),
        email: String::new(),
        date: String::new(),
        parents: vec![from_sha.clone()],
        body: format!("{from} ({from_sha})\n→ {to} ({to_sha})"),
        files,
    };
    Ok(Comparison { root: root.to_path_buf(), from: from.into(), to: to.into(), from_sha, to_sha, data })
}

pub fn comparison_diff(comparison: &Comparison, index: usize, word: bool) -> Result<FileDiff> {
    let Some(file) = comparison.data.files.get(index) else { return Err(Error::refused(t!("File không nằm trong so sánh."))) };
    // SHA snapshots keep the file list and the diff consistent if the refs move meanwhile.
    let mut args = vec!["--literal-pathspecs", "diff", "--no-color", "--no-ext-diff", "--no-textconv", "--find-renames", "--unified=3"];
    if word {
        args.push("--word-diff=plain");
    }
    args.extend([comparison.from_sha.as_str(), comparison.to_sha.as_str(), "--"]);
    let paths = diff_paths(file);
    args.extend(paths.iter().map(String::as_str));
    Ok(parse_diff(&git_limited(&comparison.root, &args, LONG, 4_000_000, Overflow::Error)?, file))
}

pub fn parse_worktrees(output: &str) -> Vec<WorktreeInfo> {
    let mut trees: Vec<WorktreeInfo> = Vec::new();
    for field in output.split('\0') {
        if let Some(path) = field.strip_prefix("worktree ") {
            trees.push(WorktreeInfo { path: path.to_string(), ..WorktreeInfo::default() });
        } else if let Some(current) = trees.last_mut() {
            if let Some(sha) = field.strip_prefix("HEAD ") {
                current.sha = sha.to_string();
            }
            if let Some(branch) = field.strip_prefix("branch refs/heads/") {
                current.branch = branch.to_string();
            }
            if field == "bare" {
                current.bare = true;
            }
            if field.starts_with("locked") {
                current.locked = true;
            }
        }
    }
    trees
}

pub fn worktree_info(root: &Path) -> Result<Vec<WorktreeInfo>> {
    Ok(parse_worktrees(&git_read(root, &["worktree", "list", "--porcelain", "-z"])?))
}

const CONFLICTS: [&str; 7] = ["DD", "AU", "UD", "UA", "DU", "AA", "UU"];

fn file_stamp(path: &Path) -> Option<String> {
    let info = std::fs::symlink_metadata(path).ok()?;
    let modified = info.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{}/{}", info.len(), modified.as_nanos()))
}

pub fn working_items(root: &Path, selected: Option<&str>) -> Result<Vec<InspectItem>> {
    // Line counts of both sides; an unborn branch has no HEAD to compare the index with.
    let numstat = |cached: bool| -> Result<std::collections::HashMap<String, Option<LineCount>>> {
        let mut args = vec!["--no-optional-locks", "diff", "--numstat", "-z", "--no-ext-diff", "--no-color"];
        if cached {
            args.push("--cached");
        }
        args.push("--");
        if let Some(selected) = selected {
            args.push(selected);
        }
        Ok(git_limited(root, &args, LONG, 4_000_000, Overflow::Error).map(|output| parse_numstat(&output)).unwrap_or_default())
    };
    let (output, unstaged_counts, staged_counts) = std::thread::scope(|scope| {
        let unstaged = super::runner::spawn(scope, || numstat(false));
        let staged = super::runner::spawn(scope, || numstat(true));
        let output = git_limited(root, &["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all"], LONG, 4_000_000, Overflow::Error);
        (output, joined(unstaged), joined(staged))
    });
    let (output, unstaged_counts, staged_counts) = (output?, unstaged_counts?, staged_counts?);
    let fields: Vec<&str> = output.split('\0').collect();
    let mut items = Vec::new();
    // The branch a merge in progress brings in, read once for the first conflicted file.
    let mut merging: Option<String> = None;
    let mut i = 0;
    while i < fields.len() && !fields[i].is_empty() {
        let field = fields[i];
        let code: String = field.chars().take(2).collect();
        let name: String = field.chars().skip(3).collect();
        let old = if code.contains('R') || code.contains('C') {
            i += 1;
            fields.get(i).map(|value| value.to_string())
        } else {
            None
        };
        i += 1;
        if selected.is_some_and(|selected| selected != name) {
            continue;
        }
        let conflict = CONFLICTS.contains(&code.as_str());
        let first = code.chars().next().unwrap_or(' ');
        let mut lines = vec![format!("File: {name}"), t!("Trạng thái index / working tree: {0}", code)];
        if let Some(old) = &old {
            lines.push(t!("Tên cũ: {0}", old));
        }
        if conflict {
            lines.push(t!("XUNG ĐỘT · cần xử lý và stage trước khi tiếp tục."));
            let theirs = merging.get_or_insert_with(|| super::status::merge_message_source(root).unwrap_or_default());
            lines.extend(conflict_excerpt(&root.join(&name), theirs));
        }
        let mut codes = code.chars();
        let (index_code, worktree_code) = (codes.next().unwrap_or(' '), codes.next().unwrap_or(' '));
        let side =
            |counts: &std::collections::HashMap<String, Option<LineCount>>, changed: bool| if changed { counts.get(&name).copied().flatten() } else { None };
        let untracked = index_code == '?';
        let staged_side = index_code != ' ' && !untracked;
        let unstaged_side = worktree_code != ' ' && !untracked;
        let change = WorkingChange {
            index: index_code,
            worktree: worktree_code,
            staged_lines: side(&staged_counts, staged_side),
            unstaged_lines: if untracked { untracked_lines(&root.join(&name)) } else { side(&unstaged_counts, unstaged_side) },
            binary: (staged_side && staged_counts.get(&name).is_some_and(Option::is_none))
                || (unstaged_side && unstaged_counts.get(&name).is_some_and(Option::is_none)),
            renamed_from: old.clone(),
        };
        let count = |lines: Option<LineCount>| lines.map(|l| format!("+{} −{}", l.added, l.removed)).unwrap_or_else(|| "—".into());
        if staged_side {
            lines.push(t!("Đã stage ({0}): {1}", change.kind(), count(change.staged_lines)));
        }
        if unstaged_side {
            lines.push(t!("Chưa stage: {0}", count(change.unstaged_lines)));
        }
        if untracked {
            lines.push(t!("File mới, chưa theo dõi: {0}", count(change.unstaged_lines)));
        }
        if change.binary {
            lines.push(t!("File nhị phân: không đếm dòng."));
        }
        if change.group() == WorkingGroup::Partial {
            lines.push(t!("Một phần đã stage: commit chỉ lấy phần staged (v đổi phía diff)."));
        }
        items.push(InspectItem {
            id: name.clone(),
            path: Some(name.clone()),
            stamp: Some(file_stamp(&root.join(&name)).unwrap_or_else(|| "deleted".into())),
            label: format!("{code} {name}"),
            staged: first != ' ' && first != '?',
            conflict,
            lines,
            change: Some(change),
            ..InspectItem::default()
        });
    }
    // Conflicts first, then staged, partly staged, unstaged and new files, as the list groups them.
    items.sort_by_key(|item| item.change.as_ref().map(WorkingChange::group));
    Ok(items)
}

/// `On dev: message` / `WIP on dev: abc123 subject` → `("dev", "message")`.
pub fn stash_subject(subject: &str) -> (String, String) {
    let rest = subject.strip_prefix("WIP on ").or_else(|| subject.strip_prefix("On ")).unwrap_or(subject);
    match rest.split_once(": ") {
        Some((branch, message)) if rest.len() != subject.len() => (branch.to_string(), message.to_string()),
        _ => (String::new(), subject.to_string()),
    }
}

/// The untracked files of stash commits already read, by the SHA of their untracked commit.
static UNTRACKED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Vec<String>>>> = std::sync::LazyLock::new(Default::default);

/// Stash ref → its files, untracked ones included, in two Git calls whatever the number of
/// stashes: the tracked files with each stash's parents, then the untracked commits (the third
/// parent `git stash -u` records) together.
/// Stash ref → (tracked files, untracked files).
type StashFiles = std::collections::HashMap<String, (Vec<String>, Vec<String>)>;

fn stash_files(root: &Path) -> Result<StashFiles> {
    let listing = git_limited(root, &["stash", "list", "--name-only", "--format=%x1e%gd%x00%P"], LONG, 4_000_000, Overflow::Error)?;
    let records = parse_records(&listing);
    // A stash commit never changes: its untracked files are read once, then remembered.
    let mut extra = UNTRACKED.lock().unwrap_or_else(|poison| poison.into_inner()).clone();
    let untracked: Vec<String> = records.iter().filter_map(|(_, parents, _)| parents.get(2).cloned()).filter(|sha| !extra.contains_key(sha)).collect();
    if !untracked.is_empty() {
        let mut args = vec!["log", "--no-walk=unsorted", "--name-only", "--format=%x1e%H%x00"];
        args.extend(untracked.iter().map(String::as_str));
        args.push("--");
        let output = git_limited(root, &args, LONG, 4_000_000, Overflow::Error)?;
        let read: std::collections::HashMap<String, Vec<String>> = parse_records(&output).into_iter().map(|(sha, _, files)| (sha, files)).collect();
        let mut cache = UNTRACKED.lock().unwrap_or_else(|poison| poison.into_inner());
        if cache.len() > 512 {
            cache.clear();
        }
        cache.extend(read.clone());
        extra.extend(read);
    }
    Ok(records
        .into_iter()
        .map(|(reference, parents, files)| {
            let untracked = parents
                .get(2)
                .and_then(|sha| extra.get(sha))
                .map(|more| more.iter().filter(|file| !files.contains(file)).cloned().collect())
                .unwrap_or_default();
            (reference, (files, untracked))
        })
        .collect())
}

/// `\x1e<name>\0<parents>\n<file>\n…` records → `(name, parents, files)`.
fn parse_records(output: &str) -> Vec<(String, Vec<String>, Vec<String>)> {
    output
        .split('\u{1e}')
        .filter_map(|record| {
            let mut lines = record.lines();
            let head = lines.next()?.trim();
            let (name, parents) = head.split_once('\0').unwrap_or((head, ""));
            let files = lines.map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect();
            (!name.is_empty()).then(|| (name.to_string(), parents.split_whitespace().map(str::to_string).collect(), files))
        })
        .collect()
}

fn same_location(a: &Path, b: &Path) -> bool {
    if cfg!(windows) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
}

pub fn inspect(root: &Path, kind: InspectKind) -> Result<InspectData> {
    // The branch name alongside the items: separate Git reads, run at once.
    let (listed, working) = std::thread::scope(|scope| {
        let working = super::runner::spawn(scope, || if kind == InspectKind::Stash { working_paths(root) } else { Ok(Vec::new()) });
        (branch_and_items(root, kind), joined(working))
    });
    let ((branch, mut items), working) = (listed?, working?);
    if kind == InspectKind::Stash {
        let changed: std::collections::HashSet<&str> = working.iter().map(String::as_str).collect();
        for info in items.iter_mut().filter_map(|item| item.stash.as_mut()) {
            info.overlap = info.files.iter().chain(info.untracked.iter()).filter(|file| changed.contains(file.as_str())).cloned().collect();
        }
    }
    Ok(InspectData { root: root.to_path_buf(), kind, items, branch: if branch.is_empty() { "(detached)".into() } else { branch }, read_at: now_iso(), working })
}

/// The current branch and the items of `kind`, read side by side.
fn read_branch_and_items(root: &Path, kind: InspectKind) -> Result<(String, Vec<InspectItem>)> {
    let (branch, items) = std::thread::scope(|scope| {
        let branch = super::runner::spawn(scope, || git(root, &["branch", "--show-current"]));
        (joined(branch), inspect_items(root, kind))
    });
    Ok((branch?, items?))
}

/// Tags and stashes depend only on refs, `HEAD` and (stashes) the stash reflog: opening the Tag
/// or Stash page again reuses the last answer while none of those files changed
/// ([`super::fingerprint`]), which saves three or four Git processes each time. The work tree
/// paths of the Stash page are always read again. The items hold translated text, so the
/// language is part of the key.
fn branch_and_items(root: &Path, kind: InspectKind) -> Result<(String, Vec<InspectItem>)> {
    let layout = match kind {
        InspectKind::Tags | InspectKind::Stash => super::fingerprint::layout(root),
        _ => None,
    };
    let Some(layout) = layout else { return read_branch_and_items(root, kind) };
    let key = format!("inspect\u{0}{}\u{0}{:?}", kind.as_str(), crate::i18n::language());
    let extra = if kind == InspectKind::Stash { vec![layout.common_dir.join("logs").join("refs").join("stash")] } else { Vec::new() };
    super::fingerprint::graph_with(&layout, root, &key, &extra, || read_branch_and_items(root, kind))
}

/// Every changed path of the work tree (staged, unstaged, untracked), one `git status` call.
pub fn working_paths(root: &Path) -> Result<Vec<String>> {
    // The same read as the status pass, shared with it when both ask at once.
    Ok(super::status::read_working_state(root)?.paths)
}

/// `git status --porcelain=v1 -z` → paths; a rename or copy is listed by its new path.
pub fn parse_status_paths(output: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut fields = output.split('\0');
    while let Some(field) = fields.next() {
        if field.len() < 4 {
            continue;
        }
        let code = field.as_bytes()[0];
        paths.push(field[3..].to_string());
        if code == b'R' || code == b'C' {
            fields.next();
        }
    }
    paths
}

fn inspect_items(root: &Path, kind: InspectKind) -> Result<Vec<InspectItem>> {
    let mut items: Vec<InspectItem> = Vec::new();
    match kind {
        InspectKind::Working | InspectKind::Conflicts => {
            items = working_items(root, None)?;
            if kind == InspectKind::Conflicts {
                items.retain(|item| item.conflict);
            }
        }
        InspectKind::Tags => {
            // The tags, which of them HEAD contains and the newest of those, at once; without a
            // HEAD (unborn branch) the last two fail and are empty.
            let (tags, contained, described) = std::thread::scope(|scope| {
                let contained = super::runner::spawn(scope, || git(root, &["tag", "--merged", "HEAD"]).unwrap_or_default());
                // `v1.2.0-3-gabc`: the newest tag HEAD contains, 3 commits ago.
                let described = super::runner::spawn(scope, || git(root, &["describe", "--tags", "--long", "HEAD"]).unwrap_or_default());
                (read_tags(root), joined(contained), joined(described))
            });
            let mut tags = tags?;
            tags.sort_by(|a, b| version_order(&a.name, &b.name));
            let contained: std::collections::HashSet<String> = contained.lines().map(str::to_string).collect();
            let nearest = described.rsplitn(3, '-').collect::<Vec<_>>();
            let (nearest_name, nearest_distance) =
                if nearest.len() == 3 { (nearest[2].to_string(), nearest[1].parse::<u32>().ok()) } else { (String::new(), None) };
            for tag in tags {
                let info = TagInfo {
                    kind: tag.kind.as_str().to_string(),
                    date: tag.date.clone(),
                    tagger: tag.tagger.clone(),
                    subject: tag.subject.clone(),
                    contained: contained.contains(&tag.name),
                    head_distance: if tag.name == nearest_name { nearest_distance } else { None },
                };
                let mut lines = vec![
                    format!("Tag: {}", tag.name),
                    t!("Loại: {0}", tag.kind.as_str()),
                    format!("Commit: {}", tag.sha),
                    t!("Đối tượng: {0}", tag.object_sha),
                    t!("Người tạo: {0}", if tag.tagger.is_empty() { "—" } else { &tag.tagger }),
                    t!("Ngày: {0}", if tag.date.is_empty() { "—" } else { &tag.date }),
                    tag.subject.clone(),
                    if info.contained { t!("Nằm trong lịch sử HEAD") } else { t!("Không nằm trong lịch sử HEAD") },
                ];
                if let Some(distance) = info.head_distance {
                    lines.push(if distance == 0 {
                        t!("HEAD đang ở đúng tag này")
                    } else {
                        t!("Tag gần HEAD nhất · HEAD đi trước {0} commit", distance)
                    });
                }
                lines.push(t!("c thay đổi từ tag trước · n tag mới ở HEAD · b tạo branch · p push · d xóa local · X xóa trên remote"));
                items.push(InspectItem {
                    id: tag.name.clone(),
                    label: format!("{} · {} · {}", tag.name, tag.kind.as_str(), &tag.sha[..8]),
                    lines,
                    sha: Some(tag.sha),
                    object_sha: Some(tag.object_sha),
                    tag: Some(info),
                    ..InspectItem::default()
                });
            }
        }
        InspectKind::Stash | InspectKind::Reflog => {
            let format = "--format=%H%x00%gd%x00%gs%x00%aI%x00%an%x00";
            let args: Vec<&str> = if kind == InspectKind::Stash { vec!["stash", "list", format] } else { vec!["reflog", "--all", "--max-count=300", format] };
            // The files of every stash alongside the list (Stash only).
            let (output, files) = std::thread::scope(|scope| {
                let files = super::runner::spawn(scope, || if kind == InspectKind::Stash { stash_files(root) } else { Ok(std::collections::HashMap::new()) });
                (git_limited(root, &args, LONG, 4_000_000, Overflow::Error), joined(files))
            });
            let (output, files) = (output?, files?);
            let fields: Vec<&str> = output.split('\0').collect();
            let mut i = 0;
            while i + 4 < fields.len() {
                let sha = fields[i].strip_prefix("\r\n").or_else(|| fields[i].strip_prefix('\n')).unwrap_or(fields[i]).to_string();
                let (reference, subject, date, author) = (fields[i + 1], fields[i + 2], fields[i + 3], fields[i + 4]);
                i += 5;
                if !is_sha(&sha) {
                    continue;
                }
                if kind == InspectKind::Stash {
                    let (branch, message) = stash_subject(subject);
                    let (tracked, untracked) = files.get(reference).cloned().unwrap_or_default();
                    let changed: Vec<String> = tracked.iter().chain(untracked.iter()).cloned().collect();
                    let mut lines = vec![
                        format!("Stash: {reference}"),
                        t!("Nhánh lúc lưu: {0}", if branch.is_empty() { "—" } else { &branch }),
                        format!("Message: {message}"),
                        t!("Ngày: {0}", date),
                        t!("Tác giả: {0}", author),
                        format!("Commit: {sha}"),
                        t!("File ({0}):", changed.len()),
                    ];
                    lines.extend(changed.iter().take(200).map(|file| format!("  {file}")));
                    lines.push(t!("a áp dụng · p áp dụng rồi xóa · b tạo branch · d xóa · Enter xem diff"));
                    items.push(InspectItem {
                        id: reference.to_string(),
                        label: t!("{0} · {1} · {2} file", reference, message, changed.len()),
                        lines,
                        sha: Some(sha),
                        stamp: Some(date.to_string()),
                        stash: Some(StashInfo {
                            branch,
                            message,
                            date: date.to_string(),
                            author: author.to_string(),
                            files: tracked,
                            untracked,
                            overlap: Vec::new(),
                        }),
                        ..InspectItem::default()
                    });
                    continue;
                }
                items.push(InspectItem {
                    id: reference.to_string(),
                    label: format!("{reference} {} {subject}", &sha[..8]),
                    lines: vec![format!("Ref: {reference}"), format!("Commit: {sha}"), t!("Ngày: {0}", date), t!("Tác giả: {0}", author), subject.to_string()],
                    sha: Some(sha),
                    ..InspectItem::default()
                });
            }
        }
        InspectKind::Worktrees => {
            for tree in worktree_info(root)? {
                let branch = if tree.branch.is_empty() { "(detached)".to_string() } else { tree.branch.clone() };
                items.push(InspectItem {
                    id: tree.path.clone(),
                    path: Some(tree.path.clone()),
                    sha: Some(tree.sha.clone()),
                    label: format!("{branch} · {}", tree.path),
                    lines: vec![
                        t!("Đường dẫn: {0}", tree.path),
                        format!("Branch: {branch}"),
                        format!("HEAD: {}", tree.sha),
                        if tree.locked { t!("Đã khóa") } else { String::new() },
                        if tree.bare { "Bare repository".into() } else { String::new() },
                    ],
                    ..InspectItem::default()
                });
            }
        }
        InspectKind::Submodules => {
            let output = git_read(root, &["ls-files", "--stage", "-z"])?;
            for field in output.split('\0') {
                let Some(rest) = field.strip_prefix("160000 ") else { continue };
                let Some((sha, rest)) = rest.split_once(' ') else { continue };
                let Some(name) = rest.strip_prefix("0\t") else { continue };
                if sha.is_empty() || !sha.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) || name.is_empty() {
                    continue;
                }
                let absolute = root.join(name);
                if !absolute.starts_with(root) || absolute == root || name.split(['/', '\\']).any(|part| part == "..") {
                    continue;
                }
                let mut state = t!("Chưa khởi tạo");
                if let Ok(top) = git(&absolute, &["rev-parse", "--show-toplevel"])
                    && same_location(&PathBuf::from(&top), &absolute)
                    && let (Ok(head), Ok(short)) = (git(&absolute, &["rev-parse", "HEAD"]), git(&absolute, &["status", "--short"]))
                {
                    state = format!("{head}\n{short}");
                }
                items.push(InspectItem {
                    id: name.to_string(),
                    path: Some(name.to_string()),
                    sha: Some(sha.to_string()),
                    label: format!("{name} · {}", sha.chars().take(8).collect::<String>()),
                    lines: vec![format!("Submodule: {name}"), format!("SHA trong index: {sha}"), state],
                    ..InspectItem::default()
                });
            }
        }
    }
    Ok(items)
}

pub fn inspect_diff(root: &Path, kind: InspectKind, id: &str, sha: Option<&str>, staged: bool) -> Result<String> {
    match kind {
        InspectKind::Stash => {
            let Some(sha) = sha.filter(|sha| is_sha(sha)) else { return Err(Error::refused(t!("SHA stash không hợp lệ."))) };
            git_limited(
                root,
                &["stash", "show", "--patch", "--include-untracked", "--no-color", "--no-ext-diff", "--no-textconv", sha],
                LONG,
                4_000_000,
                Overflow::Error,
            )
        }
        InspectKind::Working | InspectKind::Conflicts => {
            let items = working_items(root, Some(id))?;
            let Some(item) = items.iter().find(|item| item.id == id) else {
                return Err(Error::refused(t!("File đã thay đổi hoặc không còn trong working tree.")));
            };
            if item.label.starts_with("??") {
                let location = root.join(id);
                let info = std::fs::symlink_metadata(&location)?;
                if !info.is_file() || info.len() > 1_000_000 {
                    return Ok(t!("File chưa theo dõi là thư mục/symlink hoặc vượt giới hạn preview 1 MiB."));
                }
                let data = std::fs::read(&location)?;
                return Ok(if data.contains(&0) { t!("BINARY · file chưa theo dõi") } else { String::from_utf8_lossy(&data).into_owned() });
            }
            let mut args = vec!["--literal-pathspecs", "diff", "--no-color", "--no-ext-diff", "--no-textconv"];
            if staged {
                args.push("--cached");
            }
            args.extend(["--", id]);
            git_limited(root, &args, LONG, 4_000_000, Overflow::Error)
        }
        _ => Ok(String::new()),
    }
}

/// What a conflicted file holds: which key keeps which side, how many conflict blocks, and the
/// first block with both sides. `theirs` names the branch being merged in (empty when unknown).
pub fn conflict_excerpt(location: &Path, theirs: &str) -> Vec<String> {
    let theirs = if theirs.is_empty() { "theirs".to_string() } else { format!("{theirs} (theirs)") };
    let mut lines = vec![t!("o giữ bản HEAD (ours) · t giữ bản {0} · e sửa tay rồi s stage", theirs)];
    let Ok(info) = std::fs::metadata(location) else { return lines };
    if !info.is_file() || info.len() > 1_000_000 {
        return lines;
    }
    let Ok(data) = std::fs::read(location) else { return lines };
    if data.contains(&0) {
        lines.push(t!("File nhị phân: chọn o hoặc t."));
        return lines;
    }
    let text = String::from_utf8_lossy(&data);
    let (mut blocks, mut first): (usize, Vec<String>) = (0, Vec::new());
    let mut side: Option<&str> = None;
    let mut shown = (0usize, 0usize);
    for (number, line) in text.lines().enumerate() {
        if line.starts_with("<<<<<<<") {
            blocks += 1;
            side = Some("ours");
            if blocks == 1 {
                first.push(t!("Khối 1, dòng {0}:", number + 1));
            }
        } else if line.starts_with("=======") && side.is_some() {
            side = Some("theirs");
        } else if line.starts_with(">>>>>>>") && side.is_some() {
            side = None;
        } else if line.starts_with("|||||||") && side.is_some() {
            side = Some("base");
        } else if blocks == 1
            && let Some(current) = side
        {
            let fit: String = line.chars().take(70).collect();
            match current {
                "ours" if shown.0 < 5 => {
                    shown.0 += 1;
                    first.push(format!("  HEAD  │ {fit}"));
                }
                "theirs" if shown.1 < 5 => {
                    shown.1 += 1;
                    first.push(format!("  merge │ {fit}"));
                }
                _ => {}
            }
        }
    }
    if blocks > 0 {
        lines.push(t!("{0} khối xung đột trong file.", blocks));
        lines.extend(first);
    } else {
        lines.push(t!("Không còn dấu <<<<<<< trong file: nếu đã sửa xong, s để stage."));
    }
    lines
}

/// A file from the working-tree inspector as a [`ChangedFile`] for the diff renderer.
pub fn working_file(item: &InspectItem) -> ChangedFile {
    ChangedFile { path: item.path.clone().unwrap_or_default(), old_path: None, status: item.label.chars().take(2).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_conflict_excerpt_names_both_sides_and_shows_the_first_block() {
        let dir = std::env::temp_dir().join(format!("kapygit-excerpt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.txt");
        std::fs::write(&file, "a\n<<<<<<< HEAD\ntimeout=30\n=======\ntimeout=20\n>>>>>>> 1234abcd\nb\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> 1234abcd\n")
            .unwrap();
        let lines = conflict_excerpt(&file, "feature/login");
        assert!(lines[0].contains("feature/login (theirs)"), "{lines:?}");
        assert!(lines.iter().any(|line| line.contains('2') && line.contains("khối")), "{lines:?}");
        assert!(lines.iter().any(|line| line.contains("dòng 2")), "{lines:?}");
        assert!(lines.contains(&"  HEAD  │ timeout=30".to_string()) && lines.contains(&"  merge │ timeout=20".to_string()), "{lines:?}");
        assert!(!lines.iter().any(|line| line.ends_with("│ x")), "only the first block: {lines:?}");
        std::fs::write(&file, "resolved\n").unwrap();
        assert!(conflict_excerpt(&file, "").iter().any(|line| line.contains("s để stage")));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn tags_sort_newest_version_first_with_pre_releases_after_their_release() {
        let mut names = vec!["v1.9.2", "notes", "v1.10.0", "v1.10.0-rc1", "v2.0.0", "alpha", "1.0"];
        names.sort_by(|a, b| version_order(a, b));
        assert_eq!(names, vec!["v2.0.0", "v1.10.0", "v1.10.0-rc1", "v1.9.2", "1.0", "alpha", "notes"]);
    }

    #[test]
    fn numstat_counts_lines_keeps_binary_unknown_and_keys_renames_by_the_new_path() {
        let counts = parse_numstat("3\t1\tsrc/a.rs\0-\t-\tlogo.png\u{0}10\t2\t\0old.txt\0new.txt\0");
        assert_eq!(counts["src/a.rs"], Some(LineCount { added: 3, removed: 1 }));
        assert_eq!(counts["logo.png"], None);
        assert_eq!(counts["new.txt"], Some(LineCount { added: 10, removed: 2 }));
        assert!(!counts.contains_key("old.txt"));
        assert!(parse_numstat("").is_empty());
        let change = |index, worktree| WorkingChange { index, worktree, ..WorkingChange::default() };
        assert_eq!(change('M', ' ').group(), WorkingGroup::Staged);
        assert_eq!(change('M', 'M').group(), WorkingGroup::Partial);
        assert_eq!(change(' ', 'M').group(), WorkingGroup::Unstaged);
        assert_eq!(change('?', '?').group(), WorkingGroup::Untracked);
        assert_eq!(change('U', 'U').group(), WorkingGroup::Conflict);
        assert_eq!(bytecount_lines(b"a\nb"), 2);
        assert_eq!(bytecount_lines(b"a\nb\n"), 2);
    }

    #[test]
    fn parses_worktree_porcelain() {
        let trees =
            parse_worktrees("worktree /a\0HEAD 1111\0branch refs/heads/dev\0\0worktree /b\0HEAD 2222\0detached\0locked reason\0\0worktree /c\0bare\0\0");
        assert_eq!(trees.len(), 3);
        assert_eq!((trees[0].branch.as_str(), trees[0].sha.as_str()), ("dev", "1111"));
        assert!(trees[1].locked && trees[1].branch.is_empty());
        assert!(trees[2].bare);
        assert_eq!(InspectKind::parse("reflog"), Some(InspectKind::Reflog));
    }
}
