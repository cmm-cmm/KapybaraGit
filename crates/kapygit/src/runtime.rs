//! The single-threaded runtime behind the application: a local executor for the async flows
//! (they interleave at `.await` points exactly as the TypeScript version did on Node's event
//! loop), timers, and futures that resolve when a worker job finishes.

use futures::channel::oneshot;
use futures::executor::{LocalPool, LocalSpawner};
use futures::task::LocalSpawnExt;
use kapygit_core::jobs::{JobResult, Output, Task, WorkerPool};
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

/// What [`on_panic`] stores.
type PanicHandler = Box<dyn Fn(String)>;

thread_local! {
    static SPAWNER: RefCell<Option<LocalSpawner>> = const { RefCell::new(None) };
    static TIMERS: RefCell<Vec<(Instant, Waker)>> = const { RefCell::new(Vec::new()) };
    static JOBS: RefCell<HashMap<String, Vec<oneshot::Sender<JobResult>>>> = RefCell::new(HashMap::new());
    static ON_PANIC: RefCell<Option<PanicHandler>> = const { RefCell::new(None) };
}

/// Called with the message when a task panics; the task is dropped and the rest keeps running.
pub fn on_panic(handler: impl Fn(String) + 'static) {
    ON_PANIC.with(|slot| *slot.borrow_mut() = Some(Box::new(handler)));
}

/// Reports a caught panic to the [`on_panic`] handler.
pub fn report_panic(message: String) {
    ON_PANIC.with(|slot| {
        if let Some(handler) = slot.borrow().as_ref() {
            handler(message);
        }
    });
}

pub struct Executor {
    pool: LocalPool,
}

impl Executor {
    pub fn new() -> Executor {
        let pool = LocalPool::new();
        SPAWNER.with(|spawner| *spawner.borrow_mut() = Some(pool.spawner()));
        Executor { pool }
    }
    /// Runs every task that can make progress, then wakes expired timers and repeats.
    pub fn run_until_stalled(&mut self) {
        loop {
            self.pool.run_until_stalled();
            if !wake_timers() {
                break;
            }
        }
    }
}

/// Starts `future` on the local executor. A panic inside it ends only this task (see
/// [`on_panic`]).
pub fn spawn(future: impl Future<Output = ()> + 'static) {
    let guarded = crate::crash::Guarded::new(future);
    SPAWNER.with(|spawner| {
        if let Some(spawner) = spawner.borrow().as_ref() {
            let _ = spawner.spawn_local(async move {
                if let Err(message) = guarded.await {
                    report_panic(message);
                }
            });
        }
    });
}

/// Wakes timers whose deadline passed; true when any was woken.
fn wake_timers() -> bool {
    let now = Instant::now();
    let due: Vec<Waker> = TIMERS.with(|timers| {
        let mut timers = timers.borrow_mut();
        let (due, rest): (Vec<_>, Vec<_>) = timers.drain(..).partition(|(deadline, _)| *deadline <= now);
        *timers = rest;
        due.into_iter().map(|(_, waker)| waker).collect()
    });
    let woke = !due.is_empty();
    for waker in due {
        waker.wake();
    }
    woke
}

/// The earliest timer deadline.
pub fn next_timer() -> Option<Instant> {
    TIMERS.with(|timers| timers.borrow().iter().map(|(deadline, _)| *deadline).min())
}

pub struct Sleep {
    deadline: Instant,
}
impl Future for Sleep {
    type Output = ();
    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if Instant::now() >= self.deadline {
            return Poll::Ready(());
        }
        let deadline = self.deadline;
        TIMERS.with(|timers| timers.borrow_mut().push((deadline, context.waker().clone())));
        Poll::Pending
    }
}

pub fn sleep(duration: Duration) -> Sleep {
    Sleep { deadline: Instant::now() + duration }
}

/// Runs `work` on a thread of its own, so the interface keeps answering keys meanwhile, and
/// resolves with its result. `wake` brings the main loop back to poll the waiting task. An error
/// means `work` panicked.
pub async fn off_thread<T: Send + 'static>(wake: std::sync::mpsc::Sender<crate::LoopEvent>, work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (sender, receiver) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(crate::crash::guarded(work));
        let _ = wake.send(crate::LoopEvent::Wake);
    });
    receiver.await.unwrap_or_else(|_| Err("thread ended".into()))
}

/// Submits `task` and resolves with its result.
pub async fn run_job(pool: &WorkerPool, task: Task) -> Result<Output, String> {
    let id = pool.submit(task).map_err(|error| error.to_string())?;
    let (sender, receiver) = oneshot::channel();
    JOBS.with(|jobs| jobs.borrow_mut().entry(id).or_default().push(sender));
    receiver.await.unwrap_or_else(|_| Err("Worker pool closed".into()))
}

/// Delivers a finished job to everything awaiting it.
pub fn job_finished(id: &str, result: JobResult) {
    let senders = JOBS.with(|jobs| jobs.borrow_mut().remove(id)).unwrap_or_default();
    for sender in senders {
        let _ = sender.send(result.clone());
    }
}

/// A future that is ready once `count` reaches zero, as `Promise.all` over a dynamic set.
pub async fn join_all<'a, T>(futures: Vec<Pin<Box<dyn Future<Output = T> + 'a>>>) -> Vec<T> {
    futures::future::join_all(futures).await
}
