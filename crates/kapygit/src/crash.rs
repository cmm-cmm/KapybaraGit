//! What happens when something panics.
//!
//! - Every panic is appended to `crash.log` next to the activity log, with its thread and a
//!   backtrace, and never printed over the TUI.
//! - A panic inside [`guarded`] code (each task of the local executor, each frame, each key) is
//!   caught: the task is dropped, the application reports it and keeps running.
//! - Without a TUI on screen, uncaught panics print as usual.
//! - A panic anywhere else on the main thread restores the terminal (raw mode, alternate screen,
//!   mouse and paste reporting) before the process ends, so the shell is usable again.
//!
//! Worker threads catch their own panics (`jobs::pool`) and fail only their job.

use std::cell::Cell;
use std::future::Future;
use std::io::Write;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};

static CRASH_FILE: OnceLock<PathBuf> = OnceLock::new();
/// The terminal is in raw mode on the alternate screen.
static TERMINAL: AtomicBool = AtomicBool::new(false);
/// The message of the latest panic, for the code that caught it.
static LAST: Mutex<Option<String>> = Mutex::new(None);

thread_local! {
    static GUARDED: Cell<u32> = const { Cell::new(0) };
}

/// Installs the panic hook. `crash_file` receives every panic report.
pub fn install(crash_file: PathBuf) {
    let _ = CRASH_FILE.set(crash_file);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("?").to_string();
        let message = info.to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        if let Some(file) = CRASH_FILE.get() {
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
                let _ = writeln!(
                    out,
                    "=== {} · Kapybara Git {} · thread {name}\n{message}\n{backtrace}\n",
                    kapygit_core::time::now_iso(),
                    env!("CARGO_PKG_VERSION")
                );
            }
        }
        *LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(message.clone());
        if GUARDED.with(Cell::get) > 0 {
            return;
        }
        if !TERMINAL.load(Ordering::SeqCst) {
            // No TUI on screen (CLI, MCP server, tests): the usual message on stderr.
            previous(info);
            return;
        }
        if name != "main" {
            // Never print over the TUI; the report is in the crash file.
            return;
        }
        restore_terminal();
        let place = CRASH_FILE.get().map(|file| file.display().to_string()).unwrap_or_default();
        eprintln!("{}", kapygit_core::t!("Kapybara Git dừng vì lỗi nội bộ: {0}\nChi tiết đã ghi vào {1}", message, place));
    }));
}

/// The TUI entered (`true`) or left (`false`) raw mode and the alternate screen.
pub fn terminal_active(active: bool) {
    TERMINAL.store(active, Ordering::SeqCst);
}

fn restore_terminal() {
    if TERMINAL.swap(false, Ordering::SeqCst) {
        let _ = crossterm::terminal::disable_raw_mode();
        let mut out = std::io::stdout();
        let _ = out.write_all(format!("{}{}\x1b[0m\x1b[?25h\x1b[?1049l\n", crate::terminal::PASTE_OFF, crate::terminal::MOUSE_OFF).as_bytes());
        let _ = out.flush();
    }
}

fn take_message() -> String {
    LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take().unwrap_or_else(|| "panic".into())
}

/// Runs `work`, turning a panic into `Err(message)`.
pub fn guarded<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    GUARDED.with(|depth| depth.set(depth.get() + 1));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    GUARDED.with(|depth| depth.set(depth.get() - 1));
    outcome.map_err(|_| take_message())
}

/// `future`, with every poll [`guarded`]: resolves to `Err(message)` if one panics, and is not
/// polled again after that.
pub struct Guarded<F> {
    future: Option<Pin<Box<F>>>,
}

impl<F: Future<Output = ()>> Guarded<F> {
    pub fn new(future: F) -> Guarded<F> {
        Guarded { future: Some(Box::pin(future)) }
    }
}

impl<F: Future<Output = ()>> Future for Guarded<F> {
    type Output = Result<(), String>;
    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(future) = self.future.as_mut() else { return Poll::Ready(Ok(())) };
        match guarded(|| future.as_mut().poll(context)) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(())) => {
                self.future = None;
                Poll::Ready(Ok(()))
            }
            Err(message) => {
                self.future = None;
                Poll::Ready(Err(message))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guarded_code_reports_a_panic_and_the_next_run_works() {
        install(std::env::temp_dir().join(format!("kapygit-crash-{}", std::process::id())).join("crash.log"));
        let failed = guarded(|| -> u32 { panic!("boom {}", 7) });
        assert!(failed.unwrap_err().contains("boom 7"));
        assert_eq!(guarded(|| 1 + 1), Ok(2));
        let mut future = Guarded::new(async { panic!("in a task") });
        let waker = futures::task::noop_waker();
        let mut context = Context::from_waker(&waker);
        match Pin::new(&mut future).poll(&mut context) {
            Poll::Ready(Err(message)) => assert!(message.contains("in a task")),
            other => panic!("{other:?}"),
        }
        assert_eq!(Pin::new(&mut future).poll(&mut context), Poll::Ready(Ok(())), "never polled again");
        let log = std::fs::read_to_string(CRASH_FILE.get().unwrap()).unwrap();
        assert!(log.contains("boom 7") && log.contains("in a task"));
        let _ = std::fs::remove_dir_all(CRASH_FILE.get().unwrap().parent().unwrap());
    }
}
