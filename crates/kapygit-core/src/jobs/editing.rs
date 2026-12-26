//! Job constructors for the Branch, commit, inspector and Settings screens, ported from the
//! matching cases of `src/worker.ts`. Reads (same kinds as the TypeScript pool) share one run
//! per identical request; writes bump the change epoch of their repository.

use super::{Task, done, log, pool, remote as waits_for_remote, stoppable, task};
use crate::git::custom::{CommandValues, CustomCommand, custom_read as run_custom_read};
use crate::git::graph::{CommitData, FileDiff, GraphData, read_commit, read_file_diff, read_graph};
use crate::git::identity::{GitIdentity, IdentityKey, IdentityScope, inherit_global_identity, read_identity, write_identity};
use crate::git::inspect::{
    Comparison, InspectData, InspectKind, WorktreeInfo, compare_refs, comparison_diff, inspect as run_inspect, inspect_diff as run_inspect_diff,
    worktree_info as run_worktree_info,
};
use crate::git::operations::{GitOperation, OperationPlan, diff_hunks, execute_operation, prepare_operation};
use crate::git::refs::{
    BranchSelection, TagRemote, TagSelection, create_branch, create_tag, delete_branch, delete_tag, push_tag, read_tag_remotes, rename_branch,
};
use crate::git::transfer::{BranchTransfer, BranchTransferPlan, TransferKind, execute_branch_transfer, finish_fetched_pull, prepare_branch_transfer};
use crate::journal::Level;
use crate::t;
use std::path::{Path, PathBuf};

fn read(kind: &'static str, root: &str, key: String, work: pool::Work) -> Task {
    task(kind, vec![root.to_string()], true, key, work)
}
fn write(kind: &'static str, root: &str, work: pool::Work) -> Task {
    task(kind, vec![root.to_string()], false, String::new(), work)
}

pub fn graph(root: &str, reference: Option<String>, limit: usize, file_path: Option<String>) -> Task {
    let path = PathBuf::from(root);
    let key = format!("{reference:?}|{limit}|{file_path:?}");
    read("graph", root, key, Box::new(move |_| done::<GraphData>(read_graph(&path, reference.as_deref(), limit, file_path.as_deref())?)))
}

pub fn commit(root: &str, sha: &str) -> Task {
    let (path, sha) = (PathBuf::from(root), sha.to_string());
    read("commit", root, sha.clone(), Box::new(move |_| done::<CommitData>(read_commit(&path, &sha)?)))
}

pub fn diff(root: &str, sha: &str, file: usize, word: bool) -> Task {
    let (path, sha) = (PathBuf::from(root), sha.to_string());
    read("diff", root, format!("{sha}|{file}|{word}"), Box::new(move |_| done::<FileDiff>(read_file_diff(&path, &sha, file, word)?)))
}

pub fn compare(root: &str, from: &str, to: &str) -> Task {
    let (path, from, to) = (PathBuf::from(root), from.to_string(), to.to_string());
    read("compare", root, format!("{from}\u{0}{to}"), Box::new(move |_| done::<Comparison>(compare_refs(&path, &from, &to)?)))
}

pub fn compare_diff(root: &str, comparison: Comparison, file: usize, word: bool) -> Task {
    let key = format!("{}|{}|{file}|{word}", comparison.from_sha, comparison.to_sha);
    read("compareDiff", root, key, Box::new(move |_| done::<FileDiff>(comparison_diff(&comparison, file, word)?)))
}

/// The last commit subjects of HEAD, newest first, for recalling a message; empty before the
/// first commit.
pub fn recent_subjects(root: &str) -> Task {
    let path = PathBuf::from(root);
    read("recentSubjects", root, String::new(), Box::new(move |_| done::<Vec<String>>(crate::git::operations::recent_subjects(&path))))
}

/// What the commit prompt shows: the files a commit takes, their line counts and a suggested
/// subject (see [`crate::git::commit_context`]).
pub fn commit_context(root: &str) -> Task {
    let path = PathBuf::from(root);
    read(
        "commitContext",
        root,
        String::new(),
        Box::new(move |_| done::<crate::git::commit_context::CommitContext>(crate::git::commit_context::commit_context(&path)?)),
    )
}

/// Every changed path of the work tree (what a quick stash takes).
pub fn working_paths(root: &str) -> Task {
    let path = PathBuf::from(root);
    read("workingPaths", root, String::new(), Box::new(move |_| done::<Vec<String>>(crate::git::inspect::working_paths(&path)?)))
}

pub fn inspect(root: &str, kind: InspectKind) -> Task {
    let path = PathBuf::from(root);
    read("inspect", root, kind.as_str().to_string(), Box::new(move |_| done::<InspectData>(run_inspect(&path, kind)?)))
}

pub fn inspect_diff(root: &str, kind: InspectKind, id: &str, sha: Option<String>, staged: bool) -> Task {
    let (path, id) = (PathBuf::from(root), id.to_string());
    let key = format!("{}|{id}|{sha:?}|{staged}", kind.as_str());
    read("inspectDiff", root, key, Box::new(move |_| done::<String>(run_inspect_diff(&path, kind, &id, sha.as_deref(), staged)?)))
}

pub fn worktree_info(root: &str) -> Task {
    let path = PathBuf::from(root);
    read("worktreeInfo", root, String::new(), Box::new(move |_| done::<Vec<WorktreeInfo>>(run_worktree_info(&path)?)))
}

pub fn custom_read(root: &str, command: CustomCommand, values: CommandValues) -> Task {
    let path = PathBuf::from(root);
    let key = format!("{command:?}|{values:?}");
    read("customRead", root, key, Box::new(move |_| done::<String>(run_custom_read(&path, &command, &values)?)))
}

pub fn hunks(root: &str, file: &str) -> Task {
    let (path, file) = (PathBuf::from(root), file.to_string());
    read("hunks", root, file.clone(), Box::new(move |_| done::<(String, Vec<String>)>(diff_hunks(&path, &file)?)))
}

pub fn operation_plan(root: &str, operation: GitOperation, protected: Vec<String>) -> Task {
    let path = PathBuf::from(root);
    let key = format!("{operation:?}|{protected:?}");
    read("operationPlan", root, key, Box::new(move |_| done::<OperationPlan>(prepare_operation(&path, &operation, &protected)?)))
}

fn operation_kind(operation: &GitOperation) -> String {
    let debug = format!("{operation:?}");
    let name = debug.split([' ', '{', '(']).next().unwrap_or("").to_string();
    let mut chars = name.chars();
    chars.next().map(|first| first.to_lowercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

pub fn operation_apply(root: &str, plan: OperationPlan, protected: Vec<String>) -> Task {
    let owned = root.to_string();
    write(
        "operationApply",
        root,
        Box::new(move |context| {
            if plan.root != Path::new(&owned) {
                return Err(crate::Error::refused(t!("Preview không thuộc repo đang khóa.")));
            }
            execute_operation(&plan, &protected)?;
            let kind = operation_kind(&plan.operation);
            log(context, &owned, &format!("git.{kind}"), Some(Level::Success), &t!("Hoàn tất {0} · {1}", kind, plan.branch));
            done(())
        }),
    )
}

pub fn branch_transfer_plan(root: &str, request: BranchTransfer, protected: Vec<String>) -> Task {
    let path = PathBuf::from(root);
    // Planning a pull fetches one branch; planning a push only reads.
    waits_for_remote(stoppable(write(
        "branchTransferPlan",
        root,
        Box::new(move |_| done::<BranchTransferPlan>(prepare_branch_transfer(&path, &request, &protected, true)?)),
    )))
}

pub fn branch_transfer_apply(root: &str, plan: BranchTransferPlan, protected: Vec<String>) -> Task {
    let owned = root.to_string();
    waits_for_remote(write(
        "branchTransferApply",
        root,
        Box::new(move |context| {
            if plan.root != Path::new(&owned) {
                return Err(crate::Error::refused(t!("Preview không thuộc repo đang khóa.")));
            }
            execute_branch_transfer(&plan, &protected)?;
            let kind = if plan.request.kind == TransferKind::Pull { "pull" } else { "push" };
            log(context, &owned, &format!("branch.{kind}"), Some(Level::Success), &t!("Hoàn tất {0} · {1} ↔ {2}", kind, plan.request.branch.name, plan.remote));
            done(())
        }),
    ))
}

/// Completes a pull whose plan fetched moments ago, with no confirmation in between
/// ([`finish_fetched_pull`]): no second fetch.
pub fn branch_pull_finish(root: &str, plan: BranchTransferPlan) -> Task {
    let owned = root.to_string();
    write(
        "branchTransferApply",
        root,
        Box::new(move |context| {
            if plan.root != Path::new(&owned) {
                return Err(crate::Error::refused(t!("Preview không thuộc repo đang khóa.")));
            }
            finish_fetched_pull(&plan)?;
            log(context, &owned, "branch.pull", Some(Level::Success), &t!("Hoàn tất {0} · {1} ↔ {2}", "pull", plan.request.branch.name, plan.remote));
            done(())
        }),
    )
}

pub fn branch_rename(root: &str, branch: BranchSelection, name: &str, protected: Vec<String>) -> Task {
    let (path, owned, name) = (PathBuf::from(root), root.to_string(), name.to_string());
    write(
        "branchRename",
        root,
        Box::new(move |context| {
            rename_branch(&path, &branch, &name, &protected)?;
            log(context, &owned, "branch.rename", Some(Level::Success), &t!("Đã đổi tên branch {0} → {1}", branch.name, name));
            done(())
        }),
    )
}

pub fn branch_create(root: &str, name: &str, sha: &str, protected: Vec<String>) -> Task {
    let (path, owned, name, sha) = (PathBuf::from(root), root.to_string(), name.to_string(), sha.to_string());
    write(
        "branchCreate",
        root,
        Box::new(move |context| {
            create_branch(&path, &name, &sha, &protected)?;
            log(context, &owned, "branch.create", Some(Level::Success), &t!("Đã tạo branch local {0} → {1}", name, &sha[..8.min(sha.len())]));
            done(())
        }),
    )
}

pub fn branch_delete(root: &str, branch: BranchSelection, protected: Vec<String>) -> Task {
    let (path, owned) = (PathBuf::from(root), root.to_string());
    write(
        "branchDelete",
        root,
        Box::new(move |context| {
            delete_branch(&path, &branch, &protected)?;
            log(context, &owned, "branch.delete", Some(Level::Success), &t!("Đã xóa branch local {0}", branch.name));
            done(())
        }),
    )
}

pub fn tag_remotes(root: &str) -> Task {
    let path = PathBuf::from(root);
    read("tagRemotes", root, String::new(), Box::new(move |_| done::<Vec<TagRemote>>(read_tag_remotes(&path)?)))
}

pub fn tag_create(root: &str, name: &str, sha: &str, message: &str) -> Task {
    let (path, owned, name, sha, message) = (PathBuf::from(root), root.to_string(), name.to_string(), sha.to_string(), message.to_string());
    write(
        "tagCreate",
        root,
        Box::new(move |context| {
            create_tag(&path, &name, &sha, &message)?;
            log(context, &owned, "tag.create", Some(Level::Success), &t!("Đã tạo tag {0} → {1}", name, &sha[..8.min(sha.len())]));
            done(())
        }),
    )
}

pub fn tag_delete(root: &str, tag: TagSelection) -> Task {
    let (path, owned) = (PathBuf::from(root), root.to_string());
    write(
        "tagDelete",
        root,
        Box::new(move |context| {
            delete_tag(&path, &tag)?;
            log(context, &owned, "tag.delete", Some(Level::Success), &t!("Đã xóa tag local {0}", tag.name));
            done(())
        }),
    )
}

/// Which remotes have which tags (network, so pages load it after showing the local list).
pub fn commit_push_plan(root: &str, message: &str, all: bool, protected: Vec<String>) -> Task {
    let (path, message) = (PathBuf::from(root), message.to_string());
    write(
        "commitPushPlan",
        root,
        Box::new(move |_| done::<crate::git::commit_push::CommitPushPlan>(crate::git::commit_push::prepare_commit_push(&path, &message, all, &protected)?)),
    )
}

pub fn commit_push_apply(root: &str, plan: crate::git::commit_push::CommitPushPlan, protected: Vec<String>) -> Task {
    let owned = root.to_string();
    waits_for_remote(write(
        "commitPushApply",
        root,
        Box::new(move |context| {
            if plan.root != Path::new(&owned) {
                return Err(crate::Error::refused(t!("Preview không thuộc repo đang khóa.")));
            }
            let head = crate::git::commit_push::execute_commit_push(&plan, &protected)?;
            log(context, &owned, "git.commitPush", Some(Level::Success), &t!("Đã commit và push {0} → {1}", plan.push.request.branch.name, plan.push.remote));
            done(head)
        }),
    ))
}

/// The commits between a tag and the one before it (the Tag tab's `c`).
pub fn tag_changes(root: &str, tag: &str, previous: Option<String>) -> Task {
    let (path, tag) = (PathBuf::from(root), tag.to_string());
    let key = format!("{tag}|{previous:?}");
    read("tagChanges", root, key, Box::new(move |_| done::<String>(crate::git::inspect::tag_changes(&path, &tag, previous.as_deref())?)))
}

/// The full SHA of HEAD (a new tag on the Tags page goes there).
pub fn head_sha(root: &str) -> Task {
    let path = PathBuf::from(root);
    read("headSha", root, String::new(), Box::new(move |_| done::<String>(crate::git::git(&path, &["rev-parse", "--verify", "HEAD^{commit}"])?)))
}

/// Each remote's tags; `fresh` asks the network even when a list read a moment ago is kept.
pub fn tag_remote_status(root: &str, fresh: bool) -> Task {
    let path = PathBuf::from(root);
    let mut task = read(
        "tagRemoteStatus",
        root,
        fresh.to_string(),
        Box::new(move |_| {
            let remotes = if fresh { crate::git::refs::tag_remote_status(&path)? } else { crate::git::refs::tag_remote_status_recent(&path)? };
            done::<Vec<crate::git::refs::RemoteTags>>(remotes)
        }),
    );
    // Network-only read (`ls-remote`): never hold the local repository lock or starve local jobs.
    task.network = true;
    stoppable(task)
}

pub fn tag_delete_remote(root: &str, tag: TagSelection, remote: &str) -> Task {
    let (path, owned, remote) = (PathBuf::from(root), root.to_string(), remote.to_string());
    waits_for_remote(write(
        "tagDeleteRemote",
        root,
        Box::new(move |context| {
            crate::git::refs::delete_remote_tag(&path, &tag, &remote)?;
            log(context, &owned, "tag.deleteRemote", Some(Level::Success), &t!("Đã xóa tag {0} trên {1}", tag.name, remote));
            done(())
        }),
    ))
}

pub fn tag_push(root: &str, tag: TagSelection, remote: &str) -> Task {
    let (path, owned, remote) = (PathBuf::from(root), root.to_string(), remote.to_string());
    waits_for_remote(write(
        "tagPush",
        root,
        Box::new(move |context| {
            push_tag(&path, &tag, &remote)?;
            log(context, &owned, "tag.push", Some(Level::Success), &t!("Đã push tag {0} → {1}", tag.name, remote));
            done(())
        }),
    ))
}

pub fn identity(root: Option<String>) -> Task {
    let roots: Vec<String> = root.iter().cloned().collect();
    let key = root.clone().unwrap_or_default();
    task("identity", roots, true, key, Box::new(move |_| done::<GitIdentity>(read_identity(root.as_deref().map(Path::new))?)))
}

/// Writes one identity field. A global change locks every repository.
pub fn config_set(root: Option<String>, scope: IdentityScope, key: IdentityKey, value: &str, roots: Vec<String>) -> Task {
    let value = value.to_string();
    let locked = if scope == IdentityScope::Global { roots } else { root.iter().cloned().collect() };
    let mut job = task(
        "configSet",
        locked,
        false,
        String::new(),
        Box::new(move |context| {
            let result = write_identity(scope, key, &value, root.as_deref().map(Path::new))?;
            let message = t!("Đã ghi {0} vào cấu hình Git {1}", key.as_str(), scope.as_str());
            let repo = if scope == IdentityScope::Local { root.clone() } else { None };
            context.log(&message, crate::journal::LogContext { repo, action: Some("git.config".into()), level: Some(Level::Success) });
            done::<GitIdentity>(result)
        }),
    );
    job.changes_status = false;
    job
}

pub fn config_inherit(root: &str) -> Task {
    let (path, owned) = (PathBuf::from(root), root.to_string());
    let mut job = write(
        "configInherit",
        root,
        Box::new(move |context| {
            let result = inherit_global_identity(&path)?;
            log(context, &owned, "git.config.inherit", Some(Level::Success), &t!("Đã bỏ khóa user.name/user.email trực tiếp trong cấu hình local"));
            done::<GitIdentity>(result)
        }),
    );
    job.changes_status = false;
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn operation_kinds_match_the_typescript_names() {
        assert_eq!(operation_kind(&GitOperation::StashPop { id: "x".into(), sha: "y".into() }), "stashPop");
        assert_eq!(operation_kind(&GitOperation::Continue), "continue");
        assert_eq!(operation_kind(&GitOperation::BisectStart { good: String::new(), bad: String::new() }), "bisectStart");
    }
}
