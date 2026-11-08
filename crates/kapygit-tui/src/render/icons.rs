//! The symbols the interface draws, in sets the user can choose (`icons` in the configuration,
//! Settings, or `KAPYGIT_ICONS`):
//!
//! - `unicode` (default): plain Unicode symbols that every terminal font has and that take one
//!   cell. No emoji, whose width differs between terminals.
//! - `nerd`: Nerd Font glyphs (folder, branch, Git icons) for terminals using a patched font.
//! - `ascii`: only ASCII, for consoles without Unicode fonts.
//! - `classic`: the symbols of version 1.x. The golden tests and the test driver use it.
//!
//! Every symbol here must take exactly one cell (`char_width` 1), so switching sets never moves a
//! column. A test checks this for every set.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconSet {
    Unicode,
    Nerd,
    Ascii,
    Classic,
}

impl IconSet {
    pub const ALL: [IconSet; 4] = [IconSet::Unicode, IconSet::Nerd, IconSet::Ascii, IconSet::Classic];
    pub fn name(self) -> &'static str {
        match self {
            IconSet::Unicode => "unicode",
            IconSet::Nerd => "nerd",
            IconSet::Ascii => "ascii",
            IconSet::Classic => "classic",
        }
    }
    pub fn parse(name: &str) -> Option<IconSet> {
        IconSet::ALL.into_iter().find(|set| set.name().eq_ignore_ascii_case(name.trim()))
    }
    pub fn next(self) -> IconSet {
        let index = IconSet::ALL.iter().position(|set| *set == self).unwrap_or(0);
        IconSet::ALL[(index + 1) % IconSet::ALL.len()]
    }
}

/// One set of symbols. Fields named after what they mean, not how they look.
#[derive(Debug)]
pub struct Icons {
    /// False only for `classic`: layouts that make room for icons keep the 1.x widths.
    pub decorated: bool,
    /// Panel corners: top-left, top-right, bottom-left, bottom-right.
    pub corners: [&'static str; 4],
    /// Page tabs and the titles of their main panels.
    pub workspace: &'static str,
    pub branch: &'static str,
    pub logs: &'static str,
    pub workers: &'static str,
    pub settings: &'static str,
    pub overview: &'static str,
    pub activity: &'static str,
    pub commit: &'static str,
    /// Selection boxes, three cells each: picked, not picked, protected (never picked).
    pub checked: &'static str,
    pub unchecked: &'static str,
    pub protected: &'static str,
    /// Repository state in its row.
    pub clean: &'static str,
    pub changes: &'static str,
    pub pending: &'static str,
    pub operation: &'static str,
    pub error: &'static str,
    pub loading: &'static str,
    /// Branch markers.
    pub current: &'static str,
    pub merged: &'static str,
    pub in_sync: &'static str,
    pub local: &'static str,
    pub ahead: &'static str,
    pub behind: &'static str,
    /// Log levels and job states.
    pub success: &'static str,
    pub failure: &'static str,
    pub info: &'static str,
    pub running: &'static str,
    pub queued: &'static str,
    /// Marks what an AI agent did (`kapygit ai`, `kapygit mcp`) in Activity and Logs.
    pub agent: &'static str,
    /// Connection.
    pub online: &'static str,
    pub offline: &'static str,
    /// Settings switches.
    pub on: &'static str,
    pub off: &'static str,
    /// Busy indicator frames.
    pub spinner: &'static [&'static str],
}

pub static UNICODE: Icons = Icons {
    decorated: true,
    corners: ["╭", "╮", "╰", "╯"],
    workspace: "⌂",
    branch: "⎇",
    logs: "≣",
    workers: "⟳",
    settings: "⚙",
    overview: "◈",
    activity: "≋",
    commit: "◆",
    checked: "[✓]",
    unchecked: "[ ]",
    protected: "[⊘]",
    clean: "✓",
    changes: "✎",
    pending: "⇅",
    operation: "⚑",
    error: "✗",
    loading: "◌",
    current: "◉",
    merged: "✓",
    in_sync: "≡",
    local: "◌",
    ahead: "↑",
    behind: "↓",
    success: "✓",
    failure: "✗",
    info: "•",
    running: "▸",
    queued: "◷",
    agent: "✦",
    online: "●",
    offline: "✗",
    on: "◉",
    off: "○",
    spinner: &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
};

pub static NERD: Icons = Icons {
    decorated: true,
    corners: ["╭", "╮", "╰", "╯"],
    workspace: "\u{f07b}",
    branch: "\u{e725}",
    logs: "\u{f15c}",
    workers: "\u{f085}",
    settings: "\u{f013}",
    overview: "\u{f05a}",
    activity: "\u{f0e7}",
    commit: "\u{f417}",
    checked: "[\u{f00c}]",
    unchecked: "[ ]",
    protected: "[\u{f023}]",
    clean: "\u{f00c}",
    changes: "\u{f044}",
    pending: "\u{f0ec}",
    operation: "\u{f071}",
    error: "\u{f00d}",
    loading: "\u{f110}",
    current: "\u{f192}",
    merged: "\u{e727}",
    in_sync: "\u{f0ec}",
    local: "\u{f1c0}",
    ahead: "\u{f062}",
    behind: "\u{f063}",
    success: "\u{f00c}",
    failure: "\u{f00d}",
    info: "\u{f129}",
    running: "\u{f04b}",
    queued: "\u{f017}",
    agent: "\u{f0d0}",
    online: "\u{f1e6}",
    offline: "\u{f127}",
    on: "\u{f205}",
    off: "\u{f204}",
    spinner: &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
};

pub static ASCII: Icons = Icons {
    decorated: true,
    corners: ["+", "+", "+", "+"],
    workspace: "#",
    branch: "Y",
    logs: "=",
    workers: "@",
    settings: "*",
    overview: "i",
    activity: "~",
    commit: "o",
    checked: "[x]",
    unchecked: "[ ]",
    protected: "[-]",
    clean: "+",
    changes: "~",
    pending: "^",
    operation: "!",
    error: "x",
    loading: ".",
    current: "*",
    merged: "=",
    in_sync: "=",
    local: ".",
    ahead: "^",
    behind: "v",
    success: "+",
    failure: "x",
    info: "-",
    running: ">",
    queued: ".",
    agent: "&",
    online: "o",
    offline: "x",
    on: "*",
    off: "o",
    spinner: &["|", "/", "-", "\\"],
};

/// The 1.x look, kept character for character (golden tests, test driver).
pub static CLASSIC: Icons = Icons {
    decorated: false,
    corners: ["┌", "┐", "└", "┘"],
    workspace: "",
    branch: "",
    logs: "",
    workers: "",
    settings: "",
    overview: "",
    activity: "",
    commit: "",
    checked: " ● ",
    unchecked: " ○ ",
    protected: " ○ ",
    clean: "●",
    changes: "●",
    pending: "●",
    operation: "●",
    error: "●",
    loading: "●",
    current: "*",
    merged: "✓",
    in_sync: "",
    local: "",
    ahead: "↑",
    behind: "↓",
    success: "✓",
    failure: "!",
    info: "·",
    running: "",
    queued: "",
    agent: "",
    online: "●",
    offline: "●",
    on: "",
    off: "",
    spinner: &["◐", "◓", "◑", "◒"],
};

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_icon_set(set: IconSet) {
    CURRENT.store(IconSet::ALL.iter().position(|s| *s == set).unwrap_or(0) as u8, Ordering::Relaxed);
}
pub fn icon_set() -> IconSet {
    IconSet::ALL[CURRENT.load(Ordering::Relaxed) as usize % IconSet::ALL.len()]
}
/// The symbols of the current set.
pub fn icons() -> &'static Icons {
    match icon_set() {
        IconSet::Unicode => &UNICODE,
        IconSet::Nerd => &NERD,
        IconSet::Ascii => &ASCII,
        IconSet::Classic => &CLASSIC,
    }
}
/// `"<icon> <text>"`, or just `text` when the set has no icon for it (classic).
pub fn with_icon(icon: &str, text: &str) -> String {
    if icon.is_empty() { text.to_string() } else { format!("{icon} {text}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::screen::char_width;

    fn all(icons: &Icons) -> Vec<&'static str> {
        let mut list = vec![
            icons.workspace,
            icons.branch,
            icons.logs,
            icons.workers,
            icons.settings,
            icons.overview,
            icons.activity,
            icons.commit,
            icons.clean,
            icons.changes,
            icons.pending,
            icons.operation,
            icons.error,
            icons.loading,
            icons.current,
            icons.merged,
            icons.in_sync,
            icons.local,
            icons.ahead,
            icons.behind,
            icons.success,
            icons.failure,
            icons.info,
            icons.running,
            icons.queued,
            icons.agent,
            icons.online,
            icons.offline,
            icons.on,
            icons.off,
        ];
        list.extend(icons.corners);
        list.extend(icons.spinner.iter().copied());
        list
    }

    #[test]
    fn every_symbol_takes_one_cell_and_boxes_three() {
        // Reads the sets directly: other tests in this process depend on the global set.
        for (set, icons) in [(IconSet::Unicode, &UNICODE), (IconSet::Nerd, &NERD), (IconSet::Ascii, &ASCII), (IconSet::Classic, &CLASSIC)] {
            for symbol in all(icons) {
                assert!(symbol.chars().count() <= 1, "{set:?}: {symbol:?} is one character or none");
                assert!(symbol.chars().all(|ch| char_width(ch) == 1), "{set:?}: {symbol:?} takes one cell");
                // Characters that terminals may draw two cells wide are not allowed: emoji, and the
                // trigram and digram symbols Unicode 16 made wide.
                assert!(symbol.chars().all(|ch| !matches!(ch as u32, 0x231a | 0x231b | 0x23e9..=0x23f3 | 0x2614 | 0x2615 | 0x2630..=0x2637 | 0x268a..=0x268f | 0x26a1 | 0x2705 | 0x274c | 0x2b50)));
            }
            for boxed in [icons.checked, icons.unchecked, icons.protected] {
                assert_eq!(boxed.chars().map(char_width).sum::<usize>(), 3, "{set:?}: {boxed:?}");
            }
            if set == IconSet::Ascii {
                assert!(all(icons).iter().chain([icons.checked, icons.unchecked, icons.protected].iter()).all(|s| s.is_ascii()));
            }
        }
        assert_eq!(IconSet::parse("NERD"), Some(IconSet::Nerd));
        assert_eq!(IconSet::Classic.next(), IconSet::Unicode);
        assert_eq!(with_icon("", "LOGS"), "LOGS");
        assert_eq!(with_icon("≣", "LOGS"), "≣ LOGS");
    }
}
