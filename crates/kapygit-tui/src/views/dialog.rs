//! Centered modal dialogs (input, confirm, menu, message), ported from `src/dialog-view.ts`.
//! A dialog owns the mouse while open: the page behind it never receives clicks.

use crate::mouse::{Areas, Hit};
use crate::render::screen::{canvas, char_width, color as c, fit, surface, width, wrap_text, wrap_words};
use crate::views::progress::{self, Progress, Stop};
use kapygit_core::t;
use kapygit_core::text::{plain, safe};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Input,
    Confirm,
    Menu,
    Message,
}

#[derive(Clone, Debug)]
pub struct DialogModel {
    pub kind: DialogKind,
    /// Replaces the small label above the title, which otherwise names the kind (NOTICE…).
    pub heading: Option<String>,
    /// At most this many menu rows show at once (fewer on a short terminal). 10 is the 1.x size.
    pub menu_rows: usize,
    /// At most this many lines of a notice or confirmation show at once (fewer on a short
    /// terminal). 14 is the 1.x size.
    pub text_rows: usize,
    pub title: String,
    pub subtitle: Option<String>,
    pub lines: Vec<String>,
    pub field: Option<String>,
    pub value: String,
    pub cursor: Option<usize>,
    pub error: Option<String>,
    pub query: Option<String>,
    pub items: Vec<String>,
    /// The same rows with their symbol, key and state, drawn instead of `items` when the icon set
    /// is decorated and there is one entry per item.
    pub entries: Vec<crate::views::menu::MenuEntry>,
    pub selected: usize,
    pub offset: usize,
    /// 0: field or list, 1: primary action, 2: cancel.
    pub focus: usize,
    pub primary: Option<String>,
    pub danger: bool,
    /// An input dialog for a path lists the folders it points into.
    pub folders: Option<FolderList>,
    /// The commit message dialog shows what the commit takes in.
    pub commit: Option<kapygit_core::git::commit_context::CommitContext>,
    /// The operation this dialog started: it takes the place of the buttons, which would do
    /// nothing until it ends.
    pub progress: Option<Progress>,
}

/// The folder browser under a path field, as read by the application.
#[derive(Clone, Debug, Default)]
pub struct FolderList {
    pub folder: String,
    pub rows: Vec<FolderRow>,
    /// The highlighted row; `None` while the typed text is what Enter uses.
    pub selected: Option<usize>,
    pub truncated: bool,
    pub unreadable: bool,
}

#[derive(Clone, Debug)]
pub struct FolderRow {
    pub name: String,
    pub repository: bool,
    pub up: bool,
}

impl DialogModel {
    pub fn new(kind: DialogKind, title: &str) -> DialogModel {
        DialogModel {
            kind,
            heading: None,
            menu_rows: 10,
            text_rows: 14,
            title: title.to_string(),
            subtitle: None,
            lines: Vec::new(),
            field: None,
            value: String::new(),
            cursor: None,
            error: None,
            query: None,
            items: Vec::new(),
            entries: Vec::new(),
            selected: 0,
            offset: 0,
            focus: 0,
            primary: None,
            danger: false,
            folders: None,
            commit: None,
            progress: None,
        }
    }
}

/// How many folder rows fit under the field when the dialog may be `max_height` tall.
fn folder_rows(max_height: usize) -> usize {
    // Title (3), field block (7), folder header (1), buttons (3), hint (1) and the frame (2).
    max_height.saturating_sub(17).clamp(1, 8)
}

/// The field box: corners of the current icon set, colored by focus, with the text on a
/// background inside the frame only. `classic` keeps the 1.x box on a tinted band.
fn field_box(value: &str, cursor: usize, inner: usize, focused: bool) -> [String; 3] {
    let icons = crate::render::icons::icons();
    let size = inner.saturating_sub(2);
    let [horizontal, vertical, _, _] = icons.borders;
    let rule = horizontal.repeat(size);
    let text = input_text(value, cursor, size, focused);
    if !icons.decorated {
        return [surface(&format!("┌{rule}┐"), 236), surface(&format!("│{text}│"), if focused { 24 } else { 236 }), surface(&format!("└{rule}┘"), 236)];
    }
    let border: c::Paint = if focused { c::cyan } else { c::edge };
    let [top_left, top_right, bottom_left, bottom_right] = icons.corners;
    [
        border(&format!("{top_left}{rule}{top_right}")),
        format!("{}{}{}", border(vertical), surface(&text, if focused { 237 } else { 236 }), border(vertical)),
        border(&format!("{bottom_left}{rule}{bottom_right}")),
    ]
}

/// The folder list rows: header, `visible` folder rows (from `start`), all `inner` wide.
fn folder_lines(list: &FolderList, inner: usize, visible: usize, start: usize) -> Vec<String> {
    let icons = crate::render::icons::icons();
    let count = list.rows.iter().filter(|row| !row.up).count();
    let total = if list.truncated { format!("{count}+") } else { count.to_string() };
    let count_text = t!("{0} thư mục", total);
    let room = inner.saturating_sub(width(&count_text) + 1);
    let folder = crate::render::screen::short_path(&list.folder, room, "");
    let mut lines = vec![crate::render::screen::align(&c::muted(&folder), &c::dim(&count_text), inner)];
    // `classic` has no icon for some of these; the list still needs a mark in that column.
    let or = |icon: &'static str, fallback: &'static str| if icon.is_empty() { fallback } else { icon };
    for (index, row) in list.rows.iter().enumerate().skip(start).take(visible) {
        let selected = list.selected == Some(index);
        let marker = if selected { "›" } else { " " };
        let line = if row.up {
            format!("{marker} {} {}", c::muted(or(icons.ahead, "^")), c::muted(".."))
        } else if row.repository {
            let left = format!("{marker} {} {}", c::green(or(icons.branch, "*")), c::bold(&safe(&row.name)));
            crate::render::screen::align(&left, &c::green(&t!("repo Git")), inner)
        } else {
            format!("{marker} {} {}", c::muted(or(icons.running, ">")), safe(&row.name))
        };
        lines.push(if selected { surface(&fit(&line, inner), 24) } else { fit(&line, inner) });
    }
    if list.unreadable {
        lines.push(c::yellow(&t!("Không đọc được thư mục này.")));
    } else if count == 0 {
        lines.push(c::muted(&t!("Không có thư mục con phù hợp.")));
    }
    while lines.len() < visible + 1 {
        lines.push(String::new());
    }
    lines
}

#[derive(Clone, Debug, Default)]
pub struct DialogLayout {
    pub lines: Vec<String>,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub visible_rows: usize,
    pub offset: usize,
}

/// One open dialog keeps its dimmed backdrop, wrapped preview and menu viewport.
#[derive(Default, Debug)]
pub struct DialogCache {
    background: Vec<String>,
    background_key: String,
    backdrop: (Vec<String>, Vec<String>, Vec<String>),
    source: Vec<String>,
    inner: usize,
    wrapped: Vec<String>,
    items: Option<Vec<String>>,
    query: Option<Option<String>>,
    start: usize,
    folder_parent: String,
    folder_start: usize,
}

impl DialogCache {
    fn background_rows(
        &mut self,
        background: &[String],
        size: usize,
        height: usize,
        x: usize,
        dialog_width: usize,
    ) -> &(Vec<String>, Vec<String>, Vec<String>) {
        let key = format!("{size}:{height}:{x}:{dialog_width}:{}", canvas());
        if key != self.background_key || background != self.background.as_slice() {
            self.background_key = key;
            self.background = background.to_vec();
            let base: Vec<String> = (0..height).map(|index| fit(&plain(background.get(index).map(String::as_str).unwrap_or("")), size)).collect();
            self.backdrop = (
                base.iter().map(|line| c::dim(line)).collect(),
                base.iter().map(|line| c::dim(&cells(line, 0, x))).collect(),
                base.iter().map(|line| c::dim(&cells(line, x + dialog_width, size))).collect(),
            );
        }
        &self.backdrop
    }
    fn wrap(&mut self, lines: &[String], inner: usize) -> Vec<String> {
        if inner != self.inner || lines != self.source.as_slice() {
            self.inner = inner;
            self.source = lines.to_vec();
            self.wrapped = lines.iter().flat_map(|line| line.split('\n').flat_map(|part| wrap_words(part, inner, 10_000)).collect::<Vec<_>>()).collect();
        }
        self.wrapped.clone()
    }
    fn menu_start(&mut self, items: &[String], query: &Option<String>, selected: usize, count: usize) -> usize {
        if self.items.as_deref() != Some(items) || self.query.as_ref() != Some(query) {
            self.items = Some(items.to_vec());
            self.query = Some(query.clone());
            self.start = 0;
        }
        self.start = self.start.min(items.len().saturating_sub(count)).min(selected);
        if selected >= self.start + count {
            self.start = selected + 1 - count;
        }
        self.start
    }
    fn folder_start(&mut self, folder: &str, len: usize, selected: Option<usize>, count: usize) -> usize {
        if self.folder_parent != folder {
            self.folder_parent = folder.to_string();
            self.folder_start = 0;
        }
        let Some(selected) = selected else {
            self.folder_start = 0;
            return 0;
        };
        let selected = selected.min(len.saturating_sub(1));
        self.folder_start = self.folder_start.min(len.saturating_sub(count)).min(selected);
        if selected >= self.folder_start + count {
            self.folder_start = selected + 1 - count;
        }
        self.folder_start
    }
}

fn cells(value: &str, start: usize, end: usize) -> String {
    let (mut column, mut result) = (0, String::new());
    for ch in plain(value).chars() {
        let next = column + char_width(ch);
        if column >= start && next <= end {
            result.push(ch);
        } else if next > start && column < end {
            result.push_str(&" ".repeat(next.min(end) - column.max(start)));
        }
        column = next;
        if column >= end {
            break;
        }
    }
    result
}

fn input_text(value: &str, cursor: usize, size: usize, focused: bool) -> String {
    let chars: Vec<char> = safe(value).chars().collect();
    let caret = cursor.min(chars.len());
    let (mut start, mut used, mut end, mut after_width) = (caret, 0, caret, 0);
    while start > 0 && used + char_width(chars[start - 1]) < size.saturating_sub(4) {
        start -= 1;
        used += char_width(chars[start]);
    }
    while end < chars.len() && after_width <= size {
        after_width += char_width(chars[end]);
        end += 1;
    }
    let before: String = chars[start..caret].iter().collect();
    let after: String = chars[caret..end].iter().collect();
    fit(&format!("{}{before}{}{after}", if start > 0 { "‹" } else { " " }, if focused { c::bold(&c::cyan("|")) } else { String::new() }), size)
}

fn emphasis() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?i)(?:→|Branch:|Nhánh đích|Target:|Target branch)").unwrap())
}

/// A line of dialog text with an icon set: color marks what kind of line it is, so a few things
/// stand out instead of every line that names a branch. A heading (`api → dev`) is bold, an
/// arrow or a warning colors its mark, `name  · detail` keeps the detail quiet.
fn text_line(line: &str) -> String {
    let line = safe(line);
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    if trimmed.starts_with('⚠') || trimmed.starts_with('!') {
        return c::yellow(&line);
    }
    let with_detail = |text: &str| match text.split_once(" · ") {
        Some((name, detail)) => format!("{}{}", name.trim_end(), c::muted(&format!("  · {detail}"))),
        None => text.to_string(),
    };
    for (mark, paint) in [("→ ", c::cyan as c::Paint), ("✓ ", c::green), ("+ ", c::green), ("↑ ", c::green), ("↓ ", c::yellow)] {
        if let Some(rest) = trimmed.strip_prefix(mark) {
            return format!("{indent}{}{}", paint(mark), if indent.is_empty() { rest.to_string() } else { with_detail(rest) });
        }
    }
    let heading = line.contains(" → ") && !line.contains(". ") && !line.ends_with('.') && !line.contains(':');
    if heading && indent.is_empty() {
        return c::bold(&c::cyan(&line));
    }
    // `Label: value`: the value is what one reads the line for.
    match line.split_once(": ") {
        Some((label, value))
            if indent.is_empty() && label.starts_with(char::is_uppercase) && label.chars().count() <= 24 && !label.contains('.') && !value.is_empty() =>
        {
            format!("{} {value}", c::muted(&format!("{label}:")))
        }
        _ => line,
    }
}

/// What a commit takes in, in at most `rows` lines: a title with the file count and line counts,
/// then the files (change letter, path, +/−), then what is left out or in the way.
pub fn commit_card(context: &kapygit_core::git::commit_context::CommitContext, inner: usize, rows: usize) -> Vec<String> {
    let counts = |added: Option<u64>, removed: Option<u64>| match (added, removed) {
        (Some(added), Some(removed)) => format!("{} {}", c::green(&format!("+{added}")), c::red(&format!("−{removed}"))),
        _ => c::dim("bin"),
    };
    let mut out = Vec::new();
    if context.files.is_empty() {
        out.push(c::muted(&t!("Không có thay đổi để commit.")));
        return out;
    }
    let total = counts(Some(context.added), Some(context.removed));
    out.push(if context.staged {
        format!("{} {} {total}", c::bold(&c::cyan(&t!("SẼ COMMIT"))), c::muted(&t!("· {0} file đã stage ·", context.files.len())))
    } else {
        format!("{} {} {total}", c::bold(&c::yellow(&t!("CHƯA STAGE"))), c::muted(&t!("· commit sẽ stage cả {0} file ·", context.files.len())))
    });
    let mut notes: Vec<String> = Vec::new();
    if context.conflicts > 0 {
        notes.push(c::red(&t!("! {0} file đang xung đột: giải quyết trước khi commit", context.conflicts)));
    }
    if context.staged && context.left_out > 0 {
        notes.push(c::dim(&t!("{0} thay đổi chưa stage không vào commit này", context.left_out)));
    }
    let room = rows.saturating_sub(1 + notes.len());
    let shown = if context.files.len() > room { room.saturating_sub(1) } else { context.files.len() };
    for file in context.files.iter().take(shown) {
        let code = match file.code {
            'A' | '?' => c::green(&file.code.to_string()),
            'D' => c::red(&file.code.to_string()),
            'R' | 'C' => c::violet(&file.code.to_string()),
            _ => c::yellow(&file.code.to_string()),
        };
        let lines = counts(file.added.map(u64::from), file.removed.map(u64::from));
        out.push(crate::render::screen::align(&format!("  {code} {}", safe(&file.path)), &lines, inner));
    }
    if shown < context.files.len() {
        out.push(c::dim(&t!("  … và {0} file khác", context.files.len() - shown)));
    }
    out.extend(notes);
    out.truncate(rows);
    out
}

/// The filter field of a searchable menu: a search symbol, the typed text and a cursor, or a hint
/// while nothing is typed.
fn search_field(query: &str, inner: usize) -> String {
    let symbol = crate::render::icons::Glyph::Search.symbol();
    let text = if query.is_empty() { format!("{}{}", c::cyan("|"), c::muted(&t!("gõ để lọc"))) } else { format!("{}{}", safe(query), c::cyan("|")) };
    surface(&fit(&format!(" {} {text}", c::cyan(symbol)), inner), 236)
}

/// One menu row with an icon set: marker, symbol, label and why it is unavailable on the left;
/// "recent" and the command's own key on the right. `glyphs` keeps the symbol column when any
/// row of the menu has one.
fn menu_row(entry: &crate::views::menu::MenuEntry, selected: bool, glyphs: bool, inner: usize) -> String {
    let disabled = entry.note.is_some();
    let marker = if selected { c::cyan("›") } else { " ".to_string() };
    let symbol = match entry.glyph {
        Some(glyph) => {
            let paint: c::Paint = if disabled {
                c::muted
            } else if crate::views::menu::destructive(glyph) {
                c::red
            } else {
                c::cyan
            };
            format!("{} ", paint(glyph.symbol()))
        }
        None if glyphs => "  ".to_string(),
        None => String::new(),
    };
    let label = safe(&entry.label);
    let label = if disabled {
        c::muted(&label)
    } else if selected {
        c::bold(&label)
    } else {
        label
    };
    let note = entry.note.as_deref().map(|note| c::yellow(&format!(" · {}", safe(note)))).unwrap_or_default();
    let mut right = String::new();
    if entry.recent {
        right.push_str(&c::dim(&t!("gần đây")));
        right.push_str("  ");
    }
    if let Some(key) = entry.shortcut.as_deref().filter(|key| !key.is_empty()) {
        // Text, not a keycap: a keycap's own background would end the selected row's band.
        right.push_str(&if disabled { c::muted(key) } else { c::bold(&c::cyan(key)) });
        right.push(' ');
    }
    let line = crate::render::screen::align(&format!(" {marker} {symbol}{label}{note}"), &right, inner);
    if selected { surface(&line, 24) } else { line }
}

/// Renders `model` over a dimmed `background`; registers its controls on `mouse`.
pub fn render_dialog(
    background: &[String],
    size: usize,
    height: usize,
    model: &DialogModel,
    mut mouse: Option<&mut dyn Areas>,
    cache: &mut DialogCache,
) -> DialogLayout {
    let dialog_width = 84.min(size.saturating_sub(6));
    let inner = dialog_width.saturating_sub(6);
    let max_height = 12.max(height.saturating_sub(4));
    let icons = crate::render::icons::icons();
    let (kind, icon) = match model.kind {
        DialogKind::Input => (t!("NHẬP THÔNG TIN"), icons.changes),
        DialogKind::Confirm => (t!("XÁC NHẬN THAO TÁC"), if model.danger { icons.operation } else { icons.commit }),
        DialogKind::Menu => (t!("CHỌN THAO TÁC"), icons.logs),
        DialogKind::Message => (t!("THÔNG BÁO"), icons.overview),
    };
    let kind = model.heading.clone().unwrap_or(kind);
    let kind = crate::render::icons::with_icon(if icons.decorated { icon } else { "" }, &kind);
    let accent: c::Paint = if model.danger {
        c::red
    } else if model.kind == DialogKind::Confirm {
        c::yellow
    } else {
        c::cyan
    };
    let intro = vec![c::dim(&kind), c::bold(&accent(&safe(&model.title))), c::muted(&safe(model.subtitle.as_deref().unwrap_or("Kapybara Git")))];
    let mut content: Vec<String> = Vec::new();
    let (mut field_row, mut list_row, mut list_start, mut visible_rows, mut offset): (Option<usize>, Option<usize>, usize, usize, usize) =
        (None, None, 0, 0, 0);
    let mut folder_row: Option<usize> = None;
    match model.kind {
        DialogKind::Input => {
            content.push(String::new());
            content.push(c::bold(&safe(model.field.as_deref().unwrap_or(&t!("Giá trị")))));
            field_row = Some(intro.len() + content.len());
            let cursor = model.cursor.unwrap_or_else(|| model.value.chars().count());
            content.extend(field_box(&model.value, cursor, inner, model.focus == 0));
            let mut detail: Vec<String> = match &model.error {
                Some(error) => wrap_text(&format!("! {error}"), inner, 2).iter().map(|line| c::red(line)).collect(),
                None => model.lines.iter().flat_map(|line| wrap_text(line, inner, 2)).take(2).map(|line| c::muted(&line)).collect(),
            };
            while detail.len() < 2 {
                detail.push(String::new());
            }
            content.extend(detail);
            if let Some(context) = &model.commit {
                // What fits between the field and the buttons (16 rows are the dialog's own).
                let room = max_height.saturating_sub(17);
                if room >= 2 {
                    content.push(String::new());
                    content.extend(commit_card(context, inner, room));
                }
            }
            if let Some(list) = &model.folders {
                visible_rows = folder_rows(max_height);
                // Keep the folder list steady until the highlight reaches an edge.
                list_start = cache.folder_start(&list.folder, list.rows.len(), list.selected, visible_rows);
                folder_row = Some(intro.len() + content.len() + 1);
                content.extend(folder_lines(list, inner, visible_rows, list_start));
            }
        }
        DialogKind::Menu => {
            let rich = icons.decorated && !model.entries.is_empty() && model.entries.len() == model.items.len();
            // A choice dialog: what the choices act on comes first, then the choices. The text
            // gives way to the list on a short terminal.
            if !model.lines.is_empty() {
                let wrapped = cache.wrap(&model.lines, inner);
                let room = max_height.saturating_sub(intro.len() + model.items.len().min(model.menu_rows) + 9).max(2);
                content.push(String::new());
                for line in wrapped.iter().take(room) {
                    content.push(if icons.decorated {
                        text_line(line)
                    } else if line.trim_start().starts_with('!') || line.starts_with('⚠') {
                        c::yellow(line)
                    } else if emphasis().is_match(line) {
                        c::bold(&c::cyan(line))
                    } else {
                        safe(line)
                    });
                }
                if wrapped.len() > room {
                    content.push(c::dim(&t!("… còn {0} dòng", wrapped.len() - room)));
                }
                content.push(String::new());
            }
            let lead = content.len();
            match &model.query {
                Some(query) if rich => content.push(search_field(query, inner)),
                Some(query) => content.push(surface(&fit(&format!(" / {}|", safe(query)), inner), 236)),
                None => content.push(c::muted(&t!("↑↓ chọn · Enter thực hiện"))),
            }
            list_row = Some(intro.len() + content.len());
            visible_rows = model.menu_rows.min(max_height.saturating_sub(intro.len() + content.len() + 6)).max(1);
            if !model.lines.is_empty() || (icons.decorated && model.query.is_none()) {
                // A few choices under their text: no empty list rows below them.
                visible_rows = visible_rows.min(model.items.len().max(1));
            }
            let items = &model.items;
            let selection = model.selected.min(items.len().saturating_sub(1));
            list_start = cache.menu_start(items, &model.query, selection, visible_rows);
            let glyphs = model.entries.iter().any(|entry| entry.glyph.is_some());
            for (index, item) in items.iter().enumerate().skip(list_start).take(visible_rows) {
                if rich {
                    content.push(menu_row(&model.entries[index], index == selection, glyphs, inner));
                    continue;
                }
                content.push(if index == selection {
                    surface(&fit(&format!(" › {}", safe(item)), inner), 24)
                } else {
                    fit(&format!("   {}", safe(item)), inner)
                });
            }
            if items.is_empty() {
                content.push(c::muted(&t!("Không có mục phù hợp.")));
            }
            while content.len() < lead + 1 + visible_rows {
                content.push(String::new());
            }
            content.push(c::dim(&t!("{0}/{1} mục", if items.is_empty() { 0 } else { selection + 1 }, items.len())));
        }
        DialogKind::Confirm | DialogKind::Message => {
            // A help list filters as one types: the filter takes the blank row above the text.
            content.push(match &model.query {
                Some(query) if !query.is_empty() => surface(&fit(&format!(" / {}|", safe(query)), inner), 236),
                Some(_) => c::muted(&t!("Gõ để lọc phím tắt")),
                None => String::new(),
            });
            let lines = cache.wrap(&model.lines, inner);
            visible_rows = model.text_rows.min(max_height.saturating_sub(intro.len() + 7)).max(1);
            offset = model.offset.min(lines.len().saturating_sub(visible_rows));
            for line in lines.iter().skip(offset).take(visible_rows) {
                content.push(if icons.decorated {
                    text_line(line)
                } else if emphasis().is_match(line) {
                    c::bold(&c::cyan(line))
                } else {
                    safe(line)
                });
            }
            if lines.len() > visible_rows {
                content.push(c::dim(&t!("↑↓ cuộn · {0}–{1}/{2} dòng", offset + 1, lines.len().min(offset + visible_rows), lines.len())));
            }
        }
    }
    // Every dialog: Enter does what the main button says; a confirmation also takes y.
    let primary_key = if model.kind == DialogKind::Confirm { "Enter / y" } else { "Enter" };
    let primary_label = model.primary.clone().unwrap_or_else(|| match model.kind {
        DialogKind::Input => t!("Tiếp tục"),
        DialogKind::Confirm => t!("Xác nhận"),
        DialogKind::Menu => t!("Chọn"),
        DialogKind::Message => t!("Đóng"),
    });
    let primary = format!(" {} {primary_key} · {primary_label} ", if model.focus == 1 { "›" } else { " " });
    let cancel = t!(" {0} Esc · Hủy ", if model.focus == 2 { "›" } else { " " });
    let has_cancel = model.kind != DialogKind::Message;
    let button_size = width(&primary) + if has_cancel { width(&cancel) + 3 } else { 0 };
    let button_x = inner.saturating_sub(button_size);
    let primary_paint: c::Paint = if model.danger { c::red } else { c::green };
    let mut button_row = format!("{}{}", " ".repeat(button_x), surface(&c::bold(&primary_paint(&primary)), if model.focus == 1 { 24 } else { 238 }));
    if has_cancel {
        button_row.push_str("   ");
        button_row.push_str(&surface(&if model.focus == 2 { c::bold(&c::cyan(&cancel)) } else { c::muted(&cancel) }, if model.focus == 2 { 24 } else { 238 }));
    }
    if let Some(running) = &model.progress {
        button_row = progress::line(running, inner);
    }
    let hint = match model.kind {
        _ if model.progress.is_some() => String::new(),
        DialogKind::Input if model.folders.is_some() => t!("↑↓ chọn thư mục · Tab / → mở · Enter chọn · Esc / chuột phải hủy"),
        DialogKind::Input => t!("Tab đổi mục · Enter tiếp tục · Esc / chuột phải hủy"),
        DialogKind::Confirm => t!("Enter / y đồng ý · Esc / n hủy · Tab / ←→ chọn nút"),
        _ => t!("Esc / chuột phải quay lại"),
    };
    // A menu's Choose/Cancel buttons already say how to leave; other dialogs keep the hint.
    let (top_left, top_right, bottom_left, bottom_right, horizontal, vertical, close_mark) =
        if icons.is_ascii() { ("+", "+", "+", "+", "-", "|", " x ") } else { ("╭", "╮", "╰", "╯", "─", "│", " × ") };
    let mut body: Vec<String> = intro.clone();
    body.extend(content);
    body.push(String::new());
    body.push(c::edge(&horizontal.repeat(inner)));
    let button_index = body.len();
    body.push(button_row);
    if model.kind != DialogKind::Menu {
        body.push(c::dim(&hint));
    }
    let dialog_height = body.len() + 2;
    let x = size.saturating_sub(dialog_width) / 2;
    let y = height.saturating_sub(dialog_height) / 2;
    let mut rows = vec![accent(&format!("{top_left}{}{top_right}", horizontal.repeat(dialog_width.saturating_sub(2))))];
    for line in &body {
        rows.push(format!("{}{}{}", accent(vertical), surface(&format!("  {}  ", fit(line, inner)), 235), accent(vertical)));
    }
    rows.push(accent(&format!("{bottom_left}{}{bottom_right}", horizontal.repeat(dialog_width.saturating_sub(2)))));
    let (base, left, right) = cache.background_rows(background, size, height, x, dialog_width).clone();
    let mut lines = base;
    for (row, text) in rows.iter().enumerate() {
        if y + row >= height {
            break;
        }
        lines[y + row] = format!("{}{text}{}", left[y + row], right[y + row]);
    }
    if let (Some(mouse), Some(running)) = (mouse.as_deref_mut(), &model.progress) {
        // Nothing here takes a click while the work runs, except the key that stops it.
        mouse.add_area(0, 0, size, height, Some(Hit::Absorb), Some(Hit::Absorb));
        if running.stop == Stop::Offered {
            let cells = width(&progress::stop_hint());
            mouse.add_area(x + 3 + inner - cells, y + 1 + button_index, cells, 1, Some(Hit::Target { name: "op.stop", index: 0 }), None);
        }
    } else if let Some(mouse) = mouse {
        mouse.add_area(0, 0, size, height, Some(Hit::Absorb), Some(Hit::Absorb));
        mouse.add_area(x, y, dialog_width, dialog_height, Some(Hit::Absorb), Some(Hit::Target { name: "dialog.scroll", index: 0 }));
        mouse.add_area(x + dialog_width.saturating_sub(5), y + 1, 3, 1, Some(Hit::Target { name: "dialog.cancel", index: 0 }), None);
        if let Some(row) = field_row {
            mouse.add_area(x + 3, y + 1 + row, inner, 3, Some(Hit::Target { name: "dialog.focus", index: 0 }), None);
        }
        if let (Some(row), Some(list)) = (folder_row, &model.folders) {
            let count = visible_rows.min(list.rows.len().saturating_sub(list_start));
            for line in 0..count {
                mouse.add_area(x + 3, y + 1 + row + line, inner, 1, Some(Hit::Row { list: "dialog-folders", index: list_start + line }), None);
            }
        }
        if let Some(list) = list_row {
            let count = visible_rows.min(model.items.len());
            for row in 0..count {
                mouse.add_area(x + 3, y + 1 + list + row, inner, 1, Some(Hit::Row { list: "dialog", index: list_start + row }), None);
            }
        }
        let control_y = y + 1 + button_index;
        mouse.add_area(x + 3 + button_x, control_y, width(&primary), 1, Some(Hit::Target { name: "dialog.primary", index: 0 }), None);
        if has_cancel {
            mouse.add_area(x + 3 + button_x + width(&primary) + 3, control_y, width(&cancel), 1, Some(Hit::Target { name: "dialog.cancel", index: 0 }), None);
        }
    }
    // The close affordance shares the context row so the title remains unclipped.
    let close_row = y + 1;
    if close_row < lines.len() {
        let close = format!("{}{}", fit(&body[0], inner.saturating_sub(3)), c::muted(close_mark));
        lines[close_row] = format!("{}{}{}{}{}", left[close_row], accent(vertical), surface(&format!("  {close}  "), 235), accent(vertical), right[close_row]);
    }
    DialogLayout { lines, x, y, width: dialog_width, height: dialog_height, visible_rows, offset }
}
