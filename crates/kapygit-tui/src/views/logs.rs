//! The Logs page, ported from `src/log-view.ts`: filters, live/paused reading and the table.

use crate::mouse::{Areas, Hit};
use crate::render::screen::{ListViewport, color as c, fit, panel};
use kapygit_core::journal::{Journal, Level, LogEntry, LogFilter, filter_entries};
use kapygit_core::t;
use kapygit_core::text::safe;
use kapygit_core::time::parse_iso;

#[derive(Default)]
pub struct LogBrowser {
    pub filter: LogFilter,
    pub cursor: usize,
    pub live: bool,
    pub viewport: ListViewport,
    frozen: Option<Vec<LogEntry>>,
    cache_key: Option<(u64, bool, String)>,
    filtered: Vec<LogEntry>,
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Info => "INFO",
        Level::Success => "SUCCESS",
        Level::Error => "ERROR",
    }
}

impl LogBrowser {
    pub fn new() -> LogBrowser {
        LogBrowser { live: true, ..LogBrowser::default() }
    }
    /// Newest first, filtered; frozen while paused.
    pub fn entries(&mut self, journal: &Journal) -> &[LogEntry] {
        let key = (
            if self.frozen.is_some() { 0 } else { journal.revision() },
            self.frozen.is_some(),
            format!(
                "{:?}|{:?}|{:?}|{}|{:?}",
                self.filter.repo,
                self.filter.level,
                self.filter.session,
                self.filter.errors_only,
                self.filter.query.as_ref().map(|q| q.to_lowercase())
            ),
        );
        if self.cache_key.as_ref() != Some(&key) {
            let source = self.frozen.as_deref().unwrap_or(&journal.entries);
            self.filtered = filter_entries(source, &self.filter).into_iter().rev().cloned().collect();
            self.cache_key = Some(key);
        }
        &self.filtered
    }
    pub fn selected(&mut self, journal: &Journal) -> Option<LogEntry> {
        let cursor = self.cursor;
        self.entries(journal).get(cursor).cloned()
    }
    pub fn open(&mut self, repo: Option<String>) {
        self.filter = LogFilter { repo, ..LogFilter::default() };
        self.cursor = 0;
        self.live = true;
        self.frozen = None;
        self.cache_key = None;
    }
    fn pause(&mut self, journal: &Journal) {
        if self.live {
            self.frozen = Some(journal.entries.clone());
            self.live = false;
            self.cache_key = None;
        }
    }
    pub fn move_by(&mut self, journal: &Journal, delta: isize) {
        self.pause(journal);
        let len = self.entries(journal).len();
        self.cursor = (self.cursor as isize + delta).clamp(0, len.saturating_sub(1) as isize) as usize;
    }
    pub fn jump(&mut self, journal: &Journal, last: bool) {
        self.pause(journal);
        let len = self.entries(journal).len();
        self.cursor = if last { len.saturating_sub(1) } else { 0 };
    }
    pub fn toggle_live(&mut self, journal: &Journal) {
        if self.live {
            self.pause(journal);
        } else {
            self.frozen = None;
            self.live = true;
            self.cursor = 0;
            self.cache_key = None;
        }
    }
    pub fn cycle_repo(&mut self, journal: &Journal, roots: &[String]) {
        let mut repos: Vec<String> = Vec::new();
        for root in roots.iter().cloned().chain(journal.entries.iter().filter_map(|entry| entry.repo.clone())) {
            if !repos.contains(&root) {
                repos.push(root);
            }
        }
        let options: Vec<Option<String>> = std::iter::once(None).chain(repos.into_iter().map(Some)).collect();
        let index = options.iter().position(|option| *option == self.filter.repo).map(|i| i as isize).unwrap_or(-1);
        self.filter.repo = options[((index + 1) as usize) % options.len()].clone();
        self.cursor = 0;
    }
    pub fn cycle_level(&mut self) {
        let levels = [None, Some(Level::Error), Some(Level::Success), Some(Level::Info)];
        let index = levels.iter().position(|level| *level == self.filter.level).map(|i| i as isize).unwrap_or(-1);
        self.filter.level = levels[((index + 1) as usize) % levels.len()];
        self.filter.errors_only = false;
        self.cursor = 0;
    }
    pub fn toggle_errors(&mut self) {
        self.filter.level = if self.filter.level == Some(Level::Error) { None } else { Some(Level::Error) };
        self.filter.errors_only = false;
        self.cursor = 0;
    }
    /// All sessions → this session → AI agents (when they wrote anything) → all sessions.
    pub fn toggle_session(&mut self, journal: &Journal) {
        let agent = kapygit_core::journal::AGENT_SESSION_PREFIX;
        let agents_wrote = journal.entries.iter().any(LogEntry::from_agent);
        self.filter.session = match self.filter.session.as_deref() {
            None => Some(journal.session.clone()),
            Some(session) if session != agent && agents_wrote => Some(agent.to_string()),
            _ => None,
        };
        self.cursor = 0;
    }
    pub fn search(&mut self, query: &str) {
        self.filter.query = Some(query.to_string());
        self.cursor = 0;
    }
    pub fn reset_filters(&mut self) {
        self.filter = LogFilter::default();
        self.cursor = 0;
    }
}

/// `HH:MM:SS DD/MM` in local time.
fn stamp(timestamp: &str) -> String {
    use chrono::Datelike;
    match parse_iso(timestamp).and_then(crate::render::screen::display_time) {
        Some(time) => format!("{} {:02}/{:02}", time.format("%H:%M:%S"), time.day(), time.month()),
        None => String::new(),
    }
}

pub fn render_logs(
    browser: &mut LogBrowser,
    journal: &Journal,
    size: usize,
    height: usize,
    repo_label: &dyn Fn(&str) -> String,
    mouse: Option<&mut dyn Areas>,
) -> Vec<String> {
    let entries: Vec<LogEntry> = browser.entries(journal).to_vec();
    browser.cursor = browser.cursor.min(entries.len().saturating_sub(1));
    let filter = browser.filter.clone();
    let count = height.saturating_sub(6).max(1);
    let icons = crate::render::icons::icons();
    let level_icon = |level: Level| match level {
        Level::Error => icons.failure,
        Level::Success => icons.success,
        Level::Info => icons.info,
    };
    // Room for "✓ SUCCESS" when the set has icons; the 1.x layout otherwise.
    let (time_width, level_width) = (14, if icons.decorated { 9 } else { 7 });
    let (repo_width, action_width) = if size >= 95 { (17, 16) } else { (11, 11) };
    // With room and icons, one more blank cell after each column so they do not run together.
    let (time_width, level_width, repo_width, action_width) = if size >= 95 && icons.decorated {
        (time_width + 1, level_width + 1, repo_width + 1, action_width + 1)
    } else {
        (time_width, level_width, repo_width, action_width)
    };
    let table_head = t!(
        "{0} {1} {2} {3} NỘI DUNG",
        fit(&t!("THỜI GIAN"), time_width),
        fit(&t!("MỨC"), level_width),
        fit("REPO", repo_width),
        fit(&t!("TÁC VỤ"), action_width)
    );
    let mut mouse = mouse;
    if let Some(mouse) = mouse.as_deref_mut() {
        mouse.add_area(0, 0, size, height, None, Some(Hit::Scroll { list: "logs" }));
    }
    let range = browser.viewport.show(entries.len(), browser.cursor, count);
    let mut rows: Vec<String> = Vec::new();
    for (row_index, index) in range.enumerate() {
        let entry = &entries[index];
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(2, row_index + 5, size.saturating_sub(4), 1, Some(Hit::Row { list: "logs", index }), None);
        }
        let severity: c::Paint = match entry.level {
            Level::Error => c::red,
            Level::Success => c::green,
            Level::Info => c::blue,
        };
        let repo = entry.repo.as_deref().map(repo_label).unwrap_or_else(|| t!("Ứng dụng"));
        let agent = entry.from_agent() && !icons.agent.is_empty();
        let row = t!(
            "{0} {1} {2} {3} {4}",
            // With icons the time steps back, so the level and the message lead the row.
            if icons.decorated { c::muted(&fit(&stamp(&entry.timestamp), time_width)) } else { fit(&stamp(&entry.timestamp), time_width) },
            severity(&fit(&crate::render::icons::with_icon(if level_width > 7 { level_icon(entry.level) } else { "" }, level_name(entry.level)), level_width)),
            if agent { c::violet(&fit(&format!("{} {repo}", icons.agent), repo_width)) } else { fit(&repo, repo_width) },
            fit(&if icons.decorated { action_label(&entry.action) } else { safe(&entry.action) }, action_width),
            safe(&entry.message)
        );
        rows.push(if index == browser.cursor { c::selected(&fit(&row, size.saturating_sub(4))) } else { row });
    }
    if entries.is_empty() {
        rows.push(c::muted(&t!("Không có log phù hợp. Nhấn 0 để bỏ bộ lọc.")));
    }
    while rows.len() < count {
        rows.push(String::new());
    }
    let title = t!(
        "LOGS · {0} bản ghi · {1} · {2}/{3}",
        entries.len(),
        if browser.live { "LIVE".to_string() } else { t!("TẠM DỪNG") },
        if entries.is_empty() { 0 } else { browser.cursor + 1 },
        entries.len()
    );
    let title = crate::render::icons::with_icon(icons.logs, &title);
    let error = journal.error();
    let all = t!("TẤT CẢ");
    let first = if !error.is_empty() {
        c::red(&error)
    } else {
        t!(
            "Repo: {0} · Mức: {1} · Phiên: {2}",
            filter.repo.as_deref().map(repo_label).unwrap_or_else(|| all.clone()),
            filter.level.map(|level| level_name(level).to_string()).unwrap_or_else(|| all.clone()),
            match filter.session.as_deref() {
                Some(kapygit_core::journal::AGENT_SESSION_PREFIX) => "AI".to_string(),
                Some(_) => t!("HIỆN TẠI"),
                None => all.clone(),
            }
        )
    };
    let query = filter.query.clone().filter(|q| !q.is_empty()).unwrap_or_else(|| t!("(không lọc)"));
    let mut lines = vec![
        first,
        c::muted(&t!("Tìm: {0} · {1}", query, if browser.live { t!("Tự cập nhật log mới") } else { t!("Đã giữ cố định danh sách để đọc") })),
        c::bold(&table_head),
    ];
    lines.extend(rows);
    panel(&title, &lines, size, height, true)
}

/// A log's task in words (icon sets only; classic shows the stored name, as in 1.x). Names
/// without a label, such as a worker's read jobs, show as they are stored.
pub fn action_label(action: &str) -> String {
    match action {
        "app" => t!("chung"),
        "connection" => t!("kết nối"),
        "worker.stop" => t!("dừng worker"),
        "sync" => t!("đồng bộ"),
        "sync.complete" => t!("đồng bộ xong"),
        "fetch" => "fetch".to_string(),
        "fetch.all" => t!("fetch tất cả"),
        "fetch.auto" => t!("tự fetch"),
        "fetch.complete" => t!("fetch xong"),
        "pull.all" => t!("pull tất cả"),
        "merge" => "merge".to_string(),
        "merge.batch" => "merge all".to_string(),
        "merge.complete" => t!("merge xong"),
        "merge.abort" => t!("hủy merge"),
        "merge.push" => t!("push sau merge"),
        "merge.push.preview" => t!("xem trước push"),
        "ai.merge" => t!("merge (AI)"),
        "operation" => t!("thao tác"),
        "refresh" => t!("làm mới"),
        "config.reload" => t!("nạp lại cấu hình"),
        "crash" => t!("lỗi dừng app"),
        "repo.add" => t!("thêm repo"),
        "repo.edit" => t!("sửa repo"),
        "repo.remove" => t!("bỏ repo"),
        "repo.rename" => t!("đổi tên repo"),
        "repo.group" => t!("nhóm repo"),
        "repo.openFolder" => t!("mở thư mục"),
        "storage" => t!("lưu trữ"),
        "storage.context" => t!("lưu ngữ cảnh"),
        "identity" => t!("danh tính Git"),
        "keybindings" => t!("phím tắt"),
        "target.change" => t!("đổi đích merge"),
        "git.config" => t!("cấu hình Git"),
        _ => safe(action),
    }
}
