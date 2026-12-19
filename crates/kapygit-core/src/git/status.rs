//! Repository state: HEAD, changed paths, local branches with upstream tracking, remotes, the
//! Git operation in progress, and the safeguards built on them.

use super::fingerprint::{self, Layout};
use super::runner::{git, git_read, git_read_raw};
use crate::error::{Error, Result};
use crate::t;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    pub name: String,
    pub sha: String,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub current: bool,
    /// Already contained in the repository's merge target: merging it would change nothing.
    /// Only the Workspace read ([`status_for_display`]) fills it in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub merged: bool,
}

/// How the changed paths of a work tree split up, counted from the same `status --porcelain=v2`
/// read as [`RepoStatus::dirty`]. A path changed in the index and again in the work tree counts
/// as staged and as unstaged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeCounts {
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicts: u32,
}

impl ChangeCounts {
    /// No breakdown: a clean tree, or a status read before the counts existed.
    pub fn is_empty(&self) -> bool {
        *self == ChangeCounts::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    pub path: String,
    /// Checked-out branch, `(detached)` without one.
    pub branch: String,
    pub dirty: u32,
    #[serde(default, skip_serializing_if = "ChangeCounts::is_empty")]
    pub changes: ChangeCounts,
    /// `MERGE_HEAD`, `rebase-merge`… or empty.
    pub operation: String,
    /// The branch a merge in progress brings in, read from `MERGE_MSG` (`None` without a merge
    /// in progress or when Git did not name one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merging: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common_dir: Option<String>,
    pub branches: Vec<Branch>,
    pub remotes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<String>,
}

/// `main` and `master` are always protected; `additional` adds more (case-insensitive).
pub fn protected_branch_names(additional: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in ["main", "master"].iter().map(|name| name.to_string()).chain(additional.iter().cloned()) {
        let clean = name.trim().trim_start_matches("refs/heads/").to_lowercase();
        if !clean.is_empty() && !names.contains(&clean) {
            names.push(clean);
        }
    }
    names
}
pub fn is_protected_branch(name: &str, additional: &[String]) -> bool {
    protected_branch_names(additional).contains(&name.trim_start_matches("refs/heads/").to_lowercase())
}
pub fn assert_merge_target(target: &str, additional: &[String]) -> Result<()> {
    if is_protected_branch(target, additional) {
        return Err(Error::refused(t!("{0} là nhánh PROTECTED (read only), chỉ được xem hoặc pull; không được làm đích merge.", target)));
    }
    Ok(())
}
pub fn assert_merge_source(source: &str, additional: &[String]) -> Result<()> {
    if is_protected_branch(source, additional) {
        return Err(Error::refused(t!("{0} là nhánh PROTECTED (read only); không được merge vào bất kỳ nhánh nào.", source)));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkingState {
    pub branch: String,
    /// Empty before the first commit.
    pub head_sha: String,
    pub dirty: u32,
    pub changes: ChangeCounts,
    /// Every changed path (staged, unstaged, untracked, conflicted); a rename or copy is listed
    /// by its new path.
    pub paths: Vec<String>,
}

/// The path field of a porcelain v2 record: everything after its `fields` space-separated fields.
fn record_path(record: &str, fields: usize) -> Option<String> {
    record.splitn(fields + 1, ' ').nth(fields).map(str::to_string)
}

/// Parses `status --porcelain=v2 --branch -z`, counting each changed path once.
pub fn parse_working_state(porcelain: &str) -> Result<WorkingState> {
    let (mut branch, mut head, mut dirty) = (None::<String>, None::<String>, 0u32);
    let mut changes = ChangeCounts::default();
    let mut paths = Vec::new();
    // `1 XY …` and `2 XY …`: X is the index side, Y the work tree side, `.` unchanged.
    let mut count = |record: &str| {
        let mut codes = record[2..].chars();
        if codes.next().is_some_and(|x| x != '.') {
            changes.staged += 1;
        }
        if codes.next().is_some_and(|y| y != '.') {
            changes.unstaged += 1;
        }
    };
    let records: Vec<&str> = porcelain.split('\0').collect();
    let mut index = 0;
    while index < records.len() {
        let record = records[index];
        index += 1;
        if record.is_empty() {
            continue;
        }
        if let Some(rest) = record.strip_prefix("# branch.head ") {
            branch = Some(rest.to_string());
        } else if let Some(rest) = record.strip_prefix("# branch.oid ") {
            head = Some(rest.to_string());
        } else if record.starts_with("# ") {
            continue;
        } else if record.starts_with("1 ") && record.len() >= 4 {
            count(record);
            paths.extend(record_path(record, 8));
            dirty += 1;
        } else if record.starts_with("u ") {
            changes.conflicts += 1;
            paths.extend(record_path(record, 10));
            dirty += 1;
        } else if let Some(path) = record.strip_prefix("? ") {
            changes.untracked += 1;
            paths.push(path.to_string());
            dirty += 1;
        } else if record.starts_with("2 ") && record.len() >= 4 {
            count(record);
            paths.extend(record_path(record, 9));
            // Renames and copies carry the original path as the next record.
            if records.get(index).map(|next| next.is_empty()).unwrap_or(true) {
                return Err(Error::refused(t!("Không đọc đủ đường dẫn rename/copy của Git.")));
            }
            index += 1;
            dirty += 1;
        } else {
            return Err(Error::refused(t!("Không đọc được trạng thái working tree của Git.")));
        }
    }
    let valid = |sha: &str| sha == "(initial)" || (sha.len() >= 40 && sha.len() <= 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
    match (branch, head) {
        (Some(branch), Some(head)) if !branch.is_empty() && valid(&head) => {
            Ok(WorkingState { branch, head_sha: if head == "(initial)" { String::new() } else { head }, dirty, changes, paths })
        }
        _ => Err(Error::refused(t!("Không đọc được HEAD của Git."))),
    }
}

/// HEAD and all changed paths in one read, without refreshing or writing the index.
///
/// Pages often ask for the same work tree within moments of each other (the Branch page reads it
/// with the graph while the repo bar refreshes; the Stash page wants the changed paths). A read
/// that starts while another one for the same work tree is still running waits for that answer
/// instead of starting a second `git status`, unless a Git command that may write started or
/// ended in between ([`super::runner::write_generation`]).
pub fn read_working_state(cwd: &Path) -> Result<WorkingState> {
    shared::read(cwd, read_working_state_now)
}

/// [`read_working_state`] without sharing: always starts `git status`.
pub fn read_working_state_now(cwd: &Path) -> Result<WorkingState> {
    parse_working_state(&git_read_raw(
        cwd,
        &["--no-optional-locks", "status", "--porcelain=v2", "--branch", "--no-ahead-behind", "-z", "--untracked-files=all"],
    )?)
}

mod shared {
    use super::WorkingState;
    use crate::error::Result;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Condvar, Mutex};

    /// One `git status` and its answer: `None` while it runs, `Some(None)` when it failed.
    struct Flight {
        generation: u64,
        answer: Mutex<Option<Option<WorkingState>>>,
        done: Condvar,
    }

    static FLIGHTS: Mutex<Option<HashMap<PathBuf, Arc<Flight>>>> = Mutex::new(None);

    pub fn read(cwd: &Path, now: impl FnOnce(&Path) -> Result<WorkingState>) -> Result<WorkingState> {
        let generation = crate::git::runner::write_generation();
        let (flight, mine) = {
            let mut flights = FLIGHTS.lock().unwrap_or_else(|poison| poison.into_inner());
            let flights = flights.get_or_insert_with(HashMap::new);
            match flights.get(cwd) {
                Some(flight) if flight.generation == generation => (flight.clone(), false),
                _ => {
                    let flight = Arc::new(Flight { generation, answer: Mutex::new(None), done: Condvar::new() });
                    flights.insert(cwd.to_path_buf(), flight.clone());
                    (flight, true)
                }
            }
        };
        if mine {
            let result = now(cwd);
            // Only reads that asked while this one ran share it: a later read may follow a change
            // made with no Git command (an edited file), so it runs again.
            {
                let mut flights = FLIGHTS.lock().unwrap_or_else(|poison| poison.into_inner());
                if let Some(flights) = flights.as_mut() {
                    flights.retain(|_, other| !Arc::ptr_eq(other, &flight));
                }
            }
            *flight.answer.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(result.as_ref().ok().cloned());
            flight.done.notify_all();
            return result;
        }
        let mut answer = flight.answer.lock().unwrap_or_else(|poison| poison.into_inner());
        while answer.is_none() {
            answer = flight.done.wait(answer).unwrap_or_else(|poison| poison.into_inner());
        }
        match answer.clone().flatten() {
            Some(state) => Ok(state),
            // The shared read failed: this caller reads for itself and reports its own error.
            None => {
                drop(answer);
                now(cwd)
            }
        }
    }
}

use fingerprint::OPERATIONS;

/// Where Git keeps this work tree's state: read from `.git` (see [`fingerprint::read_layout`]),
/// or else resolved by `git rev-parse`, and then cached. `None` when a path contains a newline
/// and cannot be framed by lines.
fn layout(cwd: &Path) -> Result<Option<Layout>> {
    if let Some(layout) = fingerprint::layout(cwd) {
        return Ok(Some(layout));
    }
    if let Some(layout) = fingerprint::read_layout(cwd) {
        fingerprint::store_layout(cwd, layout.clone());
        return Ok(Some(layout));
    }
    let mut args = vec!["rev-parse", "--path-format=absolute", "--git-common-dir", "--git-dir"];
    for name in OPERATIONS {
        args.push("--git-path");
        args.push(name);
    }
    let output = git_read(cwd, &args)?;
    let lines: Vec<&str> = output.lines().collect();
    if lines.len() != OPERATIONS.len() + 2 {
        return Ok(None);
    }
    let layout = Layout {
        common_dir: cwd.join(lines[0]),
        git_dir: cwd.join(lines[1]),
        markers: OPERATIONS.iter().zip(&lines[2..]).map(|(name, location)| (*name, cwd.join(location))).collect(),
    };
    fingerprint::store_layout(cwd, layout.clone());
    Ok(Some(layout))
}

/// The pending Git operation, and the Git directory that all linked worktrees share.
pub fn operation_and_common_dir(cwd: &Path) -> Result<(String, Option<String>)> {
    if let Some(layout) = layout(cwd)? {
        let operation = layout.markers.iter().find(|(_, location)| location.exists()).map(|(name, _)| name.to_string());
        return Ok((operation.unwrap_or_default(), Some(layout.common_dir.to_string_lossy().into_owned())));
    }
    // A worktree path may contain a newline: resolve each path without line framing.
    for name in OPERATIONS {
        if cwd.join(git(cwd, &["rev-parse", "--git-path", name])?).exists() {
            return Ok((name.to_string(), None));
        }
    }
    Ok((String::new(), None))
}

/// The branch named by the first line of `MERGE_MSG` while a merge is in progress: a file read,
/// no Git process once the repository's layout is known.
pub fn merge_message_source(cwd: &Path) -> Option<String> {
    let location = match layout(cwd).ok().flatten() {
        Some(layout) => layout.markers.iter().find(|(name, _)| *name == "MERGE_HEAD").map(|(_, location)| location.with_file_name("MERGE_MSG"))?,
        None => cwd.join(git(cwd, &["rev-parse", "--git-path", "MERGE_MSG"]).ok()?.trim()),
    };
    merge_source_from_message(&std::fs::read_to_string(location).ok()?)
}

/// The checked-out branch read from the worktree's `HEAD` file, without a Git process (`None`
/// when detached or when the layout is unknown).
pub fn head_branch(cwd: &Path) -> Option<String> {
    let layout = layout(cwd).ok().flatten()?;
    let text = std::fs::read_to_string(layout.git_dir.join("HEAD")).ok()?;
    text.trim().strip_prefix("ref: refs/heads/").map(str::to_string)
}

/// `feature/x` from `Merge branch 'feature/x' into dev`, `Merge remote-tracking branch 'origin/x'`
/// or `Merge commit 'abc123'`: the first quoted name of a merge message's first line.
pub fn merge_source_from_message(message: &str) -> Option<String> {
    let first = message.lines().next()?.trim();
    let rest = first.strip_prefix("Merge ")?;
    let start = rest.find('\'')? + 1;
    let end = start + rest[start..].find('\'')?;
    Some(rest[start..end].to_string()).filter(|name| !name.is_empty())
}

pub fn operation(cwd: &Path) -> Result<String> {
    Ok(operation_and_common_dir(cwd)?.0)
}

const REF_FORMAT: &str = "--format=%(refname)%09%(objectname)%09%(upstream)%09%(upstream:track,nobracket)";

fn read_refs(cwd: &Path) -> Result<String> {
    git_read(cwd, &["for-each-ref", REF_FORMAT, "refs/heads/"])
}
/// `name\0url` for each remote, in Git's order, from one `git remote -v`.
fn read_remote_entries(cwd: &Path) -> Result<Vec<String>> {
    let mut entries: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for line in git(cwd, &["remote", "-v"])?.lines() {
        let Some((name, rest)) = line.split_once('\t') else { continue };
        if names.iter().any(|known| known == name) {
            continue;
        }
        let url = rest.strip_suffix(" (fetch)").or_else(|| rest.strip_suffix(" (push)")).unwrap_or(rest);
        names.push(name.to_string());
        entries.push(format!("{name}\0{url}"));
    }
    Ok(entries)
}
fn read_remotes(cwd: &Path) -> Result<Vec<String>> {
    Ok(read_remote_entries(cwd)?.iter().map(|entry| entry.split('\0').next().unwrap_or_default().to_string()).collect())
}
fn cached_remote_entries(cwd: &Path) -> Result<Vec<String>> {
    match layout(cwd)? {
        Some(layout) => fingerprint::remotes(&layout, cwd, || read_remote_entries(cwd)),
        None => read_remote_entries(cwd),
    }
}

/// Names of the configured remotes; reused while the configuration files are unchanged.
pub fn remote_names(cwd: &Path) -> Result<Vec<String>> {
    Ok(cached_remote_entries(cwd)?.iter().map(|entry| entry.split('\0').next().unwrap_or_default().to_string()).collect())
}

/// `(name, fetch URL)` of each remote, cached like [`remote_names`].
pub fn remote_urls(cwd: &Path) -> Result<Vec<(String, String)>> {
    Ok(cached_remote_entries(cwd)?
        .iter()
        .map(|entry| {
            let (name, url) = entry.split_once('\0').unwrap_or((entry, ""));
            (name.to_string(), url.to_string())
        })
        .collect())
}

/// Branch name, SHA, upstream and ahead/behind of every local branch, plus remotes and state.
/// Always reads everything from Git: use it before and during writes.
pub fn status(cwd: &Path) -> Result<RepoStatus> {
    // Four independent reads; Git does the work, so run them side by side.
    let (state, refs, remotes, operation) = std::thread::scope(|scope| {
        let refs = super::runner::spawn(scope, || read_refs(cwd));
        let remotes = super::runner::spawn(scope, || read_remotes(cwd));
        let operation = super::runner::spawn(scope, || operation_and_common_dir(cwd));
        let state = read_working_state(cwd);
        (state, refs.join().expect("thread"), remotes.join().expect("thread"), operation.join().expect("thread"))
    });
    build_status(cwd, state?, refs?, remotes?, operation?)
}

/// The branch list with, as a fifth field, `ahead behind` against `refs/heads/<target>` (Git
/// 2.41+): one process instead of [`read_refs`] plus [`read_merged`].
fn read_refs_against(cwd: &Path, target: &str) -> Result<String> {
    let format = format!("{REF_FORMAT}%09%(ahead-behind:refs/heads/{target})");
    git_read(cwd, &["for-each-ref", &format, "refs/heads/"])
}

/// Marks the branches whose fifth field says they have no commit the target lacks, and drops
/// that field.
fn split_against(refs: &str) -> (String, String) {
    let mut plain = String::with_capacity(refs.len());
    let mut merged = String::new();
    for line in refs.lines().filter(|line| !line.is_empty()) {
        let (fields, counts) = line.rsplit_once('\t').unwrap_or((line, ""));
        plain.push_str(fields);
        plain.push('\n');
        if counts.split(' ').next() == Some("0") {
            merged.push_str(fields.split('\t').next().unwrap_or_default());
            merged.push('\n');
        }
    }
    (plain, merged)
}

/// Local branches whose tip is already reachable from `refs/heads/<target>`.
fn read_merged(cwd: &Path, target: &str) -> Result<String> {
    let reference = format!("--merged=refs/heads/{target}");
    git_read(cwd, &["for-each-ref", &reference, "--format=%(refname)", "refs/heads/"])
}

/// Branches with commits to merge first, then those the target contains; natural order inside
/// each group (`b2` before `b10`). Done once per read so frames do not sort.
fn sort_for_display(status: &mut RepoStatus) {
    status.branches.sort_by(|a, b| a.merged.cmp(&b.merged).then_with(|| crate::text::natural_cmp(&a.name, &b.name)));
}

fn mark_merged(status: &mut RepoStatus, merged: &str) {
    let names: std::collections::HashSet<&str> = merged.lines().filter_map(|line| line.strip_prefix("refs/heads/")).collect();
    for branch in &mut status.branches {
        branch.merged = names.contains(branch.name.as_str());
    }
}

/// The same answer as [`status`] for the periodic Workspace refresh, but reuses the branch list
/// and remotes while nothing under the Git directory changed ([`fingerprint`]): usually one `git`
/// process instead of four. With a `target`, each branch also says whether it is already
/// [merged](Branch::merged) into that branch.
pub fn status_for_display(cwd: &Path, target: Option<&str>) -> Result<RepoStatus> {
    let result = (|| {
        let Some(layout) = layout(cwd)? else {
            let mut full = status(cwd)?;
            if let Some(target) = target.filter(|t| full.branches.iter().any(|b| b.name == *t)) {
                mark_merged(&mut full, &read_merged(cwd, target)?);
            }
            sort_for_display(&mut full);
            return Ok(full);
        };
        // With a target that exists and a Git that knows `ahead-behind`, the branches and which
        // of them the target contains come from one process.
        let against = target.filter(|t| crate::git::runtime::has_ahead_behind() && fingerprint::branch_exists(&layout, t) == Some(true));
        let (state, refs) = std::thread::scope(|scope| {
            let refs = super::runner::spawn(scope, || match against {
                Some(target) => fingerprint::refs(&layout, cwd, &format!("against:{target}"), || read_refs_against(cwd, target)).map(|refs| {
                    let (plain, merged) = split_against(&refs);
                    (plain, Some(merged))
                }),
                None => fingerprint::refs(&layout, cwd, "branches", || read_refs(cwd)).map(|refs| (refs, None)),
            });
            (read_working_state(cwd), refs.join().expect("thread"))
        });
        let (refs, merged) = refs?;
        let remotes = remote_names(cwd)?;
        let operation = layout.markers.iter().find(|(_, location)| location.exists()).map(|(name, _)| name.to_string()).unwrap_or_default();
        let mut result = build_status(cwd, state?, refs, remotes, (operation, Some(layout.common_dir.to_string_lossy().into_owned())))?;
        if let Some(merged) = merged {
            mark_merged(&mut result, &merged);
        } else if let Some(target) = target.filter(|t| result.branches.iter().any(|b| b.name == *t)) {
            let merged = fingerprint::refs(&layout, cwd, &format!("merged:{target}"), || read_merged(cwd, target))?;
            mark_merged(&mut result, &merged);
        }
        sort_for_display(&mut result);
        Ok(result)
    })();
    if result.is_err() {
        fingerprint::forget(cwd);
    }
    result
}

fn build_status(cwd: &Path, state: WorkingState, refs: String, remotes: Vec<String>, (operation, common_dir): (String, Option<String>)) -> Result<RepoStatus> {
    let branches = refs
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            let name = parts[0].trim_start_matches("refs/heads/").to_string();
            let upstream_ref = parts.get(2).copied().unwrap_or("");
            let upstream = upstream_ref.strip_prefix("refs/remotes/").unwrap_or(upstream_ref).to_string();
            let track = parts.get(3).copied().unwrap_or("");
            let count = |word: &str| track.split(", ").find_map(|part| part.strip_prefix(word).and_then(|n| n.trim().parse().ok())).unwrap_or(0);
            Branch {
                current: name == state.branch,
                name,
                sha: parts.get(1).unwrap_or(&"").to_string(),
                upstream,
                ahead: count("ahead "),
                behind: count("behind "),
                merged: false,
            }
        })
        .collect();
    let merging = if operation == "MERGE_HEAD" { merge_message_source(cwd) } else { None };
    Ok(RepoStatus {
        path: cwd.to_string_lossy().to_string(),
        branch: if state.branch.is_empty() { "(detached)".into() } else { state.branch },
        dirty: state.dirty,
        changes: state.changes,
        operation,
        merging,
        common_dir,
        branches,
        remotes,
        read_at: Some(crate::time::now_iso()),
    })
}

fn base_name(cwd: &Path) -> String {
    crate::config::repo_label(cwd)
}

/// Refuses an operation in progress, uncommitted or untracked changes, and a detached HEAD.
pub fn assert_clean(cwd: &Path) -> Result<()> {
    clean_working_state(cwd).map(|_| ())
}

/// [`assert_clean`] that also returns what it read: HEAD's branch and SHA come from the same
/// `git status`, so a caller that compares them needs no `rev-parse` or `branch --show-current`.
pub fn clean_working_state(cwd: &Path) -> Result<WorkingState> {
    let (state, operation) = std::thread::scope(|scope| {
        let operation = super::runner::spawn(scope, || operation(cwd));
        (read_working_state(cwd), operation.join().expect("thread"))
    });
    let (state, operation) = (state?, operation?);
    refuse_unclean(cwd, &operation, state.dirty, &state.branch)?;
    Ok(state)
}

/// [`status`] refused like [`assert_clean`]: one read where a caller used to check the tree and
/// then read the branches again.
pub fn clean_status(cwd: &Path) -> Result<RepoStatus> {
    let state = status(cwd)?;
    refuse_unclean(cwd, &state.operation, state.dirty, &state.branch)?;
    Ok(state)
}

/// The refusals of [`assert_clean`], in its order, for a state already read.
pub(crate) fn refuse_unclean(cwd: &Path, operation: &str, dirty: u32, branch: &str) -> Result<()> {
    let name = base_name(cwd);
    if !operation.is_empty() {
        return Err(Error::refused(t!("{0}: Git operation {1} đang diễn ra. Hoàn tất hoặc hủy trước.", name, operation)));
    }
    if dirty > 0 {
        return Err(Error::refused(t!("{0}: working tree có thay đổi/untracked. Commit hoặc stash trước.", name)));
    }
    if branch == "(detached)" {
        return Err(Error::refused(t!("{0}: detached HEAD. Chuyển sang một nhánh trước.", name)));
    }
    Ok(())
}

/// `from` is an ancestor of `to`. Exit status 1 is the ordinary "no"; other failures propagate.
pub fn ancestor(cwd: &Path, from: &str, to: &str) -> Result<bool> {
    match git(cwd, &["merge-base", "--is-ancestor", from, to]) {
        Ok(_) => Ok(true),
        Err(Error::Git { output, .. }) if output.trim().is_empty() => Ok(false),
        Err(error) => Err(error),
    }
}

/// Branch name → path of the worktree that has it checked out.
pub fn occupied_branches(cwd: &Path) -> Result<HashMap<String, PathBuf>> {
    let output = git_read_raw(cwd, &["worktree", "list", "--porcelain", "-z"])?;
    let mut occupied = HashMap::new();
    let mut location = PathBuf::new();
    for item in output.split('\0') {
        if let Some(rest) = item.strip_prefix("worktree ") {
            location = PathBuf::from(rest);
        }
        if let Some(rest) = item.strip_prefix("branch refs/heads/") {
            occupied.insert(rest.to_string(), location.clone());
        }
    }
    Ok(occupied)
}

/// Porcelain v1 `-z` stores a second path for renames and copies; count each entry once.
pub fn changed_path_count(porcelain: &str) -> u32 {
    let entries: Vec<&str> = porcelain.split('\0').collect();
    let (mut count, mut index) = (0, 0);
    while index < entries.len() {
        let entry = entries[index];
        index += 1;
        if entry.is_empty() {
            continue;
        }
        count += 1;
        let bytes = entry.as_bytes();
        if matches!(bytes.first(), Some(b'R' | b'C')) || matches!(bytes.get(1), Some(b'R' | b'C')) {
            index += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_messages_name_the_branch_they_bring_in() {
        assert_eq!(merge_source_from_message("Merge branch 'feature/x' into dev\n\n# Conflicts:\n#\ta.txt\n").as_deref(), Some("feature/x"));
        assert_eq!(merge_source_from_message("Merge remote-tracking branch 'origin/main'").as_deref(), Some("origin/main"));
        assert_eq!(merge_source_from_message("Merge commit 'abc123'").as_deref(), Some("abc123"));
        assert_eq!(merge_source_from_message("Revert something"), None);
        assert_eq!(merge_source_from_message("Merge branch ''"), None);
        assert_eq!(merge_source_from_message(""), None);
    }

    #[test]
    fn working_state_counts_nul_delimited_changes_and_renames_once() {
        let sha = "a".repeat(40);
        let porcelain = format!(
            "# branch.oid {sha}\0# branch.head dev\01 .M N... 100644 100644 100644 a a file.txt\02 R. N... 100644 100644 100644 a a R100 new.txt\0old.txt\0? untracked.txt\0"
        );
        assert_eq!(
            parse_working_state(&porcelain).unwrap(),
            WorkingState {
                branch: "dev".into(),
                head_sha: sha,
                dirty: 3,
                changes: ChangeCounts { staged: 1, unstaged: 1, untracked: 1, conflicts: 0 },
                paths: vec!["file.txt".into(), "new.txt".into(), "untracked.txt".into()],
            }
        );
        let unborn = parse_working_state("# branch.oid (initial)\0# branch.head dev\0").unwrap();
        assert_eq!(unborn.head_sha, "");
        assert!(parse_working_state("# branch.head dev\0").is_err());
        assert!(parse_working_state("# branch.oid (initial)\0# branch.head dev\0X weird\0").is_err());
        assert_eq!(changed_path_count("R  new\0old\0 M a\0?? b\0"), 3);
    }

    #[test]
    fn main_and_master_are_always_protected() {
        assert!(is_protected_branch("Main", &[]));
        assert!(is_protected_branch("refs/heads/master", &[]));
        assert!(is_protected_branch("release", &["Release".into()]));
        assert!(!is_protected_branch("dev", &[]));
        assert!(assert_merge_target("main", &[]).is_err());
        assert_eq!(protected_branch_names(&[" main ".into(), "prod".into()]), vec!["main", "master", "prod"]);
    }
}
