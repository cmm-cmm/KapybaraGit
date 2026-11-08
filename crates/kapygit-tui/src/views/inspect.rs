//! Read-only inspectors (tags, working tree, stash, reflog, worktrees, submodules, conflicts).
//! Ported from `src/inspect-view.ts`; the key handling lives in the application.

use crate::mouse::{Areas, Hit};
use crate::render::screen::{ListViewport, color as c, fit, format_time, join_columns, panel, panel_width, surface};
use kapygit_core::actions::{Context, context_actions, text};
use kapygit_core::git::inspect::{InspectData, InspectItem, InspectKind};
use kapygit_core::search::Matcher;
use kapygit_core::t;
use kapygit_core::text::safe;
use kapygit_core::time::parse_iso;
use std::collections::BTreeSet;

pub fn inspect_title(kind: InspectKind) -> &'static str {
    match kind {
        InspectKind::Tags => "TAGS",
        InspectKind::Working => "WORKING TREE",
        InspectKind::Stash => "STASH",
        InspectKind::Reflog => "REFLOG",
        InspectKind::Worktrees => "WORKTREES",
        InspectKind::Submodules => "SUBMODULES",
        InspectKind::Conflicts => "CONFLICTS",
    }
}

pub fn inspect_context(kind: InspectKind) -> Context {
    match kind {
        InspectKind::Tags => Context::Tags,
        InspectKind::Working => Context::Working,
        InspectKind::Stash => Context::Stash,
        InspectKind::Reflog => Context::Reflog,
        InspectKind::Worktrees => Context::Worktrees,
        InspectKind::Submodules => Context::Submodules,
        InspectKind::Conflicts => Context::Conflicts,
    }
}

/// The inspector's own actions (`tools.*` except search and select).
pub fn inspect_buttons(kind: InspectKind) -> Vec<(String, String)> {
    context_actions(inspect_context(kind), "")
        .into_iter()
        .filter(|action| action.id.starts_with("tools.") && !["tools.search", "tools.select"].contains(&action.id))
        .map(|action| (action.key.to_string(), action.label().to_string()))
        .collect()
}

pub fn multi_select(kind: InspectKind) -> bool {
    matches!(kind, InspectKind::Working | InspectKind::Conflicts)
}

pub struct InspectBrowser {
    pub data: InspectData,
    pub cursor: usize,
    pub offset: usize,
    pub query: String,
    pub focus: usize,
    pub preview: String,
    pub notice: String,
    pub staged: bool,
    pub checked: BTreeSet<String>,
    pub viewport: ListViewport,
}

impl InspectBrowser {
    pub fn new(data: InspectData) -> InspectBrowser {
        InspectBrowser {
            data,
            cursor: 0,
            offset: 0,
            query: String::new(),
            focus: 0,
            preview: String::new(),
            notice: String::new(),
            staged: false,
            checked: BTreeSet::new(),
            viewport: ListViewport::default(),
        }
    }
    pub fn items(&self) -> Vec<InspectItem> {
        if self.query.trim().is_empty() {
            return self.data.items.clone();
        }
        let matcher = Matcher::new(&self.query);
        self.data.items.iter().filter(|item| matcher.matches(&format!("{} {}", item.label, item.lines.join(" ")))).cloned().collect()
    }
    pub fn preview_lines(&self) -> Vec<String> {
        if self.preview.is_empty() { Vec::new() } else { self.preview.split('\n').map(str::to_string).collect() }
    }
    pub fn selected(&self) -> Option<InspectItem> {
        self.items().get(self.cursor).cloned()
    }
    pub fn replace(&mut self, data: InspectData) {
        let item = self.selected();
        self.data = data;
        let items = self.items();
        self.cursor = items.iter().position(|candidate| Some(&candidate.id) == item.as_ref().map(|item| &item.id)).unwrap_or(0);
        let ids: BTreeSet<String> = self.data.items.iter().map(|item| item.id.clone()).collect();
        self.checked.retain(|id| ids.contains(id));
        if items.get(self.cursor).is_none() || items.get(self.cursor) != item.as_ref() {
            self.preview.clear();
            self.offset = 0;
        }
    }
    pub fn move_by(&mut self, delta: isize) {
        if self.focus == 1 {
            self.offset = (self.offset as isize + delta).max(0) as usize;
        } else {
            let len = self.items().len() as isize;
            self.cursor = (self.cursor as isize + delta).clamp(0, (len - 1).max(0)) as usize;
            self.preview.clear();
            self.offset = 0;
        }
    }
}

pub fn render_inspect(browser: &mut InspectBrowser, size: usize, height: usize, mouse: Option<&mut dyn Areas>) -> Vec<String> {
    let mut mouse = mouse;
    let left = panel_width(size, 0.4, 24, None);
    let right = size - left - 1;
    let count = height.saturating_sub(5).max(1);
    let items = browser.items();
    browser.cursor = browser.cursor.min(items.len().saturating_sub(1));
    if let Some(mouse) = mouse.as_deref_mut() {
        mouse.add_area(0, 0, left, height, Some(Hit::Target { name: "inspect-focus", index: 0 }), Some(Hit::Scroll { list: "inspect-items" }));
        mouse.add_area(left + 1, 0, right, height, Some(Hit::Target { name: "inspect-focus", index: 1 }), Some(Hit::Scroll { list: "inspect-preview" }));
    }
    let multi = multi_select(browser.data.kind);
    let range = browser.viewport.show(items.len(), browser.cursor, count);
    let mut rows: Vec<String> = Vec::new();
    for (row, index) in range.enumerate() {
        let item = &items[index];
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(2, row + 3, left.saturating_sub(4), 1, Some(Hit::Row { list: "inspect-items", index }), None);
            if multi {
                mouse.add_area(4, row + 3, 2, 1, Some(Hit::Target { name: "inspect-check", index }), None);
            }
        }
        let mark = if !multi {
            String::new()
        } else if browser.checked.contains(&item.id) {
            c::green("● ")
        } else {
            c::dim("○ ")
        };
        let line = format!("{} {mark}{}", if index == browser.cursor { "›" } else { " " }, safe(&item.label));
        rows.push(if index == browser.cursor { surface(&fit(&line, left.saturating_sub(4)), 24) } else { line });
    }
    if rows.is_empty() {
        rows.push(c::muted(text("noMatches")));
    }
    while rows.len() < count {
        rows.push(String::new());
    }
    let lines = if !browser.preview.is_empty() {
        browser.preview_lines()
    } else {
        items.get(browser.cursor).map(|item| item.lines.clone()).unwrap_or_else(|| vec![t!("Chọn một mục để xem thông tin.")])
    };
    let mut preview: Vec<String> = lines
        .iter()
        .skip(browser.offset)
        .take(height.saturating_sub(4).max(1))
        .map(|line| {
            if line.starts_with('+') {
                c::green(&safe(line))
            } else if line.starts_with('-') {
                c::red(&safe(line))
            } else {
                safe(line)
            }
        })
        .collect();
    while preview.len() < height.saturating_sub(4) {
        preview.push(String::new());
    }
    let heading = if browser.query.is_empty() { t!("{0} · / tìm", browser.data.branch) } else { t!("Tìm: {0}", browser.query) };
    let mut left_lines = vec![c::muted(&heading)];
    left_lines.extend(rows);
    let chosen = if browser.checked.is_empty() { String::new() } else { t!(" · {0} chọn", browser.checked.len()) };
    left_lines.push(c::dim(&t!("{0}/{1} mục{2}", items.len(), browser.data.items.len(), chosen)));
    let read_at = parse_iso(&browser.data.read_at).map(format_time).unwrap_or_default();
    let mut right_lines = vec![c::muted(&t!("Đọc lúc {0} · Tab đổi cột", read_at))];
    right_lines.extend(preview);
    join_columns(
        &[
            panel(inspect_title(browser.data.kind), &left_lines, left, height, browser.focus == 0),
            panel(&t!("CHI TIẾT"), &right_lines, right, height, browser.focus == 1),
        ],
        " ",
    )
}
