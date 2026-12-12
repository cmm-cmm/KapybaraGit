//! Runs `git` as a child process: never through a shell, with prompts and editors disabled, a
//! time limit and a bound on the output kept in memory.

use crate::error::{Error, Result};
use crate::t;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// What to do when stdout grows past `max_output`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    /// Keep the last `max_output` bytes (messages, progress).
    Tail,
    /// Stop Git and fail: parsed output must be complete.
    Error,
}

#[derive(Clone, Debug)]
pub struct GitOptions {
    pub timeout: Duration,
    pub max_output: usize,
    pub overflow: Overflow,
    pub input: Option<String>,
    pub env: Vec<(String, String)>,
    /// Keep trailing whitespace (NUL-separated output, patches).
    pub raw: bool,
}

impl Default for GitOptions {
    fn default() -> Self {
        GitOptions { timeout: Duration::from_secs(120), max_output: 100_000, overflow: Overflow::Tail, input: None, env: Vec::new(), raw: false }
    }
}

/// Upper bound for machine-readable output (refs, porcelain, worktrees, rev-lists).
pub const PARSE_LIMIT: usize = 64 * 1024 * 1024;

thread_local! {
    /// Commands, failures and wall time run on this thread since the last [`take_thread_metrics`].
    static LOCAL: std::cell::Cell<(u64, u64, u64)> = const { std::cell::Cell::new((0, 0, 0)) };
}

/// Per-job metrics: what this thread ran since the previous call, as (commands, failed, ms).
pub fn take_thread_metrics() -> (u64, u64, f64) {
    let (count, failed, micros) = LOCAL.with(|local| local.replace((0, 0, 0)));
    (count, failed, micros as f64 / 1000.0)
}

static COUNT: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static TOTAL_MICROS: AtomicU64 = AtomicU64::new(0);

/// Commands run in this process: count, failures and total wall time in milliseconds.
pub fn metrics() -> (u64, u64, f64) {
    (COUNT.load(Ordering::Relaxed), FAILED.load(Ordering::Relaxed), TOTAL_MICROS.load(Ordering::Relaxed) as f64 / 1000.0)
}

/// Runs `git args` in `cwd` and returns stdout (trimmed at the end unless `raw`).
pub fn run(cwd: &Path, args: &[&str], options: &GitOptions) -> Result<String> {
    let started = Instant::now();
    COUNT.fetch_add(1, Ordering::Relaxed);
    let owned: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .env("LC_ALL", "C")
        .stdin(if options.input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in &options.env {
        command.env(key, value);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|error| Error::Io(t!("Không chạy được git: {0}", error)))?;
    if let Some(input) = options.input.clone() {
        let mut stdin = child.stdin.take().expect("stdin is piped");
        // Writing on its own thread: a large input must not block reading Git's output.
        thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let too_large = Arc::new(AtomicBool::new(false));
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let (limit, overflow, flag) = (options.max_output, options.overflow, too_large.clone());
    let out_thread = thread::spawn(move || collect(stdout, limit, overflow, Some(flag)));
    let err_thread = thread::spawn(move || collect(stderr, limit, Overflow::Tail, None));

    // Poll with a short, growing interval: most Git reads finish in a few milliseconds.
    let deadline = started + options.timeout;
    let mut pause = Duration::from_micros(200);
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if too_large.load(Ordering::Relaxed) || Instant::now() >= deadline {
            timed_out = !too_large.load(Ordering::Relaxed);
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(5));
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    let micros = started.elapsed().as_micros() as u64;
    TOTAL_MICROS.fetch_add(micros, Ordering::Relaxed);
    let code = status.and_then(|status| status.code());
    let success = status.map(|status| status.success()).unwrap_or(false);
    if !success {
        FAILED.fetch_add(1, Ordering::Relaxed);
    }
    LOCAL.with(|local| {
        let (count, failed, total) = local.get();
        local.set((count + 1, failed + u64::from(!success), total + micros));
    });
    if too_large.load(Ordering::Relaxed) {
        return Err(Error::Git {
            args: owned, output: t!("Nội dung vượt giới hạn hiển thị. Chọn phạm vi nhỏ hơn hoặc xem file bằng Git."), code
        });
    }
    if timed_out {
        return Err(Error::Git { args: owned, output: format!("Git timeout; inspect repository before retrying.\n{err}"), code });
    }
    if !success {
        return Err(Error::Git { args: owned, output: format!("{err}\n{out}"), code });
    }
    Ok(if options.raw { out } else { out.trim_end().to_string() })
}

fn collect(mut source: impl Read, limit: usize, overflow: Overflow, flag: Option<Arc<AtomicBool>>) -> String {
    let mut kept: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        if overflow == Overflow::Error && kept.len() + read > limit {
            if let Some(flag) = &flag {
                flag.store(true, Ordering::Relaxed);
            }
            // Keep draining so the child can exit once it is killed.
            continue;
        }
        kept.extend_from_slice(&buffer[..read]);
        if overflow == Overflow::Tail && kept.len() > limit * 2 {
            let cut = kept.len() - limit;
            kept.drain(..cut);
        }
    }
    if overflow == Overflow::Tail && kept.len() > limit {
        let cut = kept.len() - limit;
        kept.drain(..cut);
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// `git` with a time limit in milliseconds and an output bound, as `git(cwd, args, timeout, max, overflow)` in TypeScript.
pub fn git_limited(cwd: &Path, args: &[&str], timeout_ms: u64, max_output: usize, overflow: Overflow) -> Result<String> {
    run(cwd, args, &GitOptions { timeout: Duration::from_millis(timeout_ms), max_output, overflow, ..GitOptions::default() })
}

/// The exit code of a failed Git command (`None` for other errors or a timeout).
pub fn exit_code(error: &Error) -> Option<i32> {
    match error {
        Error::Git { code, .. } => *code,
        _ => None,
    }
}

/// A scoped thread started with [`spawn`]: joining it adds the Git commands it ran to the
/// metrics of the joining thread, so a job counts the reads it ran in parallel too.
pub struct Counted<'scope, T>(std::thread::ScopedJoinHandle<'scope, (T, (u64, u64, u64))>);

impl<T> Counted<'_, T> {
    /// Like [`std::thread::ScopedJoinHandle::join`]. A thread that panicked adds nothing.
    pub fn join(self) -> std::thread::Result<T> {
        self.0.join().map(|(value, (count, failed, micros))| {
            LOCAL.with(|local| {
                let (total_count, total_failed, total_micros) = local.get();
                local.set((total_count + count, total_failed + failed, total_micros + micros));
            });
            value
        })
    }
}

/// Runs `work` on a thread of `scope`, counting its Git commands for whoever joins it.
pub fn spawn<'scope, 'env, T: Send + 'scope>(scope: &'scope std::thread::Scope<'scope, 'env>, work: impl FnOnce() -> T + Send + 'scope) -> Counted<'scope, T> {
    Counted(scope.spawn(move || {
        let value = work();
        (value, LOCAL.with(|local| local.replace((0, 0, 0))))
    }))
}

/// The result of a scoped thread, re-raising its panic: independent Git reads run at once (each
/// Git process costs 40–80 ms on Windows), so a page waits for the slowest, not for their sum.
pub fn joined<T>(handle: Counted<'_, T>) -> T {
    handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// `git` with the default options.
pub fn git(cwd: &Path, args: &[&str]) -> Result<String> {
    run(cwd, args, &GitOptions::default())
}

/// A read-only command whose complete stdout is parsed; fails instead of truncating.
pub fn git_read(cwd: &Path, args: &[&str]) -> Result<String> {
    run(cwd, args, &GitOptions { max_output: PARSE_LIMIT, overflow: Overflow::Error, ..GitOptions::default() })
}

/// Like [`git_read`] but keeps trailing NULs and whitespace.
pub fn git_read_raw(cwd: &Path, args: &[&str]) -> Result<String> {
    run(cwd, args, &GitOptions { max_output: PARSE_LIMIT, overflow: Overflow::Error, raw: true, ..GitOptions::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_failures_with_output_and_bounds_large_reads() {
        let dir = std::env::temp_dir();
        assert!(git(&dir, &["--version"]).unwrap().starts_with("git version"));
        let error = git(&dir, &["no-such-command"]).unwrap_err();
        assert!(matches!(error, Error::Git { .. }));
        assert!(error.to_string().contains("no-such-command"));
        let small = GitOptions { max_output: 10, overflow: Overflow::Error, ..GitOptions::default() };
        let error = run(&dir, &["help", "-a"], &small).unwrap_err();
        assert!(error.to_string().contains("vượt giới hạn") || error.to_string().contains("too"));
        let tail = GitOptions { max_output: 12, ..GitOptions::default() };
        assert!(run(&dir, &["help", "-a"], &tail).unwrap().len() <= 12);
    }

    #[test]
    fn joining_a_counted_thread_adds_its_commands_and_failures() {
        let dir = std::env::temp_dir();
        take_thread_metrics();
        std::thread::scope(|scope| {
            let ok = spawn(scope, || git(&dir, &["--version"]).is_ok());
            let failing = spawn(scope, || git(&dir, &["no-such-command"]).is_err());
            assert!(joined(ok) && joined(failing));
        });
        let (count, failed, _) = take_thread_metrics();
        assert_eq!((count, failed), (2, 1));
    }
}
