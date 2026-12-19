//! What the Workspace knows about its repositories: filters and attention, display names,
//! groups, the repository to start in and the merge confirmation. Ported from
//! `src/repo-state.ts`, `src/merge-preview.ts` and `src/startup.ts`.

use crate::git::merge::{MergePlan, OnConflict};
use crate::git::paths::{repository, same_path};
use crate::git::status::RepoStatus;
use crate::t;
use std::path::{Path, PathBuf};

/// A state filter, or the repositories of one group.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RepoFilter {
    All,
    Attention,
    Changes,
    Errors,
    Group(String),
}

impl RepoFilter {
    pub const STATES: [RepoFilter; 4] = [RepoFilter::All, RepoFilter::Attention, RepoFilter::Changes, RepoFilter::Errors];
    /// The value stored in the configuration (`all`, `attention`, `group:<name>`…).
    pub fn key(&self) -> String {
        match self {
            RepoFilter::All => "all".into(),
            RepoFilter::Attention => "attention".into(),
            RepoFilter::Changes => "changes".into(),
            RepoFilter::Errors => "errors".into(),
            RepoFilter::Group(name) => format!("group:{name}"),
        }
    }
    pub fn parse(value: &str) -> Option<RepoFilter> {
        match value {
            "all" => Some(RepoFilter::All),
            "attention" => Some(RepoFilter::Attention),
            "changes" => Some(RepoFilter::Changes),
            "errors" => Some(RepoFilter::Errors),
            _ => value.strip_prefix("group:").filter(|name| !name.is_empty()).map(|name| RepoFilter::Group(name.to_string())),
        }
    }
    pub fn label(&self) -> String {
        match self {
            RepoFilter::All => t!("tất cả"),
            RepoFilter::Attention => t!("cần chú ý"),
            RepoFilter::Changes => t!("có thay đổi"),
            RepoFilter::Errors => t!("lỗi / offline"),
            RepoFilter::Group(name) => t!("nhóm {0}", name),
        }
    }
}

/// Everything the list knows about one repository.
#[derive(Clone, Copy, Debug, Default)]
pub struct RepoSignals<'a> {
    pub snapshot: Option<&'a RepoStatus>,
    pub failed: bool,
    pub offline: bool,
    pub group: Option<&'a str>,
}

/// The filters `V` cycles through: the states, then one per group in name order.
pub fn filter_cycle<'a>(groups: impl IntoIterator<Item = Option<&'a str>>) -> Vec<RepoFilter> {
    let mut names: Vec<String> = Vec::new();
    for name in groups.into_iter().flatten() {
        if !name.is_empty() && !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a)));
    RepoFilter::STATES.iter().cloned().chain(names.into_iter().map(RepoFilter::Group)).collect()
}

/// The first `units` UTF-16 code units, as JavaScript's `slice(0, units)` keeps them.
pub fn utf16_prefix(value: &str, units: usize) -> String {
    let mut count = 0;
    let mut out = String::new();
    for ch in value.chars() {
        count += ch.len_utf16();
        if count > units {
            break;
        }
        out.push(ch);
    }
    out
}

fn one_line(value: &str, limit: usize) -> String {
    let mut collapsed = String::new();
    let mut in_control = false;
    for ch in value.chars() {
        if (ch as u32) < 0x20 || ch == '\x7f' {
            if !in_control {
                collapsed.push(' ');
            }
            in_control = true;
        } else {
            collapsed.push(ch);
            in_control = false;
        }
    }
    utf16_prefix(collapsed.trim(), limit).trim().to_string()
}

/// One line of at most 40 characters; empty means no group.
pub fn group_name(value: &str) -> Option<String> {
    Some(one_line(value, 40)).filter(|name| !name.is_empty())
}

/// One line of at most 120 characters; an empty name goes back to the folder name.
pub fn display_name(root: &str, value: &str) -> String {
    let name = one_line(value, 120);
    if name.is_empty() { base_name(root) } else { name }
}

pub fn base_name(root: &str) -> String {
    Path::new(root).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| root.to_string())
}

/// Uncommitted changes, ahead/behind, an operation in progress, an error or an offline remote.
pub fn needs_attention(signals: &RepoSignals) -> bool {
    signals.failed
        || signals.offline
        || signals
            .snapshot
            .is_some_and(|status| status.dirty > 0 || !status.operation.is_empty() || status.branches.iter().any(|b| b.ahead > 0 || b.behind > 0))
}

pub fn matches_filter(filter: &RepoFilter, signals: &RepoSignals) -> bool {
    match filter {
        RepoFilter::Group(name) => signals.group == Some(name.as_str()),
        RepoFilter::Attention => needs_attention(signals),
        RepoFilter::Changes => signals.snapshot.is_some_and(|status| status.dirty > 0),
        RepoFilter::Errors => signals.failed || signals.offline || signals.snapshot.is_some_and(|status| !status.operation.is_empty()),
        RepoFilter::All => true,
    }
}

/// The merge confirmation: title and lines.
pub fn merge_preview(plans: &[MergePlan], return_to_branch: bool, skipped: &[String], on_conflict: OnConflict) -> (String, Vec<String>) {
    let mut lines = vec![t!("Đã fetch và đồng bộ local. Nhánh đích theo từng repo:"), String::new()];
    for plan in plans {
        let path = plan.path.to_string_lossy().into_owned();
        lines.push(format!("{} → {}", crate::config::repo_label(&plan.path), plan.target));
        lines.push(path);
        for source in &plan.sources {
            lines.push(t!("  {0} {1}  · {2} commit chưa có trong {3}", if source.commits > 0 { "→" } else { "✓" }, source.name, source.commits, plan.target));
            if !source.conflicts.is_empty() {
                lines.push(t!("    ⚠ dự báo xung đột: {0}", source.conflicts.join(", ")));
            }
        }
        lines.push(String::new());
    }
    lines.push(t!("Thứ tự: tên nhánh tăng dần. Số commit có thể chồng lặp giữa các nhánh."));
    lines.push(if return_to_branch {
        t!("Mỗi repo chuyển sang nhánh đích để merge rồi quay lại nhánh đang làm; nếu xung đột thì dừng ở nhánh đích.")
    } else {
        t!("Mỗi repo sẽ chuyển sang nhánh đích hiển thị ở trên và giữ tại đó.")
    });
    if !skipped.is_empty() {
        lines.push(t!("Bỏ qua {0} repo mới thêm, chưa tham gia Merge tất cả: {1} (Space ở Workspace để thêm).", skipped.len(), skipped.join(", ")));
    }
    lines.push(match on_conflict {
        OnConflict::Stop => t!("Xung đột sẽ dừng cả batch. Các merge đã thành công vẫn được giữ."),
        OnConflict::SkipRepo => t!("Gặp xung đột: abort merge đó, giữ các merge trước của repo, bỏ qua phần còn lại của repo và chạy tiếp repo sau."),
    });
    lines.push(t!("Không push."));
    let mut targets: Vec<&str> = Vec::new();
    for plan in plans {
        if !targets.contains(&plan.target.as_str()) {
            targets.push(&plan.target);
        }
    }
    (format!("MERGE {} REPO → {}", plans.len(), targets.join(", ")), lines)
}

/// The work tree containing `directory`, as the workspace already lists it when it does; `None`
/// outside a work tree or inside `app_root` (the source checkout of kapygit itself).
pub fn start_repository(directory: &Path, known: &[String], app_root: Option<&Path>) -> Option<String> {
    let root = repository(directory).ok()?;
    if app_root.is_some_and(|app| same_path(&root, app)) {
        return None;
    }
    if let Some(item) = known.iter().find(|item| same_path(Path::new(item), &root)) {
        return Some(item.clone());
    }
    Some(root.to_string_lossy().into_owned())
}

/// The Cargo checkout this executable was built in (`<checkout>/target/<profile>/kapygit`).
pub fn app_checkout(executable: &Path) -> Option<PathBuf> {
    executable
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "target"))
        .and_then(Path::parent)
        .filter(|dir| dir.join("Cargo.toml").is_file())
        .map(Path::to_path_buf)
}

/// Which source branches a fresh read leaves selected, and the branch names now known.
///
/// - Protected branches and the merge target are never selected.
/// - A branch the target already contains ([`merged`](crate::git::status::Branch::merged)) has
///   nothing to merge and is never selected on its own.
/// - The first read of a repo selects every branch with commits to merge.
/// - Later, a new local branch is selected; a new branch tracking a remote (sync imported someone
///   else's work) waits for review unless `auto` is on.
/// - A known branch that was merged in the `previous` read and now has commits of its own counts
///   as new.
pub fn update_branch_picks(
    previous: Option<&RepoStatus>,
    known: Option<&std::collections::BTreeSet<String>>,
    mut picks: std::collections::BTreeSet<String>,
    snapshot: &RepoStatus,
    target: &str,
    protected: &[String],
    auto: bool,
) -> (std::collections::BTreeSet<String>, std::collections::BTreeSet<String>) {
    use crate::git::status::is_protected_branch;
    // A saved but empty `known` list means never read.
    let first_sight = known.is_none_or(|k| k.is_empty());
    let was_merged = |name: &str| previous.is_some_and(|p| p.branches.iter().any(|b| b.name == name && b.merged));
    for branch in &snapshot.branches {
        if is_protected_branch(&branch.name, protected) || branch.name == target || branch.merged {
            continue;
        }
        let new = known.is_none_or(|k| !k.contains(&branch.name)) || was_merged(&branch.name);
        if !new || (!branch.upstream.is_empty() && !first_sight && !auto) {
            continue;
        }
        picks.insert(branch.name.clone());
    }
    let names: std::collections::BTreeSet<String> = snapshot.branches.iter().map(|b| b.name.clone()).collect();
    picks.retain(|name| !is_protected_branch(name, protected) && names.contains(name) && name != target);
    (picks, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_picks_skip_merged_branches_and_take_them_once_they_have_commits() {
        use crate::git::status::Branch;
        use std::collections::BTreeSet;
        let branch = |name: &str, upstream: &str, merged: bool| Branch {
            name: name.into(),
            sha: "a".repeat(40),
            upstream: upstream.into(),
            ahead: 0,
            behind: 0,
            current: false,
            merged,
        };
        let repo = |branches: Vec<Branch>| RepoStatus {
            changes: Default::default(),
            path: "/r".into(),
            branch: "dev".into(),
            dirty: 0,
            operation: String::new(),
            merging: None,
            common_dir: None,
            branches,
            remotes: Vec::new(),
            read_at: None,
        };
        let set = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<BTreeSet<String>>();
        // First read: only branches with commits to merge; never the target or main.
        let first = repo(vec![
            branch("dev", "", false),
            branch("main", "", false),
            branch("old", "origin/old", true),
            branch("work", "origin/work", false),
            branch("local", "", false),
        ]);
        let (picks, known) = update_branch_picks(None, None, BTreeSet::new(), &first, "dev", &[], false);
        assert_eq!(picks, set(&["local", "work"]));
        assert_eq!(known, set(&["dev", "local", "main", "old", "work"]));
        // Later: a new tracked branch waits for review, a new local branch is picked, and a merged
        // tracked branch that gets commits counts as new (waits too unless auto).
        let second = repo(vec![
            branch("dev", "", false),
            branch("old", "origin/old", false),
            branch("fetched", "origin/fetched", false),
            branch("mine", "", false),
            branch("same", "", true),
        ]);
        let (picks2, _) = update_branch_picks(Some(&first), Some(&known), picks.clone(), &second, "dev", &[], false);
        assert_eq!(picks2, set(&["mine"]));
        let (auto, _) = update_branch_picks(Some(&first), Some(&known), picks, &second, "dev", &[], true);
        assert_eq!(auto, set(&["fetched", "mine", "old"]));
        // A local branch that was merged and now has commits is picked again.
        let merged_local = repo(vec![branch("topic", "", true)]);
        let (_, known3) = update_branch_picks(None, Some(&set(&["x"])), BTreeSet::new(), &merged_local, "dev", &[], false);
        let (picks4, _) = update_branch_picks(Some(&merged_local), Some(&known3), BTreeSet::new(), &repo(vec![branch("topic", "", false)]), "dev", &[], false);
        assert_eq!(picks4, set(&["topic"]));
    }
    use crate::git::status::Branch;

    fn status(dirty: u32, ahead: u32) -> RepoStatus {
        RepoStatus {
            changes: Default::default(),
            path: "/r".into(),
            branch: "dev".into(),
            dirty,
            operation: String::new(),
            merging: None,
            common_dir: None,
            branches: vec![Branch { name: "dev".into(), sha: "a".repeat(40), upstream: String::new(), ahead, behind: 0, current: true, merged: false }],
            remotes: Vec::new(),
            read_at: None,
        }
    }

    #[test]
    fn filters_and_attention_follow_the_repo_signals() {
        let clean = status(0, 0);
        let ahead = status(0, 2);
        let dirty = status(3, 0);
        assert!(!needs_attention(&RepoSignals { snapshot: Some(&clean), ..RepoSignals::default() }));
        assert!(needs_attention(&RepoSignals { snapshot: Some(&ahead), ..RepoSignals::default() }));
        assert!(matches_filter(&RepoFilter::Changes, &RepoSignals { snapshot: Some(&dirty), ..RepoSignals::default() }));
        assert!(matches_filter(&RepoFilter::Errors, &RepoSignals { offline: true, ..RepoSignals::default() }));
        assert!(matches_filter(&RepoFilter::Group("web".into()), &RepoSignals { group: Some("web"), ..RepoSignals::default() }));
        let cycle = filter_cycle([Some("web"), None, Some("api"), Some("web")]);
        assert_eq!(cycle.iter().map(RepoFilter::key).collect::<Vec<_>>(), ["all", "attention", "changes", "errors", "group:api", "group:web"]);
        assert_eq!(RepoFilter::parse("group:api"), Some(RepoFilter::Group("api".into())));
        assert_eq!(RepoFilter::parse("group:"), None);
    }

    #[test]
    fn names_are_one_bounded_line() {
        assert_eq!(display_name("/x/api", "  "), "api");
        assert_eq!(display_name("/x/api", "a\n\tb"), "a b");
        assert_eq!(display_name("/x/api", &"é".repeat(130)).chars().count(), 120);
        assert_eq!(group_name("  "), None);
        assert_eq!(group_name(&"g".repeat(50)).unwrap().len(), 40);
        assert_eq!(utf16_prefix("a😀b", 2), "a");
    }

    #[test]
    fn the_source_checkout_is_found_from_the_built_executable() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).unwrap();
        assert_eq!(app_checkout(&root.join("target").join("debug").join("kapygit")).as_deref(), Some(root));
        assert_eq!(app_checkout(Path::new("/usr/local/bin/kapygit")), None);
    }
}
