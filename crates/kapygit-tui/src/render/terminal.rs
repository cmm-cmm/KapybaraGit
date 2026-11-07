//! Writing frames to the terminal, ported from `src/terminal-render.ts`: only changed rows are
//! sent, and a row is patched cell by cell when that is shorter and safe (plain SGR styles and
//! single-cell or wide characters without combining marks).

use super::screen::char_width;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Glyph {
    ch: char,
    width: usize,
    style: String,
}

/// Splits `canvas + line` into SGR sequences and characters.
fn tokens(text: &str) -> Vec<Result<&str, char>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        if ch == '\x1b' && rest[1..].starts_with('[') {
            let body = &rest[2..];
            let len = body.chars().take_while(|c| c.is_ascii_digit() || *c == ';').count();
            if body[len..].starts_with('m') {
                out.push(Ok(&rest[..len + 3]));
                rest = &rest[len + 3..];
                continue;
            }
        }
        out.push(Err(ch));
        rest = &rest[ch.len_utf8()..];
    }
    out
}

fn styled_glyphs(line: &str, canvas: &str) -> Option<Vec<Glyph>> {
    if tokens(canvas).iter().any(|token| token.is_err()) {
        return None;
    }
    let (mut bold, mut fg, mut bg): (Option<String>, Option<String>, Option<String>) = (None, None, None);
    let mut style = String::new();
    let mut glyphs = Vec::new();
    let combined = format!("{canvas}{line}");
    for token in tokens(&combined) {
        match token {
            Ok(sgr) => {
                let body = &sgr[2..sgr.len() - 1];
                let codes: Vec<i64> = body.split(';').map(|code| code.parse().unwrap_or(0)).collect();
                let mut index = 0;
                while index < codes.len() {
                    let code = codes[index];
                    match code {
                        0 => {
                            bold = None;
                            fg = None;
                            bg = None;
                        }
                        1 => bold = Some("1".into()),
                        22 => bold = None,
                        39 => fg = None,
                        49 => bg = None,
                        30..=37 | 90..=97 => fg = Some(code.to_string()),
                        40..=47 | 100..=107 => bg = Some(code.to_string()),
                        38 | 48 => {
                            let mode = codes.get(index + 1).copied();
                            let count = match mode {
                                Some(2) => 5,
                                Some(5) => 3,
                                _ => 0,
                            };
                            if count == 0 || index + count > codes.len() {
                                return None;
                            }
                            if codes[index + 2..index + count].iter().any(|value| *value > 255) {
                                return None;
                            }
                            let value = codes[index..index + count].iter().map(i64::to_string).collect::<Vec<_>>().join(";");
                            if code == 38 {
                                fg = Some(value)
                            } else {
                                bg = Some(value)
                            }
                            index += count - 1;
                        }
                        _ => return None,
                    }
                    index += 1;
                }
                style = [&bold, &fg, &bg].iter().filter_map(|part| part.as_deref()).collect::<Vec<_>>().join(";");
            }
            Err(ch) => {
                let cells = char_width(ch);
                let point = ch as u32;
                // Grapheme clusters and unknown controls keep whole-row painting.
                if cells == 0 || point < 32 || (127..160).contains(&point) || point >= 0x10000 || ch == '\u{200d}' {
                    return None;
                }
                glyphs.push(Glyph { ch, width: cells, style: style.clone() });
            }
        }
    }
    Some(glyphs)
}

fn cell_patch(before: &str, after: &str, row: usize, canvas: &str) -> Option<String> {
    let previous = styled_glyphs(before, canvas)?;
    let next = styled_glyphs(after, canvas)?;
    let total = |glyphs: &[Glyph]| glyphs.iter().map(|glyph| glyph.width).sum::<usize>();
    if total(&previous) != total(&next) {
        return None;
    }
    let (mut start, mut column, mut end, mut previous_end) = (0, 1, next.len(), previous.len());
    while start < end && start < previous_end && previous[start] == next[start] {
        column += next[start].width;
        start += 1;
    }
    while end > start && previous_end > start && previous[previous_end - 1] == next[end - 1] {
        end -= 1;
        previous_end -= 1;
    }
    if start == end {
        return Some(String::new());
    }
    let mut output = format!("{canvas}\x1b[{row};{column}H");
    let mut style: Option<&str> = None;
    for glyph in &next[start..end] {
        if style != Some(glyph.style.as_str()) {
            if !canvas.is_empty() || !glyph.style.is_empty() || style.map(|s| !s.is_empty()).unwrap_or(false) {
                output.push_str("\x1b[0m");
                if !glyph.style.is_empty() {
                    output.push_str(&format!("\x1b[{}m", glyph.style));
                }
            }
            style = Some(glyph.style.as_str());
        }
        output.push(glyph.ch);
    }
    output.push_str(canvas);
    Some(output)
}

/// Remembers the last frame and returns the bytes that turn it into the next one.
#[derive(Default, Debug)]
pub struct TerminalFrame {
    lines: Vec<String>,
    columns: usize,
    rows: usize,
    canvas: String,
}

impl TerminalFrame {
    pub fn reset(&mut self) {
        *self = TerminalFrame::default();
    }
    pub fn paint(&mut self, lines: &[String], columns: usize, rows: usize, canvas: &str) -> String {
        let mut output = String::new();
        if self.lines.is_empty() || columns != self.columns || rows != self.rows || canvas != self.canvas {
            output.push_str(canvas);
            output.push_str("\x1b[H");
            output.push_str(&lines.iter().map(|line| format!("{line}{canvas}\x1b[K")).collect::<Vec<_>>().join("\r\n"));
            output.push_str(canvas);
            output.push_str("\x1b[J");
        } else {
            for (index, line) in lines.iter().enumerate() {
                if self.lines.get(index) == Some(line) {
                    continue;
                }
                let whole = format!("{canvas}\x1b[{};1H{line}{canvas}\x1b[K", index + 1);
                let patch = self.lines.get(index).and_then(|before| cell_patch(before, line, index + 1, canvas));
                match patch {
                    Some(patch) if patch.len() < whole.len() => output.push_str(&patch),
                    _ => output.push_str(&whole),
                }
            }
            if lines.len() < self.lines.len() {
                output.push_str(&format!("{canvas}\x1b[{};1H\x1b[J", lines.len() + 1));
            }
        }
        self.lines = lines.to_vec();
        self.columns = columns;
        self.rows = rows;
        self.canvas = canvas.to_string();
        output
    }
}
