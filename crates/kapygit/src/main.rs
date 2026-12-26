//! Kapybara Git: start-up checks, then the event loop that feeds keys, mouse reports and worker
//! events to the application (`src/cli.ts` in the TypeScript version).

mod agent;
mod app;
mod args;
mod crash;
mod runtime;
mod terminal;
mod update_cli;
mod watch;

use app::{App, NoticeLevel, State, flows, frame, keys};
use kapygit_core::config::cache::load_status_cache_now;
use kapygit_core::config::{config_file, config_stamp, load_config};
use kapygit_core::git::runtime::{GitAvailability, git_problem_lines, probe_git};
use kapygit_core::git::status::is_protected_branch;
use kapygit_core::i18n::{Language, language, set_language, startup_language};
use kapygit_core::jobs::{PoolEvent, WorkerPool};
use kapygit_core::journal::{Journal, journal_path};
use kapygit_core::t;
use kapygit_core::workspace::RepoFilter;
use kapygit_tui::help::help_text;
use kapygit_tui::input::{InputEvent, TerminalInput};
use kapygit_tui::mouse::MouseMap;
use kapygit_tui::navigation::Navigation;
use kapygit_tui::render::screen::{self, panel};
use kapygit_tui::render::terminal::TerminalFrame;
use kapygit_tui::views::logs::LogBrowser;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub enum LoopEvent {
    Input(Vec<u8>),
    InputClosed,
    Pool(PoolEvent),
    Render,
    /// The file watcher saw these repositories change, each last at this time.
    Changed(Vec<(String, Instant)>),
    /// Work finished on another thread: poll the tasks waiting for it.
    Wake,
    Exit,
}

/// How often an indicator of running work moves.
const TICK: Duration = Duration::from_millis(100);

static EXIT_CODE: AtomicI32 = AtomicI32::new(0);
pub fn set_exit_code(code: i32) {
    EXIT_CODE.store(code, Ordering::SeqCst);
}

/// `path.resolve(value)`.
pub fn args_absolute(value: &str) -> PathBuf {
    let path = Path::new(value);
    let joined = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut out = PathBuf::new();
    for part in joined.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(windows)]
fn rss_kib() -> Option<u64> {
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn K32GetProcessMemoryInfo(process: *mut core::ffi::c_void, counters: *mut ProcessMemoryCounters, cb: u32) -> i32;
    }
    let mut counters = ProcessMemoryCounters { cb: std::mem::size_of::<ProcessMemoryCounters>() as u32, ..Default::default() };
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `cb` is the exact struct size.
    (unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) } != 0).then_some((counters.working_set_size / 1024) as u64)
}

#[cfg(not(windows))]
fn rss_kib() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| status.lines().find(|l| l.starts_with("VmRSS:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|kb| kb.parse::<u64>().ok()))
}

/// Resident memory, for the session diagnostics.
pub fn memory_line() -> String {
    match rss_kib() {
        Some(kb) => format!("RSS {} MiB", (kb as f64 / 1024.0).round() as u64),
        None => "RSS —".into(),
    }
}

fn startup_error(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

fn wrapped(lines: &[String], size: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let (mut row, mut used) = (String::new(), 0);
        for ch in kapygit_core::text::safe(line).chars() {
            let cells = screen::char_width(ch);
            if used + cells > size {
                out.push(std::mem::take(&mut row));
                used = 0;
            }
            row.push(ch);
            used += cells;
        }
        out.push(row);
    }
    out
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let test_driver = std::env::var("KAPYGIT_TEST_DRIVER").as_deref() == Ok("1");
    if let Some(language) = startup_language(&argv, std::env::var("KAPYGIT_LANG").ok().as_deref()) {
        set_language(language);
    }
    if test_driver && !argv.iter().any(|a| a == "--config") {
        startup_error("Test driver requires an isolated --config file.");
    }
    screen::init_color(&argv);
    // Commands for AI agents and scripts: no terminal, JSON out (see `agent`).
    match argv.first().map(String::as_str) {
        Some("ai") => {
            agent::use_saved_language(&argv);
            std::process::exit(agent::run_cli(&argv[1..]));
        }
        Some("mcp") => {
            agent::use_saved_language(&argv);
            std::process::exit(agent::serve_mcp(&argv[1..]));
        }
        Some("update") => {
            agent::use_saved_language(&argv);
            std::process::exit(update_cli::run(&argv[1..]));
        }
        _ => {}
    }
    if argv.iter().any(|a| a == "--help" || a == "-h") {
        println!("{}", help_text(language()));
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    if argv.iter().any(|a| a == "--version") {
        println!("{version}");
        return;
    }
    let git_version = match probe_git(Duration::from_secs(5)) {
        GitAvailability::Ready(version) => {
            kapygit_core::git::runtime::note_git_version(&version);
            version
        }
        problem => {
            let lines = git_problem_lines(&problem);
            if terminal::is_tty() {
                let width = crossterm::terminal::size().map(|(c, _)| c as usize).unwrap_or(80);
                let size = width.saturating_sub(2).clamp(32, 92);
                let text = wrapped(&lines, size - 4);
                startup_error(&panel(&t!("GIT CHƯA SẴN SÀNG"), &text, size, text.len() + 3, true).join("\n"));
            }
            startup_error(&t!("Kapybara Git · Git chưa sẵn sàng\n\n{0}", lines.join("\n")));
        }
    };
    if argv.iter().any(|a| a == "--diagnostics") {
        let diagnostics = serde_json::json!({
            "application": "Kapybara Git", "command": "kapygit", "version": version, "runtime": "rust",
            "platform": std::env::consts::OS, "arch": std::env::consts::ARCH, "git": git_version, "memory": memory_line(),
        });
        println!("{}", serde_json::to_string_pretty(&diagnostics).unwrap_or_default());
        return;
    }
    if !terminal::is_tty() && !test_driver {
        startup_error(&t!("Kapybara Git cần terminal tương tác (TTY). Chạy kapygit trong terminal; --help để xem hướng dẫn."));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let parsed = args::parse_arguments(&argv, &cwd).unwrap_or_else(|error| startup_error(&error));
    let file = parsed.config.clone().unwrap_or_else(config_file);
    // run.bat's caller folder; dropped at once so shells opened from the TUI do not inherit it.
    let start_directory = std::env::var_os("KAPYGIT_START_DIR").map(PathBuf::from).unwrap_or_else(|| cwd.clone());
    // SAFETY: single-threaded at this point; no other thread reads the environment yet.
    unsafe { std::env::remove_var("KAPYGIT_START_DIR") };
    crash::install(journal_path(&file).with_file_name("crash.log"));
    let saved_stamp = config_stamp(&file);
    let config = load_config(&file).unwrap_or_else(|error| startup_error(&error.to_string()));
    let _ = flows::DEFAULT_ICONS.set(if test_driver {
        kapygit_tui::render::icons::IconSet::Classic
    } else {
        flows::terminal_icons(|name| std::env::var(name).ok())
    });
    flows::set_rendering_from(&config);
    if startup_language(&argv, std::env::var("KAPYGIT_LANG").ok().as_deref()).is_none()
        && let Some(saved) = config.language()
    {
        set_language(saved);
    }
    let test_save_delay =
        if test_driver { std::env::var("KAPYGIT_TEST_SAVE_DELAY_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).min(2000) } else { 0 };
    let snapshots = if config.cache_enabled == Some(false) { HashMap::new() } else { load_status_cache_now(&file, &config.repos) };
    let cached_roots: HashSet<String> = snapshots.keys().cloned().collect();
    let protected = config.protected();
    let mut checked = HashSet::new();
    let mut selected = HashMap::new();
    let mut known = HashMap::new();
    for root in &config.repos {
        let context = config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|i| i.context.clone());
        if context.as_ref().is_none_or(|c| c.checked) {
            checked.insert(root.clone());
        }
        if let Some(context) = context {
            selected.insert(root.clone(), context.selected.iter().filter(|n| !is_protected_branch(n, &protected)).cloned().collect());
            known.insert(root.clone(), context.known.iter().cloned().collect());
        }
    }
    let (sender, receiver) = channel::<LoopEvent>();
    let journal_sender = sender.clone();
    let mut journal = Journal::with_limits(
        journal_path(&file),
        2 * 1024 * 1024,
        2000,
        Some(Box::new(move || {
            let _ = journal_sender.send(LoopEvent::Render);
        })),
    );
    if let Err(error) = journal.load() {
        journal.set_error(&t!("Không đọc được log: {0}", error));
    }
    let pool_sender = sender.clone();
    let events: Arc<dyn Fn(PoolEvent) + Send + Sync> = Arc::new(move |event| {
        let _ = pool_sender.send(LoopEvent::Pool(event));
    });
    let pool = WorkerPool::new(config.workers() as usize, events).unwrap_or_else(|error| startup_error(&error.to_string()));
    let repo_cursor = config.active_repo.as_ref().and_then(|a| config.repos.iter().position(|r| r == a)).unwrap_or(0);
    let repo_filter = config.repo_filter.as_deref().and_then(RepoFilter::parse).unwrap_or(RepoFilter::All);
    let recent_commands = config.recent_commands.clone().unwrap_or_default();
    let mouse_enabled = config.mouse_enabled != Some(false);
    let state = State {
        config: std::rc::Rc::new(config),
        saved_stamp,
        recent_commands,
        snapshots: snapshots.into_iter().map(|(root, status)| (root, std::rc::Rc::new(status))).collect(),
        cached_roots,
        errors: HashMap::new(),
        selected,
        known,
        checked,
        repo_cursor,
        branch_cursor: 0,
        pane: 0,
        busy: String::new(),
        running: None,
        reading: Vec::new(),
        frame: 0,
        repo_viewport: Default::default(),
        branch_viewport: Default::default(),
        modal: None,
        prompt: None,
        exiting: false,
        quit_pending: false,
        shutting_down: false,
        dialog_owner: None,
        dialog_focus: 0,
        dialog_opened: std::time::Instant::now(),
        dialog_offset: 0,
        dialog_cache: Default::default(),
        dialog_backdrop: None,
        active_form: None,
        previous_screen: String::new(),
        previous_driver_busy: None,
        driver_input_revision: 0,
        previous_driver_input_revision: None,
        metadata_pending: 0,
        metadata_queue: Vec::new(),
        external_active: false,
        ignored_key: String::new(),
        graph_prefetched: None,
        graph_prefetched_at: Default::default(),
        merge_resume: None,
        graph_prefetch_generation: 0,
        commit_prefetched: None,
        notice: String::new(),
        notice_level: NoticeLevel::Info,
        repo_filter,
        read_epochs: HashMap::new(),
        status_reads: 0,
        status_read_started: HashMap::new(),
        visible_log_rows: 1,
        last_click: (usize::MAX, usize::MAX, 0),
        log_browser: LogBrowser::new(),
        graph: None,
        graph_repos: HashMap::new(),
        inspect: None,
        comparison: None,
        marked_ref: None,
        navigation: Navigation::default(),
        view_revision: 0,
        commit: None,
        settings: None,
        context_timer: 0,
        last_refresh: Instant::now(),
        focused: true,
        last_fetch: Instant::now(),
        background_reading: false,
        changed_roots: Default::default(),
        first_reads: None,
    };
    let cache_file = file.clone();
    let update = app::update::UpdateState::at_start(&file, state.config.check_updates != Some(false));
    let app: app::Shared = Rc::new(App {
        s: RefCell::new(state),
        journal: RefCell::new(journal),
        pool,
        mouse: RefCell::new(MouseMap::new()),
        terminal: RefCell::new(TerminalFrame::default()),
        file,
        git_version,
        test_driver,
        test_save_delay,
        start_with_logs: parsed.logs,
        start_with_settings: parsed.settings,
        activity: Cell::new(0),
        render_requested: Cell::new(true),
        urgent: Cell::new(false),
        config_lock: futures::lock::Mutex::new(()),
        metadata_lock: futures::lock::Mutex::new(()),
        wake: sender.clone(),
        closing: Default::default(),
        size: Cell::new(terminal::size(test_driver)),
        branch_cache: RefCell::new(None),
        branch_cache_snapshot: RefCell::new(None),
        cache_writer: kapygit_core::config::cache::CacheWriter::new(&cache_file, Duration::from_millis(test_save_delay)),
        cache_sent: RefCell::new((Vec::new(), HashMap::new())),
        saved_context: RefCell::new(None),
        update: RefCell::new(update),
    });
    kapygit_tui::views::common::set_app_version(version);
    if test_driver {
        kapygit_tui::views::progress::set_patience(Duration::ZERO);
    }
    {
        // A task that panics is dropped; the application says so and stays usable.
        let app = app.clone();
        runtime::on_panic(move |message| recover(&app, &message));
    }
    terminal::enter(test_driver, mouse_enabled);
    terminal::spawn_reader(sender.clone());
    let mut executor = runtime::Executor::new();
    {
        let app = app.clone();
        runtime::spawn(async move { flows::startup(&app, parsed, start_directory).await });
    }
    // The test driver keeps exact control over reads unless a test asks for the watcher.
    let watch_enabled = std::env::var_os("KAPYGIT_NO_WATCH").is_none() && (!test_driver || std::env::var_os("KAPYGIT_WATCH").is_some());
    let mut watcher = if watch_enabled {
        let watch_sender = sender.clone();
        watch::RepoWatcher::new(move |roots| {
            let _ = watch_sender.send(LoopEvent::Changed(roots));
        })
        .ok()
    } else {
        None
    };
    let sync_watcher = |watcher: &mut Option<watch::RepoWatcher>, app: &app::Shared| {
        if let Some(watcher) = watcher.as_mut() {
            let repos = app
                .config()
                .repos
                .iter()
                .filter_map(|root| {
                    let layout = kapygit_core::git::fingerprint::layout(std::path::Path::new(root))?;
                    Some(watch::Watched { root: root.clone(), git_dir: layout.git_dir, common_dir: layout.common_dir })
                })
                .collect();
            watcher.sync(repos);
        }
    };
    let mut input = TerminalInput::default();
    let mut last_tick = Instant::now();
    let mut last_refresh_tick = Instant::now();
    let mut last_size_check = Instant::now();
    let mut exiting = false;
    let mut failed_frames = 0u32;
    loop {
        executor.run_until_stalled();
        if app.render_requested.replace(false) {
            app.urgent.set(false);
            match crash::guarded(|| frame::render_now(&app)) {
                Ok(()) => failed_frames = 0,
                // A frame that keeps failing cannot show anything: stop rather than spin.
                Err(message) if failed_frames >= 3 => crash_exit(&app, &message),
                Err(message) => {
                    failed_frames += 1;
                    recover(&app, &message);
                }
            }
        }
        if exiting {
            break;
        }
        let now = Instant::now();
        let mut deadline = last_refresh_tick + Duration::from_secs(1);
        // Nothing moves on screen while idle: the loop then wakes for events and timers only.
        if animating(&app) {
            deadline = deadline.min(last_tick + TICK);
        }
        deadline = deadline.min(last_size_check + Duration::from_millis(250));
        if let Some(timer) = runtime::next_timer() {
            deadline = deadline.min(timer);
        }
        if let Some(escape) = input.deadline() {
            deadline = deadline.min(escape);
        }
        let mut events = Vec::new();
        match receiver.recv_timeout(deadline.saturating_duration_since(now)) {
            Ok(event) => events.push(event),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        for event in events {
            match event {
                LoopEvent::Input(bytes) => {
                    for event in input.feed(&bytes, Instant::now()) {
                        dispatch(&app, event);
                    }
                }
                LoopEvent::InputClosed => {}
                LoopEvent::Pool(event) => pool_event(&app, event),
                LoopEvent::Render => app.render_requested.set(true),
                LoopEvent::Changed(roots) => {
                    let mut s = app.s.borrow_mut();
                    for (root, at) in roots {
                        let latest = s.changed_roots.entry(root).or_insert(at);
                        *latest = (*latest).max(at);
                    }
                }
                LoopEvent::Wake => {}
                LoopEvent::Exit => exiting = true,
            }
        }
        let now = Instant::now();
        if input.deadline().is_some_and(|d| d <= now) {
            for event in input.flush() {
                dispatch(&app, event);
            }
        }
        if now.duration_since(last_tick) >= TICK {
            last_tick = now;
            if animating(&app) {
                let mut s = app.s.borrow_mut();
                s.frame += 1;
                kapygit_tui::views::progress::set_frame(s.frame);
                drop(s);
                app.render_requested.set(true);
            }
        }
        flows::read_changed(&app);
        if now.duration_since(last_refresh_tick) >= Duration::from_secs(1) {
            last_refresh_tick = now;
            // Settings and repos an agent or another TUI saved take effect here first.
            flows::reload_saved_config(&app);
            flows::refresh_tick(&app);
            app::update::tick(&app);
            sync_watcher(&mut watcher, &app);
            // Entries written by `kapygit ai`, `kapygit mcp` or another TUI.
            if app.journal.borrow_mut().absorb() {
                app.render_requested.set(true);
            }
        }
        if now.duration_since(last_size_check) >= Duration::from_millis(250) {
            last_size_check = now;
            let size = terminal::size(test_driver);
            if size != app.size.get() {
                app.size.set(size);
                app.render_requested.set(true);
            }
        }
    }
    executor.run_until_stalled();
    terminal::cleanup(&app);
    std::process::exit(EXIT_CODE.load(Ordering::SeqCst));
}

/// Whether something on screen moves by itself: a spinner, a count of seconds, the worker page.
fn animating(app: &app::Shared) -> bool {
    let s = app.s.borrow();
    !s.busy.is_empty()
        || s.shutting_down
        || !s.reading.is_empty()
        || app.pool.has_work()
        || s.modal.as_ref().is_some_and(|m| m.borrow().kind == Some(app::ModalKind::Workers))
}

/// After a caught panic: nothing stays busy, the user sees what happened, and a quit asked for
/// meanwhile still happens.
fn recover(app: &app::Shared, message: &str) {
    let quit = {
        let mut s = app.s.borrow_mut();
        s.busy.clear();
        s.running = None;
        s.reading.clear();
        s.first_reads = None;
        s.quit_pending && !s.shutting_down
    };
    app.activity.set(0);
    let file = kapygit_core::journal::journal_path(&app.file).with_file_name("crash.log");
    let text = t!("Lỗi nội bộ, thao tác đã dừng: {0}\nChi tiết: {1}", message, file.display());
    app.log(&text, kapygit_core::journal::LogContext::action("crash").level(kapygit_core::journal::Level::Error));
    let _ = crash::guarded(|| app.message(&t!("Lỗi nội bộ"), &text));
    app.render();
    if quit {
        let app = app.clone();
        runtime::spawn(async move { flows::shutdown(&app).await });
    }
}

/// Leaves after repeated failures: the terminal is restored and the log written.
fn crash_exit(app: &app::Shared, message: &str) -> ! {
    app.journal.borrow().flush();
    terminal::cleanup(app);
    let file = kapygit_core::journal::journal_path(&app.file).with_file_name("crash.log");
    eprintln!("{}", t!("Kapybara Git dừng vì lỗi nội bộ: {0}\nChi tiết đã ghi vào {1}", message, file.display()));
    std::process::exit(70);
}

fn dispatch(app: &app::Shared, event: InputEvent) {
    if let Err(message) = crash::guarded(|| dispatch_event(app, event)) {
        recover(app, &message);
    }
}

fn dispatch_event(app: &app::Shared, event: InputEvent) {
    if !matches!(event, InputEvent::Focus(_)) {
        // Typing or clicking means the window is in front, whatever the terminal reported.
        app.s.borrow_mut().focused = true;
    }
    match event {
        InputEvent::Key(event) => keys::keyboard_input(app, event.text, event.key),
        InputEvent::Mouse(event) => keys::mouse_input(app, event),
        InputEvent::Paste(text) => keys::paste_input(app, text),
        InputEvent::Focus(on) => flows::focus_changed(app, on),
    }
}

fn pool_event(app: &app::Shared, event: PoolEvent) {
    match event {
        PoolEvent::Log { message, context, .. } => {
            if let Some(repo) = &context.repo {
                app.repo_started(repo);
            }
            app.log(&message, context)
        }
        PoolEvent::Metadata { repo, patch } => {
            // A batch merge is one job: each repository reports its end here.
            if patch.get("lastMergeAt").is_some() {
                app.repo_finished(&repo, true);
            }
            flows::metadata_event(app, repo, patch)
        }
        PoolEvent::Finished { id, result } => runtime::job_finished(&id, result),
        PoolEvent::Changed => app.render(),
    }
}

#[allow(dead_code)]
fn unused(_: Language) {}
