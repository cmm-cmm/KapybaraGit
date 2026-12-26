//! The Branch page: branch list, Git graph and commit preview, plus the repo switcher row.
//! Ported from `src/graph-view.ts`.

use crate::mouse::{Areas, Hit};
use crate::render::screen::{ListViewport, align, color as c, fit, join_columns, keycap, panel, panel_width, stack_panels, surface, width};
use crate::views::common::{branch_label_parts, repository_state};
use crate::views::progress::{Loading, placeholder, spinner};
use kapygit_core::git::graph::{BranchKind, GraphBranch, GraphCommit, GraphData, GraphRow, GraphTag};
use kapygit_core::git::status::{RepoStatus, is_protected_branch};
use kapygit_core::t;
use kapygit_core::text::{plain, safe};
use kapygit_core::time::{now_millis, parse_iso};
use std::collections::HashMap;
use std::rc::Rc;

/// One row of the branch list: "all branches", or a branch with the remotes it matches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BranchOption {
    pub reference: Option<String>,
    pub name: String,
    pub branch: Option<GraphBranch>,
    pub refs: Vec<String>,
    pub remotes: Vec<GraphBranch>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchMode {
    All,
    Local,
    Remote,
}
impl BranchMode {
    pub fn upper(self) -> &'static str {
        match self {
            BranchMode::All => "ALL",
            BranchMode::Local => "LOCAL",
            BranchMode::Remote => "REMOTE",
        }
    }
}

/// The repo switcher row above the Branch page.
pub fn render_repo_switcher(
    name: &str,
    index: isize,
    total: usize,
    size: usize,
    mouse: Option<&mut dyn Areas>,
    snapshot: (Option<&RepoStatus>, bool, bool),
) -> String {
    render_repo_switcher_with(name, index, total, size, mouse, snapshot, RepoSwitch::default())
}

/// How a page's repo switcher differs from Branch's.
#[derive(Clone, Copy)]
pub struct RepoSwitch<'a> {
    /// The key that opens the repo list (`e`; Logs uses `r`, its `e` filters errors).
    pub picker: &'a str,
    /// Logs can show every repository: `index` -1 is that position, before the first repo.
    pub all: bool,
}

impl Default for RepoSwitch<'_> {
    fn default() -> Self {
        RepoSwitch { picker: "e", all: false }
    }
}

/// The repo switcher row of Branch, Stash, Tag and Logs.
pub fn render_repo_switcher_with(
    name: &str,
    index: isize,
    total: usize,
    size: usize,
    mouse: Option<&mut dyn Areas>,
    snapshot: (Option<&RepoStatus>, bool, bool),
    switch: RepoSwitch,
) -> String {
    let has_previous = index > 0 || (switch.all && index == 0);
    let previous = if has_previous { keycap("[", &t!("trước")) } else { c::dim(&t!(" [ trước ")) };
    let has_next = (index >= 0 || switch.all) && ((index + 1) as usize) < total;
    let next = if has_next { keycap("]", &t!("sau")) } else { c::dim(&t!(" ] sau ")) };
    let picker = keycap(switch.picker, &t!("chọn repo"));
    let middle_size = (size as isize - width(&previous) as isize - width(&picker) as isize - width(&next) as isize - 6).max(1) as usize;
    let (tint, count) = repository_state(snapshot.0, snapshot.1, snapshot.2);
    let middle = if switch.all && index < 0 {
        align(&format!("{} · {}", c::bold(&c::cyan(&t!("TẤT CẢ REPO"))), safe(name)), &c::muted(&format!("{total} repo")), middle_size)
    } else {
        let left = format!("{} · {} {}", c::bold(&c::cyan(&format!("REPO {}/{total}", (index + 1).max(0)))), tint("●"), safe(name));
        // With icons, say what the number means: a bare "0" by the picker reads as a stray digit.
        let icons = crate::render::icons::icons();
        let state = match snapshot.0 {
            Some(status) if icons.decorated && status.dirty == 0 => crate::render::icons::with_icon(icons.clean, &t!("sạch")),
            Some(status) if icons.decorated => crate::render::icons::with_icon(icons.changes, &t!("{0} thay đổi", status.dirty)),
            _ => count,
        };
        align(&left, &tint(&state), middle_size)
    };
    if let Some(mouse) = mouse {
        mouse.add_area(0, 0, width(&previous), 1, has_previous.then(|| Hit::Key("[".into())).or(Some(Hit::Absorb)), None);
        mouse.add_area(width(&previous) + 2, 0, middle_size, 1, Some(Hit::Key(switch.picker.into())), None);
        let picker_x = width(&previous) + middle_size + 4;
        mouse.add_area(picker_x, 0, width(&picker), 1, Some(Hit::Key(switch.picker.into())), None);
        mouse.add_area(picker_x + width(&picker) + 2, 0, width(&next), 1, Some(if has_next { Hit::Key("]".into()) } else { Hit::Absorb }), None);
    }
    surface(&fit(&format!("{previous}  {middle}  {picker}  {next}"), size), 236)
}

pub struct GraphBrowser {
    pub data: GraphData,
    pub focus: usize,
    pub branch_cursor: usize,
    pub commit_cursor: usize,
    pub horizontal: usize,
    pub branch_query: String,
    pub commit_query: String,
    pub branch_mode: BranchMode,
    pub notice: String,
    /// The read of this page under way; without data yet, the panels say so instead of "empty".
    pub loading: Option<Loading>,
    /// Older commits being read at the end of the list.
    pub loading_more: Option<Loading>,
    pub branch_viewport: ListViewport,
    pub graph_viewport: ListViewport,
    cache: Option<(String, Vec<GraphBranch>, Rc<Vec<BranchOption>>)>,
    derived: Option<(Vec<GraphBranch>, Vec<GraphTag>, Rc<Derived>)>,
}

impl GraphBrowser {
    pub fn new(data: GraphData) -> GraphBrowser {
        GraphBrowser {
            data,
            focus: 0,
            branch_cursor: 0,
            commit_cursor: 0,
            horizontal: 0,
            branch_query: String::new(),
            commit_query: String::new(),
            branch_mode: BranchMode::All,
            notice: String::new(),
            loading: None,
            loading_more: None,
            branch_viewport: ListViewport::default(),
            graph_viewport: ListViewport::default(),
            cache: None,
            derived: None,
        }
    }

    /// The first read is under way: there is nothing to show or to act on yet.
    pub fn first_read(&self) -> Option<Loading> {
        self.loading.filter(|_| self.data.read_at.is_empty())
    }

    /// The branch list rows. Shared, not copied: the list is read on every key and frame, and a
    /// workspace can have hundreds of branches per repository.
    pub fn options(&mut self) -> Rc<Vec<BranchOption>> {
        let query = self.branch_query.to_lowercase();
        let key = format!("{:?}\0{query}\0{}", self.branch_mode, self.data.reference.clone().unwrap_or_default());
        if let Some((cached_key, branches, options)) = &self.cache
            && *cached_key == key
            && *branches == self.data.branches
        {
            return Rc::clone(options);
        }
        let mut grouped: HashMap<String, Vec<GraphBranch>> = HashMap::new();
        let mut hidden: std::collections::HashSet<String> = std::collections::HashSet::new();
        if self.branch_mode == BranchMode::All {
            let remotes: Vec<&GraphBranch> = self.data.branches.iter().filter(|b| b.kind == BranchKind::Remote).collect();
            let by_name: HashMap<&str, &GraphBranch> = remotes.iter().map(|b| (b.name.as_str(), *b)).collect();
            let mut by_short: HashMap<String, Vec<&GraphBranch>> = HashMap::new();
            for remote in &remotes {
                if let Some(prefix) = &remote.remote {
                    let name = remote.name.get(prefix.len() + 1..).unwrap_or("").to_string();
                    by_short.entry(name).or_default().push(remote);
                }
            }
            for local in self.data.branches.iter().filter(|b| b.kind == BranchKind::Local) {
                let tracked = by_name.get(local.upstream.as_str()).copied();
                // A divergent upstream always stays separate, even if another remote matches.
                if !local.upstream.is_empty() && tracked.is_none_or(|tracked| tracked.sha != local.sha) {
                    continue;
                }
                let mut unique: Vec<GraphBranch> = Vec::new();
                for remote in tracked.into_iter().chain(by_short.get(&local.name).into_iter().flatten().copied()) {
                    if remote.sha == local.sha && !hidden.contains(&remote.reference) && !unique.iter().any(|known| known.reference == remote.reference) {
                        unique.push(remote.clone());
                    }
                }
                if !unique.is_empty() {
                    for remote in &unique {
                        hidden.insert(remote.reference.clone());
                    }
                    grouped.insert(local.reference.clone(), unique);
                }
            }
        }
        let mut options = vec![BranchOption { name: t!("Tất cả branch"), ..BranchOption::default() }];
        for branch in &self.data.branches {
            let mode_matches = match self.branch_mode {
                BranchMode::All => true,
                BranchMode::Local => branch.kind == BranchKind::Local,
                BranchMode::Remote => branch.kind == BranchKind::Remote,
            };
            if !mode_matches || hidden.contains(&branch.reference) {
                continue;
            }
            let remotes = grouped.get(&branch.reference).cloned().unwrap_or_default();
            let refs: Vec<String> = std::iter::once(branch.reference.clone()).chain(remotes.iter().map(|r| r.reference.clone())).collect();
            if !query.is_empty() && !std::iter::once(&branch.name).chain(remotes.iter().map(|r| &r.name)).any(|name| name.to_lowercase().contains(&query)) {
                continue;
            }
            let reference = match &self.data.reference {
                Some(current) if refs.contains(current) => current.clone(),
                _ => branch.reference.clone(),
            };
            options.push(BranchOption { reference: Some(reference), name: branch.name.clone(), branch: Some(branch.clone()), refs, remotes });
        }
        let options = Rc::new(options);
        self.cache = Some((key, self.data.branches.clone(), Rc::clone(&options)));
        options
    }

    /// What the page draws from the branches and tags alone: commit badges, and which branches
    /// point elsewhere than their remote counterpart. Rebuilt only when the branches or tags
    /// change, not on every frame.
    fn derived(&mut self) -> Rc<Derived> {
        if let Some((branches, tags, derived)) = &self.derived
            && *branches == self.data.branches
            && *tags == self.data.tags
        {
            return Rc::clone(derived);
        }
        let derived = Rc::new(Derived::new(&self.data));
        self.derived = Some((self.data.branches.clone(), self.data.tags.clone(), Rc::clone(&derived)));
        derived
    }

    pub fn selected_branch(&mut self) -> BranchOption {
        let options = self.options();
        options.get(self.branch_cursor).cloned().unwrap_or_else(|| options[0].clone())
    }
    pub fn selected_commit(&self) -> Option<&GraphCommit> {
        self.data.commits.get(self.commit_cursor)
    }
    pub fn row_cursor(&self) -> usize {
        let sha = self.selected_commit().map(|commit| commit.sha.clone());
        self.data.rows.iter().position(|row| row.sha.is_some() && row.sha == sha).unwrap_or(0)
    }
    pub fn matches(&self) -> Vec<usize> {
        let query = self.commit_query.to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut tag_names: HashMap<&str, Vec<&str>> = HashMap::new();
        for tag in &self.data.tags {
            tag_names.entry(tag.sha.as_str()).or_default().push(&tag.name);
        }
        self.data
            .commits
            .iter()
            .enumerate()
            .filter(|(_, commit)| {
                let tags = tag_names.get(commit.sha.as_str()).map(|names| names.join(" ")).unwrap_or_default();
                format!("{} {} {} {} {tags}", commit.sha, commit.subject, commit.author, commit.decorations).to_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect()
    }
    pub fn replace(&mut self, data: GraphData, preserve_commit: bool) {
        let sha = if preserve_commit { self.selected_commit().map(|commit| commit.sha.clone()) } else { None };
        let reference = self.selected_branch().reference;
        self.data = data;
        self.commit_cursor = sha.and_then(|sha| self.data.commits.iter().position(|commit| commit.sha == sha)).unwrap_or(0);
        let options = self.options();
        let selected = match &reference {
            Some(reference) => options.iter().position(|option| option.refs.contains(reference)),
            None => Some(0),
        };
        self.branch_cursor = selected.unwrap_or_else(|| self.branch_cursor.min(options.len() - 1));
        self.notice.clear();
    }
    pub fn move_by(&mut self, delta: isize) {
        if self.focus == 0 {
            let len = self.options().len();
            self.branch_cursor = (self.branch_cursor as isize + delta).clamp(0, len as isize - 1) as usize;
        } else {
            let len = self.data.commits.len();
            self.commit_cursor = (self.commit_cursor as isize + delta).clamp(0, (len as isize - 1).max(0)) as usize;
        }
    }
    pub fn jump(&mut self, last: bool) {
        if self.focus == 0 {
            self.branch_cursor = if last { self.options().len() - 1 } else { 0 };
        } else {
            self.commit_cursor = if last { self.data.commits.len().saturating_sub(1) } else { 0 };
        }
    }
    pub fn cycle_branches(&mut self) {
        self.branch_mode = match self.branch_mode {
            BranchMode::All => BranchMode::Local,
            BranchMode::Local => BranchMode::Remote,
            BranchMode::Remote => BranchMode::All,
        };
        self.branch_cursor = 0;
    }
    pub fn search(&mut self, query: &str) {
        if self.focus == 0 {
            self.branch_query = query.to_string();
            self.branch_cursor = 0;
        } else {
            self.commit_query = query.to_string();
            match self.matches().first() {
                Some(&first) => {
                    self.commit_cursor = first;
                    self.notice.clear();
                }
                None => self.notice = if query.is_empty() { String::new() } else { t!("Không tìm thấy commit phù hợp.") },
            }
        }
    }
    pub fn next_match(&mut self, forward: bool) {
        let matches = self.matches();
        if matches.is_empty() {
            self.notice = t!("Nhấn / để tìm SHA, message, tác giả hoặc tên branch.");
            return;
        }
        self.commit_cursor = if forward {
            matches.iter().copied().find(|&index| index > self.commit_cursor).unwrap_or(matches[0])
        } else {
            matches.iter().rev().copied().find(|&index| index < self.commit_cursor).unwrap_or(*matches.last().expect("matches"))
        };
        self.notice.clear();
    }
}

const LANES: [c::Paint; 5] = [c::cyan, c::violet, c::green, c::yellow, c::blue];

fn synchronized_marker() -> String {
    format!("{}{}{}", c::cyan("L"), c::dim("/"), c::violet("R"))
}

fn topology(prefix: &str, commit: Option<&GraphCommit>, head: bool, skip: usize) -> String {
    let ascii = crate::render::icons::icons().is_ascii();
    prefix
        .chars()
        .enumerate()
        .skip(skip)
        .map(|(index, ch)| {
            let color = LANES[(index / 2) % LANES.len()];
            if ch == '*' {
                let mark = if ascii {
                    if commit.is_some_and(|commit| commit.parents.len() > 1) { "M" } else { "*" }
                } else if commit.is_some_and(|commit| commit.parents.len() > 1) {
                    "◆"
                } else {
                    "●"
                };
                return if head { c::green(mark) } else { color(mark) };
            }
            let symbol = if ascii {
                match ch {
                    '_' => "-".to_string(),
                    other => other.to_string(),
                }
            } else {
                match ch {
                    '|' => "│".to_string(),
                    '/' => "╱".to_string(),
                    '\\' => "╲".to_string(),
                    '_' | '-' => "─".to_string(),
                    other => other.to_string(),
                }
            };
            color(&symbol)
        })
        .collect()
}

#[derive(Default)]
struct Decorations {
    branches: HashMap<String, (Vec<String>, Option<String>)>,
    tags: HashMap<String, Vec<String>>,
}

#[derive(Default)]
struct Derived {
    decorations: Decorations,
    /// References of branches whose remote counterpart (or local one) points to another commit.
    different: std::collections::HashSet<String>,
}

impl Derived {
    fn new(data: &GraphData) -> Derived {
        let mut decorations = Decorations::default();
        for tag in &data.tags {
            decorations.tags.entry(tag.sha.clone()).or_default().push(tag.name.clone());
        }
        let mut local_by_name: HashMap<&str, &GraphBranch> = HashMap::new();
        let mut remote_by_name: HashMap<&str, &GraphBranch> = HashMap::new();
        let mut local_by_upstream: HashMap<&str, &GraphBranch> = HashMap::new();
        let mut remotes_by_short: HashMap<&str, Vec<&GraphBranch>> = HashMap::new();
        for branch in &data.branches {
            let badge = decorations.branches.entry(branch.sha.clone()).or_default();
            if branch.kind == BranchKind::Local && badge.0.len() < 2 {
                badge.0.push(branch.name.clone());
            } else if branch.kind == BranchKind::Remote && badge.1.is_none() {
                badge.1 = Some(branch.name.clone());
            }
            if branch.kind == BranchKind::Local {
                local_by_name.insert(&branch.name, branch);
                if !branch.upstream.is_empty() {
                    local_by_upstream.insert(&branch.upstream, branch);
                }
            } else {
                remote_by_name.insert(&branch.name, branch);
                if let Some(prefix) = &branch.remote {
                    remotes_by_short.entry(branch.name.get(prefix.len() + 1..).unwrap_or("")).or_default().push(branch);
                }
            }
        }
        let mut different = std::collections::HashSet::new();
        for branch in &data.branches {
            let name = match &branch.remote {
                Some(prefix) if branch.kind == BranchKind::Remote => branch.name.get(prefix.len() + 1..).unwrap_or(""),
                _ => branch.name.as_str(),
            };
            let peer = if branch.kind == BranchKind::Remote {
                local_by_upstream.get(branch.name.as_str()).or_else(|| local_by_name.get(name)).copied()
            } else if !branch.upstream.is_empty() {
                remote_by_name.get(branch.upstream.as_str()).copied()
            } else {
                None
            };
            let differs = match peer {
                Some(peer) => peer.sha != branch.sha,
                None => {
                    branch.kind == BranchKind::Local
                        && branch.upstream.is_empty()
                        && remotes_by_short.get(name).is_some_and(|remotes| remotes.iter().any(|remote| remote.sha != branch.sha))
                }
            };
            if differs {
                different.insert(branch.reference.clone());
            }
        }
        Derived { decorations, different }
    }
}

fn tag_names(commit: &GraphCommit, decorations: &Decorations) -> Vec<String> {
    decorations.tags.get(&commit.sha).cloned().unwrap_or_default()
}

fn badges(commit: &GraphCommit, data: &GraphData, decorations: &Decorations) -> String {
    let (locals, remote) = decorations.branches.get(&commit.sha).cloned().unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    if commit.sha == data.head_sha {
        names.push("HEAD".into());
    }
    names.extend(locals.iter().cloned());
    if locals.is_empty()
        && let Some(remote) = remote
    {
        names.push(remote);
    }
    let tags = tag_names(commit, decorations);
    let mut out = String::new();
    if !tags.is_empty() {
        out += &c::yellow(&format!("[{}]", tags.iter().map(|tag| format!("tag:{}", safe(tag))).collect::<Vec<_>>().join(" · ")));
        out.push(' ');
    }
    if !names.is_empty() {
        out += &c::violet(&format!("[{}]", names.iter().map(|name| safe(name)).collect::<Vec<_>>().join(" · ")));
        out.push(' ');
    }
    out
}

/// JavaScript `text.slice(skip)`: drops the first `skip` UTF-16 code units.
fn utf16_skip(text: &str, skip: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for ch in text.chars() {
        if units >= skip {
            out.push(ch);
        }
        units += ch.len_utf16();
    }
    out
}

/// `row`'s lanes; with `lanes`, commit rows are padded so every hash on screen starts in the same
/// column (Git pads a merge further than the commits around it).
fn lanes_of(row: &GraphRow, lanes: Option<usize>) -> std::borrow::Cow<'_, str> {
    match lanes {
        Some(lanes) if row.sha.is_some() => format!("{:<lanes$} ", row.graph.trim_end()).into(),
        _ => row.graph.as_str().into(),
    }
}

fn graph_line(
    row: &GraphRow,
    data: &GraphData,
    commits: &HashMap<&str, &GraphCommit>,
    horizontal: usize,
    decorations: &Decorations,
    lanes: Option<usize>,
) -> String {
    let commit = row.sha.as_deref().and_then(|sha| commits.get(sha).copied());
    let graph = lanes_of(row, lanes);
    let prefix = topology(&graph, commit, row.sha.is_some() && row.sha.as_deref() == Some(data.head_sha.as_str()), horizontal);
    let Some(commit) = commit else { return prefix };
    // Recent commits read better as "5p trước"; older ones keep the date (the preview shows both).
    let date: String = match kapygit_core::time::parse_git_date(&commit.date) {
        Some(at) if kapygit_core::time::now_millis() - at < 7 * 86_400_000 => super::common::ago(Some(&kapygit_core::time::iso(at))),
        _ => commit.date.chars().take(10).collect(),
    };
    let metadata = format!(
        "{} {}{} {}",
        c::green(&commit.short_sha),
        badges(commit, data, decorations),
        safe(&commit.subject),
        c::dim(&format!("· {} · {date}", safe(&commit.author)))
    );
    // Horizontal scrolling skips graph lanes first, then the readable metadata.
    let skip = horizontal.saturating_sub(graph.encode_utf16().count());
    if skip == 0 { prefix + &metadata } else { utf16_skip(&plain(&metadata), skip) }
}

pub fn render_graph(
    browser: &mut GraphBrowser,
    size: usize,
    height: usize,
    repo_label: &str,
    mouse: Option<&mut dyn Areas>,
    protected: &[String],
) -> Vec<String> {
    let mut mouse = mouse;
    let left_size = panel_width(size, 0.29, 23, Some(36));
    let right_size = size - left_size - 1;
    let info_height = if height >= 15 { 6 } else { 0 };
    let timeline_height = height - if info_height > 0 { info_height - 1 } else { 0 };
    let all_options = browser.options();
    let derived = browser.derived();
    let decorations = &derived.decorations;
    browser.branch_cursor = browser.branch_cursor.min(all_options.len().saturating_sub(1));
    let list_count = height.saturating_sub(5).max(1);
    let range = browser.branch_viewport.show(all_options.len(), browser.branch_cursor, list_count);
    if let Some(mouse) = mouse.as_deref_mut() {
        mouse.add_area(0, 0, left_size, height, Some(Hit::Target { name: "graph-focus", index: 0 }), Some(Hit::Scroll { list: "graph-branches" }));
        mouse.add_area(left_size + 1, 0, right_size, height, Some(Hit::Target { name: "graph-focus", index: 1 }), Some(Hit::Scroll { list: "graph-commits" }));
    }
    let icons = crate::render::icons::icons();
    let ascii = icons.is_ascii();
    let data = &browser.data;
    let mut branch_rows: Vec<String> = Vec::new();
    for (row, index) in range.enumerate() {
        let item = &all_options[index];
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(2, row + 3, left_size.saturating_sub(4), 1, Some(Hit::Row { list: "graph-branches", index }), None);
        }
        let selected = item.reference == data.reference || data.reference.as_ref().is_some_and(|current| item.refs.contains(current));
        let kind = match &item.branch {
            None => c::dim(if ascii { "*" } else { "◎" }),
            Some(_) if !item.remotes.is_empty() => synchronized_marker(),
            Some(branch) if branch.kind == BranchKind::Local => c::cyan("L"),
            Some(_) => c::violet("R"),
        };
        let head = if item.branch.as_ref().is_some_and(|b| b.current) { c::bold(&c::red(" HEAD")) } else { String::new() };
        let name = match &item.branch {
            Some(branch) if branch.kind == BranchKind::Remote && branch.remote.is_some() => {
                item.name.get(branch.remote.as_ref().unwrap().len() + 1..).unwrap_or("").to_string()
            }
            _ => item.name.clone(),
        };
        let tint: c::Paint = match &item.branch {
            Some(_) if is_protected_branch(&name, protected) => c::yellow,
            Some(_) if !item.remotes.is_empty() => c::green,
            Some(branch) if branch.kind == BranchKind::Local => c::cyan,
            Some(_) => c::violet,
            None => c::muted,
        };
        let text = match &item.branch {
            Some(branch) => {
                let different = derived.different.contains(&branch.reference);
                branch_label_parts(
                    &item.name,
                    (branch.ahead, branch.behind, branch.current),
                    data.dirty,
                    is_protected_branch(&name, protected),
                    tint,
                    different,
                )
            }
            None => tint(&safe(&item.name)),
        };
        let bullet = if ascii {
            if selected { "*" } else { "o" }
        } else if selected {
            "●"
        } else {
            "○"
        };
        let line = format!("{} {bullet} {kind} {text}{head}", if index == browser.branch_cursor { "›" } else { " " });
        branch_rows.push(if index == browser.branch_cursor && browser.focus == 0 { surface(&fit(&line, left_size.saturating_sub(4)), 24) } else { line });
    }
    let first_read = browser.first_read();
    if let Some(loading) = first_read {
        branch_rows = vec![placeholder(loading, &t!("Đang đọc branch"))];
    }
    while branch_rows.len() < height.saturating_sub(5) {
        branch_rows.push(String::new());
    }
    let option = all_options.get(browser.branch_cursor).unwrap_or(&all_options[0]);
    let remote_names = option.remotes.iter().map(|remote| remote.name.clone()).collect::<Vec<_>>().join(", ");
    let branch_footer = match &option.branch {
        Some(picked) => {
            let changes = if picked.current && data.dirty > 0 { t!(" · {0} thay đổi", data.dirty) } else { String::new() };
            let upstream = if !remote_names.is_empty() {
                remote_names
            } else if !picked.upstream.is_empty() {
                picked.upstream.clone()
            } else {
                t!("không upstream")
            };
            t!("↑{0} ↓{1}{2} · {3}", picked.ahead, picked.behind, changes, upstream)
        }
        None => t!("{0} {1} {2} khớp", c::cyan("L local"), c::violet("R remote"), synchronized_marker()),
    };
    let mode_line =
        if browser.branch_query.is_empty() { t!("v loại: {0}", browser.branch_mode.upper()) } else { t!("Tìm: {0}", safe(&browser.branch_query)) };
    let mut left_lines = vec![c::muted(&mode_line)];
    left_lines.extend(branch_rows);
    left_lines.push(if first_read.is_some() { String::new() } else { c::dim(&branch_footer) });
    let left = panel(
        &crate::render::icons::with_icon(icons.branch, &if icons.decorated { t!("NHÁNH") } else { "BRANCHES".to_string() }),
        &left_lines,
        left_size,
        height,
        browser.focus == 0,
    );

    let count = timeline_height.saturating_sub(5).max(1);
    let commits: HashMap<&str, &GraphCommit> = data.commits.iter().map(|commit| (commit.sha.as_str(), commit)).collect();
    let row_cursor = browser.row_cursor();
    let selected_sha = browser.selected_commit().map(|commit| commit.sha.clone());
    let range: Vec<usize> = browser.graph_viewport.show(data.rows.len(), row_cursor, count).collect();
    // With an icon set, hashes line up in one column (classic keeps Git's own spacing, as in 1.x).
    let lanes = crate::render::icons::icons()
        .decorated
        .then(|| range.iter().filter_map(|&index| data.rows[index].sha.as_ref().map(|_| data.rows[index].graph.trim_end().len())).max())
        .flatten();
    let mut rows: Vec<String> = Vec::new();
    for (row, index) in range.into_iter().enumerate() {
        let item = &data.rows[index];
        if let Some(sha) = &item.sha
            && let Some(mouse) = mouse.as_deref_mut()
        {
            let commit_index = data.commits.iter().position(|commit| &commit.sha == sha).unwrap_or(0);
            mouse.add_area(left_size + 3, row + 3, right_size.saturating_sub(4), 1, Some(Hit::Row { list: "graph-commits", index: commit_index }), None);
        }
        let text = graph_line(item, data, &commits, browser.horizontal, decorations, lanes);
        rows.push(if item.sha.is_some() && item.sha == selected_sha && browser.focus == 1 {
            surface(&fit(&text, right_size.saturating_sub(4)), 24)
        } else {
            text
        });
    }
    if rows.is_empty() {
        rows.push(match first_read {
            Some(loading) => placeholder(loading, &t!("Đang đọc lịch sử commit")),
            None => c::muted(&t!("Repo chưa có commit.")),
        });
    }
    while rows.len() < count {
        rows.push(String::new());
    }
    let scope = match &data.reference {
        Some(reference) => data.branches.iter().find(|b| &b.reference == reference).map(|b| b.name.clone()).unwrap_or_else(|| reference.clone()),
        None => t!("tất cả branch"),
    };
    let age = if data.read_at.is_empty() { 0 } else { parse_iso(&data.read_at).map(|read| ((now_millis() - read) / 1000).max(0)).unwrap_or(0) };
    let legend = if ascii {
        format!("{} {} {} · {} · {age}s", c::cyan("* commit"), c::yellow("M merge · tag"), c::green("HEAD"), safe(data.file_path.as_deref().unwrap_or(&scope)))
    } else {
        format!("{} {} {} · {} · {age}s", c::cyan("● commit"), c::yellow("◆ merge · tag"), c::green("HEAD"), safe(data.file_path.as_deref().unwrap_or(&scope)))
    };
    let matches = browser.matches().len();
    let footer = if !browser.commit_query.is_empty() {
        t!("Tìm: {0} · {1} khớp · n/N tiếp/trước", browser.commit_query, matches)
    } else {
        t!("{0} commit{1}", data.commits.len(), if data.limited { t!(" · + tải thêm") } else { String::new() })
    };
    let footer = match browser.loading_more.filter(Loading::shows) {
        Some(_) => format!("{} {}", c::cyan(spinner()), c::muted(&t!("{0} commit · đang tải thêm", data.commits.len()))),
        None if first_read.is_some() => String::new(),
        None => c::muted(&safe(&footer)),
    };
    let mut right_lines = vec![if first_read.is_some() { String::new() } else { legend }];
    right_lines.extend(rows);
    right_lines.push(footer);
    let mut right = panel(
        &crate::render::icons::with_icon(icons.commit, &format!("GIT GRAPH · {}", safe(repo_label))),
        &right_lines,
        right_size,
        timeline_height,
        browser.focus == 1,
    );
    if info_height > 0 {
        let preview = match browser.selected_commit() {
            Some(commit) => {
                let tags = tag_names(commit, decorations);
                let date: String = commit.date.chars().take(19).collect::<String>().replacen('T', " ", 1);
                let third = if !tags.is_empty() && icons.decorated {
                    crate::views::common::status_and_keys(
                        &c::yellow(&t!("Tags: {0}", tags.iter().map(|tag| safe(tag)).collect::<Vec<_>>().join(" · "))),
                        &[("t", t!("chi tiết tag"))],
                        right_size.saturating_sub(4),
                    )
                } else if !tags.is_empty() {
                    c::yellow(&t!("Tags: {0} · t chi tiết", tags.iter().map(|tag| safe(tag)).collect::<Vec<_>>().join(" · ")))
                } else {
                    let parents = format!("· {} parent{}", commit.parents.len(), if commit.parents.len() > 1 { "s · merge" } else { "" });
                    format!("{} {} {}", c::green(&commit.short_sha), c::dim(&parents), c::violet(&safe(&commit.decorations)))
                };
                vec![c::bold(&safe(&commit.subject)), c::muted(&format!("{} · {date}", safe(&commit.author))), third]
            }
            None if first_read.is_some() => Vec::new(),
            None => vec![c::muted(&t!("Chọn commit để xem thông tin.")), String::new(), t!("Tab chuyển sang lịch sử commit.")],
        };
        right = stack_panels(
            &[
                right,
                panel(
                    &crate::render::icons::with_icon(icons.overview, &if icons.decorated { t!("COMMIT ĐANG CHỌN") } else { "COMMIT PREVIEW".to_string() }),
                    &preview,
                    right_size,
                    info_height,
                    false,
                ),
            ],
            browser.focus == 1,
        );
    }
    join_columns(&[left, right], " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_skip_matches_javascript_slice() {
        assert_eq!(utf16_skip("ab😀c", 2), "😀c");
        assert_eq!(utf16_skip("ab😀c", 4), "c");
        // Colors are process-wide and other tests may turn them on: count visible characters.
        assert_eq!(kapygit_core::text::plain(&topology("* |", None, false, 0)).chars().count(), 3);
    }
}
