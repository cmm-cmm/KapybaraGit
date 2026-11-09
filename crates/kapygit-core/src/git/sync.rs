//! Fetch every remote, then fast-forward local branches and import remote-only branches.
//! Never resets, rebases or force-updates: a divergent branch stops the sync.

use super::paths::same_path;
use super::runner::{GitOptions, git, git_read, run};
use super::status::{ancestor, assert_clean, occupied_branches, status};
use crate::error::{Error, Result};
use crate::t;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

/// Progress messages for the activity log, tagged with the repository.
pub type Log<'a> = &'a dyn Fn(&str);

fn name(cwd: &Path) -> String {
    cwd.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
fn long(args: &[&str], cwd: &Path) -> Result<String> {
    run(cwd, args, &GitOptions { timeout: Duration::from_secs(300), ..GitOptions::default() })
}

/// Fetch remote refs without changing local branches, HEAD or the working tree.
pub fn fetch_remotes(cwd: &Path, log: Log) -> Result<()> {
    log(&format!("{} · fetch --all --prune", name(cwd)));
    long(&["fetch", "--all", "--prune"], cwd)?;
    // Single-branch clones and skipFetchAll remotes still need every remote head.
    for remote in git(cwd, &["remote"])?.lines().filter(|line| !line.is_empty()) {
        let specs = git(cwd, &["config", "--get-all", &format!("remote.{remote}.fetch")]).unwrap_or_default();
        let skip = git(cwd, &["config", "--bool", "--get", &format!("remote.{remote}.skipFetchAll")]).unwrap_or_default();
        let wildcard = format!("refs/heads/*:refs/remotes/{remote}/*");
        let full = specs.lines().any(|spec| spec.trim_start_matches('+') == wildcard);
        if skip == "true" || specs.lines().any(|spec| spec.starts_with('^')) || !full {
            log(&t!("{0} · fetch toàn bộ nhánh (bổ sung refspec)", remote));
            long(&["fetch", "--prune", "--", remote, &format!("+{wildcard}")], cwd)?;
            if !full {
                // Git needs a persistent remote mapping to establish new upstreams.
                git(cwd, &["config", "--local", "--add", &format!("remote.{remote}.fetch"), &format!("+{wildcard}")])?;
                log(&t!("{0} · đã thêm fetch refspec cho toàn bộ nhánh", remote));
            }
        }
    }
    Ok(())
}

struct Update {
    name: String,
    sha: String,
    old: String,
    upstream: String,
}

/// A local branch [`pull_all`] left alone, and why.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Skipped {
    pub branch: String,
    pub reason: String,
}

/// A branch [`pull_all`] fast-forwarded or created.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pulled {
    pub branch: String,
    pub upstream: String,
    /// Commits it gained; for a created branch, 0.
    pub commits: u32,
}

/// What [`pull_all`] did in one repository.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullSummary {
    pub root: String,
    pub updated: Vec<Pulled>,
    pub created: Vec<Pulled>,
    /// Local branches with commits their upstream lacks: kept as they are.
    pub ahead: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub up_to_date: usize,
}

/// How a problem with one branch is handled: [`synchronize`] stops, [`pull_all`] skips it.
struct Problems<'a> {
    strict: bool,
    skipped: &'a mut Vec<Skipped>,
}

impl Problems<'_> {
    /// `Err` in strict mode; otherwise records the branch as skipped and returns `Ok`.
    fn report(&mut self, branch: &str, reason: String) -> Result<()> {
        if self.strict {
            return Err(Error::refused(reason));
        }
        self.skipped.push(Skipped { branch: branch.to_string(), reason });
        Ok(())
    }
}

struct Collected {
    updates: Vec<Update>,
    tracking: Vec<(String, String)>,
    ahead: Vec<String>,
    up_to_date: usize,
    branch: String,
}

/// Every fast-forward and every branch to create, validated before anything changes.
fn collect(cwd: &Path, log: Log, import_remote: bool, problems: &mut Problems) -> Result<Collected> {
    let state = status(cwd)?;
    let occupied = occupied_branches(cwd)?;
    let listing = git_read(cwd, &["for-each-ref", "--format=%(refname)%09%(objectname)%09%(symref)", "refs/remotes/"])?;
    let mut remotes = state.remotes.clone();
    remotes.sort_by_key(|remote| std::cmp::Reverse(remote.len()));
    let mut candidates: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut remote_shas: HashMap<String, String> = HashMap::new();
    for line in listing.lines().filter(|line| !line.is_empty()) {
        let parts: Vec<&str> = line.split('\t').collect();
        let reference = parts[0].trim_start_matches("refs/remotes/").to_string();
        let sha = parts.get(1).unwrap_or(&"").to_string();
        remote_shas.insert(reference.clone(), sha.clone());
        if parts.get(2).map(|symref| !symref.is_empty()).unwrap_or(false) {
            continue;
        }
        if let Some(remote) = remotes.iter().find(|remote| reference.starts_with(&format!("{remote}/"))) {
            let branch = reference[remote.len() + 1..].to_string();
            candidates.entry(branch).or_default().push((reference, sha));
        }
    }
    let choose = |branch: &str| -> std::result::Result<Option<(String, String)>, String> {
        let refs = candidates.get(branch).cloned().unwrap_or_default();
        if let Some(origin) = refs.iter().find(|(reference, _)| *reference == format!("origin/{branch}")) {
            return Ok(Some(origin.clone()));
        }
        match refs.len() {
            0 => Ok(None),
            1 => Ok(Some(refs[0].clone())),
            _ => Err(t!("{0} có ở nhiều remote. Tạo nhánh local và chọn upstream trước.", branch)),
        }
    };
    let mut collected = Collected { updates: Vec::new(), tracking: Vec::new(), ahead: Vec::new(), up_to_date: 0, branch: state.branch.clone() };
    for branch in &state.branches {
        let upstream = if branch.upstream.is_empty() {
            match choose(&branch.name) {
                Ok(found) => found.map(|(reference, _)| reference).unwrap_or_default(),
                Err(reason) => {
                    problems.report(&branch.name, reason)?;
                    continue;
                }
            }
        } else {
            branch.upstream.clone()
        };
        if upstream.is_empty() || !state.remotes.iter().any(|remote| upstream.starts_with(&format!("{remote}/"))) {
            continue;
        }
        let Some(remote_sha) = remote_shas.get(&upstream).cloned() else {
            problems.report(&branch.name, t!("{0}: upstream {1} đã bị xóa hoặc không fetch được.", branch.name, upstream))?;
            continue;
        };
        if branch.upstream.is_empty() {
            collected.tracking.push((branch.name.clone(), upstream.clone()));
        }
        if remote_sha == branch.sha {
            collected.up_to_date += 1;
            continue;
        }
        if ancestor(cwd, &remote_sha, &branch.sha)? {
            log(&t!("{0}: local ahead, giữ commit local", branch.name));
            collected.ahead.push(branch.name.clone());
            continue;
        }
        if !ancestor(cwd, &branch.sha, &remote_sha)? {
            problems.report(&branch.name, t!("{0} phân kỳ với {1}. Hãy rebase/merge thủ công trước.", branch.name, upstream))?;
            continue;
        }
        if let Some(location) = occupied.get(&branch.name)
            && !same_path(location, cwd)
        {
            problems.report(&branch.name, t!("{0} đang được dùng tại worktree {1}", branch.name, location.display()))?;
            continue;
        }
        collected.updates.push(Update { name: branch.name.clone(), sha: remote_sha, old: branch.sha.clone(), upstream });
    }
    if import_remote {
        let local: HashSet<&str> = state.branches.iter().map(|branch| branch.name.as_str()).collect();
        for branch in candidates.keys() {
            if local.contains(branch.as_str()) {
                continue;
            }
            let (reference, sha) = match choose(branch) {
                Ok(found) => found.expect("candidate has a ref"),
                Err(reason) => {
                    problems.report(branch, reason)?;
                    continue;
                }
            };
            // update-ref below still rejects any invalid refs/heads/<name> before creating anything.
            if branch == "HEAD" || branch.starts_with('-') {
                problems.report(branch, t!("{0}: tên nhánh không hợp lệ cho branch local.", reference))?;
                continue;
            }
            collected.updates.push(Update { name: branch.clone(), sha, old: String::new(), upstream: reference });
        }
    }
    Ok(collected)
}

/// Writes what [`collect`] validated: the checked-out branch through `merge --ff-only`, every
/// other branch in one atomic `update-ref` transaction. The checked-out branch needs a clean
/// tree: without one it stops a strict sync and is skipped otherwise.
fn apply(cwd: &Path, log: Log, collected: &Collected, problems: &mut Problems) -> Result<Vec<usize>> {
    for (branch, upstream) in &collected.tracking {
        git(cwd, &["branch", &format!("--set-upstream-to={upstream}"), branch])?;
    }
    let updates = &collected.updates;
    let mut written: Vec<usize> = Vec::new();
    let current = updates.iter().position(|update| !update.old.is_empty() && update.name == collected.branch);
    if let Some(index) = current {
        // Only the checked-out branch touches the working tree, so only it needs a clean tree.
        match assert_clean(cwd) {
            Ok(()) => {
                git(cwd, &["merge", "--ff-only", &updates[index].sha])?;
                log(&format!("↓ {} · fast-forward", updates[index].name));
                written.push(index);
            }
            Err(error) if !problems.strict => problems.report(&updates[index].name, error.to_string())?,
            Err(error) => return Err(error),
        }
    }
    let others: Vec<usize> = (0..updates.len()).filter(|index| Some(*index) != current).collect();
    if !others.is_empty() {
        let head = git(cwd, &["branch", "--show-current"])?;
        let head = if head.is_empty() { "(detached)".to_string() } else { head };
        if head != collected.branch {
            return Err(Error::refused(t!("HEAD đã thay đổi bên ngoài ứng dụng trong lúc đồng bộ; dừng trước khi cập nhật nhánh.")));
        }
        // One atomic transaction: `update` compares the old SHA, `create` fails if the branch appeared.
        let input: String = others
            .iter()
            .map(|index| {
                let update = &updates[*index];
                if update.old.is_empty() {
                    format!("create refs/heads/{} {}\n", update.name, update.sha)
                } else {
                    format!("update refs/heads/{} {} {}\n", update.name, update.sha, update.old)
                }
            })
            .collect();
        run(cwd, &["update-ref", "-m", "kapybara-git: synchronize", "--stdin"], &GitOptions { input: Some(input), ..GitOptions::default() })?;
        for index in &others {
            let update = &updates[*index];
            if update.old.is_empty() {
                git(cwd, &["branch", &format!("--set-upstream-to={}", update.upstream), &update.name])?;
                log(&format!("+ {} ← {}", update.name, update.upstream));
            } else {
                log(&format!("↓ {} · fast-forward", update.name));
            }
            written.push(*index);
        }
    }
    Ok(written)
}

/// Fetch, then fast-forward every upstream and, when `import_remote`, create local branches for
/// remote-only ones. All refs are validated before any local branch changes; any problem stops.
pub fn synchronize(cwd: &Path, log: Log, import_remote: bool) -> Result<()> {
    assert_clean(cwd)?;
    fetch_remotes(cwd, log)?;
    assert_clean(cwd)?;
    let mut skipped = Vec::new();
    let mut problems = Problems { strict: true, skipped: &mut skipped };
    let collected = collect(cwd, log, import_remote, &mut problems)?;
    apply(cwd, log, &collected, &mut problems)?;
    log(&t!("{0} · đồng bộ xong ({1} nhánh cập nhật)", name(cwd), collected.updates.len()));
    Ok(())
}

/// Pull every remote into local: fetch all remotes, fast-forward every local branch that trails
/// its upstream and create a local branch for each remote-only one. Unlike [`synchronize`], a
/// branch that cannot move (diverged, used by another worktree, the checked-out branch with
/// changes…) is skipped and reported instead of stopping the rest. Never merges or resets.
pub fn pull_all(cwd: &Path, log: Log) -> Result<PullSummary> {
    fetch_remotes(cwd, log)?;
    let mut skipped = Vec::new();
    let mut problems = Problems { strict: false, skipped: &mut skipped };
    let collected = collect(cwd, log, true, &mut problems)?;
    let written = apply(cwd, log, &collected, &mut problems)?;
    let mut summary =
        PullSummary { root: cwd.to_string_lossy().into_owned(), ahead: collected.ahead.clone(), up_to_date: collected.up_to_date, ..PullSummary::default() };
    for index in written {
        let update = &collected.updates[index];
        let pulled = |commits| Pulled { branch: update.name.clone(), upstream: update.upstream.clone(), commits };
        if update.old.is_empty() {
            summary.created.push(pulled(0));
        } else {
            let count = git(cwd, &["rev-list", "--count", &format!("{}..{}", update.old, update.sha)])?;
            summary.updated.push(pulled(count.trim().parse().unwrap_or(0)));
        }
    }
    summary.skipped = skipped;
    log(&t!("{0} · pull all xong: {1} cập nhật, {2} tạo mới, {3} bỏ qua", name(cwd), summary.updated.len(), summary.created.len(), summary.skipped.len()));
    Ok(summary)
}
