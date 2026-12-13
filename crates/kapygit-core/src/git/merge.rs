//! Merge previews and their execution. A plan records the exact SHAs that were previewed;
//! execution refuses to continue if any of them moved, and never pushes.

use super::paths::same_path;
use super::runner::{git, git_read};
use super::status::{
    Branch, ancestor, assert_clean, assert_merge_source, assert_merge_target, clean_status, clean_working_state, is_protected_branch, occupied_branches,
    operation, protected_branch_names,
};
use crate::error::{Error, Result};
use crate::t;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeSource {
    pub name: String,
    pub sha: String,
    pub commits: u32,
    /// Files Git predicts will conflict when this source is merged after the ones before it
    /// ([`predict_conflicts`]); empty when the merge is predicted clean or was not predicted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
}

/// What a merge batch does when a merge conflicts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnConflict {
    /// Stop the whole batch with the target checked out and the merge in progress.
    #[default]
    Stop,
    /// Abort that merge, keep the repository's earlier merges, skip its remaining sources and go
    /// on with the next repository.
    SkipRepo,
}

/// A repository a batch left out after a conflict ([`OnConflict::SkipRepo`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedMerge {
    pub path: PathBuf,
    pub target: String,
    pub source: String,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePlan {
    pub path: PathBuf,
    pub target: String,
    pub target_sha: String,
    pub sources: Vec<MergeSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_branches: Vec<String>,
}

/// Commits on each local branch that `base` lacks, for branches whose SHA still matches.
fn commits_ahead(cwd: &Path, base: &str, branches: &[&Branch]) -> Result<HashMap<String, u32>> {
    let expected: HashMap<&str, &str> = branches.iter().map(|branch| (branch.name.as_str(), branch.sha.as_str())).collect();
    let mut counts = HashMap::new();
    // Git >= 2.41 counts every branch in one walk; older Git only answers "already merged".
    match git_read(cwd, &["for-each-ref", &format!("--format=%(refname)%09%(objectname)%09%(ahead-behind:{base})"), "refs/heads/"]) {
        Ok(output) => {
            for line in output.lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                let name = parts[0].trim_start_matches("refs/heads/");
                let ahead = parts.get(2).and_then(|value| value.split(' ').next()).and_then(|value| value.parse().ok());
                if let (Some(&sha), Some(ahead)) = (expected.get(name), ahead)
                    && parts.get(1) == Some(&sha)
                {
                    counts.insert(name.to_string(), ahead);
                }
            }
        }
        Err(Error::Git { .. }) => {
            for line in git_read(cwd, &["for-each-ref", &format!("--merged={base}"), "--format=%(refname)%09%(objectname)", "refs/heads/"])?.lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                let name = parts[0].trim_start_matches("refs/heads/");
                if expected.get(name) == parts.get(1) {
                    counts.insert(name.to_string(), 0);
                }
            }
        }
        Err(error) => return Err(error),
    }
    Ok(counts)
}

/// The branches that would be merged into `target` (all local non-protected ones, or `selected`).
pub fn plan_merge(cwd: &Path, target: &str, selected: Option<&HashSet<String>>, protected: &[String]) -> Result<MergePlan> {
    assert_merge_target(target, protected)?;
    let state = clean_status(cwd)?;
    let Some(target_branch) = state.branches.iter().find(|branch| branch.name == target) else {
        return Err(Error::refused(t!("Không có nhánh local {0}. Tạo nhánh hoặc kiểm tra remote.", target)));
    };
    if let Some(location) = occupied_branches(cwd)?.get(target)
        && !same_path(location, cwd)
    {
        return Err(Error::refused(t!("{0} đang mở tại worktree {1}", target, location.display())));
    }
    let chosen: Vec<&Branch> = state
        .branches
        .iter()
        .filter(|branch| {
            !is_protected_branch(&branch.name, protected) && branch.name != target && selected.map(|picks| picks.contains(&branch.name)).unwrap_or(true)
        })
        .collect();
    let counts = if chosen.is_empty() { HashMap::new() } else { commits_ahead(cwd, &target_branch.sha, &chosen)? };
    let mut sources = Vec::new();
    for branch in chosen {
        let commits = match counts.get(&branch.name) {
            Some(count) => *count,
            None => git(cwd, &["rev-list", "--count", &format!("{}..{}", target_branch.sha, branch.sha)])?.parse().unwrap_or(0),
        };
        sources.push(MergeSource { name: branch.name.clone(), sha: branch.sha.clone(), commits, conflicts: Vec::new() });
    }
    Ok(MergePlan {
        path: cwd.to_path_buf(),
        target: target.to_string(),
        target_sha: target_branch.sha.clone(),
        sources,
        protected_branches: if protected.is_empty() { Vec::new() } else { protected_branch_names(protected) },
    })
}

/// Refuses a plan whose target or sources moved, is protected, or whose repo is not clean.
pub fn validate_plan(plan: &MergePlan, protected: &[String]) -> Result<()> {
    let names: Vec<String> = protected.iter().chain(&plan.protected_branches).cloned().collect();
    assert_merge_target(&plan.target, &names)?;
    for source in &plan.sources {
        assert_merge_source(&source.name, &names)?;
    }
    let state = clean_status(&plan.path)?;
    let sha = |name: &str| state.branches.iter().find(|branch| branch.name == name).map(|branch| branch.sha.clone());
    if sha(&plan.target).as_deref() != Some(plan.target_sha.as_str()) {
        return Err(Error::refused(t!("{0} đã thay đổi. Hãy tạo preview mới.", plan.target)));
    }
    for source in &plan.sources {
        if sha(&source.name).as_deref() != Some(source.sha.as_str()) {
            return Err(Error::refused(t!("{0} đã thay đổi. Hãy tạo preview mới.", source.name)));
        }
    }
    if let Some(location) = occupied_branches(&plan.path)?.get(&plan.target)
        && !same_path(location, &plan.path)
    {
        return Err(Error::refused(t!("{0} đang mở tại worktree {1}", plan.target, location.display())));
    }
    Ok(())
}

fn base_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default()
}

/// Predicts, without touching the working tree, index or refs, which sources of `plan` would
/// conflict: each source is merged in order onto the result of the ones before it with
/// `git merge-tree --write-tree` (Git 2.38). A source predicted to conflict is left out of the
/// following steps, as a skipped repository would leave it. Only unreferenced objects are
/// written, which `git gc` removes.
pub fn predict_conflicts(plan: &mut MergePlan) -> Result<()> {
    let cwd = plan.path.clone();
    let mut current = plan.target_sha.clone();
    for source in &mut plan.sources {
        source.conflicts.clear();
        if source.commits == 0 || ancestor(&cwd, &source.sha, &current)? {
            continue;
        }
        let (clean, output) = match git_read(&cwd, &["merge-tree", "--write-tree", "--name-only", "--no-messages", &current, &source.sha]) {
            Ok(output) => (true, output),
            Err(error @ Error::Git { .. }) if super::runner::exit_code(&error) == Some(1) => {
                let Error::Git { output, .. } = error else { unreachable!() };
                (false, output)
            }
            Err(error) => return Err(error),
        };
        // A failed command's output is stderr then stdout; stdout starts with the tree id.
        let is_oid = |line: &str| line.len() >= 40 && line.chars().all(|c| c.is_ascii_hexdigit());
        let mut lines = output.lines().map(str::trim).skip_while(|line| !is_oid(line));
        let tree = lines.next().unwrap_or_default().to_string();
        if !clean {
            source.conflicts = lines.filter(|line| !line.is_empty()).map(String::from).collect();
            if source.conflicts.is_empty() {
                source.conflicts.push(String::from("?"));
            }
            continue;
        }
        let message = format!("kapygit conflict prediction: {} into {}", source.name, plan.target);
        current = git(
            &cwd,
            &["-c", "user.name=kapygit", "-c", "user.email=kapygit@localhost", "commit-tree", &tree, "-p", &current, "-p", &source.sha, "-m", &message],
        )?;
    }
    Ok(())
}

/// Revalidates the whole batch, then merges each plan's verified SHAs into its target. A
/// conflict stops the batch with the target checked out; with `return_to_branch` a repo goes
/// back to the branch it had checked out once its merges succeed.
pub fn execute_plans(
    plans: &[MergePlan],
    log: &dyn Fn(&str, &Path),
    on_complete: &mut dyn FnMut(&MergePlan),
    protected: &[String],
    return_to_branch: bool,
    on_conflict: OnConflict,
) -> Result<Vec<SkippedMerge>> {
    for plan in plans {
        validate_plan(plan, protected)?;
    }
    let mut skipped: Vec<SkippedMerge> = Vec::new();
    'plans: for (index, plan) in plans.iter().enumerate() {
        // The first plan was validated just above; the others again, as earlier repos took time.
        if index > 0 {
            validate_plan(plan, protected)?;
        }
        let cwd = plan.path.as_path();
        let original = git(cwd, &["branch", "--show-current"])?;
        git(cwd, &["switch", &plan.target])?;
        let mut expected = plan.target_sha.clone();
        for source in &plan.sources {
            // HEAD's SHA and branch come from the same `git status` as the clean check.
            let head = clean_working_state(cwd)?;
            if head.head_sha != expected || head.branch != plan.target {
                return Err(Error::refused(t!("HEAD đã thay đổi bên ngoài ứng dụng; dừng merge.")));
            }
            if git(cwd, &["rev-parse", "--verify", &format!("refs/heads/{}", source.name)])? != source.sha {
                return Err(Error::refused(t!("{0} đã thay đổi; tạo preview mới.", source.name)));
            }
            if ancestor(cwd, &source.sha, &expected)? {
                log(&t!("✓ {0} · đã có trong {1}", source.name, plan.target), cwd);
                continue;
            }
            log(&format!("{} · merge {} → {}", base_name(cwd), source.name, plan.target), cwd);
            // Merge the verified SHA (not the moving ref) but keep Git's branch-named message.
            let message = format!("Merge branch '{}' into {}", source.name, plan.target);
            if let Err(error) = git(cwd, &["merge", "--no-edit", "-m", &message, &source.sha]) {
                let files = git(cwd, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
                if on_conflict == OnConflict::SkipRepo && !files.is_empty() && operation(cwd)? == "MERGE_HEAD" {
                    git(cwd, &["merge", "--abort"])?;
                    let names: Vec<String> = files.lines().map(String::from).collect();
                    log(
                        &t!("⚠ {0}: merge {1} xung đột ({2}); đã abort, bỏ qua phần còn lại của repo này.", base_name(cwd), source.name, names.join(", ")),
                        cwd,
                    );
                    skipped.push(SkippedMerge { path: plan.path.clone(), target: plan.target.clone(), source: source.name.clone(), files: names });
                    if return_to_branch && !original.is_empty() && original != plan.target {
                        assert_clean(cwd)?;
                        git(cwd, &["switch", &original])?;
                        log(&t!("↩ {0} · quay lại {1}", base_name(cwd), original), cwd);
                    }
                    continue 'plans;
                }
                let detail = if files.is_empty() {
                    error.to_string()
                } else {
                    t!("Xung đột: {0}. Nhấn A để abort hoặc xử lý bằng Git.", files.lines().collect::<Vec<_>>().join(", "))
                };
                return Err(Error::refused(t!("{0}: merge {1} dừng. {2}\nCác merge thành công trước đó vẫn được giữ.", base_name(cwd), source.name, detail)));
            }
            expected = git(cwd, &["rev-parse", "HEAD"])?;
            log(&format!("✓ {} → {}", source.name, plan.target), cwd);
        }
        if return_to_branch && !original.is_empty() && original != plan.target {
            assert_clean(cwd)?;
            git(cwd, &["switch", &original])?;
            log(&t!("↩ {0} · quay lại {1}", base_name(cwd), original), cwd);
        }
        on_complete(plan);
    }
    Ok(skipped)
}

pub fn abort_merge(cwd: &Path) -> Result<()> {
    if operation(cwd)? != "MERGE_HEAD" {
        return Err(Error::refused(t!("Repo này không có merge đang chờ.")));
    }
    git(cwd, &["merge", "--abort"]).map(|_| ())
}
