//! Runs `git` as a child process: never through a shell, with prompts and editors disabled, a
//! time limit and a bound on the output kept in memory.

use crate::error::{Error, Result};
use crate::t;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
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

/// Bumped when a Git command that may change a repository starts and again when it ends, so a
/// read that began before (or during) a write is never reused after it ([`write_generation`]).
static WRITES: AtomicU64 = AtomicU64::new(0);

/// Changes whenever a Git command that may write starts or ends. Two equal values mean that no
/// such command started or finished in between.
pub fn write_generation() -> u64 {
    WRITES.load(Ordering::SeqCst)
}

/// The Git command in `args`, past the options before it, and the arguments after it.
fn command_of<'a>(args: &[&'a str]) -> Option<(&'a str, Vec<&'a str>)> {
    let mut rest = args.iter().copied();
    loop {
        match rest.next()? {
            "-c" | "-C" => {
                rest.next();
            }
            arg if arg.starts_with('-') => {}
            command => return Some((command, rest.collect())),
        }
    }
}

/// Whether a running `args` may be stopped half way ([`crate::cancel`]): only the commands that
/// wait for a remote. Git fetches into temporary files and moves the refs last, one by one.
fn stoppable(args: &[&str]) -> bool {
    matches!(command_of(args), Some(("fetch" | "ls-remote", _)))
}

/// Whether `args` may change a repository. Only commands known to read count as reads; anything
/// else (and any form not recognized below) counts as a write.
pub fn may_write(args: &[&str]) -> bool {
    let Some((command, next)) = command_of(args) else { return true };
    let first = next.first().copied().unwrap_or("");
    match command {
        "status" | "for-each-ref" | "rev-parse" | "log" | "show" | "diff" | "diff-tree" | "diff-index" | "diff-files" | "describe" | "cat-file"
        | "rev-list" | "merge-base" | "ls-files" | "ls-tree" | "ls-remote" | "name-rev" | "show-ref" | "blame" | "grep" | "shortlog" | "check-ignore"
        | "var" | "version" | "count-objects" | "range-diff" => false,
        "stash" => !matches!(first, "list" | "show"),
        "worktree" => first != "list",
        "reflog" => matches!(first, "expire" | "delete"),
        "remote" => !(first.is_empty() || matches!(first, "-v" | "--verbose" | "get-url" | "show")),
        "config" => !next.iter().any(|arg| matches!(*arg, "--get" | "--get-all" | "--get-regexp" | "--list" | "-l" | "--get-urlmatch")),
        "branch" => !next.iter().any(|arg| matches!(*arg, "--show-current" | "--list" | "-l" | "--merged" | "--no-merged" | "--contains" | "-r" | "-a")),
        "tag" => !next.iter().any(|arg| matches!(*arg, "--merged" | "--no-merged" | "--list" | "-l" | "--contains" | "--points-at")),
        _ => true,
    }
}

/// Runs `git args` in `cwd` and returns stdout (trimmed at the end unless `raw`).
pub fn run(cwd: &Path, args: &[&str], options: &GitOptions) -> Result<String> {
    if !may_write(args) {
        return run_once(cwd, args, options);
    }
    WRITES.fetch_add(1, Ordering::SeqCst);
    let result = run_once(cwd, args, options);
    WRITES.fetch_add(1, Ordering::SeqCst);
    result
}

fn run_once(cwd: &Path, args: &[&str], options: &GitOptions) -> Result<String> {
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
        command.creation_flags(CREATE_NO_WINDOW);
    }
    // Its own process group, so a timeout can stop hooks, SSH and aliases that Git started too.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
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
    let moving_refs = Arc::new(AtomicBool::new(false));
    let cancel = if stoppable(args) { crate::cancel::current() } else { None };
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let (limit, overflow, flag, moving) = (options.max_output, options.overflow, too_large.clone(), moving_refs.clone());
    let (out_sender, out_receiver) = mpsc::channel();
    let (err_sender, err_receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = out_sender.send(collect(stdout, limit, overflow, Some(flag), None));
    });
    thread::spawn(move || {
        let _ = err_sender.send(collect(stderr, limit, Overflow::Tail, None, Some(moving)));
    });

    // Poll with a short, growing interval: most Git reads finish in a few milliseconds.
    let deadline = started + options.timeout;
    let mut pause = Duration::from_micros(200);
    let mut timed_out = false;
    let mut cancelled = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        // Windows can only end Git at once, which could leave a ref locked: once Git writes refs
        // (a matter of milliseconds) it is left to finish.
        if cancel.as_ref().is_some_and(crate::cancel::CancelToken::is_cancelled) && !(cfg!(windows) && moving_refs.load(Ordering::Relaxed)) {
            cancelled = true;
            stop_gently(&mut child);
            break None;
        }
        if too_large.load(Ordering::Relaxed) || Instant::now() >= deadline {
            timed_out = !too_large.load(Ordering::Relaxed);
            stop_tree(&mut child);
            break None;
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(5));
    };
    // Git has ended, but a process it started may still hold the pipes open. Wait for the output
    // until the deadline (a short grace once Git was stopped), then stop what is left and give up.
    let mut wait_until = if status.is_some() { deadline } else { Instant::now() + STOP_GRACE };
    let mut out = None;
    let mut err = None;
    let mut stopped = status.is_none();
    loop {
        if out.is_none() {
            out = received(&out_receiver, wait_until);
        }
        if err.is_none() {
            err = received(&err_receiver, wait_until);
        }
        if (out.is_some() && err.is_some()) || stopped {
            break;
        }
        // Git itself finished; only what it left behind still holds the output. Stop that too.
        timed_out = true;
        stopped = true;
        stop_group(child.id());
        wait_until = Instant::now() + STOP_GRACE;
    }
    let out = out.unwrap_or_default();
    let err = err.unwrap_or_default();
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
    if cancelled {
        return Err(Error::Cancelled);
    }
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

/// A `git` process kept open to answer many requests written to its stdin, such as
/// `merge-tree --stdin`: one process start for a whole batch instead of one per request (40–80 ms
/// each on Windows). Its output is read as NUL-separated fields.
pub struct Session {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    fields: mpsc::Receiver<Vec<u8>>,
    timeout: Duration,
    started: Instant,
}

impl Session {
    pub fn start(cwd: &Path, args: &[&str], timeout: Duration) -> Result<Session> {
        COUNT.fetch_add(1, Ordering::Relaxed);
        let mut command = Command::new("git");
        command
            .args(args)
            .current_dir(cwd)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "true")
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|error| Error::Io(t!("Không chạy được git: {0}", error)))?;
        let stdin = child.stdin.take();
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let (sender, fields) = mpsc::channel();
        thread::spawn(move || {
            let mut field = Vec::new();
            let mut buffer = [0u8; 64 * 1024];
            while let Ok(read) = stdout.read(&mut buffer) {
                if read == 0 {
                    break;
                }
                for &byte in &buffer[..read] {
                    if byte == 0 {
                        if sender.send(std::mem::take(&mut field)).is_err() {
                            return;
                        }
                    } else {
                        field.push(byte);
                    }
                }
            }
        });
        Ok(Session { child, stdin, fields, timeout, started: Instant::now() })
    }

    /// Writes one request line.
    pub fn send(&mut self, line: &str) -> Result<()> {
        let stdin = self.stdin.as_mut().ok_or_else(|| Error::Io("git stdin closed".into()))?;
        stdin.write_all(line.as_bytes()).and_then(|_| stdin.write_all(b"\n")).and_then(|_| stdin.flush()).map_err(|error| Error::Io(error.to_string()))
    }

    /// The next NUL-terminated field; `None` once Git ended or stopped answering in time.
    pub fn field(&mut self) -> Option<String> {
        self.fields.recv_timeout(self.timeout).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Closing stdin ends Git's input; one that does not finish promptly is stopped.
        self.stdin.take();
        let until = Instant::now() + STOP_GRACE;
        while Instant::now() < until {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            stop_tree(&mut self.child);
        }
        let micros = self.started.elapsed().as_micros() as u64;
        TOTAL_MICROS.fetch_add(micros, Ordering::Relaxed);
        LOCAL.with(|local| {
            let (count, failed, total) = local.get();
            local.set((count + 1, failed, total + micros));
        });
    }
}

/// How long to wait for the output of a stopped Git before giving up on it.
const STOP_GRACE: Duration = Duration::from_millis(250);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The output a reader thread sent before `until`; an empty one if the thread ended without it.
fn received(receiver: &mpsc::Receiver<String>, until: Instant) -> Option<String> {
    match receiver.recv_timeout(until.saturating_duration_since(Instant::now())) {
        Ok(text) => Some(text),
        Err(mpsc::RecvTimeoutError::Disconnected) => Some(String::new()),
        Err(mpsc::RecvTimeoutError::Timeout) => None,
    }
}

/// Asks Git to end, so that it removes its lock and temporary files, and stops it if it does not.
#[cfg(unix)]
fn stop_gently(child: &mut std::process::Child) {
    signal_group(child.id(), SIGTERM);
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        thread::sleep(Duration::from_millis(2));
    }
    stop_tree(child);
}

#[cfg(not(unix))]
fn stop_gently(child: &mut std::process::Child) {
    stop_tree(child);
}

/// Stops Git and every process it started, then reaps Git.
fn stop_tree(child: &mut std::process::Child) {
    stop_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// Stops the processes Git started: its process group on Unix, its process tree on Windows.
#[cfg(unix)]
fn stop_group(pid: u32) {
    signal_group(pid, SIGKILL);
}

#[cfg(unix)]
const SIGKILL: i32 = 9;
#[cfg(unix)]
const SIGTERM: i32 = 15;

#[cfg(unix)]
fn signal_group(pid: u32, signal: i32) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: `kill` takes no pointers; a negative pid names the group Git leads (`process_group(0)`).
        unsafe {
            kill(-pid, signal);
        }
    }
}

#[cfg(windows)]
fn stop_group(pid: u32) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(any(unix, windows)))]
fn stop_group(_pid: u32) {}

/// Reads `source` to its end. `moving_refs` is set once the text says that a fetch writes refs.
fn collect(mut source: impl Read, limit: usize, overflow: Overflow, flag: Option<Arc<AtomicBool>>, moving_refs: Option<Arc<AtomicBool>>) -> String {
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
        if let Some(moving_refs) = &moving_refs
            && kept.windows(5).any(|text| text == b"From ")
        {
            moving_refs.store(true, Ordering::Relaxed);
        }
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
    let token = crate::cancel::current();
    Counted(scope.spawn(move || {
        let value = crate::cancel::with(token, work);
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
    fn tells_reads_from_commands_that_may_write() {
        for read in [
            &["--no-optional-locks", "status", "--porcelain=v2"][..],
            &["for-each-ref", "refs/heads/"],
            &["-c", "core.quotepath=off", "log", "-1"],
            &["stash", "list"],
            &["branch", "--show-current"],
            &["tag", "--merged", "HEAD"],
            &["remote"],
            &["remote", "-v"],
            &["config", "--includes", "--get-regexp", "^user"],
            &["ls-remote", "--tags", "--refs", "--", "origin"],
        ] {
            assert!(!may_write(read), "{read:?}");
        }
        for write in [
            &["commit", "-m", "x"][..],
            &["stash", "push"],
            &["stash"],
            &["branch", "-D", "x"],
            &["tag", "-a", "v1", "-m", "x"],
            &["remote", "add", "o", "url"],
            &["config", "user.name", "x"],
            &["-c", "remote.o.mirror=false", "push", "o"],
            &["reflog", "expire", "--all"],
            &[],
        ] {
            assert!(may_write(write), "{write:?}");
        }
    }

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

    #[cfg(unix)]
    #[test]
    fn a_timeout_ends_the_wait_even_when_a_child_of_git_keeps_its_output_open() {
        let dir = std::env::temp_dir();
        let options = GitOptions { timeout: Duration::from_millis(100), ..GitOptions::default() };
        let started = Instant::now();
        let error = run(&dir, &["-c", "alias.audit-sleep=!sleep 3", "audit-sleep"], &options).unwrap_err();
        assert!(error.to_string().contains("timeout"), "{error}");
        assert!(started.elapsed() < Duration::from_millis(1500), "waited {:?}", started.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn a_timeout_stops_the_processes_git_started() {
        let dir = std::env::temp_dir().join(format!("kapygit-runner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("still-running");
        let _ = std::fs::remove_file(&marker);
        let options = GitOptions { timeout: Duration::from_millis(100), ..GitOptions::default() };
        let alias = format!("alias.audit-late=!sleep 1; touch '{}'", marker.display());
        assert!(run(&dir, &["-c", &alias, "audit-late"], &options).is_err());
        thread::sleep(Duration::from_millis(1500));
        assert!(!marker.exists(), "a process Git started kept running after the timeout");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn output_left_open_after_git_exits_is_bounded_by_the_timeout() {
        let dir = std::env::temp_dir();
        let options = GitOptions { timeout: Duration::from_millis(300), ..GitOptions::default() };
        let started = Instant::now();
        // Git's alias exits at once and leaves `sleep` holding stdout.
        let error = run(&dir, &["-c", "alias.audit-bg=!sleep 3 & echo started", "audit-bg"], &options).unwrap_err();
        assert!(error.to_string().contains("timeout"), "{error}");
        assert!(started.elapsed() < Duration::from_millis(1500), "waited {:?}", started.elapsed());
    }

    #[test]
    fn only_commands_that_wait_for_a_remote_can_be_stopped() {
        assert!(stoppable(&["fetch", "--all"]) && stoppable(&["-c", "a.b=c", "ls-remote", "origin"]));
        for args in [&["push", "origin"][..], &["merge", "x"], &["update-ref", "--stdin"], &["status"], &[]] {
            assert!(!stoppable(args), "{args:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_stopped_fetch_ends_at_once_and_leaves_no_lock() {
        let dir = std::env::temp_dir().join(format!("kapygit-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "."]).unwrap();
        // A remote that never answers.
        git(&dir, &["config", "remote.slow.url", "ext::sleep 20"]).unwrap();
        git(&dir, &["config", "protocol.ext.allow", "always"]).unwrap();
        let token = crate::cancel::CancelToken::default();
        let started = Instant::now();
        let result = std::thread::scope(|scope| {
            let stop = token.clone();
            scope.spawn(move || {
                thread::sleep(Duration::from_millis(200));
                stop.cancel();
            });
            crate::cancel::with(Some(token.clone()), || git(&dir, &["fetch", "slow"]))
        });
        assert_eq!(result, Err(Error::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
        // A command that is not a fetch still runs with the same token.
        assert!(crate::cancel::with(Some(token), || git(&dir, &["status"])).is_ok());
        let locks: Vec<_> = std::fs::read_dir(dir.join(".git"))
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".lock"))
            .collect();
        assert!(locks.is_empty(), "{locks:?}");
        let _ = std::fs::remove_dir_all(&dir);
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
