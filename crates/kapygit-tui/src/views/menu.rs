//! Menu entries with a symbol for what they do and their key on the right, as the command menu
//! (Ctrl+P / `.`), the repo menu (`o`) and the pickers draw them.

use crate::render::icons::Glyph;

/// One menu row as the dialog draws it with an icon set. `classic` draws the plain label instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuEntry {
    pub glyph: Option<Glyph>,
    pub label: String,
    /// The key that runs the same command outside the menu, drawn on the right.
    pub shortcut: Option<String>,
    /// Why the command cannot run now; the row is drawn dimmed with it.
    pub note: Option<String>,
    /// Used recently: listed first in the command menu, marked on the right.
    pub recent: bool,
}

/// The symbol for an action of the action table, by its id. Every action has one (a test checks
/// the table), so a command added later needs a line here.
pub fn action_glyph(id: &str) -> Option<Glyph> {
    use Glyph::*;
    Some(match id {
        "page.workspace" | "repo.choose" | "logs.repo" | "worktrees.open" | "submodules.open" => Repo,
        "page.graph" | "graph.all" | "repo.graph" | "tools.stashBranch" | "tools.tagBranch" => Branch,
        "page.stash" | "stash.open" | "tools.saveStash" | "tools.stashQuick" | "tools.stashNew" | "workspace.stash" => Stash,
        "page.tags" | "tags.list" => Tag,
        "page.logs" | "repo.logs" | "repo.allLogs" => Logs,
        "page.settings" | "settings.language" => Settings,
        "branch.create" | "tag.create" | "tools.worktreeAdd" | "tools.tagNew" | "repo.add" => Add,
        "branch.delete" | "tag.delete" | "tools.stashDrop" | "tools.worktreeRemove" | "tools.tagDelete" | "tools.tagDeleteRemote" | "repo.remove" => Remove,
        "branch.rename" | "tools.stashRename" | "repo.edit" | "repo.rename" | "worktree.open" => Edit,
        "branch.info" | "tag.info" | "tools.diff" | "repo.overview" | "repo.info" | "worker.details" | "logs.details" | "logs.storage" | "diff.info" => Info,
        "branch.checkout" => Checkout,
        "branch.commit" | "tools.commit" | "workspace.commit" => Commit,
        "branch.pull" | "branch.pullAll" | "repo.pull" | "repo.pullAll" | "tools.submoduleUpdate" => Pull,
        "branch.push" | "tag.push" | "tools.tagPush" | "repo.push" => Push,
        "repo.fetchAll" | "repo.sync" => Fetch,
        "history.workflow" | "settings.target" | "settings.repoTarget" | "repo.merge" | "repo.mergeChecked" | "repo.mergeAll" | "repo.target" => Merge,
        "compare.mark" => Mark,
        "compare.open" | "tools.tagChanges" | "diff.open" => Diff,
        "history.path" | "reflog.open" => History,
        "history.copy" => Copy,
        "history.pr" | "diff.external" | "tools.editor" | "repo.openFolder" => Open,
        "diff.word" | "graph.mode" | "settings.cache" | "settings.mouse" | "settings.askPush" | "tools.index" | "logs.session" | "logs.live" => Toggle,
        "graph.next" | "repo.attention" | "repo.next" => Next,
        "graph.previous" | "repo.attentionPrevious" | "repo.previous" => Previous,
        "graph.search" | "tools.search" | "repo.search" | "repo.scan" | "logs.search" | "diff.search" | "app.commands" => Search,
        "repo.filter" | "logs.level" | "logs.errors" => Filter,
        "app.diagnostics" | "settings.workers" | "repo.workers" => Workers,
        "app.custom" => Terminal,
        "settings.export" | "settings.savePreset" => Export,
        "settings.import" | "settings.loadPreset" => Import,
        "settings.keys" => Keys,
        "settings.refresh" | "settings.update" | "view.refresh" => Reload,
        "settings.protected" | "repo.abort" => Stop,
        "settings.identity" => Identity,
        "tools.stage" => Stage,
        "tools.unstage" => Unstage,
        "tools.hunk" => Lines,
        "repo.menu" => Lines,
        "tools.conflicts" | "tools.workflow" => Warning,
        "tools.stashApply" | "tools.stashPop" => Apply,
        "tools.discard" | "tools.recover" => Undo,
        "tools.ignore" => Ignore,
        "tools.ours" => Back,
        "tools.theirs" => Go,
        "tools.select" => Select,
        "repo.connection" | "repo.connections" => Connection,
        "app.help" => Help,
        "app.back" => Back,
        "app.quit" => Quit,
        _ => return None,
    })
}

/// Glyphs drawn in red: the command removes or stops something.
pub fn destructive(glyph: Glyph) -> bool {
    matches!(glyph, Glyph::Remove | Glyph::Stop | Glyph::Undo)
}

/// The symbol for a row that runs a git operation (pull choices, commit menu, branch workflow).
pub fn operation_glyph(operation: &kapygit_core::git::operations::GitOperation) -> Glyph {
    use kapygit_core::git::operations::GitOperation as Op;
    match operation {
        Op::StashBranch { .. } => Glyph::Branch,
        Op::Stage { .. } | Op::StageHunk { .. } => Glyph::Stage,
        Op::StageLines { .. } => Glyph::Lines,
        Op::Unstage { .. } => Glyph::Unstage,
        Op::Commit { .. } => Glyph::Commit,
        Op::StashSave { .. } | Op::StashRename { .. } => Glyph::Stash,
        Op::StashApply { .. } | Op::StashPop { .. } => Glyph::Apply,
        Op::StashDrop { .. } | Op::Drop { .. } | Op::WorktreeRemove { .. } => Glyph::Remove,
        Op::CherryPick { .. } => Glyph::Copy,
        Op::Revert { .. } | Op::Reset { .. } | Op::Discard { .. } => Glyph::Undo,
        Op::Rebase { .. } => Glyph::Rebase,
        Op::Merge { .. } | Op::Squash { .. } | Op::Fixup { .. } => Glyph::Merge,
        Op::Continue => Glyph::Next,
        Op::Abort => Glyph::Stop,
        Op::Skip | Op::BisectSkip => Glyph::Skip,
        Op::BisectGood | Op::BisectBad | Op::BisectStart { .. } | Op::BisectReset => Glyph::Bisect,
        Op::WorktreeAdd { .. } => Glyph::Add,
        Op::SubmoduleUpdate { .. } => Glyph::Reload,
        Op::Checkout { .. } => Glyph::Checkout,
        Op::SetUpstream { .. } => Glyph::Remote,
        Op::Reword { .. } => Glyph::Edit,
        Op::MoveUp { .. } => Glyph::Previous,
        Op::MoveDown { .. } => Glyph::Next,
        Op::Ignore { .. } => Glyph::Ignore,
        Op::Resolve { .. } => Glyph::Apply,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_glyph() {
        let missing: Vec<&str> = kapygit_core::actions::ACTIONS.iter().map(|a| a.id).filter(|id| action_glyph(id).is_none()).collect();
        assert!(missing.is_empty(), "actions without a menu glyph: {missing:?}");
    }
}
