//! Pulling (fast-forward only) or pushing one local branch, ported from
//! `src/git-branch-transfer.ts`. The preview is recomputed right before the write and the write is
//! refused when anything it showed has changed.

use super::inspect::worktree_info;
use super::paths::same_path;
use super::refs::{BranchSelection, config_value, is_sha, read_tag_remotes};
use super::runner::{Overflow, exit_code, git, git_limited};
use super::status::{is_protected_branch, operation, read_working_state, refuse_unclean, status};
use crate::error::{Error, Result};
use crate::t;
use crate::text::redact;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferKind {
    Pull,
    Push,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchTransfer {
    pub kind: TransferKind,
    pub branch: BranchSelection,
    pub remote: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchTransferPlan {
    pub root: PathBuf,
    pub request: BranchTransfer,
    pub remote: String,
    pub destination: String,
    pub remote_sha: String,
    pub urls: Vec<String>,
    /// Upstream `(remote, merge)` at preview time.
    pub tracking: (String, String),
    pub current: String,
    pub lines: Vec<String>,
    /// Pull only: local commits the fetched upstream does not have, and the reverse. Both
    /// non-zero means the branch diverged: a fast-forward is impossible and the plan cannot run.
    #[serde(default)]
    pub ahead: u32,
    #[serde(default)]
    pub behind: u32,
}

impl BranchTransferPlan {
    pub fn diverged(&self) -> bool {
        self.ahead > 0 && self.behind > 0
    }
    /// A pull with nothing to bring in.
    pub fn up_to_date(&self) -> bool {
        self.request.kind == TransferKind::Pull && self.behind == 0
    }
}

/// `(ahead, behind)` of `local` against `upstream`.
fn ahead_behind(root: &Path, local: &str, upstream: &str) -> Result<(u32, u32)> {
    let counts = git(root, &["rev-list", "--left-right", "--count", &format!("{local}...{upstream}")])?;
    let mut parts = counts.split_whitespace().map(|count| count.parse().unwrap_or(0));
    Ok((parts.next().unwrap_or(0), parts.next().unwrap_or(0)))
}

const NETWORK: u64 = 300_000;

fn remote_head(root: &Path, remote: &str, destination: &str) -> Result<String> {
    let refs = git(root, &["ls-remote", "--heads", "--", remote, destination])?;
    Ok(refs
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .find(|fields| fields.get(1) == Some(&destination))
        .map(|f| f[0].to_string())
        .unwrap_or_default())
}

/// `git merge-base --is-ancestor`: exit 1 is "no", other failures propagate.
fn is_ancestor(root: &Path, from: &str, to: &str) -> Result<bool> {
    match git(root, &["merge-base", "--is-ancestor", from, to]) {
        Ok(_) => Ok(true),
        Err(error) if exit_code(&error) == Some(1) => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn prepare_branch_transfer(root: &Path, request: &BranchTransfer, protected: &[String], fetch: bool) -> Result<BranchTransferPlan> {
    let branch = &request.branch;
    if branch.name.is_empty() || branch.name.starts_with('-') || git(root, &["check-ref-format", "--branch", &branch.name])? != branch.name {
        return Err(Error::refused(t!("Chọn branch local hợp lệ.")));
    }
    let state = status(root)?;
    let selected = state.branches.iter().find(|item| item.name == branch.name);
    let Some(selected) = selected.filter(|selected| selected.sha == branch.sha && is_sha(&branch.sha)) else {
        return Err(Error::refused(t!("Branch đã thay đổi. Tải lại Branch và tạo preview mới.")));
    };
    let local_ref = format!("refs/heads/{}", branch.name);
    let refs = git(root, &["for-each-ref", "--format=%(refname)%09%(symref)", &local_ref])?;
    let entry = refs.lines().map(|line| line.split('\t').collect::<Vec<_>>()).find(|fields| fields[0] == local_ref);
    if entry.is_none_or(|fields| fields.get(1).is_some_and(|symref| !symref.is_empty())) {
        return Err(Error::refused(t!("Chọn branch local trực tiếp, không dùng symbolic ref.")));
    }
    if !state.operation.is_empty() {
        return Err(Error::refused(t!("Hoàn tất hoặc hủy Git workflow trước khi pull/push.")));
    }
    let tracking = (config_value(root, &format!("branch.{}.remote", branch.name))?, config_value(root, &format!("branch.{}.merge", branch.name))?);
    let remote = match request.kind {
        TransferKind::Pull => tracking.0.clone(),
        TransferKind::Push => request.remote.clone().filter(|remote| !remote.is_empty()).unwrap_or_else(|| tracking.0.clone()),
    };
    let destination = if tracking.0 == remote && !tracking.1.is_empty() { tracking.1.clone() } else { local_ref.clone() };
    let remotes = read_tag_remotes(root)?;
    if remote.is_empty() || !remotes.iter().any(|item| item.name == remote) {
        return Err(Error::refused(match request.kind {
            TransferKind::Pull => t!("Branch chưa có upstream remote. Push branch để thiết lập upstream trước."),
            TransferKind::Push => t!("Chọn remote đã cấu hình."),
        }));
    }
    if !destination.starts_with("refs/heads/") {
        return Err(Error::refused(t!("Upstream phải là branch remote.")));
    }
    git(root, &["check-ref-format", &destination])?;
    if request.kind == TransferKind::Push && (is_protected_branch(&branch.name, protected) || is_protected_branch(&destination[11..], protected)) {
        return Err(Error::refused(t!("Branch được bảo vệ: chỉ xem hoặc pull, không push.")));
    }
    if request.kind == TransferKind::Pull {
        // Judged from the `git status` read above: nothing has written since.
        refuse_unclean(root, &state.operation, state.dirty, &state.branch)?;
        if let Some(tree) = worktree_info(root)?.into_iter().find(|tree| tree.branch == branch.name && !same_path(Path::new(&tree.path), root)) {
            return Err(Error::refused(t!("Branch đang dùng tại worktree {0}.", tree.path)));
        }
    }
    let urls: Vec<String> = match request.kind {
        TransferKind::Push => remotes.iter().find(|item| item.name == remote).map(|item| item.urls.clone()).unwrap_or_default(),
        TransferKind::Pull => git(root, &["remote", "get-url", "--all", &remote])?.split('\n').map(str::to_string).collect(),
    };
    if request.kind == TransferKind::Push && urls.len() != 1 {
        return Err(Error::refused(t!("Remote có nhiều địa chỉ push; chọn remote với một đích push để xác nhận chính xác.")));
    }
    let mut counts = (0, 0);
    let remote_sha = if request.kind == TransferKind::Pull && fetch {
        git_limited(root, &["fetch", "--no-tags", "--", &remote, &destination], NETWORK, 100_000, Overflow::Tail)?;
        let fetched = git(root, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"])?;
        // An ahead local branch needs no update; a diverged one is reported, never merged here.
        counts = ahead_behind(root, &branch.sha, &fetched)?;
        fetched
    } else {
        let target = if request.kind == TransferKind::Push { urls[0].clone() } else { remote.clone() };
        remote_head(root, &target, &destination)?
    };
    if request.kind == TransferKind::Pull && remote_sha.is_empty() {
        return Err(Error::refused(t!("Branch upstream đã bị xóa.")));
    }
    let mut lines = vec![
        format!("Repo: {}", root.display()),
        format!("Branch: {}{}", branch.name, if selected.current { " · HEAD" } else { "" }),
        format!("Local: {}", branch.sha),
        format!("Remote: {remote}"),
        t!("Đích: {0}", destination),
    ];
    lines.extend(urls.iter().map(|url| format!("URL: {}", redact(url))));
    lines.push(t!("Remote HEAD: {0}", if remote_sha.is_empty() { t!("(branch mới)") } else { remote_sha.clone() }));
    let (ahead, behind) = counts;
    lines.push(match request.kind {
        TransferKind::Pull if ahead > 0 && behind > 0 => {
            t!(
                "Phân kỳ: local có {0} commit upstream chưa có, upstream có {1} commit local chưa có. Không fast-forward được; chọn rebase hoặc merge.",
                ahead,
                behind
            )
        }
        TransferKind::Pull => t!("Chỉ fast-forward branch này; giữ nguyên branch đang checkout. Local ahead được giữ nguyên."),
        TransferKind::Push => t!("Chỉ push branch này; không force hoặc gửi kèm tag. Branch chưa có upstream sẽ được thiết lập sau khi push."),
    });
    Ok(BranchTransferPlan {
        root: root.to_path_buf(),
        request: request.clone(),
        remote,
        destination,
        remote_sha,
        urls,
        tracking,
        current: state.branch,
        lines,
        ahead,
        behind,
    })
}

/// Fast-forwards a branch to what its pull plan fetched moments ago, when no confirmation came
/// in between (`p` on a branch): no second fetch and no second round of checks. Local state is
/// still verified: the checked-out branch must be the one the plan saw, a checked-out branch
/// must still be clean and at the planned commit, and any other branch moves only from its
/// planned commit (`update-ref` compares it). `merge --ff-only` refuses to overwrite changes.
pub fn finish_fetched_pull(plan: &BranchTransferPlan) -> Result<()> {
    let (root, branch) = (plan.root.as_path(), &plan.request.branch);
    if plan.request.kind != TransferKind::Pull || plan.remote_sha.is_empty() {
        return Err(Error::refused(t!("Git hoặc remote đã thay đổi sau preview. Xác nhận lại.")));
    }
    if plan.diverged() {
        return Err(Error::refused(t!("Branch phân kỳ với upstream; pull chỉ hỗ trợ fast-forward.")));
    }
    if plan.up_to_date() {
        return Ok(());
    }
    let state = read_working_state(root)?;
    if state.branch != plan.current {
        return Err(Error::refused(t!("Git hoặc remote đã thay đổi sau preview. Xác nhận lại.")));
    }
    if state.branch == branch.name {
        refuse_unclean(root, &operation(root)?, state.dirty, &state.branch)?;
        if state.head_sha != branch.sha {
            return Err(Error::refused(t!("Branch đã thay đổi. Tải lại Branch và tạo preview mới.")));
        }
        git(root, &["merge", "--ff-only", "--", &plan.remote_sha])?;
    } else {
        git(root, &["update-ref", "-m", "kapybara-git: pull fast-forward", &format!("refs/heads/{}", branch.name), &plan.remote_sha, &branch.sha])?;
    }
    Ok(())
}

pub fn execute_branch_transfer(plan: &BranchTransferPlan, protected: &[String]) -> Result<()> {
    let (root, request) = (plan.root.as_path(), &plan.request);
    // A pull fetches again and compares that exact object; reading the remote's tip with
    // `ls-remote` first as well would only add a second network round trip and the same local
    // reads.
    let fresh = prepare_branch_transfer(root, request, protected, request.kind == TransferKind::Pull)?;
    if fresh.remote != plan.remote
        || fresh.destination != plan.destination
        || fresh.tracking != plan.tracking
        || fresh.current != plan.current
        || fresh.urls != plan.urls
    {
        return Err(Error::refused(t!("Git hoặc remote đã thay đổi sau preview. Xác nhận lại.")));
    }
    if fresh.remote_sha != plan.remote_sha {
        return Err(Error::refused(match request.kind {
            TransferKind::Pull => t!("Remote đã thay đổi sau preview. Xác nhận lại."),
            TransferKind::Push => t!("Git hoặc remote đã thay đổi sau preview. Xác nhận lại."),
        }));
    }
    let branch = &request.branch;
    match request.kind {
        TransferKind::Pull => {
            let fetched = &fresh;
            if fetched.diverged() {
                return Err(Error::refused(t!("Branch phân kỳ với upstream; pull chỉ hỗ trợ fast-forward.")));
            }
            if plan.remote_sha == branch.sha || is_ancestor(root, &plan.remote_sha, &branch.sha)? {
                return Ok(());
            }
            if fresh.current == branch.name {
                git(root, &["merge", "--ff-only", "--", &plan.remote_sha])?;
            } else {
                git(root, &["update-ref", "-m", "kapybara-git: pull fast-forward", &format!("refs/heads/{}", branch.name), &plan.remote_sha, &branch.sha])?;
            }
        }
        TransferKind::Push => {
            let mirror = format!("remote.{}.mirror=false", plan.remote);
            let spec = format!("{}:{}", branch.sha, plan.destination);
            git_limited(
                root,
                &["-c", &mirror, "push", "--no-mirror", "--no-follow-tags", "--no-force", "--recurse-submodules=no", "--", &plan.remote, &spec],
                NETWORK,
                100_000,
                Overflow::Tail,
            )?;
            if plan.tracking.0.is_empty() && plan.tracking.1.is_empty() {
                git(root, &["config", &format!("branch.{}.remote", branch.name), &plan.remote])?;
                git(root, &["config", &format!("branch.{}.merge", branch.name), &plan.destination])?;
            }
        }
    }
    Ok(())
}
