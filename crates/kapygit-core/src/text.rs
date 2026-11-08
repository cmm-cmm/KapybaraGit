//! Making untrusted text safe to show: ANSI escapes and control characters are removed so Git
//! output, file names or log messages can never move the cursor or change colors.

use regex::Regex;
use std::sync::OnceLock;

fn ansi() -> &'static Regex {
    static ANSI: OnceLock<Regex> = OnceLock::new();
    ANSI.get_or_init(|| Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("ansi pattern"))
}

fn control(ch: char) -> bool {
    let code = ch as u32;
    code <= 0x1f || (0x7f..=0x9f).contains(&code)
}

/// Without control characters (including newlines and tabs).
pub fn safe(text: &str) -> String {
    text.chars().filter(|ch| !control(*ch)).collect()
}

/// Length in bytes of the CSI sequence (`ESC [ params intermediates final`) that starts `text`,
/// or `None`. Same language as the pattern `\x1b\[[0-?]*[ -/]*[@-~]`.
fn csi_length(text: &[u8]) -> Option<usize> {
    if text.len() < 3 || text[0] != 0x1b || text[1] != b'[' {
        return None;
    }
    let mut index = 2;
    while index < text.len() && (0x30..=0x3f).contains(&text[index]) {
        index += 1;
    }
    while index < text.len() && (0x20..=0x2f).contains(&text[index]) {
        index += 1;
    }
    (index < text.len() && (0x40..=0x7e).contains(&text[index])).then_some(index + 1)
}

/// Calls `visit` with every character of `text` that [`plain`] keeps, without allocating.
pub fn visible_chars(text: &str, mut visit: impl FnMut(char)) {
    let bytes = text.as_bytes();
    let mut rest = text;
    let mut offset = 0;
    while let Some(ch) = rest.chars().next() {
        if ch == '\x1b'
            && let Some(length) = csi_length(&bytes[offset..])
        {
            offset += length;
            rest = &text[offset..];
            continue;
        }
        if !control(ch) {
            visit(ch);
        }
        offset += ch.len_utf8();
        rest = &text[offset..];
    }
}

/// Without ANSI escape sequences and control characters.
pub fn plain(text: &str) -> String {
    if !text.bytes().any(|byte| byte < 0x20 || byte == 0x7f || byte == 0xc2) {
        return text.to_string();
    }
    let mut result = String::with_capacity(text.len());
    visible_chars(text, |ch| result.push(ch));
    result
}

/// Removes escape sequences and control characters except newline and tab, and hides
/// credentials: URL user info, token query parameters and Authorization headers.
pub fn redact(message: &str) -> String {
    static PATTERNS: OnceLock<[Regex; 4]> = OnceLock::new();
    let [controls, userinfo, query, authorization] = PATTERNS.get_or_init(|| {
        [
            Regex::new(r"[\x00-\x08\x0b-\x1f\x7f-\u{9f}]").expect("controls"),
            Regex::new(r"(?i)(https?://)[^\s/@]+(?::[^\s/@]*)?@").expect("userinfo"),
            Regex::new(r"(?i)([?&](?:token|access_token|api_key|password|secret)=)[^\s&#]+").expect("query"),
            Regex::new(r"(?i)(authorization\s*[:=]\s*(?:Bearer\s+)?)[^\s,;]+").expect("authorization"),
        ]
    });
    let text = ansi().replace_all(message, "");
    let text = controls.replace_all(&text, "");
    let text = userinfo.replace_all(&text, "${1}[redacted]@");
    let text = query.replace_all(&text, "${1}[redacted]");
    authorization.replace_all(&text, "${1}[redacted]").into_owned()
}

/// What the journal stores: redacted, plain and at most 8,000 characters.
pub fn clean(message: &str) -> String {
    plain(&redact(message)).chars().take(8000).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_matches_the_pattern_based_definition() {
        let reference = |text: &str| safe(&ansi().replace_all(text, ""));
        let pieces = ["a", "é", "漢", "\x1b", "[", "31", ";", "m", "?", " ", "!", "\u{85}", "\u{9b}", "\t", "\n", "~", "@", "\x7f", "0"];
        // Every sequence of up to four pieces, which covers broken and nested escapes.
        let mut cases = vec![String::new()];
        for _ in 0..4 {
            let mut next = Vec::new();
            for case in &cases {
                for piece in pieces {
                    next.push(format!("{case}{piece}"));
                }
            }
            cases.extend(next);
        }
        cases.push("\x1b[1;38;5;81mKapybara\x1b[0m Git \x1b[2K\x1b[?25l".into());
        for case in &cases {
            assert_eq!(plain(case), reference(case), "{case:?}");
        }
    }
    #[test]
    fn hides_credentials_and_terminal_control() {
        assert_eq!(redact("https://user:secret@host/x.git"), "https://[redacted]@host/x.git");
        assert_eq!(redact("GET /?token=abc&x=1"), "GET /?token=[redacted]&x=1");
        assert_eq!(redact("Authorization: Bearer abc.def"), "Authorization: Bearer [redacted]");
        assert_eq!(plain("\x1b[31mred\x1b[0m\tline\n"), "redline");
        assert_eq!(redact("a\tb\nc\x07"), "a\tb\nc");
        assert_eq!(clean(&"x".repeat(9000)).len(), 8000);
    }
}
