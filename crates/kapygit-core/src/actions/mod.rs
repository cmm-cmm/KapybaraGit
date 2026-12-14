//! The action registry: every command with its id, default key, screens and label. Footers,
//! the command palette, help and custom key bindings are all derived from this one table.

mod table;

use crate::error::{Error, Result};
use crate::i18n::{language, translate};
use crate::search::Matcher;
use crate::t;
use std::collections::BTreeMap;

pub use table::{ACTIONS, TEXT};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Context {
    Workspace,
    Graph,
    Commit,
    Settings,
    Logs,
    Workers,
    Tools,
    Working,
    Conflicts,
    Stash,
    Reflog,
    Worktrees,
    Submodules,
    Tags,
}

impl Context {
    pub const ALL: [Context; 14] = [
        Context::Workspace,
        Context::Graph,
        Context::Commit,
        Context::Settings,
        Context::Logs,
        Context::Workers,
        Context::Tools,
        Context::Working,
        Context::Conflicts,
        Context::Stash,
        Context::Reflog,
        Context::Worktrees,
        Context::Submodules,
        Context::Tags,
    ];
    /// The name used in messages and in the TypeScript version.
    pub fn name(self) -> &'static str {
        match self {
            Context::Workspace => "workspace",
            Context::Graph => "graph",
            Context::Commit => "commit",
            Context::Settings => "settings",
            Context::Logs => "logs",
            Context::Workers => "workers",
            Context::Tools => "tools",
            Context::Working => "working",
            Context::Conflicts => "conflicts",
            Context::Stash => "stash",
            Context::Reflog => "reflog",
            Context::Worktrees => "worktrees",
            Context::Submodules => "submodules",
            Context::Tags => "tags",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Navigate,
    Inspect,
    Write,
    App,
}

#[derive(Debug)]
pub struct Action {
    pub id: &'static str,
    pub key: &'static str,
    /// Vietnamese label; [`Action::label`] translates it.
    pub label: &'static str,
    pub contexts: &'static [Context],
    pub group: Group,
}

impl Action {
    pub fn label(&self) -> &'static str {
        translate(self.label, language())
    }
}

/// Every action, in registry order.
pub fn all() -> &'static [Action] {
    ACTIONS
}

pub fn find(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|action| action.id == id)
}

/// UI text by key (see `src/ui-text.ts`), translated to the active language.
pub fn text(key: &str) -> &'static str {
    let value = TEXT.iter().find(|(name, _)| *name == key).map(|(_, value)| *value).unwrap_or("");
    translate(value, language())
}

#[derive(Clone, Debug, Default)]
pub struct ActionState {
    pub context: Option<Context>,
    pub has_repo: bool,
    pub has_commit: bool,
    pub local_branch: bool,
    pub protected: bool,
    pub current_branch: bool,
    pub has_tags: bool,
    pub busy: bool,
    pub worktree: Option<String>,
    pub merged: Option<bool>,
}

/// Why `action` cannot run in `state`, or an empty string when it can.
pub fn disabled_reason(action: &Action, state: &ActionState) -> String {
    let id = action.id;
    if ["repo.openFolder", "repo.pull", "repo.push", "repo.pullAll", "repo.rename"].contains(&id) && !state.has_repo {
        return t!("Chưa chọn repository.");
    }
    if id == "repo.push" && state.protected {
        return t!("Branch được bảo vệ: chỉ xem hoặc pull.");
    }
    if state.busy && action.group == Group::Write {
        return t!("Đang có tác vụ Git; chờ hoàn tất.");
    }
    if id.starts_with("tools.") && action.group == Group::Write && state.context != Some(Context::Tags) && state.protected {
        return t!("Branch hiện tại được bảo vệ, chỉ xem hoặc pull.");
    }
    let repo_prefixes = ["branch.", "tag.", "tags.", "compare.", "history.", "worktree.", "stash.", "reflog.", "worktrees.", "submodules."];
    if repo_prefixes.iter().any(|prefix| id.starts_with(prefix)) && !state.has_repo {
        return t!("Chưa chọn repository.");
    }
    if id == "branch.delete" || id == "branch.rename" {
        if !state.local_branch {
            return t!("Chọn branch local (L hoặc L/R).");
        }
        if state.protected {
            return t!("Nhánh được bảo vệ, chỉ đọc.");
        }
        if state.current_branch {
            return t!("Branch đang checkout; chọn branch khác.");
        }
        if let Some(worktree) = &state.worktree {
            return t!("Branch đang dùng ở worktree: {0}", worktree);
        }
        if id == "branch.delete" && state.merged == Some(false) {
            return t!("Branch chưa merge đầy đủ; không xóa cưỡng bức.");
        }
    }
    if id == "branch.pull" || id == "branch.push" {
        if !state.local_branch {
            return t!("Chọn branch local (L hoặc L/R).");
        }
        if id == "branch.push" && state.protected {
            return t!("Branch được bảo vệ: chỉ xem hoặc pull.");
        }
    }
    if ["tag.create", "compare.mark", "compare.open"].contains(&id) && !state.has_commit {
        return t!("Chưa có commit được chọn.");
    }
    if ["tag.delete", "tag.push"].contains(&id) && !state.has_tags {
        return t!("Commit đang chọn chưa có tag.");
    }
    String::new()
}

/// Actions of `context` whose id, label or key matches `query`.
pub fn context_actions(context: Context, query: &str) -> Vec<&'static Action> {
    let matcher = Matcher::new(query);
    ACTIONS.iter().filter(|action| action.contexts.contains(&context) && matcher.matches(&format!("{} {} {}", action.id, action.label(), action.key))).collect()
}

/// Footer buttons for a screen; `focus` selects the column on Branch and Commit.
pub fn action_buttons(context: Context, focus: usize) -> Vec<(&'static str, String)> {
    let ids: &[&str] = match context {
        Context::Workspace => &[
            "repo.overview",
            "repo.menu",
            "repo.pull",
            "repo.push",
            "repo.pullAll",
            "repo.merge",
            "repo.mergeAll",
            "repo.fetchAll",
            "repo.sync",
            "repo.openFolder",
            "repo.add",
        ],
        Context::Graph if focus == 0 => &[
            "branch.commit",
            "history.workflow",
            "branch.pull",
            "branch.pullAll",
            "branch.push",
            "branch.create",
            "branch.delete",
            "branch.info",
            "repo.openFolder",
        ],
        Context::Graph => &["branch.commit", "tag.create", "tag.delete", "tag.push", "tag.info", "compare.mark", "compare.open", "history.workflow"],
        Context::Settings => {
            &["settings.export", "settings.import", "settings.savePreset", "settings.loadPreset", "settings.keys", "settings.refresh", "settings.language"]
        }
        Context::Workers => &["worker.details"],
        Context::Logs => &["logs.details", "logs.search", "logs.repo", "logs.level", "logs.errors", "logs.session", "logs.live", "logs.storage"],
        Context::Commit if focus == 0 => &["diff.open", "diff.search", "diff.info", "diff.word", "diff.external"],
        Context::Commit => &["diff.search", "diff.info", "diff.word", "diff.external", "graph.next", "graph.previous"],
        _ => &[],
    };
    ids.iter()
        .filter_map(|id| find(id))
        .map(|action| {
            let label = match action.id {
                "repo.openFolder" => text("repo.openFolder.short").to_string(),
                "repo.overview" => text("repo.overview.short").to_string(),
                "repo.menu" => text("repo.menu.short").to_string(),
                "repo.merge" => text("repo.merge.short").to_string(),
                "repo.pull" => "Pull".to_string(),
                "repo.push" => "Push".to_string(),
                _ => action.label().to_string(),
            };
            (action.key, label)
        })
        .collect()
}

fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        // `,` (Settings) and `.` (command menu) work on every page, like `q` and `?`.
        (Some(ch), None) => (ch.is_ascii_alphabetic() || "!@#$%^&*()_+=;:<>?/-".contains(ch)) && !matches!(ch, 'q' | '?'),
        _ => false,
    }
}

/// Custom bindings `{action id: key}`: fixed actions cannot be remapped and no screen may end up
/// with two actions on one key.
pub fn validate_bindings(value: &serde_json::Value) -> Result<BTreeMap<String, String>> {
    let Some(object) = value.as_object() else {
        return Err(Error::refused(t!("Keybindings phải là object action ID → phím.")));
    };
    let mut result = BTreeMap::new();
    for (id, key) in object {
        let fixed = find(id).map(|action| action.group == Group::Navigate || id == "app.quit" || id == "app.commands").unwrap_or(true);
        if fixed {
            return Err(Error::refused(t!("Không thể thay đổi phím cố định hoặc action không tồn tại: {0}", id)));
        }
        match key.as_str() {
            Some(key) if valid_key(key) => {
                result.insert(id.clone(), key.to_string());
            }
            _ => return Err(Error::refused(t!("Phím không hợp lệ: {0}", id))),
        }
    }
    for context in Context::ALL {
        let mut used: BTreeMap<String, &str> = BTreeMap::new();
        for action in context_actions(context, "") {
            let key = result.get(action.id).cloned().unwrap_or_else(|| action.key.to_string());
            if let Some(previous) = used.get(&key) {
                return Err(Error::refused(t!("Trùng phím {0} trong {1}: {2} / {3}", key, context.name(), previous, action.id)));
            }
            used.insert(key, action.id);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn registry_filters_by_context_explains_disabled_writes_and_rejects_conflicts() {
        assert!(context_actions(Context::Workspace, "").iter().any(|action| action.id == "repo.merge"));
        assert!(context_actions(Context::Workspace, "thu muc").iter().any(|action| action.id == "repo.openFolder"));
        let push = find("repo.push").unwrap();
        assert_eq!(disabled_reason(push, &ActionState { has_repo: true, protected: true, ..ActionState::default() }), "Branch được bảo vệ: chỉ xem hoặc pull.");
        assert_eq!(disabled_reason(push, &ActionState { has_repo: true, ..ActionState::default() }), "");
        assert!(validate_bindings(&json!({"repo.add": ";"})).is_ok());
        assert!(validate_bindings(&json!({"app.quit": "x"})).is_err());
        assert!(validate_bindings(&json!({"repo.add": "q"})).is_err());
        // `,` opens Settings and `.` the command menu on every page; neither can be rebound.
        assert!(validate_bindings(&json!({"repo.add": ","})).is_err());
        assert!(validate_bindings(&json!({"repo.add": "."})).is_err());
        assert!(validate_bindings(&json!({"repo.add": "m"})).unwrap_err().to_string().contains("Trùng phím m"));
        assert_eq!(action_buttons(Context::Workspace, 0)[2], ("p", "Pull".to_string()));
        assert_eq!(text("repo.rename"), "Đổi tên hiển thị");
    }

    #[test]
    fn no_screen_has_two_actions_on_one_key() {
        let mut seen: BTreeMap<(&str, &str), &str> = BTreeMap::new();
        for action in ACTIONS {
            for context in action.contexts {
                if let Some(other) = seen.insert((context.name(), action.key), action.id) {
                    panic!("{} and {} share {} on {}", other, action.id, action.key, context.name());
                }
            }
        }
        assert!(context_actions(Context::Workspace, "pull all").iter().any(|action| action.id == "repo.pullAll"));
        assert_eq!(disabled_reason(find("repo.pullAll").unwrap(), &ActionState::default()), "Chưa chọn repository.");
    }
}
