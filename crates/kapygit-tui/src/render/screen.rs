//! Small ANSI renderer, ported from `src/screen.ts`: colors, display widths, clipping that keeps
//! SGR sequences, panels and list viewports. Output must match the TypeScript version cell for
//! cell, so every rule here mirrors it.

use kapygit_core::i18n::{Language, language};
use kapygit_core::text::{plain, safe};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};
use unicode_normalization::char::is_combining_mark;

pub use kapygit_core::text::{plain as strip, safe as sanitize};

static COLORED: AtomicBool = AtomicBool::new(true);

/// `--no-color` wins, then `--color` or `FORCE_COLOR` (not `0`), then `NO_COLOR` turns colors off.
pub fn init_color(args: &[String]) {
    let force = std::env::var("FORCE_COLOR").map(|value| value != "0").unwrap_or(false);
    let colored = !args.iter().any(|arg| arg == "--no-color") && (args.iter().any(|arg| arg == "--color") || force || std::env::var_os("NO_COLOR").is_none());
    COLORED.store(colored, Ordering::Relaxed);
}
pub fn colored() -> bool {
    COLORED.load(Ordering::Relaxed)
}

/// Locale used for dates and times of the active display language.
pub fn locale() -> &'static str {
    if language() == Language::En { "en-GB" } else { "vi-VN" }
}

static UTC_TIMES: AtomicBool = AtomicBool::new(false);

/// Shows times in UTC instead of the machine's time zone. The golden data was recorded in UTC,
/// and Windows ignores `TZ`, so golden tests switch this on rather than relying on the runner.
pub fn use_utc_times(on: bool) {
    UTC_TIMES.store(on, Ordering::Relaxed);
}

/// `millis` as a date and time in the displayed time zone: local, or UTC after [`use_utc_times`].
pub fn display_time(millis: i64) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    use chrono::{Local, TimeZone, Utc};
    if UTC_TIMES.load(Ordering::Relaxed) {
        Utc.timestamp_millis_opt(millis).single().map(|time| time.fixed_offset())
    } else {
        Local.timestamp_millis_opt(millis).single().map(|time| time.fixed_offset())
    }
}

/// `HH:MM:SS` in local time, 24-hour (the same in both locales).
pub fn format_time(millis: i64) -> String {
    display_time(millis).map(|time| time.format("%H:%M:%S").to_string()).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderingOptions {
    pub theme: String,
    pub side_panel_percent: Option<u8>,
    pub wrap_diff: bool,
}
impl Default for RenderingOptions {
    fn default() -> Self {
        RenderingOptions { theme: "dark".into(), side_panel_percent: None, wrap_diff: false }
    }
}

type Palette = HashMap<u8, [u8; 3]>;

fn dark() -> Palette {
    [
        (22, [16, 47, 39]),
        (24, [24, 59, 84]),
        (52, [56, 25, 37]),
        (81, [85, 217, 246]),
        (111, [132, 180, 255]),
        (121, [102, 225, 175]),
        (147, [180, 162, 247]),
        (210, [255, 127, 151]),
        (222, [255, 207, 118]),
        (234, [10, 16, 29]),
        (235, [16, 25, 42]),
        (231, [245, 249, 255]),
        (236, [22, 34, 54]),
        (238, [35, 49, 73]),
        (240, [47, 64, 91]),
        (243, [93, 111, 143]),
        (245, [134, 153, 185]),
        (253, [219, 230, 247]),
    ]
    .into_iter()
    .collect()
}

struct State {
    options: RenderingOptions,
    /// The SGR sequence of every color number for this palette, built once per theme: frames
    /// ask for colors thousands of times, and formatting each one cost more than drawing.
    escapes: Escapes,
}

struct Escapes {
    fg: Vec<String>,
    bg: Vec<String>,
}

impl Escapes {
    fn new(palette: &Palette) -> Escapes {
        let sequence = |layer: u8, n: u8| match palette.get(&n) {
            Some([r, g, b]) => format!("\x1b[{layer};2;{r};{g};{b}m"),
            None => format!("\x1b[{layer};5;{n}m"),
        };
        Escapes { fg: (0..=255).map(|n| sequence(38, n)).collect(), bg: (0..=255).map(|n| sequence(48, n)).collect() }
    }
}

fn state() -> &'static RwLock<State> {
    static STATE: OnceLock<RwLock<State>> = OnceLock::new();
    STATE.get_or_init(|| RwLock::new(State { options: RenderingOptions::default(), escapes: Escapes::new(&dark()) }))
}

/// Runs `read` with the current escape table (a poisoned lock still holds a whole table).
fn with_escapes<T>(read: impl FnOnce(&Escapes) -> T) -> T {
    let state = state().read().unwrap_or_else(|poisoned| poisoned.into_inner());
    read(&state.escapes)
}

/// `parts` joined into one string sized up front, without the formatting machinery.
fn join(parts: &[&str]) -> String {
    let mut out = String::with_capacity(parts.iter().map(|part| part.len()).sum());
    for part in parts {
        out.push_str(part);
    }
    out
}

pub fn rendering() -> RenderingOptions {
    state().read().map(|state| state.options.clone()).unwrap_or_default()
}

pub fn set_rendering(options: RenderingOptions) {
    let mut palette = dark();
    if options.theme == "light" {
        for (key, value) in [
            (22, [210, 240, 222]),
            (24, [205, 225, 250]),
            (52, [255, 220, 228]),
            (81, [0, 90, 115]),
            (111, [30, 75, 155]),
            (121, [0, 110, 60]),
            (147, [110, 50, 175]),
            (210, [165, 25, 60]),
            (222, [140, 85, 0]),
            (231, [12, 24, 44]),
            (234, [250, 251, 255]),
            (235, [245, 248, 253]),
            (236, [227, 236, 249]),
            (238, [220, 229, 242]),
            (240, [150, 170, 200]),
            (243, [85, 105, 135]),
            (245, [60, 80, 110]),
            (253, [24, 35, 55]),
        ] {
            palette.insert(key, value);
        }
    }
    if options.theme == "soft" {
        // Dark with less glare: warm grey surfaces and quieter accents, for long sessions.
        for (key, value) in [
            (22, [34, 48, 40]),
            (24, [52, 62, 78]),
            (52, [64, 38, 42]),
            (81, [126, 190, 200]),
            (111, [140, 165, 210]),
            (121, [150, 200, 160]),
            (147, [180, 165, 215]),
            (210, [225, 140, 145]),
            (222, [225, 195, 130]),
            (231, [236, 234, 228]),
            (234, [30, 31, 34]),
            (235, [36, 38, 42]),
            (236, [44, 47, 52]),
            (238, [54, 58, 64]),
            (240, [74, 79, 88]),
            (243, [120, 125, 134]),
            (245, [150, 155, 163]),
            (253, [208, 206, 200]),
        ] {
            palette.insert(key, value);
        }
    }
    if options.theme == "warm" {
        // Light on warm paper, with darker accents so text stays readable.
        for (key, value) in [
            (22, [222, 238, 214]),
            (24, [236, 222, 196]),
            (52, [246, 218, 212]),
            (81, [0, 105, 120]),
            (111, [40, 80, 150]),
            (121, [40, 115, 50]),
            (147, [115, 60, 150]),
            (210, [175, 40, 50]),
            (222, [150, 90, 0]),
            (231, [40, 30, 20]),
            (234, [251, 247, 238]),
            (235, [246, 240, 228]),
            (236, [238, 230, 214]),
            (238, [230, 221, 203]),
            (240, [180, 165, 140]),
            (243, [115, 100, 80]),
            (245, [90, 75, 58]),
            (253, [48, 38, 28]),
        ] {
            palette.insert(key, value);
        }
    }
    if options.theme == "contrast" {
        for (key, value) in
            [(234, [0, 0, 0]), (235, [8, 8, 12]), (240, [150, 165, 195]), (243, [150, 165, 195]), (245, [210, 220, 240]), (253, [255, 255, 255])]
        {
            palette.insert(key, value);
        }
    }
    let normalized = RenderingOptions { theme: if options.theme.is_empty() { "dark".into() } else { options.theme }, ..options };
    if let Ok(mut state) = state().write() {
        *state = State { options: normalized, escapes: Escapes::new(&palette) };
    }
}

pub fn fg(n: u8) -> String {
    if !colored() {
        return String::new();
    }
    with_escapes(|escapes| escapes.fg[n as usize].clone())
}
pub fn bg(n: u8) -> String {
    if !colored() {
        return String::new();
    }
    with_escapes(|escapes| escapes.bg[n as usize].clone())
}
/// Reset plus the page background and text color.
pub fn canvas() -> String {
    if colored() { with_escapes(|escapes| join(&["\x1b[0m", &escapes.bg[234], &escapes.fg[253]])) } else { String::new() }
}

pub fn panel_width(size: usize, fraction: f64, minimum: usize, maximum: Option<usize>) -> usize {
    let maximum = maximum.unwrap_or_else(|| size.saturating_sub(minimum + 1));
    let percent = rendering().side_panel_percent;
    let cap = if percent.is_some() { size.saturating_sub(minimum + 1) } else { maximum };
    let share = (size as f64 * percent.map(|p| p as f64 / 100.0).unwrap_or(fraction)).floor() as usize;
    minimum.max(cap.min(share))
}

/// Home becomes `~`; long paths keep their first folder and the tail, where the repo name is.
pub fn short_path(value: &str, size: usize, home: &str) -> String {
    let mut text = safe(value);
    if !home.is_empty() && (text == home || text.starts_with(&format!("{home}/")) || text.starts_with(&format!("{home}\\"))) {
        text = format!("~{}", &text[home.len()..]);
    }
    if width(&text) <= size || size < 8 {
        return text;
    }
    let separator = if text.contains('/') { "/" } else { "\\" };
    let parts: Vec<&str> = text.split(separator).collect();
    let head = if parts[0].is_empty() { parts[..2.min(parts.len())].join(separator) } else { parts[0].to_string() };
    let mut tail = String::new();
    for index in (1..parts.len()).rev() {
        let next = format!("{separator}{}{tail}", parts[index]);
        if width(&format!("{head}{separator}…{next}")) > size {
            break;
        }
        tail = next;
    }
    if !tail.is_empty() {
        return format!("{head}{separator}…{tail}");
    }
    let chars: Vec<char> = text.chars().collect();
    let keep = size.saturating_sub(1).min(chars.len());
    format!("…{}", chars[chars.len() - keep..].iter().collect::<String>())
}

pub fn wrap_text(value: &str, size: usize, limit: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let (mut row, mut used) = (String::new(), 0);
    for ch in safe(value).chars() {
        let cells = char_width(ch);
        if used + cells > size && !row.is_empty() {
            rows.push(std::mem::take(&mut row));
            used = 0;
            if rows.len() >= limit {
                return rows;
            }
        }
        row.push(ch);
        used += cells;
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows.truncate(limit);
    rows
}

/// Like [`wrap_text`], but breaks prose between words: a row ends at its last space when one is in
/// its second half, and the space is not carried to the next row. A word longer than a row is
/// still cut by cells. The first row keeps its indentation.
pub fn wrap_words(value: &str, size: usize, limit: usize) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let mut rest: Vec<char> = safe(value).chars().collect();
    while !rest.is_empty() && rows.len() < limit {
        let (mut cells, mut end, mut space) = (0, 0, None);
        while end < rest.len() {
            let cell = char_width(rest[end]);
            if cells + cell > size && end > 0 {
                break;
            }
            if rest[end] == ' ' && end > 0 {
                space = Some(end);
            }
            cells += cell;
            end += 1;
        }
        let cut = match space {
            Some(at) if end < rest.len() && rest[end] != ' ' && at * 2 >= end => at,
            _ => end,
        };
        rows.push(rest[..cut].iter().collect::<String>().trim_end().to_string());
        rest.drain(..cut);
        while rest.first() == Some(&' ') {
            rest.remove(0);
        }
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

fn tint(n: u8, text: &str) -> String {
    if !colored() {
        return text.to_string();
    }
    with_escapes(|escapes| join(&[&escapes.fg[n as usize], text, &escapes.fg[253]]))
}

/// The palette of `src/screen.ts` (`color.*`).
pub mod color {
    use super::*;
    pub fn blue(s: &str) -> String {
        tint(111, s)
    }
    pub fn cyan(s: &str) -> String {
        tint(81, s)
    }
    pub fn violet(s: &str) -> String {
        tint(147, s)
    }
    pub fn green(s: &str) -> String {
        tint(121, s)
    }
    pub fn yellow(s: &str) -> String {
        tint(222, s)
    }
    pub fn red(s: &str) -> String {
        tint(210, s)
    }
    pub fn muted(s: &str) -> String {
        tint(245, s)
    }
    pub fn dim(s: &str) -> String {
        tint(243, s)
    }
    pub fn edge(s: &str) -> String {
        tint(240, s)
    }
    pub fn bold(s: &str) -> String {
        if colored() { join(&["\x1b[1m", s, "\x1b[22m"]) } else { s.to_string() }
    }
    pub fn selected(s: &str) -> String {
        if colored() { with_escapes(|escapes| join(&[&escapes.bg[24], &escapes.fg[231], &plain(s), "\x1b[49m", &escapes.fg[253]])) } else { s.to_string() }
    }
    /// A color function chosen at run time (`(active ? color.cyan : color.edge)(…)`).
    pub type Paint = fn(&str) -> String;
}

pub fn surface(text: &str, background: u8) -> String {
    if !colored() {
        return plain(text);
    }
    with_escapes(|escapes| {
        let (back, text_color) = (&escapes.bg[background as usize], &escapes.fg[253]);
        let canvas = ["\x1b[0m", &escapes.bg[234], text_color];
        // Most text carries no reset to rewrite: skip the two copies `replace` makes.
        if !text.contains("\x1b[0m") && !text.contains("\x1b[49m") {
            return join(&[back, text_color, text, canvas[0], canvas[1], canvas[2]]);
        }
        let prefix = join(&[back, text_color]);
        let body = text.replace("\x1b[0m", &prefix).replace("\x1b[49m", back);
        join(&[&prefix, &body, canvas[0], canvas[1], canvas[2]])
    })
}
pub fn surface_default(text: &str) -> String {
    surface(text, 235)
}
pub fn keycap(key: &str, text: &str) -> String {
    let cap = surface(&format!(" {key} "), 238);
    if text.is_empty() { cap } else { format!("{cap} {}", color::muted(text)) }
}
pub fn align(left: &str, right: &str, size: usize) -> String {
    if size == 0 {
        return String::new();
    }
    let right_size = (size - 1).min(width(right));
    format!("{} {}", fit(left, size - right_size - 1), fit(right, right_size))
}
pub fn join_columns(columns: &[Vec<String>], gap: &str) -> Vec<String> {
    let rows = columns.iter().map(Vec::len).max().unwrap_or(0);
    (0..rows)
        .map(|index| {
            columns
                .iter()
                .map(|column| column.get(index).cloned().unwrap_or_else(|| " ".repeat(width(column.first().map(String::as_str).unwrap_or("")))))
                .collect::<Vec<_>>()
                .join(gap)
        })
        .collect()
}

/// Terminal cells of one character, the same table as the TypeScript version.
pub fn char_width(ch: char) -> usize {
    let c = ch as u32;
    if c < 0x300 {
        return 1;
    }
    if is_combining_mark(ch) {
        return 0;
    }
    let wide = c >= 0x1100
        && (c <= 0x115f
            || c == 0x2329
            || c == 0x232a
            || (0x2e80..=0xa4cf).contains(&c)
            || (0xac00..=0xd7a3).contains(&c)
            || (0xf900..=0xfaff).contains(&c)
            || (0xfe10..=0xfe6f).contains(&c)
            || (0xff00..=0xff60).contains(&c)
            || c >= 0x1f300);
    if wide { 2 } else { 1 }
}

/// Terminal cells `text` takes, without escape sequences and control characters. Frames call
/// this for every cell they lay out, so ASCII is counted byte by byte and only other characters
/// are decoded (the same answer as summing [`char_width`] over [`kapygit_core::text::visible_chars`]).
pub fn width(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut index, mut cells) = (0, 0);
    while index < bytes.len() {
        let byte = bytes[index];
        if byte < 0x80 {
            if byte == 0x1b
                && let Some(length) = kapygit_core::text::csi_length(&bytes[index..])
            {
                index += length;
                continue;
            }
            if byte >= 0x20 && byte != 0x7f {
                cells += 1;
            }
            index += 1;
            continue;
        }
        let ch = text[index..].chars().next().unwrap_or('\0');
        if !kapygit_core::text::control(ch) {
            cells += char_width(ch);
        }
        index += ch.len_utf8().max(1);
    }
    cells
}

/// Pads or clips `text` to exactly `size` cells, keeping SGR sequences and ending a clipped
/// text with `…`.
pub fn fit(text: &str, size: usize) -> String {
    let cells = width(text);
    if cells <= size {
        return format!("{text}{}", " ".repeat(size - cells));
    }
    let mut result = String::new();
    let mut used = 0;
    let mut rest = text;
    let limit = size.saturating_sub(1);
    while let Some(ch) = rest.chars().next() {
        if ch == '\x1b' && rest[1..].starts_with('[') {
            let end = rest[2..].find(|c: char| !(c.is_ascii_digit() || c == ';')).map(|i| i + 2);
            if let Some(end) = end
                && rest[end..].starts_with('m')
            {
                result.push_str(&rest[..=end]);
                rest = &rest[end + 1..];
                continue;
            }
        }
        let w = char_width(ch);
        if used + w > limit {
            break;
        }
        result.push(ch);
        used += w;
        rest = &rest[ch.len_utf8()..];
    }
    format!("{result}{}{}{}", if size > 0 { "…" } else { "" }, if colored() { "\x1b[0m" } else { "" }, " ".repeat(size.saturating_sub(used + 1)))
}

pub fn panel(title: &str, lines: &[String], size: usize, height: usize, active: bool) -> Vec<String> {
    let border: color::Paint = if active { color::cyan } else { color::edge };
    let inner = size.saturating_sub(4);
    let heading = color::bold(&(if active { color::cyan } else { color::muted })(&safe(title)));
    let icons = crate::render::icons::icons();
    let [horizontal, vertical, _, _] = icons.borders;
    let rule = horizontal.repeat(size.saturating_sub(2));
    let [top_left, top_right, bottom_left, bottom_right] = icons.corners;
    let side = border(vertical);
    let mut out = vec![border(&format!("{top_left}{rule}{top_right}")), format!("{side}{}{side}", surface(&format!(" {} ", fit(&heading, inner)), 236))];
    for index in 0..height.saturating_sub(3) {
        let line = lines.get(index).map(String::as_str).unwrap_or("");
        out.push(format!("{side}{}{side}", surface_default(&format!(" {} ", fit(line, inner)))));
    }
    out.push(border(&format!("{bottom_left}{rule}{bottom_right}")));
    out
}

/// Same-width sections share a full divider rather than disconnected boxes.
pub fn stack_panels(sections: &[Vec<String>], active: bool) -> Vec<String> {
    let mut output: Vec<String> = Vec::new();
    let [horizontal, _, tee_left, tee_right] = crate::render::icons::icons().borders;
    for section in sections {
        if output.is_empty() {
            output.extend(section.iter().cloned());
            continue;
        }
        let size = width(section.first().map(String::as_str).unwrap_or(""));
        let paint: color::Paint = if active { color::cyan } else { color::edge };
        let last = output.len() - 1;
        output[last] = paint(&format!("{tee_left}{}{tee_right}", horizontal.repeat(size.saturating_sub(2))));
        output.extend(section.iter().skip(1).cloned());
    }
    output
}

/// The `count` items around `cursor`, centered when possible.
pub fn viewport<T: Clone>(items: &[T], cursor: usize, count: usize) -> Vec<(T, usize)> {
    let start = (cursor as isize - (count / 2) as isize).min(items.len() as isize - count as isize).max(0) as usize;
    items.iter().enumerate().skip(start).take(count).map(|(index, item)| (item.clone(), index)).collect()
}

/// Keeps rows still while the cursor is visible; scrolls only at an edge.
#[derive(Default, Clone, Debug)]
pub struct ListViewport {
    start: usize,
}
impl ListViewport {
    pub fn show(&mut self, len: usize, cursor: usize, count: usize) -> std::ops::Range<usize> {
        let count = count.max(1);
        let cursor = cursor.min(len.saturating_sub(1));
        self.start = self.start.min(cursor).min(len.saturating_sub(count));
        if cursor >= self.start + count {
            self.start = cursor + 1 - count;
        }
        self.start..(self.start + count).min(len)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn width_matches_summing_visible_characters() {
        let slow = |text: &str| {
            let mut cells = 0;
            kapygit_core::text::visible_chars(text, |ch| cells += char_width(ch));
            cells
        };
        for text in [
            "",
            "plain ascii",
            "\x1b[31mred\x1b[0m and \x1b[1;38;5;24mbold\x1b[0m",
            "tiếng Việt có dấu",
            "e\u{301}\u{302} combining",
            "日本語 wide 한국",
            "tab\tnew\nline\x7f del \u{85} c1",
            "\x1b alone, \x1b[ broken, \x1b[12",
            "╭─ ⌂ ⎇ ≣ ⟳ ⚙ ✦ ◉ ○ ✓ ✗ \u{f0d0} ─╮",
        ] {
            assert_eq!(width(text), slow(text), "{text:?}");
        }
    }

    use super::*;

    #[test]
    fn widths_and_clipping_match_the_typescript_renderer() {
        crate::render::icons::set_icon_set(crate::render::icons::IconSet::Classic);
        COLORED.store(false, Ordering::Relaxed);
        assert_eq!(width("Tiếng Việt"), 10);
        assert_eq!(char_width('漢'), 2);
        assert_eq!(char_width('\u{301}'), 0);
        assert_eq!(fit("abcdef", 4), "abc…");
        assert_eq!(fit("ab", 4), "ab  ");
        assert_eq!(fit("漢字漢字", 5), "漢字…");
        assert_eq!(align("left", "right", 12), "left   right");
        assert_eq!(short_path("/home/me/projects/api", 40, "/home/me"), "~/projects/api");
        assert_eq!(short_path("/very/long/path/to/the/repository-name", 22, ""), "…o/the/repository-name");
        assert_eq!(wrap_text("abcdef", 4, 3), vec!["abcd", "ef"]);
        assert_eq!(wrap_words("nếu xung đột thì dừng", 10, 9), vec!["nếu xung", "đột thì", "dừng"]);
        assert_eq!(wrap_words("  → abcdefghij", 6, 9), vec!["  →", "abcdef", "ghij"]);
        assert_eq!(wrap_words("", 6, 9), vec![""]);
        let mut list = ListViewport::default();
        assert_eq!(list.show(10, 0, 4), 0..4);
        assert_eq!(list.show(10, 3, 4), 0..4);
        assert_eq!(list.show(10, 4, 4), 1..5);
        assert_eq!(list.show(10, 2, 4), 1..5);
        let boxed = panel("T", &["x".into()], 8, 4, false);
        assert_eq!(boxed, vec!["┌──────┐", "│ T    │", "│ x    │", "└──────┘"]);
    }
}
