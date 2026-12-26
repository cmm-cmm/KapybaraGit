//! Application state and behavior, ported from `src/cli.ts`. The module splits the 2,000-line
//! TypeScript file by concern:
//!
//! - this file: the state, dialogs (modal, prompt, menu) and small queries shared by everything
//! - [`flows`]: asynchronous flows (run, refresh, persist, previews, merges, page loads)
//! - [`keys`]: keyboard and mouse handling, one function per screen as `*Keys` in TypeScript
//! - [`frame`]: building a frame, the status line, footer and test-driver output
//!
//! State lives in `RefCell`s on one thread; flows borrow it briefly and never across `.await`,
//! so they interleave at the same points as the TypeScript `async` functions.

pub mod flows;
pub mod frame;
pub mod keys;
pub mod progress;
pub mod update;

use crate::runtime;
use kapygit_core::actions::{self, Action, ActionState, Context};
use kapygit_core::config::{Config, ConfigStamp, repo_info};
use kapygit_core::git::graph::{BranchKind, GraphBranch};
use kapygit_core::git::inspect::Comparison;
use kapygit_core::git::status::{Branch, RepoStatus, is_protected_branch};
use kapygit_core::jobs::{JobStatus, Output, Task, WorkerPool};
use kapygit_core::journal::{Journal, LogContext, LogEntry};
use kapygit_core::search::Matcher;
use kapygit_core::t;
use kapygit_core::text::{redact, safe};
use kapygit_core::workspace::{RepoFilter, RepoSignals, matches_filter, needs_attention};
use kapygit_tui::mouse::MouseMap;
use kapygit_tui::navigation::Navigation;
use kapygit_tui::render::screen::color as c;
use kapygit_tui::render::terminal::TerminalFrame;
use kapygit_tui::views::commit::CommitBrowser;
use kapygit_tui::views::dialog::DialogCache;
use kapygit_tui::views::graph::GraphBrowser;
use kapygit_tui::views::inspect::InspectBrowser;
use kapygit_tui::views::logs::LogBrowser;
use kapygit_tui::views::settings::SettingsBrowser;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::mpsc::Sender;

pub type Shared = Rc<App>;
pub type Fut = Pin<Box<dyn Future<Output = Result<(), String>>>>;
/// A menu item's or confirmation's action; it receives the application.
pub type Act = Rc<dyn Fn(Shared) -> Fut>;
/// What a free-form prompt (`askValue`) does with the entered text.
pub type Accept = Rc<dyn Fn(Shared, String) -> Fut>;

pub fn act<F: Future<Output = Result<(), String>> + 'static>(f: impl Fn(Shared) -> F + 'static) -> Act {
    Rc::new(move |app| Box::pin(f(app)))
}
pub fn accept<F: Future<Output = Result<(), String>> + 'static>(f: impl Fn(Shared, String) -> F + 'static) -> Accept {
    Rc::new(move |app, value| Box::pin(f(app, value)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalKind {
    Logs,
    Workers,
    Graph,
    Commit,
    Settings,
    Menu,
    Inspect,
}
impl ModalKind {
    pub fn name(self) -> &'static str {
        match self {
            ModalKind::Logs => "logs",
            ModalKind::Workers => "workers",
            ModalKind::Graph => "graph",
            ModalKind::Commit => "commit",
            ModalKind::Settings => "settings",
            ModalKind::Menu => "menu",
            ModalKind::Inspect => "inspect",
        }
    }
}

#[derive(Clone)]
pub struct MenuItem {
    /// The row as `classic` (and the test driver) draws it.
    pub label: String,
    pub key: Option<String>,
    pub action: Option<Act>,
    /// The row as icon sets draw it: symbol, label, key on the right.
    pub entry: kapygit_tui::views::menu::MenuEntry,
}
impl MenuItem {
    pub fn new(label: impl Into<String>, action: Act) -> MenuItem {
        let label = label.into();
        let entry = kapygit_tui::views::menu::MenuEntry { label: label.clone(), ..Default::default() };
        MenuItem { label, key: None, action: Some(action), entry }
    }
    /// A row for a command of the action table: `label` is the plain row, `entry` the decorated one.
    pub fn command(label: String, entry: kapygit_tui::views::menu::MenuEntry, action: Act) -> MenuItem {
        MenuItem { label, key: None, action: Some(action), entry }
    }
    /// The same row with a symbol in front when an icon set is on.
    pub fn glyph(mut self, glyph: kapygit_tui::render::icons::Glyph) -> MenuItem {
        self.entry.glyph = Some(glyph);
        self
    }
}

/// A full page, dialog, message, confirmation or menu (`Modal` in TypeScript).
#[derive(Clone, Default)]
pub struct Modal {
    pub title: String,
    pub lines: Vec<String>,
    pub offset: isize,
    pub cursor: Option<usize>,
    pub job_id: Option<String>,
    pub action: Option<Act>,
    pub confirm: bool,
    pub kind: Option<ModalKind>,
    pub browser: Option<Rc<RefCell<InspectBrowser>>>,
    pub menu: Vec<MenuItem>,
    pub parent: Option<ModalRef>,
    pub query: Option<String>,
    pub repo_picker: bool,
    pub command_context: Option<Context>,
    pub back_to_logs: bool,
    pub primary: Option<String>,
    pub danger: Option<bool>,
    pub done: Option<String>,
    pub back_to_graph: bool,
    /// An inspector shown as a main tab (Stash, Tag): no parent, Esc stays.
    pub main_page: Option<kapygit_tui::views::common::Page>,
    pub back_to_commit: bool,
    pub back_to_settings: bool,
    /// The shortcut list of a page (`?`): labelled HELP rather than NOTICE.
    pub help: bool,
    /// The whole shortcut list of a help dialog; `lines` holds what the typed filter keeps.
    pub help_all: Vec<String>,
    /// Replaces the dialog's kind label (CHỌN THAO TÁC, THÔNG BÁO…), as XUNG ĐỘT KHI MERGE.
    pub heading: Option<String>,
    /// About Kapybara Git itself: no repository name under the title.
    pub about_app: bool,
    /// A menu whose choice writes: Enter is ignored right after it opens, as in a confirmation.
    pub guard: bool,
    /// How a confirmed action shows while it runs; without it, its title names it.
    pub operation: Option<Rc<dyn Fn() -> progress::Operation>>,
}
pub type ModalRef = Rc<RefCell<Modal>>;

pub fn modal(value: Modal) -> ModalRef {
    Rc::new(RefCell::new(value))
}

#[derive(Clone, Default)]
pub struct Prompt {
    pub kind: &'static str,
    pub label: String,
    pub value: String,
    pub cursor: Option<usize>,
    pub error: Option<String>,
    pub root: Option<String>,
    pub sha: Option<String>,
    pub draft_name: Option<String>,
    pub scope: Option<kapygit_core::git::identity::IdentityScope>,
    pub identity_key: Option<kapygit_core::git::identity::IdentityKey>,
    pub origin: Option<usize>,
    pub accept: Option<Accept>,
    /// Path prompts (`add`, `scan`) browse the folders the value points into.
    pub folders: Option<FolderBrowser>,
    /// Values ↑↓ recall (the commit message prompt: recent subjects), and which one is shown.
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    /// The value typed before recalling, restored by ↓ past the newest entry.
    pub typed: Option<String>,
    /// The commit message prompt: what the commit takes in and the suggested subject.
    pub commit: Option<kapygit_core::git::commit_context::CommitContext>,
}
pub type PromptRef = Rc<RefCell<Prompt>>;

pub fn prompt(kind: &'static str, label: impl Into<String>, value: impl Into<String>) -> Prompt {
    Prompt { kind, label: label.into(), value: value.into(), ..Prompt::default() }
}

/// The folders under a path prompt: listed again whenever the value changes.
#[derive(Clone, Default)]
pub struct FolderBrowser {
    /// The value `listing` was read for.
    pub listed: Option<String>,
    pub listing: kapygit_core::folders::Listing,
    /// The highlighted row; `None` while Enter takes the typed text.
    pub selected: Option<usize>,
}

/// A prompt for a folder, starting next to the current repository (else the working folder)
/// with its folders listed.
pub fn path_prompt(kind: &'static str, label: impl Into<String>, current: Option<&str>) -> Prompt {
    let start = current
        .and_then(|root| std::path::Path::new(root).parent().map(std::path::Path::to_path_buf))
        .or_else(|| std::env::current_dir().ok())
        .map(|dir| {
            let mut text = dir.to_string_lossy().into_owned();
            if !text.ends_with(['/', std::path::MAIN_SEPARATOR]) {
                text.push(std::path::MAIN_SEPARATOR);
            }
            text
        })
        .unwrap_or_default();
    Prompt { folders: Some(FolderBrowser::default()), ..prompt(kind, label, start) }
}

impl Prompt {
    /// Lists the folders for the current value if it changed since the last listing.
    pub fn refresh_folders(&mut self) {
        let Some(browser) = self.folders.as_mut() else { return };
        if browser.listed.as_deref() == Some(self.value.as_str()) {
            return;
        }
        let cwd = std::env::current_dir().unwrap_or_default();
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from);
        browser.listing = kapygit_core::folders::list(&self.value, &cwd, home.as_deref());
        browser.listed = Some(self.value.clone());
        browser.selected = None;
    }
    /// Moves the highlight by `delta` rows; above the first row, Enter takes the typed text again.
    pub fn step_folder(&mut self, delta: isize) {
        self.refresh_folders();
        let Some(browser) = self.folders.as_mut() else { return };
        let count = browser.listing.folders.len() as isize;
        if count == 0 {
            return;
        }
        let current = browser.selected.map(|index| index as isize).unwrap_or(-1);
        let next = (current + delta).clamp(-1, count - 1);
        browser.selected = (next >= 0).then_some(next as usize);
    }
    /// Opens folder `index` (or the highlighted one): its path becomes the value.
    pub fn open_folder(&mut self, index: Option<usize>) -> bool {
        self.refresh_folders();
        let Some(browser) = self.folders.as_ref() else { return false };
        let Some(folder) = index.or(browser.selected).and_then(|index| browser.listing.folders.get(index)) else { return false };
        self.value = folder.value.clone();
        self.cursor = None;
        self.error = None;
        self.refresh_folders();
        true
    }
    /// Tab without a highlight: completes the name being typed as far as the matches agree, or
    /// opens the only match.
    pub fn complete_folder(&mut self) -> bool {
        self.refresh_folders();
        let Some(browser) = self.folders.as_ref() else { return false };
        let matches: Vec<usize> = browser.listing.folders.iter().enumerate().filter(|(_, folder)| !folder.up).map(|(index, _)| index).collect();
        match matches.as_slice() {
            [] => false,
            [only] => self.open_folder(Some(*only)),
            _ => {
                let names: Vec<&str> = matches.iter().map(|index| browser.listing.folders[*index].name.as_str()).collect();
                let shared = kapygit_core::folders::common_prefix(&names);
                let head_end = self.value.rfind(['/', std::path::MAIN_SEPARATOR]).map(|index| index + 1).unwrap_or(0);
                let typed = &self.value[head_end..];
                if shared.chars().count() <= typed.chars().count() {
                    return false;
                }
                self.value = format!("{}{shared}", &self.value[..head_end]);
                self.cursor = None;
                true
            }
        }
    }
}

/// What owns the dialog on screen: a prompt or a modal, compared by identity.
#[derive(Clone)]
pub enum Owner {
    Modal(ModalRef),
    Prompt(PromptRef),
}
impl Owner {
    pub fn same(&self, other: &Owner) -> bool {
        match (self, other) {
            (Owner::Modal(a), Owner::Modal(b)) => Rc::ptr_eq(a, b),
            (Owner::Prompt(a), Owner::Prompt(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Error mirrors the TypeScript levels; no flow raises it yet.
pub enum NoticeLevel {
    Info,
    Success,
    Error,
    /// The user stopped an operation.
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnTo {
    Graph,
    Commit,
    Settings,
}

pub struct ActiveForm {
    pub prompt: PromptRef,
    pub parent: Option<ModalRef>,
}

/// Everything the TypeScript `let`/`const` module state held.
pub struct State {
    /// Shared, copy-on-write: frames read it many times and it is replaced, not edited.
    pub config: Rc<Config>,
    pub saved_stamp: Option<ConfigStamp>,
    pub recent_commands: Vec<String>,
    /// Shared so that frames and flows can hold a snapshot without copying its branch list.
    pub snapshots: HashMap<String, Rc<RepoStatus>>,
    pub cached_roots: HashSet<String>,
    pub errors: HashMap<String, String>,
    pub selected: HashMap<String, BTreeSet<String>>,
    pub known: HashMap<String, BTreeSet<String>>,
    pub checked: HashSet<String>,
    pub repo_cursor: usize,
    pub branch_cursor: usize,
    pub pane: usize,
    pub busy: String,
    /// The operation behind `busy`: its progress and how it stops.
    pub running: Option<progress::Running>,
    /// What pages are reading right now: an id, what it is and since when.
    pub reading: Vec<(u64, String, kapygit_tui::views::progress::Loading)>,
    pub frame: u64,
    pub repo_viewport: kapygit_tui::render::screen::ListViewport,
    pub branch_viewport: kapygit_tui::render::screen::ListViewport,
    pub modal: Option<ModalRef>,
    pub prompt: Option<PromptRef>,
    pub exiting: bool,
    pub quit_pending: bool,
    pub shutting_down: bool,
    pub dialog_owner: Option<Owner>,
    pub dialog_focus: usize,
    /// When the current dialog opened: a new confirmation ignores Enter for a moment.
    pub dialog_opened: std::time::Instant,
    pub dialog_offset: usize,
    pub dialog_cache: DialogCache,
    pub dialog_backdrop: Option<(Owner, String, Vec<String>)>,
    pub active_form: Option<Rc<ActiveForm>>,
    pub previous_screen: String,
    pub previous_driver_busy: Option<bool>,
    pub driver_input_revision: u64,
    pub previous_driver_input_revision: Option<u64>,
    pub metadata_pending: usize,
    /// Repo metadata changes from workers not yet saved; saved together, see `flows::metadata_event`.
    pub metadata_queue: Vec<(String, serde_json::Value)>,
    pub external_active: bool,
    pub ignored_key: String,
    /// What was read ahead in the background: the graph of a repo, the commit selected in Branch.
    pub graph_prefetched: Option<String>,
    /// When each repo's graph and stashes were last read ahead, so coming back to it reads nothing.
    pub graph_prefetched_at: HashMap<String, std::time::Instant>,
    /// The merge batch that stopped on a conflict, offered again once the conflict is resolved.
    pub merge_resume: Option<flows::MergeBatch>,
    /// Counts the moves of the read-ahead target, so a wait that the cursor moved past is dropped.
    pub graph_prefetch_generation: u64,
    pub commit_prefetched: Option<String>,
    pub notice: String,
    pub notice_level: NoticeLevel,
    pub repo_filter: RepoFilter,
    pub read_epochs: HashMap<String, u64>,
    pub status_reads: u64,
    /// When the latest Workspace status read of each repository was asked for. A change the
    /// watcher saw before that needs no read of its own: the read started after it.
    pub status_read_started: HashMap<String, std::time::Instant>,
    pub visible_log_rows: usize,
    pub last_click: (usize, usize, u128),
    pub log_browser: LogBrowser,
    pub graph: Option<Rc<RefCell<GraphBrowser>>>,
    pub graph_repos: HashMap<String, Rc<RefCell<GraphBrowser>>>,
    pub inspect: Option<Rc<RefCell<InspectBrowser>>>,
    pub comparison: Option<Comparison>,
    pub marked_ref: Option<(String, String, String)>,
    pub navigation: Navigation<ModalRef>,
    pub view_revision: u64,
    pub commit: Option<Rc<RefCell<CommitBrowser>>>,
    pub settings: Option<Rc<RefCell<SettingsBrowser>>>,
    pub context_timer: u64,
    pub last_refresh: std::time::Instant,
    /// False while the terminal window is in the background (focus reporting); any key or
    /// click sets it again, for terminals that report losing focus but not getting it back.
    pub focused: bool,
    pub last_fetch: std::time::Instant,
    pub background_reading: bool,
    /// The first read of every repository after the start: how many are read, of how many.
    pub first_reads: Option<(usize, usize)>,
    /// Repositories the file watcher saw change, with the time of the latest change, waiting
    /// for a quiet moment to be read.
    pub changed_roots: BTreeMap<String, std::time::Instant>,
}

/// The application: state, the journal, the worker pool and terminal output.
/// `((snapshot address, target), branches)` remembered by [`App::branches`].
pub type BranchCache = ((usize, String), Rc<Vec<Branch>>);

/// The repositories, in order, and the snapshots last handed to the cache writer.
pub type SentCache = (Vec<String>, HashMap<String, Rc<RepoStatus>>);

pub struct App {
    pub s: RefCell<State>,
    pub journal: RefCell<Journal>,
    pub pool: WorkerPool,
    pub mouse: RefCell<MouseMap>,
    pub terminal: RefCell<TerminalFrame>,
    pub file: PathBuf,
    pub git_version: String,
    pub test_driver: bool,
    pub test_save_delay: u64,
    pub start_with_logs: bool,
    pub start_with_settings: bool,
    /// Flows running inside `ActivityGate.run` (key handlers and `run`).
    pub activity: Cell<usize>,
    pub render_requested: Cell<bool>,
    pub urgent: Cell<bool>,
    pub config_lock: futures::lock::Mutex<()>,
    pub metadata_lock: futures::lock::Mutex<()>,
    pub wake: Sender<crate::LoopEvent>,
    /// Stops what waits for a remote in the background (connection checks) when the app quits.
    pub closing: kapygit_core::cancel::CancelToken,
    pub size: Cell<(usize, usize)>,
    /// [`App::branches`] for (snapshot address, target), and the snapshot that address belongs to.
    pub branch_cache: RefCell<Option<BranchCache>>,
    pub branch_cache_snapshot: RefCell<Option<Rc<RepoStatus>>>,
    /// Writes the status cache off the interface thread.
    pub cache_writer: kapygit_core::config::cache::CacheWriter,
    /// The repositories and snapshots last handed to `cache_writer`, to send only what changed.
    pub cache_sent: RefCell<SentCache>,
    /// The workspace context last saved, to skip saves that would change nothing.
    pub saved_context: RefCell<Option<kapygit_core::config::WorkspaceContext>>,
    /// Newer versions of Kapybara Git: what is known and when to look again.
    pub update: RefCell<update::UpdateState>,
}

pub const SCREEN_TITLES: [(ModalKind, &str); 5] = [
    (ModalKind::Graph, "BRANCH"),
    (ModalKind::Commit, "COMMIT"),
    (ModalKind::Settings, "SETTINGS"),
    (ModalKind::Logs, "LOGS"),
    (ModalKind::Workers, "WORKERS"),
];

/// A fresh full-page view; its browser keeps cursors and data between visits.
pub fn screen(kind: ModalKind) -> ModalRef {
    let title = SCREEN_TITLES.iter().find(|(k, _)| *k == kind).map(|(_, t)| *t).unwrap_or("");
    modal(Modal { title: title.into(), kind: Some(kind), ..Modal::default() })
}

/// Where Esc leads from a dialog: its parent, or the page that opened it.
pub fn back_target(value: &ModalRef) -> Option<ModalRef> {
    let value = value.borrow();
    if let Some(parent) = &value.parent {
        return Some(parent.clone());
    }
    if value.back_to_logs {
        Some(screen(ModalKind::Logs))
    } else if value.back_to_graph {
        Some(screen(ModalKind::Graph))
    } else if value.back_to_commit {
        Some(screen(ModalKind::Commit))
    } else if value.back_to_settings {
        Some(screen(ModalKind::Settings))
    } else {
        None
    }
}

pub fn kind_of(value: &Option<ModalRef>) -> Option<ModalKind> {
    value.as_ref().and_then(|m| m.borrow().kind)
}

/// `String(error)` of a JavaScript `Error`.
pub fn error_string(message: &str) -> String {
    format!("Error: {message}")
}

impl App {
    pub fn render(&self) {
        self.render_requested.set(true);
        let _ = self.wake.send(crate::LoopEvent::Render);
    }
    pub fn render_urgent(&self) {
        self.urgent.set(true);
        self.render();
    }
    pub fn current(&self) -> Option<String> {
        let s = self.s.borrow();
        s.config.repos.get(s.repo_cursor).cloned()
    }
    pub fn label(&self, root: &str) -> String {
        safe(&kapygit_core::config::repo_name(&self.s.borrow().config, root))
    }
    pub fn target_for(&self, root: Option<&str>) -> String {
        let s = self.s.borrow();
        let current = s.config.repos.get(s.repo_cursor).cloned();
        kapygit_core::config::merge_target(&s.config, root.or(current.as_deref()))
    }
    /// Local branches of the current repo except its merge target: those with commits to merge
    /// first, then those the target already contains, each group in natural order (`b2` before
    /// `b10`).
    ///
    /// Shared and cached per snapshot and target: frames and key handlers ask for it several
    /// times per key, and a repo can have hundreds of branches.
    pub fn branches(&self) -> Rc<Vec<Branch>> {
        let target = self.target_for(None);
        let current = self.current().unwrap_or_default();
        let snapshot = self.s.borrow().snapshots.get(&current).cloned();
        let Some(snapshot) = snapshot else { return Rc::default() };
        let key = (Rc::as_ptr(&snapshot) as usize, target.clone());
        if let Some((cached_key, list)) = self.branch_cache.borrow().as_ref()
            && *cached_key == key
        {
            return list.clone();
        }
        // The Workspace read already sorted them (`status_for_display`).
        let list: Rc<Vec<Branch>> = Rc::new(snapshot.branches.iter().filter(|b| b.name != target).cloned().collect());
        // The snapshot is kept alive with the cache so its address cannot be reused by another.
        *self.branch_cache.borrow_mut() = Some((key, list.clone()));
        *self.branch_cache_snapshot.borrow_mut() = Some(snapshot);
        list
    }
    pub fn protected(&self) -> Vec<String> {
        self.s.borrow().config.protected()
    }
    pub fn modal(&self) -> Option<ModalRef> {
        self.s.borrow().modal.clone()
    }
    pub fn set_modal(&self, value: Option<ModalRef>) {
        self.s.borrow_mut().modal = value;
    }
    pub fn prompt(&self) -> Option<PromptRef> {
        self.s.borrow().prompt.clone()
    }
    pub fn set_prompt(&self, value: Option<Prompt>) {
        self.s.borrow_mut().prompt = value.map(|p| Rc::new(RefCell::new(p)));
    }
    pub fn view_revision(&self) -> u64 {
        self.s.borrow().view_revision
    }
    pub fn bump_revision(&self) -> u64 {
        let mut s = self.s.borrow_mut();
        s.view_revision += 1;
        s.view_revision
    }
    pub fn busy(&self) -> bool {
        !self.s.borrow().busy.is_empty()
    }
    pub fn graph(&self) -> Option<Rc<RefCell<GraphBrowser>>> {
        self.s.borrow().graph.clone()
    }
    pub fn commit_browser(&self) -> Option<Rc<RefCell<CommitBrowser>>> {
        self.s.borrow().commit.clone()
    }
    pub fn settings(&self) -> Option<Rc<RefCell<SettingsBrowser>>> {
        self.s.borrow().settings.clone()
    }
    pub fn inspect(&self) -> Option<Rc<RefCell<InspectBrowser>>> {
        self.s.borrow().inspect.clone()
    }
    pub fn config(&self) -> Rc<Config> {
        self.s.borrow().config.clone()
    }

    /// A message dialog over the current modal.
    pub fn message(&self, title: &str, text: &str) {
        let parent = self.modal();
        self.set_modal(Some(modal(Modal { title: title.into(), lines: redact(text).split('\n').map(str::to_string).collect(), parent, ..Modal::default() })));
    }
    pub fn log(&self, text: &str, context: LogContext) {
        self.journal.borrow_mut().append(text, context);
        self.render();
    }
    pub fn notify(&self, text: &str, level: NoticeLevel) {
        {
            let mut s = self.s.borrow_mut();
            s.notice = text.to_string();
            s.notice_level = level;
        }
        self.render();
    }

    /// Connection label and color of `root`; `running` lists repos with a check in progress.
    pub fn connection(&self, root: &str, running: Option<&HashSet<String>>) -> (String, c::Paint) {
        let s = self.s.borrow();
        if s.errors.contains_key(root) {
            return (t!("lỗi repo"), c::red);
        }
        let is_running = match running {
            Some(set) => set.contains(root),
            None => self
                .pool
                .jobs()
                .iter()
                .any(|j| j.kind == "check" && j.roots.iter().any(|r| r == root) && matches!(j.status, JobStatus::Queued | JobStatus::Running)),
        };
        if is_running {
            return (t!("đang kiểm tra"), c::cyan);
        }
        let Some(connection) = s.config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|info| info.connection.clone()) else {
            return (t!("chưa kiểm tra"), c::muted);
        };
        if connection.remotes.is_empty() {
            return ("local".into(), c::muted);
        }
        if connection.remotes.iter().all(|r| r.online) { ("online".into(), c::green) } else { ("offline".into(), c::red) }
    }

    /// Submits a job and waits for it. While an operation runs, its jobs count towards its
    /// progress and stop with it.
    pub async fn work(&self, mut task: Task) -> Result<Output, String> {
        let stoppable = task.cancel.is_some();
        let step = {
            let mut s = self.s.borrow_mut();
            // A connection check belongs to the app, not to the operation that happens to run.
            let running = s.running.as_mut().filter(|_| !task.network);
            if stoppable {
                task.cancel = Some(running.as_ref().map(|running| running.token.clone()).unwrap_or_else(|| self.closing.clone()));
            }
            running.map(|running| {
                running.stoppable += usize::from(stoppable);
                (task.roots.len() == 1 && task.kind == running.step).then(|| task.roots[0].clone())
            })
        };
        let result = runtime::run_job(&self.pool, task).await;
        if let Some(step) = step {
            if stoppable && let Some(running) = self.s.borrow_mut().running.as_mut() {
                running.stoppable = running.stoppable.saturating_sub(1);
            }
            let cancelled = result.as_ref().is_err_and(|error| *error == kapygit_core::Error::Cancelled.to_string());
            if let Some(root) = step.filter(|_| !cancelled) {
                self.repo_finished(&root, result.is_ok());
            }
        }
        result
    }
    pub async fn work_as<T: Clone + 'static>(&self, mut task: Task, priority: i32) -> Result<T, String> {
        task.priority = priority;
        let output = self.work(task).await?;
        kapygit_core::jobs::downcast::<T>(&output).ok_or_else(|| "unexpected job result".to_string())
    }

    /// Repos whose name, path, notes or group match, ignoring case and diacritics.
    pub fn repo_matches(&self, query: &str) -> Vec<usize> {
        let matcher = Matcher::new(query);
        let s = self.s.borrow();
        s.config
            .repos
            .iter()
            .enumerate()
            .filter(|(_, root)| {
                let info = repo_info(&s.config, root);
                matcher.matches(&format!("{} {root} {} {}", safe(&info.name), info.notes, info.group.clone().unwrap_or_default()))
            })
            .map(|(index, _)| index)
            .collect()
    }
    pub fn signals_visible(&self, root: &str, filter: &RepoFilter) -> bool {
        self.signals_visible_with(root, filter, None)
    }
    pub fn signals_visible_with(&self, root: &str, filter: &RepoFilter, running: Option<&HashSet<String>>) -> bool {
        let offline = self.connection(root, running).0 == "offline";
        let s = self.s.borrow();
        let group = s.config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|info| info.group.clone());
        let signals = RepoSignals { snapshot: s.snapshots.get(root).map(|v| &**v), failed: s.errors.contains_key(root), offline, group: group.as_deref() };
        matches_filter(filter, &signals)
    }
    pub fn needs_attention_with(&self, root: &str, running: Option<&HashSet<String>>) -> bool {
        let offline = self.connection(root, running).0 == "offline";
        let s = self.s.borrow();
        let group = s.config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|info| info.group.clone());
        needs_attention(&RepoSignals { snapshot: s.snapshots.get(root).map(|v| &**v), failed: s.errors.contains_key(root), offline, group: group.as_deref() })
    }
    pub fn visible_repos(&self) -> Vec<usize> {
        self.visible_repos_with(None)
    }
    pub fn visible_repos_with(&self, running: Option<&HashSet<String>>) -> Vec<usize> {
        let (filter, repos) = {
            let s = self.s.borrow();
            (s.repo_filter.clone(), s.config.repos.clone())
        };
        if filter == RepoFilter::All {
            return (0..repos.len()).collect();
        }
        let owned;
        let running = match running {
            Some(set) => set,
            None => {
                owned = self
                    .pool
                    .jobs()
                    .into_iter()
                    .filter(|j| j.kind == "check" && matches!(j.status, JobStatus::Queued | JobStatus::Running))
                    .flat_map(|j| j.roots)
                    .collect::<HashSet<String>>();
                &owned
            }
        };
        repos.iter().enumerate().filter(|(_, root)| self.signals_visible_with(root, &filter, Some(running))).map(|(i, _)| i).collect()
    }
    /// Moves through the filtered list; `isize::MIN`/`MAX` jump to its ends.
    pub fn step_repo(&self, delta: isize) {
        let shown = self.visible_repos();
        let mut s = self.s.borrow_mut();
        s.branch_cursor = 0;
        if shown.is_empty() {
            return;
        }
        let position = match shown.iter().position(|&i| i == s.repo_cursor) {
            Some(position) => position as isize,
            None => {
                let after = shown.iter().position(|&i| i > s.repo_cursor);
                let next = after.unwrap_or(shown.len()) as isize;
                if delta > 0 { next - 1 } else { next }
            }
        };
        let last = shown.len() as isize - 1;
        let index = if delta == isize::MIN {
            0
        } else if delta == isize::MAX {
            last
        } else {
            (position + delta).clamp(0, last)
        };
        s.repo_cursor = shown[index.clamp(0, last) as usize];
    }

    pub fn view_notice(&self, view: &Option<ModalRef>) -> String {
        match kind_of(view) {
            Some(ModalKind::Graph) => self.graph().map(|g| g.borrow().notice.clone()).unwrap_or_default(),
            Some(ModalKind::Commit) => self.commit_browser().map(|g| g.borrow().notice.clone()).unwrap_or_default(),
            Some(ModalKind::Settings) => self.settings().map(|g| g.borrow().notice.clone()).unwrap_or_default(),
            Some(ModalKind::Inspect) => self.inspect().map(|g| g.borrow().notice.clone()).unwrap_or_default(),
            _ => String::new(),
        }
    }
    pub fn clear_view_notice(&self, view: &Option<ModalRef>) {
        match kind_of(view) {
            Some(ModalKind::Graph) => {
                if let Some(g) = self.graph() {
                    g.borrow_mut().notice.clear();
                }
            }
            Some(ModalKind::Commit) => {
                if let Some(g) = self.commit_browser() {
                    g.borrow_mut().notice.clear();
                }
            }
            Some(ModalKind::Settings) => {
                if let Some(g) = self.settings() {
                    g.borrow_mut().notice.clear();
                }
            }
            Some(ModalKind::Inspect) => {
                if let Some(g) = self.inspect() {
                    g.borrow_mut().notice.clear();
                }
            }
            _ => {}
        }
    }

    pub fn move_repo_cursor(self: &Rc<Self>, index: usize) {
        let (filter, root) = {
            let s = self.s.borrow();
            (s.repo_filter.clone(), s.config.repos.get(index).cloned())
        };
        if filter != RepoFilter::All
            && let Some(root) = &root
            && !self.signals_visible(root, &filter)
        {
            flows::set_repo_filter(self, RepoFilter::All);
        }
        let mut s = self.s.borrow_mut();
        if index == s.repo_cursor {
            return;
        }
        s.repo_cursor = index;
        s.branch_cursor = 0;
        s.pane = 0;
        s.dialog_backdrop = None;
    }

    /// `ActionState` for `context` (the open page by default).
    pub fn action_state(&self, context: Option<&str>) -> ActionState {
        let context = context.map(str::to_string).unwrap_or_else(|| kind_of(&self.modal()).map(|k| k.name().to_string()).unwrap_or_else(|| "workspace".into()));
        let graph = self.graph();
        let current = self.current().unwrap_or_default();
        let state = self.s.borrow().snapshots.get(&current).cloned();
        let protected = self.protected();
        let inspect = self.inspect();
        let inspector = inspect.filter(|browser| context == "inspect" || context == browser.borrow().data.kind.as_str());
        let busy = self.busy();
        enum Picked {
            Status(Branch),
            Graph(GraphBranch),
        }
        let branch: Option<Picked> = if context == "workspace" {
            if self.s.borrow().pane == 1 {
                self.branches().get(self.s.borrow().branch_cursor).cloned().map(Picked::Status)
            } else {
                state.as_ref().and_then(|s| s.branches.iter().find(|b| b.name == s.branch).cloned()).map(Picked::Status)
            }
        } else {
            graph.as_ref().and_then(|g| g.borrow_mut().selected_branch().branch).map(Picked::Graph)
        };
        let name = |b: &Picked| match b {
            Picked::Status(b) => b.name.clone(),
            Picked::Graph(b) => b.name.clone(),
        };
        let ctx = match &inspector {
            Some(browser) => Context::ALL.into_iter().find(|c| c.name() == browser.borrow().data.kind.as_str()),
            None if context == "menu" => Some(Context::Tools),
            None => Context::ALL.into_iter().find(|c| c.name() == context),
        };
        ActionState {
            context: ctx,
            has_repo: !current.is_empty(),
            has_commit: graph.as_ref().is_some_and(|g| g.borrow().selected_commit().is_some()),
            local_branch: match &branch {
                Some(Picked::Status(_)) => context == "workspace",
                Some(Picked::Graph(b)) => b.kind == BranchKind::Local,
                None => false,
            },
            protected: match &inspector {
                Some(browser) => is_protected_branch(&browser.borrow().data.branch, &protected),
                None => branch.as_ref().is_some_and(|b| is_protected_branch(&name(b), &protected)),
            },
            current_branch: match &branch {
                Some(Picked::Status(b)) => b.current,
                Some(Picked::Graph(b)) => b.current,
                None => false,
            },
            has_tags: graph.as_ref().is_some_and(|g| {
                let g = g.borrow();
                let sha = g.selected_commit().map(|c| c.sha.clone());
                g.data.tags.iter().any(|tag| Some(&tag.sha) == sha.as_ref())
            }),
            busy,
            worktree: match &branch {
                Some(Picked::Graph(b)) => b.worktree.clone(),
                _ => None,
            },
            merged: match &branch {
                Some(Picked::Graph(b)) => b.merged,
                _ => None,
            },
        }
    }
    pub fn effective_key(&self, action: &Action) -> String {
        self.s.borrow().config.keybindings.as_ref().and_then(|k| k.get(action.id).cloned()).unwrap_or_else(|| action.key.to_string())
    }
    pub fn find_action(id: &str) -> &'static Action {
        actions::find(id).expect("known action")
    }
    pub fn log_details(&self, entry: &LogEntry) {
        let level = match entry.level {
            kapygit_core::journal::Level::Info => "INFO",
            kapygit_core::journal::Level::Success => "SUCCESS",
            kapygit_core::journal::Level::Error => "ERROR",
        };
        let repo = entry.repo.as_deref().map(|r| self.label(r)).unwrap_or_else(|| t!("Ứng dụng"));
        let parent = self.modal();
        self.set_modal(Some(modal(Modal {
            title: format!("LOG DETAIL · {level}"),
            parent,
            back_to_logs: true,
            lines: vec![
                t!("Thời gian: {0} ({1})", flows::stamp(Some(&entry.timestamp)), entry.timestamp),
                t!("Mức: {0}", level),
                t!("Repo: {0}", repo),
                t!("Đường dẫn repo: {0}", entry.repo.clone().unwrap_or_else(|| t!("(toàn ứng dụng)"))),
                t!("Tác vụ: {0}", entry.action),
                t!("Phiên: {0}", entry.session),
                format!("ID: {}", entry.id),
                String::new(),
                t!("NỘI DUNG"),
                entry.message.clone(),
            ],
            ..Modal::default()
        })));
    }
}
