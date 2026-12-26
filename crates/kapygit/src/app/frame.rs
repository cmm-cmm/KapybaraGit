//! Building one frame (`renderNow` in TypeScript): header, page body, activity, status line,
//! footer buttons and the open dialog; terminal output or a test-driver JSON frame.

use super::keys::{interaction_dialog, sync_dialog};
use super::progress::{RepoWork, step_name};
use super::*;
use kapygit_core::actions::{Context, action_buttons, context_actions};
use kapygit_core::config::repo_info;
use kapygit_core::git::identity::IdentityScope;
use kapygit_core::journal::Level;
use kapygit_core::text::plain;
use kapygit_core::time::parse_iso;
use kapygit_tui::mouse::{Areas, Hit};
use kapygit_tui::render::screen::{align, canvas, fit, format_time, keycap, panel, panel_width, short_path, stack_panels, surface};
use kapygit_tui::views::commit::render_commit;
use kapygit_tui::views::common::{
    Button, HeaderState, Page, activity, ago, app_version, branch_label, branch_row, button, flow_buttons, footer_actions, header, repository_rows, worker_view,
};
use kapygit_tui::views::dialog::{DialogKind, DialogModel, FolderList, FolderRow, render_dialog};
use kapygit_tui::views::graph::{RepoSwitch, render_graph, render_repo_switcher, render_repo_switcher_with};
use kapygit_tui::views::inspect::{inspect_buttons, inspect_title, multi_select, render_inspect};
use kapygit_tui::views::logs::render_logs;
use kapygit_tui::views::progress::{self, Stop};
use kapygit_tui::views::settings::{Section, render_settings};
use serde_json::json;

/// The page shown behind dialogs: walks up menus and messages to their page.
pub fn background_modal(value: Option<ModalRef>) -> Option<ModalRef> {
    let mut value = value;
    while let Some(current) = value.clone() {
        let (kind, parent) = {
            let m = current.borrow();
            (m.kind, m.parent.clone())
        };
        if !matches!(kind, None | Some(ModalKind::Menu)) {
            return Some(current);
        }
        match parent {
            Some(parent) => value = Some(parent),
            None => return back_target(&current),
        }
    }
    None
}

pub fn main_page_for(value: Option<ModalRef>) -> Page {
    let mut value = value;
    while let Some(parent) = value.as_ref().and_then(|m| m.borrow().parent.clone()) {
        value = Some(parent);
    }
    if let Some(page) = value.as_ref().and_then(|m| m.borrow().main_page) {
        return page;
    }
    match kind_of(&background_modal(value)) {
        Some(ModalKind::Graph | ModalKind::Commit) => Page::Graph,
        Some(ModalKind::Logs) => Page::Logs,
        // Workers are run by the app itself: their screen belongs to Settings.
        Some(ModalKind::Workers) => Page::Settings,
        Some(ModalKind::Settings) => Page::Settings,
        _ => Page::Workspace,
    }
}

/// `2 worker · 1 đang chạy · 3 chờ` for the Settings page.
fn workers_summary(app: &Shared) -> String {
    use kapygit_core::jobs::pool::JobStatus;
    let jobs = app.pool.jobs();
    let running = jobs.iter().filter(|job| job.status == JobStatus::Running).count();
    let queued = jobs.iter().filter(|job| job.status == JobStatus::Queued).count();
    t!("{0} worker · {1} đang chạy · {2} chờ", app.pool.size(), running, queued)
}

/// The workers and their tasks for the Settings page: one line per worker, then the running and
/// queued tasks.
fn worker_lines(app: &Shared) -> Vec<String> {
    use kapygit_core::jobs::pool::{JobStatus, WorkerState};
    let config = app.config();
    let label = |roots: &[String]| roots.first().map(|root| safe(&kapygit_core::config::repo_name(&config, root))).unwrap_or_default();
    let jobs = app.pool.jobs();
    let now = kapygit_core::time::now_millis();
    let mut lines = vec![c::bold(&t!("WORKER · {0}", workers_summary(app)))];
    for worker in app.pool.workers() {
        let job = worker.job.as_ref().and_then(|id| jobs.iter().find(|job| &job.id == id));
        let state = match (worker.status, job) {
            (WorkerState::Busy, Some(job)) => c::yellow(&t!("bận · {0} · {1}", job.kind, label(&job.roots))),
            (WorkerState::Busy, None) => c::yellow(&t!("bận")),
            (WorkerState::Idle, _) => c::green(&t!("rảnh")),
            (WorkerState::Starting, _) => c::muted(&t!("đang khởi động")),
            (WorkerState::Stopped, _) => c::muted(&t!("đã dừng")),
            (WorkerState::Failed, _) => c::red(&t!("lỗi")),
        };
        lines.push(t!("  Worker {0}  {1}  {2}", worker.number, state, c::dim(&t!("{0} tác vụ đã xong", worker.completed))));
    }
    let waiting: Vec<_> = jobs.iter().filter(|job| matches!(job.status, JobStatus::Running | JobStatus::Queued)).collect();
    for job in waiting.iter().take(5) {
        let since = job.started_at.unwrap_or(job.created_at);
        let seconds = (now - since).max(0) / 1000;
        let state = if job.status == JobStatus::Running { c::yellow(&t!("đang chạy {0}s", seconds)) } else { c::muted(&t!("đang chờ {0}s", seconds)) };
        lines.push(format!("  · {} · {}  {state}", job.kind, label(&job.roots)));
    }
    if waiting.len() > 5 {
        lines.push(c::dim(&t!("  … và {0} tác vụ khác", waiting.len() - 5)));
    }
    lines
}

fn page_name(page: Page) -> &'static str {
    match page {
        Page::Workspace => "Workspace",
        Page::Graph => "Branch",
        Page::Stash => "Stash",
        Page::Tags => "Tag",
        Page::Logs => "Logs",
        Page::Settings => "Settings",
    }
}

/// Page › repo › item.
fn breadcrumb(app: &Shared, view: &Option<ModalRef>, page: Page) -> Vec<String> {
    let mut crumbs = vec![page_name(page).to_string()];
    let repos = app.config().repos.clone();
    let repo = |root: Option<String>, crumbs: &mut Vec<String>| {
        if let Some(root) = root.filter(|r| repos.contains(r)) {
            crumbs.push(app.label(&root));
        }
    };
    match kind_of(view) {
        None => {
            repo(app.current(), &mut crumbs);
            let filter = app.s.borrow().repo_filter.clone();
            if filter != RepoFilter::All {
                crumbs.push(filter.label());
            }
        }
        Some(ModalKind::Graph) => {
            if let Some(browser) = app.graph() {
                let b = browser.borrow();
                repo(Some(b.data.root.to_string_lossy().into_owned()), &mut crumbs);
                if let Some(reference) = &b.data.reference {
                    crumbs.push(b.data.branches.iter().find(|br| &br.reference == reference).map(|br| br.name.clone()).unwrap_or_else(|| reference.clone()));
                }
                if let Some(path) = &b.data.file_path {
                    crumbs.push(path.clone());
                }
            }
        }
        Some(ModalKind::Commit) => {
            if let Some(browser) = app.commit_browser() {
                let b = browser.borrow();
                repo(Some(b.data.root.to_string_lossy().into_owned()), &mut crumbs);
                crumbs.push(if app.s.borrow().comparison.is_some() { t!("so sánh A → B") } else { b.data.short_sha.clone() });
            }
        }
        Some(ModalKind::Inspect) => {
            if let Some(browser) = app.inspect() {
                let b = browser.borrow();
                repo(Some(b.data.root.to_string_lossy().into_owned()), &mut crumbs);
                if !view.as_ref().is_some_and(|v| v.borrow().main_page.is_some()) {
                    crumbs.push(inspect_title(b.data.kind).into());
                }
            }
        }
        Some(ModalKind::Logs) => {
            let filter = app.s.borrow().log_browser.filter.repo.clone();
            crumbs.push(filter.map(|r| app.label(&r)).unwrap_or_else(|| t!("tất cả repo")));
        }
        Some(ModalKind::Settings) => {
            if let Some(browser) = app.settings() {
                crumbs.push(if browser.borrow().section == Section::App { t!("Ứng dụng") } else { "Git identity".into() });
            }
        }
        _ => {}
    }
    crumbs
}

fn identity_buttons(scope: IdentityScope) -> Vec<Button> {
    let mut items = vec![button("g", "Global"), button("l", "Local"), button("n", "user.name"), button("e", "user.email")];
    if scope == IdentityScope::Local {
        items.push(button("u", &t!("Dùng kế thừa")));
    }
    items.extend([button("i", &t!("Nguồn cấu hình")), button("r", &t!("Tải lại")), button("o", &t!("Ứng dụng"))]);
    items
}

fn dialog_model(app: &Shared) -> DialogModel {
    sync_dialog(app);
    let modal_root = app.modal().and_then(|m| m.borrow().browser.as_ref().map(|b| b.borrow().data.root.to_string_lossy().into_owned()));
    let prompt = app.prompt();
    let root = prompt.as_ref().and_then(|p| p.borrow().root.clone()).or(modal_root).or_else(|| app.current());
    let about_app = app.modal().is_some_and(|m| m.borrow().about_app);
    let subtitle = Some(root.filter(|_| !about_app).map(|r| app.label(&r)).unwrap_or_else(|| "Kapybara Git".into()));
    let (focus, offset) = {
        let s = app.s.borrow();
        (s.dialog_focus, s.dialog_offset)
    };
    if let Some(prompt) = prompt {
        prompt.borrow_mut().refresh_folders();
        let p = prompt.borrow();
        let title = match p.kind {
            "branch-name" => t!("Thêm branch mới"),
            "branch-rename" => t!("Đổi tên branch"),
            "tag-name" => t!("Tạo tag · Tên tag"),
            "tag-message" => t!("Tạo tag · Chú thích"),
            "add" => t!("Thêm repository"),
            "commit-message" => "Commit".to_string(),
            "scan" => t!("Quét thư mục repository"),
            "target" => t!("Nhánh merge mặc định"),
            "repo-target" => t!("Nhánh merge của repo"),
            "identity" => t!("Danh tính Git"),
            "worker-count" => t!("Số lượng worker"),
            "name" => t!("Tên hiển thị repository"),
            "notes" => t!("Ghi chú repository"),
            "group" => t!("Nhóm repository"),
            "protected-branches" => t!("Nhánh được bảo vệ"),
            _ => p.label.strip_suffix(':').unwrap_or(&p.label).to_string(),
        };
        let lines = if p.kind == "repo-search" {
            vec![
                if p.value.trim().is_empty() {
                    t!("Gõ tên, đường dẫn hoặc ghi chú; không phân biệt dấu.")
                } else {
                    t!("{0} repo khớp · ↑↓ chuyển kết quả", app.repo_matches(&p.value).len())
                },
                t!("Enter giữ vị trí · Esc quay về repo ban đầu"),
            ]
        } else if let Some(sha) = &p.sha {
            vec![
                t!("Commit gốc: {0}", &sha[..12.min(sha.len())]),
                if p.kind == "branch-name" {
                    t!("Ví dụ: feature/login · Tạo local, giữ nguyên nhánh đang mở.")
                } else if let Some(draft) = &p.draft_name {
                    t!("Tên: {0}", draft)
                } else {
                    String::new()
                },
            ]
        } else if p.kind == "commit-message" {
            let length = p.value.chars().count();
            let limit = kapygit_core::git::operations::SUBJECT_LIMIT;
            vec![
                if length > limit {
                    t!("Tiêu đề {0}/{1} ký tự · quá dài, nên rút gọn", length, limit)
                } else {
                    t!("Tiêu đề {0}/{1} ký tự", length, limit)
                },
                match p.commit.as_ref().map(|context| context.suggestion.as_str()).filter(|suggestion| !suggestion.is_empty()) {
                    Some(suggestion) if p.history_index.is_none() => t!("↑ gợi ý: {0} · Enter: Commit, Commit & Push hoặc Amend", suggestion),
                    _ if p.history.is_empty() => t!("Enter: chọn Commit, Commit & Push hoặc Amend"),
                    _ => t!("↑↓ gợi ý và message gần đây ({0}) · Enter: Commit, Commit & Push hoặc Amend", p.history.len()),
                },
            ]
        } else if p.kind == "add" {
            vec![t!("Gõ đường dẫn hoặc chọn thư mục bên dưới. Ctrl+U xóa ô nhập.")]
        } else if p.kind == "scan" {
            vec![t!("Chọn thư mục chứa các repo; Kapybara tìm trong 2 cấp thư mục con.")]
        } else {
            vec![t!("Ctrl+U xóa ô nhập · ←→ di chuyển con trỏ")]
        };
        let folders = p.folders.as_ref().map(|browser| FolderList {
            folder: browser.listing.folder.clone(),
            rows: browser.listing.folders.iter().map(|f| FolderRow { name: f.name.clone(), repository: f.repository, up: f.up }).collect(),
            selected: browser.selected,
            truncated: browser.listing.truncated,
            unreadable: browser.listing.unreadable,
        });
        return DialogModel {
            subtitle,
            field: Some(p.label.clone()),
            value: p.value.clone(),
            cursor: p.cursor,
            error: p.error.clone(),
            focus,
            lines,
            folders,
            commit: p.commit.clone(),
            ..DialogModel::new(DialogKind::Input, &title)
        };
    }
    let value = app.modal().expect("dialog modal");
    let mut m = value.borrow_mut();
    if m.kind == Some(ModalKind::Menu) {
        m.offset = m.offset.clamp(0, (m.menu.len().max(1) - 1) as isize);
    }
    let kind = if m.kind == Some(ModalKind::Menu) {
        DialogKind::Menu
    } else if m.confirm {
        DialogKind::Confirm
    } else {
        DialogKind::Message
    };
    let danger_title = {
        let lower = m.title.to_lowercase();
        ["xóa", "drop", "hủy workflow", "abort", "delete", "remove", "cancel workflow"].iter().any(|word| lower.contains(word))
    };
    DialogModel {
        subtitle,
        lines: m.lines.clone(),
        items: m.menu.iter().map(|item| item.label.clone()).collect(),
        entries: m.menu.iter().map(|item| item.entry.clone()).collect(),
        selected: m.offset.max(0) as usize,
        offset,
        query: if m.command_context.is_some() || m.repo_picker || m.help { Some(m.query.clone().unwrap_or_default()) } else { None },
        focus,
        primary: if m.confirm { m.primary.clone().or_else(|| flows::inferred_primary(&m.title)) } else { None },
        danger: m.danger.unwrap_or(danger_title),
        heading: m.help.then(|| t!("TRỢ GIÚP")).or_else(|| m.heading.clone()),
        // Taller than 1.x: a page's shortcut list fits whole on a 36-row terminal.
        menu_rows: 16,
        text_rows: 24,
        ..DialogModel::new(kind, &m.title)
    }
}

struct Body<'a> {
    map: &'a mut MouseMap,
    y: usize,
}
impl Areas for Body<'_> {
    fn add_area(&mut self, x: usize, y: usize, width: usize, height: usize, click: Option<Hit>, scroll: Option<Hit>) {
        self.map.add(x, self.y + y, width, height, click, scroll);
    }
}

/// What to do next in the repository in front, with its key: the one thing its state asks for.
/// `None` while it is read, and while a stopped merge says its own next step.
fn next_step(app: &Shared, root: &str, target: &str, room: usize) -> Option<String> {
    let s = app.s.borrow();
    let snapshot = s.snapshots.get(root)?.clone();
    if !snapshot.operation.is_empty() || s.errors.contains_key(root) {
        return None;
    }
    let current = snapshot.branches.iter().find(|branch| branch.current);
    let (behind, ahead) = current.map(|branch| (branch.behind, branch.ahead)).unwrap_or_default();
    let protected = s.config.protected();
    let sources: Vec<&str> = snapshot
        .branches
        .iter()
        .filter(|branch| !branch.merged && branch.name != target && !is_protected_branch(&branch.name, &protected))
        .map(|branch| branch.name.as_str())
        .collect();
    let picked = s.selected.get(root).map(|picks| sources.iter().filter(|name| picks.contains(**name)).count()).unwrap_or(0);
    let icons = kapygit_tui::render::icons::icons();
    let (paint, text, key, act): (c::Paint, String, &str, String) = if behind > 0 && ahead > 0 {
        (c::yellow, t!("{0} và remote đã tách nhau: {1}{2} {3}{4}", safe(&snapshot.branch), icons.ahead, ahead, icons.behind, behind), "p", t!("chọn cách gộp"))
    } else if behind > 0 {
        (c::yellow, t!("{0} commit mới trên remote", behind), "p", "pull".into())
    } else if picked > 0 {
        (c::cyan, t!("{0} nhánh đã chọn có commit mới", picked), "m", t!("merge vào {0}", safe(target)))
    } else if snapshot.dirty > 0 {
        (c::yellow, t!("{0} thay đổi chưa commit", snapshot.dirty), "K", "commit".into())
    } else if ahead > 0 {
        (c::green, t!("{0} commit chưa push", ahead), "P", "push".into())
    } else if !sources.is_empty() {
        (c::cyan, t!("{0} nhánh có commit chưa vào {1}", sources.len(), safe(target)), "Tab", t!("chọn nhánh"))
    } else {
        return Some(format!("{} {}", c::green(icons.clean), c::muted(&t!("Sạch, không còn việc gì cần làm"))));
    };
    let arrow = if icons.is_ascii() { ">" } else { "→" };
    Some(align(&format!("{} {text}", paint(arrow)), &format!("{} {}", c::bold(&c::cyan(key)), c::muted(&act)), room))
}

fn render_workspace(app: &Shared, mouse: &mut dyn Areas, size: usize, content_height: usize, running: &HashSet<String>) -> Vec<String> {
    flows::prefetch_graph(app);
    let left_size = panel_width(size, 0.37, 28, None);
    let right_size = size - left_size - 1;
    let show_details = content_height >= 15;
    let branch_height = content_height - if show_details { 6 } else { 0 };
    let pane = app.s.borrow().pane;
    mouse.add_area(0, 0, left_size, content_height, Some(Hit::Target { name: "ws-pane", index: 0 }), Some(Hit::Scroll { list: "ws-repos" }));
    if show_details || pane != 2 {
        mouse.add_area(
            left_size + 1,
            if show_details { 6 } else { 0 },
            right_size,
            branch_height,
            Some(Hit::Target { name: "ws-pane", index: 1 }),
            Some(Hit::Scroll { list: "ws-branches" }),
        );
    }
    if show_details || pane == 2 {
        mouse.add_area(left_size + 1, 0, right_size, if show_details { 6 } else { content_height }, Some(Hit::Target { name: "ws-overview", index: 0 }), None);
    }
    let config = app.config();
    let current = app.current();
    let shown = app.visible_repos_with(Some(running));
    // Two lines per repo only while every shown repo still fits; a long list switches to one line
    // per repo (name, branch or state, count) so more of it is visible at once.
    let double_rows = content_height >= 14 && shown.len() * 2 <= content_height.saturating_sub(4);
    let (repo_cursor, branch_cursor) = {
        let s = app.s.borrow();
        (s.repo_cursor, s.branch_cursor)
    };
    let per_row = if double_rows { 2 } else { 1 };
    let count = (content_height.saturating_sub(4) / per_row).max(1);
    let position = shown.iter().position(|&i| i == repo_cursor).unwrap_or(0);
    let range = app.s.borrow_mut().repo_viewport.show(shown.len(), position, count);
    let decorated_rows = kapygit_tui::render::icons::icons().decorated;
    let mut repo_lines: Vec<String> = Vec::new();
    for (row, position) in range.enumerate() {
        let index = shown[position];
        let root = &config.repos[index];
        let y = 2 + row * per_row;
        mouse.add_area(2, y, left_size.saturating_sub(4), per_row, Some(Hit::Row { list: "ws-repos", index }), None);
        mouse.add_area(4, y, 3, 1, Some(Hit::Target { name: "ws-repo-check", index }), None);
        // While an operation runs over the list, each row says where it stands instead.
        let (text, color): (String, c::Paint) = match app.repo_work(root) {
            Some((RepoWork::Running, step)) => (format!("{} {}", progress::spinner(), step_name(step)), c::cyan),
            Some((RepoWork::Waiting, _)) => (t!("đang chờ"), c::muted),
            Some((RepoWork::Done, _)) => (t!("xong"), c::green),
            Some((RepoWork::Failed, _)) => (t!("lỗi"), c::red),
            None if double_rows && decorated_rows && running.contains(root) => (format!("{} {}", progress::spinner(), t!("đang kiểm tra")), c::cyan),
            None => app.connection(root, Some(running)),
        };
        let s = app.s.borrow();
        let label = kapygit_tui::views::common::ConnectionLabel { text, color };
        repo_lines.extend(repository_rows(
            &app.label(root),
            s.checked.contains(root),
            index == repo_cursor,
            pane == 0 && index == repo_cursor,
            s.snapshots.get(root).map(|v| &**v),
            s.errors.contains_key(root),
            &label,
            left_size.saturating_sub(4),
            double_rows,
            s.cached_roots.contains(root),
        ));
    }
    if config.repos.is_empty() {
        repo_lines.extend([
            c::cyan(&c::bold(&t!("Workspace của bạn"))),
            c::muted(&t!("Thêm repo để bắt đầu.")),
            String::new(),
            keycap("a", &t!("Thêm repository")),
            keycap("s", &t!("Quét thư mục")),
        ]);
        mouse.add_area(2, 5, left_size.saturating_sub(4), 1, Some(Hit::Key("a".into())), None);
        mouse.add_area(2, 6, left_size.saturating_sub(4), 1, Some(Hit::Key("s".into())), None);
    }
    while repo_lines.len() < content_height.saturating_sub(4) {
        repo_lines.push(String::new());
    }
    if !config.repos.is_empty() && shown.is_empty() {
        repo_lines = vec![c::green(&t!("Không có repo khớp bộ lọc.")), c::muted(&t!("Nhấn V để đổi bộ lọc."))];
        repo_lines.extend(std::iter::repeat_n(String::new(), content_height.saturating_sub(6)));
    }
    let checked_count = app.s.borrow().checked.len();
    repo_lines.push(if kapygit_tui::render::icons::icons().decorated {
        let inner = left_size.saturating_sub(4);
        let full = t!(" {0}/{1} repo đã chọn", checked_count, config.repos.len());
        let short = t!(" {0}/{1} chọn", checked_count, config.repos.len());
        let both = [("Space", t!("chọn")), ("V", t!("lọc"))];
        let filter_only = [("V", t!("lọc"))];
        let fits = |text: &str, keys: &[(&str, String)]| {
            kapygit_tui::render::screen::width(text) + kapygit_tui::render::screen::width(&kapygit_tui::views::common::hint_keys(keys)) < inner
        };
        if fits(&full, &both) {
            kapygit_tui::views::common::status_and_keys(&c::muted(&full), &both, inner)
        } else if fits(&full, &filter_only) {
            kapygit_tui::views::common::status_and_keys(&c::muted(&full), &filter_only, inner)
        } else {
            kapygit_tui::views::common::status_and_keys(&c::muted(&short), &filter_only, inner)
        }
    } else {
        c::muted(&t!(" {0}/{1} repo đã chọn · Space · V lọc", checked_count, config.repos.len()))
    });
    let snapshot = current.as_ref().and_then(|r| app.s.borrow().snapshots.get(r).cloned());
    let protected = config.protected();
    let target = app.target_for(None);
    let unread_error = current.as_ref().is_some_and(|root| app.s.borrow().errors.contains_key(root));
    let current_label = current.as_ref().map(|root| app.label(root)).unwrap_or_default();
    let mut branch_lines = vec![
        match &snapshot {
            Some(s) => {
                let current_branch = s.branches.iter().find(|b| b.current);
                let name = match current_branch {
                    Some(b) => branch_label(&s.branch, b, s.dirty, is_protected_branch(&s.branch, &protected), c::blue, false),
                    None => c::blue(&safe(&s.branch)),
                };
                let state = if !s.operation.is_empty() {
                    kapygit_tui::views::common::operation_text(s, false)
                } else if s.dirty > 0 {
                    kapygit_tui::views::common::changes_text(s)
                } else {
                    t!("working tree sạch")
                };
                let decorated = kapygit_tui::render::icons::icons().decorated;
                let paint: c::Paint = if decorated && !s.operation.is_empty() {
                    c::red
                } else if !s.operation.is_empty() || s.dirty > 0 {
                    c::yellow
                } else {
                    c::green
                };
                t!(
                    "{0}{1}  {2}",
                    c::blue(&format!("{} ", if kapygit_tui::render::icons::icons().decorated { kapygit_tui::render::icons::icons().branch } else { "●" })),
                    name,
                    paint(&state)
                )
            }
            // Being read for the first time: the panel says so instead of asking for a repository.
            None if current.is_some() && !unread_error => {
                format!("{} {}", c::cyan(progress::spinner()), c::muted(&t!("Đang đọc nhánh của {0}", current_label)))
            }
            None => c::muted(&t!("Chọn repo để xem nhánh")),
        },
        if snapshot.is_none() && kapygit_tui::render::icons::icons().decorated { String::new() } else { c::dim(&t!("   CHỌN  NHÁNH NGUỒN")) },
    ];
    let list = app.branches();
    // Branches the target already contains come last; with icons a divider row says where they
    // start and how many there are, so a long tail of merged branches reads as one group.
    let decorated = kapygit_tui::render::icons::icons().decorated;
    let first_merged = list.iter().position(|b| b.merged).filter(|_| decorated && list.iter().any(|b| b.merged));
    let reserve = usize::from(first_merged.is_some());
    let range = app.s.borrow_mut().branch_viewport.show(list.len(), branch_cursor, branch_height.saturating_sub(7 + reserve).max(1));
    let picks = current.as_ref().and_then(|r| app.s.borrow().selected.get(r).cloned());
    let mut shift = 0;
    for (row, index) in range.enumerate() {
        let branch = &list[index];
        if Some(index) == first_merged {
            let merged = list.len() - index;
            let label = t!("{0} {1} nhánh đã có trong {2}", kapygit_tui::render::icons::icons().merged, merged, safe(&target));
            branch_lines.push(c::dim(&format!("   ── {label} ──")));
            shift = 1;
        }
        let row = row + shift;
        branch_lines.push(branch_row(
            branch,
            picks.as_ref().is_some_and(|p| p.contains(&branch.name)),
            index == branch_cursor,
            pane == 1 && index == branch_cursor,
            right_size.saturating_sub(4),
            &protected,
            snapshot.as_ref().map(|s| s.dirty).unwrap_or(0),
        ));
        if show_details || pane != 2 {
            let x = left_size + 1;
            let y = if show_details { 6 } else { 0 } + 4 + row;
            mouse.add_area(x + 2, y, right_size.saturating_sub(4), 1, Some(Hit::Row { list: "ws-branches", index }), None);
            mouse.add_area(x + 4, y, 3, 1, Some(Hit::Target { name: "ws-branch-check", index }), None);
        }
    }
    if let Some(error) = current.as_ref().and_then(|r| app.s.borrow().errors.get(r).cloned()) {
        branch_lines.push(c::red(&safe(&error)));
    }
    if snapshot.is_some() && list.is_empty() {
        branch_lines.push(c::muted(&t!("Chưa có nhánh nguồn. Nhấn f để đồng bộ remote.")));
    }
    while branch_lines.len() < branch_height.saturating_sub(4) {
        branch_lines.push(String::new());
    }
    let selected_count = picks.map(|p| p.len()).unwrap_or(0);
    let pending = list.iter().filter(|b| !b.merged).count();
    let counts = if pending == list.len() {
        t!("{0}/{1} nhánh được chọn", selected_count, list.len())
    } else {
        t!("{0}/{1} nhánh được chọn · {2} có commit mới", selected_count, list.len(), pending)
    };
    branch_lines.push(if decorated && snapshot.is_none() {
        String::new()
    } else if decorated {
        let room = right_size.saturating_sub(4);
        let keys = [("Space", t!("chọn")), ("m", "merge".to_string())];
        let both = kapygit_tui::render::screen::width(&counts) + kapygit_tui::render::screen::width(&kapygit_tui::views::common::hint_keys(&keys)) < room;
        kapygit_tui::views::common::status_and_keys(&c::muted(&counts), if both { &keys } else { &keys[1..] }, room)
    } else {
        t!("{0}   {1}  {2}", c::violet(&format!("↳ {}", safe(&target))), c::muted(&counts), c::cyan("m merge"))
    });
    if current.is_none() {
        branch_lines = vec![
            c::cyan(&c::bold(&t!("  Git gọn gàng. Tất cả ở một nơi."))),
            String::new(),
            c::muted(&t!("  01  Thêm repository của bạn")),
            c::muted(&t!("  02  Chọn nhánh cần tích hợp")),
            c::muted(&t!("  03  Xem preview và merge vào dev")),
            String::new(),
            keycap("a", &t!("Thêm repo đầu tiên")),
        ];
        let agent = kapygit_tui::render::icons::icons().agent;
        if !agent.is_empty() {
            branch_lines.push(String::new());
            branch_lines.push(c::violet(&t!("  {0} Dùng với AI agent: kapygit mcp install <client>", agent)));
        }
    }
    let filter = app.s.borrow().repo_filter.clone();
    let name = if decorated { t!("REPO TRONG WORKSPACE") } else { "REPOSITORIES".to_string() };
    let title = if filter == RepoFilter::All { name } else { format!("{name} · {} {}/{}", filter.label(), shown.len(), config.repos.len()) };
    let icons = kapygit_tui::render::icons::icons();
    let left = panel(&kapygit_tui::render::icons::with_icon(icons.workspace, &title), &repo_lines, left_size, content_height, pane == 0);
    let mut right = panel(
        &kapygit_tui::render::icons::with_icon(
            icons.branch,
            &if decorated { t!("NHÁNH NGUỒN · merge vào {0}", safe(&target)) } else { format!("BRANCHES → {}", safe(&target)) },
        ),
        &branch_lines,
        right_size,
        branch_height,
        pane == 1,
    );
    if show_details || pane == 2 {
        let info_lines = match &current {
            Some(root) => {
                let info = repo_info(&config, root);
                let (text, color) = app.connection(root, Some(running));
                let next = decorated.then(|| next_step(app, root, &target, right_size.saturating_sub(4))).flatten();
                let detail = [info.group.as_ref().map(|g| t!("nhóm {0}", g)), Some(info.notes.clone()).filter(|n| !n.is_empty())]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                vec![
                    align(
                        &c::bold(&app.label(root)),
                        &color(&format!(
                            "{} {text}",
                            if decorated && running.contains(root) {
                                progress::spinner()
                            } else if text == "offline" {
                                icons.offline
                            } else {
                                icons.online
                            }
                        )),
                        right_size.saturating_sub(4),
                    ),
                    match (&next, detail.is_empty()) {
                        // The next step takes the row of the notes, which join the path.
                        (Some(_), false) => {
                            let room = right_size.saturating_sub(4);
                            let notes = fit(&safe(&detail), kapygit_tui::render::screen::width(&safe(&detail)).min(room / 2));
                            let path = short_path(root, room.saturating_sub(kapygit_tui::render::screen::width(&notes) + 2), &flows::home());
                            align(&c::dim(&path), &c::muted(&notes), room)
                        }
                        _ => c::dim(&short_path(root, right_size.saturating_sub(4), &flows::home())),
                    },
                    next.unwrap_or_else(|| safe(&if detail.is_empty() { t!("e: thêm tên, ghi chú và nhóm cho repo") } else { detail })),
                    match app.s.borrow().snapshots.get(root).filter(|s| !s.operation.is_empty() && icons.decorated) {
                        // Where a stopped merge stands and the two keys that move it on.
                        Some(s) => format!(
                            "{}  {}",
                            c::bold(&c::red(&format!("⚠ {}", safe(&kapygit_tui::views::common::operation_text(s, false))))),
                            c::muted(&if s.changes.conflicts > 0 { t!("z giải quyết · A hủy") } else { t!("z hoàn tất · A hủy") })
                        ),
                        None => {
                            format!("{} {}   {} {}", c::muted("Sync"), ago(info.last_sync_at.as_deref()), c::muted("Merge"), ago(info.last_merge_at.as_deref()))
                        }
                    },
                ]
            }
            None => vec![t!("Thêm repo để bắt đầu"), t!("Danh sách và log được tự động lưu."), String::new(), t!("a thêm repo · s quét thư mục")],
        };
        let overview = panel(
            &kapygit_tui::render::icons::with_icon(icons.overview, &if decorated { t!("REPO ĐANG CHỌN") } else { "REPO OVERVIEW".to_string() }),
            &info_lines,
            right_size,
            if show_details { 7 } else { content_height },
            pane == 2,
        );
        right = if show_details { stack_panels(&[overview, right], pane != 0) } else { overview };
    }
    left.iter().enumerate().map(|(i, line)| format!("{line} {}", right.get(i).cloned().unwrap_or_default())).collect()
}

fn footer_buttons(app: &Shared, view: &Option<ModalRef>) -> Vec<Button> {
    let kind = kind_of(view);
    let pane = app.s.borrow().pane;
    let graph_focus = app.graph().map(|g| g.borrow().focus);
    let commit_focus = app.commit_browser().map(|c| c.borrow().focus);
    let inspect = app.inspect();
    let inspect_kind = inspect.as_ref().map(|b| b.borrow().data.kind);
    let inspect_focus = inspect.as_ref().map(|b| b.borrow().focus);
    let settings = app.settings();
    let section = settings.as_ref().map(|b| b.borrow().section);
    let to_buttons = |items: Vec<(&'static str, String)>| items.into_iter().map(|(k, l)| (k.to_string(), l)).collect::<Vec<Button>>();
    let mut actions: Vec<Button> = Vec::new();
    if kind == Some(ModalKind::Inspect)
        && let Some(kind) = inspect_kind
    {
        actions.extend(inspect_buttons(kind));
        // Conflicted files: the keys that settle them come first, naming the two sides.
        let conflicted = inspect.as_ref().is_some_and(|b| b.borrow().data.items.iter().any(|item| item.conflict));
        if conflicted
            && matches!(kind, kapygit_core::git::inspect::InspectKind::Working | kapygit_core::git::inspect::InspectKind::Conflicts)
            && kapygit_tui::render::icons::icons().decorated
        {
            let root = inspect.as_ref().map(|b| b.borrow().data.root.to_string_lossy().into_owned());
            let theirs = root.and_then(|r| app.s.borrow().snapshots.get(&r).and_then(|s| s.merging.clone()));
            actions.retain(|(key, _)| !["o", "t", "m"].contains(&key.as_str()));
            let mut front = vec![
                button("o", &t!("Giữ HEAD (ours)")),
                button(
                    "t",
                    &match theirs {
                        Some(name) => t!("Giữ {0} (theirs)", name),
                        None => t!("Giữ bản theirs"),
                    },
                ),
                button("e", &t!("Sửa tay")),
                button("m", &t!("Hoàn tất / hủy")),
            ];
            actions.retain(|(key, _)| key != "e");
            front.append(&mut actions);
            actions = front;
        }
    }
    if kind == Some(ModalKind::Workers) {
        actions.extend(to_buttons(action_buttons(Context::Workers, 0)));
    }
    if kind == Some(ModalKind::Logs) {
        actions.extend(to_buttons(action_buttons(Context::Logs, 0)));
    }
    if kind == Some(ModalKind::Commit)
        && let Some(focus) = commit_focus
    {
        actions.extend(to_buttons(action_buttons(Context::Commit, focus)));
    }
    if kind == Some(ModalKind::Settings) && section == Some(Section::App) {
        actions.extend(to_buttons(action_buttons(Context::Settings, 0)));
    }
    if kind == Some(ModalKind::Settings)
        && section == Some(Section::Git)
        && let Some(settings) = &settings
    {
        actions.extend(identity_buttons(settings.borrow().scope));
    }
    // A merge stopped in the current repository: its next steps come first.
    if view.is_none() && kapygit_tui::render::icons::icons().decorated {
        let merge = app.current().and_then(|root| app.s.borrow().snapshots.get(&root).filter(|s| s.operation == "MERGE_HEAD").map(|s| s.changes.conflicts));
        if let Some(conflicts) = merge {
            actions.insert(0, button("z", &if conflicts > 0 { t!("Giải quyết xung đột") } else { t!("Hoàn tất merge") }));
            actions.insert(1, button("A", &t!("Hủy merge")));
        }
    }
    actions.extend(footer_actions(view.is_some(), kind == Some(ModalKind::Graph), graph_focus));
    if view.is_none() && pane != 0 {
        actions.push(button("Esc", &t!("danh sách repo")));
    }
    let state = app.action_state(None);
    let available = state.context.map(|c| context_actions(c, "")).unwrap_or_default();
    let inspect_main = view.as_ref().is_some_and(|v| v.borrow().main_page.is_some());
    actions
        .into_iter()
        .filter(|(key, _)| key != "Space" || (view.is_none() && pane != 2) || (kind == Some(ModalKind::Inspect) && inspect_kind.is_some_and(multi_select)))
        .filter(|(key, _)| {
            key != "Tab"
                || view.is_none()
                || matches!(kind, Some(ModalKind::Graph | ModalKind::Commit | ModalKind::Inspect))
                || (kind == Some(ModalKind::Settings) && section == Some(Section::Git))
        })
        .filter(|(key, _)| {
            key != "Esc"
                || (view.is_none() && pane != 0)
                || kind == Some(ModalKind::Commit)
                || (kind == Some(ModalKind::Inspect) && (!inspect_main || inspect_focus == Some(1)))
                || (kind == Some(ModalKind::Graph) && graph_focus == Some(1))
        })
        .map(|(key, label)| {
            if key != "Esc" {
                return (key, label);
            }
            if kind == Some(ModalKind::Graph) {
                (key, t!("danh sách branch"))
            } else if kind == Some(ModalKind::Commit) && commit_focus == Some(1) {
                (key, t!("danh sách file"))
            } else if kind == Some(ModalKind::Inspect) && inspect_focus == Some(1) {
                (key, t!("danh sách"))
            } else {
                (key, label)
            }
        })
        .map(|(key, label)| {
            if view.is_none() && key == "Enter" && pane != 0 {
                (key, if pane == 2 { t!("chi tiết repo") } else { t!("chi tiết branch") })
            } else {
                (key, label)
            }
        })
        .map(|(key, label)| match (kapygit_tui::render::icons::icons().decorated, key.as_str(), label.as_str()) {
            (true, "Enter", "Overview") => (key, t!("chi tiết repo")),
            (true, "?", "help") => (key, t!("trợ giúp")),
            _ => (key, label),
        })
        .map(|(key, label)| match available.iter().find(|a| a.key == key) {
            Some(action) => (app.effective_key(action), label),
            None => (key, label),
        })
        .collect()
}

pub fn status_line(app: &Shared, view: &Option<ModalRef>, activity_rows: usize, mouse: &mut MouseMap, footer_y: usize, size: usize) -> String {
    let s = app.s.borrow();
    let shown_notice = if !s.notice.is_empty() { s.notice.clone() } else { String::new() };
    let level = if !s.notice.is_empty() { s.notice_level } else { NoticeLevel::Info };
    drop(s);
    let shown_notice = if shown_notice.is_empty() { app.view_notice(view) } else { shown_notice };
    let kind = kind_of(view);
    let status_root = if view.is_none() {
        app.current()
    } else if matches!(kind, Some(ModalKind::Graph | ModalKind::Commit)) && app.graph().is_some() {
        app.graph().map(|g| g.borrow().data.root.to_string_lossy().into_owned())
    } else {
        app.current()
    };
    let snapshot = status_root.as_ref().and_then(|r| app.s.borrow().snapshots.get(r).cloned());
    let latest = if activity_rows > 0 || kind == Some(ModalKind::Logs) { None } else { app.journal.borrow().entries.last().cloned() };
    mouse.add(0, footer_y, size, if latest.is_some() { 1 } else { 0 }, Some(Hit::Key("5".into())), None);
    if let Some(running) = app.progress() {
        if running.stop == Stop::Offered {
            let cells = kapygit_tui::render::screen::width(&progress::stop_hint());
            mouse.add(size.saturating_sub(cells + 1), footer_y, cells, 1, Some(Hit::Target { name: "op.stop", index: 0 }), None);
        }
        return progress::line(&running, size.saturating_sub(2));
    }
    if !shown_notice.is_empty() {
        let (paint, mark): (c::Paint, &str) = match level {
            NoticeLevel::Success => (c::green, "✓"),
            NoticeLevel::Error => (c::red, "!"),
            NoticeLevel::Info => (c::cyan, "›"),
            NoticeLevel::Stopped => (c::yellow, if kapygit_tui::render::icons::icons().is_ascii() { "!" } else { "■" }),
        };
        return paint(&format!("{mark} {}", safe(&shown_notice)));
    }
    // When the shown state was read: a clock time (it never goes stale on screen), or "cache" while
    // the saved snapshot from the last session is all there is.
    let read = status_root.as_ref().and_then(|root| {
        if app.s.borrow().cached_roots.contains(root) {
            return Some(c::dim(&t!(" · cache")));
        }
        let at = snapshot.as_ref()?.read_at.as_deref().and_then(parse_iso)?;
        Some(c::dim(&t!(" · đọc lúc {0}", format_time(at))))
    });
    let repo = match &status_root {
        Some(root) => format!(
            "{}{}{}",
            c::bold(&app.label(root)),
            snapshot.map(|s| c::muted(&format!(" · {}", safe(&s.branch)))).unwrap_or_default(),
            read.unwrap_or_default()
        ),
        None => c::muted(&t!("Nhấn a để thêm repo đầu tiên")),
    };
    let latest = match latest {
        Some(entry) => {
            let paint: c::Paint = match entry.level {
                Level::Error => c::red,
                Level::Success => c::green,
                Level::Info => c::muted,
            };
            let time = parse_iso(&entry.timestamp).map(format_time).unwrap_or_default();
            // Separated from the repository part and split into time, repository and message,
            // so the latest activity does not read as one run of text.
            let repo = entry.repo.as_ref().map(|r| format!("{} ", c::bold(&app.label(r)))).unwrap_or_default();
            format!("   {}  {}  {repo}{}", c::dim(kapygit_tui::render::icons::icons().borders[1]), c::dim(&time), paint(&safe(&entry.message)))
        }
        None => String::new(),
    };
    t!("{0}  {1}{2}", c::green(kapygit_core::actions::text("ready")), repo, latest)
}

/// What the footer of the last frame was laid out from, and the result.
type FooterLayout = ((usize, Vec<kapygit_tui::views::common::Button>, bool), (Vec<kapygit_tui::views::common::Button>, usize));

thread_local! {
    static FOOTER: RefCell<Option<FooterLayout>> = const { RefCell::new(None) };
}

/// The footer buttons that fit in two rows, and how many rows the footer takes. The height is
/// measured with the "Esc · danh sách repo" button the repo pane adds, so moving between panes
/// never moves the status line. Frames repeat the same footer, so the last layout is reused.
fn footer_layout(buttons: Vec<kapygit_tui::views::common::Button>, size: usize, repo_pane: bool) -> (Vec<kapygit_tui::views::common::Button>, usize) {
    let key = (size, buttons, repo_pane);
    if let Some(hit) = FOOTER.with(|cache| cache.borrow().as_ref().filter(|(cached, _)| *cached == key).map(|(_, layout)| layout.clone())) {
        return hit;
    }
    let actions = kapygit_tui::views::common::trim_footer(key.1.clone(), size, 2);
    let mut measured = actions.clone();
    if repo_pane {
        measured.push(button("Esc", &t!("danh sách repo")));
    }
    let height = flow_buttons(&kapygit_tui::views::common::trim_footer(measured, size, 2), size, None).len();
    FOOTER.with(|cache| *cache.borrow_mut() = Some((key, (actions.clone(), height))));
    (actions, height)
}

/// Minutes since the newest entry of an AI agent session, when it is under ten minutes old.
fn agent_minutes(app: &Shared) -> Option<u64> {
    let journal = app.journal.borrow();
    let last = journal.entries.iter().rev().take(200).find(|entry| entry.from_agent())?;
    let at = kapygit_core::time::parse_iso(&last.timestamp)?;
    let minutes = (kapygit_core::time::now_millis().saturating_sub(at).max(0) / 60_000) as u64;
    (minutes < 10).then_some(minutes)
}

/// Builds and outputs the current frame.
pub fn render_now(app: &Shared) {
    let view = background_modal(app.modal());
    if let Some(browser) = view.as_ref().and_then(|v| v.borrow().browser.clone()) {
        app.s.borrow_mut().inspect = Some(browser);
    }
    {
        let s = app.s.borrow();
        if s.exiting || s.external_active {
            return;
        }
    }
    let (cols, rows) = app.size.get();
    if cols < 74 || rows < 24 {
        app.terminal.borrow_mut().reset();
        {
            let mut s = app.s.borrow_mut();
            s.previous_screen.clear();
            s.dialog_backdrop = None;
        }
        let busy = app.s.borrow().busy.clone();
        let text = t!(
            "\x1b[H\x1b[2J{0} {1}\r\nCần terminal ít nhất 74 × 24 (hiện {2} × {3}).\r\n{4}\r\n",
            c::cyan("Kapybara Git"),
            c::dim(&format!("v{}", app_version())),
            cols,
            rows,
            safe(&if busy.is_empty() { t!("Phóng to cửa sổ hoặc nhấn q để thoát.") } else { busy })
        );
        if !app.test_driver {
            crate::terminal::write_plain(&text);
        }
        return;
    }
    let size = cols - 2;
    let page = main_page_for(app.modal());
    let owner = interaction_dialog(app);
    let config = app.config();
    let backdrop_key = {
        let s = app.s.borrow();
        let steps = s.running.as_ref().map(|running| (running.since.shows(), running.started.len(), running.finished.len()));
        format!("{cols}:{rows}:{}:{:?}:{:?}:{}:{}:{steps:?}", canvas(), config.side_panel_percent, config.wrap_diff, s.busy, s.shutting_down)
    };
    let cached = {
        let s = app.s.borrow();
        match (&owner, &s.dialog_backdrop) {
            (Some(owner), Some((backdrop_owner, key, lines))) if owner.same(backdrop_owner) && *key == backdrop_key => Some(lines.clone()),
            _ => None,
        }
    };
    let mut map = MouseMap::new();
    let mut output: Vec<String> = match cached {
        Some(lines) => lines,
        None => {
            let mut context_modal = view.clone();
            while let Some(parent) =
                context_modal.as_ref().filter(|m| matches!(m.borrow().kind, None | Some(ModalKind::Menu))).and_then(|m| m.borrow().parent.clone())
            {
                context_modal = Some(parent);
            }
            let inspecting = matches!(kind_of(&context_modal), Some(ModalKind::Graph | ModalKind::Commit | ModalKind::Settings | ModalKind::Inspect))
                || view.as_ref().is_some_and(|v| {
                    let v = v.borrow();
                    v.back_to_graph || v.back_to_commit || v.back_to_settings
                });
            let compact = inspecting || view.is_some() || rows < 40 || cols < 90;
            let activity_height = if view.is_none() && rows >= 30 { if rows >= 40 { 8 } else { 6 } } else { 0 };
            let pane = app.s.borrow().pane;
            let (actions, menu_height) = footer_layout(footer_buttons(app, &view), size, view.is_none() && pane == 0);
            let healthy = app.s.borrow().snapshots.values().filter(|r| r.dirty == 0 && r.operation.is_empty()).count();
            let jobs = app.pool.jobs();
            let running: HashSet<String> =
                jobs.iter().filter(|j| j.kind == "check" && matches!(j.status, JobStatus::Queued | JobStatus::Running)).flat_map(|j| j.roots.clone()).collect();
            let online = config.repos.iter().filter(|r| app.connection(r, Some(&running)).0 == "online").count();
            let active = jobs.iter().filter(|j| j.status == JobStatus::Running).count();
            let queued = jobs.iter().filter(|j| j.status == JobStatus::Queued).count();
            let workers = app
                .pool
                .workers()
                .iter()
                .filter(|w| !matches!(w.status, kapygit_core::jobs::WorkerState::Failed | kapygit_core::jobs::WorkerState::Stopped))
                .count();
            let state = HeaderState {
                page: Some(page),
                repos: config.repos.len(),
                clean: healthy,
                online,
                checked: app.s.borrow().checked.len(),
                target: app.target_for(None),
                workers,
                active,
                queued,
                crumbs: breadcrumb(app, &view, page),
                agent_minutes: agent_minutes(app),
                update: super::update::header_mark(app),
            };
            let head = header(size, compact, &state, Some(&mut map));
            // Icon sets draw a rule between the status line and the key rows, so the keys never read
            // as part of the status; `classic` keeps the 1.x rows.
            let separator = usize::from(kapygit_tui::render::icons::icons().decorated);
            let content_height = rows.saturating_sub(activity_height + head.len() + menu_height + 2 + separator);
            let mut body_mouse = Body { map: &mut map, y: head.len() };
            let label = |root: &str| app.label(root);
            let body: Vec<String> = match kind_of(&view) {
                None => render_workspace(app, &mut body_mouse, size, content_height, &running),
                Some(ModalKind::Logs) => {
                    app.s.borrow_mut().visible_log_rows = content_height.saturating_sub(7).max(1);
                    let config = app.config();
                    let label = |root: &str| safe(&kapygit_core::config::repo_name(&config, root));
                    let filter = app.s.borrow().log_browser.filter.repo.clone();
                    let index = filter.as_ref().and_then(|root| config.repos.iter().position(|r| r == root)).map(|i| i as isize).unwrap_or(-1);
                    let snapshot = filter.as_ref().and_then(|root| app.s.borrow().snapshots.get(root).cloned());
                    let name = filter.as_deref().map(|root| app.label(root)).unwrap_or_else(|| t!("mọi repo trong Workspace"));
                    let mut lines = vec![render_repo_switcher_with(
                        &name,
                        index,
                        config.repos.len(),
                        size,
                        Some(&mut body_mouse),
                        (snapshot.as_deref(), false, false),
                        RepoSwitch { picker: "r", all: true },
                    )];
                    let mut logs_mouse = Body { map: body_mouse.map, y: body_mouse.y + 1 };
                    let journal = app.journal.borrow();
                    let mut s = app.s.borrow_mut();
                    lines.extend(render_logs(&mut s.log_browser, &journal, size, content_height.saturating_sub(1), &label, Some(&mut logs_mouse)));
                    lines
                }
                Some(ModalKind::Workers) => {
                    let view_ref = view.clone().unwrap();
                    let count = content_height.saturating_sub(if content_height >= 15 { 6 } else { 0 }).saturating_sub(4).max(1);
                    let reversed: Vec<_> = jobs.iter().rev().collect();
                    let (cursor, offset) = {
                        let mut v = view_ref.borrow_mut();
                        let index = match &v.job_id {
                            Some(id) => reversed.iter().position(|j| &j.id == id).map(|i| i as isize).unwrap_or(-1),
                            None => v.cursor.unwrap_or(0) as isize,
                        };
                        let cursor = index.clamp(0, reversed.len() as isize - 1).max(0) as usize;
                        v.cursor = Some(cursor);
                        v.job_id = reversed.get(cursor).map(|j| j.id.clone());
                        let mut offset = v.offset.max(0) as usize;
                        if cursor < offset {
                            offset = cursor;
                        }
                        if cursor >= offset + count {
                            offset = cursor + 1 - count;
                        }
                        offset = offset.min(jobs.len().saturating_sub(count));
                        v.offset = offset as isize;
                        (cursor, offset)
                    };
                    let lines = worker_view(
                        &app.pool.workers(),
                        &jobs,
                        size,
                        content_height,
                        offset,
                        &label,
                        Some(&mut body_mouse),
                        cursor,
                        kapygit_core::time::now_millis(),
                    );
                    body_mouse.add_area(0, 0, size, content_height, None, Some(Hit::Scroll { list: "workers" }));
                    lines
                }
                Some(ModalKind::Graph) => match app.graph() {
                    Some(browser) => {
                        let root = browser.borrow().data.root.to_string_lossy().into_owned();
                        let selected = browser.borrow().selected_commit().map(|commit| commit.sha.clone());
                        if let Some(sha) = selected {
                            flows::prefetch_commit(app, &root, &sha);
                        }
                        let index = config.repos.iter().position(|r| *r == root).map(|i| i as isize).unwrap_or(-1);
                        let snapshot = app.s.borrow().snapshots.get(&root).cloned();
                        let dirty = browser.borrow().data.dirty;
                        // The switcher shows the graph's dirty count with the last status read's operation.
                        let indicator = RepoStatus {
                            changes: Default::default(),
                            path: root.clone(),
                            branch: String::new(),
                            dirty,
                            operation: snapshot.as_ref().map(|s| s.operation.clone()).unwrap_or_default(),
                            merging: snapshot.as_ref().and_then(|s| s.merging.clone()),
                            common_dir: None,
                            // The switcher only asks whether a branch is ahead or behind: copy those alone,
                            // not every branch of the repo on every frame.
                            branches: browser
                                .borrow()
                                .data
                                .branches
                                .iter()
                                .filter(|b| b.ahead > 0 || b.behind > 0)
                                .map(|b| kapygit_core::git::status::Branch {
                                    name: b.name.clone(),
                                    sha: b.sha.clone(),
                                    upstream: b.upstream.clone(),
                                    ahead: b.ahead,
                                    behind: b.behind,
                                    current: b.current,
                                    merged: false,
                                })
                                .collect(),
                            remotes: Vec::new(),
                            read_at: None,
                        };
                        let mut lines = vec![render_repo_switcher(
                            &app.label(&root),
                            index,
                            config.repos.len(),
                            size,
                            Some(&mut body_mouse),
                            (Some(&indicator), false, false),
                        )];
                        let mut graph_mouse = Body { map: body_mouse.map, y: body_mouse.y + 1 };
                        lines.extend(render_graph(
                            &mut browser.borrow_mut(),
                            size,
                            content_height.saturating_sub(1),
                            &app.label(&root),
                            Some(&mut graph_mouse),
                            &config.protected(),
                        ));
                        lines
                    }
                    None => Vec::new(),
                },
                Some(ModalKind::Commit) => {
                    app.commit_browser().map(|b| render_commit(&mut b.borrow_mut(), size, content_height, Some(&mut body_mouse))).unwrap_or_default()
                }
                Some(ModalKind::Settings) => app
                    .settings()
                    .map(|b| {
                        // The settings first (every row when there is room), then the worker cards of
                        // the former Workers page, then the latest tasks while rows remain.
                        let settings_rows: usize = if kapygit_tui::render::icons::icons().decorated { 21 } else { 20 };
                        const CARDS: usize = 6;
                        b.borrow_mut().workers = workers_summary(app);
                        b.borrow_mut().version = super::update::settings_state(app);
                        let workers = app.pool.workers();
                        let settings_height = if content_height >= 11 + CARDS { settings_rows.min(content_height - CARDS) } else { content_height };
                        let room = content_height - settings_height;
                        b.borrow_mut().worker_lines = if room >= CARDS { Vec::new() } else { worker_lines(app) };
                        let mut lines = render_settings(&mut b.borrow_mut(), size, settings_height, &app.git_version, Some(&mut body_mouse));
                        if room >= CARDS {
                            lines.extend(kapygit_tui::views::common::worker_cards(&workers, &jobs, size, kapygit_core::time::now_millis()));
                            let jobs_height = room - CARDS;
                            if jobs_height >= 4 {
                                lines.extend(kapygit_tui::views::common::job_table(&jobs, size, jobs_height, &label, kapygit_core::time::now_millis()));
                            }
                        }
                        while lines.len() < content_height {
                            lines.push(String::new());
                        }
                        lines
                    })
                    .unwrap_or_default(),
                Some(ModalKind::Inspect) => match app.inspect() {
                    // Stash and Tag tabs switch repositories like Branch.
                    Some(b) if view.as_ref().is_some_and(|v| v.borrow().main_page.is_some()) => {
                        let root = b.borrow().data.root.to_string_lossy().into_owned();
                        let index = config.repos.iter().position(|r| *r == root).map(|i| i as isize).unwrap_or(-1);
                        let snapshot = app.s.borrow().snapshots.get(&root).cloned();
                        let mut lines = vec![render_repo_switcher(
                            &app.label(&root),
                            index,
                            config.repos.len(),
                            size,
                            Some(&mut body_mouse),
                            (snapshot.as_deref(), false, false),
                        )];
                        let mut page_mouse = Body { map: body_mouse.map, y: body_mouse.y + 1 };
                        lines.extend(render_inspect(&mut b.borrow_mut(), size, content_height.saturating_sub(1), Some(&mut page_mouse)));
                        lines
                    }
                    Some(b) => render_inspect(&mut b.borrow_mut(), size, content_height, Some(&mut body_mouse)),
                    None => Vec::new(),
                },
                Some(ModalKind::Menu) => Vec::new(),
            };
            let activity_rows = if activity_height > 0 {
                let journal = app.journal.borrow();
                activity(&journal.entries, size, activity_height, &label, &journal.error())
            } else {
                Vec::new()
            };
            map.add(0, head.len() + body.len(), size, activity_rows.len(), Some(Hit::Key("5".into())), None);
            let footer_y = head.len() + body.len() + activity_rows.len();
            let status = status_line(app, &view, activity_rows.len(), &mut map, footer_y, size);
            let mut footer_mouse = Body { map: &mut map, y: footer_y + 1 + separator };
            let mut buttons = flow_buttons(&actions, size, Some(&mut footer_mouse));
            // Keys wait while an operation runs: they step back, and Esc on the status line is the
            // one that works.
            if separator > 0 && app.busy() && app.progress().is_some() {
                buttons = buttons.iter().map(|row| c::dim(&plain(row))).collect();
            }
            while buttons.len() < menu_height {
                buttons.push(String::new());
            }
            let mut output = head;
            output.extend(body);
            output.extend(activity_rows);
            output.push(surface(&fit(&format!(" {status}"), size), 236));
            if separator > 0 {
                output.push(c::edge(&kapygit_tui::render::icons::icons().borders[0].repeat(size)));
            }
            output.extend(buttons);
            // Keep the dimmed page still while editing; closing/resize/busy changes rebuild it.
            app.s.borrow_mut().dialog_backdrop = owner.clone().map(|owner| (owner, backdrop_key.clone(), output.clone()));
            output
        }
    };
    let mut dialog = None;
    if interaction_dialog(app).is_some() {
        map = MouseMap::new();
        let mut model = dialog_model(app);
        model.progress = app.progress().filter(|_| app.busy());
        let layout = {
            let mut s = app.s.borrow_mut();
            render_dialog(&output, size, rows - 1, &model, Some(&mut map), &mut s.dialog_cache)
        };
        output = layout.lines.clone();
        let is_text = app.prompt().is_none() && kind_of(&app.modal()) != Some(ModalKind::Menu);
        if is_text {
            app.s.borrow_mut().dialog_offset = layout.offset;
        }
        dialog = Some((layout, model.kind));
    }
    *app.mouse.borrow_mut() = map;
    let lines: Vec<String> = output.iter().take(rows - 1).map(|line| fit(line, size)).collect();
    let screen = format!("{cols}:{rows}:{}\n{}", canvas(), lines.join("\n"));
    let driver_busy = app.busy() || app.pool.has_work() || app.activity.get() > 0 || app.s.borrow().metadata_pending > 0;
    let (changed, input_changed, busy_changed) = {
        let s = app.s.borrow();
        (screen != s.previous_screen, Some(s.driver_input_revision) != s.previous_driver_input_revision, Some(driver_busy) != s.previous_driver_busy)
    };
    if changed || (app.test_driver && (busy_changed || input_changed)) {
        if app.test_driver {
            let s = app.s.borrow();
            let modal = s.modal.clone();
            let graph = s.graph.clone();
            let commit = s.commit.clone();
            let settings = s.settings.clone();
            let inspect = s.inspect.clone();
            let workers_view = view.as_ref().filter(|v| v.borrow().kind == Some(ModalKind::Workers)).cloned();
            let frame = json!({
                "type": "frame",
                "busy": driver_busy,
                "view": modal.as_ref().map(|m| m.borrow().kind.map(|k| k.name()).unwrap_or("dialog")).unwrap_or("workspace"),
                "page": page.name(),
                "confirm": modal.as_ref().is_some_and(|m| m.borrow().confirm),
                "dialog": dialog.as_ref().map(|(d, kind)| json!({"x": d.x, "y": d.y, "width": d.width, "height": d.height, "kind": match kind {
                    DialogKind::Input => "input", DialogKind::Confirm => "confirm", DialogKind::Menu => "menu", DialogKind::Message => "message" }, "focus": s.dialog_focus})),
                "prompt": s.prompt.as_ref().map(|p| p.borrow().kind),
                "lines": output.iter().map(|l| plain(l)).collect::<Vec<_>>(),
                "revision": s.view_revision,
                "statusReads": s.status_reads,
                "selection": {
                    "repo": s.repo_cursor,
                    "branch": s.branch_cursor,
                    "pane": s.pane,
                    "worker": workers_view.as_ref().and_then(|v| v.borrow().cursor),
                    "workerJob": workers_view.as_ref().and_then(|v| v.borrow().job_id.clone()),
                    "graphBranch": graph.as_ref().map(|g| g.borrow().branch_cursor),
                    "graphFocus": graph.as_ref().map(|g| g.borrow().focus),
                    "horizontal": graph.as_ref().map(|g| g.borrow().horizontal),
                    "commitFocus": commit.as_ref().map(|c| c.borrow().focus),
                    "commitFile": commit.as_ref().map(|c| c.borrow().file_cursor),
                    "log": s.log_browser.cursor,
                    "settings": settings.as_ref().map(|b| b.borrow().app_cursor),
                    "identity": settings.as_ref().map(|b| b.borrow().cursor),
                    "scope": settings.as_ref().map(|b| b.borrow().scope.as_str()),
                    "inspectFocus": inspect.as_ref().map(|b| b.borrow().focus),
                    "inspectOffset": inspect.as_ref().map(|b| b.borrow().offset),
                    "menu": modal.as_ref().filter(|m| m.borrow().kind == Some(ModalKind::Menu)).map(|m| m.borrow().offset),
                }
            });
            drop(s);
            crate::terminal::write_line(&frame.to_string());
        } else {
            let first = app.s.borrow().previous_screen.is_empty();
            if first {
                app.terminal.borrow_mut().reset();
            }
            let painted = app.terminal.borrow_mut().paint(&lines, cols, rows, &canvas());
            crate::terminal::write_plain(&painted);
        }
        let mut s = app.s.borrow_mut();
        s.previous_screen = screen;
        s.previous_driver_busy = Some(driver_busy);
        s.previous_driver_input_revision = Some(s.driver_input_revision);
    }
}
