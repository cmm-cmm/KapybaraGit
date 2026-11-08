//! Read-only inspectors (tags, working tree, stash, reflog, worktrees, submodules, conflicts)
//! and ref comparison, ported from `src/git-inspect.ts`.

use super::graph::{ChangedFile, CommitData, FileDiff, diff_paths, parse_changed_files, parse_diff, read_tags};
use super::refs::is_sha;
use super::runner::{Overflow, git, git_limited, git_read};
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
    let output = git_limited(root, &["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all"], LONG, 4_000_000, Overflow::Error)?;
    let fields: Vec<&str> = output.split('\0').collect();
    let mut items = Vec::new();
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
        }
        items.push(InspectItem {
            id: name.clone(),
            path: Some(name.clone()),
            stamp: Some(file_stamp(&root.join(&name)).unwrap_or_else(|| "deleted".into())),
            label: format!("{code} {name}"),
            staged: first != ' ' && first != '?',
            conflict,
            lines,
            ..InspectItem::default()
        });
    }
    Ok(items)
}

fn same_location(a: &Path, b: &Path) -> bool {
    if cfg!(windows) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
}

pub fn inspect(root: &Path, kind: InspectKind) -> Result<InspectData> {
    let branch = git(root, &["branch", "--show-current"])?;
    let mut items: Vec<InspectItem> = Vec::new();
    match kind {
        InspectKind::Working | InspectKind::Conflicts => {
            items = working_items(root, None)?;
            if kind == InspectKind::Conflicts {
                items.retain(|item| item.conflict);
            }
        }
        InspectKind::Tags => {
            for tag in read_tags(root)? {
                items.push(InspectItem {
                    id: tag.name.clone(),
                    label: format!("{} · {} · {}", tag.name, tag.kind.as_str(), &tag.sha[..8]),
                    lines: vec![
                        format!("Tag: {}", tag.name),
                        t!("Loại: {0}", tag.kind.as_str()),
                        format!("Commit: {}", tag.sha),
                        t!("Đối tượng: {0}", tag.object_sha),
                        t!("Người tạo: {0}", if tag.tagger.is_empty() { "—" } else { &tag.tagger }),
                        t!("Ngày: {0}", if tag.date.is_empty() { "—" } else { &tag.date }),
                        tag.subject.clone(),
                    ],
                    sha: Some(tag.sha),
                    object_sha: Some(tag.object_sha),
                    ..InspectItem::default()
                });
            }
        }
        InspectKind::Stash | InspectKind::Reflog => {
            let format = "--format=%H%x00%gd%x00%gs%x00%aI%x00%an%x00";
            let args: Vec<&str> = if kind == InspectKind::Stash { vec!["stash", "list", format] } else { vec!["reflog", "--all", "--max-count=300", format] };
            let output = git_limited(root, &args, LONG, 4_000_000, Overflow::Error)?;
            let fields: Vec<&str> = output.split('\0').collect();
            let mut i = 0;
            while i + 4 < fields.len() {
                let sha = fields[i].strip_prefix("\r\n").or_else(|| fields[i].strip_prefix('\n')).unwrap_or(fields[i]).to_string();
                let (reference, subject, date, author) = (fields[i + 1], fields[i + 2], fields[i + 3], fields[i + 4]);
                i += 5;
                if !is_sha(&sha) {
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
    Ok(InspectData { root: root.to_path_buf(), kind, items, branch: if branch.is_empty() { "(detached)".into() } else { branch }, read_at: now_iso() })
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

/// A file from the working-tree inspector as a [`ChangedFile`] for the diff renderer.
pub fn working_file(item: &InspectItem) -> ChangedFile {
    ChangedFile { path: item.path.clone().unwrap_or_default(), old_path: None, status: item.label.chars().take(2).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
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
