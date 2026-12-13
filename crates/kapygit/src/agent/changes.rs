//! Commands that change one repository: branches, tags, pulling or pushing one branch,
//! working-tree and history operations, and the Git identity. All of them need a confirmation;
//! the ones the TUI previews take a plan from their `*_plan` command and refuse it when
//! anything changed since.

use super::{Failure, Outcome, Params, Session};
use kapygit_core::git::identity::{IdentityKey, IdentityScope, write_identity};
use kapygit_core::git::inspect::commit_sha;
use kapygit_core::git::operations::{GitOperation, OperationPlan, execute_operation, prepare_operation};
use kapygit_core::git::refs::{BranchSelection, TagSelection, create_branch, create_tag, delete_branch, delete_tag, push_tag, rename_branch};
use kapygit_core::git::transfer::{BranchTransfer, BranchTransferPlan, TransferKind, execute_branch_transfer, prepare_branch_transfer};
use kapygit_core::git::{self, repository};
use kapygit_core::journal::Level;
use kapygit_core::t;
use serde_json::{Value, json};
use std::path::Path;

/// The current object of `reference`, or `given` when the caller passed the one it expects.
fn expected(root: &Path, reference: &str, given: Option<String>, missing: impl Fn() -> String) -> Result<String, Failure> {
    match given {
        Some(sha) => Ok(sha),
        None => git::git(root, &["rev-parse", "--verify", "--quiet", reference]).map_err(|_| Failure::new("refused", missing())),
    }
}

/// A plan from a `*_plan` command, checked to belong to a Git work tree.
fn plan<T: serde::de::DeserializeOwned>(params: &Params, root: impl Fn(&T) -> &Path) -> Result<T, Failure> {
    let plan: T =
        serde_json::from_value(params.get("plan").cloned().unwrap_or(Value::Null)).map_err(|error| Failure::usage(t!("plan không hợp lệ: {0}", error)))?;
    repository(root(&plan)).map_err(|_| Failure::usage(t!("plan trỏ tới thư mục không phải repo Git.")))?;
    Ok(plan)
}

impl Session {
    fn done(&mut self, message: String, action: &str, root: &str) {
        self.log(&message, action, Some(root), Level::Success);
    }

    pub(super) fn branch_create(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = Path::new(&root);
        let name = params.required("name")?;
        let sha = commit_sha(path, &params.text("from")?.unwrap_or_else(|| "HEAD".into()))?;
        create_branch(path, &name, &sha, &self.config()?.protected())?;
        self.done(t!("Đã tạo branch {0} tại {1}", name, &sha[..8]), "branch.create", &root);
        Ok(json!({"path": root, "branch": name, "sha": sha}))
    }

    pub(super) fn branch_delete(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = Path::new(&root);
        let name = params.required("name")?;
        let sha = expected(path, &format!("refs/heads/{name}"), params.text("sha")?, || t!("Không có branch local {0}.", name))?;
        delete_branch(path, &BranchSelection { name: name.clone(), sha: sha.clone() }, &self.config()?.protected())?;
        self.done(t!("Đã xóa branch {0}", name), "branch.delete", &root);
        Ok(json!({"path": root, "deleted": name, "sha": sha}))
    }

    pub(super) fn branch_rename(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = Path::new(&root);
        let (name, new_name) = (params.required("name")?, params.required("new_name")?);
        let sha = expected(path, &format!("refs/heads/{name}"), params.text("sha")?, || t!("Không có branch local {0}.", name))?;
        rename_branch(path, &BranchSelection { name: name.clone(), sha }, &new_name, &self.config()?.protected())?;
        self.done(t!("Đã đổi tên branch {0} → {1}", name, new_name), "branch.rename", &root);
        Ok(json!({"path": root, "from": name, "to": new_name}))
    }

    pub(super) fn tag_create(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = Path::new(&root);
        let name = params.required("name")?;
        let sha = commit_sha(path, &params.text("from")?.unwrap_or_else(|| "HEAD".into()))?;
        let message = params.raw("message")?.unwrap_or_default();
        create_tag(path, &name, &sha, &message)?;
        self.done(t!("Đã tạo tag {0}", name), "tag.create", &root);
        Ok(json!({"path": root, "tag": name, "sha": sha, "annotated": !message.trim().is_empty(), "pushed": false}))
    }

    fn tag(&self, path: &Path, params: &Params) -> Result<TagSelection, Failure> {
        let name = params.required("name")?;
        let object_sha = expected(path, &format!("refs/tags/{name}"), params.text("object_sha")?, || t!("Không có tag {0}.", name))?;
        Ok(TagSelection { name, object_sha })
    }

    pub(super) fn tag_delete(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let tag = self.tag(Path::new(&root), params)?;
        delete_tag(Path::new(&root), &tag)?;
        self.done(t!("Đã xóa tag {0}", tag.name), "tag.delete", &root);
        Ok(json!({"path": root, "deleted": tag.name}))
    }

    pub(super) fn tag_push(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let tag = self.tag(Path::new(&root), params)?;
        let remote = params.required("remote")?;
        push_tag(Path::new(&root), &tag, &remote)?;
        self.done(t!("Đã push tag {0} lên {1}", tag.name, remote), "tag.push", &root);
        Ok(json!({"path": root, "tag": tag.name, "remote": remote, "pushed": true}))
    }

    pub(super) fn pull(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = Path::new(&root);
        let name = match params.text("branch")? {
            Some(name) => name,
            None => git::git(path, &["branch", "--show-current"])?,
        };
        let sha = expected(path, &format!("refs/heads/{name}"), None, || t!("Không có branch local {0}.", name))?;
        let request = BranchTransfer { kind: TransferKind::Pull, branch: BranchSelection { name: name.clone(), sha }, remote: None };
        let protected = self.config()?.protected();
        let plan = prepare_branch_transfer(path, &request, &protected, true)?;
        let upstream = format!("{}/{}", plan.remote, plan.destination.trim_start_matches("refs/heads/"));
        if plan.diverged() {
            return Err(Failure::new("refused", t!("{0} và {1} đã phân kỳ (local có {2} commit, upstream có {3} commit): chọn rebase hoặc merge.", name, upstream, plan.ahead, plan.behind)).with(json!({
                "branch": name, "upstream": upstream, "ahead": plan.ahead, "behind": plan.behind, "remoteSha": plan.remote_sha,
                "next": "operation_plan with {\"kind\": \"rebase\", \"sha\": remoteSha} or {\"kind\": \"merge\", \"sha\": remoteSha, \"from\": upstream} on the checked-out branch",
            })));
        }
        if plan.up_to_date() {
            return Ok(json!({"path": root, "branch": name, "upstream": upstream, "upToDate": true, "pulled": 0, "ahead": plan.ahead}));
        }
        let behind = plan.behind;
        execute_branch_transfer(&plan, &protected)?;
        self.done(t!("Đã pull {0} · thêm {1} commit từ {2}", name, behind, upstream), "branch.pull", &root);
        Ok(json!({"path": root, "branch": name, "upstream": upstream, "upToDate": false, "pulled": behind}))
    }

    pub(super) fn commit_suggest(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        // The same reading as the TUI's commit prompt: what the commit takes in, and a subject.
        let context = kapygit_core::git::commit_context::commit_context(Path::new(&root))?;
        Ok(json!({
            "path": root,
            "branch": context.branch,
            "prefix": context.prefix,
            "suggestion": context.suggestion,
            "recent": context.recent,
            "subjectLimit": kapygit_core::git::operations::SUBJECT_LIMIT,
            "staged": context.staged,
            "files": context.files,
            "added": context.added,
            "removed": context.removed,
            "leftOut": context.left_out,
            "conflicts": context.conflicts,
        }))
    }

    pub(super) fn commit_push_plan(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let message = params.required("message")?;
        let all = params.flag("all")?.unwrap_or(false);
        let plan = kapygit_core::git::commit_push::prepare_commit_push(Path::new(&root), &message, all, &self.config()?.protected())?;
        Ok(json!({
            "plan": plan,
            "preview": plan.lines,
            "next": "commit_push_apply with this plan and confirm: true (CLI: kapygit ai commit-push-apply --plan <file with this output> --yes)",
        }))
    }

    pub(super) fn commit_push_apply(&mut self, params: &Params) -> Outcome {
        let plan: kapygit_core::git::commit_push::CommitPushPlan = plan(params, |plan: &kapygit_core::git::commit_push::CommitPushPlan| plan.root.as_path())?;
        let root = plan.root.to_string_lossy().into_owned();
        let head = kapygit_core::git::commit_push::execute_commit_push(&plan, &self.config()?.protected())?;
        self.done(t!("Đã commit và push {0} → {1}", plan.push.request.branch.name, plan.push.remote), "git.commitPush", &root);
        Ok(json!({"path": root, "branch": plan.push.request.branch.name, "remote": plan.push.remote, "head": head, "pushed": true}))
    }

    pub(super) fn tag_changes(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let name = params.required("name")?;
        let previous = params.text("previous")?;
        let text = kapygit_core::git::inspect::tag_changes(Path::new(&root), &name, previous.as_deref())?;
        Ok(json!({"path": root, "tag": name, "previous": previous, "changes": text}))
    }

    pub(super) fn tag_remote_status(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let remotes = kapygit_core::git::refs::tag_remote_status(Path::new(&root))?;
        Ok(json!({"path": root, "remotes": remotes}))
    }

    pub(super) fn tag_delete_remote(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let tag = self.tag(Path::new(&root), params)?;
        let remote = params.required("remote")?;
        kapygit_core::git::refs::delete_remote_tag(Path::new(&root), &tag, &remote)?;
        self.done(t!("Đã xóa tag {0} trên {1}", tag.name, remote), "tag.deleteRemote", &root);
        Ok(json!({"path": root, "tag": tag.name, "remote": remote, "deleted": true}))
    }

    pub(super) fn transfer_plan(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = Path::new(&root);
        let kind = match params.required("direction")?.as_str() {
            "pull" => TransferKind::Pull,
            "push" => TransferKind::Push,
            other => return Err(Failure::usage(t!("direction phải là pull hoặc push (không phải {0}).", other))),
        };
        let name = params.required("branch")?;
        let sha = expected(path, &format!("refs/heads/{name}"), None, || t!("Không có branch local {0}.", name))?;
        let request = BranchTransfer { kind, branch: BranchSelection { name, sha }, remote: params.text("remote")? };
        let plan = prepare_branch_transfer(path, &request, &self.config()?.protected(), true)?;
        Ok(json!({
            "plan": plan,
            "preview": plan.lines,
            "next": "transfer_apply with this plan and confirm: true (CLI: kapygit ai transfer-apply --plan <file with this output> --yes)",
        }))
    }

    pub(super) fn transfer_apply(&mut self, params: &Params) -> Outcome {
        let plan: BranchTransferPlan = plan(params, |plan: &BranchTransferPlan| plan.root.as_path())?;
        execute_branch_transfer(&plan, &self.config()?.protected())?;
        let root = plan.root.to_string_lossy().into_owned();
        let branch = &plan.request.branch.name;
        let (action, message) = match plan.request.kind {
            TransferKind::Pull => ("pull", t!("Đã pull {0} từ {1}", branch, plan.remote)),
            TransferKind::Push => ("push", t!("Đã push {0} lên {1}", branch, plan.remote)),
        };
        self.done(message, &format!("branch.{action}"), &root);
        Ok(json!({"path": root, "branch": branch, "remote": plan.remote, "direction": action, "pushed": plan.request.kind == TransferKind::Push}))
    }

    pub(super) fn operation_plan(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let operation: GitOperation = serde_json::from_value(params.get("operation").cloned().unwrap_or(Value::Null))
            .map_err(|error| Failure::usage(t!("operation không hợp lệ: {0}", error)))?;
        let plan = prepare_operation(Path::new(&root), &operation, &self.config()?.protected())?;
        Ok(json!({
            "operation": operation.label(),
            "plan": plan,
            "preview": plan.lines,
            "next": "operation_apply with this plan and confirm: true (CLI: kapygit ai operation-apply --plan <file with this output> --yes)",
        }))
    }

    pub(super) fn operation_apply(&mut self, params: &Params) -> Outcome {
        let plan: OperationPlan = plan(params, |plan: &OperationPlan| plan.root.as_path())?;
        execute_operation(&plan, &self.config()?.protected())?;
        let root = plan.root.to_string_lossy().into_owned();
        let label = plan.operation.label();
        self.done(t!("Hoàn tất {0} · {1}", label, plan.branch), "git.operation", &root);
        let state = git::status(&plan.root).ok();
        Ok(json!({
            "path": root,
            "operation": label,
            "branch": plan.branch,
            "head": git::git(&plan.root, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok(),
            "inProgress": state.as_ref().map(|s| s.operation.clone()).filter(|o| !o.is_empty()),
            "uncommittedChanges": state.map(|s| s.dirty),
        }))
    }

    pub(super) fn identity_inherit(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let identity = kapygit_core::git::identity::inherit_global_identity(Path::new(&root))?;
        self.log(&t!("Repo dùng lại danh tính Git global"), "identity", Some(&root), Level::Success);
        Ok(serde_json::to_value(identity).unwrap_or_default())
    }

    pub(super) fn identity_set(&mut self, params: &Params) -> Outcome {
        let scope = match params.required("scope")?.as_str() {
            "global" => IdentityScope::Global,
            "local" => IdentityScope::Local,
            other => return Err(Failure::usage(t!("scope phải là global hoặc local (không phải {0}).", other))),
        };
        let key = match params.required("key")?.as_str() {
            "name" | "user.name" => IdentityKey::Name,
            "email" | "user.email" => IdentityKey::Email,
            other => return Err(Failure::usage(t!("key phải là name hoặc email (không phải {0}).", other))),
        };
        let root = match scope {
            IdentityScope::Local => Some(self.repo(params)?),
            IdentityScope::Global => params.text("repo")?.map(|_| self.repo(params)).transpose()?,
        };
        let value = params.raw("value")?.unwrap_or_default();
        let identity = write_identity(scope, key, &value, root.as_deref().map(Path::new))?;
        let message = t!("Đã đặt {0} ({1})", key.as_str(), scope.as_str());
        self.log(&message, "identity", root.as_deref(), Level::Success);
        Ok(serde_json::to_value(identity).unwrap_or_default())
    }
}
