//! Sync and merge against real repositories, ported from test/git.test.ts.

mod common;

use common::{commit, fixture, run};
use kapygit_core::Error;
use kapygit_core::git::{
    OnConflict, abort_merge, check_connection, execute_plans, merge_in_progress, plan_merge, predict_conflicts, predict_step_by_step, pull_all, status,
    synchronize,
};
use std::collections::HashSet;

fn quiet(_: &str) {}
fn execute(plans: &[kapygit_core::git::MergePlan], back: bool) -> kapygit_core::Result<()> {
    execute_plans(plans, &|_, _| {}, &mut |_| {}, &[], back, OnConflict::Stop).map(|skipped| assert!(skipped.is_empty()))
}
fn set(names: &[&str]) -> HashSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}
fn branch<'a>(state: &'a kapygit_core::git::RepoStatus, name: &str) -> Option<&'a kapygit_core::git::Branch> {
    state.branches.iter().find(|branch| branch.name == name)
}

#[test]
fn fetches_all_remotes_imports_branches_fast_forwards_and_merges_into_dev() {
    let f = fixture();
    run(&f.seed, &["switch", "-c", "feature/one"]);
    commit(&f.seed, "one.txt", "one\n");
    run(&f.seed, &["push", "-u", "origin", "feature/one"]);
    synchronize(&f.local, &quiet, true).unwrap();
    assert_eq!(branch(&status(&f.local).unwrap(), "feature/one").unwrap().upstream, "origin/feature/one");
    let next_feature = commit(&f.seed, "one.txt", "one advanced\n");
    run(&f.seed, &["push"]);
    run(&f.seed, &["switch", "dev"]);
    let next_dev = commit(&f.seed, "dev.txt", "new dev\n");
    run(&f.seed, &["push"]);
    run(&f.seed, &["switch", "-c", "feature/two"]);
    commit(&f.seed, "two.txt", "two\n");
    run(&f.seed, &["push", "-u", "origin", "feature/two"]);
    synchronize(&f.local, &quiet, true).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "feature/one"]), next_feature);
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), next_dev);
    execute(&[plan_merge(&f.local, "dev", None, &[]).unwrap()], false).unwrap();
    assert_eq!(std::fs::read_to_string(f.local.join("one.txt")).unwrap(), "one advanced\n");
    assert_eq!(std::fs::read_to_string(f.local.join("two.txt")).unwrap(), "two\n");
    let state = status(&f.local).unwrap();
    assert_eq!((state.branch.as_str(), state.dirty), ("dev", 0));
    // Merge commits name the source branch, not "Merge commit '<sha>'".
    assert_eq!(run(&f.local, &["log", "--merges", "--format=%s", "dev"]), "Merge branch 'feature/two' into dev\nMerge branch 'feature/one' into dev");
    assert!(plan_merge(&f.local, "dev", None, &[]).unwrap().sources.iter().all(|source| source.commits == 0));
    // Local-only changes are never pushed by sync or merge.
    assert_eq!(run(&f.seed, &["rev-parse", "origin/dev"]), next_dev);
}

#[test]
fn with_remote_import_disabled_sync_creates_no_new_local_branch() {
    let f = fixture();
    run(&f.seed, &["switch", "-c", "feature/remote-only"]);
    commit(&f.seed, "remote.txt", "remote\n");
    run(&f.seed, &["push", "-u", "origin", "feature/remote-only"]);
    run(&f.seed, &["switch", "dev"]);
    let next_dev = commit(&f.seed, "dev.txt", "next\n");
    run(&f.seed, &["push"]);
    synchronize(&f.local, &quiet, false).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), next_dev);
    assert!(!run(&f.local, &["rev-parse", "--verify", "refs/remotes/origin/feature/remote-only"]).is_empty());
    assert_eq!(status(&f.local).unwrap().branches.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), vec!["dev"]);
}

#[test]
fn synchronizes_a_second_remote_and_tracks_a_local_branch_without_upstream() {
    let f = fixture();
    run(&f.local, &["branch", "--unset-upstream", "dev"]);
    let next = commit(&f.seed, "new.txt", "remote\n");
    run(&f.seed, &["push"]);
    let extra = f.dir.path().join("extra.git");
    run(f.dir.path(), &["clone", "--bare", f.seed.to_str().unwrap(), extra.to_str().unwrap()]);
    run(&f.local, &["remote", "add", "backup", extra.to_str().unwrap()]);
    run(&extra, &["branch", "extra", "dev"]);
    synchronize(&f.local, &quiet, true).unwrap();
    let state = status(&f.local).unwrap();
    assert_eq!(branch(&state, "dev").unwrap().sha, next);
    assert_eq!(branch(&state, "dev").unwrap().upstream, "origin/dev");
    assert_eq!(branch(&state, "extra").unwrap().upstream, "backup/extra");
}

#[test]
fn dirty_working_tree_blocks_sync_before_fetch_and_blocks_merge() {
    let f = fixture();
    let old = run(&f.local, &["rev-parse", "origin/dev"]);
    commit(&f.seed, "remote.txt", "new\n");
    run(&f.seed, &["push"]);
    std::fs::write(f.local.join("untracked.txt"), "keep me").unwrap();
    assert!(synchronize(&f.local, &quiet, true).unwrap_err().to_string().contains("working tree"));
    assert!(plan_merge(&f.local, "dev", None, &[]).unwrap_err().to_string().contains("working tree"));
    assert_eq!(run(&f.local, &["rev-parse", "origin/dev"]), old);
}

#[test]
fn fetches_remote_only_branches_even_with_a_single_branch_refspec() {
    let f = fixture();
    run(&f.local, &["config", "remote.origin.fetch", "+refs/heads/dev:refs/remotes/origin/dev"]);
    run(&f.seed, &["switch", "-c", "hidden-by-refspec"]);
    let head = commit(&f.seed, "hidden.txt", "hidden\n");
    run(&f.seed, &["push", "-u", "origin", "hidden-by-refspec"]);
    synchronize(&f.local, &quiet, true).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "hidden-by-refspec"]), head);
}

#[test]
fn preflights_every_upstream_and_never_resets_a_divergent_branch() {
    let f = fixture();
    run(&f.seed, &["switch", "-c", "aaa"]);
    commit(&f.seed, "aaa.txt", "a\n");
    run(&f.seed, &["push", "-u", "origin", "aaa"]);
    run(&f.seed, &["switch", "-c", "zzz", "dev"]);
    commit(&f.seed, "zzz.txt", "z\n");
    run(&f.seed, &["push", "-u", "origin", "zzz"]);
    synchronize(&f.local, &quiet, true).unwrap();
    let old_a = run(&f.local, &["rev-parse", "aaa"]);
    run(&f.local, &["switch", "zzz"]);
    let local_sha = commit(&f.local, "local.txt", "local\n");
    commit(&f.seed, "remote.txt", "remote\n");
    run(&f.seed, &["push"]);
    run(&f.seed, &["switch", "aaa"]);
    commit(&f.seed, "aaa.txt", "advance\n");
    run(&f.seed, &["push"]);
    assert!(synchronize(&f.local, &quiet, true).unwrap_err().to_string().contains("phân kỳ"));
    assert_eq!(run(&f.local, &["rev-parse", "zzz"]), local_sha);
    assert_eq!(run(&f.local, &["rev-parse", "aaa"]), old_a);
}

#[test]
fn pull_all_skips_what_cannot_move_and_still_updates_and_creates_the_rest() {
    let f = fixture();
    run(&f.seed, &["switch", "-c", "aaa"]);
    commit(
        &f.seed, "aaa.txt", "a
",
    );
    run(&f.seed, &["push", "-u", "origin", "aaa"]);
    run(&f.seed, &["switch", "-c", "zzz", "dev"]);
    commit(
        &f.seed, "zzz.txt", "z
",
    );
    run(&f.seed, &["push", "-u", "origin", "zzz"]);
    let first = pull_all(&f.local, &quiet).unwrap();
    let created: Vec<&str> = first.created.iter().map(|pulled| pulled.branch.as_str()).collect();
    assert_eq!((created, first.up_to_date), (vec!["aaa", "zzz"], 1));
    // zzz diverges, aaa and dev trail their upstreams, and the checked-out dev has changes.
    run(&f.local, &["switch", "zzz"]);
    let local_sha = commit(
        &f.local,
        "local.txt",
        "local
",
    );
    run(&f.local, &["switch", "dev"]);
    commit(
        &f.seed,
        "remote.txt",
        "remote
",
    );
    run(&f.seed, &["push"]);
    run(&f.seed, &["switch", "aaa"]);
    commit(
        &f.seed, "aaa.txt", "advance
",
    );
    commit(
        &f.seed, "aaa2.txt", "advance
",
    );
    run(&f.seed, &["push"]);
    run(&f.seed, &["switch", "dev"]);
    commit(
        &f.seed, "dev.txt", "dev
",
    );
    run(&f.seed, &["push"]);
    run(&f.seed, &["switch", "-c", "new-one"]);
    run(&f.seed, &["push", "-u", "origin", "new-one"]);
    let old_dev = run(&f.local, &["rev-parse", "dev"]);
    std::fs::write(
        f.local.join("base.txt"),
        "changed
",
    )
    .unwrap();
    let summary = pull_all(&f.local, &quiet).unwrap();
    assert_eq!(summary.updated.iter().map(|p| (p.branch.as_str(), p.commits)).collect::<Vec<_>>(), vec![("aaa", 2)]);
    assert_eq!(summary.created.iter().map(|p| p.branch.as_str()).collect::<Vec<_>>(), vec!["new-one"]);
    let skipped: Vec<&str> = summary.skipped.iter().map(|s| s.branch.as_str()).collect();
    assert_eq!(skipped, vec!["zzz", "dev"], "{:?}", summary.skipped);
    assert!(summary.skipped[0].reason.contains("phân kỳ"));
    assert_eq!(run(&f.local, &["rev-parse", "zzz"]), local_sha, "a diverged branch is never reset");
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), old_dev, "a dirty checked-out branch stays");
    assert_eq!(run(&f.local, &["rev-parse", "aaa"]), run(&f.seed, &["rev-parse", "aaa"]));
    assert_eq!(
        std::fs::read_to_string(f.local.join("base.txt")).unwrap(),
        "changed
"
    );
    // With a clean tree the checked-out branch fast-forwards too.
    run(&f.local, &["checkout", "--", "base.txt"]);
    let again = pull_all(&f.local, &quiet).unwrap();
    assert_eq!(again.updated.iter().map(|p| p.branch.as_str()).collect::<Vec<_>>(), vec!["dev"]);
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), run(&f.seed, &["rev-parse", "dev"]));
}

#[test]
fn local_ahead_commits_survive_synchronization() {
    let f = fixture();
    let local_sha = commit(&f.local, "local.txt", "local\n");
    synchronize(&f.local, &quiet, true).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), local_sha);
}

#[test]
fn connection_checks_distinguish_reachable_unreachable_and_local_only_repos() {
    let f = fixture();
    assert!(check_connection(&f.local).unwrap().remotes[0].online);
    run(&f.local, &["remote", "set-url", "origin", f.dir.path().join("missing.git").to_str().unwrap()]);
    let failed = check_connection(&f.local).unwrap();
    assert!(!failed.remotes[0].online && failed.remotes[0].error.is_some());
    run(&f.local, &["remote", "remove", "origin"]);
    assert!(check_connection(&f.local).unwrap().remotes.is_empty());
}

#[test]
fn preview_honors_selected_branches_and_refuses_stale_commits() {
    let f = fixture();
    run(&f.local, &["switch", "-c", "feature"]);
    commit(&f.local, "feature.txt", "v1\n");
    run(&f.local, &["branch", "excluded", "dev"]);
    let plan = plan_merge(&f.local, "dev", Some(&set(&["feature"])), &[]).unwrap();
    assert_eq!(plan.sources.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["feature"]);
    let old_dev = run(&f.local, &["rev-parse", "dev"]);
    commit(&f.local, "feature.txt", "v2\n");
    assert!(execute(&[plan], false).unwrap_err().to_string().contains("đã thay đổi"));
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), old_dev);
    let next = plan_merge(&f.local, "dev", None, &[]).unwrap();
    run(&f.local, &["switch", "dev"]);
    commit(&f.local, "dev.txt", "changed\n");
    assert!(execute(&[next], false).unwrap_err().to_string().contains("đã thay đổi"));
}

#[test]
fn preview_counts_the_commits_each_branch_brings() {
    let f = fixture();
    run(&f.local, &["switch", "-c", "ahead"]);
    commit(&f.local, "a.txt", "1\n");
    commit(&f.local, "a.txt", "2\n");
    run(&f.local, &["switch", "dev"]);
    run(&f.local, &["branch", "merged", "dev"]);
    commit(&f.local, "dev.txt", "dev\n");
    run(&f.local, &["switch", "-c", "diverged", "HEAD~1"]);
    commit(&f.local, "d.txt", "d\n");
    run(&f.local, &["switch", "dev"]);
    let mut counts: Vec<(String, u32)> = plan_merge(&f.local, "dev", None, &[]).unwrap().sources.into_iter().map(|s| (s.name, s.commits)).collect();
    counts.sort();
    assert_eq!(counts, vec![("ahead".into(), 2), ("diverged".into(), 1), ("merged".into(), 0)]);
}

#[test]
fn a_conflict_stops_the_batch_preserves_state_and_can_be_aborted() {
    let (first, second) = (fixture(), fixture());
    run(&first.local, &["switch", "-c", "feature"]);
    commit(&first.local, "base.txt", "feature conflict\n");
    run(&first.local, &["switch", "dev"]);
    let before = commit(&first.local, "base.txt", "dev conflict\n");
    run(&second.local, &["switch", "-c", "feature"]);
    commit(&second.local, "feature.txt", "second\n");
    let second_before = run(&second.local, &["rev-parse", "dev"]);
    let plans = [plan_merge(&first.local, "dev", None, &[]).unwrap(), plan_merge(&second.local, "dev", None, &[]).unwrap()];
    let error = execute(&plans, false).unwrap_err();
    assert!(matches!(error, Error::Refused(_)) && error.to_string().contains("Xung đột"));
    assert_eq!(status(&first.local).unwrap().operation, "MERGE_HEAD");
    let message_path = run(&first.local, &["rev-parse", "--git-path", "MERGE_MSG"]);
    let message = std::fs::read_to_string(first.local.join(message_path)).unwrap();
    assert_eq!(message.lines().next(), Some("Merge branch 'feature' into dev"));
    // What the TUI shows about the stopped merge: the branch, the target and the files.
    assert_eq!(status(&first.local).unwrap().merging.as_deref(), Some("feature"));
    let stopped = merge_in_progress(&first.local).unwrap().unwrap();
    assert_eq!((stopped.target.as_str(), stopped.source.as_deref(), stopped.files.clone()), ("dev", Some("feature"), vec!["base.txt".to_string()]));
    assert!(merge_in_progress(&second.local).unwrap().is_none());
    assert_eq!(run(&second.local, &["rev-parse", "dev"]), second_before);
    abort_merge(&first.local).unwrap();
    let state = status(&first.local).unwrap();
    assert_eq!((state.operation.as_str(), state.dirty), ("", 0));
    assert_eq!(run(&first.local, &["rev-parse", "dev"]), before);
    assert!(abort_merge(&first.local).is_err());
    assert!(status(&first.local).unwrap().merging.is_none());
}

#[test]
fn a_single_plan_still_refuses_a_branch_that_moved_after_the_preview() {
    let f = fixture();
    run(&f.local, &["switch", "-c", "feature"]);
    commit(&f.local, "feature.txt", "one\n");
    run(&f.local, &["switch", "dev"]);
    let plan = plan_merge(&f.local, "dev", None, &[]).unwrap();
    run(&f.local, &["switch", "feature"]);
    commit(&f.local, "feature.txt", "two\n");
    run(&f.local, &["switch", "dev"]);
    let before = run(&f.local, &["rev-parse", "dev"]);
    let error = execute(&[plan], false).unwrap_err();
    assert!(error.to_string().contains("đã thay đổi"), "{error}");
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), before);
}

#[test]
fn repositories_predicted_clean_merge_side_by_side_and_each_one_completes() {
    let repos: Vec<_> = (0..3).map(|_| fixture()).collect();
    for (index, f) in repos.iter().enumerate() {
        for name in ["one", "two"] {
            run(&f.local, &["switch", "-c", name, "dev"]);
            commit(&f.local, &format!("{name}-{index}.txt"), name);
        }
        run(&f.local, &["switch", "one"]);
    }
    let mut plans: Vec<_> = repos.iter().map(|f| plan_merge(&f.local, "dev", None, &[]).unwrap()).collect();
    for plan in &mut plans {
        predict_conflicts(plan).unwrap();
        assert!(plan.predicted);
    }
    let completed = std::sync::Mutex::new(Vec::new());
    let skipped = execute_plans(&plans, &|_, _| {}, &mut |plan| completed.lock().unwrap().push(plan.path.clone()), &[], true, OnConflict::Stop).unwrap();
    assert!(skipped.is_empty());
    assert_eq!(completed.into_inner().unwrap().len(), 3);
    for f in &repos {
        // Both sources are in dev, and the repository is back on the branch it had.
        assert_eq!(run(&f.local, &["branch", "--show-current"]), "one");
        for name in ["one", "two"] {
            run(&f.local, &["merge-base", "--is-ancestor", name, "dev"]);
        }
    }
}

#[test]
fn the_one_process_prediction_matches_the_step_by_step_one_on_tricky_histories() {
    let f = fixture();
    // a-base, then b-stacked on top of it: with the right merge base b is clean after a.
    run(&f.local, &["switch", "-c", "a-base"]);
    commit(&f.local, "shared.txt", "a\n");
    run(&f.local, &["switch", "-c", "b-stacked"]);
    commit(&f.local, "shared.txt", "a\nb\n");
    // c-rival changes the same file from dev: it conflicts with a-base merged first.
    run(&f.local, &["switch", "-c", "c-rival", "dev"]);
    commit(&f.local, "shared.txt", "c\n");
    // d-synced merged dev in after dev moved on: it meets dev's history twice.
    run(&f.local, &["switch", "-c", "d-synced", "dev"]);
    commit(&f.local, "d.txt", "d\n");
    run(&f.local, &["switch", "dev"]);
    commit(&f.local, "dev.txt", "dev\n");
    run(&f.local, &["switch", "d-synced"]);
    run(&f.local, &["merge", "--no-edit", "dev"]);
    commit(&f.local, "dev.txt", "dev\nd\n");
    // e-against-dev changes what dev changed last.
    run(&f.local, &["switch", "-c", "e-against-dev", "dev~1"]);
    commit(&f.local, "dev.txt", "other\n");
    run(&f.local, &["switch", "dev"]);
    let plan = plan_merge(&f.local, "dev", None, &[]).unwrap();
    let mut fast = plan.clone();
    let _ = kapygit_core::git::runner::take_thread_metrics();
    predict_conflicts(&mut fast).unwrap();
    let (commands, _, _) = kapygit_core::git::runner::take_thread_metrics();
    let mut exact = plan;
    predict_step_by_step(&mut exact).unwrap();
    let show = |plan: &kapygit_core::git::MergePlan| plan.sources.iter().map(|s| (s.name.clone(), s.conflicts.clone())).collect::<Vec<_>>();
    assert_eq!(show(&fast), show(&exact));
    assert_eq!(
        show(&fast).into_iter().filter(|(_, c)| !c.is_empty()).map(|(n, _)| n).collect::<Vec<_>>(),
        vec!["c-rival".to_string(), "e-against-dev".to_string()]
    );
    // Git 2.45 and later answer the whole plan in a few processes, not three per source.
    if git_at_least(2, 45) {
        assert!(commands <= 5, "{commands} Git commands");
    }
}

fn git_at_least(major: u32, minor: u32) -> bool {
    let version = std::process::Command::new("git").arg("--version").output().unwrap();
    let text = String::from_utf8_lossy(&version.stdout);
    let mut numbers = text.split_whitespace().nth(2).unwrap_or("0.0").split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0)) >= (major, minor)
}

#[test]
fn conflicts_are_predicted_without_touching_the_repository() {
    let f = fixture();
    run(&f.local, &["switch", "-c", "a-clean"]);
    commit(&f.local, "clean.txt", "clean\n");
    run(&f.local, &["switch", "-c", "b-conflict", "dev"]);
    commit(&f.local, "base.txt", "feature\n");
    // c-later conflicts only with what a-clean brings first: the prediction merges in order.
    run(&f.local, &["switch", "-c", "c-later", "dev"]);
    commit(&f.local, "clean.txt", "other\n");
    run(&f.local, &["switch", "dev"]);
    let dev = commit(&f.local, "base.txt", "dev\n");
    let refs = run(&f.local, &["for-each-ref"]);
    let mut plan = plan_merge(&f.local, "dev", None, &[]).unwrap();
    predict_conflicts(&mut plan).unwrap();
    let conflicts: Vec<(&str, Vec<String>)> = plan.sources.iter().map(|s| (s.name.as_str(), s.conflicts.clone())).collect();
    assert_eq!(conflicts, vec![("a-clean", vec![]), ("b-conflict", vec!["base.txt".to_string()]), ("c-later", vec!["clean.txt".to_string()])]);
    // Nothing moved: refs, HEAD, index and tree are as before.
    assert_eq!(run(&f.local, &["for-each-ref"]), refs);
    assert_eq!(run(&f.local, &["rev-parse", "HEAD"]), dev);
    let state = status(&f.local).unwrap();
    assert_eq!((state.branch.as_str(), state.operation.as_str(), state.dirty), ("dev", "", 0));
}

#[test]
fn skip_repo_aborts_the_conflict_keeps_earlier_merges_and_goes_on() {
    let (first, second) = (fixture(), fixture());
    run(&first.local, &["switch", "-c", "a-clean"]);
    commit(&first.local, "clean.txt", "clean\n");
    run(&first.local, &["switch", "-c", "b-conflict", "dev"]);
    commit(&first.local, "base.txt", "feature\n");
    run(&first.local, &["switch", "-c", "c-after", "dev"]);
    commit(&first.local, "after.txt", "after\n");
    run(&first.local, &["switch", "dev"]);
    commit(&first.local, "base.txt", "dev\n");
    run(&first.local, &["switch", "-c", "work"]);
    run(&second.local, &["switch", "-c", "feature"]);
    commit(&second.local, "feature.txt", "second\n");
    run(&second.local, &["switch", "dev"]);
    let plans = [plan_merge(&first.local, "dev", None, &[]).unwrap(), plan_merge(&second.local, "dev", None, &[]).unwrap()];
    let mut completed = Vec::new();
    let skipped = execute_plans(&plans, &|_, _| {}, &mut |plan| completed.push(plan.path.clone()), &[], true, OnConflict::SkipRepo).unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!((skipped[0].source.as_str(), skipped[0].files.clone()), ("b-conflict", vec!["base.txt".to_string()]));
    assert_eq!(completed, vec![second.local.clone()]);
    // The first repo keeps a-clean, has no merge in progress, skipped c-after and is back on work.
    let state = status(&first.local).unwrap();
    assert_eq!((state.branch.as_str(), state.operation.as_str(), state.dirty), ("work", "", 0));
    assert!(run(&first.local, &["log", "--format=%s", "dev"]).contains("Merge branch 'a-clean' into dev"));
    assert!(!run(&first.local, &["log", "--format=%s", "dev"]).contains("c-after"));
    // The second repo was merged.
    assert_eq!(std::fs::read_to_string(second.local.join("feature.txt")).unwrap(), "second\n");
}

#[test]
fn return_to_branch_after_a_clean_merge_and_stay_on_the_target_after_a_conflict() {
    let (clean, conflict) = (fixture(), fixture());
    run(&clean.local, &["switch", "-c", "feature/a"]);
    commit(&clean.local, "a.txt", "a\n");
    run(&clean.local, &["switch", "-c", "work"]);
    execute(&[plan_merge(&clean.local, "dev", Some(&set(&["feature/a"])), &[]).unwrap()], true).unwrap();
    assert_eq!(run(&clean.local, &["branch", "--show-current"]), "work");
    assert_eq!(run(&clean.local, &["rev-parse", "dev"]), run(&clean.local, &["rev-parse", "feature/a"]));
    run(&clean.local, &["switch", "-c", "feature/b"]);
    commit(&clean.local, "b.txt", "b\n");
    execute(&[plan_merge(&clean.local, "dev", Some(&set(&["feature/b"])), &[]).unwrap()], false).unwrap();
    assert_eq!(run(&clean.local, &["branch", "--show-current"]), "dev");
    run(&conflict.local, &["switch", "-c", "feature"]);
    commit(&conflict.local, "base.txt", "feature\n");
    run(&conflict.local, &["switch", "dev"]);
    commit(&conflict.local, "base.txt", "dev\n");
    run(&conflict.local, &["switch", "feature"]);
    assert!(execute(&[plan_merge(&conflict.local, "dev", None, &[]).unwrap()], true).unwrap_err().to_string().contains("Xung đột"));
    assert_eq!(run(&conflict.local, &["branch", "--show-current"]), "dev");
    assert_eq!(status(&conflict.local).unwrap().operation, "MERGE_HEAD");
}

#[test]
fn the_whole_batch_is_revalidated_before_the_first_merge() {
    let (first, second) = (fixture(), fixture());
    run(&first.local, &["switch", "-c", "feature"]);
    commit(&first.local, "feature.txt", "first\n");
    let before = run(&first.local, &["rev-parse", "dev"]);
    let plans = [plan_merge(&first.local, "dev", None, &[]).unwrap(), plan_merge(&second.local, "dev", None, &[]).unwrap()];
    std::fs::write(second.local.join("dirty.txt"), "dirty").unwrap();
    assert!(execute(&plans, false).unwrap_err().to_string().contains("working tree"));
    assert_eq!(run(&first.local, &["rev-parse", "dev"]), before);
}

#[test]
fn protected_branches_are_never_merge_targets_or_sources() {
    let f = fixture();
    run(&f.local, &["branch", "main"]);
    run(&f.local, &["switch", "-c", "feature"]);
    commit(&f.local, "feature.txt", "x\n");
    assert!(plan_merge(&f.local, "main", None, &[]).unwrap_err().to_string().contains("PROTECTED"));
    let plan = plan_merge(&f.local, "dev", None, &[]).unwrap();
    assert!(plan.sources.iter().all(|source| source.name != "main"));
    let mut forged = plan.clone();
    forged.sources.push(kapygit_core::git::MergeSource { name: "main".into(), sha: run(&f.local, &["rev-parse", "main"]), commits: 0, conflicts: Vec::new() });
    assert!(execute(&[forged], false).unwrap_err().to_string().contains("PROTECTED"));
}

#[test]
fn branches_checked_out_in_another_worktree_are_protected_for_sync_and_merge() {
    let f = fixture();
    let other = f.dir.path().join("other worktree");
    run(&f.local, &["switch", "-c", "feature"]);
    commit(&f.local, "feature.txt", "x\n");
    run(&f.local, &["switch", "-c", "work"]);
    run(&f.local, &["worktree", "add", other.to_str().unwrap(), "dev"]);
    assert!(plan_merge(&f.local, "dev", None, &[]).unwrap_err().to_string().contains("worktree"));
    commit(&f.seed, "remote.txt", "new\n");
    run(&f.seed, &["push"]);
    assert!(synchronize(&f.local, &quiet, true).unwrap_err().to_string().contains("worktree"));
}

#[test]
fn stopping_a_merge_keeps_what_was_merged_and_goes_back_to_the_branch() {
    use kapygit_core::cancel::{self, CancelToken};
    let f = fixture();
    for name in ["feature/a", "feature/b"] {
        run(&f.local, &["switch", "-c", name, "dev"]);
        commit(&f.local, &format!("{}.txt", &name[8..]), "new\n");
    }
    run(&f.local, &["switch", "-c", "work", "dev"]);
    let plan = plan_merge(&f.local, "dev", Some(&set(&["feature/a", "feature/b"])), &[]).unwrap();
    let token = CancelToken::default();
    let stop = token.clone();
    // Asked to stop while the first of two branches merges.
    let log = move |message: &str, _: &std::path::Path| {
        if message.contains("merge feature/a") {
            stop.cancel();
        }
    };
    let result = cancel::with(Some(token), || execute_plans(std::slice::from_ref(&plan), &log, &mut |_| {}, &[], true, OnConflict::Stop));
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    let state = status(&f.local).unwrap();
    assert_eq!((state.branch.as_str(), state.operation.as_str(), state.dirty), ("work", "", 0));
    let merged = run(&f.local, &["branch", "--merged", "dev", "--format=%(refname:short)"]);
    assert!(merged.lines().any(|name| name == "feature/a") && !merged.lines().any(|name| name == "feature/b"), "{merged}");
    // The rest merges later as if nothing had happened.
    execute(&[plan_merge(&f.local, "dev", Some(&set(&["feature/a", "feature/b"])), &[]).unwrap()], true).unwrap();
    assert!(run(&f.local, &["ls-tree", "--name-only", "dev"]).contains("b.txt"));
}

#[test]
fn stopping_a_sync_moves_no_local_branch() {
    use kapygit_core::cancel::{self, CancelToken};
    let f = fixture();
    let before = run(&f.local, &["rev-parse", "dev"]);
    commit(&f.seed, "later.txt", "later\n");
    run(&f.seed, &["push"]);
    let token = CancelToken::default();
    let stop = token.clone();
    let result = cancel::with(Some(token), || synchronize(&f.local, &move |_: &str| stop.cancel(), true));
    assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), before);
    synchronize(&f.local, &quiet, true).unwrap();
    assert_ne!(run(&f.local, &["rev-parse", "dev"]), before);
}
