//! A job's metrics count every Git command it ran, including those on the threads a read starts
//! in parallel, and nothing that another job ran at the same time. This file holds one test, so
//! the process-wide counter sees only the commands it runs.

mod common;

use common::{commit, fixture};
use kapygit_core::git::graph::read_graph;
use kapygit_core::git::runner::{metrics, take_thread_metrics};
use std::path::Path;

/// The commands one thread ran for a graph read, as (count, failed).
fn counted_graph_read(root: &Path) -> (u64, u64) {
    take_thread_metrics();
    read_graph(root, None, 50, None).unwrap();
    let (count, failed, _) = take_thread_metrics();
    (count, failed)
}

#[test]
fn a_read_counts_the_commands_of_its_helper_threads_and_not_those_of_other_jobs() {
    let f = fixture();
    commit(&f.local, "second.txt", "two\n");

    let before = metrics().0;
    let alone = std::thread::spawn({
        let root = f.local.clone();
        move || counted_graph_read(&root)
    })
    .join()
    .unwrap();
    let ran = metrics().0 - before;
    assert!(alone.0 > 1, "a graph read runs several commands in parallel, counted {}", alone.0);
    assert_eq!(alone.0, ran, "every command the read ran is counted for it");
    assert_eq!(alone.1, 0);

    // Two jobs at once: each counts its own commands, none of the other's.
    let before = metrics().0;
    let (first, second) = std::thread::scope(|scope| {
        let first = scope.spawn(|| counted_graph_read(&f.local));
        let second = scope.spawn(|| counted_graph_read(&f.local));
        (first.join().unwrap(), second.join().unwrap())
    });
    // When both read the same work tree at once, one may wait for the other's `git status`
    // instead of starting its own (see `read_working_state`); that command counts for the job
    // that ran it only.
    for job in [first, second] {
        assert!(job.0 == alone.0 || job.0 + 1 == alone.0, "a job counted {} commands, alone {}", job.0, alone.0);
        assert_eq!(job.1, 0);
    }
    assert_eq!(metrics().0 - before, first.0 + second.0);
}
