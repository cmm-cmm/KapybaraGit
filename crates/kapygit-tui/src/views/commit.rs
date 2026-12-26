//! Commit details: changed files and the diff of the selected file. Ported from
//! `src/commit-view.ts`.

use crate::mouse::{Areas, Hit};
use crate::render::screen::{ListViewport, color as c, fit, join_columns, panel, panel_width, rendering, surface, wrap_text};
use crate::views::progress::{Loading, placeholder, spinner};
use kapygit_core::git::graph::{ChangedFile, CommitData, DiffKind, DiffLine, FileDiff};
use kapygit_core::t;
use kapygit_core::text::safe;

#[derive(Clone, Debug)]
struct WrappedRow {
    line: usize,
    text: String,
    continuation: bool,
}

pub struct CommitBrowser {
    pub data: CommitData,
    pub focus: usize,
    pub file_cursor: usize,
    /// Index into `data.files` of the loaded diff.
    pub loaded_index: Option<usize>,
    pub diff: Option<FileDiff>,
    pub offset: usize,
    pub horizontal: usize,
    pub file_query: String,
    pub diff_query: String,
    pub notice: String,
    pub error: String,
    /// The file whose diff is being read: an index into `data.files`.
    pub loading: Option<(usize, Loading)>,
    pub word: bool,
    pub viewport: ListViewport,
    wrap_cache: Option<(usize, Vec<WrappedRow>)>,
    wrap_offset: usize,
    wrap_logical: Option<usize>,
}

impl CommitBrowser {
    pub fn new(data: CommitData) -> CommitBrowser {
        CommitBrowser {
            data,
            focus: 0,
            file_cursor: 0,
            loaded_index: None,
            diff: None,
            offset: 0,
            horizontal: 0,
            file_query: String::new(),
            diff_query: String::new(),
            notice: String::new(),
            error: String::new(),
            loading: None,
            word: false,
            viewport: ListViewport::default(),
            wrap_cache: None,
            wrap_offset: 0,
            wrap_logical: None,
        }
    }
    /// Visible files with their index in `data.files`.
    pub fn files(&self) -> Vec<(ChangedFile, usize)> {
        let query = self.file_query.to_lowercase();
        self.data
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| query.is_empty() || format!("{} {}", file.path, file.old_path.as_deref().unwrap_or("")).to_lowercase().contains(&query))
            .map(|(index, file)| (file.clone(), index))
            .collect()
    }
    pub fn selected_file(&self) -> Option<(ChangedFile, usize)> {
        self.files().get(self.file_cursor).cloned()
    }
    pub fn load(&mut self, index: usize, diff: FileDiff) {
        self.wrap_cache = None;
        self.wrap_offset = 0;
        self.loaded_index = Some(index);
        self.offset = diff.lines.iter().position(|line| line.kind == DiffKind::Hunk).unwrap_or(0);
        self.diff = Some(diff);
        self.loading = None;
        self.horizontal = 0;
        self.notice.clear();
        self.error.clear();
    }
    pub fn fail(&mut self, index: usize, error: &str) {
        self.loaded_index = Some(index);
        self.diff = None;
        self.loading = None;
        self.wrap_cache = None;
        self.error = error.to_string();
        self.offset = 0;
    }
    fn wrapping(&self) -> bool {
        rendering().wrap_diff && self.wrap_cache.as_ref().is_some_and(|(_, rows)| !rows.is_empty())
    }
    pub fn move_by(&mut self, delta: isize) {
        if self.focus == 0 {
            let len = self.files().len() as isize;
            self.file_cursor = (self.file_cursor as isize + delta).clamp(0, (len - 1).max(0)) as usize;
        } else if self.wrapping() {
            let rows = &self.wrap_cache.as_ref().expect("wrapped").1;
            self.wrap_offset = (self.wrap_offset as isize + delta).clamp(0, rows.len() as isize - 1) as usize;
            self.offset = rows[self.wrap_offset].line;
            self.wrap_logical = Some(self.offset);
        } else {
            let len = self.diff.as_ref().map(|diff| diff.lines.len()).filter(|len| *len > 0).unwrap_or(1) as isize;
            self.offset = (self.offset as isize + delta).clamp(0, len - 1) as usize;
        }
    }
    pub fn jump(&mut self, last: bool) {
        if self.focus == 0 {
            self.file_cursor = if last { self.files().len().saturating_sub(1) } else { 0 };
        } else if self.wrapping() {
            let rows = &self.wrap_cache.as_ref().expect("wrapped").1;
            self.wrap_offset = if last { rows.len() - 1 } else { 0 };
            self.offset = rows[self.wrap_offset].line;
            self.wrap_logical = Some(self.offset);
        } else {
            let len = self.diff.as_ref().map(|diff| diff.lines.len()).filter(|len| *len > 0).unwrap_or(1);
            self.offset = if last { len - 1 } else { 0 };
        }
    }
    fn wrapped(&mut self, size: usize, count: usize) -> Vec<WrappedRow> {
        let Some(diff) = &self.diff else { return Vec::new() };
        if self.wrap_cache.as_ref().is_none_or(|(cached, _)| *cached != size) {
            let mut rows: Vec<WrappedRow> = Vec::new();
            for (index, line) in diff.lines.iter().enumerate() {
                for (chunk, text) in wrap_text(&line.text.replace('\t', "    "), size.saturating_sub(15).max(1), 100_001).into_iter().enumerate() {
                    rows.push(WrappedRow { line: index, text, continuation: chunk > 0 });
                }
                if rows.len() > 100_000 {
                    rows.clear();
                    self.notice = t!("Diff vượt giới hạn wrap; dùng cuộn ngang để xem đầy đủ.");
                    break;
                }
            }
            self.wrap_cache = Some((size, rows));
            self.wrap_offset = 0;
            self.wrap_logical = None;
        }
        let rows = &self.wrap_cache.as_ref().expect("wrapped").1;
        if self.wrap_logical != Some(self.offset) {
            self.wrap_offset = rows.iter().position(|row| row.line == self.offset).unwrap_or(0);
            self.wrap_logical = Some(self.offset);
        }
        rows.iter().skip(self.wrap_offset).take(count).cloned().collect()
    }
    pub fn matches(&self) -> Vec<usize> {
        let query = self.diff_query.to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        self.diff
            .as_ref()
            .map(|diff| diff.lines.iter().enumerate().filter(|(_, line)| line.text.to_lowercase().contains(&query)).map(|(i, _)| i).collect())
            .unwrap_or_default()
    }
    pub fn search(&mut self, query: &str) {
        if self.focus == 0 {
            self.file_query = query.to_string();
            self.file_cursor = 0;
        } else {
            self.diff_query = query.to_string();
            match self.matches().first() {
                Some(&found) => {
                    self.offset = found;
                    self.notice.clear();
                }
                None => self.notice = if query.is_empty() { String::new() } else { t!("Không tìm thấy nội dung phù hợp.") },
            }
        }
    }
    pub fn next_match(&mut self, forward: bool) {
        let matches = self.matches();
        if matches.is_empty() {
            self.notice = t!("Nhấn / để tìm trong nội dung thay đổi.");
            return;
        }
        self.offset = if forward {
            matches.iter().copied().find(|&index| index > self.offset).unwrap_or(matches[0])
        } else {
            matches.iter().rev().copied().find(|&index| index < self.offset).unwrap_or(*matches.last().expect("matches"))
        };
        self.notice.clear();
    }
}

/// JavaScript `text.slice(skip)` on UTF-16 code units.
fn utf16_skip(text: &str, skip: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for ch in text.chars() {
        if units >= skip {
            out.push(ch);
        }
        units += ch.len_utf16();
    }
    out
}

fn diff_row(line: &DiffLine, browser: &CommitBrowser, size: usize, text: Option<&str>, continuation: bool) -> String {
    let code = match text {
        Some(text) => text.to_string(),
        None => utf16_skip(&safe(&line.text.replace('\t', "    ")), browser.horizontal),
    };
    let old = line.old_line.map(|n| n.to_string()).unwrap_or_default();
    let new = line.new_line.map(|n| n.to_string()).unwrap_or_default();
    let sign = match line.kind {
        DiffKind::Add => "+",
        DiffKind::Delete => "−",
        _ => " ",
    };
    let numbered = if continuation {
        format!("{} ↪ {code}", " ".repeat(11))
    } else {
        format!("{}{}{} {sign} {code}", c::dim(&fit(&old, 5)), c::dim(crate::render::icons::icons().borders[1]), c::dim(&fit(&new, 5)))
    };
    let mut row = match line.kind {
        DiffKind::Add => surface(&c::green(&fit(&numbered, size)), 22),
        DiffKind::Delete => surface(&c::red(&fit(&numbered, size)), 52),
        DiffKind::Hunk => c::violet(&code),
        DiffKind::Meta => c::muted(&code),
        DiffKind::Context => numbered,
    };
    if !browser.diff_query.is_empty() && line.text.to_lowercase().contains(&browser.diff_query.to_lowercase()) {
        row = c::selected(&fit(&row, size));
    }
    row
}

pub fn render_commit(browser: &mut CommitBrowser, size: usize, height: usize, mouse: Option<&mut dyn Areas>) -> Vec<String> {
    let mut mouse = mouse;
    let summary_height = if height >= 17 { 5 } else { 0 };
    let content_height = height - summary_height;
    let left_size = panel_width(size, 0.3, 23, Some(39));
    let right_size = size - left_size - 1;
    let count = content_height.saturating_sub(4).max(1);
    if let Some(mouse) = mouse.as_deref_mut() {
        mouse.add_area(
            0,
            summary_height,
            left_size,
            content_height,
            Some(Hit::Target { name: "commit-focus", index: 0 }),
            Some(Hit::Scroll { list: "commit-files" }),
        );
        mouse.add_area(
            left_size + 1,
            summary_height,
            right_size,
            content_height,
            Some(Hit::Target { name: "commit-focus", index: 1 }),
            Some(Hit::Scroll { list: "commit-diff" }),
        );
    }
    let visible = browser.files();
    let reading = browser.loading.filter(|(_, since)| since.shows()).map(|(index, _)| index);
    browser.file_cursor = browser.file_cursor.min(visible.len().saturating_sub(1));
    let range = browser.viewport.show(visible.len(), browser.file_cursor, count);
    let mut files: Vec<String> = Vec::new();
    for (row, index) in range.enumerate() {
        let (file, data_index) = &visible[index];
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(2, summary_height + row + 3, left_size.saturating_sub(4), 1, Some(Hit::Row { list: "commit-files", index }), None);
        }
        let status: String = file.status.chars().next().map(String::from).unwrap_or_default();
        let tint: c::Paint = match status.as_str() {
            "A" => c::green,
            "D" => c::red,
            "R" => c::violet,
            _ => c::yellow,
        };
        let line = format!(
            "{} {} {} {}",
            if index == browser.file_cursor { "›" } else { " " },
            if Some(*data_index) == reading {
                spinner()
            } else if Some(*data_index) == browser.loaded_index {
                "●"
            } else {
                "○"
            },
            tint(&status),
            safe(&file.path)
        );
        files.push(if index == browser.file_cursor && browser.focus == 0 { c::selected(&fit(&line, left_size.saturating_sub(4))) } else { line });
    }
    if files.is_empty() {
        files.push(c::muted(&if browser.data.files.is_empty() { t!("Commit không thay đổi file.") } else { t!("Không có file phù hợp.") }));
    }
    while files.len() < count {
        files.push(String::new());
    }
    let heading = if browser.file_query.is_empty() { t!("A thêm · M sửa · D xóa · R đổi tên") } else { t!("Tìm: {0}", browser.file_query) };
    let mut left_lines = vec![c::muted(&heading)];
    left_lines.extend(files);
    let left = panel(&t!("FILES · {0} thay đổi", browser.data.files.len()), &left_lines, left_size, content_height, browser.focus == 0);

    let visible_count = content_height.saturating_sub(5).max(1);
    let inner = right_size.saturating_sub(4);
    let wrapped = if rendering().wrap_diff { browser.wrapped(inner, visible_count) } else { Vec::new() };
    let mut rows: Vec<String> = Vec::new();
    if let Some(diff) = &browser.diff {
        if !wrapped.is_empty() {
            for item in &wrapped {
                rows.push(diff_row(&diff.lines[item.line], browser, inner, Some(&item.text), item.continuation));
            }
        } else {
            for line in diff.lines.iter().skip(browser.offset).take(visible_count) {
                rows.push(diff_row(line, browser, inner, None, false));
            }
        }
    }
    if rows.is_empty() {
        rows.push(if !browser.error.is_empty() {
            c::red(&browser.error)
        } else if let Some((_, since)) = browser.loading {
            placeholder(since, &t!("Đang đọc diff"))
        } else {
            c::muted(&if browser.data.files.is_empty() {
                t!("Không có diff trong commit này.")
            } else {
                t!("Chọn file rồi nhấn Enter để xem thay đổi.")
            })
        });
    }
    while rows.len() < content_height.saturating_sub(5) {
        rows.push(String::new());
    }
    let info = if !browser.error.is_empty() {
        c::red(&t!("Không đọc được diff · chọn file khác hoặc mở log (5)"))
    } else if let Some(diff) = &browser.diff {
        let kind = if diff.binary { c::yellow(&t!("BINARY · không có diff văn bản")) } else { c::dim(&t!("dòng cũ │ dòng mới · nội dung")) };
        t!("{0} {1}  {2}", c::green(&format!("+{}", diff.additions)), c::red(&format!("−{}", diff.deletions)), kind)
    } else if browser.loading.is_some() {
        String::new()
    } else {
        c::dim(&t!("Chọn file ở cột bên trái"))
    };
    let total = browser.diff.as_ref().map(|diff| diff.lines.len()).unwrap_or(0);
    let footer = if !browser.diff_query.is_empty() {
        t!("{0} kết quả · n/N tiếp/trước", browser.matches().len())
    } else if total > 0 {
        t!("dòng {0}–{1}/{2}", total.min(browser.offset + 1), total.min(browser.offset + visible_count), total)
    } else {
        String::new()
    };
    let title = match &browser.diff {
        Some(diff) => format!("DIFF · {}", safe(&diff.file.path)),
        None => "FILE DIFF".into(),
    };
    let mut right_lines = vec![info];
    right_lines.extend(rows);
    right_lines.push(c::muted(&footer));
    let right = panel(&title, &right_lines, right_size, content_height, browser.focus == 1);
    let content = join_columns(&[left, right], " ");
    if summary_height == 0 {
        return content;
    }
    let data = &browser.data;
    let basis = match data.parents.first() {
        Some(parent) => t!(
            "parent {0}{1}",
            parent.chars().take(8).collect::<String>(),
            if data.parents.len() > 1 { t!(" · merge, so với parent đầu tiên") } else { String::new() }
        ),
        None => t!("root commit · tất cả file mới"),
    };
    let date: String = data.date.chars().take(19).collect::<String>().replacen('T', " ", 1);
    let mut out = panel(
        &format!("COMMIT · {}", data.short_sha),
        &[c::bold(&safe(&data.subject)), c::muted(&format!("{} · {date} · {basis}", safe(&data.author)))],
        size,
        summary_height,
        false,
    );
    out.extend(content);
    out
}
