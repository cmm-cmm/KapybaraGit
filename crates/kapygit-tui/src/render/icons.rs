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
    /// Box lines: horizontal, vertical, left-tee, right-tee.
    pub borders: [&'static str; 4],
    /// Page tabs and the titles of their main panels.
    pub workspace: &'static str,
    pub branch: &'static str,
    pub logs: &'static str,
    pub workers: &'static str,
    pub settings: &'static str,
    /// The Stash tab.
    pub stash: &'static str,
    /// The Tag tab.
    pub tag: &'static str,
    pub overview: &'static str,
    pub activity: &'static str,
    pub commit: &'static str,
    /// Selection boxes, three cells each: picked, not picked, protected (never picked). The mark
    /// inside differs from `clean`, which stands right next to it in a repository row.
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
    borders: ["─", "│", "├", "┤"],
    workspace: "⌂",
    branch: "⎇",
    logs: "≣",
    // ◐ (work in progress): in Cascadia Mono/Code and CaskaydiaCove; no circle arrow (⟳ ↻ ↺) is.
    workers: "◐",
    // ☼: in Cascadia Mono/Code and CaskaydiaCove, like ⌂ and ≣, so it shares their font. Not ⚙
    // (Emoji property: drawn from an emoji font) nor ⎈ (missing from Cascadia: a fallback font).
    settings: "☼",
    // ▣ (a box in a box): in Cascadia like ◈ and ◉; no emoji presentation.
    stash: "▣",
    // ◇ (a label shape): in Cascadia, centred, no emoji presentation.
    tag: "◇",
    overview: "◈",
    activity: "≋",
    commit: "◆",
    checked: "[■]",
    unchecked: "[ ]",
    // Not ⊘: Cascadia has no glyph for it, so a fallback font draws it wider than the cell and
    // below the brackets' centre. The minus is in Cascadia and centred like ■.
    protected: "[−]",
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
    borders: ["─", "│", "├", "┤"],
    workspace: "\u{f07b}",
    branch: "\u{e725}",
    logs: "\u{f15c}",
    workers: "\u{f085}",
    settings: "\u{f013}",
    stash: "\u{f187}",
    tag: "\u{f02b}",
    overview: "\u{f05a}",
    activity: "\u{f0e7}",
    commit: "\u{f417}",
    checked: "[\u{f0c8}]",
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
    borders: ["-", "|", "+", "+"],
    workspace: "#",
    branch: "Y",
    logs: "=",
    workers: "@",
    settings: "*",
    stash: "=",
    tag: "#",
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
    borders: ["─", "│", "├", "┤"],
    workspace: "",
    branch: "",
    logs: "",
    workers: "",
    settings: "",
    stash: "",
    tag: "",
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

impl Icons {
    /// True only for `ascii`: layouts avoid Unicode box drawing and symbols outside ASCII.
    pub fn is_ascii(&self) -> bool {
        self.borders[0] == "-"
    }
}

/// What a menu entry does, drawn as a one-cell symbol in front of it (command menu, repo menu,
/// pickers). Each set has its own symbol; `classic` has none, so 1.x menus stay as they were.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    Go,
    Back,
    Add,
    Remove,
    Edit,
    Info,
    Pull,
    Push,
    Fetch,
    Merge,
    Rebase,
    Checkout,
    Commit,
    Stash,
    Tag,
    Branch,
    Stage,
    Unstage,
    Undo,
    Ignore,
    Search,
    Filter,
    Diff,
    History,
    Copy,
    Toggle,
    Lines,
    Settings,
    Keys,
    Identity,
    Logs,
    Workers,
    Repo,
    Warning,
    Help,
    Quit,
    Next,
    Previous,
    Select,
    Reload,
    Export,
    Import,
    Terminal,
    Mark,
    Apply,
    Bisect,
    Open,
    Remote,
    Stop,
    Skip,
    Connection,
}

impl Glyph {
    pub const ALL: [Glyph; 51] = [
        Glyph::Go,
        Glyph::Back,
        Glyph::Add,
        Glyph::Remove,
        Glyph::Edit,
        Glyph::Info,
        Glyph::Pull,
        Glyph::Push,
        Glyph::Fetch,
        Glyph::Merge,
        Glyph::Rebase,
        Glyph::Checkout,
        Glyph::Commit,
        Glyph::Stash,
        Glyph::Tag,
        Glyph::Branch,
        Glyph::Stage,
        Glyph::Unstage,
        Glyph::Undo,
        Glyph::Ignore,
        Glyph::Search,
        Glyph::Filter,
        Glyph::Diff,
        Glyph::History,
        Glyph::Copy,
        Glyph::Toggle,
        Glyph::Lines,
        Glyph::Settings,
        Glyph::Keys,
        Glyph::Identity,
        Glyph::Logs,
        Glyph::Workers,
        Glyph::Repo,
        Glyph::Warning,
        Glyph::Help,
        Glyph::Quit,
        Glyph::Next,
        Glyph::Previous,
        Glyph::Select,
        Glyph::Reload,
        Glyph::Export,
        Glyph::Import,
        Glyph::Terminal,
        Glyph::Mark,
        Glyph::Apply,
        Glyph::Bisect,
        Glyph::Open,
        Glyph::Remote,
        Glyph::Stop,
        Glyph::Skip,
        Glyph::Connection,
    ];

    /// The symbol of this glyph in `set`. Every symbol takes one cell; `ascii` stays ASCII.
    pub fn symbol_in(self, set: IconSet) -> &'static str {
        // The page symbols come from the set itself, so a menu entry that opens a page shows the
        // same symbol as its tab.
        let icons = set_icons(set);
        match set {
            IconSet::Classic => "",
            IconSet::Unicode => match self {
                Glyph::Go => "→",
                Glyph::Back => "←",
                Glyph::Add | Glyph::Stage => "+",
                Glyph::Remove => "⨯",
                Glyph::Edit => "✎",
                Glyph::Info => "◈",
                Glyph::Pull => "⇣",
                Glyph::Push => "⇡",
                Glyph::Fetch => "⇅",
                Glyph::Merge => "⋎",
                Glyph::Rebase => "↱",
                Glyph::Checkout => "◉",
                Glyph::Unstage => "−",
                Glyph::Undo => "↶",
                Glyph::Ignore => "∅",
                Glyph::Search => "⌕",
                Glyph::Filter => "≡",
                Glyph::Diff => "±",
                Glyph::History => "◷",
                Glyph::Copy => "❐",
                Glyph::Toggle => "◑",
                Glyph::Lines => "▤",
                Glyph::Keys => "⌘",
                Glyph::Identity => "◎",
                Glyph::Warning => "⚑",
                Glyph::Help => "?",
                Glyph::Quit => "⎋",
                Glyph::Next | Glyph::Skip => "▸",
                Glyph::Previous => "◂",
                Glyph::Select | Glyph::Stop => "■",
                Glyph::Reload => "↻",
                Glyph::Export => "⇥",
                Glyph::Import => "⇤",
                Glyph::Terminal => "›",
                Glyph::Mark => "◊",
                Glyph::Apply => "⏎",
                Glyph::Bisect => "½",
                Glyph::Open => "↳",
                Glyph::Remote | Glyph::Connection => "●",
                page => page_symbol(icons, page),
            },
            IconSet::Nerd => match self {
                Glyph::Go => "\u{f061}",
                Glyph::Back => "\u{f060}",
                Glyph::Add => "\u{f067}",
                Glyph::Remove => "\u{f1f8}",
                Glyph::Edit => "\u{f044}",
                Glyph::Info => "\u{f05a}",
                Glyph::Pull => "\u{f019}",
                Glyph::Push => "\u{f093}",
                Glyph::Fetch => "\u{f0ed}",
                Glyph::Merge => "\u{e727}",
                Glyph::Rebase => "\u{f126}",
                Glyph::Checkout => "\u{f192}",
                Glyph::Stage => "\u{f055}",
                Glyph::Unstage => "\u{f056}",
                Glyph::Undo => "\u{f0e2}",
                Glyph::Ignore => "\u{f05e}",
                Glyph::Search => "\u{f002}",
                Glyph::Filter => "\u{f0b0}",
                Glyph::Diff => "\u{e728}",
                Glyph::History => "\u{f1da}",
                Glyph::Copy => "\u{f0c5}",
                Glyph::Toggle => "\u{f042}",
                Glyph::Lines => "\u{f0c9}",
                Glyph::Keys => "\u{f11c}",
                Glyph::Identity => "\u{f007}",
                Glyph::Warning => "\u{f071}",
                Glyph::Help => "\u{f128}",
                Glyph::Quit => "\u{f011}",
                Glyph::Next => "\u{f054}",
                Glyph::Previous => "\u{f053}",
                Glyph::Select => "\u{f046}",
                Glyph::Reload => "\u{f021}",
                Glyph::Export => "\u{f08e}",
                Glyph::Import => "\u{f115}",
                Glyph::Terminal => "\u{f120}",
                Glyph::Mark => "\u{f08d}",
                Glyph::Apply => "\u{f04b}",
                Glyph::Bisect => "\u{f0e7}",
                Glyph::Open => "\u{f08e}",
                Glyph::Remote => "\u{f0c2}",
                Glyph::Stop => "\u{f04d}",
                Glyph::Skip => "\u{f051}",
                Glyph::Connection => "\u{f1e6}",
                page => page_symbol(icons, page),
            },
            IconSet::Ascii => match self {
                Glyph::Go | Glyph::Next | Glyph::Skip | Glyph::Open | Glyph::Export => ">",
                Glyph::Back | Glyph::Previous | Glyph::Import => "<",
                Glyph::Add | Glyph::Stage => "+",
                Glyph::Remove | Glyph::Select => "x",
                Glyph::Edit => "~",
                Glyph::Info => "i",
                Glyph::Pull => "v",
                Glyph::Push => "^",
                Glyph::Fetch => "%",
                Glyph::Merge => "&",
                Glyph::Rebase | Glyph::Search => "/",
                Glyph::Checkout => "*",
                Glyph::Unstage => "-",
                Glyph::Undo => "(",
                Glyph::Ignore => "0",
                Glyph::Filter => ":",
                Glyph::Diff => "d",
                Glyph::History => "h",
                Glyph::Copy => "c",
                Glyph::Toggle => "|",
                Glyph::Lines => "_",
                Glyph::Keys => "k",
                Glyph::Identity => "@",
                Glyph::Warning | Glyph::Stop => "!",
                Glyph::Help => "?",
                Glyph::Quit => "q",
                Glyph::Reload => "r",
                Glyph::Terminal => "$",
                Glyph::Mark => "'",
                Glyph::Apply => ")",
                Glyph::Bisect => "b",
                Glyph::Remote | Glyph::Connection => ".",
                page => page_symbol(icons, page),
            },
        }
    }

    /// The symbol in the current set ("" for `classic`).
    pub fn symbol(self) -> &'static str {
        self.symbol_in(icon_set())
    }
}

/// Glyphs that are also page tabs use the tab's own symbol.
fn page_symbol(icons: &'static Icons, glyph: Glyph) -> &'static str {
    match glyph {
        Glyph::Commit => icons.commit,
        Glyph::Stash => icons.stash,
        Glyph::Tag => icons.tag,
        Glyph::Branch => icons.branch,
        Glyph::Settings => icons.settings,
        Glyph::Logs => icons.logs,
        Glyph::Workers => icons.workers,
        Glyph::Repo => icons.workspace,
        _ => icons.info,
    }
}

fn set_icons(set: IconSet) -> &'static Icons {
    match set {
        IconSet::Unicode => &UNICODE,
        IconSet::Nerd => &NERD,
        IconSet::Ascii => &ASCII,
        IconSet::Classic => &CLASSIC,
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_icon_set(set: IconSet) {
    CURRENT.store(IconSet::ALL.iter().position(|s| *s == set).unwrap_or(0) as u8, Ordering::Relaxed);
}
pub fn icon_set() -> IconSet {
    IconSet::ALL[CURRENT.load(Ordering::Relaxed) as usize % IconSet::ALL.len()]
}
/// The symbols of the current set.
pub fn icons() -> &'static Icons {
    set_icons(icon_set())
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
            icons.stash,
            icons.tag,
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
        list.extend(icons.borders);
        list.extend(icons.spinner.iter().copied());
        list
    }

    /// Characters with the Unicode Emoji property (text presentation by default) in the blocks
    /// icon sets draw from: arrows, technical, geometric shapes, symbols and dingbats.
    fn emoji_capable(ch: char) -> bool {
        matches!(
            ch as u32,
            0x203c | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x2199 | 0x21a9 | 0x21aa | 0x231a | 0x231b | 0x2328 | 0x23cf | 0x23e9..=0x23f3
                | 0x23f8..=0x23fa | 0x24c2 | 0x25aa | 0x25ab | 0x25b6 | 0x25c0 | 0x25fb..=0x25fe | 0x2600..=0x2604 | 0x260e | 0x2611
                | 0x2614 | 0x2615 | 0x2618 | 0x261d | 0x2620 | 0x2622 | 0x2623 | 0x2626 | 0x262a | 0x262e | 0x262f | 0x2638..=0x263a
                | 0x2640 | 0x2642 | 0x2648..=0x2653 | 0x265f | 0x2660 | 0x2663 | 0x2665 | 0x2666 | 0x2668 | 0x267b | 0x267e | 0x267f
                | 0x2692..=0x2697 | 0x2699 | 0x269b | 0x269c | 0x26a0 | 0x26a1 | 0x26a7 | 0x26aa | 0x26ab | 0x26b0 | 0x26b1 | 0x26bd
                | 0x26be | 0x26c4 | 0x26c5 | 0x26c8 | 0x26ce | 0x26cf | 0x26d1 | 0x26d3 | 0x26d4 | 0x26e9 | 0x26ea | 0x26f0..=0x26f5
                | 0x26f7..=0x26fa | 0x26fd | 0x2702 | 0x2705 | 0x2708..=0x270d | 0x270f | 0x2712 | 0x2714 | 0x2716 | 0x271d | 0x2721
                | 0x2728 | 0x2733 | 0x2734 | 0x2744 | 0x2747 | 0x274c | 0x274e | 0x2753..=0x2755 | 0x2757 | 0x2763 | 0x2764
                | 0x2795..=0x2797 | 0x27a1 | 0x27b0 | 0x27bf | 0x2934 | 0x2935 | 0x2b05..=0x2b07 | 0x2b1b | 0x2b1c | 0x2b50 | 0x2b55
        )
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
                // Nor characters with the Emoji property: many terminals take them from an emoji
                // font, so they look unlike the rest of the set (⚙ did in Windows Terminal).
                assert!(!symbol.chars().any(emoji_capable), "{set:?}: {symbol:?} has the Emoji property");
            }
            for boxed in [icons.checked, icons.unchecked, icons.protected] {
                assert_eq!(boxed.chars().map(char_width).sum::<usize>(), 3, "{set:?}: {boxed:?}");
            }
            // `[✓] ✓ api` read as the same sign twice: the box keeps a mark of its own.
            if icons.decorated {
                assert!(!icons.checked.contains(icons.clean) && !icons.checked.contains(icons.success), "{set:?}: {:?}", icons.checked);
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

    #[test]
    fn every_menu_glyph_takes_one_cell_in_every_set() {
        for set in IconSet::ALL {
            for glyph in Glyph::ALL {
                let symbol = glyph.symbol_in(set);
                if set == IconSet::Classic {
                    assert_eq!(symbol, "", "{glyph:?}");
                    continue;
                }
                assert_eq!(symbol.chars().count(), 1, "{set:?} {glyph:?}: {symbol:?}");
                assert!(symbol.chars().all(|ch| char_width(ch) == 1), "{set:?} {glyph:?}: {symbol:?} takes one cell");
                assert!(!symbol.chars().any(emoji_capable), "{set:?} {glyph:?}: {symbol:?} has the Emoji property");
                if set == IconSet::Ascii {
                    assert!(symbol.is_ascii(), "{glyph:?}: {symbol:?}");
                }
            }
        }
    }
}
