//! Display language. The Vietnamese source text is the message key; `i18n/en.json` maps it to
//! English. The same catalog is used by the TypeScript version, so both show identical text.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Vi,
    En,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Vi, Language::En];
    pub fn code(self) -> &'static str {
        match self {
            Language::Vi => "vi",
            Language::En => "en",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Language::Vi => "Tiếng Việt",
            Language::En => "English",
        }
    }
    /// `vi`, `en`, or a locale such as `en_US.UTF-8`.
    pub fn parse(value: &str) -> Option<Language> {
        let code: String = value.trim().to_lowercase().chars().take(2).collect();
        match code.as_str() {
            "vi" => Some(Language::Vi),
            "en" => Some(Language::En),
            _ => None,
        }
    }
    pub fn next(self) -> Language {
        match self {
            Language::Vi => Language::En,
            Language::En => Language::Vi,
        }
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);
static ENGLISH: OnceLock<HashMap<String, String>> = OnceLock::new();

fn english() -> &'static HashMap<String, String> {
    ENGLISH.get_or_init(|| serde_json::from_str(include_str!("../../../i18n/en.json")).expect("i18n/en.json is valid JSON"))
}

pub fn language() -> Language {
    if ACTIVE.load(Ordering::Relaxed) == 1 { Language::En } else { Language::Vi }
}
pub fn set_language(next: Language) {
    ACTIVE.store(if next == Language::En { 1 } else { 0 }, Ordering::Relaxed);
}

/// `--lang` beats `KAPYGIT_LANG`; the saved setting applies when neither is given.
pub fn startup_language(args: &[String], env: Option<&str>) -> Option<Language> {
    let flag = args.iter().position(|arg| arg == "--lang").and_then(|index| args.get(index + 1));
    flag.and_then(|value| Language::parse(value)).or_else(|| env.and_then(Language::parse))
}

/// The translation of `key` (Vietnamese) in `target`; untranslated keys fall back to Vietnamese.
pub fn translate(key: &str, target: Language) -> &str {
    match target {
        Language::Vi => key,
        Language::En => english().get(key).map(String::as_str).unwrap_or(key),
    }
}

/// Fills `{0}`, `{1}`… in `template`; placeholders without a value stay as written.
pub fn fill(template: &str, values: &[String]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        match tail.find('}') {
            Some(end) if !tail[..end].is_empty() && tail[..end].bytes().all(|b| b.is_ascii_digit()) => {
                let index: usize = tail[..end].parse().unwrap_or(usize::MAX);
                match values.get(index) {
                    Some(value) => out.push_str(value),
                    None => out.push_str(&rest[start..start + end + 2]),
                }
                rest = &tail[end + 1..];
            }
            _ => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `t!(key, values…)`: translate the Vietnamese key, then fill its `{0}`, `{1}`… placeholders.
#[macro_export]
macro_rules! t {
    ($key:expr) => { $crate::i18n::translate($key, $crate::i18n::language()).to_string() };
    ($key:expr, $($value:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::translate($key, $crate::i18n::language()), &[$(format!("{}", $value)),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_fills_and_falls_back() {
        assert_eq!(translate("Tất cả branch", Language::En), "All branches");
        assert_eq!(translate("chưa dịch", Language::En), "chưa dịch");
        assert_eq!(fill("{1} → {0} {2} {x}", &["a".into(), "b".into()]), "b → a {2} {x}");
        assert_eq!(Language::parse("en_US.UTF-8"), Some(Language::En));
        assert_eq!(Language::parse("fr"), None);
        let args = vec!["--lang".to_string(), "en".to_string()];
        assert_eq!(startup_language(&args, Some("vi")), Some(Language::En));
        assert_eq!(startup_language(&[], Some("vi")), Some(Language::Vi));
    }

    /// Every `t!("…")` literal in the Rust crates has an English entry (Vietnamese text only).
    #[test]
    fn every_rust_message_has_an_english_translation() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("crates dir");
        let vietnamese = "àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ";
        let mut missing = Vec::new();
        let mut stack = vec![crates.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("read crates") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().map(|ext| ext != "rs").unwrap_or(true) {
                    continue;
                }
                let source = std::fs::read_to_string(&path).expect("source");
                let mut rest = source.as_str();
                while let Some(start) = rest.find("t!(\"") {
                    let tail = &rest[start + 4..];
                    let mut key = String::new();
                    let mut chars = tail.chars();
                    while let Some(ch) = chars.next() {
                        match ch {
                            '"' => break,
                            '\\' => match chars.next() {
                                Some('n') => key.push('\n'),
                                Some('t') => key.push('\t'),
                                Some(other) => key.push(other),
                                None => break,
                            },
                            other => key.push(other),
                        }
                    }
                    rest = &tail[key.len().min(tail.len())..];
                    let lower = key.to_lowercase();
                    if lower.chars().any(|ch| vietnamese.contains(ch)) && !english().contains_key(&key) {
                        missing.push(format!("{}: {key}", path.display()));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "missing translations:\n{}", missing.join("\n"));
    }

    #[test]
    fn every_translation_keeps_its_placeholders() {
        let placeholders = |text: &str| {
            let mut found: Vec<String> = Vec::new();
            let mut rest = text;
            while let Some(start) = rest.find('{') {
                let tail = &rest[start + 1..];
                match tail.find('}') {
                    Some(end) if tail[..end].bytes().all(|b| b.is_ascii_digit()) && end > 0 => {
                        found.push(tail[..end].to_string());
                        rest = &tail[end + 1..];
                    }
                    _ => rest = tail,
                }
            }
            found.sort();
            found
        };
        for (key, value) in english() {
            assert_eq!(placeholders(key), placeholders(value), "{key}");
        }
    }
}
