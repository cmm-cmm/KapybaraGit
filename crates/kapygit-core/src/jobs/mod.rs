//! Background jobs: the [`pool`] that runs them and the job kinds the application submits.
//! Each constructor returns a [`Task`]; results arrive as [`PoolEvent::Finished`] and are
//! read back with [`downcast`].

pub mod editing;
pub mod pool;

pub use pool::{Job, JobContext, JobResult, JobStatus, Output, PoolEvent, Task, WorkerPool, WorkerState, WorkerStatus};

use crate::git::{self, Connection, MergePlan, RepoStatus};
use crate::journal::{Level, LogContext};
use crate::t;
use crate::time::now_iso;
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// The typed value of a finished job.
pub fn downcast<T: Clone + 'static>(output: &Output) -> Option<T> {
    output.downcast_ref::<T>().cloned()
}

fn task(kind: &'static str, roots: Vec<String>, read: bool, read_key: String, work: pool::Work) -> Task {
    Task { kind, roots, read, read_key, changes_status: true, network: false, remote: false, cancel: None, priority: 0, work }
}
/// A job that waits for a remote while it holds its repositories (see [`Task::remote`]).
fn remote(mut task: Task) -> Task {
    task.remote = true;
    task
}
/// A job that stops at its next safe point when asked (see [`crate::cancel`]).
fn stoppable(mut task: Task) -> Task {
    task.cancel = Some(crate::cancel::CancelToken::default());
    task
}
fn done<T: Send + Sync + 'static>(value: T) -> crate::Result<Output> {
    Ok(Arc::new(value))
}
fn log(context: &JobContext, root: &str, action: &str, level: Option<Level>, message: &str) {
    context.log(message, LogContext { repo: Some(root.to_string()), action: Some(action.to_string()), level });
}

/// The Workspace read: reuses unchanged parts and marks branches already merged into `target`.
pub fn status(root: &str, target: &str) -> Task {
    let path = PathBuf::from(root);
    let target = target.to_string();
    let key = format!("{root}\u{0}{target}");
    task("status", vec![root.to_string()], true, key, Box::new(move |_| done::<RepoStatus>(git::status_for_display(&path, Some(&target))?)))
}

/// A full read for decisions right before a write (pull/push one branch, push merge targets).
pub fn fresh_status(root: &str) -> Task {
    let path = PathBuf::from(root);
    task("status", vec![root.to_string()], true, format!("fresh\u{0}{root}"), Box::new(move |_| done::<RepoStatus>(git::status(&path)?)))
}

/// The merge in progress in each repository that has one (see [`git::merge_in_progress`]).
pub fn merge_state(roots: Vec<String>) -> Task {
    let key = roots.join("\u{0}");
    let work_roots = roots.clone();
    task(
        "mergeState",
        roots,
        true,
        key,
        Box::new(move |_| {
            let mut found = Vec::new();
            for root in &work_roots {
                if let Some(state) = git::merge_in_progress(&PathBuf::from(root))? {
                    found.push(state);
                }
            }
            done::<Vec<git::MergeInProgress>>(found)
        }),
    )
}

pub fn clean(root: &str) -> Task {
    let path = PathBuf::from(root);
    task("clean", vec![root.to_string()], true, root.to_string(), Box::new(move |_| done(git::assert_clean(&path)?)))
}

/// Remote reachability of each repo; also stores it in the repo metadata.
pub fn check(roots: Vec<String>) -> Task {
    let key = roots.join("\u{0}");
    let work_roots = roots.clone();
    let mut check = task(
        "check",
        roots,
        true,
        key,
        Box::new(move |context| {
            let mut results: BTreeMap<String, Connection> = BTreeMap::new();
            for root in &work_roots {
                let connection = git::check_connection(&PathBuf::from(root))?;
                context.metadata(root, json!({"connection": connection}));
                let message = if connection.remotes.is_empty() {
                    t!("Repo local, chưa cấu hình remote")
                } else {
                    connection
                        .remotes
                        .iter()
                        .map(|remote| {
                            let error = remote.error.as_ref().map(|error| format!(" · {error}")).unwrap_or_default();
                            format!("{}: {} ({}ms){error}", remote.name, if remote.online { "online" } else { "offline" }, remote.latency_ms)
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                };
                let level = if connection.remotes.iter().any(|remote| !remote.online) { Level::Error } else { Level::Success };
                log(context, root, "connection", Some(level), &message);
                results.insert(root.clone(), connection);
            }
            done(results)
        }),
    );
    // Network checks yield to status reads so the list appears before slow remotes answer.
    check.priority = -1;
    check.network = true;
    stoppable(check)
}

pub fn fetch(roots: Vec<String>) -> Task {
    let work_roots = roots.clone();
    remote(stoppable(task(
        "fetch",
        roots,
        false,
        String::new(),
        Box::new(move |context| {
            for root in &work_roots {
                crate::cancel::check()?;
                git::fetch_remotes(&PathBuf::from(root), &|message| log(context, root, "fetch", None, message))?;
                log(context, root, "fetch.complete", Some(Level::Success), &t!("Fetch hoàn tất"));
            }
            done(())
        }),
    )))
}

/// Callers check every repo clean first (see [`sync`]), so the fetch starts at once.
fn sync_one(context: &JobContext, root: &str, import_remote: bool) -> crate::Result<()> {
    git::synchronize_checked(&PathBuf::from(root), &|message| log(context, root, "sync", None, message), import_remote)?;
    context.metadata(root, json!({"lastSyncAt": now_iso()}));
    log(context, root, "sync.complete", Some(Level::Success), &t!("Đồng bộ hoàn tất"));
    Ok(())
}

/// Every repo is checked clean before any is synchronized.
pub fn sync(roots: Vec<String>, import_remote: bool) -> Task {
    let work_roots = roots.clone();
    remote(stoppable(task(
        "sync",
        roots,
        false,
        String::new(),
        Box::new(move |context| {
            for root in &work_roots {
                git::assert_clean(&PathBuf::from(root))?;
            }
            for root in &work_roots {
                crate::cancel::check()?;
                sync_one(context, root, import_remote)?;
            }
            done(())
        }),
    )))
}

/// Pull every remote into local in each repo ([`git::pull_all`]); a branch that cannot move is
/// reported in its repo's summary and does not stop the others.
pub fn pull_all(roots: Vec<String>) -> Task {
    let work_roots = roots.clone();
    remote(stoppable(task(
        "pullAll",
        roots,
        false,
        String::new(),
        Box::new(move |context| {
            let mut summaries: Vec<git::PullSummary> = Vec::new();
            for root in &work_roots {
                crate::cancel::check()?;
                let summary = git::pull_all(&PathBuf::from(root), &|message| log(context, root, "pull.all", None, message))?;
                context.metadata(root, json!({"lastSyncAt": now_iso()}));
                let level = if summary.skipped.is_empty() { Level::Success } else { Level::Info };
                log(
                    context,
                    root,
                    "pull.all.complete",
                    Some(level),
                    &t!("Pull all: {0} cập nhật, {1} tạo mới, {2} bỏ qua", summary.updated.len(), summary.created.len(), summary.skipped.len()),
                );
                summaries.push(summary);
            }
            done(summaries)
        }),
    )))
}

#[derive(Clone, Debug, Default)]
pub struct PrepareRequest {
    pub roots: Vec<String>,
    pub target: String,
    pub targets: HashMap<String, String>,
    pub protected: Vec<String>,
    pub selected: HashMap<String, Vec<String>>,
    pub known: HashMap<String, Vec<String>>,
    pub auto_select_new_branches: bool,
    pub import_remote_branches: bool,
    /// The caller has just refused unclean repositories ([`clean`]): sync starts at once.
    pub clean_checked: bool,
}

/// Sync, then plan the merge of each repo. Branches first seen during this sync that track a
/// remote branch (someone else's work) join only with `auto_select_new_branches`.
pub fn prepare(request: PrepareRequest) -> Task {
    let roots = request.roots.clone();
    remote(stoppable(task(
        "prepare",
        roots,
        false,
        String::new(),
        Box::new(move |context| {
            let target_of = |root: &str| request.targets.get(root).cloned().unwrap_or_else(|| request.target.clone());
            for root in &request.roots {
                git::assert_merge_target(&target_of(root), &request.protected)?;
            }
            // The TUI checks every repository of a batch before it starts the first prepare.
            if !request.clean_checked {
                for root in &request.roots {
                    git::assert_clean(&PathBuf::from(root))?;
                }
            }
            for root in &request.roots {
                sync_one(context, root, request.import_remote_branches)?;
            }
            let mut plans: Vec<MergePlan> = Vec::new();
            for root in &request.roots {
                crate::cancel::check()?;
                let path = PathBuf::from(root);
                let mut chosen: Option<HashSet<String>> = request.selected.get(root).map(|names| names.iter().cloned().collect());
                let (all, state) = git::merge::plan_merge_with_status(&path, &target_of(root), None, &request.protected)?;
                if let (Some(chosen), Some(known)) = (chosen.as_mut(), request.known.get(root)) {
                    // The status plan_merge read has every upstream: no second read.
                    let upstreams: HashMap<String, String> = state.branches.into_iter().map(|branch| (branch.name, branch.upstream)).collect();
                    for source in &all.sources {
                        // Like the Workspace: a new branch with nothing to merge is never picked.
                        if known.contains(&source.name) || source.commits == 0 {
                            continue;
                        }
                        if upstreams.get(&source.name).map(String::is_empty).unwrap_or(true) || request.auto_select_new_branches {
                            chosen.insert(source.name.clone());
                        }
                    }
                }
                let mut plan = all;
                if let Some(chosen) = &chosen {
                    plan.sources.retain(|source| chosen.contains(&source.name));
                }
                // A prediction that fails (an unusual repository) only leaves the preview without it.
                let _ = git::predict_conflicts(&mut plan);
                if !plan.sources.is_empty() {
                    plans.push(plan);
                }
            }
            done(plans)
        }),
    )))
}

/// Runs the plans; the result is the repositories skipped after a conflict ([`git::OnConflict`]).
pub fn merge(plans: Vec<MergePlan>, protected: Vec<String>, return_to_branch: bool, on_conflict: git::OnConflict) -> Task {
    let roots = plans.iter().map(|plan| plan.path.to_string_lossy().to_string()).collect();
    stoppable(task(
        "merge",
        roots,
        false,
        String::new(),
        Box::new(move |context| {
            let on_log = |message: &str, path: &std::path::Path| log(context, &path.to_string_lossy(), "merge", None, message);
            let mut on_complete = |plan: &MergePlan| {
                let root = plan.path.to_string_lossy().to_string();
                context.metadata(&root, json!({"lastMergeAt": now_iso()}));
                log(context, &root, "merge.complete", Some(Level::Success), &t!("Merge hoàn tất → {0}", plan.target));
            };
            let skipped = git::execute_plans(&plans, &on_log, &mut on_complete, &protected, return_to_branch, on_conflict)?;
            done(skipped)
        }),
    ))
}

pub fn abort(root: &str) -> Task {
    let path = PathBuf::from(root);
    let owned = root.to_string();
    task(
        "abort",
        vec![root.to_string()],
        false,
        String::new(),
        Box::new(move |context| {
            git::abort_merge(&path)?;
            log(context, &owned, "merge.abort", Some(Level::Success), &t!("Đã hủy merge đang chờ"));
            done(())
        }),
    )
}
