//! How work in progress looks, the same wherever it shows: the status line, an open dialog, a
//! repository row, a panel whose data has not arrived. One spinner, one bar that only moves
//! forward, one place for the key that stops it.

use crate::render::icons::icons;
use crate::render::screen::{align, color as c, fit, width};
use kapygit_core::t;
use kapygit_core::text::safe;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static FRAME: AtomicUsize = AtomicUsize::new(0);
static PATIENCE_MS: AtomicU64 = AtomicU64::new(150);

/// Moves every spinner on screen to the same step.
pub fn set_frame(frame: u64) {
    FRAME.store(frame as usize, Ordering::Relaxed);
}
/// How long work runs before it shows (the test driver uses 0 to see every step).
pub fn set_patience(patience: Duration) {
    PATIENCE_MS.store(patience.as_millis() as u64, Ordering::Relaxed);
}
pub fn patience() -> Duration {
    Duration::from_millis(PATIENCE_MS.load(Ordering::Relaxed))
}

pub fn spinner() -> &'static str {
    let frames = icons().spinner;
    frames[FRAME.load(Ordering::Relaxed) % frames.len()]
}

/// Work that started at some moment. It shows only once it has run for [`patience`]: most Git
/// reads end sooner, and an indicator that comes and goes at once is a flicker, not news.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loading(Instant);

impl Loading {
    pub fn start() -> Loading {
        Loading(Instant::now())
    }
    pub fn shows(&self) -> bool {
        self.0.elapsed() >= patience()
    }
    pub fn seconds(&self) -> u64 {
        self.0.elapsed().as_secs()
    }
}

/// The row a panel shows in place of its data: blank at first, then the spinner and `what`.
pub fn placeholder(loading: Loading, what: &str) -> String {
    if loading.shows() { format!("{} {}", c::cyan(spinner()), c::muted(&safe(what))) } else { String::new() }
}

/// Whether the running work can stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stop {
    /// Not now: a step that must not be cut short is under way.
    #[default]
    No,
    /// Esc stops it.
    Offered,
    /// It was asked to stop and ends at the next safe point.
    Asked,
}

/// One operation in progress.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub label: String,
    /// Repositories finished, those among them that failed, and all of them; `total` 0 or 1
    /// draws no bar.
    pub done: usize,
    pub failed: usize,
    pub total: usize,
    /// What is running right now, as `api, web`.
    pub detail: String,
    pub seconds: u64,
    pub stop: Stop,
    /// Said after everything else: a key that had to wait, a quit that is pending.
    pub note: String,
}

/// The bar: filled up to the finished share, never moving back.
pub fn bar(done: usize, total: usize, cells: usize) -> String {
    let filled = (done.min(total) * cells).checked_div(total).unwrap_or(0);
    let (full, empty) = if icons().is_ascii() { ("#", "-") } else { ("━", "─") };
    format!("{}{}", c::cyan(&full.repeat(filled)), c::edge(&empty.repeat(cells - filled)))
}

/// The status-line form in `size` cells: what runs, how far it is, on what, for how long, and on
/// the right how to stop it. Short of room it gives up the running repositories first, then the
/// bar; the label, the count and the way to stop always stay.
pub fn line(progress: &Progress, size: usize) -> String {
    let right = match progress.stop {
        Stop::Offered => stop_hint(),
        Stop::Asked => c::yellow(&t!("đang dừng, chờ bước hiện tại")),
        Stop::No => String::new(),
    };
    let head = format!("{} {}", c::cyan(spinner()), c::bold(&safe(&progress.label)));
    let count = if progress.total > 1 {
        let failed = if progress.failed > 0 { format!(" {}", c::red(&t!("{0} lỗi", progress.failed))) } else { String::new() };
        format!("  {}{failed}", c::cyan(&format!("{}/{}", progress.done, progress.total)))
    } else {
        String::new()
    };
    let time = if progress.seconds >= 2 { format!("  {}", c::dim(&format!("{}s", progress.seconds))) } else { String::new() };
    let note = if progress.note.is_empty() { String::new() } else { format!("  {}", c::yellow(&safe(&progress.note))) };
    let meter = if progress.total > 1 { format!("  {}", bar(progress.done, progress.total, 16)) } else { String::new() };
    let detail = if progress.detail.is_empty() { String::new() } else { format!("  {}", c::muted(&safe(&progress.detail))) };
    let room = size.saturating_sub(if right.is_empty() { 0 } else { width(&right) + 2 });
    let forms = [
        format!("{head}{meter}{count}{time}{detail}{note}"),
        format!("{head}{meter}{count}{time}{note}"),
        format!("{head}{count}{time}{note}"),
        format!("{head}{count}{note}"),
    ];
    let left = forms.iter().find(|text| width(text) <= room).unwrap_or(&forms[3]);
    align(&fit(left, room.min(width(left))), &right, size)
}

/// The key that stops the running work, as the status line and dialogs show it.
pub fn stop_hint() -> String {
    crate::views::common::hint_keys(&[("Esc", t!("dừng"))])
}

#[cfg(test)]
mod tests {
    use super::*;
    use kapygit_core::text::plain;

    fn sample() -> Progress {
        Progress { label: "Fetch".into(), done: 2, total: 4, detail: "web, docs".into(), seconds: 3, stop: Stop::Offered, ..Progress::default() }
    }

    #[test]
    fn the_line_fills_its_width_and_drops_the_least_useful_parts_first() {
        for size in [24, 30, 44, 60, 78, 118] {
            assert_eq!(width(&line(&sample(), size)), size, "size {size}");
        }
        let wide = plain(&line(&sample(), 118));
        assert!(wide.contains("2/4") && wide.contains("web, docs") && wide.contains("3s") && wide.trim_end().ends_with("dừng"), "{wide}");
        let narrow = plain(&line(&sample(), 30));
        assert!(narrow.contains("Fetch") && narrow.contains("2/4") && narrow.contains("Esc") && !narrow.contains("docs"), "{narrow}");
    }

    #[test]
    fn the_bar_only_grows_and_ends_full() {
        let filled = |done| plain(&bar(done, 7, 16)).chars().filter(|ch| *ch == '━' || *ch == '#').count();
        let steps: Vec<usize> = (0..=7).map(filled).collect();
        assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]), "{steps:?}");
        assert_eq!((steps[0], steps[7]), (0, 16));
        assert_eq!(width(&bar(0, 0, 16)), 16);
    }

    #[test]
    fn one_repository_needs_no_bar() {
        let text = plain(&line(&Progress { label: "Fetch api".into(), total: 1, ..Progress::default() }, 80));
        assert_eq!(text.trim_end().chars().skip(2).collect::<String>(), "Fetch api");
    }
}
