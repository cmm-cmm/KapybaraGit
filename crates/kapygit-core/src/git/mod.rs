//! Everything that runs Git. Each submodule owns one concern; the TUI only calls these.
//!
//! - [`runner`]: process spawning, limits, metrics
//! - [`paths`]: repository roots and path comparison
//! - [`fingerprint`]: change detection that lets the periodic status read skip unchanged parts
//! - [`status`]: working state, branches, safeguards (clean tree, protected branches)
//! - [`sync`]: fetch and fast-forward
//! - [`merge`]: merge previews and execution
//! - [`connection`]: remote reachability
//! - [`refs`]: create, rename, delete branches and tags; push a tag
//! - [`transfer`]: pull (fast-forward) or push one branch
//! - [`graph`]: branch list, graph, commit, file diff
//! - [`inspect`]: tags, working tree, stash, reflog, worktrees, submodules, ref comparison
//! - [`identity`]: `user.name` / `user.email`
//! - [`runtime`]: is a supported Git installed
//! - [`operations`]: stage, commit, stash, history edits, bisect, worktrees, submodules

pub mod commit_context;
pub mod commit_push;
pub mod connection;
pub mod custom;
pub mod fingerprint;
pub mod graph;
pub mod identity;
pub mod inspect;
pub mod merge;
pub mod operations;
pub mod paths;
pub mod refs;
pub mod runner;
pub mod runtime;
pub mod status;
pub mod sync;
pub mod transfer;

pub use connection::{Connection, RemoteCheck, check_connection};
pub use merge::{
    MergeInProgress, MergePlan, MergeSource, OnConflict, SkippedMerge, abort_merge, execute_plans, merge_in_progress, plan_merge, predict_conflicts,
    predict_step_by_step, validate_plan,
};
pub use paths::{canonical_path, repository, same_path};
pub use refs::is_sha;
pub use runner::{GitOptions, Overflow, git, git_limited, git_read};
pub use status::{
    Branch, RepoStatus, assert_clean, assert_merge_target, clean_status, clean_working_state, is_protected_branch, protected_branch_names, status,
    status_for_display,
};
pub use sync::{PullSummary, Pulled, Skipped, fetch_remotes, pull_all, synchronize, synchronize_checked};
