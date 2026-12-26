//! Read-only inspectors (tags, working tree, stash, reflog, worktrees, submodules, conflicts).
//! Ported from `src/inspect-view.ts`; the key handling lives in the application.

use crate::mouse::{Areas, Hit};
use crate::render::screen::{ListViewport, align, color as c, fit, format_time, join_columns, panel, panel_width, surface};
use crate::views::progress::{Loading, placeholder, spinner};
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

/// The icon before a page's panel title, from the active set (none in classic, which keeps the 1.x layout).
fn inspect_icon(kind: InspectKind) -> &'static str {
    let icons = crate::render::icons::icons();
    if !icons.decorated {
        return "";
    }
    match kind {
        InspectKind::Tags => icons.tag,
        InspectKind::Stash => icons.stash,
        InspectKind::Working => icons.changes,
        InspectKind::Conflicts => icons.error,
        _ => icons.commit,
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
    /// The read of this page under way; without data yet, the panels say so instead of "empty".
    pub loading: Option<Loading>,
    /// A diff or a tag's changes being read for the details panel.
    pub loading_preview: Option<Loading>,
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
            loading: None,
            loading_preview: None,
            staged: false,
            checked: BTreeSet::new(),
            viewport: ListViewport::default(),
            remote_tags: None,
        }
    }
    /// The first read is under way: there is nothing to show or to act on yet.
    pub fn first_read(&self) -> Option<Loading> {
        self.loading.filter(|_| self.data.read_at.is_empty())
    }
    pub fn items(&self) -> Vec<InspectItem> {
        self.filtered().into_iter().map(|index| self.data.items[index].clone()).collect()
    }
    /// Positions in `data.items` of the items the search keeps, without copying them.
    pub fn filtered(&self) -> Vec<usize> {
        if self.query.trim().is_empty() {
            return (0..self.data.items.len()).collect();
        }
        let matcher = Matcher::new(&self.query);
        self.data
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| matcher.matches(&format!("{} {}", item.label, item.lines.join(" "))))
            .map(|(index, _)| index)
            .collect()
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
    let Some(remotes) = &browser.remote_tags else { return c::cyan(spinner()) };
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
    let Some(remotes) = &browser.remote_tags else { return format!("{} {}", spinner(), t!("{0} tag · đang đọc remote", count)) };
    let local = browser.data.items.iter().filter(|item| !remotes.iter().any(|remote| remote.tags.contains_key(&item.id))).count();
    let summary = if remotes.is_empty() { t!("{0} tag · chưa có remote", count) } else { t!("{0} tag · {1} chỉ local", count, local) };
    summary + &tag_legend(browser)
}

/// What the `A`/`L` in front of tag names mean, for the kinds on the list (icon sets only: the
/// classic rows show no kind).
fn tag_legend(browser: &InspectBrowser) -> String {
    if !crate::render::icons::icons().decorated {
        return String::new();
    }
    let kinds: Vec<&str> = browser.data.items.iter().filter_map(|item| item.tag.as_ref().map(|tag| tag.kind.as_str())).collect();
    let mut legend = String::new();
    if kinds.contains(&"annotated") {
        legend += &t!(" · A có chú thích");
    }
    if kinds.iter().any(|kind| *kind != "annotated") {
        legend += &t!(" · L tag nhẹ");
    }
    legend
}

/// A line of the preview pane in colour: diff headers, hunks, added and removed lines, and the
/// `sha  date  author  subject` rows of a tag's changes.
fn style_preview(line: &str) -> String {
    let line = safe(line);
    if line.starts_with("diff --git") {
        return c::bold(&line);
    }
    if line.starts_with("+++") || line.starts_with("---") {
        return c::dim(&line);
    }
    if line.starts_with("@@") {
        return c::cyan(&line);
    }
    if line.starts_with('+') {
        return c::green(&line);
    }
    if line.starts_with('-') {
        return c::red(&line);
    }
    // The title of a tag's changes: `Thay đổi v1.0 → v1.1: 3 commit`.
    if line.contains(" → ") && !line.starts_with(' ') {
        return c::bold(&c::cyan(&line));
    }
    let parts: Vec<&str> = line.splitn(4, "  ").collect();
    if parts.len() == 4 && (7..=12).contains(&parts[0].len()) && parts[0].bytes().all(|b| b.is_ascii_hexdigit()) {
        return format!("{}  {}  {}  {}", c::yellow(parts[0]), c::dim(parts[1]), c::violet(parts[2]), parts[3]);
    }
    line
}

/// `Label     value`: a muted label column, the value as given.
fn field(label: &str, value: String) -> String {
    format!("  {} {value}", c::muted(&fit(label, 10)))
}

fn section(title: &str) -> String {
    format!("{} {}", c::dim("──"), c::bold(&c::muted(title)))
}

/// `c thay đổi · n tag mới`: the keys of a page, key in colour, wrapped to `size` cells.
fn key_hints(keys: &[(&str, String)], size: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for (key, label) in keys {
        let hint = format!("{} {}", c::cyan(key), c::muted(label));
        let joined = if line.is_empty() { hint.clone() } else { format!("{line}{}{hint}", c::dim(" · ")) };
        if !line.is_empty() && crate::render::screen::width(&joined) > size {
            lines.push(std::mem::replace(&mut line, hint));
        } else {
            line = joined;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn short_sha(sha: &str) -> &str {
    &sha[..sha.len().min(8)]
}

/// `2026-11-09 11:49` for an ISO date with any offset (as Git writes them).
fn when(date: &str) -> String {
    if date.is_empty() {
        return "—".into();
    }
    match parse_iso(date) {
        Some(time) => format_time(time),
        None => date.get(..16).map(|text| text.replace('T', " ")).unwrap_or_else(|| date.to_string()),
    }
}

/// The details of a tag with icons: name and kind, message, fields, HEAD history, each remote.
fn tag_details(browser: &InspectBrowser, item: &InspectItem, info: &kapygit_core::git::inspect::TagInfo, size: usize) -> Vec<String> {
    let icons = crate::render::icons::icons();
    let kind = if info.kind == "annotated" { c::violet("annotated") } else { c::dim("lightweight") };
    let mut out = vec![format!("{} {}  {kind}", c::cyan(icons.tag), c::bold(&c::cyan(&safe(&item.id))))];
    if !info.subject.is_empty() {
        out.push(format!("  {}", c::bold(&safe(&info.subject))));
    }
    out.push(String::new());
    out.push(field("Commit", c::yellow(short_sha(item.sha.as_deref().unwrap_or("")))));
    if info.kind == "annotated" {
        out.push(field(&t!("Đối tượng"), c::dim(short_sha(item.object_sha.as_deref().unwrap_or("")))));
    }
    out.push(field(&t!("Ngày"), c::muted(&when(&info.date))));
    out.push(field(&t!("Người tạo"), if info.tagger.is_empty() { c::dim("—") } else { c::violet(&safe(&info.tagger)) }));
    out.push(String::new());
    out.push(section(&t!("LỊCH SỬ HEAD")));
    out.push(if info.contained {
        format!("  {} {}", c::green(icons.success), t!("Nằm trong lịch sử HEAD"))
    } else {
        format!("  {} {}", c::yellow("○"), c::muted(&t!("Không nằm trong lịch sử HEAD")))
    });
    match info.head_distance {
        Some(0) => out.push(format!("  {}", c::cyan(&t!("← HEAD đang ở đúng tag này")))),
        Some(distance) => out.push(format!("  {}", c::cyan(&t!("← tag gần HEAD nhất · HEAD đi trước {0} commit", distance)))),
        None => {}
    }
    out.push(String::new());
    out.push(section("REMOTE"));
    match &browser.remote_tags {
        None => out.push(format!("  {} {}", c::cyan(spinner()), c::muted(&t!("Đang đọc tag trên remote")))),
        Some(remotes) if remotes.is_empty() => out.push(format!("  {}", c::muted(&t!("Repo chưa có remote.")))),
        Some(remotes) => {
            let object = item.object_sha.clone().unwrap_or_default();
            for remote in remotes {
                let name = c::bold(&fit(&safe(&remote.remote), 10));
                out.push(match (&remote.error, remote.tags.get(&item.id)) {
                    (Some(error), _) => {
                        format!("  {} {name} {}", c::red(icons.failure), c::red(&t!("không đọc được · {0}", error.lines().next().unwrap_or(""))))
                    }
                    (None, Some(sha)) if *sha == object => format!("  {} {name} {}", c::green(icons.success), c::green(&t!("đã push, cùng đối tượng"))),
                    (None, Some(sha)) => format!("  {} {name} {}", c::yellow("≠"), c::yellow(&t!("khác bản local ({0})", short_sha(sha)))),
                    (None, None) => format!("  {} {name} {}", c::dim("·"), c::muted(&t!("chưa có"))),
                });
            }
        }
    }
    out.push(String::new());
    out.extend(key_hints(
        &[
            ("c", t!("thay đổi từ tag trước")),
            ("n", t!("tag mới")),
            ("b", "branch".into()),
            ("p", "push".into()),
            ("d", t!("xóa local")),
            ("X", t!("xóa remote")),
        ],
        size,
    ));
    out
}

/// The details of a stash with icons: name and size, message, fields, its files.
fn stash_details(item: &InspectItem, info: &kapygit_core::git::inspect::StashInfo, current: &str, size: usize) -> Vec<String> {
    let icons = crate::render::icons::icons();
    let count = info.files.len() + info.untracked.len();
    let mut out = vec![format!("{} {}  {}", c::cyan(icons.stash), c::bold(&c::cyan(&safe(&item.id))), c::muted(&t!("{0} file", count)))];
    out.push(format!("  {}", c::bold(&safe(&info.message))));
    out.push(String::new());
    out.push(field(&t!("Nhánh"), if info.branch.is_empty() { c::dim("—") } else { c::cyan(&safe(&info.branch)) }));
    out.push(field(&t!("Ngày"), c::muted(&when(&info.date))));
    out.push(field(&t!("Tác giả"), c::violet(&safe(&info.author))));
    out.push(field("Commit", c::yellow(short_sha(item.sha.as_deref().unwrap_or("")))));
    out.push(String::new());
    // Before applying: whether it was saved here, and whether the work tree is in the way.
    out.push(section(&t!("ÁP DỤNG")));
    if info.branch.is_empty() || info.branch == current {
        out.push(format!("  {} {}", c::green(icons.success), t!("Lưu trên nhánh đang mở ({0})", current)));
    } else {
        out.push(format!("  {} {}", c::yellow("○"), c::muted(&t!("Lưu trên {0}, đang mở {1}", info.branch, current))));
    }
    if info.overlap.is_empty() {
        out.push(format!("  {} {}", c::green(icons.success), c::green(&t!("An toàn: working tree không sửa file nào của stash"))));
    } else {
        out.push(format!("  {} {}", c::yellow("⚠"), c::yellow(&t!("{0} file đang sửa cũng có trong stash: apply có thể xung đột", info.overlap.len()))));
        out.push(format!("    {}", c::dim(&t!("Commit hoặc stash chúng trước (s stash nhanh), hoặc b tạo branch từ stash."))));
    }
    out.push(String::new());
    out.push(section(&t!("FILE ({0})", count)));
    let overlap = |file: &String| if info.overlap.contains(file) { format!(" {}", c::yellow("⚠")) } else { String::new() };
    for file in &info.files {
        out.push(format!("  {} {}{}", c::blue("•"), safe(file), overlap(file)));
    }
    for file in &info.untracked {
        out.push(format!("  {} {} {}{}", c::green("+"), safe(file), c::dim(&t!("mới")), overlap(file)));
    }
    if count == 0 {
        out.push(format!("  {}", c::dim("—")));
    }
    out.push(String::new());
    out.extend(key_hints(
        &[("a", t!("áp dụng")), ("p", t!("áp dụng rồi xóa")), ("b", t!("tạo branch")), ("d", t!("xóa")), ("Enter", "diff".into()), ("s", t!("stash nhanh"))],
        size,
    ));
    out
}

/// The Stash page without stashes: what a stash is for, what the work tree holds now, and the
/// keys that make one.
fn stash_empty(data: &kapygit_core::git::inspect::InspectData, size: usize) -> Vec<String> {
    let icons = crate::render::icons::icons();
    let mut out = vec![format!("{} {}", c::cyan(icons.stash), c::bold(&c::cyan(&t!("Chưa có stash nào")))), String::new()];
    out.push(c::muted(&t!("Stash cất tạm thay đổi đang làm để chuyển nhánh, pull hoặc thử việc khác, rồi lấy lại sau.")));
    out.push(String::new());
    out.push(section(&t!("WORKING TREE")));
    if data.working.is_empty() {
        out.push(format!("  {} {}", c::green(icons.success), c::green(&t!("Sạch: không có gì để stash"))));
    } else {
        out.push(format!("  {} {}", c::yellow(icons.changes), t!("{0} file đang thay đổi", data.working.len())));
        for file in data.working.iter().take(6) {
            out.push(format!("    {} {}", c::blue("•"), safe(file)));
        }
        if data.working.len() > 6 {
            out.push(c::dim(&t!("    … và {0} file khác", data.working.len() - 6)));
        }
        out.push(String::new());
        out.extend(key_hints(&[("s", t!("stash nhanh mọi thay đổi")), ("n", t!("chọn cách stash: staged, giữ index, file đã chọn"))], size));
    }
    out
}

/// The work tree's list with icons: grouped under titles, a change letter and line counts per
/// file. `classic` keeps the 1.x flat list.
fn grouped(browser: &InspectBrowser, items: &[&InspectItem]) -> bool {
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
    // Positions only: the list is borrowed below, never copied for a frame.
    let filtered = browser.filtered();
    browser.cursor = browser.cursor.min(filtered.len().saturating_sub(1));
    if let Some(mouse) = mouse.as_deref_mut() {
        mouse.add_area(0, 0, left, height, Some(Hit::Target { name: "inspect-focus", index: 0 }), Some(Hit::Scroll { list: "inspect-items" }));
        mouse.add_area(left + 1, 0, right, height, Some(Hit::Target { name: "inspect-focus", index: 1 }), Some(Hit::Scroll { list: "inspect-preview" }));
    }
    let multi = multi_select(browser.data.kind);
    let (grouped, groups) = {
        let items: Vec<&InspectItem> = filtered.iter().map(|&index| &browser.data.items[index]).collect();
        let mut groups: Vec<WorkingGroup> = items.iter().filter_map(|item| item.change.as_ref().map(WorkingChange::group)).collect();
        groups.dedup();
        let grouped = grouped(browser, &items);
        (grouped, if grouped { groups } else { Vec::new() })
    };
    // Each group title takes a row of the list.
    let range = browser.viewport.show(filtered.len(), browser.cursor, count.saturating_sub(groups.len()).max(1));
    let (left_lines, right_lines, kind, focus, clamped_offset) = {
        let browser = &*browser;
        let items: Vec<&InspectItem> = filtered.iter().map(|&index| &browser.data.items[index]).collect();
        let inner = left.saturating_sub(4);
        let mut rows: Vec<String> = Vec::new();
        let mut last_group: Option<WorkingGroup> = None;
        for index in range {
            let item = items[index];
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
                        let left_text = format!("{pointer} {kind} {name}{head}");
                        let mark = tag_remote_mark(browser, item);
                        // Short of room the date goes first: the name and the remotes matter more.
                        let with_date = format!("{} {mark}", c::dim(&date));
                        // One cell short of the edge, so the remotes do not touch the panel border.
                        let room = inner.saturating_sub(1);
                        let right_text =
                            if crate::render::screen::width(&left_text) + crate::render::screen::width(&with_date) < room { with_date } else { mark };
                        align(&left_text, &right_text, room)
                    }
                    None => match item.stash.as_ref().filter(|_| crate::render::icons::icons().decorated) {
                        // A stash row: its message (bold when saved on this branch), then how old it
                        // is, how many files, and ⚠ when the work tree touches some of them.
                        Some(info) => {
                            let here = !info.branch.is_empty() && info.branch == browser.data.branch;
                            let message = if here { c::bold(&safe(&info.message)) } else { safe(&info.message) };
                            let left_text = format!("{pointer} {message}");
                            let files = info.files.len() + info.untracked.len();
                            let warn = if info.overlap.is_empty() { String::new() } else { format!("{} ", c::yellow("⚠")) };
                            let right_text = format!("{warn}{}", c::dim(&format!("{} · {files}f", crate::views::common::ago(Some(&info.date)))));
                            align(&left_text, &right_text, inner.saturating_sub(1))
                        }
                        None => format!("{pointer} {mark}{}", safe(&item.label)),
                    },
                },
            };
            rows.push(if index == browser.cursor { surface(&fit(&line, inner), 24) } else { line });
        }
        if rows.is_empty() {
            rows.push(match browser.first_read() {
                Some(loading) => placeholder(loading, &t!("Đang đọc {0}", inspect_title(browser.data.kind).to_lowercase())),
                None => c::muted(text("noMatches")),
            });
        }
        while rows.len() < count {
            rows.push(String::new());
        }
        let decorated = crate::render::icons::icons().decorated;
        // Only the rows in view are split out and coloured: scrolling a long diff costs one screen.
        // Clamp offset to the last line so scrolling past the bottom never leaves a blank panel.
        let take = height.saturating_sub(4).max(1);
        let (clamped_offset, mut preview): (usize, Vec<String>) = if !browser.preview.is_empty() {
            let total = browser.preview.as_bytes().iter().filter(|&&b| b == b'\n').count() + 1;
            let skip = browser.offset.min(total.saturating_sub(1));
            (skip, browser.preview.split('\n').skip(skip).take(take).map(style_preview).collect())
        } else {
            let all: Vec<String> = match items.get(browser.cursor).copied() {
                // With icons: a laid-out card for tags and stashes; classic keeps the 1.x text.
                Some(item) if decorated && item.tag.is_some() => tag_details(browser, item, item.tag.as_ref().unwrap(), right.saturating_sub(4)),
                Some(item) if decorated && item.stash.is_some() => {
                    stash_details(item, item.stash.as_ref().unwrap(), &browser.data.branch, right.saturating_sub(4))
                }
                Some(item) if item.tag.is_some() => {
                    let mut lines = item.lines.clone();
                    let hint = lines.pop();
                    lines.extend(tag_remote_lines(browser, item));
                    lines.extend(hint);
                    lines.iter().map(|line| style_preview(line)).collect()
                }
                Some(item) => item.lines.iter().map(|line| style_preview(line)).collect(),
                None if browser.first_read().is_some() => Vec::new(),
                None if decorated && browser.data.kind == InspectKind::Stash && browser.notice.is_empty() => {
                    stash_empty(&browser.data, right.saturating_sub(4))
                }
                None => vec![t!("Chọn một mục để xem thông tin.")],
            };
            let skip = browser.offset.min(all.len().saturating_sub(1));
            (skip, all.into_iter().skip(skip).take(take).collect())
        };
        while preview.len() < height.saturating_sub(4) {
            preview.push(String::new());
        }
        let heading = if browser.first_read().is_some() {
            String::new()
        } else if browser.query.is_empty() {
            t!("{0} · / tìm", browser.data.branch)
        } else {
            t!("Tìm: {0}", browser.query)
        };
        let mut left_lines = vec![c::muted(&heading)];
        left_lines.extend(rows);
        let chosen = if browser.checked.is_empty() { String::new() } else { t!(" · {0} chọn", browser.checked.len()) };
        if browser.first_read().is_some() {
            left_lines.push(String::new());
        } else if browser.data.kind == InspectKind::Tags && crate::render::icons::icons().decorated {
            left_lines.push(c::dim(&tag_summary(browser)));
        } else if grouped {
            left_lines.push(format!(
                "{}{}",
                working_summary(&browser.data.items, inner.saturating_sub(crate::render::screen::width(&chosen))),
                c::dim(&chosen)
            ));
        } else {
            left_lines.push(c::dim(&t!("{0}/{1} mục{2}", items.len(), browser.data.items.len(), chosen)));
        }
        let read_at = parse_iso(&browser.data.read_at).map(format_time).unwrap_or_default();
        let mut right_lines = vec![match browser.loading_preview.or(browser.loading) {
            Some(_) if browser.first_read().is_some() => String::new(),
            Some(loading) if loading.shows() => placeholder(loading, &t!("Đang đọc")),
            _ => c::muted(&t!("Đọc lúc {0} · Tab đổi cột", read_at)),
        }];
        right_lines.extend(preview);
        (left_lines, right_lines, browser.data.kind, browser.focus, clamped_offset)
    };
    browser.offset = clamped_offset;
    join_columns(
        &[
            panel(&crate::render::icons::with_icon(inspect_icon(kind), inspect_title(kind)), &left_lines, left, height, focus == 0),
            panel(&crate::render::icons::with_icon(crate::render::icons::icons().overview, &t!("CHI TIẾT")), &right_lines, right, height, focus == 1),
        ],
        " ",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::screen::width;
    use kapygit_core::git::inspect::{InspectData, InspectItem, InspectKind};

    #[test]
    fn dates_with_an_offset_read_short_and_key_hints_wrap_to_the_panel() {
        assert_eq!(when("2026-11-09T11:49:43+07:00"), "2026-11-09 11:49");
        assert_eq!(when(""), "—");
        let keys = [("a", "one".to_string()), ("b", "two".to_string()), ("c", "three".to_string())];
        let lines = key_hints(&keys, 12);
        assert!(lines.len() > 1 && lines.iter().all(|line| width(line) <= 12), "{lines:?}");
        assert_eq!(key_hints(&keys, 80).len(), 1);
    }

    #[test]
    fn the_preview_colours_diffs_and_commit_rows_and_keeps_their_text() {
        let plain = |line: &str| kapygit_core::text::plain(&style_preview(line));
        for line in ["diff --git a/x b/x", "@@ -1 +1 @@", "+added", "-removed", "abc1234  2026-11-09  Ada  Fix it", " context"] {
            assert_eq!(plain(line), line);
        }
    }

    fn reflog(items: usize) -> InspectBrowser {
        InspectBrowser::new(InspectData {
            root: "/r".into(),
            kind: InspectKind::Reflog,
            items: (0..items)
                .map(|index| InspectItem {
                    id: format!("HEAD@{{{index}}}"),
                    label: format!("entry {index}"),
                    lines: vec![format!("line of {index}")],
                    ..InspectItem::default()
                })
                .collect(),
            read_at: String::new(),
            branch: "dev".into(),
            working: Vec::new(),
        })
    }

    #[test]
    fn a_long_preview_shows_the_rows_at_its_offset_and_search_keeps_rows_and_clicks_aligned() {
        let mut browser = reflog(5_000);
        browser.preview = (0..50_000).map(|line| format!("+added {line}")).collect::<Vec<_>>().join("\n");
        browser.offset = 20_000;
        let height = 24;
        let plain: Vec<String> = render_inspect(&mut browser, 108, height, None).iter().map(|line| kapygit_core::text::plain(line)).collect();
        let all = plain.join("\n");
        // The first preview row is the one at the offset, the last fits the panel.
        assert!(all.contains("+added 20000") && all.contains(&format!("+added {}", 20_000 + height - 5)), "{all}");
        assert!(!all.contains("+added 19999") && !all.contains(&format!("+added {}", 20_000 + height - 4)), "{all}");
        let row = plain.iter().find(|line| line.contains("+added 20000")).unwrap();
        assert!(row.contains("entry 0"), "the list and the preview share the row: {row}");

        // Searching keeps only the matches; the row clicked is the match on that row.
        browser.query = "entry 4999".into();
        browser.preview.clear();
        browser.offset = 0;
        let mut mouse = crate::mouse::MouseMap::new();
        let lines = render_inspect(&mut browser, 108, height, Some(&mut mouse));
        let plain: Vec<String> = lines.iter().map(|line| kapygit_core::text::plain(line)).collect();
        let y = plain.iter().position(|line| line.contains("entry 4999")).expect("the match is listed");
        assert!(plain.iter().all(|line| !line.contains("entry 4998")), "{plain:?}");
        let rows: Vec<Hit> = (0..height)
            .filter_map(|y| mouse.hit(&crate::mouse::MouseEvent { x: 3, y, scroll: 0, double: false, button: crate::mouse::Button::Left }))
            .filter(|hit| matches!(hit, Hit::Row { .. }))
            .collect();
        assert_eq!(rows, vec![Hit::Row { list: "inspect-items", index: 0 }], "one clickable row, for the one match");
        assert!(y > 0);
        assert!(plain.iter().any(|line| line.contains("line of 4999")), "the preview shows the selected match");
        assert!(plain.iter().any(|line| line.contains("1/5000")), "{plain:?}");
    }

    #[test]
    fn scrolling_past_the_end_clamps_offset_and_keeps_the_last_line_visible() {
        let mut browser = reflog(2);
        browser.preview = "line 0\nline 1\nline 2".into();
        browser.focus = 1;
        browser.move_by(50);
        let lines: Vec<String> = render_inspect(&mut browser, 90, 14, None).iter().map(|line| kapygit_core::text::plain(line)).collect();
        assert_eq!(browser.offset, 2);
        assert!(lines.iter().any(|line| line.contains("line 2")), "{lines:?}");

        // Without an explicit preview, the item's detail lines clamp the same way.
        browser.preview.clear();
        browser.offset = 50;
        let lines: Vec<String> = render_inspect(&mut browser, 90, 14, None).iter().map(|line| kapygit_core::text::plain(line)).collect();
        assert_eq!(browser.offset, 0);
        assert!(lines.iter().any(|line| line.contains("line of 0")), "{lines:?}");
    }
}
