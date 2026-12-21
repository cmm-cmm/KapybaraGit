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

/// How far [`GitOperation::Reset`] moves the branch back: never `--hard`, so no work is lost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetMode {
    /// `--soft`: the changes of the removed commits stay staged.
    #[default]
    Soft,
    /// `--mixed`: they stay in the work tree, unstaged.
    Mixed,
}

/// The side [`GitOperation::Resolve`] keeps for a conflicted file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictSide {
    Ours,
    Theirs,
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
    /// `git switch` to a local branch, or a new local branch tracking a remote-tracking one
    /// (`origin/x` → `x`). Uncommitted changes go along; Git refuses when they would be lost.
    Checkout {
        branch: String,
    },
    /// Sets (or with an empty `upstream`, removes) the upstream of a local branch.
    SetUpstream {
        branch: String,
        upstream: String,
    },
    /// Rewrites the message of a commit of the current branch.
    Reword {
        sha: String,
        message: String,
        /// `message` replaces only the subject line; the body of the commit stays.
        #[serde(default)]
        keep_body: bool,
    },
    /// Removes a commit from the current branch (interactive rebase `drop`).
    Drop {
        sha: String,
    },
    /// Swaps a commit with the next newer one.
    MoveUp {
        sha: String,
    },
    /// Swaps a commit with the next older one.
    MoveDown {
        sha: String,
    },
    /// Moves the current branch back to `sha`; the changes of the removed commits stay.
    Reset {
        sha: String,
        #[serde(default)]
        mode: ResetMode,
    },
    /// Throws away the changes of these files, untracked ones included, by putting them in a
    /// stash so they can still be got back.
    Discard {
        paths: Vec<String>,
    },
    /// Adds an untracked path to `.gitignore`, or with `local` to `.git/info/exclude`.
    Ignore {
        path: String,
        #[serde(default)]
        local: bool,
    },
    /// Settles a conflicted file with one side's version and stages it.
    Resolve {
        path: String,
        side: ConflictSide,
    },
    /// Gives a stash a new message (it moves to `stash@{0}`).
    StashRename {
        id: String,
        sha: String,
        message: String,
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
            Checkout { .. } => t!("Checkout branch"),
            SetUpstream { upstream, .. } if upstream.is_empty() => t!("Bỏ upstream của branch"),
            SetUpstream { .. } => t!("Đặt upstream cho branch"),
            Reword { .. } => t!("Sửa message commit (reword)"),
            Drop { .. } => t!("Bỏ commit khỏi branch (drop)"),
            MoveUp { .. } => t!("Đưa commit lên trên commit mới hơn"),
            MoveDown { .. } => t!("Đưa commit xuống dưới commit cũ hơn"),
            Reset { mode: ResetMode::Soft, .. } => t!("Reset mềm về commit đã chọn (giữ thay đổi đã stage)"),
            Reset { .. } => t!("Reset về commit đã chọn (giữ thay đổi chưa stage)"),
            Discard { .. } => t!("Bỏ thay đổi file đã chọn (cất vào stash)"),
            Ignore { local: false, .. } => t!("Thêm vào .gitignore"),
            Ignore { .. } => t!("Thêm vào .git/info/exclude"),
            Resolve { side: ConflictSide::Ours, .. } => t!("Giải xung đột: giữ bản ours"),
            Resolve { .. } => t!("Giải xung đột: giữ bản theirs"),
            StashRename { .. } => t!("Đổi tên stash"),
        }
    }
    fn is_continuation(&self) -> bool {
        use GitOperation::*;
        matches!(self, Continue | Abort | Skip | BisectGood | BisectBad | BisectSkip | BisectReset)
    }
    fn is_staging(&self) -> bool {
        use GitOperation::*;
        matches!(self, Stage { .. } | Unstage { .. } | StageHunk { .. } | StageLines { .. } | Ignore { .. } | Resolve { .. })
    }
    /// Operations that do not write the checked-out branch, so they also run on a protected
    /// branch or a detached HEAD.
    fn leaves_branch(&self) -> bool {
        matches!(self, GitOperation::Checkout { .. } | GitOperation::SetUpstream { .. })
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
    // Symbolic refs (such as `origin/HEAD` pointing at `origin/main`) must not mask a protected branch.
    let symref = git(root, &["for-each-ref", "--format=%(symref)", &reference])?;
    if !symref.trim().is_empty() {
        return Err(unknown());
    }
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
    if is_protected_branch(&branch, protected) && !operation.leaves_branch() {
        return Err(Error::refused(t!("{0} là nhánh được bảo vệ (read only); chỉ xem hoặc pull.", branch)));
    }
    if branch == "(detached)" && !operation.leaves_branch() {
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
            let squash_plan = match operation {
                Squash { .. } => Some(rebase_todo(root, sha, "squash")?),
                Fixup { .. } => Some(rebase_todo(root, sha, "fixup")?),
                _ => None,
            };
            if let Some((_, todo)) = &squash_plan {
                let first = todo.lines().next().and_then(|line| line.get(5..)).unwrap_or(sha);
                refuse_shared(root, &branch, first)?;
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
            } else if let Some((base, todo)) = squash_plan {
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
            let valid = match operation {
                BisectGood | BisectBad | BisectSkip | BisectReset => state.operation == "BISECT_LOG",
                Continue | Abort => workflow_command(&state.operation).is_some(),
                Skip => workflow_command(&state.operation).is_some_and(|cmd| cmd != "merge"),
                _ => false,
            };
            if !valid {
                return Err(Error::refused(t!("Workflow này không hỗ trợ thao tác đã chọn.")));
            }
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
        Checkout { branch: target } => {
            let (local, track) = checkout_target(root, target)?;
            if local == branch && track.is_none() {
                return Err(Error::refused(t!("Đang ở branch {0}.", local)));
            }
            match &track {
                Some(remote) => lines.push(t!("Tạo branch local {0} theo dõi {1} rồi chuyển sang.", local, remote)),
                None if target != &local => lines.push(t!("Đã có branch local {0}; chuyển sang branch đó.", local)),
                None => lines.push(t!("Chuyển sang: {0}", local)),
            }
            if state.dirty > 0 {
                lines.push(t!("Thay đổi chưa commit đi theo sang branch mới; Git từ chối nếu chúng bị ghi đè. Không dùng force."));
            }
            if is_protected_branch(&local, protected) {
                lines.push(t!("{0} được bảo vệ: sau khi chuyển chỉ xem hoặc pull.", local));
            }
        }
        SetUpstream { branch: local, upstream } => {
            if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{local}")]).is_err() || local.starts_with('-') {
                return Err(Error::refused(t!("{0} không phải branch local.", local)));
            }
            if is_protected_branch(local, protected) {
                return Err(Error::refused(t!("{0} là nhánh được bảo vệ (read only); chỉ xem hoặc pull.", local)));
            }
            let current = upstream_of(root, local);
            if upstream.is_empty() {
                if current.is_none() {
                    return Err(Error::refused(t!("{0} chưa có upstream.", local)));
                }
            } else if upstream.starts_with('-') || git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/{upstream}^{{commit}}")]).is_err() {
                return Err(Error::refused(t!("{0} không phải nhánh remote đã fetch. Fetch rồi thử lại.", upstream)));
            }
            lines.push(format!("Branch: {local}"));
            lines.push(t!("Upstream hiện tại: {0}", current.unwrap_or_else(|| t!("(chưa có)"))));
            lines.push(if upstream.is_empty() { t!("Upstream mới: (bỏ)") } else { t!("Upstream mới: {0}", upstream) });
            lines.push(t!("Chỉ đổi cấu hình theo dõi; không push, không đổi commit."));
        }
        Reword { sha, message, keep_body } => {
            require_sha(sha)?;
            commit_sha(root, sha)?;
            if message.trim().is_empty() || message.contains('\0') {
                return Err(Error::refused(t!("Cần message commit hợp lệ.")));
            }
            if *sha != head && state.dirty > 0 {
                return Err(Error::refused(t!("Working tree có thay đổi. Commit hoặc stash trước khi sửa lịch sử.")));
            }
            if *sha != head {
                rewrite_todo(root, operation, "true")?;
            }
            refuse_shared(root, &branch, sha)?;
            lines.push(t!("Commit: {0}", git(root, &["show", "--no-patch", "--format=%h %s", sha])?));
            let message = reword_message(root, sha, message, *keep_body)?;
            lines.push(format!("Message: {message}"));
            let length = message.lines().next().unwrap_or("").chars().count();
            if length > SUBJECT_LIMIT {
                lines.push(t!("Tiêu đề dài {0} ký tự; nên giữ trong {1}.", length, SUBJECT_LIMIT));
            }
            if *sha == head {
                lines.push(t!("Chỉ đổi message của commit cuối; nội dung và file chưa commit giữ nguyên."));
            } else {
                lines.push(t!("Viết lại commit này và các commit sau nó; nội dung không đổi. Hook Git vẫn chạy."));
                lines.push(git_limited(root, &["log", "--reverse", "--oneline", &format!("{sha}^..HEAD")], LONG, 1_000_000, Overflow::Error)?);
            }
        }
        Drop { sha } | MoveUp { sha } | MoveDown { sha } => {
            require_sha(sha)?;
            commit_sha(root, sha)?;
            if state.dirty > 0 {
                return Err(Error::refused(t!("Working tree có thay đổi. Commit hoặc stash trước khi sửa lịch sử.")));
            }
            let (base, todo, first) = rewrite_todo(root, operation, "true")?;
            refuse_shared(root, &branch, &first)?;
            lines.push(t!("Commit: {0}", git(root, &["show", "--no-patch", "--format=%h %s", sha])?));
            if matches!(operation, Drop { .. }) {
                lines.push(t!("Bỏ commit này khỏi branch; các commit sau được áp dụng lại. Có thể xung đột, khi đó tiếp tục hoặc hủy."));
                lines.push(t!("Commit bị bỏ vẫn lấy lại được từ reflog."));
            } else {
                lines.push(t!("Thứ tự mới (cũ → mới):"));
                lines.extend(todo.lines().map(|line| git(root, &["show", "--no-patch", "--format=%h %s", line.get(5..).unwrap_or("")]).unwrap_or_default()));
            }
            lines.push(t!("Đoạn lịch sử được viết lại:"));
            lines.push(git_limited(root, &["log", "--reverse", "--oneline", &format!("{base}..HEAD")], LONG, 1_000_000, Overflow::Error)?);
        }
        Reset { sha, mode } => {
            require_sha(sha)?;
            commit_sha(root, sha)?;
            if *sha == head || git(root, &["merge-base", "--is-ancestor", sha, "HEAD"]).is_err() {
                return Err(Error::refused(t!("Chọn một commit cũ hơn HEAD trên branch hiện tại.")));
            }
            let removed = git(root, &["rev-list", "--count", &format!("{sha}..HEAD")])?;
            if let Some(upstream) = upstream_of(root, &branch) {
                let local = git(root, &["rev-list", "--count", &format!("{sha}..HEAD"), "--not", &upstream])?;
                if local != removed {
                    return Err(Error::refused(t!("Có commit sẽ bị gỡ đã nằm trên upstream; không viết lại lịch sử đã chia sẻ. Dùng revert thay thế.")));
                }
            }
            lines.push(t!("Đưa {0} về: {1}", branch, git(root, &["show", "--no-patch", "--format=%h %s", sha])?));
            lines.push(t!("Gỡ {0} commit khỏi branch:", removed));
            lines.push(git_limited(root, &["log", "--oneline", &format!("{sha}..HEAD")], LONG, 1_000_000, Overflow::Error)?);
            lines.push(match mode {
                ResetMode::Soft => t!("Thay đổi của các commit đó nằm lại trong index (đã stage); không mất file nào (--soft)."),
                ResetMode::Mixed => t!("Thay đổi của các commit đó nằm lại trong working tree, chưa stage; không mất file nào (--mixed)."),
            });
            lines.push(t!("Commit cũ vẫn lấy lại được từ reflog. Không dùng --hard."));
        }
        Discard { paths } => {
            if head.is_empty() {
                return Err(Error::refused(t!("Chưa có commit nào; không có bản gốc để quay về.")));
            }
            let items = working_items(root, None)?;
            let mut chosen = Vec::new();
            for name in paths {
                match items.iter().find(|item| &item.id == name) {
                    Some(item) if item.conflict => return Err(Error::refused(t!("{0} đang xung đột; giải quyết bằng ours/theirs hoặc sửa tay.", name))),
                    Some(item) => chosen.push(item),
                    None => return Err(Error::refused(t!("Chỉ chọn file đang xuất hiện trong working tree. Tải lại trước khi thử."))),
                }
            }
            if chosen.is_empty() {
                return Err(Error::refused(t!("Chỉ chọn file đang xuất hiện trong working tree. Tải lại trước khi thử.")));
            }
            lines.extend(chosen.iter().map(|item| item.label.clone()));
            lines.push(t!("Các file này quay về bản ở HEAD; file mới chưa theo dõi bị gỡ khỏi working tree."));
            lines.push(t!("Thay đổi được cất vào stash \"{0}\", lấy lại được từ trang Stash.", DISCARD_MESSAGE));
        }
        Ignore { path, local } => {
            if !working_items(root, None)?.iter().any(|item| &item.id == path && item.label.starts_with("??")) {
                return Err(Error::refused(t!("Chỉ ignore file chưa theo dõi đang có trong working tree.")));
            }
            let file = ignore_file(root, *local)?;
            lines.push(format!("File: {path}"));
            lines.push(t!("Thêm dòng {0} vào {1}", ignore_line(path), file.display()));
            lines.push(if *local {
                t!("Chỉ có hiệu lực trên máy này; không cần commit.")
            } else {
                t!(".gitignore là file của repo; nhớ commit thay đổi này.")
            });
        }
        Resolve { path, side } => {
            if !working_items(root, None)?.iter().any(|item| &item.id == path && item.conflict) {
                return Err(Error::refused(t!("{0} không còn xung đột. Tải lại trước khi thử.", path)));
            }
            let kept = if conflict_side_exists(root, path, *side)? {
                t!("Giữ bản {0} của file rồi stage.", side_name(*side))
            } else {
                t!("Bản {0} đã xóa file này: xóa file rồi stage.", side_name(*side))
            };
            lines.extend([format!("File: {path}"), kept]);
            if state.operation.starts_with("rebase") {
                lines.push(t!("Khi rebase: ours là nhánh đang rebase lên, theirs là commit của bạn đang áp dụng lại."));
            }
            lines.push(t!("Bỏ phần của phía còn lại trong file này. Chưa tiếp tục workflow; bấm tiếp tục khi xong."));
        }
        StashRename { id, sha, message } => {
            require_sha(sha)?;
            if !inspect(root, InspectKind::Stash)?.items.iter().any(|item| &item.id == id && item.sha.as_deref() == Some(sha.as_str())) {
                return Err(Error::refused(t!("Stash đã thay đổi. Tải lại danh sách.")));
            }
            if message.trim().is_empty() || message.contains(['\0', '\n']) {
                return Err(Error::refused(t!("Cần tên stash một dòng.")));
            }
            stash_index(id)?;
            lines.extend([format!("Stash: {id}"), t!("Tên mới: {0}", message), t!("Nội dung giữ nguyên; stash chuyển lên đầu danh sách (stash@{0}).")]);
        }
    }
    Ok(OperationPlan { root: root.to_path_buf(), branch, head, operation: operation.clone(), fingerprint: fingerprint(root)?, lines })
}

/// The message of the stash that [`GitOperation::Discard`] makes.
pub const DISCARD_MESSAGE: &str = "Kapybara Git: discarded changes";

/// The upstream of a local branch (`origin/dev`), when it has one.
fn upstream_of(root: &Path, branch: &str) -> Option<String> {
    git(root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{branch}@{{upstream}}")]).ok().filter(|value| !value.is_empty())
}

/// Refuses rewriting `sha` (and so everything after it) once it is on the upstream of `branch`.
fn refuse_shared(root: &Path, branch: &str, sha: &str) -> Result<()> {
    if let Some(upstream) = upstream_of(root, branch)
        && git(root, &["merge-base", "--is-ancestor", sha, &upstream]).is_ok()
    {
        return Err(Error::refused(t!("Commit {0} đã có trên upstream; không viết lại lịch sử đã chia sẻ. Dùng revert thay thế.", &sha[..sha.len().min(12)])));
    }
    Ok(())
}

/// What [`GitOperation::Checkout`] switches to: the local branch, and the remote-tracking branch
/// to create it from when there is no local one yet.
fn checkout_target(root: &Path, target: &str) -> Result<(String, Option<String>)> {
    let unknown = || Error::refused(t!("{0} không phải branch local hay nhánh remote đã fetch. Tải lại rồi thử lại.", target));
    if target.is_empty() || target.starts_with('-') || target.contains(char::is_whitespace) {
        return Err(unknown());
    }
    if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{target}^{{commit}}")]).is_ok() {
        return Ok((target.to_string(), None));
    }
    if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/{target}^{{commit}}")]).is_err() {
        return Err(unknown());
    }
    let remotes = git(root, &["remote"])?;
    let local = remotes
        .lines()
        .filter(|remote| !remote.is_empty())
        .filter_map(|remote| target.strip_prefix(remote).and_then(|rest| rest.strip_prefix('/')).filter(|branch| !branch.is_empty()))
        .min_by_key(|branch| branch.len())
        .ok_or_else(unknown)?;
    if local == "HEAD" || git(root, &["check-ref-format", "--branch", local]).ok().as_deref() != Some(local) {
        return Err(unknown());
    }
    if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{local}")]).is_ok() {
        return Ok((local.to_string(), None));
    }
    Ok((local.to_string(), Some(target.to_string())))
}

/// First-parent commits of `base..HEAD`, oldest first; refuses a range with merges.
fn linear_history(root: &Path, base: &str) -> Result<Vec<String>> {
    if !git(root, &["rev-list", "--merges", &format!("{base}..HEAD")])?.is_empty() {
        return Err(Error::refused(t!("Không tự viết lại đoạn lịch sử có merge commit.")));
    }
    Ok(git_read(root, &["rev-list", "--reverse", "--first-parent", &format!("{base}..HEAD")])?
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// The base and todo of the interactive rebase behind reword (older commits), drop and moves,
/// and the oldest commit it rewrites. `exec` is the command that rewords.
fn rewrite_todo(root: &Path, operation: &GitOperation, exec: &str) -> Result<(String, String, String)> {
    use GitOperation::*;
    let off_branch = || Error::refused(t!("Chọn commit trên lịch sử branch hiện tại (không phải commit đầu tiên của repo)."));
    let (sha, oldest) = match operation {
        Reword { sha, .. } | Drop { sha } | MoveUp { sha } => (sha.as_str(), sha.clone()),
        MoveDown { sha } => (sha.as_str(), git(root, &["rev-parse", "--verify", &format!("{sha}^")]).map_err(|_| off_branch())?),
        _ => return Err(Error::refused(t!("Thao tác Git không được hỗ trợ."))),
    };
    let base = git(root, &["rev-parse", "--verify", &format!("{oldest}^")]).map_err(|_| off_branch())?;
    let commits = linear_history(root, &base)?;
    if commits.first() != Some(&oldest) || !commits.iter().any(|commit| commit == sha) {
        return Err(off_branch());
    }
    let mut todo: Vec<String> = commits.iter().map(|commit| format!("pick {commit}")).collect();
    match operation {
        Reword { .. } => todo.insert(1, format!("exec {exec}")),
        Drop { .. } => todo[0] = format!("drop {sha}"),
        MoveUp { .. } | MoveDown { .. } => {
            if todo.len() < 2 {
                return Err(Error::refused(t!("Commit đã ở đầu branch; không có commit mới hơn để đổi chỗ.")));
            }
            todo.swap(0, 1);
        }
        _ => {}
    }
    Ok((base, todo.join("\n") + "\n", oldest))
}

/// Runs `git rebase --interactive base` with `todo` in place of the editor's list.
fn run_rebase(root: &Path, base: &str, todo: &str) -> Result<()> {
    // Git runs the sequence editor through its own shell with the todo path appended; `cp` from
    // that shell replaces the todo with the confirmed one.
    let file = temp_file("rebase-todo", todo)?;
    let editor = format!("cp {}", shell_quote(&portable(&file)));
    let result = run(
        root,
        &["rebase", "--interactive", base],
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

fn temp_file(kind: &str, content: &str) -> Result<PathBuf> {
    let file = std::env::temp_dir().join(format!("kapygit-{kind}-{}-{}", std::process::id(), crate::time::now_millis()));
    std::fs::write(&file, content)?;
    Ok(file)
}

/// A path for Git's shell: forward slashes also on Windows.
fn portable(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The ignore file [`GitOperation::Ignore`] appends to.
fn ignore_file(root: &Path, local: bool) -> Result<PathBuf> {
    if !local {
        return Ok(root.join(".gitignore"));
    }
    Ok(root.join(git(root, &["rev-parse", "--git-path", "info/exclude"])?))
}

/// An ignore pattern that matches exactly `path` from the repository root.
pub fn ignore_line(path: &str) -> String {
    let mut out = String::from("/");
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | '\\' | '!' | '#') {
            out.push('\\');
        }
        out.push(c);
    }
    if out.ends_with(' ') {
        out.pop();
        out.push_str("\\ ");
    }
    out
}

fn side_name(side: ConflictSide) -> &'static str {
    match side {
        ConflictSide::Ours => "ours",
        ConflictSide::Theirs => "theirs",
    }
}

/// Whether the conflicted `path` has a version on `side` (stage 2 or 3), not a deletion.
fn conflict_side_exists(root: &Path, path: &str, side: ConflictSide) -> Result<bool> {
    let stage = match side {
        ConflictSide::Ours => "2",
        ConflictSide::Theirs => "3",
    };
    let output = git(root, &["--literal-pathspecs", "ls-files", "--unmerged", "--", path])?;
    Ok(output.lines().any(|line| line.split('\t').next().and_then(|meta| meta.split(' ').nth(2)) == Some(stage)))
}

/// The full new message of [`GitOperation::Reword`].
fn reword_message(root: &Path, sha: &str, message: &str, keep_body: bool) -> Result<String> {
    if !keep_body {
        return Ok(message.to_string());
    }
    let original = git_read(root, &["log", "-1", "--format=%B", sha])?;
    Ok(match original.find('\n') {
        Some(index) => format!("{}{}", message.trim_end(), original[index..].trim_end()),
        None => message.trim_end().to_string(),
    })
}

/// `stash@{3}` → 3.
fn stash_index(id: &str) -> Result<usize> {
    id.strip_prefix("stash@{")
        .and_then(|rest| rest.strip_suffix('}'))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| Error::refused(t!("Stash đã thay đổi. Tải lại danh sách.")))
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

/// Includes the original path of any staged rename so unstaging, stashing or discarding never
/// splits a rename into a staged deletion plus an untracked file. Also reports paths removed
/// from the index (`D` or `renamed_from`), which must be restored in the index before
/// `git stash push -- <paths>` accepts them as pathspecs.
fn expand_renames(root: &Path, paths: &[String]) -> Result<(Vec<String>, Vec<String>)> {
    let items = working_items(root, None)?;
    let mut expanded = Vec::with_capacity(paths.len());
    let mut index_deleted = Vec::new();
    for name in paths {
        if !expanded.contains(name) {
            expanded.push(name.clone());
        }
        if let Some(change) = items.iter().find(|item| &item.id == name).and_then(|item| item.change.as_ref()) {
            if change.index == 'D' && !index_deleted.contains(name) {
                index_deleted.push(name.clone());
            }
            if let Some(old) = change.renamed_from.clone() {
                if !expanded.contains(&old) {
                    expanded.push(old.clone());
                }
                if !index_deleted.contains(&old) {
                    index_deleted.push(old);
                }
            }
        }
    }
    Ok((expanded, index_deleted))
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
            let (paths, _) = expand_renames(root, paths)?;
            let prefix: &[&str] =
                if plan.head.is_empty() { &["--literal-pathspecs", "rm", "--cached", "--"] } else { &["--literal-pathspecs", "restore", "--staged", "--"] };
            run_owned(paths_args(prefix, &paths))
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
                    let (expanded, index_deleted) = expand_renames(root, paths)?;
                    if !index_deleted.is_empty() && !plan.head.is_empty() {
                        run_owned(paths_args(&["--literal-pathspecs", "restore", "--staged", "--"], &index_deleted))?;
                    }
                    args.extend(["--include-untracked".into(), "--".into()]);
                    args.extend(expanded);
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
            run_rebase(root, &base, &todo)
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
        Checkout { branch } => match checkout_target(root, branch)? {
            (local, Some(remote)) => git(root, &["switch", "--create", &local, "--track", &remote]).map(|_| ()),
            (local, None) => git(root, &["switch", &local]).map(|_| ()),
        },
        SetUpstream { branch, upstream } if upstream.is_empty() => git(root, &["branch", "--unset-upstream", branch]).map(|_| ()),
        SetUpstream { branch, upstream } => git(root, &["branch", &format!("--set-upstream-to={upstream}"), branch]).map(|_| ()),
        Reword { sha, message, keep_body } => {
            let file = temp_file("message", &reword_message(root, sha, message, *keep_body)?)?;
            let result = if *sha == plan.head {
                git(root, &["commit", "--amend", "--only", "--allow-empty", "--file", &file.to_string_lossy()]).map(|_| ())
            } else {
                let exec = format!("git commit --amend --only --allow-empty --file {}", shell_quote(&portable(&file)));
                rewrite_todo(root, &plan.operation, &exec).and_then(|(base, todo, _)| run_rebase(root, &base, &todo))
            };
            let _ = std::fs::remove_file(&file);
            result
        }
        Drop { .. } | MoveUp { .. } | MoveDown { .. } => {
            let (base, todo, _) = rewrite_todo(root, &plan.operation, "true")?;
            run_rebase(root, &base, &todo)
        }
        Reset { sha, mode } => {
            let flag = if *mode == ResetMode::Soft { "--soft" } else { "--mixed" };
            git(root, &["reset", "--quiet", flag, sha]).map(|_| ())
        }
        Discard { paths } => {
            let (expanded, index_deleted) = expand_renames(root, paths)?;
            if !index_deleted.is_empty() && !plan.head.is_empty() {
                run_owned(paths_args(&["--literal-pathspecs", "restore", "--staged", "--"], &index_deleted))?;
            }
            let mut args = vec![
                "--literal-pathspecs".to_string(),
                "stash".into(),
                "push".into(),
                "--include-untracked".into(),
                "--message".into(),
                DISCARD_MESSAGE.into(),
                "--".into(),
            ];
            args.extend(expanded);
            run_owned(args)
        }
        Ignore { path, local } => {
            let file = ignore_file(root, *local)?;
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let current = std::fs::read_to_string(&file).unwrap_or_default();
            let separator = if current.is_empty() || current.ends_with('\n') { "" } else { "\n" };
            std::fs::write(&file, format!("{current}{separator}{}\n", ignore_line(path)))?;
            Ok(())
        }
        Resolve { path, side } => {
            if conflict_side_exists(root, path, *side)? {
                let flag = if *side == ConflictSide::Ours { "--ours" } else { "--theirs" };
                git(root, &["--literal-pathspecs", "checkout", flag, "--", path])?;
                git(root, &["--literal-pathspecs", "add", "--", path]).map(|_| ())
            } else {
                git(root, &["--literal-pathspecs", "rm", "--quiet", "--", path]).map(|_| ())
            }
        }
        StashRename { id, sha, message } => {
            // Store first, so the stash is never only in the reflog; the old entry moves down one.
            git(root, &["stash", "store", "--message", message, sha])?;
            git(root, &["stash", "drop", &format!("stash@{{{}}}", stash_index(id)? + 1)]).map(|_| ())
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
