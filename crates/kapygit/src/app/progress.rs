//! The operation under way: what it is, how far it is and how it stops. `flows::run_operation`
//! starts one; frames read it for the status line, the open dialog and the repository rows.

use super::*;
use kapygit_core::cancel::CancelToken;
use kapygit_tui::views::progress::{Loading, Progress, Stop};

/// What `flows::run_operation` is asked to run.
pub struct Operation {
    pub label: String,
    /// The repositories it goes through, for the count, the bar and the row of each one.
    pub roots: Vec<String>,
    /// The kind of job that finishes one repository.
    pub step: &'static str,
    /// Said on the status line when it ends well and nothing else reports the result.
    pub success: Option<String>,
}

impl Operation {
    pub fn new(label: impl Into<String>) -> Operation {
        Operation { label: label.into(), roots: Vec::new(), step: "", success: None }
    }
    pub fn over(mut self, roots: &[String], step: &'static str) -> Operation {
        self.roots = roots.to_vec();
        self.step = step;
        self
    }
    pub fn success(mut self, text: impl Into<String>) -> Operation {
        self.success = Some(text.into());
        self
    }
}

/// The operation while it runs.
pub struct Running {
    pub since: Loading,
    pub roots: Vec<String>,
    pub step: &'static str,
    /// Finished repositories, and whether each ended well.
    pub finished: HashMap<String, bool>,
    /// Repositories a job over several of them has reported on.
    pub started: HashSet<String>,
    pub token: CancelToken,
    /// Jobs under way that stop when asked; Esc is offered while there is one.
    pub stoppable: usize,
    pub stopping: bool,
}

impl Running {
    pub fn new(operation: &Operation) -> Running {
        Running {
            since: Loading::start(),
            roots: operation.roots.clone(),
            step: operation.step,
            finished: HashMap::new(),
            started: HashSet::new(),
            token: CancelToken::default(),
            stoppable: 0,
            stopping: false,
        }
    }
    pub fn failed(&self) -> usize {
        self.finished.values().filter(|ok| !**ok).count()
    }
}

/// Where the operation stands in one repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoWork {
    Waiting,
    Running,
    Done,
    Failed,
}

/// What a running job does, for the row of its repository.
pub fn step_name(step: &str) -> String {
    match step {
        "fetch" => t!("đang fetch"),
        "sync" | "prepare" => t!("đang đồng bộ"),
        "pullAll" => t!("đang pull"),
        "merge" => t!("đang merge"),
        _ => t!("đang đọc"),
    }
}

impl App {
    /// The running operation as every indicator draws it; `None` when idle or for the first
    /// moment, so that a quick one shows only its result.
    pub fn progress(&self) -> Option<Progress> {
        let s = self.s.borrow();
        if s.busy.is_empty() && !s.shutting_down {
            // Reading what a page shows leaves the keys free: only its name, and no way to stop.
            // What was opened last is what the user waits for.
            let reading = s.reading.iter().rev().find(|(_, _, since)| since.shows())?;
            let (done, total) = s.first_reads.filter(|_| s.reading.len() == 1).unwrap_or_default();
            return Some(Progress { label: reading.1.clone(), seconds: reading.2.seconds(), done: done.min(total), total, ..Progress::default() });
        }
        let quitting = if s.quit_pending && !s.shutting_down { t!("sẽ thoát sau tác vụ") } else { String::new() };
        let ignored = if s.ignored_key.is_empty() { String::new() } else { t!("đang bận, chưa nhận phím {0}", s.ignored_key) };
        let note = [quitting, ignored].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" · ");
        let label = if s.busy.is_empty() { t!("Đang thoát, chờ worker dừng và lưu log") } else { s.busy.clone() };
        let Some(running) = &s.running else { return Some(Progress { label, note, ..Progress::default() }) };
        if !running.since.shows() && note.is_empty() {
            return None;
        }
        let detail = if running.roots.len() > 1 {
            let names: Vec<String> = running
                .roots
                .iter()
                .filter(|root| self.repo_work_of(running, root) == RepoWork::Running)
                .map(|root| safe(&kapygit_core::config::repo_name(&s.config, root)))
                .collect();
            names.join(", ")
        } else {
            String::new()
        };
        Some(Progress {
            label,
            done: running.finished.len(),
            failed: running.failed(),
            total: running.roots.len(),
            detail,
            seconds: running.since.seconds(),
            stop: if running.stopping {
                Stop::Asked
            } else if running.stoppable > 0 {
                Stop::Offered
            } else {
                Stop::No
            },
            note,
        })
    }

    fn repo_work_of(&self, running: &Running, root: &str) -> RepoWork {
        match running.finished.get(root) {
            Some(true) => return RepoWork::Done,
            Some(false) => return RepoWork::Failed,
            None => {}
        }
        let active =
            running.started.contains(root) || self.pool.running().iter().any(|(kind, roots)| *kind == running.step && roots.len() == 1 && roots[0] == *root);
        if active { RepoWork::Running } else { RepoWork::Waiting }
    }

    /// What the running operation does in `root`, once it shows.
    pub fn repo_work(&self, root: &str) -> Option<(RepoWork, &'static str)> {
        let s = self.s.borrow();
        let running = s.running.as_ref().filter(|running| running.since.shows() && running.roots.iter().any(|item| item == root))?;
        Some((self.repo_work_of(running, root), running.step))
    }

    /// Marks `root` finished for the running operation.
    pub fn repo_finished(&self, root: &str, ok: bool) {
        if let Some(running) = self.s.borrow_mut().running.as_mut().filter(|running| running.roots.iter().any(|item| item == root)) {
            running.finished.insert(root.to_string(), ok);
        }
    }

    /// A job over several repositories said something about `root`.
    pub fn repo_started(&self, root: &str) {
        if let Some(running) = self.s.borrow_mut().running.as_mut().filter(|running| running.step == "merge") {
            running.started.insert(root.to_string());
        }
    }

    /// Esc while an operation runs: it ends at its next safe point. False when it cannot stop now.
    pub fn stop_operation(&self) -> bool {
        let mut s = self.s.borrow_mut();
        let Some(running) = s.running.as_mut().filter(|running| running.stoppable > 0) else { return false };
        running.token.cancel();
        running.stopping = true;
        s.ignored_key.clear();
        drop(s);
        self.render();
        true
    }
}
