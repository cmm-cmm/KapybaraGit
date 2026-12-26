//! Worker threads for Git jobs. Jobs on the same repository (or on linked worktrees sharing one
//! Git directory) run one at a time in submission order; independent repos run in parallel;
//! a higher priority lets a job pass others that do not share its repos. Identical reads within
//! one change epoch share a single run.

use crate::cancel::{self, CancelToken};
use crate::error::Error;
use crate::git::runner::take_thread_metrics;
use crate::journal::LogContext;
use crate::t;
use crate::time::now_millis;
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

pub type Output = Arc<dyn Any + Send + Sync>;
pub type JobResult = Result<Output, String>;

/// What a running job can report: progress lines and repo metadata changes.
pub struct JobContext {
    events: Arc<dyn Fn(PoolEvent) + Send + Sync>,
    job: String,
}
impl JobContext {
    pub fn log(&self, message: &str, context: LogContext) {
        (self.events)(PoolEvent::Log { job: self.job.clone(), message: message.to_string(), context });
    }
    pub fn metadata(&self, repo: &str, patch: serde_json::Value) {
        (self.events)(PoolEvent::Metadata { repo: repo.to_string(), patch });
    }
}

pub type Work = Box<dyn FnOnce(&JobContext) -> crate::Result<Output> + Send>;

/// One request to the pool.
pub struct Task {
    pub kind: &'static str,
    pub roots: Vec<String>,
    /// Reads never change repository state; identical reads share one run.
    pub read: bool,
    /// Identifies identical reads together with `kind` and `roots`, which the pool adds itself;
    /// ignored for writes.
    pub read_key: String,
    /// Writes that cannot change branch or working-tree status (Git identity) skip the epoch.
    pub changes_status: bool,
    /// Only talks to remotes (connection checks): takes no repository lock, and at most
    /// `workers - 1` such jobs run at once so one worker always stays free for local work.
    pub network: bool,
    /// Spends its time waiting for a remote but writes the repository (fetch, pull, push): it
    /// takes the repository lock and runs on a network thread, so slow remotes never hold the
    /// workers that read what the pages show.
    pub remote: bool,
    /// Set by jobs that stop at a safe point when asked ([`crate::cancel`]); whoever submits the
    /// job may put the token of a larger operation here.
    pub cancel: Option<CancelToken>,
    pub priority: i32,
    pub work: Work,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Success,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: String,
    pub kind: &'static str,
    pub roots: Vec<String>,
    pub status: JobStatus,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub worker: Option<usize>,
    pub message: String,
    pub commands: Option<u64>,
    pub git_ms: Option<f64>,
    pub failed_commands: Option<u64>,
    pub priority: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerState {
    Starting,
    Idle,
    Busy,
    Stopped,
    Failed,
}

#[derive(Clone, Debug)]
pub struct WorkerStatus {
    pub number: usize,
    pub thread_id: String,
    pub status: WorkerState,
    pub heartbeat: i64,
    pub job: Option<String>,
    pub completed: u64,
    pub retiring: bool,
}

pub enum PoolEvent {
    Log {
        job: String,
        message: String,
        context: LogContext,
    },
    Metadata {
        repo: String,
        patch: serde_json::Value,
    },
    Finished {
        id: String,
        result: JobResult,
    },
    /// Jobs or workers changed (for the Workers screen).
    Changed,
}

struct Pending {
    job_index_id: String,
    work: Option<Work>,
    roots: Vec<String>,
    priority: i32,
    network: bool,
    remote: bool,
    cancel: Option<CancelToken>,
}

/// What a thread receives: the job's id, its work and the token that stops it.
type Assignment = (String, Work, Option<CancelToken>);

/// Network threads are numbered from here, apart from the workers the user counts.
pub const NETWORK_THREADS: usize = 100;

/// Threads for jobs that wait for remotes. They cost next to nothing while they wait, so there are
/// twice as many as workers: 2 to 8, few enough for a server that limits connections per client.
fn network_threads(workers: usize) -> usize {
    workers * 2
}

struct Slot {
    status: WorkerStatus,
    sender: Sender<Assignment>,
    pending: Option<String>,
}

struct Inner {
    jobs: Vec<Job>,
    queue: Vec<Pending>,
    slots: Vec<Slot>,
    count: usize,
    closing: bool,
    reads: HashMap<String, String>,
    epochs: HashMap<String, u64>,
    changes: HashMap<String, u64>,
    repositories: HashMap<String, String>,
    /// Ids of running [`Task::network`] jobs.
    running_network: HashSet<String>,
    next_id: u64,
}

pub struct WorkerPool {
    inner: Arc<(Mutex<Inner>, Condvar)>,
    events: Arc<dyn Fn(PoolEvent) + Send + Sync>,
}

impl WorkerPool {
    pub fn new(size: usize, events: Arc<dyn Fn(PoolEvent) + Send + Sync>) -> crate::Result<WorkerPool> {
        validate_size(size)?;
        let inner = Inner {
            jobs: Vec::new(),
            queue: Vec::new(),
            slots: Vec::new(),
            count: size,
            closing: false,
            reads: HashMap::new(),
            epochs: HashMap::new(),
            changes: HashMap::new(),
            repositories: HashMap::new(),
            running_network: HashSet::new(),
            next_id: 0,
        };
        let pool = WorkerPool { inner: Arc::new((Mutex::new(inner), Condvar::new())), events };
        for number in numbers(size) {
            pool.start(number);
        }
        Ok(pool)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn size(&self) -> usize {
        self.lock().count
    }
    pub fn jobs(&self) -> Vec<Job> {
        self.lock().jobs.clone()
    }
    /// The workers the user counts, without the network threads.
    pub fn workers(&self) -> Vec<WorkerStatus> {
        self.lock().slots.iter().filter(|slot| slot.status.number < NETWORK_THREADS).map(|slot| slot.status.clone()).collect()
    }
    /// Kind and repositories of each running job.
    pub fn running(&self) -> Vec<(&'static str, Vec<String>)> {
        let inner = self.lock();
        inner.jobs.iter().filter(|job| job.status == JobStatus::Running).map(|job| (job.kind, job.roots.clone())).collect()
    }
    pub fn has_work(&self) -> bool {
        let inner = self.lock();
        !inner.queue.is_empty() || inner.slots.iter().any(|slot| slot.pending.is_some())
    }
    /// Increments when a job that may change a repository's status is submitted (shared across
    /// linked worktrees of the same repository).
    pub fn change_epoch(&self, root: &str) -> u64 {
        let inner = self.lock();
        let key = inner.repositories.get(root).map(String::as_str).unwrap_or(root);
        inner.changes.get(key).copied().unwrap_or(0)
    }
    /// Linked worktrees of one repository share refs: jobs on any of them queue behind each other
    /// and share read/change epochs.
    pub fn share_repository(&self, root: &str, common_dir: Option<&str>) {
        let mut inner = self.lock();
        match common_dir {
            Some(dir) => {
                inner.repositories.insert(root.to_string(), dir.to_string());
                if let Some(epoch) = inner.epochs.get(root).copied() {
                    let shared = inner.epochs.entry(dir.to_string()).or_default();
                    *shared = (*shared).max(epoch);
                }
                if let Some(change) = inner.changes.get(root).copied() {
                    let shared = inner.changes.entry(dir.to_string()).or_default();
                    *shared = (*shared).max(change);
                }
            }
            None => {
                inner.repositories.remove(root);
            }
        };
    }

    fn start(&self, number: usize) {
        let (sender, receiver) = channel::<Assignment>();
        let handle_inner = self.inner.clone();
        let events = self.events.clone();
        let handle = thread::Builder::new()
            .name(format!("kapygit-worker-{number}"))
            .spawn(move || worker_loop(number, receiver, handle_inner, events))
            .expect("worker thread");
        let thread_id = format!("{:?}", handle.thread().id()).trim_start_matches("ThreadId(").trim_end_matches(')').to_string();
        let status = WorkerStatus { number, thread_id, status: WorkerState::Idle, heartbeat: now_millis(), job: None, completed: 0, retiring: false };
        self.lock().slots.push(Slot { status, sender, pending: None });
    }

    pub fn resize(&self, size: usize) -> crate::Result<()> {
        validate_size(size)?;
        let missing: Vec<usize> = {
            let mut inner = self.lock();
            if inner.closing {
                return Err(Error::refused(t!("Worker đang đóng, không thể thay đổi số lượng.")));
            }
            inner.count = size;
            for slot in &mut inner.slots {
                slot.status.retiring = !numbers(size).any(|number| number == slot.status.number);
            }
            numbers(size).filter(|number| !inner.slots.iter().any(|slot| slot.status.number == *number)).collect()
        };
        for number in missing {
            self.start(number);
        }
        schedule(&self.inner, &self.events);
        (self.events)(PoolEvent::Changed);
        Ok(())
    }

    /// Queues `task` and returns its job id (an identical queued or running read returns the
    /// existing job's id).
    pub fn submit(&self, task: Task) -> crate::Result<String> {
        let id = {
            let mut inner = self.lock();
            if inner.closing {
                return Err(Error::refused(t!("Worker đang đóng, không nhận tác vụ mới.")));
            }
            if inner.slots.iter().all(|slot| matches!(slot.status.status, WorkerState::Failed | WorkerState::Stopped)) {
                return Err(Error::refused(t!("Không còn worker hoạt động. Mở lại TUI để khởi động worker mới.")));
            }
            let read = task.read && !task.roots.is_empty();
            let epochs: Vec<u64> = task
                .roots
                .iter()
                .map(|root| {
                    let key = inner.repositories.get(root).map(String::as_str).unwrap_or(root.as_str());
                    inner.epochs.get(key).copied().unwrap_or(0)
                })
                .collect();
            // The repositories are part of the key: two repositories at the same epoch with the
            // same payload are different reads (many constructors leave the root out of read_key).
            let read_key = if read { format!("{}\u{0}{:?}\u{0}{}\u{0}{:?}", task.kind, task.roots, task.read_key, epochs) } else { String::new() };
            if read {
                if let Some(existing) = inner.reads.get(&read_key).cloned() {
                    if let Some(queued) = inner.queue.iter_mut().find(|pending| pending.job_index_id == existing) {
                        queued.priority = queued.priority.max(task.priority);
                    }
                    if let Some(job) = inner.jobs.iter_mut().find(|job| job.id == existing) {
                        job.priority = job.priority.max(task.priority);
                    }
                    return Ok(existing);
                }
            } else {
                let mut touched = HashSet::new();
                for root in &task.roots {
                    let key = inner.repositories.get(root).cloned().unwrap_or_else(|| root.clone());
                    if touched.insert(key.clone()) {
                        *inner.epochs.entry(key.clone()).or_default() += 1;
                        if task.changes_status {
                            *inner.changes.entry(key).or_default() += 1;
                        }
                    }
                }
            }
            inner.next_id += 1;
            let id = format!("job-{}-{}", inner.next_id, crate::journal::random_uuid());
            inner.jobs.push(Job {
                id: id.clone(),
                kind: task.kind,
                roots: task.roots.clone(),
                status: JobStatus::Queued,
                created_at: now_millis(),
                started_at: None,
                ended_at: None,
                worker: None,
                message: t!("Đang chờ worker"),
                commands: None,
                git_ms: None,
                failed_commands: None,
                priority: task.priority,
            });
            // Trim finished history while keeping every active job.
            while inner.jobs.len() > 200 {
                match inner.jobs.iter().position(|job| matches!(job.status, JobStatus::Success | JobStatus::Failed)) {
                    Some(index) => {
                        inner.jobs.remove(index);
                    }
                    None => break,
                }
            }
            if read {
                inner.reads.insert(read_key, id.clone());
            }
            inner.queue.push(Pending {
                job_index_id: id.clone(),
                work: Some(task.work),
                roots: task.roots,
                priority: task.priority,
                network: task.network,
                remote: task.remote,
                cancel: task.cancel,
            });
            id
        };
        schedule(&self.inner, &self.events);
        (self.events)(PoolEvent::Changed);
        Ok(id)
    }

    /// Blocks until no job is queued or running.
    pub fn wait_idle(&self) {
        let (lock, condvar) = &*self.inner;
        let mut inner = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while !inner.queue.is_empty() || inner.slots.iter().any(|slot| slot.pending.is_some()) {
            inner = condvar.wait(inner).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// Stops accepting new jobs without blocking, so an async shutdown can drain in-flight work.
    pub fn begin_closing(&self) {
        self.lock().closing = true;
    }

    /// Stops accepting jobs, lets queued and running jobs finish, then stops the workers.
    pub fn close(&self) {
        self.lock().closing = true;
        self.wait_idle();
        let mut inner = self.lock();
        for slot in &mut inner.slots {
            slot.status.status = WorkerState::Stopped;
        }
        inner.slots.clear();
    }
}

/// The threads of a pool of `size` workers: the workers, then the network threads.
fn numbers(size: usize) -> impl Iterator<Item = usize> {
    (1..=size).chain((1..=network_threads(size)).map(|index| NETWORK_THREADS + index))
}

fn validate_size(size: usize) -> crate::Result<()> {
    if !(1..=4).contains(&size) {
        return Err(Error::refused(t!("Số worker phải là số nguyên từ 1 đến 4.")));
    }
    Ok(())
}

fn lock_keys(inner: &Inner, roots: &[String]) -> Vec<String> {
    roots.iter().map(|root| inner.repositories.get(root).cloned().unwrap_or_else(|| root.clone())).collect()
}

fn schedule(shared: &Arc<(Mutex<Inner>, Condvar)>, events: &Arc<dyn Fn(PoolEvent) + Send + Sync>) {
    let (lock, condvar) = &**shared;
    let mut inner = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Retire idle workers above the configured count.
    let count = inner.count;
    inner.slots.retain(|slot| slot.pending.is_some() || numbers(count).any(|number| number == slot.status.number));
    let mut occupied: HashSet<String> = HashSet::new();
    let mut network_running = 0;
    for slot in &inner.slots {
        if let Some(id) = &slot.pending {
            if inner.running_network.contains(id) {
                network_running += 1;
            } else if let Some(job) = inner.jobs.iter().find(|job| &job.id == id) {
                occupied.extend(lock_keys(&inner, &job.roots));
            }
        }
    }
    let network_limit = inner.count.saturating_sub(1).max(1);
    let mut assignments: Vec<(usize, Assignment)> = Vec::new();
    for slot_index in 0..inner.slots.len() {
        let slot = &inner.slots[slot_index];
        if slot.pending.is_some() || slot.status.retiring || slot.status.status != WorkerState::Idle {
            continue;
        }
        let waits_for_remotes = slot.status.number > NETWORK_THREADS;
        let mut best: Option<usize> = None;
        let mut earlier: HashSet<String> = HashSet::new();
        for (index, task) in inner.queue.iter().enumerate() {
            if task.network {
                // Remote checks change nothing locally: they need no lock and block no one.
                if waits_for_remotes && network_running < network_limit && best.map(|current| task.priority > inner.queue[current].priority).unwrap_or(true) {
                    best = Some(index);
                }
                continue;
            }
            let keys = lock_keys(&inner, &task.roots);
            let free = keys.iter().all(|key| !occupied.contains(key) && !earlier.contains(key));
            if free && task.remote == waits_for_remotes && best.map(|current| task.priority > inner.queue[current].priority).unwrap_or(true) {
                best = Some(index);
            }
            earlier.extend(keys);
        }
        let Some(index) = best else { continue };
        let mut task = inner.queue.remove(index);
        if task.network {
            network_running += 1;
            inner.running_network.insert(task.job_index_id.clone());
        } else {
            occupied.extend(lock_keys(&inner, &task.roots));
        }
        let id = task.job_index_id.clone();
        let number = inner.slots[slot_index].status.number;
        if let Some(job) = inner.jobs.iter_mut().find(|job| job.id == id) {
            job.status = JobStatus::Running;
            job.started_at = Some(now_millis());
            job.worker = Some(number);
            job.message = t!("Đang thực thi");
        }
        let slot = &mut inner.slots[slot_index];
        slot.pending = Some(id.clone());
        slot.status.status = WorkerState::Busy;
        slot.status.job = Some(id.clone());
        assignments.push((slot_index, (id, task.work.take().expect("work"), task.cancel)));
    }
    for (slot_index, assignment) in assignments {
        let _ = inner.slots[slot_index].sender.send(assignment);
    }
    if inner.queue.is_empty() && inner.slots.iter().all(|slot| slot.pending.is_none()) {
        condvar.notify_all();
    }
    drop(inner);
    let _ = events;
}

fn worker_loop(number: usize, receiver: Receiver<Assignment>, shared: Arc<(Mutex<Inner>, Condvar)>, events: Arc<dyn Fn(PoolEvent) + Send + Sync>) {
    loop {
        // A worker shows its heartbeat once a second; a network thread just waits.
        let received =
            if number > NETWORK_THREADS { receiver.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { receiver.recv_timeout(Duration::from_secs(1)) };
        let (id, work, token) = match received {
            Ok(task) => task,
            Err(RecvTimeoutError::Timeout) => {
                let mut inner = shared.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                match inner.slots.iter_mut().find(|slot| slot.status.number == number) {
                    Some(slot) => slot.status.heartbeat = now_millis(),
                    None => return,
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        take_thread_metrics();
        let context = JobContext { events: events.clone(), job: id.clone() };
        // One that was asked to stop while it waited in the queue never starts.
        let stopped = token.as_ref().is_some_and(CancelToken::is_cancelled);
        let outcome =
            if stopped { Ok(Err(Error::Cancelled)) } else { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cancel::with(token, || work(&context)))) };
        let cancelled = matches!(outcome, Ok(Err(Error::Cancelled)));
        let (commands, failed, git_ms) = take_thread_metrics();
        let result: JobResult = match outcome {
            Ok(Ok(output)) => Ok(output),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => Err(t!("Worker {0} thoát bất ngờ ({1}). Kiểm tra repo trước khi thử lại.", number, "panic")),
        };
        let mut log_failure = None;
        {
            let mut inner = shared.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.reads.retain(|_, job| job != &id);
            inner.running_network.remove(&id);
            if let Some(job) = inner.jobs.iter_mut().find(|job| job.id == id) {
                job.ended_at = Some(now_millis());
                job.status = if result.is_ok() { JobStatus::Success } else { JobStatus::Failed };
                job.commands = Some(commands);
                job.git_ms = Some(git_ms);
                job.failed_commands = Some(failed);
                job.message = match &result {
                    Ok(_) => t!("Hoàn tất"),
                    Err(error) => error.clone(),
                };
                // Stopping on request is no failure: the operation says so itself.
                if let Err(error) = &result
                    && !cancelled
                {
                    let repo = if job.roots.len() == 1 { Some(job.roots[0].clone()) } else { None };
                    log_failure =
                        Some((error.clone(), LogContext { repo, action: Some(format!("{}.failed", job.kind)), level: Some(crate::journal::Level::Error) }));
                }
            }
            if let Some(slot) = inner.slots.iter_mut().find(|slot| slot.status.number == number) {
                slot.pending = None;
                slot.status.job = None;
                slot.status.status = WorkerState::Idle;
                slot.status.completed += 1;
                slot.status.heartbeat = now_millis();
            }
        }
        if let Some((message, context)) = log_failure {
            events(PoolEvent::Log { job: id.clone(), message, context });
        }
        events(PoolEvent::Finished { id, result });
        schedule(&shared, &events);
        events(PoolEvent::Changed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    fn pool(size: usize) -> (WorkerPool, Receiver<(String, JobResult)>) {
        let (sender, receiver) = channel();
        let sender = Mutex::new(sender);
        let events: Arc<dyn Fn(PoolEvent) + Send + Sync> = Arc::new(move |event| {
            if let PoolEvent::Finished { id, result } = event {
                let _ = sender.lock().unwrap().send((id, result));
            }
        });
        (WorkerPool::new(size, events).unwrap(), receiver)
    }
    fn sleeper(kind: &'static str, root: &str, millis: u64, read: bool, order: Arc<Mutex<Vec<&'static str>>>) -> Task {
        Task {
            kind,
            roots: vec![root.to_string()],
            read,
            read_key: format!("{kind}{root}"),
            changes_status: true,
            network: false,
            remote: false,
            cancel: None,
            priority: 0,
            work: Box::new(move |_| {
                thread::sleep(Duration::from_millis(millis));
                order.lock().unwrap().push(kind);
                Ok(Arc::new(kind) as Output)
            }),
        }
    }

    #[test]
    fn same_repo_jobs_queue_in_order_while_other_repos_run_in_parallel() {
        let (pool, finished) = pool(2);
        let order = Arc::new(Mutex::new(Vec::new()));
        let start = Instant::now();
        pool.submit(sleeper("a1", "/a", 150, false, order.clone())).unwrap();
        pool.submit(sleeper("a2", "/a", 10, false, order.clone())).unwrap();
        pool.submit(sleeper("b1", "/b", 10, false, order.clone())).unwrap();
        for _ in 0..3 {
            let _ = finished.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        let order = order.lock().unwrap().clone();
        assert!(order.iter().position(|k| *k == "a1") < order.iter().position(|k| *k == "a2"));
        assert_eq!(order[0], "b1", "the other repository ran while /a was busy");
        assert!(start.elapsed() < Duration::from_millis(1000));
        assert_eq!(pool.change_epoch("/a"), 2);
        assert!(pool.jobs().iter().all(|job| job.status == JobStatus::Success && job.commands == Some(0)));
    }

    #[test]
    fn network_jobs_leave_a_worker_free_and_take_no_repository_lock() {
        let (pool, finished) = pool(2);
        let order = Arc::new(Mutex::new(Vec::new()));
        let network = |kind: &'static str| Task { network: true, ..sleeper(kind, "/a", 200, true, order.clone()) };
        pool.submit(network("check1")).unwrap();
        pool.submit(network("check2")).unwrap();
        // A write on the same repository does not wait for the checks.
        pool.submit(sleeper("write", "/a", 10, false, order.clone())).unwrap();
        for _ in 0..3 {
            let _ = finished.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        let order = order.lock().unwrap().clone();
        assert_eq!(order, vec!["write", "check1", "check2"], "one check at a time, the write ran beside it");
    }

    #[test]
    fn slow_remotes_run_side_by_side_and_leave_every_worker_to_local_work() {
        let (pool, finished) = pool(1);
        let order = Arc::new(Mutex::new(Vec::new()));
        let remote = |kind: &'static str, root: &str| Task { remote: true, ..sleeper(kind, root, 300, false, order.clone()) };
        let start = Instant::now();
        pool.submit(remote("fetch-a", "/a")).unwrap();
        pool.submit(remote("fetch-b", "/b")).unwrap();
        pool.submit(sleeper("read-c", "/c", 10, false, order.clone())).unwrap();
        // The repository being fetched stays locked for writes.
        pool.submit(sleeper("write-a", "/a", 1, false, order.clone())).unwrap();
        for _ in 0..4 {
            let _ = finished.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        assert!(start.elapsed() < Duration::from_millis(580), "the fetches waited for each other: {:?}", start.elapsed());
        let order = order.lock().unwrap().clone();
        assert_eq!(order[0], "read-c", "local work did not wait for the remotes: {order:?}");
        assert!(order.iter().position(|kind| *kind == "fetch-a") < order.iter().position(|kind| *kind == "write-a"), "{order:?}");
        assert_eq!(pool.workers().len(), 1, "network threads are not counted as workers");
    }

    #[test]
    fn a_cancelled_job_never_starts_and_is_not_logged_as_an_error() {
        let (sender, receiver) = channel();
        let sender = Mutex::new(sender);
        let logged = Arc::new(AtomicUsize::new(0));
        let count = logged.clone();
        let events: Arc<dyn Fn(PoolEvent) + Send + Sync> = Arc::new(move |event| match event {
            PoolEvent::Finished { id, result } => sender.lock().unwrap().send((id, result)).unwrap(),
            PoolEvent::Log { .. } => {
                count.fetch_add(1, Ordering::SeqCst);
            }
            _ => {}
        });
        let pool = WorkerPool::new(1, events).unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let token = CancelToken::default();
        pool.submit(sleeper("first", "/a", 80, false, order.clone())).unwrap();
        let waiting = pool.submit(Task { cancel: Some(token.clone()), ..sleeper("second", "/a", 1, false, order.clone()) }).unwrap();
        token.cancel();
        let results: HashMap<String, JobResult> = (0..2).map(|_| receiver.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        assert_eq!(results[&waiting].as_ref().err().cloned(), Some(Error::Cancelled.to_string()));
        assert_eq!(*order.lock().unwrap(), vec!["first"]);
        pool.wait_idle();
        assert_eq!(logged.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn identical_reads_share_one_run_and_writes_start_a_new_epoch() {
        let (pool, finished) = pool(1);
        let runs = Arc::new(AtomicUsize::new(0));
        let read = |runs: Arc<AtomicUsize>| Task {
            kind: "status",
            roots: vec!["/r".into()],
            read: true,
            read_key: "/r".into(),
            changes_status: false,
            network: false,
            remote: false,
            cancel: None,
            priority: 0,
            work: Box::new(move |_| {
                thread::sleep(Duration::from_millis(50));
                runs.fetch_add(1, Ordering::SeqCst);
                Ok(Arc::new(()) as Output)
            }),
        };
        let first = pool.submit(read(runs.clone())).unwrap();
        let second = pool.submit(read(runs.clone())).unwrap();
        assert_eq!(first, second);
        let _ = finished.recv_timeout(Duration::from_secs(5)).unwrap();
        pool.wait_idle();
        let third = pool.submit(read(runs.clone())).unwrap();
        assert_ne!(third, first);
        let _ = finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert_eq!(pool.change_epoch("/r"), 0);
    }

    #[test]
    fn identical_reads_of_two_repositories_are_two_jobs_with_their_own_results() {
        let (pool, finished) = pool(1);
        // Keep the only worker busy so both reads are queued at the same time, at epoch 0.
        let order = Arc::new(Mutex::new(Vec::new()));
        pool.submit(sleeper("busy", "/busy", 100, false, order)).unwrap();
        let read = |root: &str| Task {
            kind: "graph",
            roots: vec![root.into()],
            read: true,
            // The same payload for both, as Graph and Inspect constructors build it.
            read_key: "all\u{0}200".into(),
            changes_status: false,
            network: false,
            remote: false,
            cancel: None,
            priority: 0,
            work: Box::new({
                let root = root.to_string();
                move |_| Ok(Arc::new(root.clone()) as Output)
            }),
        };
        let a = pool.submit(read("/a")).unwrap();
        let b = pool.submit(read("/b")).unwrap();
        assert_ne!(a, b, "a read of /b never reuses the job of /a");
        // The same read of the same repository is still shared.
        assert_eq!(pool.submit(read("/a")).unwrap(), a);
        let mut results = HashMap::new();
        for _ in 0..3 {
            let (id, result) = finished.recv_timeout(Duration::from_secs(5)).unwrap();
            results.insert(id, result);
        }
        let root_of = |id: &str| results[id].as_ref().unwrap().clone().downcast::<String>().unwrap();
        assert_eq!(*root_of(&a), "/a");
        assert_eq!(*root_of(&b), "/b");
    }

    #[test]
    fn linked_worktrees_queue_behind_each_other_and_failures_are_reported() {
        let (pool, finished) = pool(2);
        pool.share_repository("/main", Some("/main/.git"));
        pool.share_repository("/linked", Some("/main/.git"));
        let order = Arc::new(Mutex::new(Vec::new()));
        pool.submit(sleeper("main", "/main", 120, false, order.clone())).unwrap();
        pool.submit(sleeper("linked", "/linked", 1, false, order.clone())).unwrap();
        let failing = Task {
            kind: "boom",
            roots: vec!["/x".into()],
            read: false,
            read_key: String::new(),
            changes_status: true,
            network: false,
            remote: false,
            cancel: None,
            priority: 5,
            work: Box::new(|_| Err(Error::refused("nope"))),
        };
        let failing_id = pool.submit(failing).unwrap();
        let mut results = HashMap::new();
        for _ in 0..3 {
            let (id, result) = finished.recv_timeout(Duration::from_secs(5)).unwrap();
            results.insert(id, result);
        }
        assert_eq!(*order.lock().unwrap(), vec!["main", "linked"]);
        assert_eq!(results[&failing_id].as_ref().err().map(String::as_str), Some("nope"));
        assert!(WorkerPool::new(5, Arc::new(|_| {})).is_err());
        pool.resize(1).unwrap();
        pool.close();
        assert!(pool.submit(sleeper("late", "/a", 1, false, order)).is_err());
    }

    #[test]
    fn linked_worktrees_share_change_epochs_and_tag_remote_status_is_network() {
        let (pool, finished) = pool(2);
        pool.share_repository("/main", Some("/main/.git"));
        pool.share_repository("/linked", Some("/main/.git"));
        let order = Arc::new(Mutex::new(Vec::new()));
        pool.submit(sleeper("write-main", "/main", 10, false, order)).unwrap();
        let _ = finished.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(pool.change_epoch("/main"), 1);
        assert_eq!(pool.change_epoch("/linked"), 1, "linked worktree must share the common-dir epoch");
        assert!(crate::jobs::editing::tag_remote_status("/main", false).network, "ls-remote must run as a network task");
    }
}
