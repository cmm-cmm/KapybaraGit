//! Terminal input, ported from `src/terminal-keys.ts`, `TerminalInput` in `src/mouse.ts` and
//! Node's readline key decoding: bytes become text keys, decoded key reports, SGR mouse events
//! and bracketed paste. Unknown terminal responses are never turned into shortcuts.

use crate::mouse::{Button, MouseEvent};
use regex::Regex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// A key as Node's readline reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub sequence: String,
    pub name: Option<String>,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
}

/// One keypress: the text it types (if any) and the key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyEvent {
    pub text: Option<String>,
    pub key: Key,
    pub repeat: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String),
    /// The terminal window gained (`true`) or lost focus (`CSI I` / `CSI O`, mode 1004).
    Focus(bool),
}

fn nav(letter: char) -> Option<&'static str> {
    Some(match letter {
        'A' => "up",
        'B' => "down",
        'C' => "right",
        'D' => "left",
        'H' => "home",
        'F' => "end",
        'Z' => "tab",
        _ => return None,
    })
}
fn tilde(code: u32) -> Option<&'static str> {
    Some(match code {
        1 | 7 => "home",
        2 => "insert",
        3 => "delete",
        4 | 8 => "end",
        5 => "pageup",
        6 => "pagedown",
        _ => return None,
    })
}
fn virtual_key(code: u32) -> Option<&'static str> {
    Some(match code {
        8 => "backspace",
        9 => "tab",
        13 => "return",
        27 => "escape",
        33 => "pageup",
        34 => "pagedown",
        35 => "end",
        36 => "home",
        37 => "left",
        38 => "up",
        39 => "right",
        40 => "down",
        45 => "insert",
        46 => "delete",
        _ => return None,
    })
}
fn special(code: u32) -> Option<&'static str> {
    Some(match code {
        9 => "tab",
        13 => "return",
        27 => "escape",
        127 => "backspace",
        57348 => "insert",
        57349 => "delete",
        57350 => "left",
        57351 => "right",
        57352 => "up",
        57353 => "down",
        57354 => "pageup",
        57355 => "pagedown",
        57356 => "home",
        57357 => "end",
        _ => return None,
    })
}

fn result(sequence: &str, name: &str, modifiers: u32, text: Option<String>) -> KeyEvent {
    let bits = modifiers.saturating_sub(1);
    KeyEvent {
        text: if bits & 62 != 0 { None } else { text },
        key: Key { sequence: sequence.to_string(), name: Some(name.to_string()), shift: bits & 1 != 0, meta: bits & 58 != 0, ctrl: bits & 4 != 0 },
        repeat: 1,
    }
}

fn unicode(sequence: &str, code: u32, modifiers: u32) -> Option<KeyEvent> {
    if let Some(name) = special(code) {
        return Some(result(sequence, name, modifiers, None));
    }
    if !(32..=0x10ffff).contains(&code) || (0xd800..=0xdfff).contains(&code) || (0xe000..=0xf8ff).contains(&code) {
        return None;
    }
    let ch = char::from_u32(code)?;
    let text = ch.to_string();
    let name = if code == 32 { "space".to_string() } else { text.to_lowercase() };
    Some(result(sequence, &name, modifiers, Some(text)))
}

fn patterns() -> &'static [Regex; 6] {
    static PATTERNS: OnceLock<[Regex; 6]> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            Regex::new(r"^\x1b(\[|O)([a-d])$").unwrap(),
            Regex::new(r"^\x1b(?:\[|O)([\d;:]*)([ABCDHFZ])$").unwrap(),
            Regex::new(r"^\x1b\[(\d+)(?:;(\d+)(?::([123]))?)?~$").unwrap(),
            Regex::new(r"^\x1b\[(\d+)(?::([\d:]*))?(?:;(\d+)(?::([123]))?)?(?:;([\d:]+))?u$").unwrap(),
            Regex::new(r"^\x1b\[27;(\d+);(\d+)~$").unwrap(),
            Regex::new(r"^\x1b\[([\d;]*)_$").unwrap(),
        ]
    })
}

fn sgr_mouse() -> &'static Regex {
    static SGR: OnceLock<Regex> = OnceLock::new();
    SGR.get_or_init(|| Regex::new(r"^\x1b\[<(\d+);(\d+);(\d+)([Mm])$").unwrap())
}

fn number(text: Option<regex::Match>) -> u32 {
    text.and_then(|m| m.as_str().parse().ok()).unwrap_or(0)
}

/// Decodes a complete keyboard report.
pub fn terminal_key(sequence: &str) -> Option<KeyEvent> {
    if let Some(rest) = sequence.strip_prefix('\x1b').filter(|rest| rest.starts_with('\x1b')) {
        let mut event = terminal_key(rest)?;
        event.text = None;
        event.key.meta = true;
        event.key.sequence = sequence.to_string();
        return Some(event);
    }
    if sequence == "\x1b" {
        return Some(result(sequence, "escape", 1, None));
    }
    let [shifted, legacy, numbered, modern, modified, windows] = patterns();
    if let Some(caps) = shifted.captures(sequence) {
        let letter = caps[2].chars().next()?.to_ascii_uppercase();
        return Some(result(sequence, nav(letter)?, if &caps[1] == "[" { 2 } else { 5 }, None));
    }
    if let Some(caps) = legacy.captures(sequence) {
        let params: Vec<&str> = caps[1].split(';').collect();
        let fallback = if sequence.starts_with("\x1bO") { params[0] } else { "" };
        let raw = params.get(1).copied().filter(|p| !p.is_empty()).or(Some(fallback).filter(|p| !p.is_empty())).unwrap_or("1");
        let modifier: Vec<&str> = raw.split(':').collect();
        if modifier.get(1) == Some(&"3") {
            return None;
        }
        let letter = caps[2].chars().next()?;
        let value: u32 = modifier[0].parse().ok().filter(|n| *n > 0).unwrap_or(1);
        let modifiers = if letter == 'Z' { 1 + ((value - 1) | 1) } else { value };
        return Some(result(sequence, nav(letter)?, modifiers, None));
    }
    if let Some(caps) = numbered.captures(sequence)
        && caps.get(3).map(|m| m.as_str()) != Some("3")
        && let Some(name) = tilde(number(caps.get(1)))
    {
        let modifiers = number(caps.get(2));
        return Some(result(sequence, name, if modifiers == 0 { 1 } else { modifiers }, None));
    }
    if let Some(caps) = modern.captures(sequence) {
        if caps.get(4).map(|m| m.as_str()) == Some("3") {
            return None;
        }
        let modifiers = match number(caps.get(3)) {
            0 => 1,
            n => n,
        };
        let shifted_code: u32 = caps.get(2).and_then(|m| m.as_str().split(':').next()).and_then(|n| n.parse().ok()).unwrap_or(0);
        let code = if (modifiers - 1) & 1 != 0 && shifted_code != 0 { shifted_code } else { number(caps.get(1)) };
        let mut event = unicode(sequence, code, modifiers);
        if let (Some(event), Some(points)) = (event.as_mut(), caps.get(5))
            && event.text.is_some()
        {
            let points: Vec<Option<u32>> = points.as_str().split(':').map(|p| p.parse().ok()).collect();
            if points.len() <= 64 && points.iter().all(|p| p.map(|p| (32..=0x10ffff).contains(&p) && !(0xd800..=0xdfff).contains(&p)).unwrap_or(false)) {
                event.text = Some(points.iter().filter_map(|p| p.and_then(char::from_u32)).collect());
            }
        }
        return event;
    }
    if let Some(caps) = modified.captures(sequence) {
        return unicode(sequence, number(caps.get(2)), number(caps.get(1)));
    }
    // ConPTY's Win32 input mode reports key-up separately and uses virtual-key codes.
    if let Some(caps) = windows.captures(sequence) {
        let fields: Vec<&str> = caps[1].split(';').collect();
        if fields.len() > 6 {
            return None;
        }
        let value = |index: usize| -> u32 {
            match fields.get(index) {
                Some(text) if !text.is_empty() => text.parse().unwrap_or(0),
                _ => u32::from(index == 5),
            }
        };
        let (vk, code, down, state, repeat) = (value(0), value(2), value(3), value(4), value(5));
        if down != 1 {
            return None;
        }
        let modifiers = 1 + u32::from(state & 16 != 0) + if state & 3 != 0 { 2 } else { 0 } + if state & 12 != 0 { 4 } else { 0 };
        let mut event = match virtual_key(vk) {
            Some(name) => Some(result(sequence, name, modifiers, None)),
            None => unicode(sequence, if state & 12 != 0 && (65..=90).contains(&vk) { vk + 32 } else { code }, modifiers),
        }?;
        event.repeat = repeat.clamp(1, 100);
        return Some(event);
    }
    None
}

/// Node's readline decoding of typed text (no escape sequences except ESC + one character).
pub fn decode_text(text: &str) -> Vec<KeyEvent> {
    let mut events = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let mut ch = chars[index];
        index += 1;
        let mut sequence = ch.to_string();
        let mut escaped = false;
        if ch == '\x1b' {
            escaped = true;
            let Some(&next) = chars.get(index) else {
                events.push(KeyEvent { text: None, key: Key { sequence, name: Some("escape".into()), ..Key::default() }, repeat: 1 });
                break;
            };
            index += 1;
            ch = next;
            sequence.push(ch);
            if ch == '\x1b'
                && let Some(&next) = chars.get(index)
            {
                index += 1;
                ch = next;
                sequence.push(ch);
            }
        }
        let mut key = Key { sequence: sequence.clone(), ..Key::default() };
        match ch {
            '\r' => key.name = Some("return".into()),
            '\n' => key.name = Some("enter".into()),
            '\t' => key.name = Some("tab".into()),
            '\x08' | '\x7f' => key.name = Some("backspace".into()),
            '\x1b' => key.name = Some("escape".into()),
            ' ' => key.name = Some("space".into()),
            _ if !escaped && (ch as u32) <= 0x1a => {
                key.name = char::from_u32(ch as u32 + 'a' as u32 - 1).map(|c| c.to_string());
                key.ctrl = true;
            }
            _ if ch.is_ascii_alphanumeric() => {
                key.name = Some(ch.to_ascii_lowercase().to_string());
                key.shift = ch.is_ascii_uppercase();
            }
            _ => {}
        }
        if key.name.is_some() && matches!(ch, '\r' | '\n' | '\t' | '\x08' | '\x7f' | '\x1b' | ' ') || (escaped && key.name.is_some()) {
            key.meta = escaped;
        }
        if escaped && key.name.is_none() {
            key.meta = true;
        }
        let emitted = if escaped { None } else { Some(sequence) };
        events.push(KeyEvent { text: emitted, key, repeat: 1 });
    }
    events
}

/// `KAPYGIT_ESCAPE_TIMEOUT_MS` (1–2000), else 200 ms over SSH and 35 ms locally.
pub fn escape_delay() -> Duration {
    let configured: Option<u64> = std::env::var("KAPYGIT_ESCAPE_TIMEOUT_MS").ok().and_then(|v| v.parse().ok()).filter(|v| (1..=2000).contains(v));
    let ssh = ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"].iter().any(|name| std::env::var_os(name).is_some());
    Duration::from_millis(configured.unwrap_or(if ssh { 200 } else { 35 }))
}

/// Frames terminal reports so their numeric payload never becomes shortcuts.
pub struct TerminalInput {
    bytes: Vec<u8>,
    pending: String,
    deadline: Option<Instant>,
    discarded: bool,
    discarded_bytes: usize,
    paste: Option<String>,
    control: bool,
    pub escape_timeout: Duration,
    pub sequence_timeout: Duration,
}

impl Default for TerminalInput {
    fn default() -> Self {
        TerminalInput::new(escape_delay(), Duration::from_millis(500))
    }
}

fn find_final(text: &str, from: usize) -> Option<usize> {
    text[from..].char_indices().find(|(_, ch)| ('@'..='~').contains(ch) || *ch == '\x1b').map(|(i, _)| i + from)
}

impl TerminalInput {
    pub fn new(escape_timeout: Duration, sequence_timeout: Duration) -> TerminalInput {
        TerminalInput {
            bytes: Vec::new(),
            pending: String::new(),
            deadline: None,
            discarded: false,
            discarded_bytes: 0,
            paste: None,
            control: false,
            escape_timeout,
            sequence_timeout,
        }
    }
    /// When [`TerminalInput::flush`] should run if no more input arrives.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    fn emit(&self, sequence: &str, out: &mut Vec<InputEvent>) {
        if let Some(event) = terminal_key(sequence) {
            for _ in 0..event.repeat.max(1) {
                out.push(InputEvent::Key(event.clone()));
            }
        }
    }
    fn text(&self, text: &str, out: &mut Vec<InputEvent>) {
        out.extend(decode_text(text).into_iter().map(InputEvent::Key));
    }

    pub fn feed(&mut self, chunk: &[u8], now: Instant) -> Vec<InputEvent> {
        self.deadline = None;
        self.bytes.extend_from_slice(chunk);
        // Invalid bytes become U+FFFD; only an incomplete sequence at the end waits for more.
        let mut decoded = String::new();
        loop {
            match std::str::from_utf8(&self.bytes) {
                Ok(text) => {
                    decoded.push_str(text);
                    self.bytes.clear();
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    decoded.push_str(std::str::from_utf8(&self.bytes[..valid]).expect("valid prefix"));
                    match error.error_len() {
                        None => {
                            self.bytes.drain(..valid);
                            break;
                        }
                        Some(length) => {
                            decoded.push('\u{fffd}');
                            self.bytes.drain(..valid + length);
                        }
                    }
                }
            }
        }
        for ch in decoded.chars() {
            match ch {
                '\u{9b}' => self.pending.push_str("\x1b["),
                '\u{9d}' => self.pending.push_str("\x1b]"),
                '\u{90}' => self.pending.push_str("\x1bP"),
                '\u{98}' => self.pending.push_str("\x1bX"),
                '\u{9e}' => self.pending.push_str("\x1b^"),
                '\u{9f}' => self.pending.push_str("\x1b_"),
                '\u{9c}' => self.pending.push_str("\x1b\\"),
                other => self.pending.push(other),
            }
        }
        let mut out = Vec::new();
        while !self.pending.is_empty() {
            if let Some(paste) = self.paste.as_mut() {
                match self.pending.find("\x1b[201~") {
                    None => {
                        let chars: Vec<char> = self.pending.chars().collect();
                        let keep = chars.len().min(5);
                        paste.extend(&chars[..chars.len() - keep]);
                        let trimmed: String = paste.chars().take(65536).collect();
                        *paste = trimmed;
                        self.pending = chars[chars.len() - keep..].iter().collect();
                        break;
                    }
                    Some(end) => {
                        let full: String = format!("{paste}{}", &self.pending[..end]).chars().take(65536).collect();
                        out.push(InputEvent::Paste(full));
                        self.paste = None;
                        self.pending = self.pending[end + 6..].to_string();
                        continue;
                    }
                }
            }
            if self.control {
                let bell = self.pending.find('\x07');
                let st = self.pending.find("\x1b\\");
                let end = match (bell, st) {
                    (Some(a), Some(b)) => Some(if a < b { (a, 1) } else { (b, 2) }),
                    (Some(a), None) => Some((a, 1)),
                    (None, Some(b)) => Some((b, 2)),
                    (None, None) => None,
                };
                match end {
                    None => {
                        self.pending = if self.pending.ends_with('\x1b') { "\x1b".into() } else { String::new() };
                        break;
                    }
                    Some((index, length)) => {
                        self.pending = self.pending[index + length..].to_string();
                        self.control = false;
                        continue;
                    }
                }
            }
            if self.discarded {
                match find_final(&self.pending, 0) {
                    None => {
                        self.pending.clear();
                        break;
                    }
                    Some(end) => {
                        let skip =
                            if self.pending[end..].starts_with('\x1b') { 0 } else { self.pending[end..].chars().next().map(char::len_utf8).unwrap_or(1) };
                        self.pending = self.pending[end + skip..].to_string();
                        self.discarded = false;
                        continue;
                    }
                }
            }
            if self.discarded_bytes > 0 {
                if self.pending.starts_with('\x1b') {
                    self.discarded_bytes = 0;
                } else {
                    let chars: Vec<char> = self.pending.chars().collect();
                    let count = self.discarded_bytes.min(chars.len());
                    self.discarded_bytes -= count;
                    self.pending = chars[count..].iter().collect();
                    continue;
                }
            }
            let Some(start) = self.pending.find('\x1b') else {
                let text = std::mem::take(&mut self.pending);
                self.text(&text, &mut out);
                break;
            };
            if start > 0 {
                let text = self.pending[..start].to_string();
                self.text(&text, &mut out);
                self.pending = self.pending[start..].to_string();
            }
            if ["\x1b", "\x1b[", "\x1bO", "\x1b\x1b"].contains(&self.pending.as_str()) {
                break;
            }
            if self.pending.starts_with("\x1b\x1b[") || self.pending.starts_with("\x1b\x1bO") {
                match find_final(&self.pending, 3) {
                    None => {
                        if self.pending.len() > 1024 {
                            self.pending.clear();
                            self.discarded = true;
                        }
                        break;
                    }
                    Some(end) if self.pending[end..].starts_with('\x1b') => {
                        self.pending = self.pending[end..].to_string();
                        continue;
                    }
                    Some(end) => {
                        let sequence = self.pending[..end + 1].to_string();
                        self.emit(&sequence, &mut out);
                        self.pending = self.pending[end + 1..].to_string();
                        continue;
                    }
                }
            }
            let second = self.pending[1..].chars().next();
            if matches!(second, Some(']' | 'P' | '_' | '^' | 'X')) {
                self.control = true;
                self.pending = self.pending[2..].to_string();
                continue;
            }
            if !matches!(second, Some('[' | 'O')) {
                if second == Some('\x1b') {
                    self.emit("\x1b", &mut out);
                    self.pending = self.pending[1..].to_string();
                    continue;
                }
                let character = second.expect("escape has a following character");
                self.text(&format!("\x1b{character}"), &mut out);
                self.pending = self.pending[1 + character.len_utf8()..].to_string();
                continue;
            }
            if self.pending.starts_with("\x1b[[") {
                match find_final(&self.pending, 3) {
                    None => {
                        if self.pending.len() > 1024 {
                            self.pending.clear();
                            self.discarded = true;
                        }
                        break;
                    }
                    Some(end) => {
                        // Linux console function keys.
                        let skip = if self.pending[end..].starts_with('\x1b') { 0 } else { 1 };
                        self.pending = self.pending[end + skip..].to_string();
                        continue;
                    }
                }
            }
            if self.pending.starts_with("\x1b[M") {
                if self.pending.chars().count() < 6 {
                    break;
                }
                // Legacy X10 mouse reports.
                self.pending = self.pending.chars().skip(6).collect();
                continue;
            }
            let Some(end) = find_final(&self.pending, 2) else {
                if self.pending.len() > 1024 {
                    self.pending.clear();
                    self.discarded = true;
                }
                break;
            };
            if self.pending[end..].starts_with('\x1b') {
                self.pending = self.pending[end..].to_string();
                continue;
            }
            let final_len = self.pending[end..].chars().next().map(char::len_utf8).unwrap_or(1);
            let sequence = self.pending[..end + final_len].to_string();
            self.pending = self.pending[end + final_len..].to_string();
            if sequence == "\x1b[200~" {
                self.paste = Some(String::new());
                continue;
            }
            if sequence == "\x1b[I" || sequence == "\x1b[O" {
                out.push(InputEvent::Focus(sequence == "\x1b[I"));
                continue;
            }
            if !sequence.starts_with("\x1b[<") {
                self.emit(&sequence, &mut out);
                continue;
            }
            if let Some(caps) = sgr_mouse().captures(&sequence) {
                let button: u64 = caps[1].parse().unwrap_or(u64::MAX);
                let (x, y): (i64, i64) = (caps[2].parse::<i64>().unwrap_or(0) - 1, caps[3].parse::<i64>().unwrap_or(0) - 1);
                if &caps[4] == "m" || button > 127 || button & 60 != 0 || x < 0 || y < 0 || x > 100_000 || y > 100_000 {
                    continue;
                }
                let (x, y) = (x as usize, y as usize);
                if button == 2 {
                    out.push(InputEvent::Mouse(MouseEvent { x, y, scroll: 0, double: false, button: Button::Right }));
                } else if button == 0 || button == 64 || button == 65 {
                    let scroll = match button {
                        64 => -1,
                        65 => 1,
                        _ => 0,
                    };
                    out.push(InputEvent::Mouse(MouseEvent { x, y, scroll, double: false, button: Button::Left }));
                }
            }
        }
        if !self.pending.is_empty() && self.paste.is_none() && !self.control {
            let timeout = if self.pending == "\x1b" || self.pending == "\x1b\x1b" { self.escape_timeout } else { self.sequence_timeout };
            self.deadline = Some(now + timeout);
        }
        out
    }

    /// Runs when the deadline passes without more input: a lone Escape becomes a key, an
    /// unfinished report is discarded.
    pub fn flush(&mut self) -> Vec<InputEvent> {
        self.deadline = None;
        let mut out = Vec::new();
        if (self.pending == "\x1b" || self.pending == "\x1b\x1b") && !self.control && self.paste.is_none() {
            for _ in 0..self.pending.len() {
                self.emit("\x1b", &mut out);
            }
        } else if self.pending.starts_with("\x1b[M") {
            self.discarded_bytes = 6usize.saturating_sub(self.pending.chars().count());
        } else if !self.pending.is_empty() && self.paste.is_none() && !self.control {
            self.discarded = true;
        }
        self.pending.clear();
        out
    }

    pub fn dispose(&mut self) {
        *self = TerminalInput::new(self.escape_timeout, self.sequence_timeout);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(events: &[InputEvent]) -> Vec<String> {
        events
            .iter()
            .map(|event| match event {
                InputEvent::Key(key) => format!(
                    "{}{}{}",
                    if key.key.ctrl { "C-" } else { "" },
                    if key.key.meta { "M-" } else { "" },
                    key.key.name.clone().unwrap_or_else(|| key.text.clone().unwrap_or_default())
                ),
                InputEvent::Mouse(mouse) => format!("mouse {} {} {}", mouse.x, mouse.y, mouse.scroll),
                InputEvent::Paste(text) => format!("paste {text}"),
                InputEvent::Focus(on) => format!("focus {on}"),
            })
            .collect()
    }

    #[test]
    fn reports_focus_changes_apart_from_keys() {
        let now = Instant::now();
        let mut input = TerminalInput::new(Duration::from_millis(35), Duration::from_millis(500));
        assert_eq!(names(&input.feed(b"\x1b[Oj\x1b[I", now)), ["focus false", "j", "focus true"]);
    }

    #[test]
    fn decodes_text_reports_mouse_and_paste_across_chunks() {
        let now = Instant::now();
        let mut input = TerminalInput::new(Duration::from_millis(35), Duration::from_millis(500));
        assert_eq!(names(&input.feed(b"jK\r\t\x7f\x10 1", now)), ["j", "k", "return", "tab", "backspace", "C-p", "space", "1"]);
        assert_eq!(names(&input.feed(b"\x1b[", now)), Vec::<String>::new());
        assert_eq!(names(&input.feed(b"B\x1b[1;5C\x1b[Z", now)), ["down", "C-right", "tab"]);
        assert_eq!(names(&input.feed(b"\x1b[<0;6;6M\x1b[<65;1;1M\x1b[<2;3;4M\x1b[<0;6;6m", now)), ["mouse 5 5 0", "mouse 0 0 1", "mouse 2 3 0"]);
        assert_eq!(names(&input.feed(b"\x1b[200~a\rb\x1b[201~", now)), ["paste a\rb"]);
        assert_eq!(names(&input.feed(b"\x1b", now)), Vec::<String>::new());
        assert!(input.deadline().is_some());
        assert_eq!(names(&input.flush()), ["escape"]);
        assert_eq!(names(&input.feed("é".as_bytes()[..1].as_ref(), now)), Vec::<String>::new());
        assert_eq!(names(&input.feed(&"é".as_bytes()[1..], now)), ["é"]);
        assert_eq!(names(&input.feed(b"\x1b]0;title\x07x", now)), ["x"]);
        assert_eq!(names(&input.feed(b"\x1b[27u\x1b[97;5u", now)), ["escape", "C-a"]);
        assert_eq!(names(&input.feed(b"\x1bx", now)), ["M-x"]);
    }
}
