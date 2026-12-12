//! Previewed working-tree and history operations (stage, commit, stash, cherry-pick, revert,
//! rebase, squash/fixup, bisect, continue/abort, worktrees, submodules, partial staging), ported
//! from `src/git-operations.ts`. Each plan carries a fingerprint of the index, working tree and
//! refs; execution prepares again and refuses when anything changed.

use super::inspect::{InspectKind, commit_sha, inspect, working_items, worktree_info};
use super::paths::{real_path, same_path};
use super::refs::is_sha;
use super::runner::{GitOptions, Overflow, git, git_limited, git_read, run};
use super::status::{is_protected_branch, status};
use crate::error::{Error, Result};
use crate::t;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What [`GitOperation::StashSave`] puts away.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StashMode {
    /// Every change, untracked files included; the work tree ends clean.
    #[default]
    All,
    /// Everything, but the staged part also stays in the index and work tree (`--keep-index`).
    KeepIndex,
    /// Only what is staged (`--staged`); unstaged edits stay.
    Staged,
    /// Only these paths (untracked ones included).
    Paths(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GitOperation {
    /// `git stash branch`: a new branch at the stash's base with the stash applied, then dropped.
    StashBranch {
        id: String,
        sha: String,
        name: String,
    },
    Stage {
        paths: Vec<String>,
    },
    Unstage {
        paths: Vec<String>,
    },
    Commit {
        message: String,
        /// Stage every change (`git add -A`) first; the preview lists what that takes in.
        #[serde(default)]
        all: bool,
        /// Replace the last commit (`--amend`); refused once that commit is on its upstream.
        #[serde(default)]
        amend: bool,
    },
    StashSave {
        message: String,
        /// What goes into the stash; everything (untracked files included) by default.
        #[serde(default)]
        mode: StashMode,
    },
    StashApply {
        id: String,
        sha: String,
    },
    StashPop {
        id: String,
        sha: String,
    },
    StashDrop {
        id: String,
        sha: String,
    },
    CherryPick {
        sha: String,
    },
    Revert {
        sha: String,
    },
    Rebase {
        sha: String,
    },
    /// Merges `sha` (a fetched upstream, named `from` in the message) into the checked-out branch.
    Merge {
        sha: String,
        from: String,
    },
    Squash {
        sha: String,
    },
    Fixup {
        sha: String,
    },
    Continue,
    Abort,
    Skip,
    BisectGood,
    BisectBad,
    BisectSkip,
    BisectReset,
    BisectStart {
        good: String,
        bad: String,
    },
    WorktreeAdd {
        location: String,
        branch: String,
    },
    WorktreeRemove {
        location: String,
    },
    SubmoduleUpdate {
        path: String,
    },
    StageHunk {
        path: String,
        hunk: usize,
    },
    StageLines {
        path: String,
        hunk: usize,
        first: usize,
        last: usize,
    },
}

impl GitOperation {
    pub fn label(&self) -> String {
        use GitOperation::*;
        match self {
            Stage { .. } => t!("Stage file đã chọn"),
            Unstage { .. } => t!("Bỏ stage file đã chọn"),
            Commit { all: true, amend: false, .. } => t!("Stage tất cả rồi commit"),
            Commit { amend: true, .. } => t!("Sửa commit cuối (amend)"),
            Commit { .. } => t!("Commit nội dung staged"),
            StashSave { mode: StashMode::KeepIndex, .. } => t!("Lưu stash, giữ phần đã stage"),
            StashSave { mode: StashMode::Staged, .. } => t!("Lưu stash chỉ phần đã stage"),
            StashSave { mode: StashMode::Paths(_), .. } => t!("Lưu stash các file đã chọn"),
            StashSave { .. } => t!("Lưu stash"),
            StashBranch { .. } => t!("Tạo branch từ stash"),
            StashApply { .. } => t!("Áp dụng stash"),
            StashPop { .. } => t!("Áp dụng và bỏ stash khi thành công"),
            StashDrop { .. } => t!("Xóa stash"),
            CherryPick { .. } => "Cherry-pick commit".into(),
            Revert { .. } => "Revert commit".into(),
            Rebase { .. } => t!("Rebase branch hiện tại"),
            Merge { .. } => t!("Merge upstream vào branch hiện tại"),
            Squash { .. } => t!("Squash commit vào commit trước"),
            Fixup { .. } => t!("Fixup commit vào commit trước"),
            Continue => t!("Tiếp tục workflow"),
            Abort => t!("Hủy workflow"),
            Skip => t!("Bỏ qua commit đang xử lý"),
            BisectStart { .. } => t!("Bắt đầu bisect"),
            BisectGood => t!("Đánh dấu good"),
            BisectBad => t!("Đánh dấu bad"),
            BisectSkip => t!("Bỏ qua bước bisect"),
            BisectReset => t!("Kết thúc bisect, quay lại branch ban đầu"),
            WorktreeAdd { .. } => t!("Tạo linked worktree"),
            WorktreeRemove { .. } => t!("Xóa linked worktree"),
            SubmoduleUpdate { .. } => t!("Khởi tạo/cập nhật submodule đã chọn"),
            StageHunk { .. } => t!("Stage hunk đã chọn"),
            StageLines { .. } => t!("Stage dải dòng đã chọn"),
        }
    }
    fn is_continuation(&self) -> bool {
        use GitOperation::*;
        matches!(self, Continue | Abort | Skip | BisectGood | BisectBad | BisectSkip | BisectReset)
    }
    fn is_staging(&self) -> bool {
        use GitOperation::*;
        matches!(self, Stage { .. } | Unstage { .. } | StageHunk { .. } | StageLines { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationPlan {
    pub root: PathBuf,
    pub branch: String,
    pub head: String,
    pub fingerprint: String,
    pub operation: GitOperation,
    pub lines: Vec<String>,
}

const LONG: u64 = 30_000;

fn git_input(root: &Path, args: &[&str], input: String, timeout_ms: u64, max_output: usize) -> Result<String> {
    run(
        root,
        args,
        &GitOptions { timeout: Duration::from_millis(timeout_ms), max_output, overflow: Overflow::Error, input: Some(input), ..GitOptions::default() },
    )
}

fn branch_during_operation(root: &Path, branch: &str) -> String {
    if branch != "(detached)" {
        return branch.to_string();
    }
    for name in ["rebase-merge/head-name", "rebase-apply/head-name", "BISECT_START"] {
        if let Ok(file) = git(root, &["rev-parse", "--git-path", name])
            && let Ok(value) = std::fs::read_to_string(root.join(file))
            && !value.trim().is_empty()
        {
            let value = value.trim();
            return value.strip_prefix("refs/heads/").unwrap_or(value).to_string();
        }
    }
    branch.to_string()
}

/// Git's C-quoting for `--stdin-paths`: keeps whitespace, newlines and UTF-8 bytes exact.
fn c_quote(path: &str) -> String {
    let mut out = String::from("\"");
    for byte in path.bytes() {
        if (32..127).contains(&byte) && byte != b'"' && byte != b'\\' {
            out.push(byte as char);
        } else {
            out.push_str(&format!("\\{byte:03o}"));
        }
    }
    out.push('"');
    out
}

fn fingerprint(root: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    let reads: [&[&str]; 5] = [
        &["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all"],
        &["ls-files", "--stage", "-z"],
        &["diff", "--no-ext-diff", "--no-textconv", "--binary"],
        &["diff", "--cached", "--no-ext-diff", "--no-textconv", "--binary"],
        &["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads/", "refs/stash"],
    ];
    for args in reads {
        let output = run(
            root,
            args,
            &GitOptions { timeout: Duration::from_millis(LONG), max_output: 8_000_000, overflow: Overflow::Error, raw: true, ..GitOptions::default() },
        )?;
        hash.update(output.as_bytes());
        hash.update(b"\0");
    }
    // Untracked files: regular files by content hash, symlinks by target, never content outside.
    let mut untracked: Vec<(String, bool, Option<String>)> = Vec::new();
    for item in working_items(root, None)?.into_iter().filter(|item| item.label.starts_with("??")) {
        let location = root.join(&item.id);
        let info = std::fs::symlink_metadata(&location)?;
        let link = if info.file_type().is_symlink() { std::fs::read_link(&location).ok().map(|target| target.to_string_lossy().into_owned()) } else { None };
        untracked.push((item.id, info.is_file(), link));
    }
    let regular: Vec<usize> = (0..untracked.len()).filter(|&i| untracked[i].1).collect();
    for batch in regular.chunks(128) {
        let input = batch.iter().map(|&i| c_quote(&untracked[i].0)).collect::<Vec<_>>().join("\n") + "\n";
        let output = git_input(root, &["hash-object", "--stdin-paths"], input, 120_000, 1_000_000)?;
        let hashes: Vec<&str> = output.lines().collect();
        if hashes.len() != batch.len() || hashes.iter().any(|value| !is_sha(value)) {
            return Err(Error::refused(t!("Không đọc đủ hash của file chưa theo dõi. Tải lại trước khi xác nhận.")));
        }
        for (&i, value) in batch.iter().zip(hashes) {
            untracked[i].2 = Some(value.to_string());
        }
    }
    for (path, _, content) in &untracked {
        hash.update(path.as_bytes());
        if let Some(content) = content {
            hash.update(content.as_bytes());
        }
    }
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

fn require_sha(sha: &str) -> Result<()> {
    if is_sha(sha) { Ok(()) } else { Err(Error::refused(t!("SHA commit không hợp lệ."))) }
}

pub fn writable_branch(root: &Path, protected: &[String]) -> Result<String> {
    let branch = branch_during_operation(root, &status(root)?.branch);
    if branch == "(detached)" || is_protected_branch(&branch, protected) {
        return Err(Error::refused(t!("{0}: chỉ đọc; chọn branch không được bảo vệ trước khi ghi.", branch)));
    }
    Ok(branch)
}

fn valid_paths(root: &Path, paths: &[String]) -> Result<()> {
    let items = working_items(root, None)?;
    if paths.is_empty() || paths.iter().any(|name| !items.iter().any(|item| &item.id == name)) {
        return Err(Error::refused(t!("Chỉ chọn file đang xuất hiện trong working tree. Tải lại trước khi thử.")));
    }
    Ok(())
}

fn absolute(location: &str) -> PathBuf {
    let path = PathBuf::from(location);
    let joined = if path.is_absolute() { path } else { std::env::current_dir().unwrap_or_default().join(path) };
    // Lexical normalization like path.resolve: drop `.` and fold `..`.
    let mut out = PathBuf::new();
    for part in joined.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// A commit subject longer than this reads badly in `git log --oneline` and on GitHub.
pub const SUBJECT_LIMIT: usize = 72;

/// Whether HEAD of `branch` is already on its upstream (amending it would rewrite shared history).
fn pushed(root: &Path, branch: &str) -> Result<bool> {
    let upstream = git(root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{branch}@{{upstream}}")]).unwrap_or_default();
    if upstream.is_empty() {
        return Ok(false);
    }
    Ok(git(root, &["merge-base", "--is-ancestor", "HEAD", &upstream]).is_ok())
}

/// The last commit subjects of HEAD, newest first and without repeats; empty before the first
/// commit.
pub fn recent_subjects(root: &Path) -> Vec<String> {
    let output = git(root, &["log", "-n", "30", "--format=%s", "HEAD", "--"]).unwrap_or_default();
    let mut subjects: Vec<String> = Vec::new();
    for subject in output.lines().map(str::trim).filter(|subject| !subject.is_empty()) {
        if !subjects.iter().any(|known| known == subject) {
            subjects.push(subject.to_string());
        }
    }
    subjects
}

/// A start for a commit message from the branch name: its ticket (`feature/ABC-12-x` →
/// `ABC-12: `) or its conventional type (`fix/login` → `fix: `); empty otherwise.
pub fn commit_prefix(branch: &str) -> String {
    let ticket = branch.split(['/', '_', '.']).find_map(|part| {
        let mut pieces = part.splitn(3, '-');
        let (key, number) = (pieces.next()?, pieces.next()?);
        let key_ok =
            key.len() >= 2 && key.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        (key_ok && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())).then(|| format!("{key}-{number}"))
    });
    if let Some(ticket) = ticket {
        return format!("{ticket}: ");
    }
    let kind = branch.split('/').next().unwrap_or("").to_lowercase();
    let kind = match kind.as_str() {
        "feature" | "feat" => "feat",
        "fix" | "bugfix" | "hotfix" | "bug" => "fix",
        "chore" | "docs" | "refactor" | "test" | "perf" | "ci" | "build" | "style" => kind.as_str(),
        _ => return String::new(),
    };
    if branch.contains('/') { format!("{kind}: ") } else { String::new() }
}

/// Checks the source of a [`GitOperation::Merge`] against the repository, not its label: `from`
/// must name a local branch or a remote-tracking branch of a configured remote that points at
/// `sha` right now, and the branch it stands for must not be protected. The bulk merge refuses
/// protected sources the same way.
fn merge_source(root: &Path, from: &str, sha: &str, protected: &[String]) -> Result<()> {
    let unknown = || Error::refused(t!("Nguồn merge {0} không phải nhánh local hay nhánh remote đã fetch. Tải lại rồi thử lại.", from));
    let remotes = git(root, &["remote"])?;
    // `origin/dev` names the branch `dev`; a remote name may itself contain `/`.
    let tracked = remotes
        .lines()
        .filter(|remote| !remote.is_empty())
        .filter_map(|remote| from.strip_prefix(remote).and_then(|rest| rest.strip_prefix('/')).filter(|branch| !branch.is_empty()))
        .max_by_key(|branch| std::cmp::Reverse(branch.len()));
    let (reference, branch) = match tracked {
        Some(branch) if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/{from}^{{commit}}")]).is_ok() => {
            (format!("refs/remotes/{from}"), branch)
        }
        _ if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{from}^{{commit}}")]).is_ok() => (format!("refs/heads/{from}"), from),
        _ => return Err(unknown()),
    };
    if is_protected_branch(branch, protected) {
        return Err(Error::refused(t!("{0} là nhánh PROTECTED (read only), chỉ được xem hoặc pull; không được làm nguồn merge.", from)));
    }
    if git(root, &["rev-parse", "--verify", &format!("{reference}^{{commit}}")])? != sha {
        return Err(Error::refused(t!("{0} không còn trỏ tới commit đã chọn. Tải lại rồi thử lại.", from)));
    }
    Ok(())
}

pub fn prepare_operation(root: &Path, operation: &GitOperation, protected: &[String]) -> Result<OperationPlan> {
    use GitOperation::*;
    let state = status(root)?;
    let branch = branch_during_operation(root, &state.branch);
    if is_protected_branch(&branch, protected) {
        return Err(Error::refused(t!("{0} là nhánh được bảo vệ (read only); chỉ xem hoặc pull.", branch)));
    }
    if branch == "(detached)" {
        return Err(Error::refused(t!("Detached HEAD: chuyển sang branch không được bảo vệ trước khi ghi.")));
    }
    let continuation = operation.is_continuation();
    if !state.operation.is_empty() && !continuation && !operation.is_staging() {
        return Err(Error::refused(t!("Đang có {0}. Hoàn tất hoặc hủy trước.", state.operation)));
    }
    if continuation && state.operation.is_empty() {
        return Err(Error::refused(t!("Không có Git workflow đang chờ để tiếp tục/hủy.")));
    }
    let head = git(root, &["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
    let mut lines = vec![
        format!("Repo: {}", root.display()),
        format!("Branch: {branch}"),
        t!("HEAD: {0}", if head.is_empty() { t!("(chưa có commit)") } else { head.clone() }),
        t!("Thao tác: {0}", operation.label()),
    ];
    match operation {
        Stage { paths } | Unstage { paths } => {
            valid_paths(root, paths)?;
            lines.extend(paths.iter().map(|name| format!("File: {name}")));
        }
        StageHunk { path, .. } | StageLines { path, .. } => {
            valid_paths(root, std::slice::from_ref(path))?;
            let patch = selected_patch(root, operation)?;
            git_input(root, &["apply", "--cached", "--check", "--unidiff-zero", "-"], patch.clone(), LONG, 1_000_000)?;
            lines.push(format!("File: {path}"));
            lines.push(patch);
        }
        Commit { message, all, amend } => {
            if message.trim().is_empty() || message.contains('\0') {
                return Err(Error::refused(t!("Cần message commit hợp lệ.")));
            }
            if *amend {
                if head.is_empty() {
                    return Err(Error::refused(t!("Chưa có commit nào để sửa.")));
                }
                if pushed(root, &branch)? {
                    return Err(Error::refused(t!("Commit cuối đã có trên upstream; không amend để khỏi viết lại lịch sử đã chia sẻ. Tạo commit mới.")));
                }
            }
            let staged = git_read(root, &["diff", "--cached", "--name-status"])?;
            let subject = message.lines().next().unwrap_or("");
            lines.push(format!("Message: {message}"));
            let length = subject.chars().count();
            if length > SUBJECT_LIMIT {
                lines.push(t!("Tiêu đề dài {0} ký tự; nên giữ trong {1}.", length, SUBJECT_LIMIT));
            }
            if *all {
                let everything = working_items(root, None)?;
                if everything.is_empty() {
                    return Err(Error::refused(t!("Working tree sạch, không có gì để commit.")));
                }
                lines.push(t!("Stage tất cả {0} file rồi commit (git add -A, gồm file mới và file đã xóa):", everything.len()));
                lines.extend(everything.into_iter().map(|item| item.label));
            } else if staged.is_empty() && !*amend {
                return Err(Error::refused(t!("Chưa có file staged. Chọn file và stage trước, không tự stage mọi thứ.")));
            } else {
                lines.push(staged);
                lines.push(t!("Chỉ commit nội dung trong index; giữ nguyên file chưa stage. Hook Git vẫn chạy."));
            }
            if *amend {
                lines.push(t!("Thay commit cuối: {0}", git(root, &["log", "-1", "--format=%h %s"])?));
            }
        }
        StashSave { mode, message } => {
            if state.dirty == 0 {
                return Err(Error::refused(t!("Working tree sạch, không có gì để stash.")));
            }
            if !message.is_empty() {
                lines.push(t!("Tên stash: {0}", message));
            }
            let items = working_items(root, None)?;
            match mode {
                StashMode::All => {
                    lines.push(t!("Lưu tracked + untracked; không gồm ignored files. Working tree sạch sau khi lưu."));
                    lines.extend(items.into_iter().map(|item| item.label));
                }
                StashMode::KeepIndex => {
                    lines.push(t!("Lưu mọi thay đổi; phần đã stage vẫn giữ trong index và working tree (--keep-index)."));
                    lines.extend(items.into_iter().map(|item| item.label));
                }
                StashMode::Staged => {
                    let staged: Vec<String> = items.into_iter().filter(|item| item.staged && !item.conflict).map(|item| item.label).collect();
                    if staged.is_empty() {
                        return Err(Error::refused(t!("Chưa có gì được stage để lưu.")));
                    }
                    lines.push(t!("Chỉ lưu phần đã stage (--staged); thay đổi chưa stage giữ nguyên."));
                    lines.extend(staged);
                }
                StashMode::Paths(paths) => {
                    valid_paths(root, paths)?;
                    lines.push(t!("Chỉ lưu các file đã chọn; file khác giữ nguyên."));
                    lines.extend(paths.iter().map(|name| format!("File: {name}")));
                }
            }
        }
        StashBranch { id, sha, name } => {
            require_sha(sha)?;
            if !inspect(root, InspectKind::Stash)?.items.iter().any(|item| &item.id == id && item.sha.as_deref() == Some(sha.as_str())) {
                return Err(Error::refused(t!("Stash đã thay đổi. Tải lại danh sách.")));
            }
            if state.dirty > 0 {
                return Err(Error::refused(t!("Working tree có thay đổi. Commit hoặc stash trước khi tạo branch từ stash.")));
            }
            let valid = !name.is_empty() && !name.starts_with('-') && git(root, &["check-ref-format", "--branch", name]).is_ok_and(|checked| checked == *name);
            if !valid || is_protected_branch(name, protected) {
                return Err(Error::refused(t!("Tên branch không hợp lệ hoặc được bảo vệ.")));
            }
            if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")]).is_ok() {
                return Err(Error::refused(t!("Branch {0} đã tồn tại.", name)));
            }
            lines.extend([
                format!("Stash: {id}"),
                t!("Branch mới: {0}, tạo tại commit gốc của stash rồi checkout.", name),
                t!("Áp dụng stash lên branch mới; thành công thì xóa stash. Branch hiện tại giữ nguyên."),
            ]);
        }
        StashApply { id, sha } | StashPop { id, sha } | StashDrop { id, sha } => {
            require_sha(sha)?;
            if !inspect(root, InspectKind::Stash)?.items.iter().any(|item| &item.id == id && item.sha.as_deref() == Some(sha.as_str())) {
                return Err(Error::refused(t!("Stash đã thay đổi. Tải lại danh sách.")));
            }
            let drop = matches!(operation, StashDrop { .. });
            if !drop && state.dirty > 0 {
                return Err(Error::refused(t!("Working tree có thay đổi. Commit hoặc stash trước khi apply/pop.")));
            }
            lines.extend([
                format!("Stash: {id}"),
                format!("SHA: {sha}"),
                if drop {
                    t!("Xóa stash này; không thể hứa khôi phục bằng undo.")
                } else {
                    t!("Nếu xung đột, dừng để xử lý; không bỏ thay đổi tự động.")
                },
            ]);
            if !drop {
                // Files of the stash that HEAD changed since the stash was made may conflict.
                let files = git(root, &["stash", "show", "--name-only", "--include-untracked", sha]).unwrap_or_default();
                let files: Vec<&str> = files.lines().filter(|line| !line.is_empty()).collect();
                let mut args = vec!["diff", "--name-only", "--no-renames"];
                let base = format!("{sha}^1");
                args.extend([base.as_str(), "HEAD", "--"]);
                args.extend(files.iter().copied());
                let moved = if files.is_empty() { String::new() } else { git(root, &args).unwrap_or_default() };
                let moved: Vec<&str> = moved.lines().filter(|line| !line.is_empty()).collect();
                if moved.is_empty() {
                    lines.push(t!("Kiểm tra trước: HEAD chưa đổi file nào của stash kể từ lúc lưu, áp dụng sẽ không xung đột."));
                } else {
                    lines.push(t!("Có thể xung đột ({0} file đã đổi trên HEAD kể từ lúc lưu stash):", moved.len()));
                    lines.extend(moved.iter().map(|file| format!("  {file}")));
                }
            }
        }
        CherryPick { sha } | Revert { sha } | Rebase { sha } | Merge { sha, .. } | Squash { sha } | Fixup { sha } => {
            require_sha(sha)?;
            commit_sha(root, sha)?;
            if state.dirty > 0 {
                return Err(Error::refused(t!("Working tree có thay đổi. Commit hoặc stash trước khi sửa lịch sử.")));
            }
            let squash_mode = match operation {
                Squash { .. } => Some("squash"),
                Fixup { .. } => Some("fixup"),
                _ => None,
            };
            if let Some(mode) = squash_mode {
                rebase_todo(root, sha, mode)?;
            }
            if matches!(operation, CherryPick { .. } | Revert { .. }) && git(root, &["rev-list", "--parents", "-n", "1", sha])?.split(' ').count() > 2 {
                return Err(Error::refused(t!("Commit merge có nhiều parent; thao tác này chỉ nhận commit thường.")));
            }
            lines.extend([format!("Commit: {sha}"), t!("Thao tác local; không push và không force. Khi xung đột có thể tiếp tục hoặc hủy.")]);
            if matches!(operation, Rebase { .. }) {
                if !git(root, &["rev-list", "--merges", &format!("{sha}..HEAD")])?.is_empty() {
                    return Err(Error::refused(t!("Không tự rebase đoạn lịch sử có merge commit. Chọn đoạn tuyến tính hoặc xử lý bằng Git.")));
                }
                lines.push(t!("Các commit có thể được viết lại:"));
                lines.push(git_limited(root, &["log", "--reverse", "--oneline", &format!("{sha}..HEAD")], LONG, 1_000_000, Overflow::Error)?);
            } else if let Merge { from, .. } = operation {
                merge_source(root, from, sha, protected)?;
                lines.push(t!("Từ: {0}", from));
                lines.push(t!("Commit sẽ được đưa vào:"));
                lines.push(git_limited(root, &["log", "--reverse", "--oneline", &format!("HEAD..{sha}")], LONG, 1_000_000, Overflow::Error)?);
                lines.push(t!("Commit local giữ nguyên, nối với upstream bằng một merge commit:"));
                lines.push(git_limited(root, &["log", "--reverse", "--oneline", &format!("{sha}..HEAD")], LONG, 1_000_000, Overflow::Error)?);
            } else if let Some(mode) = squash_mode {
                let (base, todo) = rebase_todo(root, sha, mode)?;
                let first = todo.lines().next().unwrap_or("");
                lines.push(t!("Gộp vào: {0}", first.get(5..).unwrap_or("")));
                lines.push(t!("Đoạn lịch sử được viết lại:"));
                lines.push(git_limited(root, &["log", "--reverse", "--oneline", &format!("{base}..HEAD")], LONG, 1_000_000, Overflow::Error)?);
            } else {
                lines.push(git(root, &["show", "--no-patch", "--format=%h %s", sha])?);
                lines.push(git_limited(root, &["diff-tree", "--root", "--name-status", "--no-commit-id", "-r", sha], LONG, 1_000_000, Overflow::Error)?);
            }
        }
        BisectStart { good, bad } => {
            if state.dirty > 0 {
                return Err(Error::refused(t!("Working tree có thay đổi. Commit hoặc stash trước khi bisect.")));
            }
            require_sha(good)?;
            require_sha(bad)?;
            commit_sha(root, good)?;
            commit_sha(root, bad)?;
            lines.extend([format!("Good: {good}"), format!("Bad: {bad}"), t!("Git sẽ checkout các commit để tìm lỗi. Bisect reset quay lại branch ban đầu.")]);
        }
        Continue | Abort | Skip | BisectGood | BisectBad | BisectSkip | BisectReset => {
            let items = working_items(root, None)?;
            lines.push(format!("Workflow: {}", state.operation));
            lines.extend(items.iter().map(|item| item.label.clone()));
            if matches!(operation, Abort | Skip) {
                lines.push(t!("Thao tác này bỏ bước/chỉnh sửa đang xử lý trong workflow. Không phải undo cho mọi dữ liệu working tree."));
            }
            if matches!(operation, Continue) && items.iter().any(|item| item.conflict) {
                return Err(Error::refused(t!("Còn file xung đột. Sửa nội dung và stage file đã giải quyết trước khi tiếp tục.")));
            }
        }
        WorktreeAdd { location, branch } => {
            if is_protected_branch(branch, protected) {
                return Err(Error::refused(t!("Không tạo worktree ghi cho branch được bảo vệ.")));
            }
            git(root, &["check-ref-format", "--branch", branch])?;
            commit_sha(root, &format!("refs/heads/{branch}"))?;
            let location = absolute(location);
            if same_path(&location, root) || location.to_string_lossy().chars().any(|c| (c as u32) < 0x20) {
                return Err(Error::refused(t!("Đường dẫn worktree không hợp lệ.")));
            }
            lines.extend([t!("Worktree mới: {0}", location.display()), format!("Branch: {branch}")]);
        }
        WorktreeRemove { location } => {
            let location = real_path(Path::new(location))?;
            let trees = worktree_info(root)?;
            let index = trees.iter().position(|item| same_path(Path::new(&item.path), &location));
            let refused = || Error::refused(t!("Chỉ xóa linked worktree không được bảo vệ, không khóa, khác worktree hiện tại."));
            let Some(index) = index else { return Err(refused()) };
            let tree = &trees[index];
            if index == 0 || same_path(&location, root) || tree.locked || is_protected_branch(&tree.branch, protected) {
                return Err(refused());
            }
            if status(&location)?.dirty > 0 {
                return Err(Error::refused(t!("Worktree có dữ liệu chưa lưu. Không xóa cưỡng bức.")));
            }
            if !git(&location, &["ls-files", "--others", "--ignored", "--exclude-standard", "-z"])?.is_empty() {
                return Err(Error::refused(t!("Worktree còn file ignored chưa được lưu trong Git. Không xóa để tránh mất dữ liệu.")));
            }
            lines.extend([t!("Xóa worktree và metadata: {0}", location.display()), t!("Git từ chối nếu có dữ liệu chưa lưu; không dùng force.")]);
        }
        SubmoduleUpdate { path } => {
            if !inspect(root, InspectKind::Submodules)?.items.iter().any(|item| item.path.as_deref() == Some(path.as_str())) {
                return Err(Error::refused(t!("Không phải submodule được theo dõi.")));
            }
            if state.dirty > 0 {
                return Err(Error::refused(t!("Repo có thay đổi. Commit hoặc stash trước khi cập nhật submodule.")));
            }
            if let Ok(inner) = status(&root.join(path))
                && inner.dirty > 0
            {
                return Err(Error::refused(t!("Submodule có thay đổi chưa lưu.")));
            }
            lines.extend([format!("Submodule: {path}"), t!("Khởi tạo/cập nhật đúng SHA trong index; không cập nhật đệ quy các submodule khác.")]);
        }
    }
    Ok(OperationPlan { root: root.to_path_buf(), branch, head, operation: operation.clone(), fingerprint: fingerprint(root)?, lines })
}

fn rebase_todo(root: &Path, sha: &str, mode: &str) -> Result<(String, String)> {
    let first = git(root, &["rev-parse", "--verify", &format!("{sha}^")])?;
    let base = git(root, &["rev-parse", "--verify", &format!("{first}^")])?;
    let commits: Vec<String> =
        git_read(root, &["rev-list", "--reverse", "--first-parent", &format!("{base}..HEAD")])?.split('\n').map(str::to_string).collect();
    if !commits.iter().any(|commit| commit == sha) || commits.first() != Some(&first) {
        return Err(Error::refused(t!("Chọn commit trên lịch sử branch hiện tại có commit trước nó để squash/fixup.")));
    }
    if !git(root, &["rev-list", "--merges", &format!("{base}..HEAD")])?.is_empty() {
        return Err(Error::refused(t!("Không tự viết lại đoạn lịch sử có merge commit.")));
    }
    let todo = commits.iter().map(|commit| format!("{} {commit}", if commit == sha { mode } else { "pick" })).collect::<Vec<_>>().join("\n") + "\n";
    Ok((base, todo))
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// `stash pop` / `bisect good` … the Git command for a continuation of the workflow in progress.
fn workflow_command(operation: &str) -> Option<&'static str> {
    if operation.starts_with("rebase") {
        Some("rebase")
    } else {
        match operation {
            "CHERRY_PICK_HEAD" => Some("cherry-pick"),
            "REVERT_HEAD" => Some("revert"),
            "MERGE_HEAD" => Some("merge"),
            _ => None,
        }
    }
}

pub fn execute_operation(plan: &OperationPlan, protected: &[String]) -> Result<()> {
    use GitOperation::*;
    let fresh = prepare_operation(&plan.root, &plan.operation, protected)?;
    if fresh.branch != plan.branch || fresh.head != plan.head || fresh.fingerprint != plan.fingerprint {
        return Err(Error::refused(t!("Git đã thay đổi sau preview. Tải lại và xác nhận lại trước khi thực thi.")));
    }
    let root = plan.root.as_path();
    let paths_args = |prefix: &[&str], paths: &[String]| -> Vec<String> { prefix.iter().map(|s| s.to_string()).chain(paths.iter().cloned()).collect() };
    let run_owned = |args: Vec<String>| -> Result<()> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        git(root, &refs).map(|_| ())
    };
    match &plan.operation {
        Stage { paths } => run_owned(paths_args(&["--literal-pathspecs", "add", "--"], paths)),
        Unstage { paths } => {
            let prefix: &[&str] =
                if plan.head.is_empty() { &["--literal-pathspecs", "rm", "--cached", "--"] } else { &["--literal-pathspecs", "restore", "--staged", "--"] };
            run_owned(paths_args(prefix, paths))
        }
        Commit { message, all, amend } => {
            if *all {
                git(root, &["add", "--all"])?;
            }
            let mut args = vec!["commit", "--message", message.as_str()];
            if *amend {
                args.push("--amend");
            }
            git(root, &args).map(|_| ())
        }
        StashSave { message, mode } => {
            let message = if message.is_empty() { "Kapybara Git stash" } else { message.as_str() };
            let mut args: Vec<String> = vec!["stash".into(), "push".into(), "--message".into(), message.into()];
            match mode {
                StashMode::All => args.push("--include-untracked".into()),
                StashMode::KeepIndex => args.extend(["--include-untracked".into(), "--keep-index".into()]),
                StashMode::Staged => args.push("--staged".into()),
                StashMode::Paths(paths) => {
                    args.extend(["--include-untracked".into(), "--".into()]);
                    args.extend(paths.iter().cloned());
                }
            }
            // Literal pathspecs only with paths: without any, `--literal-pathspecs` makes
            // `--include-untracked` leave new files behind.
            if matches!(mode, StashMode::Paths(_)) {
                args.insert(0, "--literal-pathspecs".into());
            }
            run_owned(args)
        }
        StashBranch { id, name, .. } => git(root, &["stash", "branch", name, id]).map(|_| ()),
        StashApply { sha, .. } => git(root, &["stash", "apply", "--index", sha]).map(|_| ()),
        StashPop { id, .. } => git(root, &["stash", "pop", "--index", id]).map(|_| ()),
        StashDrop { id, .. } => git(root, &["stash", "drop", id]).map(|_| ()),
        CherryPick { sha } => git(root, &["cherry-pick", sha]).map(|_| ()),
        Revert { sha } => git(root, &["revert", "--no-edit", sha]).map(|_| ()),
        Rebase { sha } => git(root, &["rebase", sha]).map(|_| ()),
        Merge { sha, from } => git(root, &["merge", "--no-ff", "-m", &format!("Merge {from} into {}", plan.branch), "--", sha]).map(|_| ()),
        Squash { sha } | Fixup { sha } => {
            let mode = if matches!(plan.operation, Squash { .. }) { "squash" } else { "fixup" };
            let (base, todo) = rebase_todo(root, sha, mode)?;
            // Git runs the sequence editor through its own shell with the todo path appended;
            // `cp` from that shell replaces the todo with the confirmed one.
            let file = std::env::temp_dir().join(format!("kapygit-rebase-todo-{}-{}", std::process::id(), crate::time::now_millis()));
            std::fs::write(&file, &todo)?;
            let editor = format!("cp {}", shell_quote(&file.to_string_lossy().replace('\\', "/")));
            let result = run(
                root,
                &["rebase", "--interactive", &base],
                &GitOptions {
                    timeout: Duration::from_secs(120),
                    max_output: 1_000_000,
                    overflow: Overflow::Error,
                    env: vec![("GIT_SEQUENCE_EDITOR".into(), editor)],
                    ..GitOptions::default()
                },
            );
            let _ = std::fs::remove_file(&file);
            result.map(|_| ())
        }
        BisectStart { good, bad } => git(root, &["bisect", "start", bad, good]).map(|_| ()),
        BisectGood => git(root, &["bisect", "good"]).map(|_| ()),
        BisectBad => git(root, &["bisect", "bad"]).map(|_| ()),
        BisectSkip => git(root, &["bisect", "skip"]).map(|_| ()),
        BisectReset => git(root, &["bisect", "reset"]).map(|_| ()),
        Continue | Abort | Skip => {
            let operation = status(root)?.operation;
            let flag = match plan.operation {
                Continue => "--continue",
                Abort => "--abort",
                _ => "--skip",
            };
            match workflow_command(&operation) {
                Some(command) if !(command == "merge" && flag == "--skip") => git(root, &[command, flag]).map(|_| ()),
                _ => Err(Error::refused(t!("Workflow này không hỗ trợ thao tác đã chọn."))),
            }
        }
        WorktreeAdd { location, branch } => git(root, &["worktree", "add", "--", &absolute(location).to_string_lossy(), branch]).map(|_| ()),
        WorktreeRemove { location } => git(root, &["worktree", "remove", "--", &absolute(location).to_string_lossy()]).map(|_| ()),
        SubmoduleUpdate { path } => git_limited(root, &["submodule", "update", "--init", "--", path], 300_000, 100_000, Overflow::Tail).map(|_| ()),
        StageHunk { .. } | StageLines { .. } => {
            let patch = selected_patch(root, &plan.operation)?;
            git_input(root, &["apply", "--cached", "--unidiff-zero", "-"], patch, LONG, 1_000_000).map(|_| ())
        }
    }
}

/// The `--unified=0` diff of one tracked text file split into its header and hunks.
pub fn diff_hunks(root: &Path, name: &str) -> Result<(String, Vec<String>)> {
    let diff = run(
        root,
        &["--literal-pathspecs", "diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--unified=0", "--", name],
        &GitOptions { timeout: Duration::from_millis(LONG), max_output: 4_000_000, overflow: Overflow::Error, raw: true, ..GitOptions::default() },
    )?;
    // Split before every line that starts with "@@ ".
    let mut chunks: Vec<String> = Vec::new();
    let mut header = String::new();
    for line in diff.split_inclusive('\n') {
        if line.starts_with("@@ ") {
            chunks.push(line.to_string());
        } else if let Some(last) = chunks.last_mut() {
            last.push_str(line);
        } else {
            header.push_str(line);
        }
    }
    let special = header.lines().any(|line| ["old mode", "new mode", "deleted file", "new file", "Binary files"].iter().any(|prefix| line.starts_with(prefix)));
    if chunks.is_empty() || special {
        return Err(Error::refused(t!("Chọn hunk chỉ áp dụng file văn bản đã theo dõi, không đổi mode. Dùng stage file cho trường hợp này.")));
    }
    Ok((header, chunks))
}

fn selected_patch(root: &Path, operation: &GitOperation) -> Result<String> {
    let (path, hunk_index, range) = match operation {
        GitOperation::StageHunk { path, hunk } => (path, *hunk, None),
        GitOperation::StageLines { path, hunk, first, last } => (path, *hunk, Some((*first, *last))),
        _ => return Err(Error::refused(t!("Thao tác Git không được hỗ trợ."))),
    };
    let (header, hunks) = diff_hunks(root, path)?;
    let Some(hunk) = hunks.get(hunk_index) else { return Err(Error::refused(t!("Hunk không tồn tại. Tải lại diff."))) };
    let Some((first, last)) = range else { return Ok(format!("{header}{hunk}\n")) };
    let lines: Vec<&str> = hunk.split('\n').collect();
    let parsed = parse_hunk_header(lines[0]);
    let Some((old_start, old_length)) = parsed.filter(|_| first >= 1 && last >= first) else {
        return Err(Error::refused(t!("Khoảng dòng trong hunk không hợp lệ.")));
    };
    if last > lines.len() - if lines.last() == Some(&"") { 2 } else { 1 } {
        return Err(Error::refused(t!("Khoảng dòng vượt quá hunk đã chọn.")));
    }
    let (mut old_count, mut new_count, mut changed) = (0usize, 0usize, 0usize);
    let mut patch: Vec<String> = Vec::new();
    for i in 1..lines.len() {
        let line = lines[i];
        if line.is_empty() || line.starts_with('\\') {
            continue;
        }
        let selected = i >= first && i <= last;
        if let Some(rest) = line.strip_prefix('-') {
            old_count += 1;
            if selected {
                patch.push(line.to_string());
                changed += 1;
            } else {
                patch.push(format!(" {rest}"));
                new_count += 1;
            }
        } else if line.starts_with('+') {
            if selected {
                patch.push(line.to_string());
                new_count += 1;
                changed += 1;
            }
        } else if line.starts_with(' ') {
            patch.push(line.to_string());
            old_count += 1;
            new_count += 1;
        }
        if lines.get(i + 1).is_some_and(|next| next.starts_with('\\')) && (line.starts_with('-') || line.starts_with(' ') || selected) {
            patch.push(lines[i + 1].to_string());
        }
    }
    if changed == 0 {
        return Err(Error::refused(t!("Khoảng đã chọn không chứa dòng thay đổi.")));
    }
    let new_start = if new_count == 0 {
        old_start.saturating_sub(1)
    } else if old_length == 0 {
        old_start + 1
    } else {
        old_start
    };
    Ok(format!("{header}@@ -{old_start},{old_count} +{new_start},{new_count} @@\n{}\n", patch.join("\n")))
}

/// `@@ -a[,b] +c[,d] @@` → `(a, b)` with `b` defaulting to 1.
fn parse_hunk_header(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix('+')?;
    let (new, rest) = rest.split_once(' ')?;
    if !rest.starts_with("@@") {
        return None;
    }
    let numbers = |part: &str| -> Option<(usize, Option<usize>)> {
        let mut pieces = part.splitn(2, ',');
        let start = pieces.next()?.parse().ok()?;
        let length = match pieces.next() {
            Some(text) => Some(text.parse().ok()?),
            None => None,
        };
        Some((start, length))
    };
    let (old_start, old_length) = numbers(old)?;
    numbers(new)?;
    Some((old_start, old_length.unwrap_or(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_commit_message_starts_from_the_ticket_or_the_type_in_the_branch_name() {
        assert_eq!(commit_prefix("feature/ABC-12-login"), "ABC-12: ");
        assert_eq!(commit_prefix("ABC-7"), "ABC-7: ");
        assert_eq!(commit_prefix("fix/login-crash"), "fix: ");
        assert_eq!(commit_prefix("feature/login"), "feat: ");
        assert_eq!(commit_prefix("docs/readme"), "docs: ");
        assert_eq!(commit_prefix("dev"), "");
        assert_eq!(commit_prefix("fix"), "", "a bare type is a branch name, not a prefix");
        assert_eq!(commit_prefix("feature/abc-12"), "feat: ", "a ticket key is upper case");
    }

    #[test]
    fn quotes_paths_for_stdin_and_reads_hunk_headers() {
        assert_eq!(c_quote("a b\n\"é"), "\"a b\\012\\042\\303\\251\"");
        assert_eq!(parse_hunk_header("@@ -3 +4,2 @@ ctx"), Some((3, 1)));
        assert_eq!(parse_hunk_header("@@ -3,0 +4,2 @@"), Some((3, 0)));
        assert_eq!(parse_hunk_header("@@ -x +4 @@"), None);
        assert_eq!(workflow_command("rebase-merge"), Some("rebase"));
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
