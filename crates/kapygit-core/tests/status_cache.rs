//! The periodic status read reuses unchanged parts (see `git::fingerprint`); it must always give
//! the same answer as a full read.

mod common;

use common::{commit, fixture, run};
use kapygit_core::git::runner::take_thread_metrics;
use kapygit_core::git::{RepoStatus, status, status_for_display};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Moves every timestamp under `dir` a minute into the past, so the cache trusts what it sees
/// without the test waiting out the "changed too recently" window.
fn age(dir: &Path) {
    let old = SystemTime::now() - Duration::from_secs(60);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&path) {
            stack.extend(entries.filter_map(|entry| entry.ok()).map(|entry| entry.path()));
        }
        if let Ok(file) = std::fs::File::open(&path) {
            let _ = file.set_modified(old);
        }
    }
}

fn same(cwd: &Path) -> RepoStatus {
    let fresh = status(cwd).unwrap();
    let cached = status_for_display(cwd, None).unwrap();
    // The display read also orders branches for the Workspace; compare as sets.
    let strip = |mut s: RepoStatus| {
        s.read_at = None;
        s.branches.sort_by(|a, b| a.name.cmp(&b.name));
        s
    };
    assert_eq!(strip(cached.clone()), strip(fresh));
    cached
}

#[test]
fn display_reads_follow_every_change_to_refs_remotes_and_operations() {
    let f = fixture();
    let git_dir = f.local.join(".git");
    // The private global configuration of the test process was just written, too.
    age(Path::new(&std::env::var_os("GIT_CONFIG_GLOBAL").unwrap()));
    age(&git_dir);
    let first = same(&f.local);
    assert_eq!(first.remotes, vec!["origin"]);
    // Unchanged: answered from the cache with `git status` alone, still identical.
    same(&f.local);
    take_thread_metrics();
    status_for_display(&f.local, None).unwrap();
    assert_eq!(take_thread_metrics().0, 1, "only `git status` runs when nothing under .git changed");

    // A new local branch and its upstream appear even after aging the timestamps again.
    run(&f.local, &["branch", "feature/a"]);
    age(&git_dir);
    assert!(same(&f.local).branches.iter().any(|b| b.name == "feature/a"));

    // A new commit on the remote changes ahead/behind once fetched.
    commit(&f.seed, "base.txt", "next\n");
    run(&f.seed, &["push"]);
    run(&f.local, &["fetch"]);
    age(&git_dir);
    let behind = same(&f.local);
    assert_eq!(behind.branches.iter().find(|b| b.name == "dev").unwrap().behind, 1);

    // Packing refs moves them out of loose files.
    run(&f.local, &["pack-refs", "--all"]);
    age(&git_dir);
    same(&f.local);
    run(&f.local, &["branch", "-D", "feature/a"]);
    age(&git_dir);
    assert!(!same(&f.local).branches.iter().any(|b| b.name == "feature/a"));

    // Remotes and upstream configuration.
    run(&f.local, &["remote", "add", "mirror", f.remote.to_str().unwrap()]);
    age(&git_dir);
    assert_eq!(same(&f.local).remotes, vec!["mirror", "origin"]);
    run(&f.local, &["branch", "--unset-upstream", "dev"]);
    age(&git_dir);
    assert_eq!(same(&f.local).branches.iter().find(|b| b.name == "dev").unwrap().upstream, "");

    // Work tree changes are always read.
    std::fs::write(f.local.join("new.txt"), "x").unwrap();
    assert_eq!(same(&f.local).dirty, 1);

    // An operation in progress.
    std::fs::write(git_dir.join("MERGE_HEAD"), format!("{}\n", run(&f.local, &["rev-parse", "HEAD"]))).unwrap();
    assert_eq!(same(&f.local).operation, "MERGE_HEAD");
    std::fs::remove_file(git_dir.join("MERGE_HEAD")).unwrap();
    assert_eq!(same(&f.local).operation, "");
}

#[test]
fn linked_worktrees_share_the_branch_list_of_their_repository() {
    let f = fixture();
    let other = f.dir.path().join("other");
    run(&f.local, &["worktree", "add", "-b", "feature/w", other.to_str().unwrap()]);
    age(f.dir.path());
    let main = same(&f.local);
    let linked = same(&other);
    assert_eq!(main.common_dir, linked.common_dir);
    assert_eq!(linked.branch, "feature/w");
    // A branch created from the linked worktree shows in the main one.
    run(&other, &["branch", "feature/x"]);
    age(f.dir.path());
    assert!(same(&f.local).branches.iter().any(|b| b.name == "feature/x"));
}

#[test]
fn branches_already_in_the_target_are_marked_merged() {
    let f = fixture();
    run(&f.local, &["branch", "same-as-dev"]);
    run(&f.local, &["switch", "-c", "feature/new"]);
    commit(&f.local, "new.txt", "new\n");
    run(&f.local, &["switch", "-c", "feature/merged"]);
    run(&f.local, &["switch", "dev"]);
    run(&f.local, &["merge", "--no-ff", "-m", "merge", "feature/merged"]);
    run(&f.local, &["switch", "-c", "feature/later", "HEAD~1"]);
    commit(&f.local, "later.txt", "later\n");
    run(&f.local, &["switch", "dev"]);
    for _ in 0..2 {
        let state = status_for_display(&f.local, Some("dev")).unwrap();
        let merged = |name: &str| state.branches.iter().find(|b| b.name == name).unwrap().merged;
        assert!(merged("same-as-dev"));
        assert!(merged("feature/merged"));
        assert!(merged("feature/new"), "feature/new is part of feature/merged, which dev merged");
        assert!(!merged("feature/later"));
        age(&f.local.join(".git"));
    }
    // A target that does not exist marks nothing.
    assert!(status_for_display(&f.local, Some("missing")).unwrap().branches.iter().all(|b| !b.merged));
}
