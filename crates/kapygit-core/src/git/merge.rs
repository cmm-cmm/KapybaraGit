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
    /// [`predict_conflicts`] ran on this plan, so an empty `conflicts` means predicted clean.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub predicted: bool,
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
    plan_merge_with_status(cwd, target, selected, protected).map(|(plan, _)| plan)
}

/// [`plan_merge`] with the status it read, so a caller needs no second read for upstreams.
pub fn plan_merge_with_status(
    cwd: &Path,
    target: &str,
    selected: Option<&HashSet<String>>,
    protected: &[String],
) -> Result<(MergePlan, super::status::RepoStatus)> {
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
    let plan = MergePlan {
        path: cwd.to_path_buf(),
        target: target.to_string(),
        target_sha: target_branch.sha.clone(),
        sources,
        protected_branches: if protected.is_empty() { Vec::new() } else { protected_branch_names(protected) },
        predicted: false,
    };
    Ok((plan, state))
}

/// Refuses a plan whose target or sources moved, is protected, or whose repo is not clean.
pub fn validate_plan(plan: &MergePlan, protected: &[String]) -> Result<()> {
    validate_plan_state(plan, protected).map(|_| ())
}

/// [`validate_plan`], returning the status it read (the checked-out branch is in it).
fn validate_plan_state(plan: &MergePlan, protected: &[String]) -> Result<super::status::RepoStatus> {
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
    Ok(state)
}

fn base_name(path: &Path) -> String {
    crate::config::repo_label(path)
}

/// Predicts, without touching the working tree, index or refs, which sources of `plan` would
/// conflict: each source is merged in order onto the result of the ones before it with
/// `git merge-tree --write-tree` (Git 2.38). A source predicted to conflict is left out of the
/// following steps, as a skipped repository would leave it. Only unreferenced objects are
/// written, which `git gc` removes.
pub fn predict_conflicts(plan: &mut MergePlan) -> Result<()> {
    if !predict_in_one_process(plan)? {
        predict_step_by_step(plan)?;
    }
    plan.predicted = true;
    Ok(())
}

/// The commits of the sources that `target` lacks, each with its parents: one `rev-list` for
/// the whole plan.
fn source_history(cwd: &Path, target: &str, sources: &[&MergeSource]) -> Result<HashMap<String, Vec<String>>> {
    let mut input = format!("^{target}\n");
    for source in sources {
        input.push_str(&source.sha);
        input.push('\n');
    }
    let options = super::runner::GitOptions {
        input: Some(input),
        max_output: super::runner::PARSE_LIMIT,
        overflow: super::runner::Overflow::Error,
        ..super::runner::GitOptions::default()
    };
    let output = super::runner::run(cwd, &["rev-list", "--parents", "--stdin"], &options)?;
    Ok(output
        .lines()
        .filter_map(|line| {
            let mut ids = line.split(' ').map(String::from);
            Some((ids.next()?, ids.collect()))
        })
        .collect())
}

/// Commits of `history` reachable from `start` (itself included), and the parents met outside
/// `history`, which the target already has.
fn reach(history: &HashMap<String, Vec<String>>, start: &str) -> (HashSet<String>, HashSet<String>) {
    let (mut inside, mut outside) = (HashSet::new(), HashSet::new());
    let mut stack = vec![start.to_string()];
    while let Some(commit) = stack.pop() {
        match history.get(&commit) {
            Some(parents) => {
                if inside.insert(commit) {
                    stack.extend(parents.iter().cloned());
                }
            }
            None => {
                outside.insert(commit);
            }
        }
    }
    (inside, outside)
}

/// The single best common ancestor of `source` and the target with the sources merged before
/// it (`merged`), or `None` when there are several (criss-cross histories, a branch that merged
/// the target in): the exact, step-by-step path handles those.
fn chain_base(cwd: &Path, history: &HashMap<String, Vec<String>>, source: &str, merged: &HashSet<String>) -> Result<Option<String>> {
    let (inside, outside) = reach(history, source);
    let shared: Vec<&String> = inside.iter().filter(|commit| merged.contains(*commit)).collect();
    // Everything an element of `shared` reaches, except itself, is not a best ancestor.
    let mut below_inside = HashSet::new();
    let mut below_outside = HashSet::new();
    for commit in &shared {
        for parent in history.get(*commit).into_iter().flatten() {
            let (parents_inside, parents_outside) = reach(history, parent);
            below_inside.extend(parents_inside);
            below_outside.extend(parents_outside);
            if !history.contains_key(parent) {
                below_outside.insert(parent.clone());
            }
        }
    }
    let mut best: Vec<&String> = shared.into_iter().filter(|commit| !below_inside.contains(*commit)).collect();
    best.extend(outside.iter().filter(|commit| !below_outside.contains(*commit)));
    if best.len() <= 1 {
        return Ok(best.first().map(|commit| (*commit).clone()));
    }
    // A branch that merged the target in meets the target's history twice; Git keeps the
    // newest of those commits.
    let mut args = vec!["merge-base", "--independent"];
    args.extend(best.iter().map(|commit| commit.as_str()));
    let independent = git_read(cwd, &args)?;
    let mut lines = independent.lines();
    Ok(match (lines.next(), lines.next()) {
        (Some(one), None) => Some(one.trim().to_string()),
        _ => None,
    })
}

/// [`predict_step_by_step`] in a single Git process and without writing commits: Git 2.45 and
/// later merge trees with a given merge base, so `git merge-tree --stdin` takes each source onto
/// the tree of the merges before it. The merge bases come from one `rev-list`. Returns false,
/// having changed nothing, when Git is older or a source has more than one best merge base.
fn predict_in_one_process(plan: &mut MergePlan) -> Result<bool> {
    let cwd = plan.path.clone();
    let wanted: Vec<&MergeSource> = plan.sources.iter().filter(|source| source.commits > 0).collect();
    if wanted.is_empty() {
        plan.sources.iter_mut().for_each(|source| source.conflicts.clear());
        return Ok(true);
    }
    let history = source_history(&cwd, &plan.target_sha, &wanted)?;
    let mut tree = git(&cwd, &["rev-parse", &format!("{}^{{tree}}", plan.target_sha)])?;
    let mut session =
        super::runner::Session::start(&cwd, &["merge-tree", "--stdin", "--write-tree", "--name-only", "--no-messages"], std::time::Duration::from_secs(120))?;
    let mut merged: HashSet<String> = HashSet::new();
    let mut found: Vec<Vec<String>> = Vec::with_capacity(plan.sources.len());
    for source in &plan.sources {
        // Already in the target, or in a source merged before it: nothing to merge.
        if source.commits == 0 || !history.contains_key(&source.sha) || merged.contains(&source.sha) {
            found.push(Vec::new());
            continue;
        }
        let Some(base) = chain_base(&cwd, &history, &source.sha, &merged)? else { return Ok(false) };
        if session.send(&format!("{base} -- {tree} {}", source.sha)).is_err() {
            return Ok(false);
        }
        // Each answer: status (1 clean, 0 conflicts), the tree, conflicted paths, an empty field.
        let Some(status) = session.field() else { return Ok(false) };
        let Some(result) = session.field() else { return Ok(false) };
        let mut paths = Vec::new();
        loop {
            match session.field() {
                Some(path) if path.is_empty() => break,
                Some(path) => paths.push(path),
                None => return Ok(false),
            }
        }
        match status.as_str() {
            "1" => {
                tree = result;
                merged.extend(reach(&history, &source.sha).0);
                found.push(Vec::new());
            }
            "0" => found.push(if paths.is_empty() { vec![String::from("?")] } else { paths }),
            _ => return Ok(false),
        }
    }
    for (source, conflicts) in plan.sources.iter_mut().zip(found) {
        source.conflicts = conflicts;
    }
    Ok(true)
}

/// One `merge-tree` and one `commit-tree` per source, for any Git and any history. Public for
/// the tests that compare it with [`predict_conflicts`].
#[doc(hidden)]
pub fn predict_step_by_step(plan: &mut MergePlan) -> Result<()> {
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
///
/// Repositories are independent, so when no merge should stop the batch up to
/// [`MERGE_THREADS`] of them merge side by side; the sources of one repository (and worktrees
/// sharing its object store) still merge in order. If a merge stops the batch anyway, no further
/// repository starts; those already running finish, so a repository is never left half merged
/// unless its own merge stopped. A request to stop ([`crate::cancel`]) is honoured between two
/// merges: what was merged stays, and the repository goes back to its branch as after a success.
pub fn execute_plans(
    plans: &[MergePlan],
    log: &(dyn Fn(&str, &Path) + Sync),
    on_complete: &mut (dyn FnMut(&MergePlan) + Send),
    protected: &[String],
    return_to_branch: bool,
    on_conflict: OnConflict,
) -> Result<Vec<SkippedMerge>> {
    let mut checked = Vec::with_capacity(plans.len());
    for plan in plans {
        checked.push(validate_plan_state(plan, protected)?);
    }
    // One plan runs right after the check above: its status needs no second read.
    let fresh = if plans.len() == 1 { checked.pop() } else { None };
    // Side by side only when no merge is expected to stop the batch: the user chose to skip
    // conflicting repositories, or every plan was predicted clean. Otherwise one at a time, so a
    // conflict leaves every later repository untouched.
    let clean = plans.iter().all(|plan| plan.predicted && plan.sources.iter().all(|source| source.conflicts.is_empty()));
    let groups = if plans.len() == 1 { vec![vec![0]] } else { same_store_groups(plans) };
    let threads = if on_conflict == OnConflict::SkipRepo || clean { MERGE_THREADS.min(groups.len()).max(1) } else { 1 };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let on_complete = std::sync::Mutex::new(on_complete);
    // Per plan: its outcome, so results come back in plan order whatever finished first.
    let outcomes: Vec<std::sync::Mutex<Option<Result<Option<SkippedMerge>>>>> = plans.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let work = || {
        use std::sync::atomic::Ordering;
        loop {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let group = next.fetch_add(1, Ordering::SeqCst);
            let Some(indexes) = groups.get(group) else { return };
            for &index in indexes {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                if crate::cancel::requested() {
                    *outcomes[index].lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Err(Error::Cancelled));
                    return;
                }
                let plan = &plans[index];
                let outcome = merge_plan(plan, fresh.as_ref(), log, protected, return_to_branch, on_conflict);
                match &outcome {
                    Ok(None) => (on_complete.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))(plan),
                    Ok(Some(_)) => {}
                    Err(_) => stop.store(true, Ordering::SeqCst),
                }
                *outcomes[index].lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(outcome);
            }
        }
    };
    if threads == 1 {
        work();
    } else {
        std::thread::scope(|scope| {
            let token = crate::cancel::current();
            for _ in 0..threads {
                let token = token.clone();
                scope.spawn(move || crate::cancel::with(token, work));
            }
        });
    }
    let mut skipped = Vec::new();
    let mut cancelled = false;
    for outcome in outcomes {
        match outcome.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner()) {
            Some(Ok(Some(skip))) => skipped.push(skip),
            // A merge that failed matters more than the request to stop.
            Some(Err(Error::Cancelled)) => cancelled = true,
            Some(Err(error)) => return Err(error),
            _ => {}
        }
    }
    if cancelled { Err(Error::Cancelled) } else { Ok(skipped) }
}

/// How many repositories a batch merges at once.
pub const MERGE_THREADS: usize = 4;

/// Plan indexes grouped by Git object store, in plan order: worktrees of one repository merge
/// one after the other, never side by side.
fn same_store_groups(plans: &[MergePlan]) -> Vec<Vec<usize>> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (index, plan) in plans.iter().enumerate() {
        let store = git(&plan.path, &["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .map(|dir| dir.trim().replace('\\', "/").to_lowercase())
            .unwrap_or_else(|_| plan.path.to_string_lossy().into_owned());
        match groups.iter_mut().find(|(key, _)| *key == store) {
            Some((_, indexes)) => indexes.push(index),
            None => groups.push((store, vec![index])),
        }
    }
    groups.into_iter().map(|(_, indexes)| indexes).collect()
}

/// Merges one plan. `Ok(Some(_))` is a repository left out after a conflict (`SkipRepo`).
fn merge_plan(
    plan: &MergePlan,
    fresh: Option<&super::status::RepoStatus>,
    log: &(dyn Fn(&str, &Path) + Sync),
    protected: &[String],
    return_to_branch: bool,
    on_conflict: OnConflict,
) -> Result<Option<SkippedMerge>> {
    // Again right before writing, as other repositories took time; a single plan was checked a
    // moment ago, in this call.
    let state = match fresh {
        Some(state) => state.clone(),
        None => validate_plan_state(plan, protected)?,
    };
    let cwd = plan.path.as_path();
    let original = state.branch.clone();
    git(cwd, &["switch", &plan.target])?;
    // validate_plan has just checked the tree is clean and every SHA is the previewed one.
    // From here each merge costs two Git processes: the merge and one read of HEAD after it.
    let head = clean_working_state(cwd)?;
    if head.head_sha != plan.target_sha || head.branch != plan.target {
        return Err(Error::refused(t!("HEAD đã thay đổi bên ngoài ứng dụng; dừng merge.")));
    }
    let go_back = || -> Result<()> {
        if return_to_branch && !original.is_empty() && original != plan.target {
            assert_clean(cwd)?;
            git(cwd, &["switch", &original])?;
            log(&t!("↩ {0} · quay lại {1}", base_name(cwd), original), cwd);
        }
        Ok(())
    };
    let mut expected = plan.target_sha.clone();
    for source in &plan.sources {
        if source.commits == 0 {
            log(&t!("✓ {0} · đã có trong {1}", source.name, plan.target), cwd);
            continue;
        }
        if crate::cancel::requested() {
            go_back()?;
            return Err(Error::Cancelled);
        }
        log(&format!("{} · merge {} → {}", base_name(cwd), source.name, plan.target), cwd);
        // Merge the verified SHA (not the moving ref) but keep Git's branch-named message.
        let message = format!("Merge branch '{}' into {}", source.name, plan.target);
        if let Err(error) = git(cwd, &["merge", "--no-edit", "-m", &message, &source.sha]) {
            let files = git(cwd, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
            if on_conflict == OnConflict::SkipRepo && !files.is_empty() && operation(cwd)? == "MERGE_HEAD" {
                git(cwd, &["merge", "--abort"])?;
                let names: Vec<String> = files.lines().map(String::from).collect();
                log(&t!("⚠ {0}: merge {1} xung đột ({2}); đã abort, bỏ qua phần còn lại của repo này.", base_name(cwd), source.name, names.join(", ")), cwd);
                go_back()?;
                return Ok(Some(SkippedMerge { path: plan.path.clone(), target: plan.target.clone(), source: source.name.clone(), files: names }));
            }
            let detail = if files.is_empty() {
                error.to_string()
            } else {
                t!("Xung đột ở {0}. Repo đang chờ xử lý: giải quyết rồi hoàn tất merge, hoặc A để hủy merge.", files.lines().collect::<Vec<_>>().join(", "))
            };
            return Err(Error::refused(t!("{0}: merge {1} dừng. {2}\nCác merge thành công trước đó vẫn được giữ.", base_name(cwd), source.name, detail)));
        }
        // HEAD's SHA and branch in one read: the merge must have stayed on the target.
        let after = git(cwd, &["rev-parse", "HEAD", "--symbolic-full-name", "HEAD"])?;
        let mut lines = after.lines();
        let (sha, branch) = (lines.next().unwrap_or_default().trim().to_string(), lines.next().unwrap_or_default().trim().to_string());
        if branch != format!("refs/heads/{}", plan.target) {
            return Err(Error::refused(t!("HEAD đã thay đổi bên ngoài ứng dụng; dừng merge.")));
        }
        if sha == expected {
            // A source an earlier source already brought in: Git had nothing to merge.
            log(&t!("✓ {0} · đã có trong {1}", source.name, plan.target), cwd);
            continue;
        }
        expected = sha;
        log(&format!("✓ {} → {}", source.name, plan.target), cwd);
    }
    go_back()?;
    Ok(None)
}

/// A merge that stopped on a conflict, as the repository shows it now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeInProgress {
    pub path: PathBuf,
    /// The checked-out branch the merge writes to.
    pub target: String,
    /// The branch being merged in, from `MERGE_MSG`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Files still in conflict (unmerged in the index).
    pub files: Vec<String>,
}

/// The merge in progress in `cwd`, or `None` when there is none.
pub fn merge_in_progress(cwd: &Path) -> Result<Option<MergeInProgress>> {
    if operation(cwd)? != "MERGE_HEAD" {
        return Ok(None);
    }
    let files = git(cwd, &["diff", "--name-only", "--diff-filter=U"])?;
    let target = match super::status::head_branch(cwd) {
        Some(branch) => branch,
        None => git(cwd, &["branch", "--show-current"])?.trim().to_string(),
    };
    Ok(Some(MergeInProgress {
        path: cwd.to_path_buf(),
        target,
        source: super::status::merge_message_source(cwd),
        files: files.lines().filter(|line| !line.is_empty()).map(str::to_string).collect(),
    }))
}

pub fn abort_merge(cwd: &Path) -> Result<()> {
    if operation(cwd)? != "MERGE_HEAD" {
        return Err(Error::refused(t!("Repo này không có merge đang chờ.")));
    }
    git(cwd, &["merge", "--abort"]).map(|_| ())
}
