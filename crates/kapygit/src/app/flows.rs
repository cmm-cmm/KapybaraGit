//! Asynchronous flows of the application, in the order of `src/cli.ts`.

use super::keys::interaction_dialog;
use super::progress::{Operation, Running};
use super::*;
use crate::runtime::{self, sleep};
use kapygit_core::actions::{Context, context_actions, disabled_reason};
use kapygit_core::config::profiles::{export_workspace, import_workspace, list_presets, save_preset};
use kapygit_core::config::{
    RECENT_LIMIT, RepoInfo, WorkspaceContext, config_stamp, load_config, parse_config, scan_repos, update_config_file, update_repo_info, update_repo_infos,
    update_workspace_context,
};
use kapygit_core::git::commit_context::CommitContext;
use kapygit_core::git::commit_push::CommitPushPlan;
use kapygit_core::git::graph::{CommitData, FileDiff, GraphData, GraphTag};
use kapygit_core::git::identity::{GitIdentity, IdentityKey, IdentityScope};
use kapygit_core::git::inspect::{InspectData, InspectKind};
use kapygit_core::git::merge::{MergeInProgress, MergePlan, OnConflict, SkippedMerge};
use kapygit_core::git::operations::{GitOperation, OperationPlan};
use kapygit_core::git::paths::repository;
use kapygit_core::git::refs::{BranchSelection, TagRemote, TagSelection};
use kapygit_core::git::status::{assert_merge_target, protected_branch_names};
use kapygit_core::git::sync::PullSummary;
use kapygit_core::git::transfer::{BranchTransfer, BranchTransferPlan, TransferKind};
use kapygit_core::i18n::{Language, language, set_language};
use kapygit_core::jobs::{self, Task, editing};
use kapygit_core::journal::Level;
use kapygit_core::time::{now_iso, parse_iso};
use kapygit_core::workspace::{display_name, filter_cycle, merge_preview};
use kapygit_tui::render::icons::{Glyph, IconSet, icon_set, set_icon_set};
use kapygit_tui::render::screen::{RenderingOptions, set_rendering, short_path};
use kapygit_tui::views::common::Page;
use kapygit_tui::views::inspect::inspect_title;
use kapygit_tui::views::menu::{self, MenuEntry};
use kapygit_tui::views::progress::Loading;
use kapygit_tui::views::settings::{AppSettings, SettingsBrowser, Toggle};
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, Instant};

pub type R<T = ()> = Result<T, String>;

fn e(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// `new Date(value).toLocaleString(locale, {hour12: false})`, or "Chưa có".
pub fn stamp(value: Option<&str>) -> String {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    let Some(time) = value.and_then(parse_iso).and_then(|millis| Local.timestamp_millis_opt(millis).single()) else { return t!("Chưa có") };
    let clock = format!("{:02}:{:02}:{:02}", time.hour(), time.minute(), time.second());
    match language() {
        Language::Vi => format!("{clock} {}/{}/{}", time.day(), time.month(), time.year()),
        Language::En => format!("{}/{}/{}, {clock}", time.month(), time.day(), time.year()),
    }
}

/// The symbol set when the configuration names none: `KAPYGIT_ICONS`, else [`terminal_icons`] (the test
/// driver uses `classic` so frames stay comparable with the 1.x expectations).
pub static DEFAULT_ICONS: std::sync::OnceLock<IconSet> = std::sync::OnceLock::new();

/// In-flight Settings saves whose live value is newer than what is on disk.
static THEME_SAVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static ICON_SAVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LANG_SAVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn set_rendering_from(config: &Config) {
    if ICON_SAVES.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        let icons = config
            .icons
            .as_deref()
            .and_then(IconSet::parse)
            .or_else(|| std::env::var("KAPYGIT_ICONS").ok().as_deref().and_then(IconSet::parse))
            .unwrap_or_else(|| DEFAULT_ICONS.get().copied().unwrap_or_else(|| terminal_icons(|name| std::env::var(name).ok())));
        set_icon_set(icons);
    }
    set_rendering(RenderingOptions {
        theme: if THEME_SAVES.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            kapygit_tui::render::screen::rendering().theme
        } else {
            config.theme.clone().unwrap_or_else(|| "dark".into())
        },
        side_panel_percent: config.side_panel_percent,
        wrap_diff: config.wrap_diff == Some(true),
    });
}

/// The icon set when neither the configuration nor KAPYGIT_ICONS names one: `ascii` on the Linux
/// console and when the locale says the terminal is not UTF-8 (LANG=C, a Latin-1 locale...), so the
/// menus never show boxes; `unicode` otherwise, including when no locale variable is set.
pub fn terminal_icons(var: impl Fn(&str) -> Option<String>) -> IconSet {
    if var("TERM").as_deref() == Some("linux") {
        return IconSet::Ascii;
    }
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find_map(|name| var(name).filter(|value| !value.is_empty()));
    match locale {
        Some(locale) if !locale.to_ascii_lowercase().replace('-', "").contains("utf8") => IconSet::Ascii,
        _ => IconSet::Unicode,
    }
}

pub fn expanded(input: &str) -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    if input == "~" {
        home
    } else if let Some(rest) = input.strip_prefix("~/") {
        Path::new(&home).join(rest).to_string_lossy().into_owned()
    } else {
        input.to_string()
    }
}

pub fn rename_repo(app: &Shared, root: &str) {
    let name = repo_info(&app.config(), root).name;
    let base = Path::new(root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    app.set_prompt(Some(Prompt { root: Some(root.into()), ..prompt("repo-name", t!("Tên hiển thị (trống = {0}):", base), name) }));
}

pub fn check_repos(app: &Shared, roots: Vec<String>) {
    let active: HashSet<String> =
        app.pool.jobs().into_iter().filter(|j| j.kind == "check" && matches!(j.status, JobStatus::Queued | JobStatus::Running)).flat_map(|j| j.roots).collect();
    for root in roots {
        if active.contains(&root) {
            continue;
        }
        // Network checks yield to status reads so the workspace fills in first on slow remotes.
        let app = app.clone();
        runtime::spawn(async move {
            let mut task = jobs::check(vec![root]);
            task.priority = 0;
            let _ = app.work(task).await;
            app.render();
        });
    }
}

pub fn show_logs(app: &Shared, root: Option<String>) {
    app.s.borrow_mut().log_browser.open(root);
    app.set_modal(Some(screen(ModalKind::Logs)));
}

pub fn select_worker_job(app: &Shared, index: isize) {
    let Some(view) = app.modal().filter(|m| m.borrow().kind == Some(ModalKind::Workers)) else { return };
    let jobs: Vec<_> = app.pool.jobs().into_iter().rev().collect();
    let cursor = index.clamp(0, jobs.len() as isize - 1).max(0) as usize;
    let mut view = view.borrow_mut();
    view.cursor = Some(cursor);
    view.job_id = jobs.get(cursor).map(|job| job.id.clone());
}

fn job_status(status: JobStatus) -> &'static str {
    match status {
        JobStatus::Queued => "queued",
        JobStatus::Running => "running",
        JobStatus::Success => "success",
        JobStatus::Failed => "failed",
    }
}

pub fn worker_details(app: &Shared) {
    let Some(view) = app.modal().filter(|m| m.borrow().kind == Some(ModalKind::Workers)) else { return };
    let jobs: Vec<_> = app.pool.jobs().into_iter().rev().collect();
    let Some(job) = jobs.get(view.borrow().cursor.unwrap_or(0)).cloned() else { return };
    let iso = |millis: i64| kapygit_core::time::iso(millis);
    let repos = if job.roots.is_empty() { t!("Toàn workspace") } else { job.roots.iter().map(|r| app.label(r)).collect::<Vec<_>>().join(", ") };
    let mut lines = vec![t!("Trạng thái: {0}", job_status(job.status)), t!("Repo: {0}", repos)];
    lines.extend(job.roots.iter().cloned());
    lines.push(t!("Tạo lúc: {0}", stamp(Some(&iso(job.created_at)))));
    lines.push(t!("Bắt đầu: {0}", job.started_at.map(|t| stamp(Some(&iso(t)))).unwrap_or_else(|| t!("Đang chờ"))));
    lines.push(t!("Hoàn tất: {0}", job.ended_at.map(|t| stamp(Some(&iso(t)))).unwrap_or_else(|| t!("Chưa hoàn tất"))));
    lines.push(t!("Worker: {0}", job.worker.map(|w| w.to_string()).unwrap_or_else(|| t!("Chưa phân công"))));
    lines.push(t!(
        "Lệnh Git: {0} · lỗi: {1} · thời gian Git: {2} ms",
        job.commands.unwrap_or(0),
        job.failed_commands.unwrap_or(0),
        js_number(job.git_ms.unwrap_or(0.0))
    ));
    lines.push(String::new());
    lines.push(if job.message.is_empty() { t!("(Chưa có thông báo)") } else { job.message.clone() });
    app.message(&format!("JOB DETAIL · {}", job.kind), &lines.join("\n"));
}

/// A number as JavaScript prints it in a template string.
pub fn js_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 { format!("{}", value as i64) } else { format!("{value}") }
}

/// Waits until every queued metadata change from the workers is saved (`await metadataQueue`).
pub async fn wait_metadata(app: &Shared) {
    while app.s.borrow().metadata_pending > 0 {
        sleep(Duration::from_millis(2)).await;
    }
}

pub fn set_repo_filter(app: &Shared, next: RepoFilter) {
    app.s.borrow_mut().repo_filter = next.clone();
    let app = app.clone();
    runtime::spawn(async move {
        let key = next.key();
        let result = persist(&app, move |current| {
            if current.repo_filter.clone().unwrap_or_else(|| "all".into()) == key {
                Ok(current.clone())
            } else {
                Ok(Config { repo_filter: Some(key.clone()), ..current.clone() })
            }
        })
        .await;
        if let Err(error) = result {
            app.log(&error_string(&error), LogContext::action("storage").level(Level::Error));
        }
    });
}

pub fn cycle_repo_filter(app: &Shared) {
    let config = app.config();
    let groups: Vec<Option<String>> =
        config.repos.iter().map(|root| config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|i| i.group.clone())).collect();
    let cycle = filter_cycle(groups.iter().map(|g| g.as_deref()));
    let current = app.s.borrow().repo_filter.clone();
    let index = cycle.iter().position(|f| *f == current).map(|i| i as isize).unwrap_or(-1);
    let next = cycle[((index + 1) as usize) % cycle.len()].clone();
    set_repo_filter(app, next);
    let shown = app.visible_repos();
    {
        let mut s = app.s.borrow_mut();
        if !shown.is_empty() && !shown.contains(&s.repo_cursor) {
            s.repo_cursor = shown[0];
            s.branch_cursor = 0;
        }
    }
    let label = app.s.borrow().repo_filter.label();
    app.notify(&t!("Bộ lọc repo: {0} · {1}/{2} repo", label, shown.len(), config.repos.len()), NoticeLevel::Info);
}

pub fn follow_repo_search(app: &Shared) {
    let Some(prompt) = app.prompt().filter(|p| p.borrow().kind == "repo-search") else { return };
    let (value, origin) = {
        let p = prompt.borrow();
        (p.value.clone(), p.origin)
    };
    let found = if value.trim().is_empty() { Vec::new() } else { app.repo_matches(&value) };
    let cursor = app.s.borrow().repo_cursor;
    app.move_repo_cursor(found.first().copied().or(origin).unwrap_or(cursor));
}

pub fn step_repo_match(app: &Shared, delta: isize) {
    let value = app.prompt().map(|p| p.borrow().value.clone()).unwrap_or_default();
    let found = if value.trim().is_empty() { Vec::new() } else { app.repo_matches(&value) };
    if found.is_empty() {
        return;
    }
    let cursor = app.s.borrow().repo_cursor;
    let position = found.iter().position(|&i| i == cursor);
    let next = match position {
        None => 0,
        Some(p) => ((p as isize + delta + found.len() as isize) % found.len() as isize) as usize,
    };
    app.move_repo_cursor(found[next]);
}

pub fn jump_to_attention(app: &Shared, delta: isize) {
    let repos = app.config().repos.clone();
    let count = repos.len() as isize;
    let cursor = app.s.borrow().repo_cursor as isize;
    let running: HashSet<String> =
        app.pool.jobs().into_iter().filter(|j| j.kind == "check" && matches!(j.status, JobStatus::Queued | JobStatus::Running)).flat_map(|j| j.roots).collect();
    for step in 1..=count {
        let index = ((cursor + delta * step) % count + count) % count;
        if app.needs_attention_with(&repos[index as usize], Some(&running)) {
            app.move_repo_cursor(index as usize);
            app.s.borrow_mut().notice.clear();
            return;
        }
    }
    app.notify(&t!("Không có repo nào cần chú ý: tất cả sạch, đồng bộ và online."), NoticeLevel::Success);
}

pub fn details(app: &Shared, root: &str) {
    let config = app.config();
    let info = repo_info(&config, root);
    let s = app.s.borrow().snapshots.get(root).cloned();
    let error = app.s.borrow().errors.get(root).cloned();
    let cached = app.s.borrow().cached_roots.contains(root);
    let branch = s.as_ref().and_then(|s| s.branches.iter().find(|b| b.current).cloned());
    let none = || t!("Chưa có");
    let working = match &s {
        Some(s) if !s.operation.is_empty() => s.operation.clone(),
        Some(s) if s.dirty > 0 => t!("{0} thay đổi", s.dirty),
        Some(_) => t!("sạch"),
        None => error.clone().unwrap_or_else(|| "undefined".into()),
    };
    let mut lines = vec![
        t!("Tên: {0}", info.name),
        t!("Đường dẫn: {0}", root),
        t!("Nhóm: {0}", info.group.clone().unwrap_or_else(none)),
        t!("Ghi chú: {0}", if info.notes.is_empty() { none() } else { info.notes.clone() }),
        String::new(),
        t!("Nhánh hiện tại: {0}", s.as_ref().map(|s| s.branch.clone()).unwrap_or_else(|| t!("Không đọc được"))),
        t!("Nhánh đích: {0}", app.target_for(Some(root))),
        t!(
            "Upstream: {0} · ahead {1} / behind {2}",
            branch.as_ref().map(|b| b.upstream.clone()).filter(|u| !u.is_empty()).unwrap_or_else(none),
            branch.as_ref().map(|b| b.ahead).unwrap_or(0),
            branch.as_ref().map(|b| b.behind).unwrap_or(0)
        ),
        t!("Working tree: {0}", working),
        t!(
            "Dữ liệu Git: {0}{1}",
            if cached { "cache · " } else { "" },
            s.as_ref().and_then(|s| s.read_at.clone()).map(|r| stamp(Some(&r))).unwrap_or_else(|| t!("chờ đọc Git"))
        ),
        format!("Local branches: {}", s.as_ref().map(|s| s.branches.len()).unwrap_or(0)),
        t!("Remote: {0}", s.as_ref().map(|s| s.remotes.join(", ")).filter(|r| !r.is_empty()).unwrap_or_else(none)),
        String::new(),
        t!("Thêm lúc: {0}", stamp(Some(&info.added_at))),
        t!("Sync thành công: {0}", stamp(info.last_sync_at.as_deref())),
        t!("Merge thành công: {0}", stamp(info.last_merge_at.as_deref())),
        t!("Kiểm tra kết nối: {0}", stamp(info.connection.as_ref().map(|c| c.checked_at.as_str()))),
    ];
    if let Some(connection) = &info.connection {
        for remote in &connection.remotes {
            lines.push(format!("  {}: {} · {}ms", remote.name, if remote.online { "ONLINE" } else { "OFFLINE" }, remote.latency_ms));
            if let Some(error) = &remote.error {
                lines.push(error.clone());
            }
        }
    }
    lines.push(String::new());
    lines.push(t!("e: chỉnh sửa từ dashboard · g: Branch · L: log repo"));
    app.message(&format!("REPO · {}", app.label(root)), &lines.join("\n"));
}

// ---- Branch page -------------------------------------------------------------------------

/// Entering Branch from the Workspace shows the page at once: this repo's last graph, or an empty
/// one saying it is loading. Git takes 40–80 ms per process on Windows, so waiting for the graph
/// before switching would make the key feel slow.
fn show_graph_now(app: &Shared, root: &str, reference: &Option<String>, limit: usize, fresh: bool) {
    if app.modal().is_some() {
        return;
    }
    let same = |browser: &Rc<RefCell<GraphBrowser>>| browser.borrow().data.root.to_string_lossy() == root;
    let current = app.graph();
    if let Some(other) = current.clone().filter(|browser| !same(browser)) {
        let key = other.borrow().data.root.to_string_lossy().into_owned();
        app.s.borrow_mut().graph_repos.insert(key, other);
    }
    let cached = current.filter(same).or_else(|| app.s.borrow().graph_repos.get(root).cloned());
    let browser = match cached {
        Some(cached) if !fresh => cached,
        // A fresh view starts over, but can still show the last graph until the new one arrives.
        Some(cached) => Rc::new(RefCell::new(GraphBrowser::new(cached.borrow().data.clone()))),
        None => {
            let data = GraphData { root: std::path::PathBuf::from(root), reference: reference.clone(), limit, ..GraphData::default() };
            Rc::new(RefCell::new(GraphBrowser::new(data)))
        }
    };
    // Marked before the first frame: an empty page never reads as an empty repository.
    browser.borrow_mut().loading = Some(Loading::start());
    app.s.borrow_mut().graph = Some(browser);
    app.set_modal(Some(screen(ModalKind::Graph)));
    app.render();
}

pub async fn load_graph(app: &Shared, root: String, reference: Option<String>, limit: usize, preserve_commit: bool, fresh: bool) {
    show_graph_now(app, &root, &reference, limit, fresh);
    let revision = app.bump_revision();
    let flow_app = app.clone();
    let loading = app.graph().filter(|g| g.borrow().data.root.to_string_lossy() == root).map(|browser| graph_loading(&browser));
    run_read(app, t!("Đọc Git graph · {0}", app.label(&root)), async move {
        let _loading = loading;
        let app = flow_app;
        let file_path = app.graph().filter(|g| g.borrow().data.root.to_string_lossy() == root && !fresh).and_then(|g| g.borrow().data.file_path.clone());
        // The repo bar shows this repo's status: read it alongside the graph.
        let graph = app.work_as::<GraphData>(editing::graph(&root, reference.clone(), limit, file_path), 1);
        // The repo bar status refreshes on its own: the graph does not wait for it.
        refresh_soon(&app, &root);
        let data = graph.await;
        let data = match data {
            Ok(data) => data,
            Err(error) => {
                // Leave a placeholder page for where it was opened from, so the error is shown there.
                if revision == app.view_revision() && app.graph().is_some_and(|g| g.borrow().data.read_at.is_empty()) {
                    app.s.borrow_mut().graph = None;
                    app.set_modal(None);
                }
                return Err(error);
            }
        };
        if revision != app.view_revision() {
            return Ok(());
        }
        // The placeholder shown at once has no commits yet: it takes the data like a reload.
        let existing = app.graph().filter(|g| g.borrow().data.root.to_string_lossy() == root && (!fresh || g.borrow().data.read_at.is_empty()));
        match existing {
            Some(browser) => {
                browser.borrow_mut().replace(data, preserve_commit);
            }
            None => app.s.borrow_mut().graph = Some(Rc::new(RefCell::new(GraphBrowser::new(data)))),
        }
        // Never overwrite an open dialog or menu that the user opened while the graph was loading.
        if app.modal().is_none() {
            app.set_modal(Some(screen(ModalKind::Graph)));
        }
        Ok(())
    })
    .await;
}

pub async fn switch_graph_repo(app: &Shared, root: String) {
    if app.busy() || !app.config().repos.contains(&root) {
        return;
    }
    if app.graph().is_some_and(|g| g.borrow().data.root.to_string_lossy() == root) {
        return;
    }
    if let Some(browser) = app.graph() {
        let key = browser.borrow().data.root.to_string_lossy().into_owned();
        app.s.borrow_mut().graph_repos.insert(key, browser);
    }
    let revision = app.bump_revision();
    let cached = app.s.borrow().graph_repos.get(&root).cloned();
    let (reference, limit, file_path) = cached
        .as_ref()
        .map(|c| {
            let d = &c.borrow().data;
            (d.reference.clone(), d.limit, d.file_path.clone())
        })
        .unwrap_or((None, 200, None));
    // The page moves to the repository at once, with its last graph if there is one: stepping
    // through several with [ and ] never waits for Git, and only the last one is drawn.
    let browser = cached.unwrap_or_else(|| {
        let data = GraphData { root: std::path::PathBuf::from(&root), reference: reference.clone(), limit, ..GraphData::default() };
        Rc::new(RefCell::new(GraphBrowser::new(data)))
    });
    let loading = graph_loading(&browser);
    let previous = {
        let mut s = app.s.borrow_mut();
        let previous = (s.graph.replace(browser.clone()), s.repo_cursor);
        s.graph_repos.insert(root.clone(), browser.clone());
        s.repo_cursor = s.config.repos.iter().position(|r| *r == root).unwrap_or(0);
        s.branch_cursor = 0;
        s.comparison = None;
        s.marked_ref = None;
        s.modal = Some(screen(ModalKind::Graph));
        previous
    };
    save_context_soon(app);
    app.render();
    let flow_app = app.clone();
    run_read(app, t!("Đọc Git graph · {0}", app.label(&root)), async move {
        let _loading = loading;
        let app = flow_app;
        let graph = app.work_as::<GraphData>(editing::graph(&root, reference, limit, file_path), 1);
        // The repo bar status refreshes on its own: the graph does not wait for it.
        refresh_soon(&app, &root);
        match graph.await {
            Ok(data) => browser.borrow_mut().replace(data, true),
            Err(error) => {
                let mut s = app.s.borrow_mut();
                if browser.borrow().data.read_at.is_empty() {
                    s.graph_repos.remove(&root);
                    // Nothing to show for it: back to the repository shown before, with the reason.
                    if revision == s.view_revision {
                        (s.graph, s.repo_cursor) = previous;
                    }
                }
                return Err(error);
            }
        }
        Ok(())
    })
    .await;
}

/// The repository a page with a repo switcher shows: Branch's graph, the Stash or Tag tab's
/// inspector, the Logs filter (`None`: every repository).
fn page_repo(app: &Shared, page: &ModalRef) -> Option<String> {
    let (kind, main_page) = {
        let p = page.borrow();
        (p.kind, p.main_page)
    };
    match kind {
        Some(ModalKind::Graph) => app.graph().map(|g| g.borrow().data.root.to_string_lossy().into_owned()),
        Some(ModalKind::Inspect) if main_page.is_some() => app.inspect().map(|b| b.borrow().data.root.to_string_lossy().into_owned()),
        Some(ModalKind::Logs) => app.s.borrow().log_browser.filter.repo.clone(),
        _ => None,
    }
}

/// Shows `root` (`None`: every repository, Logs only) on the page `page` belongs to.
pub async fn switch_page_repo(app: &Shared, page: &ModalRef, root: Option<String>) {
    let (kind, main_page) = {
        let p = page.borrow();
        (p.kind, p.main_page)
    };
    match (kind, main_page, root) {
        (Some(ModalKind::Graph), _, Some(root)) => switch_graph_repo(app, root).await,
        (Some(ModalKind::Inspect), Some(main), Some(root)) => {
            if app.busy() || !app.config().repos.contains(&root) {
                return;
            }
            // The Workspace selection follows, so the other tabs open on the same repository.
            let index = app.config().repos.iter().position(|r| *r == root);
            if let Some(index) = index {
                app.s.borrow_mut().repo_cursor = index;
            }
            let kind = if main == Page::Tags { InspectKind::Tags } else { InspectKind::Stash };
            app.bump_revision();
            app.set_modal(None);
            open_inspect_page(app, kind, Some(root), Some(main)).await;
        }
        (Some(ModalKind::Logs), _, root) => {
            let mut s = app.s.borrow_mut();
            s.log_browser.filter.repo = root;
            s.log_browser.cursor = 0;
        }
        _ => {}
    }
    app.render();
}

/// `[` / `]` on a page with a repo switcher; Logs passes through "every repository" first.
pub async fn step_page_repo(app: &Shared, page: &ModalRef, delta: isize) {
    let repos = app.config().repos.clone();
    let all = page.borrow().kind == Some(ModalKind::Logs);
    let current = page_repo(app, page);
    let index = current.as_ref().and_then(|root| repos.iter().position(|r| r == root)).map(|i| i as isize).unwrap_or(-1);
    let next = index + delta;
    if next >= 0 && (next as usize) < repos.len() {
        switch_page_repo(app, page, Some(repos[next as usize].clone())).await;
    } else if all && next == -1 && current.is_some() {
        switch_page_repo(app, page, None).await;
    }
}

pub fn repo_picker_items(app: &Shared, query: &str, parent: &ModalRef) -> Vec<MenuItem> {
    let matcher = Matcher::new(query);
    let config = app.config();
    let current = page_repo(app, parent);
    let all = parent.borrow().kind == Some(ModalKind::Logs);
    let choice = |root: Option<String>, label: String| {
        let parent = parent.clone();
        MenuItem::new(
            label,
            act(move |app| {
                let (root, parent) = (root.clone(), parent.clone());
                async move {
                    app.set_modal(Some(parent.clone()));
                    switch_page_repo(&app, &parent, root).await;
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Logs)
    };
    let mut items = Vec::new();
    if all && matcher.matches(&t!("Tất cả repo")) {
        items.push(choice(None, format!("{} {}", if current.is_none() { "●" } else { "○" }, t!("Tất cả repo"))));
    }
    items.extend(
        config
            .repos
            .iter()
            .filter(|root| {
                let info = repo_info(&config, root);
                matcher.matches(&format!("{} {root} {} {}", safe(&info.name), info.notes, info.group.clone().unwrap_or_default()))
            })
            .map(|root| {
                choice(Some(root.clone()), format!("{} {} · {root}", if current.as_deref() == Some(root.as_str()) { "●" } else { "○" }, app.label(root)))
            }),
    );
    items
}

/// The repo list of the page's switcher (`e` in Branch, Stash and Tag, `r` in Logs).
pub fn choose_page_repo(app: &Shared) {
    let Some(parent) = app.modal() else { return };
    let switchable = {
        let p = parent.borrow();
        matches!(p.kind, Some(ModalKind::Graph | ModalKind::Logs)) || (p.kind == Some(ModalKind::Inspect) && p.main_page.is_some())
    };
    if !switchable {
        return;
    }
    let current = page_repo(app, &parent);
    let all = parent.borrow().kind == Some(ModalKind::Logs);
    let position = current.as_ref().and_then(|root| app.config().repos.iter().position(|r| r == root));
    let offset = match (all, position) {
        (true, Some(index)) => index + 1,
        (true, None) => 0,
        (false, index) => index.unwrap_or(0),
    } as isize;
    let menu = repo_picker_items(app, "", &parent);
    app.set_modal(Some(modal(Modal {
        title: t!("CHỌN REPO · danh sách Workspace"),
        offset,
        kind: Some(ModalKind::Menu),
        parent: Some(parent),
        query: Some(String::new()),
        repo_picker: true,
        menu,
        ..Modal::default()
    })));
}

async fn reload_graph(app: &Shared, browser: &Rc<RefCell<GraphBrowser>>, reference: Option<Option<String>>) -> R {
    let (root, current_ref, limit, file_path) = {
        let d = &browser.borrow().data;
        (d.root.to_string_lossy().into_owned(), d.reference.clone(), d.limit, d.file_path.clone())
    };
    let data = app.work_as::<GraphData>(editing::graph(&root, reference.unwrap_or(current_ref), limit, file_path), 1).await?;
    browser.borrow_mut().replace(data, true);
    Ok(())
}

pub async fn apply_graph_tag(app: &Shared, task: Task) -> R {
    let revision = app.view_revision();
    app.work(task).await?;
    let Some(browser) = app.graph() else { return Ok(()) };
    let (root, reference, limit) = {
        let d = &browser.borrow().data;
        (d.root.to_string_lossy().into_owned(), d.reference.clone(), d.limit)
    };
    let data = app.work_as::<GraphData>(editing::graph(&root, reference, limit, None), 1).await?;
    browser.borrow_mut().replace(data, true);
    if revision == app.view_revision() {
        app.set_modal(Some(screen(ModalKind::Graph)));
    }
    Ok(())
}

pub enum BranchRequest {
    Create { root: String, name: String, sha: String },
    Delete { root: String, branch: GraphBranch },
}

pub async fn apply_graph_branch(app: &Shared, request: BranchRequest) -> R {
    let revision = app.view_revision();
    let protected = app.protected();
    match &request {
        BranchRequest::Create { root, name, sha } => app.work(editing::branch_create(root, name, sha, protected)).await?,
        BranchRequest::Delete { root, branch } => {
            app.work(editing::branch_delete(root, BranchSelection { name: branch.name.clone(), sha: branch.sha.clone() }, protected)).await?
        }
    };
    let Some(browser) = app.graph() else { return Ok(()) };
    let (root, deleted_ref) = match &request {
        BranchRequest::Create { root, .. } => (root.clone(), None),
        BranchRequest::Delete { root, branch } => (root.clone(), Some(branch.reference.clone())),
    };
    let (current_ref, limit) = {
        let d = &browser.borrow().data;
        (d.reference.clone(), d.limit)
    };
    let reference = match &request {
        BranchRequest::Create { .. } => None,
        BranchRequest::Delete { .. } if current_ref == deleted_ref => None,
        _ => current_ref,
    };
    let data = app.work_as::<GraphData>(editing::graph(&root, reference, limit, None), 1).await?;
    {
        let mut browser = browser.borrow_mut();
        browser.replace(data, true);
        if let BranchRequest::Create { name, sha, .. } = &request {
            browser.branch_query.clear();
            browser.branch_mode = kapygit_tui::views::graph::BranchMode::All;
            browser.focus = 0;
            let wanted = format!("refs/heads/{name}");
            browser.branch_cursor = browser.options().iter().position(|o| o.branch.as_ref().is_some_and(|b| b.reference == wanted)).unwrap_or(0);
            browser.commit_cursor = browser.data.commits.iter().position(|c| &c.sha == sha).unwrap_or(0);
        }
    }
    if revision == app.view_revision() {
        app.set_modal(Some(screen(ModalKind::Graph)));
    }
    Ok(())
}

pub fn delete_graph_branch(app: &Shared) {
    let Some(browser) = app.graph() else { return };
    let protected = app.protected();
    let select = {
        let browser = browser.clone();
        let protected = protected.clone();
        move |app: &Shared, branch: GraphBranch| {
            let state = ActionState {
                context: Some(Context::Graph),
                has_repo: true,
                local_branch: true,
                protected: is_protected_branch(&branch.name, &protected),
                current_branch: branch.current,
                worktree: branch.worktree.clone(),
                merged: branch.merged,
                ..ActionState::default()
            };
            let reason = disabled_reason(App::find_action("branch.delete"), &state);
            if !reason.is_empty() {
                browser.borrow_mut().notice = reason;
                return;
            }
            if is_protected_branch(&branch.name, &protected) {
                browser.borrow_mut().notice = t!("{0} là nhánh được bảo vệ, không được xóa.", branch.name);
                return;
            }
            if branch.current {
                browser.borrow_mut().notice = t!("Không xóa branch đang checkout. Chọn branch local khác.");
                return;
            }
            let root = browser.borrow().data.root.to_string_lossy().into_owned();
            let action_branch = branch.clone();
            let action_root = root.clone();
            app.set_modal(Some(modal(Modal {
                title: t!("XÓA BRANCH LOCAL"),
                back_to_graph: true,
                confirm: true,
                primary: Some(t!("Xóa")),
                danger: Some(true),
                done: Some(t!("Đã xóa branch local {0}", branch.name)),
                lines: vec![
                    format!("Repo: {}", app.label(&root)),
                    format!("Branch: {}", branch.name),
                    format!("Commit: {}", branch.sha),
                    String::new(),
                    t!("Chỉ xóa branch local; nhánh remote được giữ nguyên."),
                    t!("Git sẽ từ chối nếu branch chưa merge đầy đủ hoặc đang dùng ở worktree khác."),
                ],
                action: Some(act(move |app| {
                    let request = BranchRequest::Delete { root: action_root.clone(), branch: action_branch.clone() };
                    async move { apply_graph_branch(&app, request).await }
                })),
                ..Modal::default()
            })));
        }
    };
    let selected = browser.borrow_mut().selected_branch().branch;
    if let Some(branch) = selected {
        if branch.kind == BranchKind::Local {
            select(app, branch);
        } else {
            browser.borrow_mut().notice = t!("Dòng R là branch remote. Chọn dòng L hoặc L/R để xóa branch local.");
        }
        return;
    }
    let candidates: Vec<GraphBranch> = browser
        .borrow()
        .data
        .branches
        .iter()
        .filter(|b| b.kind == BranchKind::Local && !b.current && !is_protected_branch(&b.name, &protected))
        .cloned()
        .collect();
    if candidates.is_empty() {
        browser.borrow_mut().notice = t!("Không có branch local phù hợp để xóa.");
        return;
    }
    let select = Rc::new(select);
    let menu = candidates
        .into_iter()
        .map(|branch| {
            let select = select.clone();
            let label = format!("{} · {}", branch.name, &branch.sha[..8.min(branch.sha.len())]);
            MenuItem::new(
                label,
                act(move |app| {
                    select(&app, branch.clone());
                    async { Ok(()) }
                }),
            )
            .glyph(Glyph::Branch)
        })
        .collect();
    app.set_modal(Some(modal(Modal {
        title: t!("XÓA BRANCH LOCAL · chọn branch"),
        kind: Some(ModalKind::Menu),
        back_to_graph: true,
        menu,
        ..Modal::default()
    })));
}

pub type Reload = Rc<dyn Fn(Shared) -> Fut>;

/// Pull/push preview shared by Workspace and Branch.
pub async fn transfer_branch(
    app: &Shared,
    kind: TransferKind,
    root: String,
    branch: BranchSelection,
    parent: Option<ModalRef>,
    reload: Reload,
    return_to: Option<ReturnTo>,
) -> R {
    let revision = app.view_revision();
    let name = if kind == TransferKind::Pull { "pull" } else { "push" };
    let preview: Rc<dyn Fn(Shared, Option<String>) -> Fut> = {
        let (root, branch, parent, reload) = (root.clone(), branch.clone(), parent.clone(), reload.clone());
        Rc::new(move |app: Shared, remote: Option<String>| {
            let (root, branch, parent, reload) = (root.clone(), branch.clone(), parent.clone(), reload.clone());
            Box::pin(async move {
                let revision = app.view_revision();
                let request = BranchTransfer { kind, branch: branch.clone(), remote };
                let plan = app.work_as::<BranchTransferPlan>(editing::branch_transfer_plan(&root, request, app.protected()), 1).await?;
                if revision != app.view_revision() {
                    return Ok(());
                }
                let lines = plan.lines.clone();
                let action_root = root.clone();
                confirm_action(
                    &app,
                    &format!("{} BRANCH", name.to_uppercase()),
                    lines,
                    act(move |app| {
                        let (root, plan, reload) = (action_root.clone(), plan.clone(), reload.clone());
                        async move {
                            app.work(editing::branch_transfer_apply(&root, plan, app.protected())).await?;
                            reload(app.clone()).await
                        }
                    }),
                    Some(parent),
                    Some(if kind == TransferKind::Pull { "Pull".into() } else { "Push".into() }),
                    None,
                    Some(t!("Hoàn tất {0} · {1}", name, branch.name)),
                );
                Ok(())
            })
        })
    };
    if kind == TransferKind::Pull {
        return pull_branch(app, root, branch, parent, reload).await;
    }
    let remotes = app.work_as::<Vec<TagRemote>>(editing::tag_remotes(&root), 1).await?;
    if remotes.is_empty() {
        return Err(t!("Repo chưa có remote. Cấu hình git remote add trước khi push."));
    }
    if revision != app.view_revision() {
        return Ok(());
    }
    let menu = remotes
        .into_iter()
        .map(|remote| {
            let preview = preview.clone();
            let name = remote.name.clone();
            MenuItem::new(
                remote.name,
                act(move |app| {
                    let (preview, name) = (preview.clone(), name.clone());
                    async move {
                        let inner = app.clone();
                        run(&app, t!("Chuẩn bị push lên {0}", name), async move { preview(inner, Some(name)).await }, return_to, false).await;
                        Ok(())
                    }
                }),
            )
            .glyph(Glyph::Remote)
        })
        .collect();
    app.set_modal(Some(modal(Modal { title: t!("PUSH {0} · chọn remote", branch.name), kind: Some(ModalKind::Menu), parent, menu, ..Modal::default() })));
    Ok(())
}

/// Pull without a confirmation: a fast-forward only moves the branch to commits its upstream
/// already has, and Git checks it again right before writing. A diverged branch opens a menu
/// instead: rebase or merge, each with its own preview and confirmation.
async fn pull_branch(app: &Shared, root: String, branch: BranchSelection, parent: Option<ModalRef>, reload: Reload) -> R {
    let revision = app.view_revision();
    let request = BranchTransfer { kind: TransferKind::Pull, branch: branch.clone(), remote: None };
    let plan = app.work_as::<BranchTransferPlan>(editing::branch_transfer_plan(&root, request, app.protected()), 1).await?;
    let upstream = upstream_name(&plan);
    if plan.diverged() {
        if revision == app.view_revision() {
            diverged_pull_menu(app, root, plan, parent);
        }
        return Ok(());
    }
    if plan.up_to_date() {
        app.notify(&t!("{0} đã mới nhất so với {1}", branch.name, upstream), NoticeLevel::Info);
        return Ok(());
    }
    let behind = plan.behind;
    // The plan fetched just now: finish from that fetch instead of fetching again.
    app.work(editing::branch_pull_finish(&root, plan)).await?;
    reload(app.clone()).await?;
    app.notify(&t!("Đã pull {0} · thêm {1} commit từ {2}", branch.name, behind, upstream), NoticeLevel::Success);
    Ok(())
}

/// `origin/main` for a plan whose upstream is `refs/heads/main` on `origin`.
fn upstream_name(plan: &BranchTransferPlan) -> String {
    format!("{}/{}", plan.remote, plan.destination.trim_start_matches("refs/heads/"))
}

fn diverged_pull_menu(app: &Shared, root: String, plan: BranchTransferPlan, parent: Option<ModalRef>) {
    let branch = plan.request.branch.name.clone();
    let upstream = upstream_name(&plan);
    let mut lines = vec![
        t!("{0} và {1} đã phân kỳ:", branch, upstream),
        t!("· local có {0} commit chưa có trên upstream", plan.ahead),
        t!("· upstream có {0} commit chưa có ở local", plan.behind),
        String::new(),
    ];
    let mut menu = Vec::new();
    if plan.current == branch {
        lines.push(t!("Chọn cách gộp; mỗi cách có preview và xác nhận riêng."));
        let sha = plan.remote_sha.clone();
        for (label, operation) in [
            (t!("Rebase commit local lên {0}", upstream), GitOperation::Rebase { sha: sha.clone() }),
            (t!("Merge {0} vào {1}", upstream, branch), GitOperation::Merge { sha, from: upstream.clone() }),
        ] {
            let root = root.clone();
            let glyph = menu::operation_glyph(&operation);
            menu.push(
                MenuItem::new(
                    label,
                    act(move |app| {
                        let (operation, root) = (operation.clone(), root.clone());
                        async move {
                            preview_operation(&app, operation, root).await;
                            Ok(())
                        }
                    }),
                )
                .glyph(glyph),
            );
        }
    } else {
        lines.push(t!("Rebase hoặc merge cần checkout {0}. Checkout branch này rồi pull lại.", branch));
    }
    let back = parent.clone();
    menu.push(
        MenuItem::new(
            t!("Hủy"),
            act(move |app| {
                let back = back.clone();
                async move {
                    app.set_modal(back);
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Back),
    );
    app.set_modal(Some(modal(Modal { title: t!("PULL {0} · PHÂN KỲ", branch), kind: Some(ModalKind::Menu), parent, lines, menu, ..Modal::default() })));
}

/// Pull all remotes into local in `roots` (u in the Workspace, Y in Branch), then show what moved
/// and what was skipped. Nothing to confirm: only fast-forwards and new branches are written.
pub async fn pull_all(app: &Shared, roots: Vec<String>, reload: Reload, return_to: Option<ReturnTo>) {
    if roots.is_empty() {
        app.message("PULL ALL", &t!("Chọn repo trước."));
        return;
    }
    let inner = app.clone();
    let operation = Operation::new(if roots.len() == 1 { t!("Pull all · {0}", app.label(&roots[0])) } else { t!("Pull all") }).over(&roots, "pullAll");
    run_operation(
        app,
        operation,
        async move {
            let revision = inner.view_revision();
            // Run each repository in its own job so workers pull them in parallel and one failing
            // repository does not stop the rest.
            let results = futures::future::join_all(roots.iter().cloned().map(|root| {
                let inner = inner.clone();
                async move { (root.clone(), inner.work_as::<Vec<PullSummary>>(jobs::pull_all(vec![root]), 1).await) }
            }))
            .await;
            let mut summaries = Vec::new();
            let mut failures: Vec<(String, String)> = Vec::new();
            for (root, result) in results {
                match result {
                    Ok(items) => summaries.extend(items),
                    Err(error) => failures.push((root, error)),
                }
            }
            wait_metadata(&inner).await;
            reload(inner.clone()).await?;
            // Every repository failed or was asked to stop: that is the result, not a report.
            if summaries.is_empty()
                && let Some((_, error)) = failures.first()
            {
                return Err(if failures.len() == 1 {
                    error.clone()
                } else {
                    failures.iter().map(|(root, error)| format!("{}: {error}", inner.label(root))).collect::<Vec<_>>().join("\n")
                });
            }
            let stopped = kapygit_core::Error::Cancelled.to_string();
            let halted = failures.iter().any(|(_, error)| *error == stopped);
            failures.retain(|(_, error)| *error != stopped);
            let moved = summaries.iter().any(|summary| !summary.updated.is_empty() || !summary.created.is_empty() || !summary.skipped.is_empty());
            if !moved && failures.is_empty() {
                // Nothing changed: a line says it, no dialog to close.
                if halted {
                    return Err(stopped);
                }
                let branches: usize = summaries.iter().map(|summary| summary.up_to_date).sum();
                inner.notify(&t!("Pull all: {0} repo, {1} nhánh đều đã mới nhất", summaries.len(), branches), NoticeLevel::Success);
                return Ok(());
            }
            if revision == inner.view_revision() {
                let skipped = summaries.iter().any(|summary| !summary.skipped.is_empty()) || !failures.is_empty();
                let title = if halted {
                    t!("PULL ALL · ĐÃ DỪNG GIỮA CHỪNG")
                } else if skipped {
                    t!("PULL ALL · CÓ NHÁNH BỊ BỎ QUA")
                } else {
                    t!("PULL ALL HOÀN TẤT")
                };
                let mut body = pull_all_report(&inner, &summaries);
                for (root, error) in &failures {
                    if !body.is_empty() {
                        body.push_str("\n\n");
                    }
                    body.push_str(&format!("{}\n  ! {error}", inner.label(root)));
                }
                inner.message(&title, &body);
            }
            Ok(())
        },
        return_to,
        true,
    )
    .await;
}

/// One block per repository: fast-forwarded, created, unchanged, then skipped branches with why.
fn pull_all_report(app: &Shared, summaries: &[PullSummary]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for summary in summaries {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(app.label(&summary.root));
        for pulled in &summary.updated {
            lines.push(t!("  ↓ {0}  thêm {1} commit ← {2}", pulled.branch, pulled.commits, pulled.upstream));
        }
        for pulled in &summary.created {
            lines.push(t!("  + {0}  nhánh mới ← {1}", pulled.branch, pulled.upstream));
        }
        let mut quiet = Vec::new();
        if summary.up_to_date > 0 {
            quiet.push(t!("{0} nhánh đã mới nhất", summary.up_to_date));
        }
        if !summary.ahead.is_empty() {
            quiet.push(t!("giữ commit local: {0}", summary.ahead.join(", ")));
        }
        if quiet.is_empty() && summary.updated.is_empty() && summary.created.is_empty() && summary.skipped.is_empty() {
            quiet.push(t!("không có nhánh nào theo dõi remote"));
        }
        if !quiet.is_empty() {
            lines.push(format!("  = {}", quiet.join(" · ")));
        }
        for skipped in &summary.skipped {
            lines.push(t!("  ! {0}: {1}", skipped.branch, skipped.reason));
        }
    }
    if summaries.iter().any(|summary| !summary.skipped.is_empty()) {
        lines.push(String::new());
        lines.push(t!("Nhánh bị bỏ qua được giữ nguyên."));
        lines.push(t!("Nhánh phân kỳ: chọn nhánh rồi Pull branch để rebase hoặc merge."));
    }
    lines.join("\n")
}

pub async fn pull_all_graph(app: &Shared) {
    let Some(browser) = app.graph() else { return };
    let root = browser.borrow().data.root.to_string_lossy().into_owned();
    let reload: Reload = {
        let browser = browser.clone();
        Rc::new(move |app: Shared| {
            let browser = browser.clone();
            Box::pin(async move { reload_graph(&app, &browser, None).await })
        })
    };
    pull_all(app, vec![root], reload, Some(ReturnTo::Graph)).await;
}

/// The checked repositories, or the current one when none is checked.
pub async fn pull_all_workspace(app: &Shared) {
    let roots: Vec<String> = {
        let s = app.s.borrow();
        let checked: Vec<String> = s.config.repos.iter().filter(|root| s.checked.contains(*root)).cloned().collect();
        if checked.is_empty() { app.current().into_iter().collect() } else { checked }
    };
    let reload: Reload = Rc::new(|app: Shared| Box::pin(async move { refresh_stale(&app).await }));
    pull_all(app, roots, reload, None).await;
}

pub async fn transfer_graph_branch(app: &Shared, kind: TransferKind) {
    let Some(browser) = app.graph() else { return };
    let parent = app.modal();
    let id = if kind == TransferKind::Pull { "branch.pull" } else { "branch.push" };
    let reason = disabled_reason(App::find_action(id), &app.action_state(Some("graph")));
    if !reason.is_empty() {
        browser.borrow_mut().notice = reason;
        return;
    }
    let root = browser.borrow().data.root.to_string_lossy().into_owned();
    let Some(picked) = browser.borrow_mut().selected_branch().branch else { return };
    let branch = BranchSelection { name: picked.name.clone(), sha: picked.sha.clone() };
    let reload: Reload = {
        let browser = browser.clone();
        Rc::new(move |app: Shared| {
            let browser = browser.clone();
            Box::pin(async move { reload_graph(&app, &browser, None).await })
        })
    };
    let name = if kind == TransferKind::Pull { "pull" } else { "push" };
    let flow_app = app.clone();
    run(
        app,
        t!("Chuẩn bị {0} · {1}", name, branch.name),
        async move { transfer_branch(&flow_app, kind, root, branch, parent, reload, Some(ReturnTo::Graph)).await },
        Some(ReturnTo::Graph),
        false,
    )
    .await;
}

pub fn choose_graph_tag(app: &Shared, delete: bool) {
    let Some(browser) = app.graph() else { return };
    let selected = browser.borrow().selected_commit().map(|c| c.sha.clone());
    let tags: Vec<GraphTag> = browser.borrow().data.tags.iter().filter(|tag| Some(&tag.sha) == selected.as_ref()).cloned().collect();
    if tags.is_empty() {
        browser.borrow_mut().notice = t!("Commit đang chọn chưa có tag. Nhấn c để tạo tag.");
        return;
    }
    let root = browser.borrow().data.root.to_string_lossy().into_owned();
    let menu = tags
        .into_iter()
        .map(|tag| {
            let root = root.clone();
            let label = format!("{} · {} · {}", tag.name, tag.kind.as_str(), &tag.sha[..8]);
            MenuItem::new(
                label,
                act(move |app| {
                    let (root, tag) = (root.clone(), tag.clone());
                    async move { select_graph_tag(&app, root, tag, delete).await }
                }),
            )
            .glyph(Glyph::Tag)
        })
        .collect();
    let title = t!("{0} · chọn tag", if delete { t!("XÓA TAG LOCAL") } else { "PUSH TAG".into() });
    app.set_modal(Some(modal(Modal { title, kind: Some(ModalKind::Menu), back_to_graph: true, menu, ..Modal::default() })));
}

async fn select_graph_tag(app: &Shared, root: String, tag: GraphTag, delete: bool) -> R {
    let revision = app.view_revision();
    let selection = TagSelection { name: tag.name.clone(), object_sha: tag.object_sha.clone() };
    if delete {
        let action_root = root.clone();
        app.set_modal(Some(modal(Modal {
            title: t!("XÓA TAG LOCAL"),
            back_to_graph: true,
            confirm: true,
            primary: Some(t!("Xóa")),
            danger: Some(true),
            done: Some(t!("Đã xóa tag local {0}", tag.name)),
            lines: vec![
                format!("Repo: {}", app.label(&root)),
                format!("Tag: {}", tag.name),
                format!("Commit: {}", tag.sha),
                String::new(),
                t!("Chỉ xóa tag local. Tag trên remote được giữ nguyên."),
            ],
            action: Some(act(move |app| {
                let task = editing::tag_delete(&action_root, selection.clone());
                async move { apply_graph_tag(&app, task).await }
            })),
            ..Modal::default()
        })));
        return Ok(());
    }
    let flow_app = app.clone();
    run(
        app,
        t!("Đọc remote"),
        async move {
            let app = flow_app;
            let remotes = app.work_as::<Vec<TagRemote>>(editing::tag_remotes(&root), 1).await?;
            if revision != app.view_revision() {
                return Ok(());
            }
            if remotes.is_empty() {
                app.set_modal(Some(modal(Modal {
                    title: "PUSH TAG".into(),
                    back_to_graph: true,
                    lines: vec![t!("Repo chưa có remote. Cấu hình remote bằng git remote add trước khi push tag.")],
                    ..Modal::default()
                })));
                return Ok(());
            }
            let menu = remotes
                .into_iter()
                .map(|remote| {
                    let (root, tag, selection) = (root.clone(), tag.clone(), selection.clone());
                    let label = remote.name.clone();
                    MenuItem::new(
                        label,
                        act(move |app| {
                            let (root, tag, selection, remote) = (root.clone(), tag.clone(), selection.clone(), remote.clone());
                            let mut lines = vec![
                                format!("Repo: {}", app.label(&root)),
                                format!("Tag: {}", tag.name),
                                format!("Commit: {}", tag.sha),
                                format!("Remote: {}", remote.name),
                            ];
                            lines.extend(remote.urls.iter().map(|url| t!("Đích push: {0}", url)));
                            lines.push(String::new());
                            lines.push(t!("Chỉ gửi tag này. Không force, không push branch hoặc các tag khác."));
                            let remote_name = remote.name.clone();
                            app.set_modal(Some(modal(Modal {
                                title: "PUSH TAG".into(),
                                back_to_graph: true,
                                confirm: true,
                                primary: Some("Push".into()),
                                done: Some(t!("Đã push tag {0} → {1}", tag.name, remote.name)),
                                lines,
                                action: Some(act(move |app| {
                                    let task = editing::tag_push(&root, selection.clone(), &remote_name);
                                    async move { apply_graph_tag(&app, task).await }
                                })),
                                ..Modal::default()
                            })));
                            async { Ok(()) }
                        }),
                    )
                    .glyph(Glyph::Remote)
                })
                .collect();
            app.set_modal(Some(modal(Modal {
                title: t!("PUSH {0} · chọn remote", tag.name),
                kind: Some(ModalKind::Menu),
                back_to_graph: true,
                menu,
                ..Modal::default()
            })));
            Ok(())
        },
        Some(ReturnTo::Graph),
        false,
    )
    .await;
    Ok(())
}

pub async fn transfer_workspace_branch(app: &Shared, kind: TransferKind) {
    let root = app.current();
    let name = if app.s.borrow().pane == 1 {
        app.branches().get(app.s.borrow().branch_cursor).map(|b| b.name.clone())
    } else {
        root.as_ref().and_then(|r| app.s.borrow().snapshots.get(r).map(|s| s.branch.clone()))
    };
    let parent = app.modal();
    let label = if kind == TransferKind::Pull { "pull" } else { "push" };
    let (Some(root), Some(name)) = (root, name) else {
        app.message(&label.to_uppercase(), &t!("Chọn repo và branch local trước."));
        return;
    };
    let flow_app = app.clone();
    let title = t!("Chuẩn bị {0} · {1}", label, name);
    run(
        app,
        title,
        async move {
            let app = flow_app;
            let state = app.work_as::<RepoStatus>(jobs::fresh_status(&root), 1).await?;
            let Some(branch) = state.branches.iter().find(|b| b.name == name) else { return Err(t!("Branch không còn tồn tại. Tải lại Workspace.")) };
            if kind == TransferKind::Push && is_protected_branch(&branch.name, &app.protected()) {
                return Err(t!("main/master và nhánh bảo vệ chỉ xem/pull, không được push."));
            }
            let selection = BranchSelection { name: branch.name.clone(), sha: branch.sha.clone() };
            let reload: Reload = Rc::new(|app: Shared| Box::pin(async move { refresh_stale(&app).await }));
            transfer_branch(&app, kind, root, selection, parent, reload, None).await
        },
        None,
        false,
    )
    .await;
}

/// The commit page opens as soon as the commit is read (usually already cached: Branch reads the
/// selected commit ahead), and the first file's diff fills in after. A read-only page: keys keep
/// working meanwhile and no status pass follows.
pub async fn load_commit(app: &Shared, root: String, sha: String) {
    let revision = app.view_revision();
    let parent = app.modal();
    let flow_app = app.clone();
    run_read(app, t!("Đọc commit {0}", sha.chars().take(8).collect::<String>()), async move {
        let app = flow_app;
        let data = app.work_as::<CommitData>(editing::commit(&root, &sha), 1).await?;
        if revision != app.view_revision() {
            return Ok(());
        }
        let browser = Rc::new(RefCell::new(CommitBrowser::new(data.clone())));
        if !data.files.is_empty() {
            browser.borrow_mut().loading = Some((0, Loading::start()));
        }
        {
            let mut s = app.s.borrow_mut();
            s.comparison = None;
            s.commit = Some(browser.clone());
            s.modal = Some(modal(Modal { title: "COMMIT".into(), kind: Some(ModalKind::Commit), parent, ..Modal::default() }));
        }
        app.render();
        if !data.files.is_empty() {
            let diff = app.work_as::<FileDiff>(editing::diff(&root, &sha, 0, false), 1).await;
            let mut browser = browser.borrow_mut();
            // Another file was opened meanwhile: that one stays.
            if browser.loading.is_some_and(|(index, _)| index == 0) {
                match diff {
                    Ok(diff) => browser.load(0, diff),
                    Err(error) => browser.fail(0, &error),
                }
            }
        }
        Ok(())
    })
    .await;
}

/// Reads the diff of file `index` into the commit page. The list stays usable meanwhile; when
/// several files are opened in a row, the last one asked for is the one shown.
pub async fn load_commit_file(app: &Shared, index: usize) {
    let Some(browser) = app.commit_browser() else { return };
    let mark = Loading::start();
    let (root, sha, word, name) = {
        let mut b = browser.borrow_mut();
        b.loading = Some((index, mark));
        let name = b.data.files.get(index).map(|file| file.path.clone()).unwrap_or_default();
        (b.data.root.to_string_lossy().into_owned(), b.data.sha.clone(), b.word, name)
    };
    let comparison = app.s.borrow().comparison.clone();
    let flow_app = app.clone();
    run_read(app, t!("Đọc diff · {0}", safe(&name)), async move {
        let task = match comparison {
            Some(comparison) => editing::compare_diff(&root, comparison, index, word),
            None => editing::diff(&root, &sha, index, word),
        };
        let diff = flow_app.work_as::<FileDiff>(task, 1).await;
        let mut browser = browser.borrow_mut();
        if browser.loading == Some((index, mark)) {
            match diff {
                Ok(diff) => browser.load(index, diff),
                Err(error) => browser.fail(index, &error),
            }
        }
        Ok(())
    })
    .await;
}

/// Each remote's tags, read in the background (network) after the local list is shown. Opening
/// the page reuses a list read in the last minute (`fresh` false); reload, push and delete ask
/// the network again.
pub fn load_tag_remotes(app: &Shared, browser: &Rc<RefCell<InspectBrowser>>, root: &str, fresh: bool) {
    browser.borrow_mut().remote_tags = None;
    let (inner, browser, root) = (app.clone(), browser.clone(), root.to_string());
    runtime::spawn(async move {
        let remotes = inner.work_as::<Vec<kapygit_core::git::refs::RemoteTags>>(editing::tag_remote_status(&root, fresh), 0).await.unwrap_or_default();
        browser.borrow_mut().remote_tags = Some(remotes);
        inner.render();
    });
}

/// The Stash tab: the current repository's stashes as a main page.
pub async fn open_stash_page(app: &Shared) {
    let Some(root) = app.current() else { return };
    open_inspect_page(app, InspectKind::Stash, Some(root), Some(Page::Stash)).await;
}

/// The Tag tab: the current repository's tags, versions and remotes as a main page.
pub async fn open_tags_page(app: &Shared) {
    let Some(root) = app.current() else { return };
    open_inspect_page(app, InspectKind::Tags, Some(root), Some(Page::Tags)).await;
}

pub async fn open_inspect(app: &Shared, view: InspectKind, root: Option<String>) {
    open_inspect_page(app, view, root, None).await;
}

async fn open_inspect_page(app: &Shared, view: InspectKind, root: Option<String>, main_page: Option<Page>) {
    let root = root.or_else(|| app.graph().map(|g| g.borrow().data.root.to_string_lossy().into_owned())).or_else(|| app.current());
    let Some(root) = root else { return };
    let revision = app.bump_revision();
    let parent = app.modal();
    // The page opens at once with an empty list; the items fill in when Git answers.
    let empty = InspectData {
        root: std::path::PathBuf::from(&root),
        kind: view,
        items: Vec::new(),
        read_at: String::new(),
        branch: String::new(),
        working: Vec::new(),
    };
    let browser = Rc::new(RefCell::new(InspectBrowser::new(empty)));
    let loading = inspect_loading(&browser);
    let parent = if main_page.is_some() { None } else { parent };
    let page = modal(Modal {
        title: inspect_title(view).into(),
        kind: Some(ModalKind::Inspect),
        parent: parent.clone(),
        browser: Some(browser.clone()),
        main_page,
        ..Modal::default()
    });
    {
        let mut s = app.s.borrow_mut();
        s.inspect = Some(browser.clone());
        s.navigation.reset(parent.clone());
        s.navigation.push(page.clone());
        s.modal = Some(page);
    }
    app.render();
    let flow_app = app.clone();
    run_read(app, t!("Đọc {0} · {1}", inspect_title(view).to_lowercase(), app.label(&root)), async move {
        let _loading = loading;
        let app = flow_app;
        let data = app.work_as::<InspectData>(editing::inspect(&root, view), 1);
        let data = match data.await {
            Ok(data) => data,
            Err(error) => {
                // Back to where the page was opened from, so the error is not shown over an empty list.
                if revision == app.view_revision() {
                    app.s.borrow_mut().modal = parent.clone();
                }
                return Err(error);
            }
        };
        if revision != app.view_revision() {
            return Ok(());
        }
        browser.borrow_mut().replace(data);
        if view == InspectKind::Tags {
            load_tag_remotes(&app, &browser, &root, false);
        }
        Ok(())
    })
    .await;
}

pub fn ask_value(app: &Shared, label: &str, value: &str, accept: Accept) {
    app.set_prompt(Some(Prompt { accept: Some(accept), ..prompt("tool-value", label, value) }));
}
pub fn child_menu(app: &Shared, title: &str, menu: Vec<MenuItem>) {
    let parent = app.modal();
    app.set_modal(Some(modal(Modal { title: title.into(), kind: Some(ModalKind::Menu), parent, menu, ..Modal::default() })));
}

/// Every write: preview lines, an explicit primary button, then the action. `destination`
/// `None` keeps the current modal; `Some(None)` closes to the page.
#[allow(clippy::too_many_arguments)]
pub fn confirm_action(
    app: &Shared,
    title: &str,
    lines: Vec<String>,
    action: Act,
    destination: Option<Option<ModalRef>>,
    primary: Option<String>,
    danger: Option<bool>,
    done: Option<String>,
) {
    let parent = app.modal();
    let destination = destination.unwrap_or_else(|| parent.clone());
    let wrapped = act(move |app| {
        let (action, destination) = (action.clone(), destination.clone());
        async move {
            let revision = app.view_revision();
            action(app.clone()).await?;
            if revision == app.view_revision() {
                app.set_modal(destination);
            }
            Ok(())
        }
    });
    app.set_modal(Some(modal(Modal { title: title.into(), lines, parent, confirm: true, primary, danger, done, action: Some(wrapped), ..Modal::default() })));
}

fn operation_name(operation: &GitOperation) -> &'static str {
    use GitOperation::*;
    match operation {
        Stage { .. } => "stage",
        Unstage { .. } => "unstage",
        Commit { .. } => "commit",
        StashSave { .. } => "stashSave",
        StashApply { .. } => "stashApply",
        StashPop { .. } => "stashPop",
        StashDrop { .. } => "stashDrop",
        StashBranch { .. } => "stashBranch",
        CherryPick { .. } => "cherryPick",
        Revert { .. } => "revert",
        Rebase { .. } => "rebase",
        Merge { .. } => "merge",
        Squash { .. } => "squash",
        Fixup { .. } => "fixup",
        Continue => "continue",
        Abort => "abort",
        Skip => "skip",
        BisectGood => "bisectGood",
        BisectBad => "bisectBad",
        BisectSkip => "bisectSkip",
        BisectReset => "bisectReset",
        BisectStart { .. } => "bisectStart",
        WorktreeAdd { .. } => "worktreeAdd",
        WorktreeRemove { .. } => "worktreeRemove",
        SubmoduleUpdate { .. } => "submoduleUpdate",
        StageHunk { .. } => "stageHunk",
        StageLines { .. } => "stageLines",
        Checkout { .. } => "checkout",
        SetUpstream { .. } => "setUpstream",
        Reword { .. } => "reword",
        Drop { .. } => "drop",
        MoveUp { .. } => "moveUp",
        MoveDown { .. } => "moveDown",
        Reset { .. } => "reset",
        Discard { .. } => "discard",
        Ignore { .. } => "ignore",
        Resolve { .. } => "resolve",
        StashRename { .. } => "stashRename",
    }
}

/// The verb on a Git workflow's confirm button.
pub fn operation_verb(operation: &GitOperation) -> String {
    match operation_name(operation) {
        "stage" | "stageHunk" | "stageLines" => "Stage".into(),
        "unstage" => "Unstage".into(),
        "commit" => "Commit".into(),
        "stashSave" => "Stash".into(),
        "stashApply" => "Apply".into(),
        "stashPop" => "Pop".into(),
        "stashDrop" | "worktreeRemove" => t!("Xóa"),
        "cherryPick" => "Cherry-pick".into(),
        "revert" => "Revert".into(),
        "rebase" => "Rebase".into(),
        "merge" => "Merge".into(),
        "squash" => "Squash".into(),
        "fixup" => "Fixup".into(),
        "continue" => t!("Tiếp tục"),
        "abort" => "Abort".into(),
        "skip" => "Skip".into(),
        "worktreeAdd" | "stashBranch" => t!("Tạo"),
        "submoduleUpdate" => t!("Cập nhật"),
        "checkout" => "Checkout".into(),
        "setUpstream" | "ignore" | "resolve" => t!("Lưu"),
        "reword" | "stashRename" => t!("Đổi"),
        "drop" => "Drop".into(),
        "moveUp" | "moveDown" => t!("Đổi chỗ"),
        "reset" => "Reset".into(),
        "discard" => t!("Bỏ thay đổi"),
        _ => "Bisect".into(),
    }
}

pub async fn preview_operation(app: &Shared, operation: GitOperation, root: String) {
    let revision = app.view_revision();
    let owner = owner_page(app);
    let flow_app = app.clone();
    run(
        app,
        t!("Chuẩn bị {0}", operation_verb(&operation).to_lowercase()),
        async move {
            let app = flow_app;
            let plan = app.work_as::<OperationPlan>(editing::operation_plan(&root, operation.clone(), app.protected()), 1).await?;
            if revision != app.view_revision() {
                return Ok(());
            }
            let lines = plan.lines.clone();
            let action_owner = owner.clone();
            let action_root = root.clone();
            let label = operation.label();
            let danger = matches!(operation_name(&operation), "stashDrop" | "abort" | "worktreeRemove" | "skip" | "drop" | "reset" | "discard");
            let follow = operation.clone();
            confirm_action(
                &app,
                &format!("GIT · {}", label.to_uppercase()),
                lines,
                act(move |app| {
                    let (root, plan, owner, operation) = (action_root.clone(), plan.clone(), action_owner.clone(), follow.clone());
                    async move {
                        app.work(editing::operation_apply(&root, plan, app.protected())).await?;
                        reload_after_operation(&app, owner.as_ref(), &root).await?;
                        after_merge_step(&app, owner, root, &operation);
                        Ok(())
                    }
                }),
                Some(owner),
                Some(operation_verb(&operation)),
                Some(danger),
                Some(t!("Hoàn tất: {0}", label)),
            );
            Ok(())
        },
        None,
        false,
    )
    .await;
}

/// What to put in a new stash, then its name (suggested from the branch and the files). `staged`
/// is `None` when the caller does not know (the Stash page): the staged-only choice is offered
/// and its preview refuses an empty index.
pub fn stash_save_menu(app: &Shared, root: String, branch: &str, files: &[String], checked: Vec<String>, staged: Option<bool>) {
    use kapygit_core::git::operations::StashMode;
    let mut choices: Vec<(String, StashMode)> =
        vec![(t!("Lưu tất cả thay đổi (kèm file mới)"), StashMode::All), (t!("Lưu tất cả, giữ phần đã stage trong working tree"), StashMode::KeepIndex)];
    if staged != Some(false) {
        choices.push((t!("Chỉ lưu phần đã stage"), StashMode::Staged));
    }
    if !checked.is_empty() {
        choices.push((t!("Chỉ lưu {0} file đã chọn", checked.len()), StashMode::Paths(checked.clone())));
    }
    let shown: Vec<String> = match choices.iter().find(|(_, mode)| matches!(mode, StashMode::Paths(_))) {
        Some(_) => checked.clone(),
        None => files.to_vec(),
    };
    let suggestion = stash_name(branch, &shown);
    let menu = choices
        .into_iter()
        .map(|(label, mode)| {
            let (root, suggestion) = (root.clone(), if matches!(mode, StashMode::Paths(_)) { stash_name(branch, &checked) } else { suggestion.clone() });
            MenuItem::new(
                label,
                act(move |app| {
                    let (root, mode, suggestion) = (root.clone(), mode.clone(), suggestion.clone());
                    async move {
                        ask_value(
                            &app,
                            &t!("Tên stash:"),
                            &suggestion,
                            accept(move |app, message| {
                                let (root, mode) = (root.clone(), mode.clone());
                                async move {
                                    preview_operation(&app, GitOperation::StashSave { message, mode }, root).await;
                                    Ok(())
                                }
                            }),
                        );
                        Ok(())
                    }
                }),
            )
            .glyph(Glyph::Stash)
        })
        .collect();
    child_menu(app, &t!("STASH · lưu gì?"), menu);
}

/// `Z` in Workspace and `s` on the Stash page: every change, new files included, under the name
/// [`stash_name`] gives, behind the usual preview and confirmation (no menu, no name prompt).
/// Without `files` the work tree is read first; a clean one says so instead of a dialog.
pub async fn quick_stash(app: &Shared, root: String, branch: Option<String>, files: Option<Vec<String>>) {
    let inner = app.clone();
    run_read(app, t!("Đọc thay đổi · {0}", app.label(&root)), async move {
        let app = inner;
        let files = match files {
            Some(files) => files,
            None => app.work_as::<Vec<String>>(editing::working_paths(&root), 1).await?,
        };
        if files.is_empty() {
            app.notify(&t!("Working tree sạch: không có gì để stash."), NoticeLevel::Info);
            return Ok(());
        }
        let branch = match branch {
            Some(branch) => branch,
            None => app.s.borrow().snapshots.get(&root).map(|s| s.branch.clone()).unwrap_or_default(),
        };
        let message = stash_name(&branch, &files);
        preview_operation(&app, GitOperation::StashSave { message, mode: kapygit_core::git::operations::StashMode::All }, root).await;
        Ok(())
    })
    .await;
}

/// `K` in Workspace: the commit message prompt for the current repository, with what the commit
/// takes in already read (a clean work tree says so instead).
pub async fn quick_commit(app: &Shared, root: String) {
    let inner = app.clone();
    run_read(app, t!("Đọc thay đổi · {0}", app.label(&root)), async move {
        let app = inner;
        let context = app.work_as::<CommitContext>(editing::commit_context(&root), 1).await?;
        if context.files.is_empty() {
            app.notify(&t!("Working tree sạch: không có gì để commit."), NoticeLevel::Info);
            return Ok(());
        }
        let (branch, staged) = (context.branch.clone(), context.staged);
        open_commit_prompt(&app, root, &branch, staged, Some(context));
        Ok(())
    })
    .await;
}

/// `WIP dev: a.rs, b.rs +3`: a stash name that says where and what.
fn stash_name(branch: &str, files: &[String]) -> String {
    let names: Vec<&str> = files.iter().take(2).map(|path| path.rsplit(['/', '\\']).next().unwrap_or(path)).collect();
    let more = if files.len() > 2 { format!(" +{}", files.len() - 2) } else { String::new() };
    match (branch.is_empty(), names.is_empty()) {
        (true, true) => "WIP".to_string(),
        (false, true) => format!("WIP {branch}"),
        (true, false) => format!("WIP: {}{more}", names.join(", ")),
        (false, false) => format!("WIP {branch}: {}{more}", names.join(", ")),
    }
}

/// `c` in the working tree: the message prompt opens at once, prefilled from the branch name
/// (`feature/ABC-12` → `ABC-12: `); ↑↓ recall recent subjects once the worker has read them.
pub fn ask_commit_message(app: &Shared, root: String, branch: &str, staged: bool) {
    open_commit_prompt(app, root, branch, staged, None);
}

/// The commit message prompt; `context` when the caller already read it.
fn open_commit_prompt(app: &Shared, root: String, branch: &str, staged: bool, context: Option<CommitContext>) {
    let r = root.clone();
    let accept = accept(move |app, message| {
        let root = r.clone();
        async move {
            commit_menu(&app, root, message, staged);
            Ok(())
        }
    });
    let start = kapygit_core::git::operations::commit_prefix(branch);
    let prompt_ref = {
        app.set_prompt(Some(Prompt { accept: Some(accept), root: Some(root.clone()), ..prompt("commit-message", t!("Message commit:"), start) }));
        app.prompt()
    };
    app.render();
    let inner = app.clone();
    runtime::spawn(async move {
        // What the commit takes in and a suggested subject; ↑ recalls the suggestion first, then
        // the recent subjects.
        let context = match context {
            Some(context) => Ok(context),
            None => inner.work_as::<CommitContext>(editing::commit_context(&root), 1).await,
        };
        if let Ok(context) = context
            && let Some(prompt_ref) = prompt_ref.filter(|p| inner.prompt().is_some_and(|current| Rc::ptr_eq(&current, p)))
        {
            let mut history: Vec<String> = Vec::new();
            if !context.suggestion.is_empty() {
                history.push(context.suggestion.clone());
            }
            history.extend(context.recent.iter().filter(|subject| **subject != context.suggestion).cloned());
            let mut p = prompt_ref.borrow_mut();
            p.history = history;
            p.commit = Some(context);
            drop(p);
            inner.render();
        }
    });
}

/// After the message: commit, commit and push, or amend; with nothing staged the first two
/// stage everything first (the preview lists what that takes in).
fn commit_menu(app: &Shared, root: String, message: String, staged: bool) {
    let commit = |all: bool, amend: bool| GitOperation::Commit { message: message.clone(), all, amend };
    let entries: Vec<(String, GitOperation, bool)> = if staged {
        vec![
            (t!("Commit phần đã stage"), commit(false, false), false),
            (t!("Commit & Push"), commit(false, false), true),
            (t!("Sửa commit cuối (amend) bằng message này"), commit(false, true), false),
        ]
    } else {
        vec![
            (t!("Stage tất cả rồi commit"), commit(true, false), false),
            (t!("Stage tất cả rồi Commit & Push"), commit(true, false), true),
            (t!("Chỉ sửa message commit cuối (amend)"), commit(false, true), false),
        ]
    };
    let menu = entries
        .into_iter()
        .map(|(label, operation, push)| {
            let root = root.clone();
            let glyph = menu::operation_glyph(&operation);
            MenuItem::new(
                label,
                act(move |app| {
                    let (operation, root) = (operation.clone(), root.clone());
                    async move {
                        if push {
                            preview_commit_push(&app, operation, root).await;
                        } else {
                            preview_operation(&app, operation, root).await;
                        }
                        Ok(())
                    }
                }),
            )
            .glyph(glyph)
        })
        .collect();
    let parent = app.modal();
    let title = if staged { t!("COMMIT · đã có nội dung staged") } else { t!("COMMIT · chưa stage gì") };
    app.set_modal(Some(modal(Modal { title, kind: Some(ModalKind::Menu), parent, menu, ..Modal::default() })));
}

/// Commit, then push the new HEAD, behind one confirmation that shows both: the commit preview and
/// the push destination (its upstream, else the only remote or `origin`). After the commit the
/// push is planned again for the new HEAD and must go to the same remote, branch and URL.
pub async fn preview_commit_push(app: &Shared, operation: GitOperation, root: String) {
    let GitOperation::Commit { message, all, .. } = operation else { return };
    let revision = app.view_revision();
    let owner = owner_page(app);
    let flow_app = app.clone();
    run(
        app,
        t!("Chuẩn bị commit và push"),
        async move {
            let app = flow_app;
            let plan = app.work_as::<CommitPushPlan>(editing::commit_push_plan(&root, &message, all, app.protected()), 1).await?;
            if revision != app.view_revision() {
                return Ok(());
            }
            let done = t!("Đã commit và push {0} → {1}", plan.push.request.branch.name, plan.push.remote);
            let (lines, action_root, action_owner) = (plan.lines.clone(), root.clone(), owner.clone());
            confirm_action(
                &app,
                &t!("GIT · COMMIT & PUSH"),
                lines,
                act(move |app| {
                    let (root, plan, owner) = (action_root.clone(), plan.clone(), action_owner.clone());
                    async move {
                        // A failed push keeps the commit: the pages show it either way.
                        let result = app.work(editing::commit_push_apply(&root, plan, app.protected())).await;
                        reload_after_operation(&app, owner.as_ref(), &root).await?;
                        result.map(|_| ())
                    }
                }),
                Some(owner),
                Some("Commit & Push".into()),
                Some(false),
                Some(done),
            );
            Ok(())
        },
        None,
        false,
    )
    .await;
}

/// The page a preview returns to: the first modal under any menus.
fn owner_page(app: &Shared) -> Option<ModalRef> {
    let mut owner = app.modal();
    while let Some(current) = owner.clone() {
        let next = {
            let c = current.borrow();
            if c.kind == Some(ModalKind::Menu) { c.parent.clone() } else { None }
        };
        match next {
            Some(next) => owner = Some(next),
            None => break,
        }
    }
    // A menu opened over the page itself (K in the Workspace) is not a page: back to the page.
    owner.filter(|page| page.borrow().kind != Some(ModalKind::Menu))
}

/// After a write: the inspector it came from and this repo's graph show the new state.
async fn reload_after_operation(app: &Shared, owner: Option<&ModalRef>, root: &str) -> R {
    if let Some(browser) = owner.and_then(|o| o.borrow().browser.clone()) {
        let kind = browser.borrow().data.kind;
        let data = app.work_as::<InspectData>(editing::inspect(root, kind), 1).await?;
        browser.borrow_mut().replace(data);
    }
    if let Some(graph) = app.graph().filter(|g| g.borrow().data.root.to_string_lossy() == root) {
        let (limit, file_path) = {
            let d = &graph.borrow().data;
            (d.limit, d.file_path.clone())
        };
        let data = app.work_as::<GraphData>(editing::graph(root, None, limit, file_path), 1).await?;
        graph.borrow_mut().replace(data, true);
    }
    Ok(())
}

/// A confirm dialog without an explicit button still names its action.
pub fn inferred_primary(title: &str) -> Option<String> {
    let upper = title.to_uppercase();
    if upper.starts_with("XÓA") || upper.starts_with("DELETE") || upper.starts_with("DROP") {
        Some(t!("Xóa"))
    } else if upper.starts_with("TẠO") || upper.starts_with("CREATE") {
        Some(t!("Tạo"))
    } else if upper.contains("PUSH") {
        Some("Push".into())
    } else if upper.contains("PULL") {
        Some("Pull".into())
    } else if upper.contains("MERGE") {
        Some("Merge".into())
    } else {
        None
    }
}

/// Gives the terminal to an external program and restores the TUI afterwards.
pub async fn with_external_terminal(app: &Shared, action: impl FnOnce() -> R) -> R {
    app.s.borrow_mut().external_active = true;
    crate::terminal::suspend(app);
    let result = action();
    crate::terminal::resume(app);
    {
        let mut s = app.s.borrow_mut();
        s.external_active = false;
        s.previous_screen.clear();
    }
    result
}

// ---- Command palette, menus and help ----------------------------------------------------------

/// Menu rows for actions: same keys, labels and blocked reasons as the footer and help.
pub fn action_items(
    app: &Shared,
    list: &[&'static Action],
    context: &'static str,
    parent: Option<ModalRef>,
    recent: &HashSet<String>,
    remember: bool,
) -> Vec<MenuItem> {
    let state = app.action_state(Some(context));
    list.iter()
        .map(|action| {
            let action: &'static Action = action;
            let reason = disabled_reason(action, &state);
            let key = app.effective_key(action);
            let label = format!(
                "{}{:<8} {}{}",
                if recent.contains(action.id) { "↺ " } else { "" },
                key,
                action.label(),
                if reason.is_empty() { String::new() } else { format!(" · {reason}") }
            );
            let entry = MenuEntry {
                glyph: menu::action_glyph(action.id),
                label: action.label().to_string(),
                shortcut: Some(key),
                note: (!reason.is_empty()).then(|| reason.clone()),
                recent: recent.contains(action.id),
            };
            let parent = parent.clone();
            MenuItem::command(
                label,
                entry,
                act(move |app| {
                    let parent = parent.clone();
                    async move {
                        app.set_modal(parent.clone());
                        let fresh = disabled_reason(action, &app.action_state(Some(context)));
                        if !fresh.is_empty() {
                            app.set_modal(Some(modal(Modal { title: action.label().into(), lines: vec![fresh], parent, ..Modal::default() })));
                            return Ok(());
                        }
                        if remember {
                            remember_command(&app, action.id);
                        }
                        let key = app.effective_key(action);
                        super::keys::press_key(&app, &key).await
                    }
                }),
            )
        })
        .collect()
}

pub fn remember_command(app: &Shared, id: &str) {
    let recent: Vec<String> = {
        let mut s = app.s.borrow_mut();
        let mut next = vec![id.to_string()];
        next.extend(s.recent_commands.iter().filter(|item| *item != id).cloned());
        next.truncate(RECENT_LIMIT);
        s.recent_commands = next.clone();
        next
    };
    let app = app.clone();
    runtime::spawn(async move {
        let result = persist(&app, move |current| {
            if current.recent_commands.clone().unwrap_or_default() == recent {
                Ok(current.clone())
            } else {
                Ok(Config { recent_commands: Some(recent.clone()), ..current.clone() })
            }
        })
        .await;
        if let Err(error) = result {
            app.log(&t!("Không lưu được lệnh gần đây: {0}", error_string(&error)), LogContext::action("storage").level(Level::Error));
        }
    });
}

/// Page and app commands go last so the palette opens on what this screen can do.
pub fn ordered_actions(context: Option<Context>, query: &str) -> Vec<&'static Action> {
    let Some(context) = context else { return Vec::new() };
    let list = context_actions(context, query);
    let global = |a: &&Action| a.id.starts_with("page.") || a.id.starts_with("app.");
    list.iter().filter(|a| !global(a)).copied().chain(list.iter().filter(|a| global(a)).copied()).collect()
}

fn static_context(context: Context) -> &'static str {
    context.name()
}

pub fn command_items(app: &Shared, context: Context, query: &str, parent: Option<ModalRef>) -> Vec<MenuItem> {
    let git_identity = context == Context::Settings && app.settings().is_some_and(|b| b.borrow().section == kapygit_tui::views::settings::Section::Git);
    let list: Vec<&'static Action> = ordered_actions(Some(context), query)
        .into_iter()
        .filter(|a| !["app.commands", "app.back"].contains(&a.id) && !(git_identity && a.id.starts_with("settings.")))
        .collect();
    let recent_ids = app.s.borrow().recent_commands.clone();
    let recent: Vec<&'static Action> =
        if query.is_empty() { recent_ids.iter().filter_map(|id| list.iter().find(|a| a.id == id).copied()).collect() } else { Vec::new() };
    let ids: HashSet<String> = recent.iter().map(|a| a.id.to_string()).collect();
    let mut ordered = recent.clone();
    ordered.extend(list.iter().filter(|a| !ids.contains(a.id)).copied());
    let mut items = action_items(app, &ordered, static_context(context), parent.clone(), &ids, true);
    if !query.trim().is_empty() && matches!(context, Context::Workspace | Context::Graph) {
        items.extend(repo_items(app, query, context, parent));
    }
    items
}

pub fn repo_items(app: &Shared, query: &str, context: Context, parent: Option<ModalRef>) -> Vec<MenuItem> {
    let repos = app.config().repos.clone();
    app.repo_matches(query)
        .into_iter()
        .take(20)
        .map(|index| {
            let root = repos[index].clone();
            let label = format!("{:<8} {} · {}", "repo", app.label(&root), short_path(&root, 60, &home()));
            let entry = MenuEntry {
                glyph: Some(Glyph::Repo),
                label: format!("{} · {}", app.label(&root), short_path(&root, 60, &home())),
                shortcut: Some("repo".into()),
                ..Default::default()
            };
            let parent = parent.clone();
            MenuItem::command(
                label,
                entry,
                act(move |app| {
                    let (root, parent) = (root.clone(), parent.clone());
                    async move {
                        app.set_modal(parent);
                        if context == Context::Graph {
                            switch_graph_repo(&app, root).await;
                        } else {
                            app.move_repo_cursor(index);
                        }
                        Ok(())
                    }
                }),
            )
        })
        .collect()
}

pub fn home() -> String {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()
}

pub const REPO_MENU: [&str; 12] = [
    "repo.merge",
    "repo.sync",
    "repo.connection",
    "repo.info",
    "repo.graph",
    "repo.openFolder",
    "repo.rename",
    "repo.edit",
    "repo.logs",
    "repo.remove",
    "repo.pull",
    "repo.push",
];

/// Keys first, then notes only this screen needs.
pub fn help_lines(app: &Shared, context: Option<Context>, notes: &[String]) -> Vec<String> {
    let mut lines: Vec<String> = ordered_actions(context, "").into_iter().map(|a| format!("{:<8} {}", app.effective_key(a), a.label())).collect();
    if !notes.is_empty() {
        lines.push(String::new());
        lines.push(t!("GHI CHÚ"));
        lines.extend(notes.iter().cloned());
    }
    lines
}

/// Lower case without Vietnamese marks, so "xoa" finds "Xóa" and "dong" finds "Đóng".
pub fn fold_marks(text: &str) -> String {
    const GROUPS: [(&str, char); 7] =
        [("àáảãạăằắẳẵặâầấẩẫậ", 'a'), ("èéẻẽẹêềếểễệ", 'e'), ("ìíỉĩị", 'i'), ("òóỏõọôồốổỗộơờớởỡợ", 'o'), ("ùúủũụưừứửữự", 'u'), ("ỳýỷỹỵ", 'y'), ("đ", 'd')];
    text.chars().flat_map(char::to_lowercase).map(|c| GROUPS.iter().find(|(marked, _)| marked.contains(c)).map(|(_, plain)| *plain).unwrap_or(c)).collect()
}

/// The lines of a help list (from [`help_lines`]) that contain `query`, ignoring case and marks.
/// Keys and notes both match; the notes keep their heading when one of them does.
pub fn filter_help(lines: &[String], query: &str) -> Vec<String> {
    let query = fold_marks(query.trim());
    if query.is_empty() {
        return lines.to_vec();
    }
    let split = lines.iter().position(String::is_empty).unwrap_or(lines.len());
    let matches = |line: &&String| !line.is_empty() && fold_marks(line).contains(&query);
    let mut kept: Vec<String> = lines[..split].iter().filter(matches).cloned().collect();
    let notes: Vec<String> = lines[split..].iter().skip(2).filter(matches).cloned().collect();
    if !notes.is_empty() {
        if !kept.is_empty() {
            kept.push(String::new());
        }
        kept.push(t!("GHI CHÚ"));
        kept.extend(notes);
    }
    if kept.is_empty() {
        kept.push(t!("Không có phím tắt nào khớp."));
    }
    kept
}

pub fn workspace_notes() -> Vec<String> {
    vec![
        t!("Space bật/tắt repo trong batch hoặc nhánh nguồn; v chọn/bỏ tất cả trong cột."),
        t!("Enter: Repo overview, Esc về danh sách repo. Chuột trái chọn, phải quay lại, nhấp đúp để mở."),
        t!("m merge repo hiện tại, b các repo đã tích, B toàn bộ danh sách; luôn có preview và cần y để xác nhận."),
        t!("Sync = fetch --all --prune, tạo nhánh local cho remote mới và fast-forward upstream; không reset, không push."),
        t!("main/master và nhánh bảo vệ: chỉ xem/pull, không làm nguồn hay đích merge, không push."),
        t!("Nhánh phân kỳ, upstream bị xóa hoặc working tree bẩn: dừng, không reset."),
        t!("Xung đột dừng cả batch; merge thành công trước đó được giữ. A để abort merge đang chờ."),
        t!("Không chạy Git ghi vào cùng repo từ ứng dụng khác trong lúc tác vụ chạy."),
    ]
}

// ---- Settings ---------------------------------------------------------------------------------

pub async fn use_workspace(app: &Shared, next: Config) -> R {
    let parent = app.modal();
    let revision = app.view_revision();
    let mut roots = Vec::new();
    for root in &next.repos {
        roots.push(repository(Path::new(root)).map_err(e)?.to_string_lossy().into_owned());
    }
    if revision != app.view_revision() {
        return Ok(());
    }
    let mut value = serde_json::to_value(&next).map_err(e)?;
    let metadata: serde_json::Map<String, Value> = next
        .repos
        .iter()
        .enumerate()
        .filter_map(|(index, root)| {
            next.metadata.as_ref().and_then(|m| m.get(root)).map(|info| (roots[index].clone(), serde_json::to_value(info).unwrap_or(Value::Null)))
        })
        .collect();
    value["repos"] = Value::from(roots.clone());
    value["metadata"] = Value::Object(metadata);
    let active = next.active_repo.as_ref().and_then(|a| next.repos.iter().position(|r| r == a)).map(|i| roots[i].clone());
    match active {
        Some(active) => value["activeRepo"] = Value::from(active),
        None => {
            value.as_object_mut().map(|o| o.remove("activeRepo"));
        }
    }
    let value = parse_config(&value).map_err(e)?;
    let lines = vec![
        format!("{} repo", roots.len()),
        t!("Đích mặc định: {0}", value.target),
        format!("Worker: {}", value.workers()),
        t!("Thay cấu hình ứng dụng và ngữ cảnh repo; không đổi danh tính Git hoặc nội dung repo."),
    ];
    let current_modal = app.modal();
    confirm_action(
        app,
        &t!("ÁP DỤNG WORKSPACE"),
        lines,
        act(move |app| {
            let (value, parent) = (value.clone(), parent.clone());
            async move {
                let revision = app.view_revision();
                let saved = value.clone();
                persist(&app, move |_| Ok(saved.clone())).await?;
                app.pool.resize(value.workers() as usize).map_err(e)?;
                set_rendering_from(&value);
                {
                    let mut s = app.s.borrow_mut();
                    s.checked.clear();
                    s.selected.clear();
                    s.known.clear();
                    s.snapshots.clear();
                    s.graph_repos.clear();
                    s.read_epochs.clear();
                    s.recent_commands = value.recent_commands.clone().unwrap_or_default();
                    for root in &value.repos {
                        let context = value.metadata.as_ref().and_then(|m| m.get(root)).and_then(|i| i.context.clone());
                        if context.as_ref().is_none_or(|c| c.checked) {
                            s.checked.insert(root.clone());
                        }
                        if let Some(context) = context {
                            let protected = value.protected();
                            s.selected.insert(root.clone(), context.selected.iter().filter(|n| !is_protected_branch(n, &protected)).cloned().collect());
                            s.known.insert(root.clone(), context.known.iter().cloned().collect());
                        }
                    }
                    s.repo_cursor = value.active_repo.as_ref().and_then(|a| value.repos.iter().position(|r| r == a)).unwrap_or(0);
                    s.branch_cursor = 0;
                }
                configure_settings(&app);
                crate::terminal::mouse_mode(&app, value.mouse_enabled != Some(false));
                if revision == app.view_revision() {
                    app.set_modal(parent);
                }
                Ok(())
            }
        }),
        Some(current_modal),
        Some(t!("Áp dụng")),
        None,
        None,
    );
    Ok(())
}

pub fn advanced_settings(app: &Shared) {
    let config = app.config();
    let mut items: Vec<MenuItem> = Vec::new();
    for (name, label, fallback) in [("refreshSeconds", t!("Làm mới màn hình"), 15u32), ("autoFetchSeconds", t!("Auto-fetch repo đang xem"), 0)] {
        let current = if name == "refreshSeconds" { config.refresh_seconds } else { config.auto_fetch_seconds }.unwrap_or(fallback);
        let label_text = t!("{0}: {1}s (0 = tắt)", label, current);
        let prompt_label = t!("{0} · số giây:", label);
        items.push(
            MenuItem::new(
                label_text,
                act(move |app| {
                    let prompt_label = prompt_label.clone();
                    async move {
                        ask_value(
                            &app,
                            &prompt_label,
                            &current.to_string(),
                            accept(move |app, value| async move {
                                let inner = app.clone();
                                run(
                                    &app,
                                    t!("Lưu thiết lập"),
                                    async move {
                                        let number: f64 = value.trim().parse().unwrap_or(f64::NAN);
                                        persist(&inner, move |current| {
                                            let mut data = Value::Object(kapygit_core::config::to_value(current));
                                            data[name] = serde_json::Number::from_f64(number).map(Value::Number).unwrap_or(Value::Null);
                                            parse_config(&data)
                                        })
                                        .await
                                    },
                                    Some(ReturnTo::Settings),
                                    false,
                                )
                                .await;
                                Ok(())
                            }),
                        );
                        Ok(())
                    }
                }),
            )
            .glyph(Glyph::History),
        );
    }
    let theme_items = |app: &Shared| -> Vec<MenuItem> {
        let _ = app;
        kapygit_core::config::THEMES
            .into_iter()
            .map(|theme| {
                MenuItem::new(
                    theme,
                    act(move |app| async move {
                        persist(&app, move |current| Ok(Config { theme: Some(theme.into()), ..current.clone() })).await?;
                        set_rendering_from(&app.config());
                        Ok(())
                    }),
                )
                .glyph(Glyph::Toggle)
            })
            .collect()
    };
    let icon_items: Vec<MenuItem> = IconSet::ALL
        .into_iter()
        .map(|set| {
            MenuItem::new(
                set.name(),
                act(move |app| async move {
                    persist(&app, move |current| Ok(Config { icons: Some(set.name().into()), ..current.clone() })).await?;
                    set_rendering_from(&app.config());
                    Ok(())
                }),
            )
            .glyph(Glyph::Mark)
        })
        .collect();
    items.push(
        MenuItem::new(
            t!("Icon: {0}", icon_set().name()),
            act(move |app| {
                let icon_items = icon_items.clone();
                async move {
                    child_menu(&app, "ICONS", icon_items);
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Mark),
    );
    let themes = theme_items(app);
    items.push(
        MenuItem::new(
            format!("Theme: {}", config.theme.clone().unwrap_or_else(|| "dark".into())),
            act(move |app| {
                let themes = themes.clone();
                async move {
                    child_menu(&app, "THEME", themes);
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Toggle),
    );
    let side = config.side_panel_percent.map(|p| format!("{p}%")).unwrap_or_else(|| t!("mặc định từng màn hình"));
    let side_value = config.side_panel_percent.map(|p| p.to_string()).unwrap_or_default();
    items.push(
        MenuItem::new(
            t!("Độ rộng cột trái: {0}", side),
            act(move |app| {
                let side_value = side_value.clone();
                async move {
                    ask_value(
                        &app,
                        &t!("Cột trái 20–45%, trống = mặc định:"),
                        &side_value,
                        accept(|app, value| async move {
                            persist(&app, move |current| {
                                let mut data = Value::Object(kapygit_core::config::to_value(current));
                                if value.trim().is_empty() {
                                    data.as_object_mut().map(|o| o.remove("sidePanelPercent"));
                                } else {
                                    data["sidePanelPercent"] =
                                        value.trim().parse::<f64>().ok().and_then(serde_json::Number::from_f64).map(Value::Number).unwrap_or(Value::Null);
                                }
                                parse_config(&data)
                            })
                            .await?;
                            set_rendering_from(&app.config());
                            Ok(())
                        }),
                    );
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Lines),
    );
    items.push(
        MenuItem::new(
            t!("Wrap diff: {0}", if config.wrap_diff == Some(true) { t!("BẬT") } else { t!("TẮT") }),
            act(|app| async move {
                persist(&app, |current| Ok(Config { wrap_diff: Some(current.wrap_diff != Some(true)), ..current.clone() })).await?;
                set_rendering_from(&app.config());
                Ok(())
            }),
        )
        .glyph(Glyph::Diff),
    );
    child_menu(app, &t!("SETTINGS · giao diện / làm mới nền"), items);
}

pub fn configure_settings(app: &Shared) {
    let Some(browser) = app.settings() else { return };
    let config = app.config();
    let current = app.current();
    let settings = AppSettings {
        worker_count: Some(config.workers()),
        target: Some(config.target.clone()),
        repo_target: current.as_ref().and_then(|r| config.metadata.as_ref().and_then(|m| m.get(r)).and_then(|i| i.target.clone())),
        cache_enabled: config.cache_enabled,
        mouse_enabled: config.mouse_enabled,
        ask_push_after_merge_all: config.ask_push_after_merge_all,
        return_after_merge: config.return_after_merge,
        auto_select_new_branches: config.auto_select_new_branches,
        import_remote_branches: config.import_remote_branches,
        check_updates: config.check_updates,
        protected_branches: config.protected(),
        language: Some(language()),
    };
    browser.borrow_mut().configure(&settings);
}

pub async fn open_settings(app: &Shared) {
    // The page opens at once; the Git identity fills in when the worker has read it.
    let root = app.current().map(std::path::PathBuf::from);
    let browser = match app.settings() {
        Some(browser) => browser,
        None => {
            let data = GitIdentity { root: root.clone(), ..GitIdentity::default() };
            let browser = Rc::new(RefCell::new(SettingsBrowser::new(data, &AppSettings::default())));
            app.s.borrow_mut().settings = Some(browser.clone());
            browser
        }
    };
    if browser.borrow().data.root.as_deref().map(canonical_text) != root.as_deref().map(canonical_text) {
        browser.borrow_mut().data = GitIdentity { root: root.clone(), ..GitIdentity::default() };
    }
    let mark = Loading::start();
    browser.borrow_mut().loading = Some(mark);
    browser.borrow_mut().notice.clear();
    configure_settings(app);
    app.set_modal(Some(screen(ModalKind::Settings)));
    app.render();
    let revision = app.view_revision();
    let flow_app = app.clone();
    run_read(app, t!("Đọc danh tính Git"), async move {
        let app = flow_app;
        let data = app.work_as::<GitIdentity>(editing::identity(app.current()), 1).await;
        if let Some(browser) = app.settings().filter(|browser| browser.borrow().loading == Some(mark)) {
            browser.borrow_mut().loading = None;
        }
        let data = data?;
        if revision != app.view_revision() {
            return Ok(());
        }
        if let Some(browser) = app.settings() {
            let mut browser = browser.borrow_mut();
            // Only a failure is news: a notice about a setting changed meanwhile stays.
            if let Some(error) = &data.local_error {
                browser.notice = error.clone();
            }
            if data.local.is_none() {
                browser.scope = IdentityScope::Global;
            }
            browser.data = data;
        }
        configure_settings(&app);
        Ok(())
    })
    .await;
}

/// A path as text for comparing roots that may differ only in separators.
fn canonical_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_string()
}

pub fn edit_app_setting(app: &Shared, index: Option<usize>) {
    let Some(browser) = app.settings() else { return };
    let index = index.unwrap_or(browser.borrow().app_cursor);
    browser.borrow_mut().app_cursor = index;
    let config = app.config();
    let current = app.current();
    match index {
        0 => app.set_prompt(Some(prompt("worker-count", t!("Số worker (1–4):"), config.workers().to_string()))),
        1 => app.set_prompt(Some(prompt("target", t!("Nhánh merge mặc định:"), config.target.clone()))),
        2 if current.is_some() => {
            let root = current.unwrap();
            let target = config.metadata.as_ref().and_then(|m| m.get(&root)).and_then(|i| i.target.clone()).unwrap_or_default();
            app.set_prompt(Some(Prompt { root: Some(root), ..prompt("repo-target", t!("Nhánh đích repo (trống = kế thừa):"), target) }));
        }
        2 => browser.borrow_mut().notice = t!("Thêm hoặc chọn một repo ở Workspace trước."),
        5 => app.set_prompt(Some(prompt(
            "protected-branches",
            t!("Nhánh bảo vệ (phân cách bằng dấu phẩy):"),
            protected_branch_names(&config.protected()).join(", "),
        ))),
        _ => {}
    }
}

pub async fn set_worker_count(app: &Shared, size: f64) {
    let revision = app.view_revision();
    let flow_app = app.clone();
    run(
        app,
        t!("Lưu số worker"),
        async move {
            let app = flow_app;
            if size.fract() != 0.0 || !(1.0..=4.0).contains(&size) {
                return Err(t!("Số worker phải là số nguyên từ 1 đến 4."));
            }
            let size = size as u8;
            persist(&app, move |current| Ok(Config { worker_count: Some(size), ..current.clone() })).await?;
            app.pool.resize(size as usize).map_err(e)?;
            if let Some(browser) = app.settings() {
                let mut browser = browser.borrow_mut();
                browser.worker_count = size;
                browser.notice = t!("Đã lưu {0} worker. Worker dư hoàn tất job hiện tại rồi dừng.", size);
            }
            if revision == app.view_revision() {
                app.set_modal(Some(screen(ModalKind::Settings)));
            }
            Ok(())
        },
        Some(ReturnTo::Settings),
        false,
    )
    .await;
}

pub async fn adjust_workers(app: &Shared, delta: i8) -> R {
    persist(app, move |current| Ok(Config { worker_count: Some((current.workers() as i8 + delta).clamp(1, 4) as u8), ..current.clone() })).await?;
    let size = app.config().workers();
    app.pool.resize(size as usize).map_err(e)?;
    if let Some(browser) = app.settings() {
        browser.borrow_mut().worker_count = size;
    }
    Ok(())
}

fn toggle_notice(key: Toggle) -> String {
    match key {
        Toggle::CacheEnabled => t!("Đã lưu thiết lập cache."),
        Toggle::MouseEnabled => t!("Đã lưu thiết lập chuột. Dùng bàn phím để bật lại nếu đã tắt."),
        Toggle::AskPushAfterMergeAll => t!("Chỉ hỏi push sau Merge all thành công; luôn cần xác nhận trước khi push."),
        Toggle::AutoSelectNewBranches => {
            t!("Nhánh mới có upstream remote (thường do sync import) chỉ được tự chọn để merge khi BẬT; nhánh tạo local vẫn được chọn.")
        }
        Toggle::ImportRemoteBranches => t!("Khi TẮT, sync chỉ fast-forward nhánh local đã có, không tạo nhánh local cho nhánh chỉ có trên remote."),
        Toggle::CheckUpdates => t!("Khi BẬT, mỗi ngày hỏi GitHub một lần xem có bản mới không; không gửi dữ liệu nào và không tự cài."),
        Toggle::ReturnAfterMerge => t!("Khi BẬT, merge xong mỗi repo quay lại nhánh đang làm; khi xung đột vẫn ở nhánh đích để xử lý."),
    }
}

fn toggle_field(config: &mut Config, key: Toggle) -> &mut Option<bool> {
    match key {
        Toggle::CacheEnabled => &mut config.cache_enabled,
        Toggle::MouseEnabled => &mut config.mouse_enabled,
        Toggle::AskPushAfterMergeAll => &mut config.ask_push_after_merge_all,
        Toggle::AutoSelectNewBranches => &mut config.auto_select_new_branches,
        Toggle::ImportRemoteBranches => &mut config.import_remote_branches,
        Toggle::ReturnAfterMerge => &mut config.return_after_merge,
        Toggle::CheckUpdates => &mut config.check_updates,
    }
}

pub fn toggle_value(config: &Config, key: Toggle) -> bool {
    let mut copy = config.clone();
    let value = *toggle_field(&mut copy, key);
    if matches!(key, Toggle::AskPushAfterMergeAll | Toggle::AutoSelectNewBranches) { value == Some(true) } else { value != Some(false) }
}

pub async fn set_toggle(app: &Shared, key: Toggle, enabled: Option<bool>) -> R {
    persist(app, move |current| {
        let active = toggle_value(current, key);
        let value = enabled.unwrap_or(!active);
        if active == value {
            return Ok(current.clone());
        }
        let mut next = current.clone();
        *toggle_field(&mut next, key) = Some(value);
        Ok(next)
    })
    .await?;
    let config = app.config();
    if let Some(browser) = app.settings() {
        let mut browser = browser.borrow_mut();
        let value = toggle_value(&config, key);
        match key {
            Toggle::CacheEnabled => browser.cache_enabled = value,
            Toggle::MouseEnabled => browser.mouse_enabled = value,
            Toggle::AskPushAfterMergeAll => browser.ask_push_after_merge_all = value,
            Toggle::AutoSelectNewBranches => browser.auto_select_new_branches = value,
            Toggle::ImportRemoteBranches => browser.import_remote_branches = value,
            Toggle::ReturnAfterMerge => browser.return_after_merge = value,
            Toggle::CheckUpdates => browser.check_updates = value,
        }
        browser.notice = toggle_notice(key);
    }
    if key == Toggle::MouseEnabled {
        app.s.borrow_mut().last_click.2 = 0;
        crate::terminal::mouse_mode(app, config.mouse_enabled != Some(false));
    } else {
        save_cache(app);
    }
    Ok(())
}

/// Switches the symbol set at once and saves it.
pub async fn choose_icons(app: &Shared, next: IconSet) -> R {
    set_icon_set(next);
    // Cached dialog backgrounds were drawn with the old symbols.
    language_changed(app);
    if let Some(browser) = app.settings() {
        browser.borrow_mut().notice = t!("Bộ icon: {0}", next.name());
    }
    ICON_SAVES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let saved = persist(app, move |current| Ok(Config { icons: Some(icon_set().name().into()), ..current.clone() })).await;
    ICON_SAVES.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    saved
}

/// Switches the color theme at once and saves it.
pub async fn choose_theme(app: &Shared, next: &'static str) -> R {
    // Applied before the save: a key pressed while the disk is slow must cycle on from here.
    set_rendering(RenderingOptions { theme: next.into(), ..kapygit_tui::render::screen::rendering() });
    // Cached dialog backgrounds were drawn with the old colors.
    language_changed(app);
    if let Some(browser) = app.settings() {
        browser.borrow_mut().notice = t!("Theme màu: {0}", kapygit_tui::views::settings::theme_label(next));
    }
    // Saves run in order; each writes the theme chosen last, so quick presses end on the last one.
    // Until the last of them is done, a finished save must not put back the theme it wrote.
    THEME_SAVES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let saved = persist(app, move |current| Ok(Config { theme: Some(kapygit_tui::render::screen::rendering().theme), ..current.clone() })).await;
    THEME_SAVES.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    saved
}

pub async fn choose_language(app: &Shared, next: Language) -> R {
    set_language(next);
    language_changed(app);
    if let Some(browser) = app.settings() {
        let mut browser = browser.borrow_mut();
        browser.language = next;
        browser.notice = t!("Ngôn ngữ hiển thị: {0}", next.name());
    }
    LANG_SAVES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let saved = persist(app, move |current| {
        let active = language();
        if current.language.as_deref() == Some(active.code()) {
            Ok(current.clone())
        } else {
            Ok(Config { language: Some(active.code().into()), ..current.clone() })
        }
    })
    .await;
    LANG_SAVES.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    saved
}

/// Every frame is rebuilt from translated text; cached dialog backdrops are dropped.
pub fn language_changed(app: &Shared) {
    let mut s = app.s.borrow_mut();
    s.dialog_backdrop = None;
    s.dialog_cache = DialogCache::default();
    s.previous_screen.clear();
    drop(s);
    app.render_urgent();
}

pub fn edit_identity(app: &Shared, key: Option<IdentityKey>) {
    let Some(browser) = app.settings() else { return };
    let mut b = browser.borrow_mut();
    if let Some(key) = key {
        b.cursor = if key == IdentityKey::Name { 0 } else { 1 };
    }
    let selected = b.key();
    let effective =
        b.data.effective.as_ref().map(|v| if selected == IdentityKey::Name { v.name.value.clone() } else { v.email.value.clone() }).unwrap_or_default();
    let own = b.value(selected).value;
    let value = if !own.is_empty() {
        own
    } else if b.scope == IdentityScope::Local {
        effective
    } else {
        String::new()
    };
    let scope = b.scope;
    let root = b.data.root.as_ref().map(|r| r.to_string_lossy().into_owned());
    drop(b);
    app.set_prompt(Some(Prompt {
        root,
        scope: Some(scope),
        identity_key: Some(selected),
        ..prompt("identity", format!("{} · {}:", scope.as_str().to_uppercase(), selected.as_str()), value)
    }));
}

// ---- Configuration persistence --------------------------------------------------------------

/// Applies `update` to the newest saved configuration, one save at a time.
pub async fn persist(app: &Shared, update: impl FnOnce(&Config) -> Result<Config, kapygit_core::Error> + Send + 'static) -> R {
    let _guard = app.config_lock.lock().await;
    let (memory, known) = {
        let s = app.s.borrow();
        (Config::clone(&s.config), s.saved_stamp)
    };
    // Reading, merging and writing the file run off the interface thread: keys keep working on a
    // slow disk (Windows antivirus, network drives). Saves still run one at a time, in order.
    let (file, delay) = (app.file.clone(), app.test_save_delay);
    let (result, stamp) = runtime::off_thread(app.wake.clone(), move || {
        let saved = update_config_file(&file, &memory, known, update);
        // Tests stretch the save to reproduce such disks.
        std::thread::sleep(Duration::from_millis(delay));
        saved
    })
    .await?
    .map_err(e)?;
    app.s.borrow_mut().saved_stamp = stamp;
    let changed = *app.s.borrow().config != result;
    if changed {
        // The cursor may have moved while the file was written: read the selected repo only now.
        let (before, active) = {
            let s = app.s.borrow();
            (s.config.clone(), s.config.repos.get(s.repo_cursor).cloned())
        };
        app.s.borrow_mut().config = Rc::new(result);
        adopt_saved_repos(app, &before, active);
        // The save may have taken in what another process wrote meanwhile (see
        // `reload_saved_config`); this session's own change is applied a second time, harmlessly.
        apply_saved_settings(app, &before);
    }
    Ok(())
}

/// Takes in a configuration another process saved since this session last read or wrote the
/// file: an AI agent (`kapygit ai`, `kapygit mcp`) or another TUI. Repos it added or removed
/// join or leave this session, and settings with a visible effect apply at once instead of on
/// the next save or start. While this session is saving, the next tick looks again.
pub fn reload_saved_config(app: &Shared) {
    let changed = |app: &Shared| {
        let stamp = config_stamp(&app.file);
        (stamp.is_some() && stamp != app.s.borrow().saved_stamp).then_some(stamp)
    };
    if changed(app).is_none() {
        return;
    }
    let Some(_guard) = app.config_lock.try_lock() else { return };
    // Under the lock: a save of this session that just finished has updated the stamp.
    let Some(stamp) = changed(app) else { return };
    let loaded = load_config(&app.file);
    // Recorded either way, so an invalid file is reported once rather than every second.
    app.s.borrow_mut().saved_stamp = stamp;
    let next = match loaded {
        Ok(next) => next,
        Err(error) => {
            app.log(
                &t!("Không nạp được cấu hình do tiến trình khác lưu, giữ cấu hình đang dùng: {0}", error),
                LogContext::action("config.reload").level(Level::Error),
            );
            app.render();
            return;
        }
    };
    let (before, active) = {
        let s = app.s.borrow();
        (s.config.clone(), s.config.repos.get(s.repo_cursor).cloned())
    };
    if *before == next {
        return;
    }
    app.s.borrow_mut().config = Rc::new(next);
    adopt_saved_repos(app, &before, active);
    apply_saved_settings(app, &before);
    app.render();
}

/// Applies the settings that take effect outside the configuration itself, for those that
/// differ from `before`. A language set on the command line stays until the saved one changes.
fn apply_saved_settings(app: &Shared, before: &Config) {
    let config = app.config();
    if config.workers() != before.workers()
        && let Err(error) = app.pool.resize(config.workers() as usize)
    {
        app.log(&error.to_string(), LogContext::action("config.reload").level(Level::Error));
    }
    let language_saved = config.language != before.language && LANG_SAVES.load(std::sync::atomic::Ordering::SeqCst) == 0;
    if language_saved && let Some(next) = config.language() {
        set_language(next);
    }
    let looks = (&config.icons, &config.theme, config.side_panel_percent, config.wrap_diff);
    if language_saved || looks != (&before.icons, &before.theme, before.side_panel_percent, before.wrap_diff) {
        set_rendering_from(&config);
        // Cached dialog backgrounds were drawn with the old symbols, colours or language.
        language_changed(app);
    }
    if config.mouse_enabled != before.mouse_enabled {
        crate::terminal::mouse_mode(app, config.mouse_enabled != Some(false));
    }
    if config.recent_commands != before.recent_commands {
        app.s.borrow_mut().recent_commands = config.recent_commands.clone().unwrap_or_default();
    }
    configure_settings(app);
}

/// Repos another session added or removed in the shared configuration join or leave this one.
pub fn adopt_saved_repos(app: &Shared, before: &Config, active: Option<String>) {
    let unread: Vec<String> = {
        let mut s = app.s.borrow_mut();
        let previous: HashSet<String> = before.repos.iter().cloned().collect();
        let now: HashSet<String> = s.config.repos.iter().cloned().collect();
        let added: Vec<String> =
            s.config.repos.iter().filter(|r| !previous.contains(*r) && !s.selected.contains_key(*r) && !s.known.contains_key(*r)).cloned().collect();
        let protected = s.config.protected();
        for root in &added {
            let context = s.config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|i| i.context.clone());
            if context.as_ref().is_none_or(|c| c.checked) {
                s.checked.insert(root.clone());
            }
            if let Some(context) = context {
                s.selected.insert(root.clone(), context.selected.iter().filter(|n| !is_protected_branch(n, &protected)).cloned().collect());
                s.known.insert(root.clone(), context.known.iter().cloned().collect());
            }
        }
        for root in &before.repos {
            if !now.contains(root) {
                s.checked.remove(root);
                s.snapshots.remove(root);
                s.selected.remove(root);
                s.known.remove(root);
                s.errors.remove(root);
                s.read_epochs.remove(root);
                s.graph_repos.remove(root);
            }
        }
        // Only a changed repo list moves the cursor, and then it follows the repo it was on.
        if before.repos == s.config.repos {
            return;
        }
        if let Some(active) = active.filter(|a| now.contains(a)) {
            s.repo_cursor = s.config.repos.iter().position(|r| *r == active).unwrap_or(0);
        }
        s.repo_cursor = s.repo_cursor.min(s.config.repos.len().saturating_sub(1));
        added.into_iter().filter(|r| !s.snapshots.contains_key(r)).collect()
    };
    if !unread.is_empty() {
        let app = app.clone();
        runtime::spawn(async move {
            refresh(&app, true, Some(unread)).await;
            app.render();
        });
    }
}

pub fn workspace_context(app: &Shared) -> WorkspaceContext {
    let s = app.s.borrow();
    WorkspaceContext {
        checked: s.checked.clone(),
        selected: s.selected.clone(),
        known: s.known.clone(),
        active_repo: s.config.repos.get(s.repo_cursor).cloned(),
        roots: Some(s.config.repos.iter().cloned().collect()),
    }
}

pub async fn persist_context(app: &Shared) -> R {
    if context_unchanged(app) {
        return Ok(());
    }
    let context = workspace_context(app);
    let saved = context.clone();
    persist(app, move |current| update_workspace_context(current, &context)).await?;
    *app.saved_context.borrow_mut() = Some(saved);
    Ok(())
}

/// Whether the context equals the one this session saved last, compared in place: moving the
/// cursor back and forth or refreshing must not copy and rewrite the whole configuration.
fn context_unchanged(app: &Shared) -> bool {
    let saved = app.saved_context.borrow();
    let Some(saved) = saved.as_ref() else { return false };
    let s = app.s.borrow();
    let roots = saved.roots.as_ref().is_some_and(|roots| roots.len() == s.config.repos.len() && s.config.repos.iter().all(|root| roots.contains(root)));
    roots
        && saved.checked == s.checked
        && saved.selected == s.selected
        && saved.known == s.known
        && saved.active_repo.as_ref() == s.config.repos.get(s.repo_cursor)
}

pub fn save_context_soon(app: &Shared) {
    let token = {
        let mut s = app.s.borrow_mut();
        s.context_timer += 1;
        s.context_timer
    };
    let app = app.clone();
    runtime::spawn(async move {
        sleep(Duration::from_millis(200)).await;
        if app.s.borrow().context_timer != token || app.s.borrow().shutting_down {
            return;
        }
        if let Err(error) = persist_context(&app).await {
            app.log(&t!("Không lưu được ngữ cảnh: {0}", error_string(&error)), LogContext::action("storage.context").level(Level::Error));
        }
    });
}

/// Hands the snapshots that changed since the last call to the cache writer, which serializes
/// and writes them on its own thread. Nothing is copied when nothing changed.
pub fn save_cache(app: &Shared) {
    if let Some(error) = app.cache_writer.take_error() {
        app.log(&t!("Không ghi được cache: {0}", error_string(&error)), LogContext::action("cache").level(Level::Error));
    }
    let s = app.s.borrow();
    if s.config.cache_enabled == Some(false) {
        return;
    }
    let mut sent = app.cache_sent.borrow_mut();
    let present: Vec<String> = s.config.repos.iter().filter(|root| s.snapshots.contains_key(*root)).cloned().collect();
    let changed: Vec<(String, Rc<RepoStatus>)> = present
        .iter()
        .filter_map(|root| {
            let snapshot = &s.snapshots[root];
            (!sent.1.get(root).is_some_and(|last| Rc::ptr_eq(last, snapshot))).then(|| (root.clone(), snapshot.clone()))
        })
        .collect();
    if changed.is_empty() && sent.0 == present {
        return;
    }
    sent.1.retain(|root, _| present.contains(root));
    sent.1.extend(changed.iter().cloned());
    sent.0 = present.clone();
    app.cache_writer.update(present, changed.into_iter().map(|(root, snapshot)| (root, RepoStatus::clone(&snapshot))).collect());
}

/// Waits for the cache writer to finish, off the interface thread; used before exiting.
pub async fn flush_cache(app: &Shared) {
    let writer = app.cache_writer.clone();
    let _ = runtime::off_thread(app.wake.clone(), move || writer.flush(Duration::from_secs(5))).await;
}

/// Reports every failing repo of a parallel batch at once.
pub fn failed_repos<T>(app: &Shared, title: &str, roots: &[String], results: &[R<T>]) -> R {
    let failures: Vec<String> =
        results.iter().enumerate().filter_map(|(i, r)| r.as_ref().err().map(|error| format!("{}: {error}", app.label(&roots[i])))).collect();
    if failures.is_empty() {
        return Ok(());
    }
    Err(t!("{0} · lỗi ở {1}/{2} repo:\n{3}", title, failures.len(), roots.len(), failures.join("\n")))
}

pub async fn fetch_all_repos(app: &Shared) -> R {
    let roots = app.config().repos.clone();
    if roots.is_empty() {
        return Err(t!("Thêm repo trước khi Fetch all."));
    }
    let futures: Vec<_> =
        roots.iter().map(|root| Box::pin(app.work(jobs::fetch(vec![root.clone()]))) as Pin<Box<dyn Future<Output = R<Output>> + '_>>).collect();
    let results = runtime::join_all(futures).await;
    failed_repos(app, &t!("Fetch thất bại"), &roots, &results)?;
    app.log(&t!("Fetch all hoàn tất: {0} repo", roots.len()), LogContext::action("fetch.all").level(Level::Success));
    Ok(())
}

pub async fn add_repos(app: &Shared, inputs: Vec<String>, check: bool) -> R {
    let mut roots = Vec::new();
    for input in &inputs {
        roots.push(repository(Path::new(&expanded(input))).map_err(e)?.to_string_lossy().into_owned());
    }
    let added = roots.clone();
    persist(app, move |current| {
        let mut repos = current.repos.clone();
        for root in &added {
            if !repos.contains(root) {
                repos.push(root.clone());
            }
        }
        let next = Config { repos, ..current.clone() };
        // An unchecked repo saves its context now: without one, the next start would check it.
        let unchecked = |info: &mut RepoInfo| {
            info.merge_all = Some(false);
            info.context = Some(kapygit_core::config::RepoContext { checked: false, selected: Vec::new(), known: Vec::new() });
        };
        let nothing = |_: &mut RepoInfo| {};
        let changes: Vec<kapygit_core::config::RepoChange> = added
            .iter()
            .map(|root| {
                (root.clone(), if !check && !current.repos.contains(root) { &unchecked as &dyn Fn(&mut RepoInfo) } else { &nothing as &dyn Fn(&mut RepoInfo) })
            })
            .collect();
        update_repo_infos(&next, &changes)
    })
    .await?;
    if check {
        let mut s = app.s.borrow_mut();
        for root in &roots {
            s.checked.insert(root.clone());
        }
    }
    for root in &roots {
        app.log(&t!("Đã thêm repo: {0}", root), LogContext::action("repo.add").repo(root).level(Level::Success));
    }
    if !app.start_with_logs && !app.start_with_settings {
        check_repos(app, roots);
    }
    Ok(())
}

pub fn stale_roots(app: &Shared) -> Vec<String> {
    let s = app.s.borrow();
    s.config.repos.iter().filter(|root| s.read_epochs.get(*root).copied() != Some(app.pool.change_epoch(root))).cloned().collect()
}

pub async fn refresh_stale(app: &Shared) -> R {
    let roots = stale_roots(app);
    if !roots.is_empty() {
        refresh(app, false, Some(roots)).await;
    }
    Ok(())
}

/// Reads the current repo's graph and stashes in the background while the Workspace shows, so
/// Branch and Stash open with them already in the core caches (`fingerprint::graph`, the stash
/// files): low priority. It waits for the cursor to settle, so a quick scroll through the list
/// reads only the repo it stops on, and a repo read in the last [`PREFETCH_FRESH`] is not read
/// again (each read runs `status`, `stash list` and `branch --show-current`).
pub fn prefetch_graph(app: &Shared) {
    let Some(root) = app.current() else { return };
    if app.s.borrow().graph_prefetched.as_deref() == Some(root.as_str()) || app.busy() {
        return;
    }
    let fresh = app.s.borrow().graph_prefetched_at.get(&root).is_some_and(|at| at.elapsed() < PREFETCH_FRESH);
    let generation = {
        let mut state = app.s.borrow_mut();
        state.graph_prefetched = Some(root.clone());
        state.graph_prefetch_generation += 1;
        state.graph_prefetch_generation
    };
    if fresh {
        return;
    }
    let inner = app.clone();
    runtime::spawn(async move {
        sleep(PREFETCH_SETTLE).await;
        // Any move since, even away and back (j then k), starts the wait again.
        if inner.s.borrow().graph_prefetch_generation != generation {
            return;
        }
        if inner.busy() {
            // Tried again on a later frame, once the work in hand is done.
            inner.s.borrow_mut().graph_prefetched = None;
            return;
        }
        inner.s.borrow_mut().graph_prefetched_at.insert(root.clone(), Instant::now());
        let _ = inner.work_as::<GraphData>(editing::graph(&root, None, 200, None), -1).await;
        let _ = inner.work_as::<InspectData>(editing::inspect(&root, InspectKind::Stash), -1).await;
    });
}

/// How long the Workspace cursor rests on a repo before its graph and stashes are read ahead.
const PREFETCH_SETTLE: Duration = Duration::from_millis(150);
/// How long a repo read ahead stays fresh enough not to be read again when the cursor comes back.
const PREFETCH_FRESH: Duration = Duration::from_secs(30);

/// Reads the commit selected in Branch and its first file diff in the background, so Enter shows
/// them at once (both are cached by SHA in the core). The latest selection wins.
pub fn prefetch_commit(app: &Shared, root: &str, sha: &str) {
    if app.s.borrow().commit_prefetched.as_deref() == Some(sha) {
        return;
    }
    app.s.borrow_mut().commit_prefetched = Some(sha.to_string());
    let (inner, root, sha) = (app.clone(), root.to_string(), sha.to_string());
    runtime::spawn(async move {
        // A quick scroll moves on before this starts: only the last selection is read.
        sleep(Duration::from_millis(60)).await;
        if inner.s.borrow().commit_prefetched.as_deref() != Some(sha.as_str()) {
            return;
        }
        if let Ok(data) = inner.work_as::<CommitData>(editing::commit(&root, &sha), -1).await
            && !data.files.is_empty()
        {
            let _ = inner.work_as::<FileDiff>(editing::diff(&root, &sha, 0, false), -1).await;
        }
    });
}

/// The status of `root` read again in the background, for the repo bar next to a graph.
fn refresh_soon(app: &Shared, root: &str) {
    let (inner, root) = (app.clone(), root.to_string());
    runtime::spawn(async move { refresh(&inner, false, Some(vec![root])).await });
}

pub async fn refresh(app: &Shared, background: bool, only: Option<Vec<String>>) {
    let current = app.current();
    let config = app.config();
    let mut roots: Vec<String> = only.unwrap_or_else(|| config.repos.clone()).into_iter().filter(|r| config.repos.contains(r)).collect();
    roots.sort_by_key(|r| std::cmp::Reverse(Some(r) == current.as_ref()));
    let futures: Vec<Pin<Box<dyn Future<Output = ()>>>> = roots
        .into_iter()
        .map(|root| {
            let app = app.clone();
            // The repository in front is read before the others.
            let first = Some(&root) == current.as_ref();
            Box::pin(async move {
                let epoch = app.pool.change_epoch(&root);
                let started = std::time::Instant::now();
                {
                    let mut s = app.s.borrow_mut();
                    s.status_reads += 1;
                    s.status_read_started.insert(root.clone(), started);
                }
                let read_target = app.target_for(Some(&root));
                let result = app.work_as::<RepoStatus>(jobs::status(&root, &read_target), if background { -1 } else { i32::from(first) }).await;
                if !app.config().repos.contains(&root) {
                    return;
                }
                let target = app.target_for(Some(&root));
                let mut s = app.s.borrow_mut();
                if let Some((done, _)) = &mut s.first_reads {
                    *done += 1;
                }
                // A read asked for later knows more: an older one that ends after it changes nothing.
                if s.status_read_started.get(&root).is_some_and(|latest| *latest > started) {
                    return;
                }
                s.read_epochs.insert(root.clone(), epoch);
                match result {
                    Ok(snapshot) => {
                        app.pool.share_repository(&root, snapshot.common_dir.as_deref());
                        s.errors.remove(&root);
                        s.cached_roots.remove(&root);
                        let protected = s.config.protected();
                        let auto = s.config.auto_select_new_branches == Some(true);
                        let (picks, known) = kapygit_core::workspace::update_branch_picks(
                            s.snapshots.get(&root).map(|p| &**p),
                            s.known.get(&root),
                            s.selected.get(&root).cloned().unwrap_or_default(),
                            &snapshot,
                            &target,
                            &protected,
                            auto,
                        );
                        s.selected.insert(root.clone(), picks);
                        s.known.insert(root.clone(), known);
                        let mut snapshot = snapshot;
                        if snapshot.read_at.is_none() {
                            snapshot.read_at = Some(now_iso());
                        }
                        s.snapshots.insert(root.clone(), Rc::new(snapshot));
                    }
                    Err(error) => {
                        s.errors.insert(root.clone(), error_string(&error));
                        s.snapshots.remove(&root);
                        s.cached_roots.remove(&root);
                    }
                }
            }) as Pin<Box<dyn Future<Output = ()>>>
        })
        .collect();
    runtime::join_all(futures).await;
    {
        let branches = app.branches().len();
        let mut s = app.s.borrow_mut();
        s.repo_cursor = s.repo_cursor.min(s.config.repos.len().saturating_sub(1));
        s.branch_cursor = s.branch_cursor.min(branches.saturating_sub(1));
    }
    save_context_soon(app);
    save_cache(app);
    app.render();
}

/// Removes a read from the list of running reads when it ends, however it ends.
struct ReadGuard(Shared, u64);
impl Drop for ReadGuard {
    fn drop(&mut self) {
        self.0.s.borrow_mut().reading.retain(|(id, _, _)| *id != self.1);
        self.0.render();
    }
}

/// Marks a page as loading until the read behind it ends, however it ends. The mark belongs to
/// one read: an older one that ends late leaves the mark of a newer one alone.
struct LoadingGuard<F: Fn(Option<Loading>, Loading)>(F, Loading);
impl<F: Fn(Option<Loading>, Loading)> LoadingGuard<F> {
    fn new(set: F) -> LoadingGuard<F> {
        let mark = Loading::start();
        set(Some(mark), mark);
        LoadingGuard(set, mark)
    }
}
impl<F: Fn(Option<Loading>, Loading)> Drop for LoadingGuard<F> {
    fn drop(&mut self) {
        (self.0)(None, self.1);
    }
}
fn graph_loading(browser: &Rc<RefCell<GraphBrowser>>) -> LoadingGuard<impl Fn(Option<Loading>, Loading) + use<>> {
    let browser = browser.clone();
    LoadingGuard::new(move |value, mark| {
        let mut browser = browser.borrow_mut();
        if value.is_some() || browser.loading == Some(mark) {
            browser.loading = value;
        }
    })
}
fn inspect_loading(browser: &Rc<RefCell<InspectBrowser>>) -> LoadingGuard<impl Fn(Option<Loading>, Loading) + use<>> {
    let browser = browser.clone();
    LoadingGuard::new(move |value, mark| {
        let mut browser = browser.borrow_mut();
        if value.is_some() || browser.loading == Some(mark) {
            browser.loading = value;
        }
    })
}

/// Reads what a page shows, named by `label` on the status line while it takes long enough to
/// notice. It does not hold the busy lock, so keys keep working while Git answers (each Git
/// process costs 40–80 ms on Windows); a newer navigation makes the late result a no-op through
/// the revision checks of `action`.
pub async fn run_read(app: &Shared, label: String, action: impl Future<Output = R>) {
    let revision = app.view_revision();
    let guard = {
        let mut s = app.s.borrow_mut();
        let id = s.reading.iter().map(|(id, _, _)| id + 1).max().unwrap_or(0);
        s.reading.push((id, label.clone(), Loading::start()));
        ReadGuard(app.clone(), id)
    };
    app.activity.set(app.activity.get() + 1);
    let result = action.await;
    app.activity.set(app.activity.get().saturating_sub(1));
    drop(guard);
    if let Err(text) = result {
        app.log(&t!("Lỗi: {0}", text), LogContext::action("operation").level(Level::Error));
        if revision == app.view_revision() {
            failure_dialog(app, &label, &text);
        }
    }
}

/// How every failed operation is reported: what did not finish, what to do about it when that is
/// known, then what Git said.
pub fn failure_dialog(app: &Shared, label: &str, text: &str) {
    let text = redact(text);
    let mut lines: Vec<String> = Vec::new();
    if let Some(advice) = kapygit_core::error::advice(&text) {
        lines.extend([format!("→ {advice}"), String::new()]);
    }
    lines.extend(text.split('\n').map(str::to_string));
    lines.extend([String::new(), t!("Chi tiết trong Logs (5).")]);
    let parent = app.modal();
    app.set_modal(Some(modal(Modal { title: label.into(), heading: Some(t!("CHƯA HOÀN TẤT")), danger: Some(true), lines, parent, ..Modal::default() })));
}

/// [`run_operation`] for one that needs only a name.
pub async fn run(app: &Shared, label: String, action: impl Future<Output = R>, return_to: Option<ReturnTo>, refresh_repos: bool) {
    run_operation(app, Operation::new(label), action, return_to, refresh_repos).await
}

/// Runs an operation that holds the busy lock: one at a time, with its progress on the status
/// line, in an open dialog and on the rows of its repositories. It always ends the same way: a
/// green line, a red dialog (or the form's error line), or a yellow line when it was stopped.
pub async fn run_operation(app: &Shared, operation: Operation, action: impl Future<Output = R>, return_to: Option<ReturnTo>, refresh_repos: bool) {
    if app.busy() {
        return;
    }
    let revision = app.view_revision();
    let parent = app.modal();
    let form = app.s.borrow().active_form.clone();
    let started = std::time::Instant::now();
    {
        let mut s = app.s.borrow_mut();
        s.busy = operation.label.clone();
        s.running = Some(Running::new(&operation));
    }
    app.render();
    app.activity.set(app.activity.get() + 1);
    let result = action.await;
    app.activity.set(app.activity.get().saturating_sub(1));
    let (stopped, done, failed) =
        app.s.borrow().running.as_ref().map(|running| (running.stopping && result.is_err(), running.finished.len(), running.failed())).unwrap_or_default();
    let outcome = match result {
        Ok(()) => {
            let seconds = started.elapsed().as_secs();
            let quiet = app.s.borrow().notice.is_empty() && interaction_dialog(app).is_none() && revision == app.view_revision();
            operation.success.filter(|_| quiet).map(|text| (if seconds > 0 { format!("{text} · {seconds}s") } else { text }, NoticeLevel::Success))
        }
        Err(_) if stopped => {
            // What finished stays finished: the count says how much that is.
            let mut text = t!("Đã dừng: {0}", operation.label);
            if operation.roots.len() > 1 {
                text += &t!(" · {0}/{1} repo đã xong", done - failed, operation.roots.len());
            }
            if failed > 0 {
                text += &t!(" · {0} repo lỗi, xem Logs (5)", failed);
            }
            app.log(&text, LogContext::action("operation.stopped"));
            Some((text, if failed > 0 { NoticeLevel::Error } else { NoticeLevel::Stopped }))
        }
        Err(text) => {
            app.log(&t!("Lỗi: {0}", text), LogContext::action("operation").level(Level::Error));
            if revision != app.view_revision() {
                // Another dialog or page is in front: say so there instead of only in the log.
                Some((t!("{0}: chưa hoàn tất, xem Logs (5)", operation.label), NoticeLevel::Error))
            } else {
                match form {
                    Some(form) => {
                        let mut s = app.s.borrow_mut();
                        s.modal = form.parent.clone();
                        form.prompt.borrow_mut().error = Some(redact(&text));
                        s.prompt = Some(form.prompt.clone());
                        s.dialog_focus = 0;
                    }
                    None => {
                        failure_dialog(app, &operation.label, &text);
                        if let Some(m) = app.modal() {
                            let mut m = m.borrow_mut();
                            m.parent = parent;
                            match return_to {
                                Some(ReturnTo::Graph) => m.back_to_graph = true,
                                Some(ReturnTo::Commit) => m.back_to_commit = true,
                                Some(ReturnTo::Settings) => m.back_to_settings = true,
                                None => {}
                            }
                        }
                    }
                }
                None
            }
        }
    };
    // Read-only screens and actions that already reloaded their repos skip the status pass.
    if refresh_repos {
        let _ = refresh_stale(app).await;
    }
    {
        let mut s = app.s.borrow_mut();
        s.busy.clear();
        s.running = None;
        s.ignored_key.clear();
    }
    if let Some((text, level)) = outcome {
        app.notify(&text, level);
    }
    app.render();
    if app.s.borrow().quit_pending {
        let app = app.clone();
        runtime::spawn(async move { shutdown(&app).await });
    }
}

// ---- Merge ------------------------------------------------------------------------------------

pub async fn offer_push_merged_targets(app: &Shared, merged: Vec<MergePlan>, revision: u64) {
    let protected = app.protected();
    let mut transfers: Vec<BranchTransferPlan> = Vec::new();
    let prepared: R = async {
        for item in &merged {
            assert_merge_target(&item.target, &protected).map_err(e)?;
            let root = item.path.to_string_lossy().into_owned();
            let state = app.work_as::<RepoStatus>(jobs::fresh_status(&root), 1).await?;
            let Some(branch) = state.branches.iter().find(|b| b.name == item.target).cloned() else {
                return Err(t!("{0}: không tìm thấy nhánh đích {1}.", app.label(&root), item.target));
            };
            let remotes = app.work_as::<Vec<TagRemote>>(editing::tag_remotes(&root), 1).await?;
            let remote = if !branch.upstream.is_empty() {
                None
            } else if remotes.len() == 1 {
                Some(remotes[0].name.clone())
            } else {
                remotes.iter().find(|r| r.name == "origin").map(|r| r.name.clone())
            };
            if branch.upstream.is_empty() && remote.is_none() {
                return Err(t!("{0}: chọn upstream hoặc remote origin trước khi push.", app.label(&root)));
            }
            let request = BranchTransfer { kind: TransferKind::Push, branch: BranchSelection { name: branch.name.clone(), sha: branch.sha.clone() }, remote };
            transfers.push(app.work_as::<BranchTransferPlan>(editing::branch_transfer_plan(&root, request, protected.clone()), 1).await?);
        }
        Ok(())
    }
    .await;
    if let Err(error) = prepared {
        let error = error_string(&error);
        app.log(&t!("Merge thành công; chưa thể lập preview push: {0}", error), LogContext::action("merge.push.preview").level(Level::Error));
        if revision == app.view_revision() {
            app.message(
                &t!("MERGE ALL HOÀN TẤT · CHƯA PUSH"),
                &t!("Các merge đã được giữ ở local. Chưa push repo nào.\n{0}\nCấu hình remote/upstream rồi dùng P trong Workspace để push.", error),
            );
        }
        return;
    }
    if revision != app.view_revision() {
        return;
    }
    let mut lines = vec![t!("Merge all đã thành công. Bạn có muốn push các nhánh đích vừa merge?")];
    for plan in &transfers {
        lines.push(String::new());
        lines.extend(plan.lines.iter().cloned());
    }
    lines.extend([
        String::new(),
        t!("Chỉ gửi những nhánh đích này; không force, không push tag hoặc main/master."),
        t!("Push tuần tự; nếu một repo lỗi thì dừng. Repo đã push thành công giữ kết quả."),
        t!("Hủy: giữ các merge ở local và bỏ qua push."),
    ]);
    app.set_modal(Some(modal(Modal {
        title: t!("MERGE ALL HOÀN TẤT · PUSH NHÁNH ĐÍCH?"),
        confirm: true,
        primary: Some("Push".into()),
        lines,
        action: Some(act(move |app| {
            let transfers = transfers.clone();
            async move {
                let revision = app.view_revision();
                let mut pushed: Vec<String> = Vec::new();
                let result: R = async {
                    // Validate every approved destination before sending the first repository.
                    for plan in &transfers {
                        let root = plan.root.to_string_lossy().into_owned();
                        let fresh = app.work_as::<BranchTransferPlan>(editing::branch_transfer_plan(&root, plan.request.clone(), app.protected()), 1).await?;
                        if fresh != *plan {
                            return Err(t!("{0}: Git hoặc remote đã thay đổi sau xác nhận. Tạo preview mới bằng P.", app.label(&root)));
                        }
                    }
                    for plan in &transfers {
                        let root = plan.root.to_string_lossy().into_owned();
                        app.work(editing::branch_transfer_apply(&root, plan.clone(), app.protected())).await?;
                        pushed.push(format!("{} → {} ({})", app.label(&root), plan.request.branch.name, plan.remote));
                    }
                    refresh_stale(&app).await
                }
                .await;
                match result {
                    Ok(()) => {
                        app.log(&t!("Push sau Merge all hoàn tất: {0} repo", pushed.len()), LogContext::action("merge.push").level(Level::Success));
                        if revision == app.view_revision() {
                            app.message(&t!("PUSH HOÀN TẤT"), &pushed.join("\n"));
                        }
                    }
                    Err(error) => {
                        let error = error_string(&error);
                        app.log(&t!("Push sau Merge all dừng: {0}", error), LogContext::action("merge.push").level(Level::Error));
                        if revision == app.view_revision() {
                            let mut lines = vec![t!("Đã push {0}/{1} repo. Merge local được giữ nguyên.", pushed.len(), transfers.len())];
                            lines.extend(pushed.iter().cloned());
                            lines.push(error);
                            lines.push(t!("Kiểm tra remote và dùng P để tạo preview mới cho repo còn lại."));
                            app.message(&t!("PUSH ĐÃ DỪNG"), &lines.join("\n"));
                        }
                    }
                }
                Ok(())
            }
        })),
        ..Modal::default()
    })));
}

/// Merge all starts here: pick the target branch before anything is synced. The first item
/// keeps the configured target of each repo; the others are local branches the chosen repos
/// have (protected ones left out), the repos that have them counted when there are several,
/// and the last item takes a typed name.
pub fn choose_target(app: &Shared, roots: Vec<String>, merge_all: bool, skipped: Vec<String>, label: String) -> R {
    if roots.is_empty() {
        return Err(t!("Chưa chọn repo. Dùng Space trong cột REPOSITORIES."));
    }
    let protected = app.protected();
    let mut configured: Vec<String> = Vec::new();
    for root in &roots {
        let target = app.target_for(Some(root));
        if !configured.contains(&target) {
            configured.push(target);
        }
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    {
        let s = app.s.borrow();
        for root in &roots {
            if let Some(snapshot) = s.snapshots.get(root) {
                for branch in &snapshot.branches {
                    if !is_protected_branch(&branch.name, &protected) {
                        *counts.entry(branch.name.clone()).or_default() += 1;
                    }
                }
            }
        }
    }
    // The single configured target already has the first item.
    if configured.len() == 1 {
        counts.remove(&configured[0]);
    }
    let mut names: Vec<(String, usize)> = counts.into_iter().collect();
    names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| kapygit_core::text::natural_cmp(&a.0, &b.0)));
    let total = roots.len();
    let start = move |target: Option<String>| {
        let (roots, skipped, label) = (roots.clone(), skipped.clone(), label.clone());
        act(move |app| {
            let (roots, skipped, label, target) = (roots.clone(), skipped.clone(), label.clone(), target.clone());
            async move {
                let inner = app.clone();
                let operation = Operation::new(label).over(&roots, "prepare");
                run_operation(&app, operation, async move { prepare(&inner, roots, merge_all, skipped, target).await }, None, true).await;
                Ok(())
            }
        })
    };
    let mut menu = vec![MenuItem::new(t!("Đích theo cấu hình: {0}", configured.join(", ")), start(None)).glyph(Glyph::Merge)];
    for (name, count) in names {
        let text = if total > 1 { t!("{0} · có ở {1}/{2} repo", name, count, total) } else { name.clone() };
        menu.push(MenuItem::new(text, start(Some(name))).glyph(Glyph::Branch));
    }
    let typed = start.clone();
    menu.push(
        MenuItem::new(
            t!("Nhập tên nhánh khác…"),
            act(move |app| {
                let typed = typed.clone();
                async move {
                    ask_value(
                        &app,
                        &t!("Nhánh đích:"),
                        "",
                        accept(move |app, value| {
                            let typed = typed.clone();
                            async move {
                                let name = value.trim().to_string();
                                if name.is_empty() {
                                    return Err(t!("Nhập tên nhánh đích."));
                                }
                                let go = typed(Some(name));
                                go(app).await
                            }
                        }),
                    );
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Edit),
    );
    let title = if merge_all { t!("MERGE ALL · CHỌN NHÁNH ĐÍCH") } else { t!("MERGE · CHỌN NHÁNH ĐÍCH") };
    child_menu(app, &title, menu);
    Ok(())
}

/// Syncs the repos, then plans the merge into `target`, or into each repo's configured target
/// when `target` is `None`.
pub async fn prepare(app: &Shared, roots: Vec<String>, merge_all: bool, skipped: Vec<String>, target: Option<String>) -> R {
    let revision = app.view_revision();
    if roots.is_empty() {
        return Err(t!("Chưa chọn repo. Dùng Space trong cột REPOSITORIES."));
    }
    let config = app.config();
    let protected = config.protected();
    let mut picks: HashMap<String, Vec<String>> = HashMap::new();
    let mut known: HashMap<String, Vec<String>> = HashMap::new();
    let target_of = |root: &str| target.clone().unwrap_or_else(|| app.target_for(Some(root)));
    for root in &roots {
        assert_merge_target(&target_of(root), &protected).map_err(e)?;
        let s = app.s.borrow();
        let mut chosen: Vec<String> =
            s.selected.get(root).map(|set| set.iter().filter(|n| !is_protected_branch(n, &protected)).cloned().collect()).unwrap_or_default();
        // Merging into another branch than the configured target: the configured target is a
        // source too, since it holds what earlier merges collected. The BRANCHES column never
        // lists it, so it could not be picked there.
        let configured = app.target_for(Some(root));
        if target.as_ref().is_some_and(|t| *t != configured) && !is_protected_branch(&configured, &protected) && !chosen.contains(&configured) {
            chosen.push(configured);
        }
        picks.insert(root.clone(), chosen);
        known.insert(root.clone(), s.known.get(root).map(|set| set.iter().cloned().collect()).unwrap_or_default());
    }
    // Check every repo first so a dirty tree stops the batch before anything is synced.
    let cleans: Vec<_> = roots.iter().map(|root| Box::pin(app.work(jobs::clean(root))) as Pin<Box<dyn Future<Output = R<Output>> + '_>>).collect();
    let results = runtime::join_all(cleans).await;
    failed_repos(app, &t!("Chưa sync repo nào"), &roots, &results)?;
    let prepares: Vec<_> = roots
        .iter()
        .map(|root| {
            let request = jobs::PrepareRequest {
                roots: vec![root.clone()],
                target: target.clone().unwrap_or_else(|| config.target.clone()),
                targets: [(root.clone(), target_of(root))].into_iter().collect(),
                protected: protected.clone(),
                selected: [(root.clone(), picks[root].clone())].into_iter().collect(),
                known: [(root.clone(), known[root].clone())].into_iter().collect(),
                auto_select_new_branches: config.auto_select_new_branches == Some(true),
                import_remote_branches: config.import_remote_branches != Some(false),
                clean_checked: true,
            };
            Box::pin(app.work_as::<Vec<MergePlan>>(jobs::prepare(request), 1)) as Pin<Box<dyn Future<Output = R<Vec<MergePlan>>> + '_>>
        })
        .collect();
    let results = runtime::join_all(prepares).await;
    failed_repos(app, &t!("Không lập được kế hoạch merge"), &roots, &results)?;
    let mut plans: Vec<MergePlan> = results.into_iter().flat_map(|r| r.unwrap_or_default()).collect();
    if target.is_some() {
        // The configured target added above stays out when the chosen target already has it all.
        for plan in &mut plans {
            let configured = app.target_for(Some(&plan.path.to_string_lossy()));
            plan.sources.retain(|source| source.name != configured || source.commits > 0);
        }
        plans.retain(|plan| !plan.sources.is_empty());
    }
    wait_metadata(app).await;
    refresh_stale(app).await?;
    if revision != app.view_revision() {
        return Ok(());
    }
    if plans.is_empty() {
        app.message(
            &t!("Không có nhánh nguồn"),
            &t!("Dùng Space hoặc v trong cột BRANCHES để chọn nhánh.\nmain/master là PROTECTED (read only), không được dùng để merge."),
        );
        return Ok(());
    }
    let skipped_names: Vec<String> = skipped.iter().map(|r| app.label(r)).collect();
    let batch = MergeBatch { roots, merge_all, target };
    if plans.iter().any(|plan| plan.sources.iter().any(|source| !source.conflicts.is_empty())) {
        conflict_choice(app, plans, batch, skipped_names);
    } else {
        merge_confirmation(app, plans, batch, skipped_names);
    }
    Ok(())
}

/// What a merge batch was started with, to run the rest of it after a conflict is resolved.
#[derive(Clone, Debug, Default)]
pub struct MergeBatch {
    pub roots: Vec<String>,
    pub merge_all: bool,
    pub target: Option<String>,
}

/// The merge of `plans` as the status line and the repository rows follow it.
pub fn merge_operation(plans: &[MergePlan]) -> Operation {
    let roots: Vec<String> = plans.iter().map(|plan| plan.path.to_string_lossy().into_owned()).collect();
    let label = match plans {
        [plan] => t!("Merge vào {0} · {1}", plan.target, kapygit_core::config::repo_label(&plan.path)),
        _ => t!("Merge {0} repo", plans.len()),
    };
    Operation::new(label).over(&roots, "merge")
}

/// The merge preview with its confirmation; `y` runs the merge (no conflict predicted).
fn merge_confirmation(app: &Shared, plans: Vec<MergePlan>, batch: MergeBatch, skipped_names: Vec<String>) {
    let config = app.config();
    let return_to_branch = config.return_after_merge != Some(false);
    let (title, lines) = merge_preview(&plans, return_to_branch, &skipped_names, OnConflict::Stop);
    app.set_modal(Some(modal(Modal {
        title,
        lines,
        confirm: true,
        primary: Some("Merge".into()),
        operation: Some(Rc::new({
            let plans = plans.clone();
            move || merge_operation(&plans)
        })),
        action: Some(act(move |app| {
            let (plans, batch) = (plans.clone(), batch.clone());
            async move { run_merge(&app, plans, batch, OnConflict::Stop, Vec::new()).await }
        })),
        ..Modal::default()
    })));
}

/// `a, b, c` and how many more past `limit`.
fn short_list(items: &[String], limit: usize) -> String {
    let shown = items.iter().take(limit).cloned().collect::<Vec<_>>().join(", ");
    if items.len() > limit { t!("{0} +{1}", shown, items.len() - limit) } else { shown }
}

/// Git predicts conflicts: one dialog shows which branches conflict and on which files, and its
/// choices run the merge. Picking a choice is the confirmation, so there is no second preview.
fn conflict_choice(app: &Shared, plans: Vec<MergePlan>, batch: MergeBatch, skipped_names: Vec<String>) {
    let mut targets: Vec<String> = Vec::new();
    for plan in &plans {
        if !targets.contains(&plan.target) {
            targets.push(plan.target.clone());
        }
    }
    let pending: usize = plans.iter().map(|plan| plan.sources.iter().filter(|source| source.commits > 0).count()).sum();
    let conflicting: Vec<(String, &kapygit_core::git::MergeSource, String)> = plans
        .iter()
        .flat_map(|plan| {
            let name = app.label(&plan.path.to_string_lossy());
            plan.sources.iter().filter(|source| !source.conflicts.is_empty()).map(move |source| (name.clone(), source, plan.target.clone()))
        })
        .collect();
    let clean = pending.saturating_sub(conflicting.len());
    let mut lines = vec![
        t!("{0} nhánh sẽ merge vào {1} · {2} repo · đã fetch và đồng bộ local.", pending, targets.join(", "), plans.len()),
        String::new(),
        t!("⚠ Git dự báo {0} nhánh sẽ xung đột:", conflicting.len()),
    ];
    for (name, source, target) in conflicting.iter().take(12) {
        lines.push(t!("  {0} · {1} → {2}: {3}", name, source.name, target, short_list(&source.conflicts, 3)));
    }
    if conflicting.len() > 12 {
        lines.push(t!("  … và {0} nhánh khác", conflicting.len() - 12));
    }
    lines.push(String::new());
    if clean > 0 {
        lines.push(t!("{0} nhánh còn lại merge sạch.", clean));
    }
    if !skipped_names.is_empty() {
        lines.push(t!("Bỏ qua (chưa từng được tích): {0}", short_list(&skipped_names, 6)));
    }
    lines.push(t!("Dự báo dựa trên git merge-tree: hook hoặc thay đổi sau lúc này có thể làm kết quả khác. Không push."));
    let item = |label: String, glyph: Glyph, keep_conflicting: bool, on_conflict: OnConflict| {
        let (plans, batch) = (plans.clone(), batch.clone());
        MenuItem::new(
            label,
            act(move |app| {
                let (mut plans, batch) = (plans.clone(), batch.clone());
                async move {
                    let mut left_out = Vec::new();
                    if !keep_conflicting {
                        for plan in &mut plans {
                            let name = app.label(&plan.path.to_string_lossy());
                            for source in plan.sources.iter().filter(|source| !source.conflicts.is_empty()) {
                                left_out.push(format!("{name} · {}", source.name));
                            }
                            plan.sources.retain(|source| source.conflicts.is_empty());
                        }
                        plans.retain(|plan| plan.sources.iter().any(|source| source.commits > 0));
                    }
                    app.set_modal(None);
                    let inner = app.clone();
                    let operation = merge_operation(&plans);
                    run_operation(&app, operation, async move { run_merge(&inner, plans, batch, on_conflict, left_out).await }, None, true).await;
                    Ok(())
                }
            }),
        )
        .glyph(glyph)
    };
    let mut menu = vec![item(t!("Merge tất cả, dừng ở xung đột để xử lý"), Glyph::Merge, true, OnConflict::Stop)];
    if clean > 0 {
        menu.push(item(t!("Chỉ merge {0} nhánh không xung đột, để lại {1} nhánh", clean, conflicting.len()), Glyph::Skip, false, OnConflict::Stop));
    }
    if plans.len() > 1 {
        menu.push(item(t!("Merge tất cả, repo nào xung đột thì abort và bỏ qua repo đó"), Glyph::Skip, true, OnConflict::SkipRepo));
    }
    let title = t!("MERGE {0} REPO → {1} · {2} NHÁNH SẼ XUNG ĐỘT", plans.len(), targets.join(", "), conflicting.len());
    app.set_modal(Some(modal(Modal {
        title,
        lines,
        kind: Some(ModalKind::Menu),
        menu,
        heading: Some(t!("DỰ BÁO XUNG ĐỘT")),
        guard: true,
        ..Modal::default()
    })));
}

/// Runs a merge batch and reports how it ended: done, done with repositories skipped, or stopped
/// on a conflict, which is not an error and gets its own dialog with what to do next.
async fn run_merge(app: &Shared, plans: Vec<MergePlan>, batch: MergeBatch, on_conflict: OnConflict, left_out: Vec<String>) -> R {
    let revision = app.view_revision();
    let config = app.config();
    if plans.is_empty() {
        return Err(t!("Không còn nhánh nào để merge."));
    }
    let result =
        app.work_as::<Vec<SkippedMerge>>(jobs::merge(plans.clone(), config.protected(), config.return_after_merge != Some(false), on_conflict), 0).await;
    let skipped = match result {
        Ok(skipped) => skipped,
        Err(text) => {
            let roots: Vec<String> = plans.iter().map(|plan| plan.path.to_string_lossy().into_owned()).collect();
            let stopped = app.work_as::<Vec<MergeInProgress>>(jobs::merge_state(roots), 1).await.unwrap_or_default();
            if stopped.is_empty() {
                wait_metadata(app).await;
                return Err(text);
            }
            wait_metadata(app).await;
            // The merge job has logged where it stopped, under the repository.
            // Something left to merge after the conflict: offered again once it is resolved.
            let rest = stopped.iter().any(|state| {
                plans.iter().filter(|plan| plan.path == state.path).any(|plan| {
                    let at = plan.sources.iter().position(|item| Some(&item.name) == state.source.as_ref());
                    at.is_some_and(|at| plan.sources[at + 1..].iter().any(|item| item.commits > 0))
                })
            });
            let roots: Vec<String> = plans.iter().map(|plan| plan.path.to_string_lossy().into_owned()).collect();
            app.s.borrow_mut().merge_resume = (rest || plans.len() > stopped.len()).then_some(MergeBatch { roots, ..batch });
            if revision == app.view_revision() {
                conflict_dialog(app, &plans, &stopped);
            }
            return Ok(());
        }
    };
    wait_metadata(app).await;
    let skipped_roots: Vec<String> = skipped.iter().map(|item| item.path.to_string_lossy().into_owned()).collect();
    let merged: Vec<MergePlan> = plans.iter().filter(|plan| !skipped_roots.contains(&plan.path.to_string_lossy().into_owned())).cloned().collect();
    app.log(&t!("Hoàn tất merge {0} repo", merged.len()), LogContext::action("merge.batch").level(Level::Success));
    if revision == app.view_revision() && skipped.is_empty() && left_out.is_empty() && batch.merge_all && config.ask_push_after_merge_all == Some(true) {
        offer_push_merged_targets(app, merged, revision).await;
        return Ok(());
    }
    if revision == app.view_revision() {
        let name = kapygit_core::config::repo_label;
        let summary = merged.iter().map(|p| format!("{} → {}", name(&p.path), p.target)).collect::<Vec<_>>().join("\n");
        let kept = if left_out.is_empty() { String::new() } else { t!("\n\nĐể lại vì dự báo xung đột (chưa merge): {0}", left_out.join(", ")) };
        if skipped.is_empty() {
            app.message(
                &t!("Merge hoàn tất"),
                &(t!("Đã merge vào nhánh đích của từng repo.\n{0}\nCác thay đổi hiện ở local. Có thể kiểm tra và push bằng Git khi cần.", summary) + &kept),
            );
        } else {
            let left = skipped
                .iter()
                .map(|item| t!("{0}: {1} → {2} xung đột ở {3}", name(&item.path), item.source, item.target, item.files.join(", ")))
                .collect::<Vec<_>>()
                .join("\n");
            app.message(
                &t!("Merge xong, bỏ qua {0} repo xung đột", skipped.len()),
                &(t!(
                    "Đã merge:\n{0}\n\nBỏ qua vì xung đột (đã abort, các merge trước đó của repo vẫn giữ):\n{1}\n\nXử lý các nhánh này bằng Git rồi merge lại.",
                    summary,
                    left
                ) + &kept),
            );
        }
    }
    Ok(())
}

/// A merge stopped on a conflict: where it stopped, the files, what was already merged and
/// what was not, and the next steps in one place (resolve now, abort, or later).
fn conflict_dialog(app: &Shared, plans: &[MergePlan], stopped: &[MergeInProgress]) {
    let mut lines: Vec<String> = Vec::new();
    for state in stopped {
        let name = app.label(&state.path.to_string_lossy());
        let source = state.source.clone().unwrap_or_else(|| "?".into());
        if stopped.len() > 1 {
            lines.push(t!("{0}: {1} → {2}", name, source, state.target));
        }
        lines.push(t!("File xung đột ({0}):", state.files.len()));
        for file in state.files.iter().take(10) {
            lines.push(format!("  ! {file}"));
        }
        if state.files.len() > 10 {
            lines.push(t!("  … và {0} file khác", state.files.len() - 10));
        }
        if let Some(plan) = plans.iter().find(|plan| plan.path == state.path) {
            let at = plan.sources.iter().position(|item| Some(&item.name) == state.source.as_ref());
            if let Some(at) = at {
                let done: Vec<String> = plan.sources[..at].iter().filter(|item| item.commits > 0).map(|item| item.name.clone()).collect();
                let rest: Vec<String> = plan.sources[at + 1..].iter().filter(|item| item.commits > 0).map(|item| item.name.clone()).collect();
                if !done.is_empty() {
                    lines.push(t!("Đã merge xong, giữ nguyên: {0}", short_list(&done, 5)));
                }
                if !rest.is_empty() {
                    lines.push(t!("Chưa merge: {0}", short_list(&rest, 5)));
                }
            }
        }
        lines.push(t!("Bản ours = {0} (nhánh đích) · bản theirs = {1}", state.target, source));
        lines.push(String::new());
    }
    if plans.len() > stopped.len() {
        lines.push(t!("Repo khác trong lượt này dừng lại, chưa merge. Xử lý xong xung đột, Kapybara hỏi merge tiếp phần còn lại."));
    }
    let first = &stopped[0];
    let root = first.path.to_string_lossy().into_owned();
    let (resolve_root, abort_root) = (root.clone(), root.clone());
    let menu = vec![
        MenuItem::new(
            t!("Giải quyết xung đột ngay"),
            act(move |app| {
                let root = resolve_root.clone();
                async move {
                    app.set_modal(None);
                    open_inspect(&app, InspectKind::Conflicts, Some(root)).await;
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Edit),
        MenuItem::new(
            t!("Hủy merge này (git merge --abort)"),
            act(move |app| {
                let root = abort_root.clone();
                async move {
                    app.set_modal(None);
                    preview_operation(&app, GitOperation::Abort, root).await;
                    Ok(())
                }
            }),
        )
        .glyph(Glyph::Stop),
        MenuItem::new(
            t!("Để sau: repo giữ trạng thái đang merge"),
            act(|app| async move {
                app.set_modal(None);
                Ok(())
            }),
        )
        .glyph(Glyph::Skip),
    ];
    let source = first.source.clone().unwrap_or_else(|| "?".into());
    let title = t!("{0}: {1} → {2} xung đột ở {3} file", app.label(&root), source, first.target, first.files.len());
    app.set_modal(Some(modal(Modal {
        title,
        lines,
        kind: Some(ModalKind::Menu),
        menu,
        heading: Some(t!("XUNG ĐỘT KHI MERGE")),
        danger: Some(true),
        guard: true,
        ..Modal::default()
    })));
}

/// After a write in a repository with a merge in progress: when the last conflict is resolved,
/// offer to finish the merge; when the merge is finished, offer to run the rest of the batch it
/// stopped. Runs after the confirmation has closed (it is spawned), over the page it came from.
pub fn after_merge_step(app: &Shared, owner: Option<ModalRef>, root: String, operation: &GitOperation) {
    let finishing = matches!(operation, GitOperation::Continue);
    let aborting = matches!(operation, GitOperation::Abort);
    let staging =
        matches!(operation, GitOperation::Resolve { .. } | GitOperation::Stage { .. } | GitOperation::StageHunk { .. } | GitOperation::StageLines { .. });
    if !(finishing || aborting || staging) {
        return;
    }
    let inner = app.clone();
    runtime::spawn(async move {
        let app = inner;
        // The confirmation puts its page back first.
        sleep(Duration::from_millis(1)).await;
        let on_page = |app: &Shared| match (&owner, app.modal()) {
            (Some(owner), Some(current)) => Rc::ptr_eq(owner, &current),
            (None, None) => true,
            _ => false,
        };
        let state = app.work_as::<Vec<MergeInProgress>>(jobs::merge_state(vec![root.clone()]), 1).await.unwrap_or_default();
        if aborting {
            app.s.borrow_mut().merge_resume = None;
            return;
        }
        if staging {
            let Some(state) = state.into_iter().next().filter(|state| state.files.is_empty()) else { return };
            if !on_page(&app) {
                return;
            }
            let source = state.source.clone().unwrap_or_else(|| "?".into());
            let finish_root = root.clone();
            let menu = vec![
                MenuItem::new(
                    t!("Hoàn tất merge (tạo merge commit)"),
                    act(move |app| {
                        let root = finish_root.clone();
                        async move {
                            // The confirmation opens over the page, not over this menu.
                            let parent = app.modal().and_then(|m| m.borrow().parent.clone());
                            app.set_modal(parent);
                            preview_operation(&app, GitOperation::Continue, root).await;
                            Ok(())
                        }
                    }),
                )
                .glyph(Glyph::Merge),
                MenuItem::new(
                    t!("Để sau"),
                    act(|app| async move {
                        let parent = app.modal().and_then(|m| m.borrow().parent.clone());
                        app.set_modal(parent);
                        Ok(())
                    }),
                )
                .glyph(Glyph::Skip),
            ];
            let parent = app.modal();
            app.set_modal(Some(modal(Modal {
                title: t!("Đã xử lý hết xung đột · {0} → {1}", source, state.target),
                lines: vec![t!("Mọi file đã được stage. Hoàn tất để tạo merge commit; hook của repo vẫn chạy.")],
                kind: Some(ModalKind::Menu),
                menu,
                parent,
                heading: Some(t!("MERGE SẴN SÀNG")),
                ..Modal::default()
            })));
            app.render();
            return;
        }
        // Finished: run the rest of the batch once no repository of it is still merging.
        if !state.is_empty() {
            return;
        }
        let Some(batch) = app.s.borrow().merge_resume.clone() else { return };
        if !batch.roots.contains(&root) {
            return;
        }
        let others = app.work_as::<Vec<MergeInProgress>>(jobs::merge_state(batch.roots.clone()), 1).await.unwrap_or_default();
        if !others.is_empty() || !on_page(&app) {
            return;
        }
        let resume = batch.clone();
        let menu = vec![
            MenuItem::new(
                t!("Merge tiếp phần còn lại"),
                act(move |app| {
                    let batch = resume.clone();
                    async move {
                        app.s.borrow_mut().merge_resume = None;
                        app.set_modal(None);
                        let inner = app.clone();
                        let label = t!("Đồng bộ và xem trước merge");
                        let operation = Operation::new(label).over(&batch.roots, "prepare");
                        run_operation(
                            &app,
                            operation,
                            async move { prepare(&inner, batch.roots, batch.merge_all, Vec::new(), batch.target).await },
                            None,
                            true,
                        )
                        .await;
                        Ok(())
                    }
                }),
            )
            .glyph(Glyph::Merge),
            MenuItem::new(
                t!("Để sau"),
                act(|app| async move {
                    app.s.borrow_mut().merge_resume = None;
                    let parent = app.modal().and_then(|m| m.borrow().parent.clone());
                    app.set_modal(parent);
                    Ok(())
                }),
            )
            .glyph(Glyph::Skip),
        ];
        let parent = app.modal();
        app.set_modal(Some(modal(Modal {
            title: t!("Merge commit đã tạo · merge tiếp {0} repo?", batch.roots.len()),
            lines: vec![t!("Lượt merge trước dừng ở xung đột này. Merge tiếp sẽ đồng bộ lại và mở preview cho những nhánh chưa merge.")],
            kind: Some(ModalKind::Menu),
            menu,
            parent,
            heading: Some(t!("TIẾP TỤC LƯỢT MERGE")),
            ..Modal::default()
        })));
        app.render();
    });
}

// ---- Worker events and lifecycle -----------------------------------------------------------

/// A worker reported a metadata change for `root` (last sync, connection…).
///
/// Changes that arrive while a save runs are saved together by the next one: a connection check of
/// 40 repos reports 40 changes, and each save reads, merges and writes the whole file.
/// Decrements `metadata_pending` even if a metadata-saving task panics, so `wait_metadata`
/// never deadlocks shutdown or merges.
struct MetadataGuard(Shared);
impl Drop for MetadataGuard {
    fn drop(&mut self) {
        let mut s = self.0.s.borrow_mut();
        s.metadata_pending = s.metadata_pending.saturating_sub(1);
        drop(s);
        self.0.render();
    }
}

/// Clears `background_reading` even if a watcher or periodic-refresh task panics.
struct BackgroundReadGuard(Shared);
impl Drop for BackgroundReadGuard {
    fn drop(&mut self) {
        self.0.s.borrow_mut().background_reading = false;
        self.0.render();
    }
}

pub fn metadata_event(app: &Shared, root: String, patch: Value) {
    {
        let mut s = app.s.borrow_mut();
        s.metadata_pending += 1;
        s.metadata_queue.push((root, patch));
    }
    let app = app.clone();
    runtime::spawn(async move {
        let _pending = MetadataGuard(app.clone());
        let _guard = app.metadata_lock.lock().await;
        let queued = std::mem::take(&mut app.s.borrow_mut().metadata_queue);
        let repos = app.config().repos.clone();
        let changes: Vec<(String, Value)> = queued.into_iter().filter(|(root, _)| repos.contains(root)).collect();
        if !changes.is_empty() {
            let roots: Vec<String> = changes.iter().map(|(root, _)| root.clone()).collect();
            let result = persist(&app, move |current| {
                let mut next = current.clone();
                for (root, patch) in &changes {
                    // Another process may have removed the repo meanwhile: its change is dropped.
                    if !next.repos.contains(root) {
                        continue;
                    }
                    next = update_repo_info(&next, root, |info| apply_metadata_patch(info, patch))?;
                }
                Ok(next)
            })
            .await;
            if let Err(error) = result {
                for root in roots.iter().collect::<std::collections::BTreeSet<_>>() {
                    app.log(&t!("Không lưu được thông tin repo: {0}", error_string(&error)), LogContext::action("storage").repo(root).level(Level::Error));
                }
            }
            app.render();
        }
    });
}

/// Sets the fields `patch` names on `info`; a null value removes the field.
fn apply_metadata_patch(info: &mut RepoInfo, patch: &Value) {
    let mut value = serde_json::to_value(&*info).unwrap_or(Value::Null);
    if let (Some(object), Some(patch)) = (value.as_object_mut(), patch.as_object()) {
        for (k, v) in patch {
            if v.is_null() {
                object.remove(k);
            } else {
                object.insert(k.clone(), v.clone());
            }
        }
    }
    if let Ok(next) = serde_json::from_value::<RepoInfo>(value) {
        *info = next;
    }
}

pub fn request_quit(app: &Shared) {
    {
        let s = app.s.borrow();
        if s.shutting_down || s.quit_pending {
            return;
        }
    }
    app.s.borrow_mut().quit_pending = true;
    // What can stop safely stops now; a merge or a push under way still ends first.
    app.stop_operation();
    if app.busy() {
        app.log(&t!("Sẽ thoát sau tác vụ và dừng worker trong phiên."), LogContext::default());
    } else {
        let app = app.clone();
        runtime::spawn(async move { shutdown(&app).await });
    }
}

pub async fn shutdown(app: &Shared) {
    if app.s.borrow().shutting_down {
        return;
    }
    app.s.borrow_mut().shutting_down = true;
    app.pool.begin_closing();
    // Connection checks still waiting for a slow or missing remote must not hold the exit.
    app.closing.cancel();
    app.render();
    app.s.borrow_mut().context_timer += 1;
    while app.pool.has_work() {
        sleep(Duration::from_millis(10)).await;
    }
    app.pool.close();
    // Let the main loop drain any `PoolEvent::Metadata` that workers sent right before stopping.
    sleep(Duration::from_millis(5)).await;
    wait_metadata(app).await;
    let _ = persist_context(app).await;
    flush_cache(app).await;
    app.log(&t!("Đã dừng worker trong phiên"), LogContext::action("worker.stop"));
    app.journal.borrow().flush();
    crate::terminal::cleanup(app);
    let error = app.journal.borrow().error();
    if !error.is_empty() {
        eprintln!("{error}");
        crate::set_exit_code(1);
    }
    let _ = app.wake.send(crate::LoopEvent::Exit);
}

/// The Git repo the program was started in, when nothing else was asked for.
pub fn start_repo(app: &Shared, args: &crate::args::CliArguments, start_directory: &Path) -> Option<String> {
    if !args.paths.is_empty() || !args.scans.is_empty() || args.logs || args.settings || args.workspace {
        return None;
    }
    let exe = std::env::current_exe().ok();
    let app_root = exe.as_deref().and_then(kapygit_core::workspace::app_checkout);
    kapygit_core::workspace::start_repository(start_directory, &app.config().repos, app_root.as_deref())
}

pub async fn startup(app: &Shared, args: crate::args::CliArguments, start_directory: PathBuf) {
    let start_root: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let flow_app = app.clone();
    let flow_root = start_root.clone();
    let flow_args = args.clone();
    run(
        app,
        t!("Mở workspace"),
        async move {
            let app = flow_app;
            let args = flow_args;
            let missing: Vec<String> = {
                let config = app.config();
                config.repos.iter().filter(|r| config.metadata.as_ref().is_none_or(|m| !m.contains_key(*r))).cloned().collect()
            };
            if !missing.is_empty() {
                persist(&app, move |current| {
                    let nothing = |_: &mut RepoInfo| {};
                    let changes: Vec<kapygit_core::config::RepoChange> = missing.iter().map(|r| (r.clone(), &nothing as &dyn Fn(&mut RepoInfo))).collect();
                    update_repo_infos(current, &changes)
                })
                .await?;
            }
            if !args.paths.is_empty() {
                add_repos(&app, args.paths.clone(), true).await?;
            }
            for input in &args.scans {
                let roots = scan_repos(Path::new(&expanded(input))).map_err(e)?;
                add_repos(&app, roots, true).await?;
            }
            let root = start_repo(&app, &args, &start_directory);
            *flow_root.borrow_mut() = root.clone();
            if let Some(root) = &root
                && !app.config().repos.contains(root)
            {
                add_repos(&app, vec![root.clone()], false).await?;
                app.notify(
                    &t!("Đã thêm {0} vào workspace · chưa chọn cho Merge các repo đã chọn (Space ở Workspace để chọn)", app.label(root)),
                    NoticeLevel::Success,
                );
            }
            if let Some(root) = &root {
                let mut s = app.s.borrow_mut();
                s.repo_cursor = s.config.repos.iter().position(|r| r == root).unwrap_or(0);
                s.branch_cursor = 0;
                drop(s);
                save_context_soon(&app);
            }
            if !args.logs && !args.settings {
                check_repos(&app, app.config().repos.clone());
            }
            app.log(&t!("Workspace sẵn sàng · đích {0}", app.config().target), LogContext::default());
            Ok(())
        },
        None,
        false,
    )
    .await;
    let stopped = {
        let s = app.s.borrow();
        s.exiting || s.shutting_down
    };
    if stopped {
        return;
    }
    // Every page opens and every key works while the repositories are read, one row at a time.
    let stale = stale_roots(app);
    if !stale.is_empty() {
        {
            let mut s = app.s.borrow_mut();
            s.first_reads = Some((0, stale.len()));
            s.background_reading = true;
        }
        let inner = app.clone();
        app.activity.set(app.activity.get() + 1);
        runtime::spawn(async move {
            let _reading = BackgroundReadGuard(inner.clone());
            let reader = inner.clone();
            run_read(&inner, t!("Đọc trạng thái repo"), async move {
                refresh(&reader, false, Some(stale)).await;
                Ok(())
            })
            .await;
            inner.s.borrow_mut().first_reads = None;
            inner.activity.set(inner.activity.get().saturating_sub(1));
        });
    }
    let root = start_root.borrow().clone();
    if args.logs {
        show_logs(app, None);
        app.render();
    } else if args.settings {
        open_settings(app).await;
    } else if let Some(root) = root.filter(|r| app.config().repos.contains(r)) {
        load_graph(app, root, None, 200, false, true).await;
    }
}

/// Background refresh of the open page (every `refreshSeconds`) and auto-fetch.
/// Reads the repositories the file watcher reported, once nothing else is running: the
/// Workspace rows at once, and the open Git graph or inspector when it shows one of them.
pub fn read_changed(app: &Shared) {
    let changed: Vec<(String, std::time::Instant)> = {
        let mut s = app.s.borrow_mut();
        if s.changed_roots.is_empty() || s.exiting || s.shutting_down || !s.busy.is_empty() || s.prompt.is_some() || s.background_reading {
            return;
        }
        std::mem::take(&mut s.changed_roots).into_iter().collect()
    };
    let view = app.modal();
    let shown = match kind_of(&view) {
        Some(ModalKind::Graph) => app.graph().map(|g| g.borrow().data.root.to_string_lossy().into_owned()),
        Some(ModalKind::Inspect) => view.as_ref().and_then(|m| m.borrow().browser.clone()).map(|b| b.borrow().data.root.to_string_lossy().into_owned()),
        _ => None,
    };
    if shown.as_ref().is_some_and(|root| changed.iter().any(|(changed, _)| changed == root)) {
        // The next refresh tick reloads the open view.
        if let Some(long_ago) = std::time::Instant::now().checked_sub(Duration::from_secs(3600)) {
            app.s.borrow_mut().last_refresh = long_ago;
        }
    }
    // A Workspace read that started after the latest change already shows it: the app re-reads
    // a repository as soon as its own operation ends, before the watcher reports the files that
    // operation wrote. A read that failed is tried again.
    let roots: Vec<String> = {
        let s = app.s.borrow();
        changed
            .into_iter()
            .filter(|(root, at)| s.errors.contains_key(root) || s.status_read_started.get(root).is_none_or(|started| started <= at))
            .map(|(root, _)| root)
            .collect()
    };
    if roots.is_empty() {
        return;
    }
    app.s.borrow_mut().background_reading = true;
    let app = app.clone();
    runtime::spawn(async move {
        let _reading = BackgroundReadGuard(app.clone());
        refresh(&app, true, Some(roots)).await;
    });
}

/// The terminal window gained or lost focus. In the background the periodic refresh and
/// auto-fetch wait (no Git process every few seconds for a window nobody looks at); back in
/// front, a refresh that came due meanwhile runs on the next tick. Changes that the Git
/// directory watcher reports still update the repositories they concern.
pub fn focus_changed(app: &Shared, focused: bool) {
    app.s.borrow_mut().focused = focused;
    app.render();
}

pub fn refresh_tick(app: &Shared) {
    let (stop, busy, prompt, reading, focused) = {
        let s = app.s.borrow();
        (s.exiting || s.shutting_down, !s.busy.is_empty(), s.prompt.is_some(), s.background_reading, s.focused)
    };
    if stop || busy || prompt || reading || !focused {
        return;
    }
    let config = app.config();
    let seconds = config.refresh_seconds.unwrap_or(15) as u64;
    let now = std::time::Instant::now();
    let since = now.duration_since(app.s.borrow().last_refresh);
    let view = app.modal();
    if seconds > 0 && since >= Duration::from_secs(seconds) && (view.is_none() || matches!(kind_of(&view), Some(ModalKind::Graph | ModalKind::Inspect))) {
        {
            let mut s = app.s.borrow_mut();
            s.last_refresh = now;
            s.background_reading = true;
        }
        let revision = app.view_revision();
        let app = app.clone();
        runtime::spawn(async move {
            let _reading = BackgroundReadGuard(app.clone());
            let screen_view = view.clone();
            let same = |app: &Shared| revision == app.view_revision() && app.modal().map(|m| Rc::as_ptr(&m)) == screen_view.as_ref().map(Rc::as_ptr);
            let result: R = async {
                match kind_of(&view) {
                    Some(ModalKind::Graph) => {
                        if let Some(browser) = app.graph() {
                            let (root, reference, limit, file_path) = {
                                let d = &browser.borrow().data;
                                (d.root.to_string_lossy().into_owned(), d.reference.clone(), d.limit, d.file_path.clone())
                            };
                            let data = app.work_as::<GraphData>(editing::graph(&root, reference, limit, file_path), -1).await?;
                            if same(&app) && app.graph().is_some_and(|g| Rc::ptr_eq(&g, &browser)) {
                                browser.borrow_mut().replace(data, true);
                            }
                        }
                    }
                    Some(ModalKind::Inspect) => {
                        if let Some(browser) = view.as_ref().and_then(|m| m.borrow().browser.clone()) {
                            let (root, kind) = {
                                let d = &browser.borrow().data;
                                (d.root.to_string_lossy().into_owned(), d.kind)
                            };
                            let data = app.work_as::<InspectData>(editing::inspect(&root, kind), -1).await?;
                            if same(&app) {
                                browser.borrow_mut().replace(data);
                            }
                        }
                    }
                    _ => refresh(&app, true, None).await,
                }
                Ok(())
            }
            .await;
            if let Err(error) = result {
                if same(&app)
                    && kind_of(&view) == Some(ModalKind::Graph)
                    && let Some(browser) = app.graph()
                {
                    browser.borrow_mut().notice = t!("Giữ dữ liệu cũ · tải mới lỗi: {0}", error_string(&error));
                }
                app.log(&t!("Không làm mới được dữ liệu: {0}", error_string(&error)), LogContext::action("refresh").level(Level::Error));
            }
        });
        return;
    }
    let fetch = config.auto_fetch_seconds.unwrap_or(0) as u64;
    if fetch > 0
        && let Some(root) = app.current()
    {
        let since = now.duration_since(app.s.borrow().last_fetch);
        if since >= Duration::from_secs(fetch) && !app.pool.has_work() {
            app.s.borrow_mut().last_fetch = now;
            let app = app.clone();
            runtime::spawn(async move {
                if let Err(error) = app.work(jobs::fetch(vec![root])).await {
                    app.log(&format!("Auto-fetch: {}", error_string(&error)), LogContext::action("fetch.auto").level(Level::Error));
                }
            });
        }
    }
}

// Re-exports used by keys.rs.
pub fn export(file: &Path, config: &Config) -> R {
    export_workspace(file, config).map_err(e)
}
pub fn import(file: &Path) -> R<Config> {
    import_workspace(file).map_err(e)
}
pub fn presets(file: &Path) -> R<std::collections::BTreeMap<String, Config>> {
    list_presets(file).map_err(e)
}
pub fn preset(file: &Path, name: &str, config: &Config) -> R {
    save_preset(file, name, config).map_err(e)
}
pub fn rename_display(root: &str, value: &str) -> String {
    display_name(root, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_string())
    }

    #[test]
    fn terminal_icons_fall_back_to_ascii_only_where_unicode_would_break() {
        assert_eq!(terminal_icons(env(&[])), IconSet::Unicode);
        assert_eq!(terminal_icons(env(&[("LANG", "vi_VN.UTF-8")])), IconSet::Unicode);
        assert_eq!(terminal_icons(env(&[("LC_ALL", "en_US.utf8"), ("LANG", "C")])), IconSet::Unicode);
        assert_eq!(terminal_icons(env(&[("LANG", "C")])), IconSet::Ascii);
        assert_eq!(terminal_icons(env(&[("LC_CTYPE", "en_US.ISO-8859-1")])), IconSet::Ascii);
        assert_eq!(terminal_icons(env(&[("TERM", "linux"), ("LANG", "en_US.UTF-8")])), IconSet::Ascii);
    }
}
