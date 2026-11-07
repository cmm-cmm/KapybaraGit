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

/// Fetch, then fast-forward every upstream and, when `import_remote`, create local branches for
/// remote-only ones. All refs are validated before any local branch changes.
pub fn synchronize(cwd: &Path, log: Log, import_remote: bool) -> Result<()> {
    assert_clean(cwd)?;
    fetch_remotes(cwd, log)?;
    assert_clean(cwd)?;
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
    let choose = |branch: &str| -> Result<Option<(String, String)>> {
        let refs = candidates.get(branch).cloned().unwrap_or_default();
        if let Some(origin) = refs.iter().find(|(reference, _)| *reference == format!("origin/{branch}")) {
            return Ok(Some(origin.clone()));
        }
        match refs.len() {
            0 => Ok(None),
            1 => Ok(Some(refs[0].clone())),
            _ => Err(Error::refused(t!("{0} có ở nhiều remote. Tạo nhánh local và chọn upstream trước.", branch))),
        }
    };
    let mut updates: Vec<Update> = Vec::new();
    let mut tracking: Vec<(String, String)> = Vec::new();
    for branch in &state.branches {
        let upstream =
            if branch.upstream.is_empty() { choose(&branch.name)?.map(|(reference, _)| reference).unwrap_or_default() } else { branch.upstream.clone() };
        if upstream.is_empty() || !state.remotes.iter().any(|remote| upstream.starts_with(&format!("{remote}/"))) {
            continue;
        }
        let Some(remote_sha) = remote_shas.get(&upstream).cloned() else {
            return Err(Error::refused(t!("{0}: upstream {1} đã bị xóa hoặc không fetch được.", branch.name, upstream)));
        };
        if branch.upstream.is_empty() {
            tracking.push((branch.name.clone(), upstream.clone()));
        }
        if remote_sha == branch.sha {
            continue;
        }
        if ancestor(cwd, &remote_sha, &branch.sha)? {
            log(&t!("{0}: local ahead, giữ commit local", branch.name));
            continue;
        }
        if !ancestor(cwd, &branch.sha, &remote_sha)? {
            return Err(Error::refused(t!("{0} phân kỳ với {1}. Hãy rebase/merge thủ công trước.", branch.name, upstream)));
        }
        if let Some(location) = occupied.get(&branch.name) {
            if !same_path(location, cwd) {
                return Err(Error::refused(t!("{0} đang được dùng tại worktree {1}", branch.name, location.display())));
            }
        }
        updates.push(Update { name: branch.name.clone(), sha: remote_sha, old: branch.sha.clone(), upstream });
    }
    if import_remote {
        let local: HashSet<&str> = state.branches.iter().map(|branch| branch.name.as_str()).collect();
        for branch in candidates.keys() {
            if local.contains(branch.as_str()) {
                continue;
            }
            let (reference, sha) = choose(branch)?.expect("candidate has a ref");
            // update-ref below still rejects any invalid refs/heads/<name> before creating anything.
            if branch == "HEAD" || branch.starts_with('-') {
                return Err(Error::refused(t!("{0}: tên nhánh không hợp lệ cho branch local.", reference)));
            }
            updates.push(Update { name: branch.clone(), sha, old: String::new(), upstream: reference });
        }
    }
    for (branch, upstream) in &tracking {
        git(cwd, &["branch", &format!("--set-upstream-to={upstream}"), branch])?;
    }
    let current = updates.iter().position(|update| !update.old.is_empty() && update.name == state.branch);
    if let Some(index) = current {
        // Only the checked-out branch touches the working tree, so only it needs a clean tree.
        assert_clean(cwd)?;
        git(cwd, &["merge", "--ff-only", &updates[index].sha])?;
        log(&format!("↓ {} · fast-forward", updates[index].name));
    }
    let others: Vec<&Update> = updates.iter().enumerate().filter(|(index, _)| Some(*index) != current).map(|(_, update)| update).collect();
    if !others.is_empty() {
        let head = git(cwd, &["branch", "--show-current"])?;
        let head = if head.is_empty() { "(detached)".to_string() } else { head };
        if head != state.branch {
            return Err(Error::refused(t!("HEAD đã thay đổi bên ngoài ứng dụng trong lúc đồng bộ; dừng trước khi cập nhật nhánh.")));
        }
        // One atomic transaction: `update` compares the old SHA, `create` fails if the branch appeared.
        let input: String = others
            .iter()
            .map(|update| {
                if update.old.is_empty() {
                    format!("create refs/heads/{} {}\n", update.name, update.sha)
                } else {
                    format!("update refs/heads/{} {} {}\n", update.name, update.sha, update.old)
                }
            })
            .collect();
        run(cwd, &["update-ref", "-m", "kapybara-git: synchronize", "--stdin"], &GitOptions { input: Some(input), ..GitOptions::default() })?;
        for update in &others {
            if update.old.is_empty() {
                git(cwd, &["branch", &format!("--set-upstream-to={}", update.upstream), &update.name])?;
                log(&format!("+ {} ← {}", update.name, update.upstream));
            } else {
                log(&format!("↓ {} · fast-forward", update.name));
            }
        }
    }
    log(&t!("{0} · đồng bộ xong ({1} nhánh cập nhật)", name(cwd), updates.len()));
    Ok(())
}
