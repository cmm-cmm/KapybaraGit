//! Read-only inspectors (tags, working tree, stash, reflog, worktrees, submodules, conflicts).
//! Ported from `src/inspect-view.ts`; the key handling lives in the application.

use crate::mouse::{Areas, Hit};
use crate::render::screen::{ListViewport, align, color as c, fit, format_time, join_columns, panel, panel_width, surface};
use kapygit_core::actions::{Context, context_actions, text};
use kapygit_core::git::inspect::{InspectData, InspectItem, InspectKind, LineCount, WorkingChange, WorkingGroup};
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
    /// Tags page: each remote's tags once read in the background; `None` while reading.
    pub remote_tags: Option<Vec<kapygit_core::git::refs::RemoteTags>>,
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
            remote_tags: None,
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

fn group_title(group: WorkingGroup) -> String {
    match group {
        WorkingGroup::Conflict => t!("XUNG ĐỘT"),
        WorkingGroup::Staged => t!("ĐÃ STAGE"),
        WorkingGroup::Partial => t!("MỘT PHẦN ĐÃ STAGE"),
        WorkingGroup::Unstaged => t!("CHƯA STAGE"),
        WorkingGroup::Untracked => t!("FILE MỚI"),
    }
}

fn group_paint(group: WorkingGroup) -> c::Paint {
    match group {
        WorkingGroup::Conflict => c::red,
        WorkingGroup::Staged => c::green,
        WorkingGroup::Partial => c::cyan,
        WorkingGroup::Unstaged => c::yellow,
        WorkingGroup::Untracked => c::blue,
    }
}

fn add(total: &mut LineCount, lines: Option<LineCount>) {
    if let Some(lines) = lines {
        total.added += lines.added;
        total.removed += lines.removed;
    }
}

/// `+12 −3` in green and red; nothing for zero lines.
fn line_count(lines: LineCount) -> String {
    let mut parts = Vec::new();
    if lines.added > 0 {
        parts.push(c::green(&format!("+{}", lines.added)));
    }
    if lines.removed > 0 {
        parts.push(c::red(&format!("−{}", lines.removed)));
    }
    parts.join(" ")
}

/// The right side of a file row: the staged side, then (dim) what changed after staging.
fn change_counts(change: &WorkingChange) -> String {
    if change.binary {
        return c::dim(&t!("nhị phân"));
    }
    let staged = change.staged_lines.map(line_count).unwrap_or_default();
    let unstaged = change.unstaged_lines.map(line_count).unwrap_or_default();
    match change.group() {
        WorkingGroup::Partial if !unstaged.is_empty() => format!("{staged} {}", c::dim(&format!("· {}", kapygit_core::text::plain(&unstaged)))),
        WorkingGroup::Staged | WorkingGroup::Partial => staged,
        _ => unstaged,
    }
}

/// The work tree in one line of `width` cells: `3 staged (+40 −12) · 2 chưa stage (+5 −1) · 1 mới`,
/// without the line counts when they do not fit.
pub fn working_summary(items: &[InspectItem], width: usize) -> String {
    let full = summary_parts(items, true);
    if crate::render::screen::width(&full) <= width { full } else { summary_parts(items, false) }
}

fn summary_parts(items: &[InspectItem], counts: bool) -> String {
    let (mut staged, mut unstaged, mut untracked, mut conflicts) = (0, 0, 0, 0);
    let (mut staged_lines, mut unstaged_lines) = (LineCount::default(), LineCount::default());
    for change in items.iter().filter_map(|item| item.change.as_ref()) {
        match change.group() {
            WorkingGroup::Conflict => conflicts += 1,
            WorkingGroup::Untracked => untracked += 1,
            group => {
                if group != WorkingGroup::Unstaged {
                    staged += 1;
                    add(&mut staged_lines, change.staged_lines);
                }
                if group != WorkingGroup::Staged {
                    unstaged += 1;
                    add(&mut unstaged_lines, change.unstaged_lines);
                }
            }
        }
    }
    let with_lines = |text: String, lines: LineCount| {
        let lines = line_count(lines);
        if lines.is_empty() || !counts { text } else { format!("{text} ({lines})") }
    };
    let mut parts = Vec::new();
    if conflicts > 0 {
        parts.push(c::red(&t!("{0} xung đột", conflicts)));
    }
    if staged > 0 {
        parts.push(with_lines(c::green(&t!("{0} staged", staged)), staged_lines));
    }
    if unstaged > 0 {
        parts.push(with_lines(c::yellow(&t!("{0} chưa stage", unstaged)), unstaged_lines));
    }
    if untracked > 0 {
        parts.push(c::blue(&t!("{0} mới", untracked)));
    }
    if parts.is_empty() { c::green(&t!("Working tree sạch")) } else { parts.join(&c::dim(" · ")) }
}

/// Where a tag is on the remotes: `✓ origin`, `≠ origin` (another object), `chỉ local`, or `…`
/// while the remotes are read.
fn tag_remote_mark(browser: &InspectBrowser, item: &InspectItem) -> String {
    let Some(remotes) = &browser.remote_tags else { return c::dim("…") };
    let object = item.object_sha.clone().unwrap_or_default();
    let mut marks = Vec::new();
    for remote in remotes.iter().filter(|remote| remote.error.is_none()) {
        match remote.tags.get(&item.id) {
            Some(sha) if *sha == object => marks.push(c::green(&format!("✓ {}", safe(&remote.remote)))),
            Some(_) => marks.push(c::yellow(&format!("≠ {}", safe(&remote.remote)))),
            None => {}
        }
    }
    if marks.is_empty() {
        if remotes.iter().all(|remote| remote.error.is_some()) && !remotes.is_empty() { c::dim("?") } else { c::muted(&t!("chỉ local")) }
    } else {
        marks.join(" ")
    }
}

/// Lines under a tag's details: one per remote.
fn tag_remote_lines(browser: &InspectBrowser, item: &InspectItem) -> Vec<String> {
    let Some(remotes) = &browser.remote_tags else { return vec![t!("Đang đọc tag trên remote…")] };
    if remotes.is_empty() {
        return vec![t!("Repo chưa có remote.")];
    }
    let object = item.object_sha.clone().unwrap_or_default();
    remotes
        .iter()
        .map(|remote| match (&remote.error, remote.tags.get(&item.id)) {
            (Some(error), _) => t!("Remote {0}: không đọc được ({1})", remote.remote, error.lines().next().unwrap_or("")),
            (None, Some(sha)) if *sha == object => t!("Remote {0}: đã push, cùng đối tượng", remote.remote),
            (None, Some(sha)) => t!("Remote {0}: khác bản local ({1})", remote.remote, &sha[..sha.len().min(8)]),
            (None, None) => t!("Remote {0}: chưa có", remote.remote),
        })
        .collect()
}

/// `12 tag · 3 chỉ local` for the Tags page.
fn tag_summary(browser: &InspectBrowser) -> String {
    let count = browser.data.items.len();
    let Some(remotes) = &browser.remote_tags else { return t!("{0} tag · đang đọc remote…", count) };
    let local = browser.data.items.iter().filter(|item| !remotes.iter().any(|remote| remote.tags.contains_key(&item.id))).count();
    if remotes.is_empty() { t!("{0} tag · chưa có remote", count) } else { t!("{0} tag · {1} chỉ local", count, local) }
}

/// The work tree's list with icons: grouped under titles, a change letter and line counts per
/// file. `classic` keeps the 1.x flat list.
fn grouped(browser: &InspectBrowser, items: &[InspectItem]) -> bool {
    crate::render::icons::icons().decorated
        && matches!(browser.data.kind, InspectKind::Working | InspectKind::Conflicts)
        && !items.is_empty()
        && items.iter().all(|item| item.change.is_some())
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
    let grouped = grouped(browser, &items);
    let groups: Vec<WorkingGroup> = {
        let mut groups: Vec<WorkingGroup> = items.iter().filter_map(|item| item.change.as_ref().map(WorkingChange::group)).collect();
        groups.dedup();
        if grouped { groups } else { Vec::new() }
    };
    // Each group title takes a row of the list.
    let range = browser.viewport.show(items.len(), browser.cursor, count.saturating_sub(groups.len()).max(1));
    let inner = left.saturating_sub(4);
    let mut rows: Vec<String> = Vec::new();
    let mut last_group: Option<WorkingGroup> = None;
    for index in range {
        let item = &items[index];
        let change = item.change.as_ref().filter(|_| grouped);
        if let Some(group) = change.map(WorkingChange::group)
            && last_group != Some(group)
        {
            last_group = Some(group);
            let members: Vec<&WorkingChange> = items.iter().filter_map(|i| i.change.as_ref()).filter(|c| c.group() == group).collect();
            let mut lines = LineCount::default();
            for member in &members {
                add(&mut lines, if group == WorkingGroup::Staged || group == WorkingGroup::Partial { member.staged_lines } else { member.unstaged_lines });
            }
            let title = format!("{} · {}", group_title(group), members.len());
            rows.push(align(&c::bold(&group_paint(group)(&title)), &line_count(lines), inner));
        }
        let row = rows.len();
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(2, row + 3, inner, 1, Some(Hit::Row { list: "inspect-items", index }), None);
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
        let pointer = if index == browser.cursor { "›" } else { " " };
        let line = match change {
            Some(change) => {
                let code = match change.group() {
                    WorkingGroup::Conflict => '!',
                    WorkingGroup::Untracked => '?',
                    WorkingGroup::Staged | WorkingGroup::Partial => change.index,
                    WorkingGroup::Unstaged => change.worktree,
                };
                let name = item.path.clone().unwrap_or_else(|| item.id.clone());
                let renamed = change.renamed_from.as_ref().map(|old| c::dim(&format!(" ← {}", safe(old)))).unwrap_or_default();
                let left_text = format!("{pointer} {mark}{} {}{renamed}", group_paint(change.group())(&code.to_string()), safe(&name));
                align(&left_text, &change_counts(change), inner)
            }
            None => match item.tag.as_ref().filter(|_| crate::render::icons::icons().decorated) {
                // A tag row: name, kind, date, where it is on the remotes, and how far HEAD is.
                Some(info) => {
                    let kind = if info.kind == "annotated" { c::violet("A") } else { c::dim("L") };
                    let name = if info.contained { c::bold(&safe(&item.id)) } else { safe(&item.id) };
                    let head = match info.head_distance {
                        Some(0) => c::cyan(" ← HEAD"),
                        Some(distance) => c::cyan(&format!(" ← HEAD +{distance}")),
                        None => String::new(),
                    };
                    let date = info.date.get(..10).unwrap_or(&info.date).to_string();
                    align(&format!("{pointer} {kind} {name}{head}"), &format!("{} {}", c::dim(&date), tag_remote_mark(browser, item)), inner)
                }
                None => format!("{pointer} {mark}{}", safe(&item.label)),
            },
        };
        rows.push(if index == browser.cursor { surface(&fit(&line, inner), 24) } else { line });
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
        match items.get(browser.cursor) {
            Some(item) if item.tag.is_some() => {
                let mut lines = item.lines.clone();
                let hint = lines.pop();
                lines.extend(tag_remote_lines(browser, item));
                lines.extend(hint);
                lines
            }
            Some(item) => item.lines.clone(),
            None => vec![t!("Chọn một mục để xem thông tin.")],
        }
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
    if browser.data.kind == InspectKind::Tags && crate::render::icons::icons().decorated {
        left_lines.push(c::dim(&tag_summary(browser)));
    } else if grouped {
        left_lines.push(format!("{}{}", working_summary(&browser.data.items, inner.saturating_sub(crate::render::screen::width(&chosen))), c::dim(&chosen)));
    } else {
        left_lines.push(c::dim(&t!("{0}/{1} mục{2}", items.len(), browser.data.items.len(), chosen)));
    }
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
