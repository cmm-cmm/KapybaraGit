//! Search that ignores case and Vietnamese diacritics: "thu muc" matches "Thư mục".

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Lower case, decomposed, without combining marks, and `đ` as `d`.
pub fn search_text(value: &str) -> String {
    value.to_lowercase().nfd().filter(|ch| !is_combining_mark(*ch)).map(|ch| if ch == 'đ' { 'd' } else { ch }).collect()
}

/// Every whitespace-separated word of `query` occurs in the value; an empty query matches all.
pub struct Matcher {
    words: Vec<String>,
}
impl Matcher {
    pub fn new(query: &str) -> Matcher {
        Matcher { words: search_text(query).split_whitespace().map(str::to_string).collect() }
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
    pub fn matches(&self, value: &str) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let normalized = search_text(value);
        self.words.iter().all(|word| normalized.contains(word.as_str()))
    }
}

pub fn matches_query(value: &str, query: &str) -> bool {
    Matcher::new(query).matches(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_accents_case_and_word_order() {
        assert!(matches_query("Mở thư mục repo", "thu muc"));
        assert!(matches_query("Đổi tên hiển thị", "DOI hien"));
        assert!(matches_query("anything", "   "));
        assert!(!matches_query("Merge tất cả", "merge pull"));
    }
}
