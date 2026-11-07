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

/// Without ANSI escape sequences and control characters.
pub fn plain(text: &str) -> String {
    safe(&ansi().replace_all(text, ""))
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
    fn hides_credentials_and_terminal_control() {
        assert_eq!(redact("https://user:secret@host/x.git"), "https://[redacted]@host/x.git");
        assert_eq!(redact("GET /?token=abc&x=1"), "GET /?token=[redacted]&x=1");
        assert_eq!(redact("Authorization: Bearer abc.def"), "Authorization: Bearer [redacted]");
        assert_eq!(plain("\x1b[31mred\x1b[0m\tline\n"), "redline");
        assert_eq!(redact("a\tb\nc\x07"), "a\tb\nc");
        assert_eq!(clean(&"x".repeat(9000)).len(), 8000);
    }
}
