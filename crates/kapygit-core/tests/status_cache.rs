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
        // A path Git removed meanwhile (a lock file) is fine to miss; anything else must age.
        match common::set_modified(&path, old) {
            Err(error) if path.exists() => panic!("aging {}: {error}", path.display()),
            _ => {}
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
    // Both ways of reading it: `--merged` (any Git), and `%(ahead-behind)` in the branch list
    // (Git 2.41+, only when the Git running the tests has it). Loose and packed refs.
    let installed = run(&f.local, &["--version"]);
    let mut versions = vec!["git version 2.38.2"];
    kapygit_core::git::runtime::note_git_version(&installed);
    if kapygit_core::git::runtime::has_ahead_behind() {
        versions.push(installed.as_str());
    }
    for version in versions {
        kapygit_core::git::runtime::note_git_version(version);
        for round in 0..3 {
            if round == 2 {
                run(&f.local, &["pack-refs", "--all"]);
            }
            let state = status_for_display(&f.local, Some("dev")).unwrap();
            let merged = |name: &str| state.branches.iter().find(|b| b.name == name).unwrap().merged;
            assert!(merged("same-as-dev"), "{version}");
            assert!(merged("feature/merged"), "{version}");
            assert!(merged("feature/new"), "feature/new is part of feature/merged, which dev merged ({version})");
            assert!(!merged("feature/later"), "{version}");
            // The upstream counts are still read from the same list.
            assert_eq!(state.branches.iter().find(|b| b.name == "dev").unwrap().upstream, "origin/dev", "{version}");
            age(&f.local.join(".git"));
        }
    }
    kapygit_core::git::runtime::note_git_version(&installed);
    // A target that does not exist marks nothing.
    assert!(status_for_display(&f.local, Some("missing")).unwrap().branches.iter().all(|b| !b.merged));
}

#[test]
fn the_layout_read_from_dot_git_matches_rev_parse() {
    use kapygit_core::git::fingerprint::read_layout;
    let f = fixture();
    let linked = f.dir.path().join("linked");
    run(&f.local, &["worktree", "add", "-b", "feature/l", linked.to_str().unwrap()]);
    // A submodule-style `.git` file with a relative path.
    let module = f.dir.path().join("module");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::create_dir_all(f.dir.path().join("store")).unwrap();
    run(f.dir.path(), &["init", "-q", "--separate-git-dir", f.dir.path().join("store/module.git").to_str().unwrap(), module.to_str().unwrap()]);
    std::fs::write(module.join(".git"), "gitdir: ../store/module.git\n").unwrap();
    for cwd in [&f.local, &linked, &module] {
        let layout = read_layout(cwd).unwrap_or_else(|| panic!("no layout for {}", cwd.display()));
        let mut args = vec!["rev-parse", "--path-format=absolute", "--git-common-dir", "--git-dir"];
        for name in kapygit_core::git::fingerprint::OPERATIONS {
            args.extend(["--git-path", name]);
        }
        let expected: Vec<std::path::PathBuf> = run(cwd, &args).lines().map(std::path::PathBuf::from).collect();
        assert_eq!(layout.common_dir, expected[0], "{}", cwd.display());
        assert_eq!(layout.git_dir, expected[1], "{}", cwd.display());
        let markers: Vec<std::path::PathBuf> = layout.markers.iter().map(|(_, path)| path.clone()).collect();
        assert_eq!(markers, expected[2..], "{}", cwd.display());
    }
    // Not a work tree root: left to Git.
    assert!(read_layout(&f.local.join("missing")).is_none());
    assert!(read_layout(f.dir.path()).is_none());
}
