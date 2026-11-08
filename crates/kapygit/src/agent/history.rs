//! Read-only commands of the Branch page and the inspectors: branches, graph, commits, diffs,
//! comparisons, working tree, stash, reflog, worktrees, submodules, identity, custom commands.

use super::{Failure, Outcome, Params, Session};
use kapygit_core::git::custom::{CommandValues, custom_read};
use kapygit_core::git::graph::{read_commit, read_file_diff, read_graph};
use kapygit_core::git::identity::read_identity;
use kapygit_core::git::inspect::{InspectKind, commit_sha, compare_refs, comparison_diff, inspect, inspect_diff};
use kapygit_core::git::operations::diff_hunks;
use kapygit_core::t;
use serde_json::{Value, json};
use std::path::Path;

/// The index of `file` (an index, or a path / old path) in `files`.
fn file_index(files: &[kapygit_core::git::graph::ChangedFile], file: &str) -> Result<usize, Failure> {
    if let Some(index) = files.iter().position(|f| f.path == file || f.old_path.as_deref() == Some(file)) {
        return Ok(index);
    }
    match file.parse::<usize>() {
        Ok(index) if index < files.len() => Ok(index),
        _ => Err(Failure::usage(t!("Không có file {0} trong danh sách thay đổi.", file))),
    }
}

fn kind(params: &Params) -> Result<InspectKind, Failure> {
    let name = params.required("kind")?;
    InspectKind::parse(&name).ok_or_else(|| Failure::usage(t!("kind phải là một trong: {0}.", InspectKind::ALL.map(InspectKind::as_str).join(", "))))
}

impl Session {
    pub(super) fn branches(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let data = read_graph(Path::new(&root), None, 1, None)?;
        let protected = self.config()?.protected();
        let branches: Vec<Value> = data
            .branches
            .iter()
            .map(|branch| {
                let mut value = serde_json::to_value(branch).unwrap_or_default();
                value["protected"] = json!(kapygit_core::git::status::is_protected_branch(&branch.name, &protected));
                value
            })
            .collect();
        Ok(json!({"path": root, "currentBranch": data.current_branch, "headSha": data.head_sha, "uncommittedChanges": data.dirty, "branches": branches}))
    }

    pub(super) fn graph(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let limit = params.number("limit")?.unwrap_or(100).clamp(1, 2000) as usize;
        let reference = params.text("ref")?;
        let path = params.text("path")?;
        let data = read_graph(Path::new(&root), reference.as_deref(), limit, path.as_deref())?;
        let mut value = serde_json::to_value(&data).unwrap_or_default();
        if params.flag("lanes")? != Some(true)
            && let Some(object) = value.as_object_mut()
        {
            object.remove("rows");
        }
        Ok(value)
    }

    pub(super) fn commit(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let sha = commit_sha(Path::new(&root), &params.required("sha")?)?;
        Ok(serde_json::to_value(read_commit(Path::new(&root), &sha)?).unwrap_or_default())
    }

    pub(super) fn diff(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = Path::new(&root);
        let sha = commit_sha(path, &params.required("sha")?)?;
        let commit = read_commit(path, &sha)?;
        let index = file_index(&commit.files, &params.required("file")?)?;
        let word = params.flag("word")?.unwrap_or(false);
        Ok(serde_json::to_value(read_file_diff(path, &sha, index, word)?).unwrap_or_default())
    }

    pub(super) fn compare(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let comparison = compare_refs(Path::new(&root), &params.required("from")?, &params.required("to")?)?;
        Ok(json!({
            "path": root,
            "from": comparison.from, "fromSha": comparison.from_sha,
            "to": comparison.to, "toSha": comparison.to_sha,
            "files": comparison.data.files,
        }))
    }

    pub(super) fn compare_diff(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let comparison = compare_refs(Path::new(&root), &params.required("from")?, &params.required("to")?)?;
        let index = file_index(&comparison.data.files, &params.required("file")?)?;
        Ok(serde_json::to_value(comparison_diff(&comparison, index, params.flag("word")?.unwrap_or(false))?).unwrap_or_default())
    }

    pub(super) fn inspect(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        Ok(serde_json::to_value(inspect(Path::new(&root), kind(params)?)?).unwrap_or_default())
    }

    pub(super) fn inspect_diff(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let kind = kind(params)?;
        let id = params.required("id")?;
        let sha = params.text("sha")?;
        let path = Path::new(&root);
        // Tags and reflog entries point at commits: their diff is the commit's.
        if matches!(kind, InspectKind::Tags | InspectKind::Reflog) {
            let target = commit_sha(path, sha.as_deref().unwrap_or(&id))?;
            return Ok(serde_json::to_value(read_commit(path, &target)?).unwrap_or_default());
        }
        let text = inspect_diff(path, kind, &id, sha.as_deref(), params.flag("staged")?.unwrap_or(false))?;
        Ok(json!({"path": root, "kind": kind.as_str(), "id": id, "diff": text}))
    }

    pub(super) fn hunks(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let path = params.required("path")?;
        let (header, hunks) = diff_hunks(Path::new(&root), &path)?;
        let hunks: Vec<Value> = hunks.iter().enumerate().map(|(index, hunk)| json!({"hunk": index, "lines": hunk.lines().collect::<Vec<_>>()})).collect();
        Ok(
            json!({"path": path, "header": header, "hunks": hunks, "note": "stage_hunk takes `hunk`; stage_lines takes `hunk` and 0-based `first`/`last` changed lines within it."}),
        )
    }

    pub(super) fn identity(&self, params: &Params) -> Outcome {
        let root = self.repo(params).ok();
        Ok(serde_json::to_value(read_identity(root.as_deref().map(Path::new))?).unwrap_or_default())
    }

    pub(super) fn custom_commands(&self) -> Outcome {
        Ok(json!({"commands": self.config()?.custom_commands.unwrap_or_default()}))
    }

    pub(super) fn custom_run(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let name = params.required("name")?;
        let commands = self.config()?.custom_commands.unwrap_or_default();
        let Some(command) = commands.iter().find(|command| command.name == name) else {
            return Err(Failure::usage(t!("Không có custom command {0}.", name)));
        };
        let values = CommandValues {
            sha: params.text("sha")?.unwrap_or_default(),
            branch: params.text("branch")?.unwrap_or_default(),
            path: params.text("path")?.unwrap_or_default(),
        };
        let output = custom_read(Path::new(&root), command, &values)?;
        Ok(json!({"path": root, "command": command, "output": output}))
    }

    pub(super) fn pull_request_url(&self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let branch = params.required("branch")?;
        Ok(json!({"url": kapygit_core::tools::pull_request_url(Path::new(&root), &branch)?, "opened": false}))
    }
}
