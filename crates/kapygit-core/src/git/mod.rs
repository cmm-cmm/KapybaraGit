//! Everything that runs Git. Each submodule owns one concern; the TUI only calls these.
//!
//! - [`runner`]: process spawning, limits, metrics
//! - [`paths`]: repository roots and path comparison
//! - [`status`]: working state, branches, safeguards (clean tree, protected branches)
//! - [`sync`]: fetch and fast-forward
//! - [`merge`]: merge previews and execution
//! - [`connection`]: remote reachability

pub mod connection;
pub mod custom;
pub mod merge;
pub mod paths;
pub mod runner;
pub mod status;
pub mod sync;

pub use connection::{Connection, RemoteCheck, check_connection};
pub use merge::{MergePlan, MergeSource, abort_merge, execute_plans, plan_merge, validate_plan};
pub use paths::{canonical_path, repository, same_path};
pub use runner::{GitOptions, Overflow, git, git_read};
pub use status::{Branch, RepoStatus, assert_clean, assert_merge_target, is_protected_branch, protected_branch_names, status};
pub use sync::{fetch_remotes, synchronize};
