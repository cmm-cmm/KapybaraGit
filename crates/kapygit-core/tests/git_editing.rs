//! Integration tests for branch/tag editing, pull/push of one branch, working-tree and history
//! operations, the graph, commit diffs, inspectors and Git identity. Mirrors the TypeScript
//! tests in branches, tags, branch-transfer, workflow, graph, commit and settings.

mod common;
use common::{commit, fixture, run};
use kapygit_core::git::graph::{BranchKind, DiffKind, read_commit, read_file_diff, read_graph};
use kapygit_core::git::inspect::{InspectKind, compare_refs, inspect};
use kapygit_core::git::operations::{GitOperation, diff_hunks, execute_operation, prepare_operation};
use kapygit_core::git::refs::{BranchSelection, TagSelection, create_branch, create_tag, delete_branch, delete_tag, push_tag, rename_branch};
use kapygit_core::git::transfer::{BranchTransfer, TransferKind, execute_branch_transfer, finish_fetched_pull, prepare_branch_transfer};
use std::fs;

#[test]
fn branches_use_the_selected_commit_and_refuse_protected_stale_or_unmerged_changes() {
    let f = fixture();
    let first = run(&f.local, &["rev-parse", "HEAD"]);
    let second = commit(&f.local, "a.txt", "a\n");
    fs::write(f.local.join("dirty.txt"), "keep\n").unwrap();
    create_branch(&f.local, "feature/x", &first, &[]).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "feature/x"]), first);
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "dev");
    assert!(f.local.join("dirty.txt").exists());
    for bad in ["", " x", "-x", "refs/heads/x", "main", "MASTER", "@{-1}"] {
        assert!(create_branch(&f.local, bad, &first, &[]).is_err(), "{bad:?}");
    }
    assert!(create_branch(&f.local, "release", &first, &["release".into()]).is_err());
    assert!(create_branch(&f.local, "y", "nothex", &[]).is_err());
    // A stale selection cannot rename or delete.
    let stale = BranchSelection { name: "feature/x".into(), sha: second.clone() };
    assert!(rename_branch(&f.local, &stale, "feature/y", &[]).is_err());
    assert!(delete_branch(&f.local, &stale, &[]).is_err());
    let current = BranchSelection { name: "feature/x".into(), sha: first.clone() };
    rename_branch(&f.local, &current, "feature/y", &[]).unwrap();
    // An unmerged branch is never force-deleted.
    run(&f.local, &["switch", "-q", "-c", "lost"]);
    let lost = commit(&f.local, "lost.txt", "lost\n");
    run(&f.local, &["switch", "-q", "dev"]);
    let error = delete_branch(&f.local, &BranchSelection { name: "lost".into(), sha: lost.clone() }, &[]).unwrap_err();
    assert!(error.to_string().contains("lost"));
    assert_eq!(run(&f.local, &["rev-parse", "lost"]), lost);
    delete_branch(&f.local, &BranchSelection { name: "feature/y".into(), sha: first }, &[]).unwrap();
    assert!(run(&f.local, &["branch", "--list", "feature/y"]).is_empty());
}

#[test]
fn tags_target_the_selected_commit_and_push_exactly_one_tag() {
    let f = fixture();
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    create_tag(&f.local, "v1.0.0", &head, "").unwrap();
    create_tag(&f.local, "v1.1.0", &head, "Release notes").unwrap();
    assert_eq!(run(&f.local, &["cat-file", "-t", "v1.1.0"]), "tag");
    assert!(create_tag(&f.local, "-x", &head, "").is_err());
    let object = run(&f.local, &["rev-parse", "refs/tags/v1.1.0"]);
    // mirror and followTags in the configuration must not widen the push.
    run(&f.local, &["config", "remote.origin.mirror", "true"]);
    run(&f.local, &["config", "push.followTags", "true"]);
    push_tag(&f.local, &TagSelection { name: "v1.1.0".into(), object_sha: object.clone() }, "origin").unwrap();
    let remote_tags = run(&f.remote, &["tag", "--list"]);
    assert_eq!(remote_tags, "v1.1.0");
    assert!(push_tag(&f.local, &TagSelection { name: "v1.1.0".into(), object_sha: object.clone() }, "nowhere").is_err());
    assert!(delete_tag(&f.local, &TagSelection { name: "v1.0.0".into(), object_sha: object.clone() }).is_err());
    delete_tag(&f.local, &TagSelection { name: "v1.1.0".into(), object_sha: object }).unwrap();
    assert_eq!(run(&f.local, &["tag", "--list"]), "v1.0.0");
}

#[test]
fn the_tags_page_knows_head_history_and_the_remotes() {
    use kapygit_core::git::refs::{delete_remote_tag, tag_remote_status};
    let f = fixture();
    let first = run(&f.local, &["rev-parse", "HEAD"]);
    create_tag(&f.local, "v1.0.0", &first, "First").unwrap();
    let second = commit(&f.local, "a.txt", "a\n");
    create_tag(&f.local, "v1.10.0", &second, "").unwrap();
    commit(&f.local, "b.txt", "b\n");
    // A tag on a side branch is not in the history of HEAD.
    run(&f.local, &["switch", "-q", "-c", "side"]);
    let side = commit(&f.local, "side.txt", "side\n");
    create_tag(&f.local, "v1.9.0", &side, "").unwrap();
    run(&f.local, &["switch", "-q", "dev"]);
    let tags = inspect(&f.local, InspectKind::Tags).unwrap();
    let names: Vec<&str> = tags.items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(names, vec!["v1.10.0", "v1.9.0", "v1.0.0"]);
    let info = |name: &str| tags.items.iter().find(|item| item.id == name).unwrap().tag.clone().unwrap();
    assert!(info("v1.10.0").contained && !info("v1.9.0").contained && info("v1.0.0").contained);
    assert_eq!(info("v1.10.0").head_distance, Some(1), "HEAD is one commit past the newest tag");
    assert_eq!((info("v1.0.0").kind.as_str(), info("v1.10.0").kind.as_str()), ("annotated", "lightweight"));
    // Remotes: pushed, then deleted there only while it is the same object.
    let object = run(&f.local, &["rev-parse", "refs/tags/v1.0.0"]);
    let tag = TagSelection { name: "v1.0.0".into(), object_sha: object.clone() };
    push_tag(&f.local, &tag, "origin").unwrap();
    let status = tag_remote_status(&f.local).unwrap();
    assert_eq!(status[0].tags.get("v1.0.0"), Some(&object));
    assert!(!status[0].tags.contains_key("v1.10.0"));
    assert!(delete_remote_tag(&f.local, &TagSelection { name: "v1.10.0".into(), object_sha: second.clone() }, "origin").is_err(), "not on the remote");
    delete_remote_tag(&f.local, &tag, "origin").unwrap();
    assert!(run(&f.remote, &["tag", "--list"]).is_empty());
    assert_eq!(run(&f.local, &["rev-parse", "refs/tags/v1.0.0"]), object, "the local tag stays");
    // A remote tag that moved is not deleted.
    run(&f.local, &["push", "-q", "origin", "dev"]);
    run(&f.remote, &["tag", "v1.0.0", &second]);
    assert!(delete_remote_tag(&f.local, &tag, "origin").unwrap_err().to_string().contains("khác"));
    // An unreachable remote reports its error and leaves the others.
    run(&f.local, &["remote", "add", "gone", f.local.join("missing.git").to_str().unwrap()]);
    let status = tag_remote_status(&f.local).unwrap();
    assert!(status.iter().find(|remote| remote.remote == "gone").unwrap().error.is_some());
    assert!(status.iter().find(|remote| remote.remote == "origin").unwrap().error.is_none());
}

#[test]
fn pull_fast_forwards_without_checkout_and_push_sets_a_new_upstream() {
    let f = fixture();
    run(&f.local, &["switch", "-q", "-c", "topic"]);
    let topic = run(&f.local, &["rev-parse", "HEAD"]);
    run(&f.local, &["switch", "-q", "dev"]);
    let upstream = commit(&f.seed, "seed.txt", "seed\n");
    run(&f.seed, &["push", "-q", "origin", "dev"]);
    let dev = run(&f.local, &["rev-parse", "dev"]);
    let request = BranchTransfer { kind: TransferKind::Pull, branch: BranchSelection { name: "dev".into(), sha: dev.clone() }, remote: None };
    let plan = prepare_branch_transfer(&f.local, &request, &[], true).unwrap();
    assert_eq!(plan.remote_sha, upstream);
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), dev, "a preview moves nothing");
    execute_branch_transfer(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), upstream);
    // Push a branch without upstream: exactly that branch, then the upstream is set.
    run(&f.local, &["tag", "local-only"]);
    let push = BranchTransfer { kind: TransferKind::Push, branch: BranchSelection { name: "topic".into(), sha: topic.clone() }, remote: Some("origin".into()) };
    let plan = prepare_branch_transfer(&f.local, &push, &[], true).unwrap();
    assert!(plan.remote_sha.is_empty());
    execute_branch_transfer(&plan, &[]).unwrap();
    assert_eq!(run(&f.remote, &["rev-parse", "topic"]), topic);
    assert!(run(&f.remote, &["tag", "--list"]).is_empty(), "tags are not sent");
    assert_eq!(run(&f.local, &["config", "branch.topic.merge"]), "refs/heads/topic");
    // Protected branches are never pushed; stale previews are refused.
    let protected = BranchTransfer { kind: TransferKind::Push, branch: BranchSelection { name: "topic".into(), sha: topic.clone() }, remote: None };
    assert!(prepare_branch_transfer(&f.local, &protected, &["topic".into()], false).is_err());
    let stale = BranchTransfer { kind: TransferKind::Pull, branch: BranchSelection { name: "dev".into(), sha: dev }, remote: None };
    assert!(prepare_branch_transfer(&f.local, &stale, &[], true).is_err());
    // A dirty tree refuses a pull.
    fs::write(f.local.join("base.txt"), "changed\n").unwrap();
    let current = BranchTransfer { kind: TransferKind::Pull, branch: BranchSelection { name: "dev".into(), sha: upstream }, remote: None };
    assert!(prepare_branch_transfer(&f.local, &current, &[], true).is_err());
}

#[test]
fn a_fetched_pull_finishes_without_fetching_again_and_still_checks_local_state() {
    let f = fixture();
    run(&f.local, &["switch", "-q", "-c", "topic"]);
    run(&f.local, &["branch", "-q", "--set-upstream-to=origin/dev"]);
    run(&f.local, &["switch", "-q", "dev"]);
    let dev = run(&f.local, &["rev-parse", "dev"]);
    let upstream = commit(&f.seed, "seed.txt", "seed\n");
    run(&f.seed, &["push", "-q", "origin", "dev"]);
    let pull =
        |name: &str, sha: &str| BranchTransfer { kind: TransferKind::Pull, branch: BranchSelection { name: name.into(), sha: sha.into() }, remote: None };
    // Checked-out branch: fast-forward from the plan's fetch.
    let plan = prepare_branch_transfer(&f.local, &pull("dev", &dev), &[], true).unwrap();
    // A commit pushed after the plan is not fetched again: the finish uses the plan's fetch.
    commit(&f.seed, "later.txt", "later\n");
    run(&f.seed, &["push", "-q", "origin", "dev"]);
    finish_fetched_pull(&plan).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), upstream);
    // Another branch moves by update-ref, only from its planned commit.
    let plan = prepare_branch_transfer(&f.local, &pull("topic", &dev), &[], true).unwrap();
    finish_fetched_pull(&plan).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "topic"]), run(&f.local, &["rev-parse", "origin/dev"]));
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "dev");
    // Local changes after the plan are refused: a dirty tree, a moved branch, a switch.
    let dev = run(&f.local, &["rev-parse", "dev"]);
    let plan = prepare_branch_transfer(&f.local, &pull("dev", &dev), &[], true).unwrap();
    fs::write(f.local.join("base.txt"), "changed\n").unwrap();
    assert!(finish_fetched_pull(&plan).is_err());
    run(&f.local, &["checkout", "-q", "--", "base.txt"]);
    commit(&f.local, "own.txt", "own\n");
    assert!(finish_fetched_pull(&plan).is_err());
    run(&f.local, &["reset", "-q", "--hard", &dev]);
    run(&f.local, &["switch", "-q", "topic"]);
    assert!(finish_fetched_pull(&plan).is_err());
    run(&f.local, &["switch", "-q", "dev"]);
    finish_fetched_pull(&plan).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), run(&f.local, &["rev-parse", "origin/dev"]));
    // A push plan is never finished this way.
    let push = BranchTransfer {
        kind: TransferKind::Push,
        branch: BranchSelection { name: "topic".into(), sha: run(&f.local, &["rev-parse", "topic"]) },
        remote: Some("origin".into()),
    };
    let plan = prepare_branch_transfer(&f.local, &push, &[], true).unwrap();
    assert!(finish_fetched_pull(&plan).is_err());
}

#[test]
fn working_items_group_files_and_count_the_lines_of_each_side() {
    use kapygit_core::git::inspect::{LineCount, WorkingGroup, working_items};
    let f = fixture();
    fs::write(f.local.join("staged.txt"), "one\ntwo\n").unwrap();
    run(&f.local, &["add", "staged.txt"]);
    // Staged, then changed again: both sides counted.
    fs::write(f.local.join("base.txt"), "base\nstaged\n").unwrap();
    run(&f.local, &["add", "base.txt"]);
    fs::write(f.local.join("base.txt"), "base\nstaged\nlater\n").unwrap();
    fs::write(f.local.join("new.txt"), "a\nb\nc").unwrap();
    fs::write(f.local.join("blob.bin"), [0u8, 1, 2]).unwrap();
    let items = working_items(&f.local, None).unwrap();
    let groups: Vec<(&str, WorkingGroup)> = items.iter().map(|item| (item.id.as_str(), item.change.as_ref().unwrap().group())).collect();
    assert_eq!(
        groups,
        vec![
            ("staged.txt", WorkingGroup::Staged),
            ("base.txt", WorkingGroup::Partial),
            ("blob.bin", WorkingGroup::Untracked),
            ("new.txt", WorkingGroup::Untracked)
        ]
    );
    let change = |id: &str| items.iter().find(|item| item.id == id).unwrap().change.clone().unwrap();
    assert_eq!(change("staged.txt").staged_lines, Some(LineCount { added: 2, removed: 0 }));
    assert_eq!(
        (change("base.txt").staged_lines, change("base.txt").unstaged_lines),
        (Some(LineCount { added: 1, removed: 0 }), Some(LineCount { added: 1, removed: 0 }))
    );
    assert_eq!(change("new.txt").unstaged_lines, Some(LineCount { added: 3, removed: 0 }));
    assert_eq!(change("blob.bin").unstaged_lines, None);
    assert!(items.iter().find(|item| item.id == "base.txt").unwrap().lines.iter().any(|line| line.contains("Một phần đã stage")));
    // The Workspace counts come from the same status read.
    let status = kapygit_core::git::status(&f.local).unwrap();
    assert_eq!((status.changes.staged, status.changes.unstaged, status.changes.untracked, status.dirty), (2, 1, 2, 4));
    // A rename keeps its old name.
    run(&f.local, &["commit", "-q", "-m", "staged"]);
    run(&f.local, &["mv", "staged.txt", "moved.txt"]);
    let moved = working_items(&f.local, None).unwrap().into_iter().find(|item| item.id == "moved.txt").unwrap();
    assert_eq!(moved.change.unwrap().renamed_from.as_deref(), Some("staged.txt"));
}

#[test]
fn stage_and_commit_only_selected_files_and_refuse_a_changed_tree() {
    let f = fixture();
    fs::write(f.local.join("a.txt"), "a\n").unwrap();
    fs::write(f.local.join("b.txt"), "b\n").unwrap();
    let stage = GitOperation::Stage { paths: vec!["a.txt".into()] };
    let plan = prepare_operation(&f.local, &stage, &[]).unwrap();
    // Anything changing after the preview invalidates it.
    fs::write(f.local.join("b.txt"), "b2\n").unwrap();
    assert!(execute_operation(&plan, &[]).is_err());
    let plan = prepare_operation(&f.local, &stage, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    let commit_plan = prepare_operation(&f.local, &GitOperation::Commit { message: "Add a".into(), all: false, amend: false }, &[]).unwrap();
    execute_operation(&commit_plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["show", "--name-only", "--format=", "HEAD"]), "a.txt");
    assert!(run(&f.local, &["status", "--porcelain"]).contains("?? b.txt"));
    assert!(prepare_operation(&f.local, &GitOperation::Commit { message: "empty".into(), all: false, amend: false }, &[]).is_err(), "nothing staged");
    assert!(prepare_operation(&f.local, &GitOperation::Stage { paths: vec!["missing.txt".into()] }, &[]).is_err());
    // Protected branches refuse every write.
    assert!(prepare_operation(&f.local, &GitOperation::Stage { paths: vec!["b.txt".into()] }, &["dev".into()]).is_err());
}

#[test]
fn commit_can_stage_everything_first_and_amends_only_what_is_not_pushed() {
    let f = fixture();
    fs::write(f.local.join("base.txt"), "changed\n").unwrap();
    fs::write(f.local.join("new.txt"), "new\n").unwrap();
    let all = GitOperation::Commit { message: "Everything".into(), all: true, amend: false };
    let plan = prepare_operation(&f.local, &all, &[]).unwrap();
    assert!(plan.lines.iter().any(|line| line.contains("new.txt")), "{:?}", plan.lines);
    assert_eq!(run(&f.local, &["diff", "--cached", "--name-only"]), "", "a preview stages nothing");
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "");
    assert_eq!(run(&f.local, &["show", "--name-only", "--format=", "HEAD"]), "base.txt\nnew.txt");
    // Not pushed yet: amend replaces the message.
    let amend = GitOperation::Commit { message: "Everything, reworded".into(), all: false, amend: true };
    let plan = prepare_operation(&f.local, &amend, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["log", "-1", "--format=%s"]), "Everything, reworded");
    assert_eq!(run(&f.local, &["rev-list", "--count", "origin/dev..dev"]), "1");
    // Once on the upstream, amend is refused.
    run(&f.local, &["push", "-q", "origin", "dev"]);
    let error = prepare_operation(&f.local, &amend, &[]).unwrap_err().to_string();
    assert!(error.contains("upstream"), "{error}");
    // A long subject is flagged in the preview.
    fs::write(f.local.join("later.txt"), "x\n").unwrap();
    let long = GitOperation::Commit { message: "x".repeat(80), all: true, amend: false };
    assert!(prepare_operation(&f.local, &long, &[]).unwrap().lines.iter().any(|line| line.contains("80")));
    let clean = fixture();
    assert!(prepare_operation(&clean.local, &all, &[]).is_err(), "nothing to commit");
}

#[test]
fn line_staging_keeps_unselected_edits() {
    let f = fixture();
    fs::write(f.local.join("base.txt"), "one\ntwo\nthree\n").unwrap();
    run(&f.local, &["commit", "-qam", "three lines"]);
    fs::write(f.local.join("base.txt"), "ONE\ntwo\nTHREE\n").unwrap();
    let (_, hunks) = diff_hunks(&f.local, "base.txt").unwrap();
    assert_eq!(hunks.len(), 2);
    let plan = prepare_operation(&f.local, &GitOperation::StageLines { path: "base.txt".into(), hunk: 0, first: 1, last: 2 }, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["show", ":base.txt"]), "ONE\ntwo\nthree");
    assert_eq!(fs::read_to_string(f.local.join("base.txt")).unwrap(), "ONE\ntwo\nTHREE\n");
}

#[test]
fn stash_modes_suggest_conflicts_and_branch_off() {
    use kapygit_core::git::operations::StashMode;
    let f = fixture();
    let save = |message: &str, mode: StashMode| {
        let plan = prepare_operation(&f.local, &GitOperation::StashSave { message: message.into(), mode }, &[]).unwrap();
        execute_operation(&plan, &[]).unwrap();
    };
    // Keep index: the staged part is saved and also stays.
    fs::write(
        f.local.join("base.txt"),
        "staged
",
    )
    .unwrap();
    run(&f.local, &["add", "base.txt"]);
    fs::write(
        f.local.join("loose.txt"),
        "loose
",
    )
    .unwrap();
    save("keep", StashMode::KeepIndex);
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "M  base.txt");
    // Staged only: unstaged edits stay.
    fs::write(
        f.local.join("other.txt"),
        "other
",
    )
    .unwrap();
    save("staged", StashMode::Staged);
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "?? other.txt");
    assert!(prepare_operation(&f.local, &GitOperation::StashSave { message: "none".into(), mode: StashMode::Staged }, &[]).is_err(), "nothing staged");
    // Chosen paths only, a new file included.
    fs::write(
        f.local.join("base.txt"),
        "edited
",
    )
    .unwrap();
    save("paths", StashMode::Paths(vec!["other.txt".into()]));
    assert_eq!(run(&f.local, &["status", "--porcelain"]), " M base.txt");
    run(&f.local, &["checkout", "--", "base.txt"]);
    // The list says where each stash came from and what it holds.
    let stash = inspect(&f.local, InspectKind::Stash).unwrap();
    assert_eq!(stash.items.len(), 3);
    assert_eq!(stash.items[0].label, "stash@{0} · paths · 1 file", "{:?}", stash.items[0]);
    assert!(stash.items[0].lines.iter().any(|line| line.contains("dev")));
    // HEAD changes a file of the "staged" stash: applying it may conflict.
    let staged = stash.items.iter().find(|item| item.label.contains("· staged ·")).unwrap().clone();
    commit(
        &f.local,
        "base.txt",
        "moved on
",
    );
    let apply = GitOperation::StashApply { id: staged.id.clone(), sha: staged.sha.clone().unwrap() };
    let preview = prepare_operation(&f.local, &apply, &[]).unwrap();
    assert!(
        preview.lines.iter().any(|line| line.contains("Có thể xung đột")) && preview.lines.iter().any(|line| line.trim() == "base.txt"),
        "{:?}",
        preview.lines
    );
    // A branch from the "paths" stash: checked out at its base, stash applied and dropped.
    let first = stash.items[0].clone();
    let branch = GitOperation::StashBranch { id: first.id.clone(), sha: first.sha.clone().unwrap(), name: "from-stash".into() };
    assert!(
        prepare_operation(&f.local, &GitOperation::StashBranch { id: first.id.clone(), sha: first.sha.clone().unwrap(), name: "dev".into() }, &[]).is_err(),
        "existing branch"
    );
    execute_operation(&prepare_operation(&f.local, &branch, &[]).unwrap(), &[]).unwrap();
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "from-stash");
    assert_eq!(
        fs::read_to_string(f.local.join("other.txt")).unwrap(),
        "other
"
    );
    assert_eq!(inspect(&f.local, InspectKind::Stash).unwrap().items.len(), 2);
}

#[test]
fn stash_round_trip_and_squash_rewrite_locally() {
    let f = fixture();
    fs::write(f.local.join("base.txt"), "stashed\n").unwrap();
    fs::write(f.local.join("new.txt"), "untracked\n").unwrap();
    let plan = prepare_operation(&f.local, &GitOperation::StashSave { message: "work".into(), mode: Default::default() }, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    assert!(run(&f.local, &["status", "--porcelain"]).is_empty());
    let stash = inspect(&f.local, InspectKind::Stash).unwrap();
    let item = &stash.items[0];
    let pop = GitOperation::StashPop { id: item.id.clone(), sha: item.sha.clone().unwrap() };
    execute_operation(&prepare_operation(&f.local, &pop, &[]).unwrap(), &[]).unwrap();
    assert_eq!(fs::read_to_string(f.local.join("new.txt")).unwrap(), "untracked\n");
    run(&f.local, &["checkout", "--", "base.txt"]);
    fs::remove_file(f.local.join("new.txt")).unwrap();
    // Squash the newest commit into the one before it with the confirmed todo.
    commit(&f.local, "s.txt", "1\n");
    let last = commit(&f.local, "s.txt", "2\n");
    let before = run(&f.local, &["rev-list", "--count", "HEAD"]);
    let plan = prepare_operation(&f.local, &GitOperation::Fixup { sha: last }, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    let after = run(&f.local, &["rev-list", "--count", "HEAD"]);
    assert_eq!(after.parse::<u32>().unwrap() + 1, before.parse::<u32>().unwrap());
    assert_eq!(fs::read_to_string(f.local.join("s.txt")).unwrap(), "2\n");
    assert!(run(&f.local, &["status", "--porcelain"]).is_empty());
}

#[test]
fn a_conflicting_cherry_pick_can_be_aborted() {
    let f = fixture();
    run(&f.local, &["switch", "-q", "-c", "other"]);
    let picked = commit(&f.local, "base.txt", "other\n");
    run(&f.local, &["switch", "-q", "dev"]);
    commit(&f.local, "base.txt", "dev\n");
    let plan = prepare_operation(&f.local, &GitOperation::CherryPick { sha: picked }, &[]).unwrap();
    assert!(execute_operation(&plan, &[]).is_err());
    let conflicts = inspect(&f.local, InspectKind::Conflicts).unwrap();
    assert_eq!(conflicts.items.len(), 1);
    assert!(prepare_operation(&f.local, &GitOperation::Continue, &[]).is_err(), "conflicts must be resolved first");
    execute_operation(&prepare_operation(&f.local, &GitOperation::Abort, &[]).unwrap(), &[]).unwrap();
    assert_eq!(fs::read_to_string(f.local.join("base.txt")).unwrap(), "dev\n");
}

#[test]
fn graph_commit_and_comparison_read_without_changing_head() {
    let f = fixture();
    run(&f.local, &["switch", "-q", "-c", "topic"]);
    fs::write(f.local.join("base.txt"), "base\nmore\n").unwrap();
    run(&f.local, &["mv", "base.txt", "renamed.txt"]);
    run(&f.local, &["commit", "-qam", "Rename and extend\n\nBody line"]);
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    run(&f.local, &["switch", "-q", "dev"]);
    run(&f.local, &["tag", "-a", "-m", "annotated", "v1", &head]);
    let graph = read_graph(&f.local, None, 200, None).unwrap();
    assert_eq!(graph.current_branch, "dev");
    assert!(graph.branches.iter().any(|b| b.name == "topic" && b.kind == BranchKind::Local));
    assert!(graph.branches.iter().any(|b| b.name == "origin/dev" && b.kind == BranchKind::Remote && b.remote.as_deref() == Some("origin")));
    assert_eq!(graph.commits[0].sha, head);
    assert_eq!(graph.tags[0].name, "v1");
    assert!(read_graph(&f.local, Some("refs/heads/missing"), 200, None).is_err());
    let data = read_commit(&f.local, &head).unwrap();
    assert_eq!(data.body.trim(), "Rename and extend\n\nBody line");
    let renamed = data.files.iter().position(|file| file.old_path.as_deref() == Some("base.txt")).unwrap();
    let diff = read_file_diff(&f.local, &head, renamed, false).unwrap();
    assert!(diff.lines.iter().any(|line| line.kind == DiffKind::Add && line.text == "more"));
    assert!(read_commit(&f.local, "HEAD").is_err(), "only full SHAs");
    let comparison = compare_refs(&f.local, "dev", "topic").unwrap();
    assert_eq!(comparison.data.files.len(), 1);
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "dev");
}

#[test]
fn a_diverged_pull_is_reported_and_merges_or_rebases_only_through_an_operation() {
    let f = fixture();
    let upstream = commit(&f.seed, "seed.txt", "seed\n");
    run(&f.seed, &["push", "-q", "origin", "dev"]);
    let local = commit(&f.local, "local.txt", "local\n");
    let request = BranchTransfer { kind: TransferKind::Pull, branch: BranchSelection { name: "dev".into(), sha: local.clone() }, remote: None };
    let plan = prepare_branch_transfer(&f.local, &request, &[], true).unwrap();
    assert_eq!((plan.ahead, plan.behind, plan.diverged(), plan.up_to_date()), (1, 1, true, false));
    assert_eq!(plan.remote_sha, upstream);
    assert!(execute_branch_transfer(&plan, &[]).is_err(), "a diverged pull never runs");
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), local);
    // Merge keeps both sides under one merge commit; the preview lists what comes in.
    let merge = GitOperation::Merge { sha: upstream.clone(), from: "origin/dev".into() };
    let preview = prepare_operation(&f.local, &merge, &[]).unwrap();
    assert!(preview.lines.iter().any(|line| line.contains("origin/dev")));
    execute_operation(&preview, &[]).unwrap();
    assert_eq!(run(&f.local, &["rev-list", "--parents", "-n", "1", "HEAD"]).split(' ').count(), 3);
    assert_eq!(run(&f.local, &["log", "-1", "--format=%s"]), "Merge origin/dev into dev");
    // Now only ahead: the pull plan has nothing to bring in.
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    let request = BranchTransfer { kind: TransferKind::Pull, branch: BranchSelection { name: "dev".into(), sha: head }, remote: None };
    let plan = prepare_branch_transfer(&f.local, &request, &[], true).unwrap();
    assert_eq!((plan.ahead, plan.behind, plan.up_to_date()), (2, 0, true));
    // Merge is refused on a protected branch like every other write.
    assert!(prepare_operation(&f.local, &merge, &["dev".into()]).is_err());
}

#[test]
fn an_operation_merge_refuses_a_protected_or_mislabelled_source() {
    let f = fixture();
    // main, release and topic each carry a commit that dev lacks, locally and on origin.
    run(&f.seed, &["switch", "-q", "-c", "main"]);
    let main = commit(&f.seed, "main.txt", "main\n");
    run(&f.seed, &["switch", "-q", "-c", "release", "dev"]);
    let release = commit(&f.seed, "release.txt", "release\n");
    run(&f.seed, &["switch", "-q", "-c", "topic", "dev"]);
    let topic = commit(&f.seed, "topic.txt", "topic\n");
    run(&f.seed, &["push", "-q", "origin", "main", "release", "topic"]);
    run(&f.local, &["fetch", "-q", "origin"]);
    run(&f.local, &["branch", "-q", "main", "origin/main"]);
    let dev = run(&f.local, &["rev-parse", "dev"]);
    let extra = vec!["release".to_string()];
    let refused = |sha: &str, from: &str| prepare_operation(&f.local, &GitOperation::Merge { sha: sha.into(), from: from.into() }, &extra).is_err();
    // Protected sources, local or remote-tracking, built-in or added in Settings.
    assert!(refused(&main, "main"));
    assert!(refused(&main, "origin/main"));
    assert!(refused(&release, "origin/release"));
    // The label must name a real ref that points at the SHA.
    assert!(refused(&main, "origin/topic"), "a protected SHA under another name");
    assert!(refused(&main, "dev-of-main"), "a name that is no branch");
    assert!(refused(&topic, "nowhere/topic"), "a remote that does not exist");
    // execute_operation checks again right before the write, so a plan made earlier is refused too.
    let plan = prepare_operation(&f.local, &GitOperation::Merge { sha: topic.clone(), from: "origin/topic".into() }, &[]).unwrap();
    assert!(execute_operation(&plan, &["topic".into()]).is_err());
    assert_eq!(run(&f.local, &["rev-parse", "dev"]), dev, "nothing was merged");
    // A source that is not protected still merges.
    execute_operation(&plan, &extra).unwrap();
    assert_eq!(run(&f.local, &["log", "-1", "--format=%s"]), "Merge origin/topic into dev");
    assert_eq!(run(&f.local, &["rev-list", "--parents", "-n", "1", "HEAD"]).split(' ').count(), 3);
}

#[test]
fn the_graph_leaves_out_the_internal_commits_of_stashes() {
    let f = fixture();
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    fs::write(f.local.join("base.txt"), "changed\n").unwrap();
    fs::write(f.local.join("new.txt"), "new\n").unwrap();
    run(&f.local, &["stash", "push", "-q", "--include-untracked", "-m", "kept for later"]);
    let stash = run(&f.local, &["rev-parse", "refs/stash"]);
    let graph = read_graph(&f.local, None, 200, None).unwrap();
    assert_eq!(graph.commits[0].sha, head, "the stash commits are not drawn: {:?}", graph.commits.iter().map(|c| &c.subject).collect::<Vec<_>>());
    assert!(
        !graph.commits.iter().any(|c| c.sha == stash
            || c.subject.contains("kept for later")
            || c.subject.starts_with("index on")
            || c.subject.starts_with("untracked files on"))
    );
    // The stash itself is still there for the Stash page.
    assert_eq!(inspect(&f.local, InspectKind::Stash).unwrap().items.len(), 1);
}

fn apply(root: &std::path::Path, operation: GitOperation) {
    let plan = prepare_operation(root, &operation, &[]).unwrap_or_else(|error| panic!("{operation:?}: {error}"));
    execute_operation(&plan, &[]).unwrap_or_else(|error| panic!("{operation:?}: {error}"));
}

fn subjects(root: &std::path::Path) -> String {
    run(root, &["log", "--format=%s", "origin/dev..HEAD"])
}

#[test]
fn checkout_switches_branches_and_tracks_a_fetched_remote_branch() {
    let f = fixture();
    run(&f.seed, &["switch", "-q", "-c", "feature"]);
    commit(&f.seed, "feature.txt", "f\n");
    run(&f.seed, &["push", "-q", "origin", "feature"]);
    run(&f.local, &["fetch", "-q", "origin"]);
    // A remote-tracking branch makes a local branch that tracks it.
    let plan = prepare_operation(&f.local, &GitOperation::Checkout { branch: "origin/feature".into() }, &[]).unwrap();
    assert!(plan.lines.iter().any(|line| line.contains("origin/feature")), "{:?}", plan.lines);
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "feature");
    assert_eq!(run(&f.local, &["rev-parse", "--abbrev-ref", "feature@{upstream}"]), "origin/feature");
    // Back to a protected branch is allowed (it only reads there); writing from it is not.
    apply(&f.local, GitOperation::Checkout { branch: "dev".into() });
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "dev");
    let protected = vec!["dev".to_string()];
    let plan = prepare_operation(&f.local, &GitOperation::Checkout { branch: "feature".into() }, &protected).unwrap();
    execute_operation(&plan, &protected).unwrap();
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "feature");
    assert!(prepare_operation(&f.local, &GitOperation::Checkout { branch: "feature".into() }, &[]).is_err(), "already there");
    // Git refuses a switch that would overwrite uncommitted work; nothing is lost.
    fs::write(f.local.join("feature.txt"), "edited\n").unwrap();
    let plan = prepare_operation(&f.local, &GitOperation::Checkout { branch: "dev".into() }, &[]).unwrap();
    assert!(execute_operation(&plan, &[]).is_err());
    assert_eq!(fs::read_to_string(f.local.join("feature.txt")).unwrap(), "edited\n");
    run(&f.local, &["checkout", "--", "feature.txt"]);
    // Work that fits goes along, and the remote name finds the existing local branch.
    fs::write(f.local.join("base.txt"), "carried\n").unwrap();
    apply(&f.local, GitOperation::Checkout { branch: "dev".into() });
    apply(&f.local, GitOperation::Checkout { branch: "origin/feature".into() });
    assert_eq!(run(&f.local, &["branch", "--show-current"]), "feature");
    assert_eq!(fs::read_to_string(f.local.join("base.txt")).unwrap(), "carried\n");
    run(&f.local, &["checkout", "--", "base.txt"]);
    apply(&f.local, GitOperation::Checkout { branch: "dev".into() });
    assert!(prepare_operation(&f.local, &GitOperation::Checkout { branch: "nope".into() }, &[]).is_err());
    assert!(prepare_operation(&f.local, &GitOperation::Checkout { branch: "--orphan".into() }, &[]).is_err());
}

#[test]
fn reword_drop_and_move_rewrite_only_local_history() {
    let f = fixture();
    commit(&f.local, "a.txt", "a\n");
    let b = commit(&f.local, "b.txt", "b\n");
    let c = commit(&f.local, "c.txt", "c\n");
    assert_eq!(subjects(&f.local), "update c.txt\nupdate b.txt\nupdate a.txt");
    // Reword an older commit: contents stay, the message changes.
    apply(&f.local, GitOperation::Reword { sha: b, message: "B, reworded".into(), keep_body: false });
    assert_eq!(subjects(&f.local), "update c.txt\nB, reworded\nupdate a.txt");
    // Only the subject: the body stays.
    run(&f.local, &["commit", "-q", "--allow-empty", "-m", "subject", "-m", "body line"]);
    let with_body = run(&f.local, &["rev-parse", "HEAD"]);
    apply(&f.local, GitOperation::Reword { sha: with_body, message: "new subject".into(), keep_body: true });
    assert_eq!(run(&f.local, &["log", "-1", "--format=%B"]), "new subject\n\nbody line");
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    apply(&f.local, GitOperation::Drop { sha: head });
    // Reword HEAD keeps uncommitted work out of the commit.
    fs::write(f.local.join("base.txt"), "dirty\n").unwrap();
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    apply(&f.local, GitOperation::Reword { sha: head, message: "C, reworded".into(), keep_body: true });
    assert_eq!(subjects(&f.local), "C, reworded\nB, reworded\nupdate a.txt");
    assert_eq!(run(&f.local, &["status", "--porcelain"]), " M base.txt", "the edit stays uncommitted");
    run(&f.local, &["checkout", "--", "base.txt"]);
    // Move the middle commit up, then down again.
    let middle = run(&f.local, &["rev-parse", "HEAD~1"]);
    apply(&f.local, GitOperation::MoveUp { sha: middle });
    assert_eq!(subjects(&f.local), "B, reworded\nC, reworded\nupdate a.txt");
    let top = run(&f.local, &["rev-parse", "HEAD"]);
    apply(&f.local, GitOperation::MoveDown { sha: top.clone() });
    assert_eq!(subjects(&f.local), "C, reworded\nB, reworded\nupdate a.txt");
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    assert!(prepare_operation(&f.local, &GitOperation::MoveUp { sha: head }, &[]).is_err(), "nothing newer to swap with");
    // Drop the middle commit; its file goes, the others stay.
    let middle = run(&f.local, &["rev-parse", "HEAD~1"]);
    apply(&f.local, GitOperation::Drop { sha: middle });
    assert_eq!(subjects(&f.local), "C, reworded\nupdate a.txt");
    assert!(!f.local.join("b.txt").exists());
    assert!(f.local.join("c.txt").exists());
    // Pushed commits are not rewritten; a dirty tree is refused for a rebase.
    run(&f.local, &["push", "-q", "origin", "dev"]);
    let pushed = run(&f.local, &["rev-parse", "HEAD~1"]);
    let error = prepare_operation(&f.local, &GitOperation::Drop { sha: pushed.clone() }, &[]).unwrap_err().to_string();
    assert!(error.contains("upstream"), "{error}");
    assert!(prepare_operation(&f.local, &GitOperation::Reword { sha: pushed, message: "x".into(), keep_body: false }, &[]).is_err());
    let _ = c;
}

#[test]
fn reset_keeps_the_changes_of_the_removed_commits() {
    let f = fixture();
    let base = run(&f.local, &["rev-parse", "HEAD"]);
    commit(&f.local, "a.txt", "a\n");
    commit(&f.local, "b.txt", "b\n");
    let plan = prepare_operation(&f.local, &GitOperation::Reset { sha: base.clone(), mode: Default::default() }, &[]).unwrap();
    assert!(plan.lines.iter().any(|line| line.contains("update a.txt")), "{:?}", plan.lines);
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["rev-parse", "HEAD"]), base);
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "A  a.txt\nA  b.txt");
    run(&f.local, &["commit", "-qm", "both"]);
    apply(&f.local, GitOperation::Reset { sha: base.clone(), mode: kapygit_core::git::operations::ResetMode::Mixed });
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "?? a.txt\n?? b.txt");
    let head = run(&f.local, &["rev-parse", "HEAD"]);
    assert!(prepare_operation(&f.local, &GitOperation::Reset { sha: head, mode: Default::default() }, &[]).is_err(), "HEAD itself");
    // Commits already on the upstream are not taken back.
    run(&f.seed, &["pull", "-q"]);
    let seed_head = commit(&f.seed, "s.txt", "s\n");
    run(&f.seed, &["push", "-q", "origin", "dev"]);
    run(&f.local, &["pull", "-q", "--ff-only"]);
    assert_eq!(run(&f.local, &["rev-parse", "HEAD"]), seed_head);
    let error = prepare_operation(&f.local, &GitOperation::Reset { sha: base, mode: Default::default() }, &[]).unwrap_err().to_string();
    assert!(error.contains("upstream"), "{error}");
}

#[test]
fn discard_puts_changes_in_a_stash_and_ignore_appends_an_exact_pattern() {
    let f = fixture();
    fs::write(f.local.join("base.txt"), "changed\n").unwrap();
    fs::write(f.local.join("new [1].txt"), "new\n").unwrap();
    fs::write(f.local.join("keep.txt"), "keep\n").unwrap();
    let discard = GitOperation::Discard { paths: vec!["base.txt".into(), "new [1].txt".into()] };
    let plan = prepare_operation(&f.local, &discard, &[]).unwrap();
    assert!(plan.lines.iter().any(|line| line.contains("stash")), "{:?}", plan.lines);
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(fs::read_to_string(f.local.join("base.txt")).unwrap(), "base\n");
    assert!(!f.local.join("new [1].txt").exists());
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "?? keep.txt");
    let stash = inspect(&f.local, InspectKind::Stash).unwrap();
    assert_eq!(stash.items.len(), 1, "the discarded changes can be got back");
    // Ignore: .gitignore gets an anchored, escaped pattern; info/exclude stays local.
    let plan = prepare_operation(&f.local, &GitOperation::Ignore { path: "keep.txt".into(), local: true }, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "");
    assert!(fs::read_to_string(f.local.join(".git/info/exclude")).unwrap().ends_with("/keep.txt\n"));
    // `[1]` is a glob class that would also match `a1b.log`; the name is valid on Windows too.
    fs::write(f.local.join("a[1]b.log"), "x\n").unwrap();
    fs::write(f.local.join("a1b.log"), "x\n").unwrap();
    apply(&f.local, GitOperation::Ignore { path: "a[1]b.log".into(), local: false });
    assert_eq!(fs::read_to_string(f.local.join(".gitignore")).unwrap(), "/a\\[1]b.log\n");
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "?? .gitignore\n?? a1b.log", "only the exact file is ignored");
    assert!(prepare_operation(&f.local, &GitOperation::Ignore { path: "base.txt".into(), local: false }, &[]).is_err(), "tracked files stay");
}

#[test]
fn a_conflict_resolves_with_one_side_and_a_stash_can_be_renamed() {
    let f = fixture();
    run(&f.local, &["switch", "-q", "-c", "other"]);
    let picked = commit(&f.local, "base.txt", "other\n");
    run(&f.local, &["switch", "-q", "dev"]);
    commit(&f.local, "base.txt", "dev\n");
    let plan = prepare_operation(&f.local, &GitOperation::CherryPick { sha: picked }, &[]).unwrap();
    assert!(execute_operation(&plan, &[]).is_err());
    use kapygit_core::git::operations::ConflictSide;
    apply(&f.local, GitOperation::Resolve { path: "base.txt".into(), side: ConflictSide::Theirs });
    assert_eq!(fs::read_to_string(f.local.join("base.txt")).unwrap(), "other\n");
    assert!(inspect(&f.local, InspectKind::Conflicts).unwrap().items.is_empty());
    assert!(prepare_operation(&f.local, &GitOperation::Resolve { path: "base.txt".into(), side: ConflictSide::Ours }, &[]).is_err());
    apply(&f.local, GitOperation::Continue);
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "");
    // Rename the older of two stashes: it moves to the top and keeps its content.
    fs::write(f.local.join("base.txt"), "first\n").unwrap();
    run(&f.local, &["stash", "push", "-q", "-m", "first"]);
    fs::write(f.local.join("base.txt"), "second\n").unwrap();
    run(&f.local, &["stash", "push", "-q", "-m", "second"]);
    let stash = inspect(&f.local, InspectKind::Stash).unwrap();
    let older = stash.items.iter().find(|item| item.id == "stash@{1}").unwrap();
    let sha = older.sha.clone().unwrap();
    apply(&f.local, GitOperation::StashRename { id: older.id.clone(), sha: sha.clone(), message: "renamed".into() });
    assert_eq!(run(&f.local, &["stash", "list", "--format=%gs"]), "renamed\nOn dev: second");
    assert_eq!(run(&f.local, &["rev-parse", "stash@{0}"]), sha);
}

#[test]
fn set_upstream_changes_only_the_tracking_configuration() {
    let f = fixture();
    run(&f.local, &["switch", "-q", "-c", "topic"]);
    apply(&f.local, GitOperation::SetUpstream { branch: "topic".into(), upstream: "origin/dev".into() });
    assert_eq!(run(&f.local, &["rev-parse", "--abbrev-ref", "topic@{upstream}"]), "origin/dev");
    apply(&f.local, GitOperation::SetUpstream { branch: "topic".into(), upstream: String::new() });
    assert!(kapygit_core::git::git(&f.local, &["rev-parse", "--abbrev-ref", "topic@{upstream}"]).is_err());
    assert!(prepare_operation(&f.local, &GitOperation::SetUpstream { branch: "topic".into(), upstream: "origin/none".into() }, &[]).is_err());
    let protected = vec!["dev".to_string()];
    assert!(prepare_operation(&f.local, &GitOperation::SetUpstream { branch: "dev".into(), upstream: String::new() }, &protected).is_err());
}

#[test]
fn squash_and_fixup_refuse_commits_already_on_upstream() {
    let f = fixture();
    commit(&f.local, "a.txt", "a\n");
    let pushed = commit(&f.local, "b.txt", "b\n");
    run(&f.local, &["push", "-q", "origin", "dev"]);
    for op in [GitOperation::Squash { sha: pushed.clone() }, GitOperation::Fixup { sha: pushed.clone() }] {
        let error = prepare_operation(&f.local, &op, &[]).unwrap_err().to_string();
        assert!(error.contains("upstream"), "{error}");
    }
    // Two new local commits above upstream can still be fixed up cleanly.
    commit(&f.local, "c.txt", "c\n");
    let local_top = commit(&f.local, "d.txt", "d\n");
    let plan = prepare_operation(&f.local, &GitOperation::Fixup { sha: local_top }, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["log", "-1", "--format=%s"]), "update c.txt");
    assert!(f.local.join("d.txt").exists());
}

#[test]
fn merge_operation_refuses_symbolic_remote_head_pointing_to_protected_branch() {
    let f = fixture();
    // Publish a protected `main` branch on origin and point origin/HEAD to it.
    run(&f.seed, &["switch", "-q", "-c", "main"]);
    commit(&f.seed, "main-only.txt", "main\n");
    run(&f.seed, &["push", "-q", "origin", "main"]);
    run(&f.local, &["fetch", "-q", "origin"]);
    run(&f.local, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]);
    let sha = run(&f.local, &["rev-parse", "origin/main"]);
    let error = prepare_operation(&f.local, &GitOperation::Merge { from: "origin/HEAD".into(), sha }, &[]).unwrap_err().to_string();
    assert!(!error.is_empty(), "symbolic ref origin/HEAD must be refused");
}

#[test]
fn commit_push_refuses_stale_remote_sha_and_mismatched_operation() {
    use kapygit_core::git::commit_push::{execute_commit_push, prepare_commit_push};
    let f = fixture();
    fs::write(f.local.join("feat.txt"), "one\n").unwrap();
    let plan = prepare_commit_push(&f.local, "add feat", true, &[]).unwrap();
    // Tampering the planned operation or transfer kind is refused before committing.
    let mut bad_commit = plan.clone();
    bad_commit.commit.operation = GitOperation::Commit { message: "add feat".into(), all: true, amend: true };
    assert!(execute_commit_push(&bad_commit, &[]).is_err());
    let mut bad_push = plan.clone();
    bad_push.push.request.kind = TransferKind::Pull;
    assert!(execute_commit_push(&bad_push, &[]).is_err());
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "?? feat.txt", "rejected plan must not have committed");

    // Advancing origin/dev after planning causes remote_sha mismatch after the local commit.
    run(&f.seed, &["pull", "-q"]);
    commit(&f.seed, "remote.txt", "from seed\n");
    run(&f.seed, &["push", "-q", "origin", "dev"]);
    run(&f.local, &["fetch", "-q", "origin"]);
    let error = execute_commit_push(&plan, &[]).unwrap_err().to_string();
    assert!(error.contains("P ở Branch hoặc Workspace"), "hint should name P, got: {error}");
    assert_eq!(run(&f.local, &["log", "-1", "--format=%s"]), "add feat", "local commit is preserved");
}

#[test]
fn unstage_and_path_stash_preserve_staged_renames() {
    use kapygit_core::git::operations::StashMode;
    let f = fixture();
    // Staged rename: unstaging the new path must unstage both old and new entries.
    run(&f.local, &["mv", "base.txt", "renamed.txt"]);
    let plan = prepare_operation(&f.local, &GitOperation::Unstage { paths: vec!["renamed.txt".into()] }, &[]).unwrap();
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["diff", "--cached", "--name-only"]), "", "index must have no leftover half-rename");

    // Re-stage the rename and stash only that path: both sides of the rename are stashed together.
    run(&f.local, &["add", "-A"]);
    let plan = prepare_operation(&f.local, &GitOperation::StashSave { message: "keep rename".into(), mode: StashMode::Paths(vec!["renamed.txt".into()]) }, &[])
        .unwrap();
    execute_operation(&plan, &[]).unwrap();
    assert_eq!(run(&f.local, &["status", "--porcelain"]), "", "working tree and index must be clean after stashing rename");
    assert!(f.local.join("base.txt").exists() && !f.local.join("renamed.txt").exists());
}

#[test]
fn prepare_operation_rejects_mismatched_workflow_continuations() {
    let f = fixture();
    run(&f.local, &["switch", "-q", "-c", "other"]);
    commit(&f.local, "base.txt", "other\n");
    run(&f.local, &["switch", "-q", "dev"]);
    commit(&f.local, "base.txt", "dev\n");
    // Trigger a merge conflict so MERGE_HEAD is active.
    assert!(kapygit_core::git::git(&f.local, &["merge", "other"]).is_err());
    for wrong in [GitOperation::Skip, GitOperation::BisectGood, GitOperation::BisectBad, GitOperation::BisectSkip, GitOperation::BisectReset] {
        assert!(prepare_operation(&f.local, &wrong, &[]).is_err(), "{wrong:?} must be refused during MERGE_HEAD");
    }
    assert!(prepare_operation(&f.local, &GitOperation::Abort, &[]).is_ok(), "Abort remains allowed during MERGE_HEAD");
}
