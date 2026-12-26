//! Shared page chrome and list rows, ported from `src/views.ts`.

use crate::mouse::{Areas, Hit};
use crate::render::icons::with_icon;
use crate::render::screen::{align, color as c, fit, format_time, join_columns, keycap, panel, surface, width};
use kapygit_core::actions::{Context, action_buttons, context_actions};
use kapygit_core::git::{Branch, RepoStatus, is_protected_branch};
use kapygit_core::jobs::{Job, JobStatus, WorkerState, WorkerStatus};
use kapygit_core::journal::{Level, LogEntry};
use kapygit_core::t;
use kapygit_core::text::safe;
use kapygit_core::time::{now_millis, parse_iso};
use std::sync::OnceLock;

static VERSION: OnceLock<String> = OnceLock::new();
/// The version shown in the header (`kapygit --version`).
pub fn set_app_version(version: &str) {
    let _ = VERSION.set(version.to_string());
}
pub fn app_version() -> &'static str {
    VERSION.get().map(String::as_str).unwrap_or(env!("CARGO_PKG_VERSION"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Workspace,
    Stash,
    Tags,
    Logs,
    Graph,
    Settings,
}
impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Page::Workspace => "workspace",
            Page::Stash => "stash",
            Page::Tags => "tags",
            Page::Logs => "logs",
            Page::Graph => "graph",
            Page::Settings => "settings",
        }
    }
}

/// "vừa xong", "5p trước"… for an ISO time, or "chưa chạy".
pub fn ago(value: Option<&str>) -> String {
    // Git writes times with an offset (`2026-11-09T11:49:43+07:00`); the app's own end in `Z`.
    let parse = |text: &str| parse_iso(text).or_else(|| chrono::DateTime::parse_from_rfc3339(text).ok().map(|time| time.timestamp_millis()));
    let Some(millis) = value.and_then(parse) else { return t!("chưa chạy") };
    let seconds = ((now_millis() - millis) / 1000).max(0);
    if seconds < 60 {
        t!("vừa xong")
    } else if seconds < 3600 {
        t!("{0}p trước", seconds / 60)
    } else if seconds < 86400 {
        t!("{0}g trước", seconds / 3600)
    } else {
        t!("{0} ngày trước", seconds / 86400)
    }
}

/// A button: key and label.
pub type Button = (String, String);
/// Key hints for a panel's bottom row: each key bold in cyan, then what it does, muted.
pub fn hint_keys(keys: &[(&str, String)]) -> String {
    keys.iter().map(|(key, label)| format!("{} {}", c::bold(&c::cyan(key)), c::muted(label))).collect::<Vec<_>>().join("   ")
}

/// A panel's bottom row: what the panel shows on the left, the keys for it on the right, so the
/// keys never read as part of the status text.
pub fn status_and_keys(status: &str, keys: &[(&str, String)], inner: usize) -> String {
    align(status, &hint_keys(keys), inner)
}

pub fn button(key: &str, label: &str) -> Button {
    (key.to_string(), label.to_string())
}

/// Keycaps in one row, spaced to fill `size` when given; each registers a click for its key.
pub fn buttons(items: &[Button], mouse: Option<&mut dyn Areas>, size: Option<usize>) -> String {
    let parts: Vec<String> = items.iter().map(|(key, label)| keycap(key, label)).collect();
    let gaps = parts.len().saturating_sub(1);
    let content: usize = parts.iter().map(|text| width(text)).sum();
    let gap = match size {
        Some(size) if gaps > 0 => ((size as isize - content as isize) / gaps as isize).clamp(2, 4) as usize,
        _ => 2,
    };
    let spare = size.unwrap_or(0).saturating_sub(content + gap * gaps);
    let padding = spare / 2;
    let mut x = padding;
    let mut out = " ".repeat(padding);
    let mut mouse = mouse;
    for (index, text) in parts.iter().enumerate() {
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(x, 0, width(text), 1, Some(Hit::Key(items[index].0.clone())), None);
        }
        out.push_str(text);
        if index + 1 < parts.len() {
            x += width(text) + gap;
            out.push_str(&" ".repeat(gap));
        }
    }
    out.push_str(&" ".repeat(spare - padding));
    out
}

/// Keeps the footer to `max_rows` lines: drops the last (least important) actions until it fits.
/// `?`, `q`, `Ctrl+P` and `Esc` always stay; when something was dropped, `?` says that every key
/// is listed there (the dropped actions stay reachable through Help and `Ctrl+P`).
pub fn trim_footer(mut items: Vec<Button>, size: usize, max_rows: usize) -> Vec<Button> {
    if size == 0 {
        return items;
    }
    let essential = |key: &str| matches!(key, "?" | "q" | "Ctrl+P" | "Esc");
    let mut caps = keycaps(&items, size);
    let mut trimmed = false;
    while row_count(&caps, size, gap_for(&caps, size)) > max_rows {
        let Some(index) = items.iter().rposition(|(key, _)| !essential(key)) else { break };
        items.remove(index);
        caps.remove(index);
        if !trimmed {
            trimmed = true;
            for (index, (key, label)) in items.iter_mut().enumerate() {
                if key == "?" {
                    *label = t!("tất cả phím");
                    caps[index] = Keycap::new(key, label, size);
                }
            }
        }
    }
    items
}

/// Keycaps flowing left to right, wrapping to new rows within `size`. With an icon set, three
/// blank cells part one action from the next when that costs no extra row; two otherwise and in
/// classic. Each keycap is drawn and measured once, then laid out.
pub fn flow_buttons(items: &[Button], size: usize, mouse: Option<&mut dyn Areas>) -> Vec<String> {
    if size == 0 || items.is_empty() {
        return Vec::new();
    }
    let caps = keycaps(items, size);
    let gap = gap_for(&caps, size);
    let mut rows = vec![String::new()];
    let (mut x, mut y) = (0usize, 0usize);
    let mut mouse = mouse;
    for cap in &caps {
        if x > 0 && x + gap + cap.width > size {
            rows.push(String::new());
            y += 1;
            x = 0;
        }
        if x > 0 {
            rows[y].push_str(&" ".repeat(gap));
            x += gap;
        }
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(x, y, cap.width, 1, Some(Hit::Key(cap.key.clone())), None);
        }
        rows[y].push_str(&cap.text);
        x += cap.width;
    }
    rows
}

/// A footer keycap drawn and cut to the footer width, with its width.
struct Keycap {
    key: String,
    text: String,
    width: usize,
}

impl Keycap {
    fn new(key: &str, label: &str, size: usize) -> Keycap {
        let raw = keycap(key, label);
        let text = fit(&raw, size.min(width(&raw)));
        let width = width(&text);
        Keycap { key: key.to_string(), text, width }
    }
}

fn keycaps(items: &[Button], size: usize) -> Vec<Keycap> {
    items.iter().map(|(key, label)| Keycap::new(key, label, size)).collect()
}

/// Three cells between actions when the icon set is decorated and it costs no extra row.
fn gap_for(caps: &[Keycap], size: usize) -> usize {
    if crate::render::icons::icons().decorated && row_count(caps, size, 3) <= row_count(caps, size, 2) { 3 } else { 2 }
}

/// How many rows `caps` take within `size` with `gap` cells between them (as `flow_buttons`).
fn row_count(caps: &[Keycap], size: usize, gap: usize) -> usize {
    if caps.is_empty() {
        return 0;
    }
    let (mut rows, mut x) = (1, 0usize);
    for cap in caps {
        if x > 0 && x + gap + cap.width > size {
            rows += 1;
            x = 0;
        }
        if x > 0 {
            x += gap;
        }
        x += cap.width;
    }
    rows
}

/// Footer keys: the screen's own actions, then back/workspace actions, then the global keys.
pub fn footer_actions(in_modal: bool, graph: bool, focus: Option<usize>) -> Vec<Button> {
    let mut items: Vec<Button> = Vec::new();
    if graph {
        match focus {
            None => items.extend(
                context_actions(Context::Graph, "")
                    .into_iter()
                    .filter(|action| ["branch.create", "branch.delete", "tag.create", "tag.delete", "tag.push", "tag.info"].contains(&action.id))
                    .map(|action| button(action.key, action.label())),
            ),
            Some(focus) => items.extend(action_buttons(Context::Graph, focus).into_iter().map(|(key, label)| (key.to_string(), label))),
        }
    }
    if in_modal {
        items.push(button("Esc", &t!("quay lại")));
    } else {
        items.extend(action_buttons(Context::Workspace, 0).into_iter().map(|(key, label)| (key.to_string(), label)));
    }
    for (key, label) in [("Ctrl+P", t!("lệnh")), ("Tab", t!("cột")), ("Space", t!("chọn")), ("?", "help".to_string()), ("q", t!("thoát"))] {
        items.push(button(key, &label));
    }
    items
}

pub fn selection_indicator(checked: bool) -> String {
    selection_box(crate::render::icons::icons(), checked)
}

/// The selection box of `icons`. Icon sets draw it on the row's own background: a filled mark
/// in green when picked, a dim empty box otherwise. `classic` keeps the 1.x tinted cell.
pub fn selection_box(icons: &crate::render::icons::Icons, checked: bool) -> String {
    let mark = if checked { c::bold(&c::green(icons.checked)) } else { c::muted(icons.unchecked) };
    if icons.decorated { mark } else { surface(&mark, if checked { 22 } else { 238 }) }
}

/// The box of a protected branch, which can never be picked.
fn protected_box(icons: &crate::render::icons::Icons) -> String {
    let mark = c::yellow(icons.protected);
    if icons.decorated { mark } else { surface(&mark, 238) }
}

/// `2 staged · 1 chưa stage · 1 mới` for a dirty tree with icons; `classic` (and a status read
/// without the breakdown) keeps `N thay đổi`.
pub fn changes_text(snapshot: &RepoStatus) -> String {
    let counts = snapshot.changes;
    if !crate::render::icons::icons().decorated || counts.is_empty() {
        return t!("{0} thay đổi", snapshot.dirty);
    }
    let mut parts = Vec::new();
    if counts.conflicts > 0 {
        parts.push(t!("{0} xung đột", counts.conflicts));
    }
    if counts.staged > 0 {
        parts.push(t!("{0} staged", counts.staged));
    }
    if counts.unstaged > 0 {
        parts.push(t!("{0} chưa stage", counts.unstaged));
    }
    if counts.untracked > 0 {
        parts.push(t!("{0} mới", counts.untracked));
    }
    parts.join(" · ")
}

/// A repository's Git operation in progress in words, with its conflicts: `đang merge · 2 xung
/// đột`. The `classic` set keeps Git's marker name (`MERGE_HEAD`), as 1.x showed it.
/// `short` leaves out the merged branch, for a repository row.
pub fn operation_text(s: &RepoStatus, short: bool) -> String {
    if !crate::render::icons::icons().decorated {
        return s.operation.clone();
    }
    let doing = match s.operation.as_str() {
        "MERGE_HEAD" => match &s.merging {
            Some(source) if !short => t!("đang merge {0}", source),
            _ => t!("đang merge"),
        },
        "rebase-merge" | "rebase-apply" => t!("đang rebase"),
        "CHERRY_PICK_HEAD" => t!("đang cherry-pick"),
        "REVERT_HEAD" => t!("đang revert"),
        "BISECT_LOG" => t!("đang bisect"),
        other => other.to_string(),
    };
    if s.changes.conflicts > 0 && short {
        t!("{0} · {1} xung đột", doing, s.changes.conflicts)
    } else if s.changes.conflicts > 0 {
        t!("{0} · {1} file xung đột", doing, s.changes.conflicts)
    } else if s.operation == "MERGE_HEAD" {
        t!("{0} · chờ hoàn tất", doing)
    } else {
        doing
    }
}

/// The symbol for a repository's state, matching the color [`repository_state`] picks.
pub fn repository_icon(snapshot: Option<&RepoStatus>, error: bool, cached: bool) -> &'static str {
    let icons = crate::render::icons::icons();
    let pending = snapshot.map(|s| s.branches.iter().any(|b| b.ahead > 0 || b.behind > 0)).unwrap_or(false);
    match snapshot {
        _ if error => icons.error,
        _ if cached => icons.loading,
        None => icons.loading,
        Some(s) if !s.operation.is_empty() => icons.operation,
        Some(s) if s.dirty > 0 => icons.changes,
        Some(_) if pending => icons.pending,
        Some(_) => icons.clean,
    }
}

/// The dot color and change count of a repository row.
pub fn repository_state(snapshot: Option<&RepoStatus>, error: bool, cached: bool) -> (c::Paint, String) {
    let pending = snapshot.map(|s| s.dirty > 0 || s.branches.iter().any(|b| b.ahead > 0 || b.behind > 0)).unwrap_or(false);
    let tint: c::Paint = if error {
        c::red
    } else if cached {
        c::muted
    } else {
        match snapshot {
            Some(s) if !s.operation.is_empty() => c::red,
            None => c::muted,
            Some(_) if pending => c::yellow,
            Some(_) => c::green,
        }
    };
    (tint, snapshot.map(|s| s.dirty.to_string()).unwrap_or_else(|| "—".into()))
}

/// Connection label and its color, as shown under a repo.
pub struct ConnectionLabel {
    pub text: String,
    pub color: c::Paint,
}

#[allow(clippy::too_many_arguments)]
pub fn repository_rows(
    name: &str,
    checked: bool,
    cursor: bool,
    active: bool,
    snapshot: Option<&RepoStatus>,
    error: bool,
    connection: &ConnectionLabel,
    size: usize,
    expanded: bool,
    cached: bool,
) -> Vec<String> {
    let (tint, count) = repository_state(snapshot, error, cached);
    // With icons the row's ✎ already says "changes": the number stays, a clean tree's 0 goes.
    let count = match snapshot {
        Some(s) if crate::render::icons::icons().decorated && s.dirty == 0 => String::new(),
        _ => count,
    };
    let prefix = format!("{} {} {} ", if cursor { "›" } else { " " }, selection_indicator(checked), tint(repository_icon(snapshot, error, cached)));
    let detail = if error {
        t!("không đọc được repo")
    } else {
        match snapshot {
            Some(s) if !s.operation.is_empty() => operation_text(s, true),
            None => t!("đang đọc trạng thái"),
            Some(s) if s.dirty > 0 => changes_text(s),
            Some(s) => s.branch.clone(),
        }
    };
    let right = if expanded {
        tint(&count)
    } else {
        // One line: the detail moves next to the count; the connection shows only when it is a problem.
        let quiet = ["online".to_string(), "local".to_string(), t!("đang kiểm tra"), t!("chưa kiểm tra")].contains(&connection.text);
        let link = if quiet { String::new() } else { format!("{} ", (connection.color)(&connection.text)) };
        let full = format!("{link}{}  {}", c::muted(&safe(&detail)), tint(&count));
        // The name matters most: drop the detail, then the connection, when they would clip it.
        let room = size.saturating_sub(width(&prefix)).saturating_sub(width(&safe(name)) + 2);
        if width(&full) <= room {
            full
        } else if width(&link) + width(&count) <= room {
            format!("{link}{}", tint(&count))
        } else {
            tint(&count)
        }
    };
    let line = format!("{prefix}{}", align(&safe(name), &right, size.saturating_sub(width(&prefix))));
    let mut result = vec![if active { surface(&line, 24) } else { line }];
    if expanded && crate::render::icons::icons().decorated && snapshot.is_none() && !error {
        // Nothing is known yet: one thing to say, not a connection next to a cut-off sentence.
        let doing = format!("{} {}", c::cyan(crate::views::progress::spinner()), c::muted(&detail));
        result.push(fit(&format!("      {doing}"), size));
    } else if expanded {
        // A merge or rebase waiting on the user stands out from the quiet branch name.
        let busy = crate::render::icons::icons().decorated && snapshot.is_some_and(|s| !s.operation.is_empty());
        let detail = if busy { c::red(&safe(&detail)) } else { c::muted(&safe(&detail)) };
        result.push(fit(&format!("      {} {} {}", (connection.color)(&connection.text), c::dim("·"), detail), size));
    }
    result
}

pub fn branch_label(name: &str, branch: &Branch, dirty: u32, protected_branch: bool, tint: c::Paint, different: bool) -> String {
    branch_label_parts(name, (branch.ahead, branch.behind, branch.current), dirty, protected_branch, tint, different)
}

/// [`branch_label`] from `(ahead, behind, current)`, for branch types other than [`Branch`].
pub fn branch_label_parts(name: &str, state: (u32, u32, bool), dirty: u32, protected_branch: bool, tint: c::Paint, different: bool) -> String {
    let (ahead, behind, current) = state;
    let changed = different || ahead > 0 || behind > 0 || (current && dirty > 0);
    let paint: c::Paint = if protected_branch {
        c::yellow
    } else if changed {
        c::red
    } else {
        tint
    };
    let text = paint(&safe(name));
    if changed { c::bold(&text) } else { text }
}
pub fn plain_tint(text: &str) -> String {
    text.to_string()
}

pub fn branch_row(branch: &Branch, checked: bool, cursor: bool, active: bool, size: usize, protected: &[String], dirty: u32) -> String {
    let protected_branch = is_protected_branch(&branch.name, protected);
    let icons = crate::render::icons::icons();
    let indicator = if protected_branch { protected_box(icons) } else { selection_indicator(checked) };
    let prefix = format!("{} {indicator} {} ", if cursor { "›" } else { " " }, if branch.current { c::cyan(icons.current) } else { " ".into() });
    let status = if branch.upstream.is_empty() {
        c::dim(&with_icon(icons.local, "local"))
    } else if branch.ahead == 0 && branch.behind == 0 && !icons.in_sync.is_empty() {
        // In step with its upstream: one quiet mark instead of "↑0 ↓0".
        c::dim(icons.in_sync)
    } else if !icons.in_sync.is_empty() {
        [(branch.ahead, icons.ahead, c::green as c::Paint), (branch.behind, icons.behind, c::yellow as c::Paint)]
            .into_iter()
            .filter(|(count, _, _)| *count > 0)
            .map(|(count, icon, paint)| paint(&format!("{icon}{count}")))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        format!("{} {}", c::green(&format!("{}{}", icons.ahead, branch.ahead)), c::yellow(&format!("{}{}", icons.behind, branch.behind)))
    };
    // A branch the merge target already contains is dimmed: merging it would change nothing.
    let (label, status) = if branch.merged && !protected_branch {
        (c::dim(&safe(&branch.name)), format!("{}  {status}", c::dim(&with_icon(icons.merged, &t!("đã có trong đích")))))
    } else {
        (branch_label(&branch.name, branch, dirty, protected_branch, plain_tint, false), status)
    };
    let row = format!("{prefix}{}", align(&label, &status, size.saturating_sub(width(&prefix))));
    if active { surface(&row, 24) } else { row }
}

#[derive(Clone, Debug, Default)]
pub struct HeaderState {
    pub page: Option<Page>,
    pub repos: usize,
    pub clean: usize,
    pub online: usize,
    pub checked: usize,
    pub target: String,
    pub workers: usize,
    pub active: usize,
    pub queued: usize,
    pub crumbs: Vec<String>,
    /// Minutes since an AI agent (`kapygit ai`, `kapygit mcp`) last worked here, when recent.
    pub agent_minutes: Option<u64>,
    /// A newer version of Kapybara Git, next to the running one: `↑ 2.6.0`.
    pub update: Option<String>,
}

/// "4 repo · 4 online · 4 chọn · 0 chạy/0 chờ" for the compact header.
fn compact_stats(state: &HeaderState) -> String {
    compact_stats_within(state, usize::MAX)
}

/// [`compact_stats`] in at most `room` cells: the job counts go first while nothing runs, then
/// the number of picked repos (while jobs run, the other way round). Repos and online always stay.
fn compact_stats_within(state: &HeaderState, room: usize) -> String {
    let dot = c::dim(" · ");
    let running = state.active > 0 || state.queued > 0;
    let busy: c::Paint = if running { c::yellow } else { c::muted };
    let checked = c::muted(&t!("{0} chọn", state.checked));
    let decorated = crate::render::icons::icons().decorated;
    // Icon sets say it in words, and only while something runs.
    let jobs = if !decorated {
        busy(&t!("{0} chạy/{1} chờ", state.active, state.queued))
    } else if state.queued > 0 {
        c::cyan(&format!("{} {}", crate::views::progress::spinner(), t!("{0} việc, {1} chờ", state.active, state.queued)))
    } else {
        c::cyan(&format!("{} {}", crate::views::progress::spinner(), t!("{0} việc", state.active)))
    };
    let base = [c::cyan(&format!("{} repo", state.repos)), c::green(&format!("{} online", state.online))];
    let kept = if running { &jobs } else { &checked };
    let full = if decorated && !running { vec![&base[0], &base[1], &checked] } else { vec![&base[0], &base[1], &checked, &jobs] };
    let candidates: [Vec<&String>; 3] = [full, vec![&base[0], &base[1], kept], vec![&base[0], &base[1]]];
    let join = |parts: &Vec<&String>| parts.iter().map(|part| part.as_str()).collect::<Vec<_>>().join(&dot);
    candidates.iter().map(join).find(|text| width(text) <= room).unwrap_or_else(|| join(&candidates[2]))
}

pub fn header(size: usize, compact: bool, state: &HeaderState, mouse: Option<&mut dyn Areas>) -> Vec<String> {
    let name = c::bold(&format!("{}{}{}{} {}", c::cyan("Ka"), c::blue("py"), c::violet("ba"), c::red("ra"), c::yellow("Git")));
    // Breadcrumb: where you are (page › repo › item), the same shape on every screen.
    let crumbs = if state.crumbs.is_empty() {
        c::muted("GIT WORKSPACE")
    } else {
        state
            .crumbs
            .iter()
            .enumerate()
            .map(|(index, crumb)| if index + 1 == state.crumbs.len() { c::bold(&safe(crumb)) } else { c::muted(&safe(crumb)) })
            .collect::<Vec<_>>()
            .join(&c::dim(" › "))
    };
    let icons = crate::render::icons::icons();
    let mut mouse = mouse;
    let version = c::dim(&format!("v{}", app_version()));
    let version = match &state.update {
        Some(update) => {
            if let Some(mouse) = mouse.as_deref_mut() {
                let x = 1 + width(&name) + 1;
                mouse.add_area(x, 0, width(&version) + 1 + width(update), 1, Some(Hit::Target { name: "app.update", index: 0 }), None);
            }
            format!("{version} {}", c::yellow(&safe(update)))
        }
        None => version,
    };
    let brand = format!(" {name} {version}  {}  {crumbs}", c::dim("/"));
    // An agent at work shows next to the target, so its changes are never a surprise.
    let agent = match state.agent_minutes {
        Some(minutes) if !icons.agent.is_empty() => {
            let when = if minutes == 0 { t!("vừa xong") } else { t!("{0} phút trước", minutes) };
            format!("{}  ", c::violet(&format!("{} AI · {when}", icons.agent)))
        }
        _ => String::new(),
    };
    let target = if icons.decorated {
        format!("{} {} ", c::muted(&t!("merge vào")), c::bold(&c::violet(&safe(&state.target))))
    } else {
        format!("{}  {} {}", c::violet(&format!("↳ {}", safe(&state.target))), c::green("●"), c::muted("LOCAL"))
    };
    let line = align(&brand, &format!("{agent}{target}"), size);
    let tabs = [
        (Page::Workspace, "1", with_icon(icons.workspace, "Workspace")),
        (Page::Graph, "2", with_icon(icons.branch, "Branch")),
        (Page::Stash, "3", with_icon(icons.stash, "Stash")),
        (Page::Tags, "4", with_icon(icons.tag, "Tag")),
        (Page::Logs, "5", with_icon(icons.logs, "Logs")),
        (Page::Settings, "6", with_icon(icons.settings, "Settings")),
    ];
    // Tab names come before the optional counts: inactive tabs shrink to key + icon only when the
    // full row would not leave room for the counts that always stay (repos and online).
    let full_width: usize = tabs.iter().map(|(_, key, text)| width(&format!(" {key} {text} "))).sum::<usize>() + 2 * (tabs.len() - 1);
    let stats_width = if compact { width(&compact_stats_within(state, 0)) } else { 0 };
    let short = icons.decorated && compact && full_width + 2 + stats_width > size;
    let mut tab_x = 0;
    let nav = tabs
        .iter()
        .map(|(page, key, text)| {
            let active = state.page == Some(*page);
            let shown = if short && !active { text.split(' ').next().unwrap_or(text).to_string() } else { text.clone() };
            let label = format!(" {key} {shown} ");
            if let Some(mouse) = mouse.as_deref_mut() {
                mouse.add_area(tab_x, 1, width(&label), 1, Some(Hit::Key(key.to_string())), None);
            }
            tab_x += width(&label) + 2;
            if active { surface(&c::bold(&label), 24) } else { format!(" {} {} ", c::dim(key), c::muted(&shown)) }
        })
        .collect::<Vec<_>>()
        .join("  ");
    if compact {
        // Stats share the tab row when it fits, so compact pages spend two rows on chrome instead of four.
        // Decorated sets drop the least useful counts before giving the stats a row of their own.
        // Six tabs leave less room: every set drops the least useful counts before giving the stats
        // a row of their own.
        let stats = compact_stats_within(state, size.saturating_sub(width(&nav) + 2));
        return if width(&nav) + 2 + width(&stats) <= size {
            vec![line, format!("{nav}{}{stats}", " ".repeat(size - width(&nav) - width(&stats)))]
        } else {
            // A row of their own has room for every count.
            vec![line, nav, compact_stats(state)]
        };
    }
    let widths: Vec<usize> = (0..4).map(|i| (size.saturating_sub(3)) / 4 + usize::from(i < (size.saturating_sub(3)) % 4)).collect();
    let pad2 = |n: usize| format!("{n:02}");
    let titles = if icons.decorated {
        ["WORKSPACE".to_string(), t!("KẾT NỐI REMOTE"), t!("ĐÍCH MERGE"), "WORKER".to_string()]
    } else {
        ["WORKSPACE", "GIT CONNECTION", "MERGE TARGET", "SESSION WORKERS"].map(str::to_string)
    };
    let (repos, online, target) = if icons.decorated {
        (format!("{} repo", state.repos), format!("{}/{} online", state.online, state.repos), safe(&state.target))
    } else {
        (format!("{} repositories", pad2(state.repos)), format!("{} / {} online", pad2(state.online), pad2(state.repos)), format!("↳ {}", safe(&state.target)))
    };
    let cards = vec![
        panel(&titles[0], &[c::bold(&c::cyan(&repos)), c::muted(&t!("{0} đã chọn · {1} sạch", state.checked, state.clean))], widths[0], 5, false),
        panel(&titles[1], &[c::bold(&c::green(&online)), c::muted(&t!("c repo · C tất cả"))], widths[1], 5, false),
        panel(&titles[2], &[c::bold(&c::violet(&target)), c::muted(&t!("m từng repo · B tất cả"))], widths[2], 5, false),
        panel(
            &titles[3],
            &[c::bold(&c::blue(&t!("{0} worker hoạt động", state.workers))), c::muted(&t!("{0} đang chạy · {1} chờ", state.active, state.queued))],
            widths[3],
            5,
            false,
        ),
    ];
    let mut out = vec![line, nav];
    out.extend(join_columns(&cards, " "));
    out.push(String::new());
    out
}

pub fn activity(entries: &[LogEntry], size: usize, height: usize, label: &dyn Fn(&str) -> String, error: &str) -> Vec<String> {
    // Successful connection checks arrive one per repo (40 lines after a start with 40 repos);
    // a run of them shows as one summary line. Failures keep their own line.
    enum Item<'a> {
        Entry(&'a LogEntry),
        Online { last: &'a LogEntry, count: usize },
    }
    // Only "remote answered" lines fold; "local repo, no remote" and failures stay visible.
    let quiet = |entry: &LogEntry| entry.action == "connection" && entry.level == Level::Success && entry.message.contains(": online (");
    // Newest first, stopping once the panel is full (the journal keeps up to 2000 entries).
    let wanted = height.saturating_sub(3);
    let mut items: Vec<Item> = Vec::new();
    for entry in entries.iter().rev() {
        let full = items.len() > wanted;
        match items.last_mut() {
            Some(Item::Online { count, .. }) if quiet(entry) => *count += 1,
            _ if full => break,
            _ if quiet(entry) => items.push(Item::Online { last: entry, count: 1 }),
            _ => items.push(Item::Entry(entry)),
        }
    }
    items.reverse();
    let row = |entry: &LogEntry, repo: String, message: String| {
        let time = parse_iso(&entry.timestamp).map(format_time).unwrap_or_default();
        let icons = crate::render::icons::icons();
        let (severity, icon): (c::Paint, &str) = match entry.level {
            Level::Error => (c::red, icons.failure),
            Level::Success => (c::green, icons.success),
            Level::Info => (c::blue, icons.info),
        };
        // What an AI agent did carries its mark, so it stands apart from your own actions.
        let width = 16.min(size / 5);
        let source = if entry.from_agent() && !icons.agent.is_empty() {
            c::violet(&fit(&format!("{} {repo}", icons.agent), width))
        } else {
            c::muted(&fit(&repo, width))
        };
        format!("{}  {} {} {}", c::dim(&time), severity(icon), source, safe(&message))
    };
    let start = items.len().saturating_sub(height.saturating_sub(3));
    let mut rows: Vec<String> = items[start..]
        .iter()
        .map(|item| match item {
            Item::Entry(entry) => row(entry, entry.repo.as_deref().map(label).unwrap_or_else(|| "system".into()), entry.message.clone()),
            Item::Online { last, count: 1 } => row(last, last.repo.as_deref().map(label).unwrap_or_else(|| "system".into()), last.message.clone()),
            Item::Online { last, count } => row(last, t!("kết nối"), t!("{0} repo đã kiểm tra: remote online", count)),
        })
        .collect();
    if rows.is_empty() {
        rows.push(c::muted(&t!("Chưa có tác vụ. Nhấn a để thêm repo đầu tiên.")));
    }
    let title = match (error.is_empty(), crate::render::icons::icons().decorated) {
        (true, true) => t!("HOẠT ĐỘNG GẦN ĐÂY"),
        (true, false) => "ACTIVITY".to_string(),
        (false, true) => t!("HOẠT ĐỘNG GẦN ĐÂY · LỖI GHI LOG"),
        (false, false) => t!("ACTIVITY · LỖI GHI LOG"),
    };
    panel(&with_icon(crate::render::icons::icons().activity, &title), &rows, size, height, false)
}

/// `Number.prototype.toFixed`: halves round away from zero (Rust's `{:.1}` rounds to even).
pub fn to_fixed(value: f64, digits: i32) -> String {
    let scale = 10f64.powi(digits);
    format!("{:.*}", digits as usize, (value * scale).round() / scale)
}

fn status_name(status: JobStatus) -> &'static str {
    match status {
        JobStatus::Queued => "QUEUED",
        JobStatus::Running => "RUNNING",
        JobStatus::Success => "SUCCESS",
        JobStatus::Failed => "FAILED",
    }
}
fn worker_name(status: WorkerState) -> &'static str {
    match status {
        WorkerState::Starting => "STARTING",
        WorkerState::Idle => "IDLE",
        WorkerState::Busy => "BUSY",
        WorkerState::Stopped => "STOPPED",
        WorkerState::Failed => "FAILED",
    }
}

#[allow(clippy::too_many_arguments)]
pub fn worker_view(
    workers: &[WorkerStatus],
    jobs: &[Job],
    size: usize,
    height: usize,
    offset: usize,
    label: &dyn Fn(&str) -> String,
    mouse: Option<&mut dyn Areas>,
    cursor: usize,
    now: i64,
) -> Vec<String> {
    let summary_height = if height >= 15 && !workers.is_empty() { 6 } else { 0 };
    let mut out: Vec<String> = Vec::new();
    if summary_height > 0 {
        out.extend(worker_cards(workers, jobs, size, now));
    }
    worker_jobs(out, jobs, size, height, summary_height, offset, label, mouse, cursor, now)
}

/// One card per worker side by side, six rows: state, heartbeat and finished tasks, current job.
pub fn worker_cards(workers: &[WorkerStatus], jobs: &[Job], size: usize, now: i64) -> Vec<String> {
    let summary_height = 6;
    let mut out: Vec<String> = Vec::new();
    if !workers.is_empty() {
        let available = size.saturating_sub(workers.len() - 1);
        let age = |w: &WorkerStatus| if w.heartbeat > 0 { format!("{}s", (now - w.heartbeat).max(0) / 1000) } else { "—".into() };
        let beats: Vec<(String, u64)> = workers.iter().filter(|w| !w.retiring).map(|w| (age(w), w.completed)).collect();
        let form = heartbeat_form(&beats, (available / workers.len()).saturating_sub(4));
        let cards: Vec<Vec<String>> = workers
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let length = available / workers.len() + usize::from(i < available % workers.len());
                let tint: c::Paint = match w.status {
                    WorkerState::Failed => c::red,
                    WorkerState::Busy => c::yellow,
                    _ => c::green,
                };
                if crate::render::icons::icons().decorated {
                    let doing = w.job.as_ref().and_then(|id| jobs.iter().find(|job| &job.id == id));
                    let (tint, state): (c::Paint, String) = match w.status {
                        WorkerState::Busy => (c::cyan, format!("{} {}", crate::views::progress::spinner(), t!("đang chạy"))),
                        WorkerState::Idle => (c::green, with_icon(crate::render::icons::icons().online, &t!("rảnh"))),
                        WorkerState::Starting => (c::muted, t!("đang khởi động")),
                        WorkerState::Stopped => (c::muted, t!("đã dừng")),
                        WorkerState::Failed => (c::red, with_icon(crate::render::icons::icons().failure, &t!("lỗi"))),
                    };
                    let what = match doing {
                        Some(job) => job_name(job.kind),
                        None if w.retiring => t!("Dừng sau việc này"),
                        None => t!("Chờ việc mới"),
                    };
                    let lines = [tint(&c::bold(&state)), what, c::muted(&t!("{0} việc đã xong", w.completed))];
                    return panel(&t!("WORKER {0}", w.number), &lines, length, summary_height, w.status == WorkerState::Busy);
                }
                panel(
                    &format!("WORKER {} · T{}", w.number, w.thread_id),
                    &[
                        tint(&c::bold(&format!(
                            "{} {}",
                            if w.status == WorkerState::Busy && !crate::render::icons::icons().running.is_empty() {
                                crate::render::icons::icons().running
                            } else {
                                crate::render::icons::icons().online
                            },
                            worker_name(w.status)
                        ))),
                        c::muted(&if w.retiring { t!("Đang dừng sau job") } else { heartbeat_line(&age(w), w.completed, form) }),
                        c::muted(&match &w.job {
                            Some(job) => format!("Job {}", job.chars().take(8).collect::<String>()),
                            None => t!("Sẵn sàng nhận tác vụ"),
                        }),
                    ],
                    length,
                    summary_height,
                    w.status == WorkerState::Busy,
                )
            })
            .collect();
        out.extend(join_columns(&cards, " "));
    }
    out
}

/// What a job does, in words, for the worker cards and the job table of the icon sets.
pub fn job_name(kind: &str) -> String {
    match kind {
        "check" => t!("Kiểm tra kết nối"),
        "status" | "mergeState" => t!("Đọc trạng thái"),
        "fetch" => "Fetch".into(),
        "sync" => t!("Đồng bộ"),
        "pullAll" => "Pull all".into(),
        "prepare" => t!("Đồng bộ, xem trước merge"),
        "merge" => "Merge".into(),
        "abort" => t!("Hủy merge"),
        "graph" => t!("Đọc Git graph"),
        "commit" | "diff" | "compare" | "compareDiff" | "inspectDiff" | "hunks" => t!("Đọc thay đổi"),
        "inspect" | "commitContext" | "workingPaths" | "recentSubjects" | "worktreeInfo" | "headSha" | "customRead" | "clean" => t!("Đọc dữ liệu Git"),
        "tagChanges" | "tagRemotes" | "tagRemoteStatus" => t!("Đọc tag"),
        "tagCreate" | "tagDelete" | "tagDeleteRemote" | "tagPush" => t!("Cập nhật tag"),
        "branchCreate" | "branchRename" | "branchDelete" => t!("Cập nhật branch"),
        "branchTransferPlan" | "commitPushPlan" | "operationPlan" => t!("Chuẩn bị thao tác"),
        "branchTransferApply" | "commitPushApply" => "Pull / push".into(),
        "operationApply" => t!("Thực hiện thao tác"),
        "identity" | "configSet" | "configInherit" => t!("Danh tính Git"),
        other => other.to_string(),
    }
}

/// The heartbeat line of a worker card: the long form, then shorter ones (`form` 0 to 2).
fn heartbeat_line(age: &str, completed: u64, form: usize) -> String {
    match form {
        0 => t!("heartbeat {0} · {1} hoàn tất", age, completed),
        1 => t!("heartbeat {0} · {1} xong", age, completed),
        _ => t!("{0} · {1} xong", age, completed),
    }
}

/// The longest heartbeat form that fits every card (`lines` are age and finished count, `room`
/// the narrowest card's inside), so the counts are never cut off and the cards read alike.
fn heartbeat_form(lines: &[(String, u64)], room: usize) -> usize {
    (0..2).find(|&form| lines.iter().all(|(age, completed)| width(&heartbeat_line(age, *completed, form)) <= room)).unwrap_or(2)
}

/// The job table alone, `height` rows, newest first and nothing selected (the Settings page).
pub fn job_table(jobs: &[Job], size: usize, height: usize, label: &dyn Fn(&str) -> String, now: i64) -> Vec<String> {
    worker_jobs(Vec::new(), jobs, size, height, 0, 0, label, None, usize::MAX, now)
}

/// The job table under the cards (`summary_height` rows already used).
#[allow(clippy::too_many_arguments)]
fn worker_jobs(
    mut out: Vec<String>,
    jobs: &[Job],
    size: usize,
    height: usize,
    summary_height: usize,
    offset: usize,
    label: &dyn Fn(&str) -> String,
    mouse: Option<&mut dyn Areas>,
    cursor: usize,
    now: i64,
) -> Vec<String> {
    let list: Vec<&Job> = jobs.iter().rev().collect();
    let table_height = height - summary_height;
    let count = table_height.saturating_sub(4).max(1);
    let mut mouse = mouse;
    let mut rows: Vec<String> = list
        .iter()
        .enumerate()
        .skip(offset)
        .take(count)
        .map(|(index, job)| {
            let row = index - offset;
            if let Some(mouse) = mouse.as_deref_mut() {
                mouse.add_area(2, summary_height + 3 + row, size.saturating_sub(4), 1, Some(Hit::Row { list: "workers", index }), None);
            }
            let tint: c::Paint = match job.status {
                JobStatus::Failed => c::red,
                JobStatus::Success => c::green,
                JobStatus::Running => c::yellow,
                JobStatus::Queued => c::muted,
            };
            let seconds = (job.ended_at.unwrap_or(now) - job.started_at.unwrap_or(job.created_at)) as f64 / 1000.0;
            let roots = job.roots.iter().map(|root| label(root)).collect::<Vec<_>>().join(", ");
            let worker = job.worker.map(|n| format!("W{n}")).unwrap_or_else(|| "—".into());
            let icons = crate::render::icons::icons();
            let icon = match job.status {
                JobStatus::Failed => icons.failure,
                JobStatus::Success => icons.success,
                JobStatus::Running => icons.running,
                JobStatus::Queued => icons.queued,
            };
            let status_text = match job.status {
                JobStatus::Failed => t!("lỗi"),
                JobStatus::Success => t!("xong"),
                JobStatus::Running => t!("đang chạy"),
                JobStatus::Queued => t!("đang chờ"),
            };
            let status = if !icons.decorated { fit(status_name(job.status), 8) } else { fit(&format!("{icon} {status_text}"), 11) };
            let kind = if icons.decorated { fit(&job_name(job.kind), 25) } else { fit(job.kind, 9) };
            // Work that waits for a remote runs beside the workers, on threads of its own.
            let worker = if job.worker.is_some_and(|n| n > kapygit_core::jobs::pool::NETWORK_THREADS) { t!("mạng") } else { worker };
            let text = format!(
                "{} {} {} {} {}  {}",
                if index == cursor { "›" } else { " " },
                tint(&status),
                c::blue(&kind),
                fit(&roots, 10.max(size / 5)),
                c::dim(&format!("{worker} {}s", to_fixed(seconds, 1))),
                safe(&job.message)
            );
            if index == cursor { c::selected(&fit(&text, size.saturating_sub(4))) } else { text }
        })
        .collect();
    if rows.is_empty() {
        rows.push(String::new());
        rows.push(c::muted(&t!("  Hàng đợi trống. m để merge một repo, B để merge tất cả.")));
    }
    while rows.len() < count {
        rows.push(String::new());
    }
    let running = jobs.iter().filter(|job| job.status == JobStatus::Running).count();
    let queued = jobs.iter().filter(|job| job.status == JobStatus::Queued).count();
    let mut lines = vec![c::muted(&t!("{0} đang chạy · {1} đang chờ · worker trong phiên TUI", running, queued))];
    lines.extend(rows);
    let title = if crate::render::icons::icons().decorated { t!("VIỆC ĐANG CHẠY VÀ ĐÃ XONG") } else { "JOB QUEUE".to_string() };
    out.extend(panel(&with_icon(crate::render::icons::icons().workers, &title), &lines, size, table_height, true));
    out
}

#[cfg(test)]
mod footer_tests {
    use super::*;

    /// The row count used to choose the gap and to trim the footer matches the rows drawn.
    #[test]
    fn counted_rows_match_the_drawn_footer() {
        let items = footer_actions(false, true, None);
        for size in [0, 12, 30, 48, 80, 110, 160, 240] {
            let caps = keycaps(&items, size);
            let drawn = flow_buttons(&items, size, None);
            let expected = if size == 0 { 0 } else { row_count(&caps, size, gap_for(&caps, size)) };
            assert_eq!(drawn.len(), expected, "size {size}");
            let trimmed = trim_footer(items.clone(), size, 2);
            if size >= 80 {
                assert!(flow_buttons(&trimmed, size, None).len() <= 2, "size {size}");
            }
        }
    }
}

#[cfg(test)]
mod worker_card_tests {
    use super::*;

    /// The finished counts stay whole on narrow cards, and every card uses the same form.
    #[test]
    fn the_heartbeat_line_shortens_for_every_card_before_it_is_cut() {
        let beats = vec![("0s".to_string(), 4), ("0s".to_string(), 11)];
        assert_eq!(heartbeat_form(&beats, 40), 0);
        let form = heartbeat_form(&beats, 24);
        assert_eq!(form, 1);
        assert!(beats.iter().all(|(age, n)| width(&heartbeat_line(age, *n, form)) <= 24));
        assert_eq!(heartbeat_form(&beats, 14), 2);
        assert_eq!(heartbeat_line("0s", 11, 2), t!("{0} · {1} xong", "0s", 11));
    }
}
