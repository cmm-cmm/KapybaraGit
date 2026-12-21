//! Commit, then push the new commit, behind one confirmation (Commit & Push in the working tree,
//! `commit_push_plan` / `commit_push_apply` for AI agents).

use super::operations::{GitOperation, OperationPlan, execute_operation, prepare_operation};
use super::refs::{BranchSelection, read_tag_remotes};
use super::status::status;
use super::transfer::{BranchTransfer, BranchTransferPlan, TransferKind, execute_branch_transfer, prepare_branch_transfer};
use crate::error::{Error, Result};
use crate::t;
use std::path::{Path, PathBuf};

/// The commit preview and the push destination, approved together.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitPushPlan {
    pub root: PathBuf,
    pub commit: OperationPlan,
    /// Planned for the commit before the new one; after the commit it is planned again for the
    /// new HEAD and must still go to the same remote, branch and URL.
    pub push: BranchTransferPlan,
    pub lines: Vec<String>,
}

/// Plans the commit of `message` (staging everything first with `all`) and the push of the
/// checked-out branch to its upstream, else to the only remote or `origin`.
pub fn prepare_commit_push(root: &Path, message: &str, all: bool, protected: &[String]) -> Result<CommitPushPlan> {
    let commit = prepare_operation(root, &GitOperation::Commit { message: message.to_string(), all, amend: false }, protected)?;
    let state = status(root)?;
    let Some(branch) = state.branches.iter().find(|branch| branch.current) else {
        return Err(Error::refused(t!("Không xác định được branch đang checkout.")));
    };
    let remotes = read_tag_remotes(root)?;
    let remote = if !branch.upstream.is_empty() {
        None
    } else if remotes.len() == 1 {
        Some(remotes[0].name.clone())
    } else {
        remotes.iter().find(|remote| remote.name == "origin").map(|remote| remote.name.clone())
    };
    if branch.upstream.is_empty() && remote.is_none() {
        return Err(Error::refused(t!("Branch chưa có upstream và repo không có remote origin: commit riêng rồi dùng Push branch để chọn remote.")));
    }
    let request = BranchTransfer { kind: TransferKind::Push, branch: BranchSelection { name: branch.name.clone(), sha: branch.sha.clone() }, remote };
    let push = prepare_branch_transfer(root, &request, protected, true)?;
    let mut lines = commit.lines.clone();
    lines.push(String::new());
    lines.push(t!("Sau khi commit thành công, push commit mới:"));
    lines.extend(push.lines.iter().filter(|line| !line.starts_with("Local:") && !line.starts_with("Repo:")).cloned());
    Ok(CommitPushPlan { root: root.to_path_buf(), commit, push, lines })
}

/// Commits, then pushes the new HEAD; returns it. A failed push keeps the commit and says so.
pub fn execute_commit_push(plan: &CommitPushPlan, protected: &[String]) -> Result<String> {
    if plan.commit.root != plan.root || plan.push.root != plan.root {
        return Err(Error::refused(t!("Preview không thuộc repo đang khóa.")));
    }
    if !matches!(plan.commit.operation, GitOperation::Commit { amend: false, .. }) || plan.push.request.kind != TransferKind::Push {
        return Err(Error::refused(t!("Preview không khớp thao tác Commit & Push.")));
    }
    execute_operation(&plan.commit, protected)?;
    let pushed = (|| {
        let state = status(&plan.root)?;
        let name = &plan.push.request.branch.name;
        let Some(branch) = state.branches.iter().find(|branch| branch.current && &branch.name == name) else {
            return Err(Error::refused(t!("Branch đã đổi sau khi commit.")));
        };
        let request = BranchTransfer {
            kind: TransferKind::Push,
            branch: BranchSelection { name: name.clone(), sha: branch.sha.clone() },
            remote: Some(plan.push.remote.clone()),
        };
        let fresh = prepare_branch_transfer(&plan.root, &request, protected, true)?;
        if fresh.remote != plan.push.remote
            || fresh.destination != plan.push.destination
            || fresh.urls != plan.push.urls
            || fresh.remote_sha != plan.push.remote_sha
            || fresh.tracking != plan.push.tracking
        {
            return Err(Error::refused(t!("Đích push đã đổi sau khi xác nhận.")));
        }
        execute_branch_transfer(&fresh, protected)?;
        Ok(branch.sha.clone())
    })();
    pushed.map_err(|error| Error::refused(t!("Đã commit nhưng chưa push: {0}\nDùng Push branch (P ở Branch hoặc Workspace) để thử lại.", error)))
}
