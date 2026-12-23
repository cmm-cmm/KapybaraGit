//! Every command of `kapygit ai` and `kapygit mcp`: name, what it changes, parameters. The CLI
//! parser, the MCP tool list and `kapygit ai help` are all generated from [`COMMANDS`].

use serde_json::{Map, Value, json};

/// What a command can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Reads repositories, the configuration or the log.
    Read,
    /// Reads remotes (`ls-remote`, fetch into remote-tracking refs); local branches stay as they are.
    Network,
    /// Changes the workspace configuration only (repository list, names, settings).
    Config,
    /// Replaces the whole workspace (its repositories and settings) with another one.
    Replace,
    /// Changes a repository: branches, HEAD, the work tree, the index or its Git configuration.
    Git,
    /// Sends something to a remote (push).
    Remote,
    /// Replaces the Kapybara Git program itself.
    Program,
}

impl Effect {
    pub fn needs_confirmation(self) -> bool {
        matches!(self, Effect::Replace | Effect::Git | Effect::Remote | Effect::Program)
    }
    pub fn changes(self) -> bool {
        !matches!(self, Effect::Read)
    }
    fn name(self) -> &'static str {
        match self {
            Effect::Read => "read",
            Effect::Network => "network-read",
            Effect::Config => "workspace-config",
            Effect::Replace => "workspace-replace",
            Effect::Git => "repository-write",
            Effect::Remote => "remote-write",
            Effect::Program => "program-update",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    TextList,
    Flag,
    Number,
    /// A JSON object (an operation, or a plan returned by a `*_plan` command).
    Object,
    /// A list of JSON objects (the plans of `merge_plan`).
    Objects,
}

pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub description: &'static str,
}

pub struct Command {
    pub name: &'static str,
    pub group: &'static str,
    pub effect: Effect,
    pub description: &'static str,
    pub params: &'static [Param],
}

const fn param(name: &'static str, kind: Kind, description: &'static str) -> Param {
    Param { name, kind, required: false, description }
}
const fn needed(name: &'static str, kind: Kind, description: &'static str) -> Param {
    Param { name, kind, required: true, description }
}

const REPOS: Param = param(
    "repos",
    Kind::TextList,
    "Repositories: configured path, display name or folder name, or the path of any Git work tree. Empty: every configured repository.",
);
const REPO: Param = param(
    "repo",
    Kind::Text,
    "The repository: configured path, display name or folder name, or any Git work tree. Default: the work tree around the current directory, else the only configured repository.",
);
const CONFIRM: Param = needed("confirm", Kind::Flag, "Must be true. Set it only after showing the user what will change and getting their approval.");
const SHA: Param = needed("sha", Kind::Text, "Commit: full SHA, or any revision Git understands (HEAD~2, a branch or tag name).");
const FILE: Param = needed("file", Kind::Text, "The file: its index in the `files` list of the commit/comparison, or its path.");
const WORD: Param = param("word", Kind::Flag, "Word-level diff instead of line-level.");

const OPERATION_HELP: &str = "The operation, as {\"kind\": …, …}: stage {paths}, unstage {paths}, commit {message, all?, amend?} (all: stage every change first; amend: replace the last commit, refused once it is on its upstream), stash_save {message, mode?} (mode: \"all\" (default, untracked included), \"keep_index\", \"staged\" or {\"paths\": [...]}), stash_branch {id, sha, name}, stash_apply {id, sha}, stash_pop {id, sha}, stash_drop {id, sha} (id and sha from inspect kind=stash), cherry_pick {sha}, revert {sha}, rebase {sha}, merge {sha, from} (from: a local branch or fetched remote branch such as origin/dev that points at sha, e.g. after a diverged transfer_plan; protected branches are refused as sources), squash {sha}, fixup {sha}, continue, abort, skip (a rebase/cherry-pick/revert/merge in progress), bisect_start {good, bad}, bisect_good, bisect_bad, bisect_skip, bisect_reset, worktree_add {location, branch}, worktree_remove {location}, submodule_update {path}, stage_hunk {path, hunk}, stage_lines {path, hunk, first, last} (hunk numbers and lines from the hunks command), checkout {branch} (a local branch, or a fetched remote branch such as origin/x that becomes a local branch tracking it; works from protected branches), set_upstream {branch, upstream} (upstream such as origin/dev, empty to remove it), reword {sha, message, keep_body?} (keep_body: message replaces only the subject line), drop {sha}, move_up {sha}, move_down {sha} (swap with the newer/older neighbour), reset {sha, mode?} (mode: \"soft\" (default) or \"mixed\"; never hard; refused when a removed commit is on the upstream), discard {paths} (puts the changes of these files in a stash instead of deleting them), ignore {path, local?} (untracked file; local: .git/info/exclude instead of .gitignore), resolve {path, side} (side: \"ours\" or \"theirs\" for a conflicted file), stash_rename {id, sha, message}. Rewrites of history (reword of an older commit, drop, moves, squash, fixup) are refused once the commits are on the upstream.";

pub const COMMANDS: &[Command] = &[
    // Workspace.
    Command {
        name: "repos",
        group: "workspace",
        effect: Effect::Read,
        description: "List the repositories of the workspace with their merge target, group, notes, and the last sync, merge and connection results.",
        params: &[],
    },
    Command {
        name: "status",
        group: "workspace",
        effect: Effect::Read,
        description: "Read repositories: checked-out branch, uncommitted changes, operation in progress, remotes, and every local branch with its upstream, ahead/behind counts, whether the merge target already contains it, and whether it is protected.",
        params: &[REPOS],
    },
    Command {
        name: "check",
        group: "workspace",
        effect: Effect::Network,
        description: "Check that the remotes of repositories answer (git ls-remote with a short time limit). The result is saved in the workspace metadata.",
        params: &[REPOS],
    },
    Command {
        name: "fetch",
        group: "workspace",
        effect: Effect::Network,
        description: "Fetch every remote of repositories (git fetch --all --prune). Updates remote-tracking refs only: local branches, HEAD and the work tree do not change.",
        params: &[REPOS],
    },
    Command {
        name: "sync",
        group: "workspace",
        effect: Effect::Git,
        description: "Fetch, then fast-forward local branches to their upstream (and, when enabled in settings, create local branches for remote-only ones). Never resets, rebases or forces; a diverged branch or a dirty tree stops it. Every repository is checked clean before any changes.",
        params: &[REPOS, CONFIRM],
    },
    Command {
        name: "pull_all",
        group: "workspace",
        effect: Effect::Git,
        description: "Pull every remote into local, like u in the Workspace and Branch: fetch all remotes, fast-forward every local branch that trails its upstream and create a local branch for each remote-only one. A branch that cannot move (diverged, used by another worktree, the checked-out branch with changes) is skipped with a reason instead of stopping the rest. Never merges, rebases, resets or forces.",
        params: &[REPOS, CONFIRM],
    },
    Command {
        name: "merge_plan",
        group: "workspace",
        effect: Effect::Read,
        description: "Preview merging local branches into the merge target of repositories, without changing anything. By default every branch with commits the target lacks (protected branches and the target excluded). Returns `plans` (exact SHAs) for merge_apply and a `preview` to show the user; a source Git predicts will conflict lists the files in `conflicts`. Does not fetch: run sync first to merge the latest remote state.",
        params: &[
            REPOS,
            param("target", Kind::Text, "Merge target for every repository. Default: each repository's configured target."),
            param("branches", Kind::TextList, "Only these source branches. Default: every branch with new commits."),
            param(
                "selection",
                Kind::Flag,
                "Use what the user picked in the TUI (see `selection`): the checked repositories and the branches selected in each.",
            ),
        ],
    },
    Command {
        name: "merge_apply",
        group: "workspace",
        effect: Effect::Git,
        description: "Run the plans of merge_plan after the user approved the preview: checks again that no branch moved, every tree is clean and nothing is protected, then merges each source SHA into its target. By default a conflict stops the batch (merges already done are kept); with on_conflict skip_repo that merge is aborted, the repository keeps its earlier merges and the batch goes on, and `skipped` lists what was left out. Returns to the branch that was checked out when that setting is on. Never pushes.",
        params: &[
            needed("plans", Kind::Objects, "The `plans` returned by merge_plan, unchanged."),
            param(
                "on_conflict",
                Kind::Text,
                "stop (default): a conflict stops the batch. skip_repo: abort that merge, skip the rest of that repository and go on.",
            ),
            CONFIRM,
        ],
    },
    Command {
        name: "merge_abort",
        group: "workspace",
        effect: Effect::Git,
        description: "Abort the merge in progress in a repository after a conflict (git merge --abort).",
        params: &[REPO, CONFIRM],
    },
    Command {
        name: "logs",
        group: "workspace",
        effect: Effect::Read,
        description: "Read the activity log (the entries of the Logs page), newest last.",
        params: &[
            param("repo", Kind::Text, "Only entries of this repository."),
            param("level", Kind::Text, "info, success or error."),
            param("query", Kind::Text, "Only entries whose text contains this."),
            param("limit", Kind::Number, "How many of the newest entries (default 50, at most 500)."),
        ],
    },
    Command {
        name: "repo_add",
        group: "workspace",
        effect: Effect::Config,
        description: "Add repositories to the workspace: work tree paths, and every repository found under `scan` directories. Nothing in the repositories changes.",
        params: &[
            param("paths", Kind::TextList, "Paths inside Git work trees (the work tree root is added)."),
            param("scan", Kind::TextList, "Directories to search for repositories."),
        ],
    },
    Command {
        name: "repo_remove",
        group: "workspace",
        effect: Effect::Config,
        description: "Remove repositories from the workspace. The repositories and their files stay on disk.",
        params: &[needed("repos", Kind::TextList, "The repositories to remove.")],
    },
    Command {
        name: "repo_edit",
        group: "workspace",
        effect: Effect::Config,
        description: "Change how the workspace shows a repository: display name, notes, group, and its own merge target.",
        params: &[
            REPO,
            param("name", Kind::Text, "Display name; empty restores the folder name."),
            param("notes", Kind::Text, "Free-form notes; empty clears them."),
            param("group", Kind::Text, "Group used by the Workspace filter; empty clears it."),
            param("target", Kind::Text, "Merge target of this repository; empty inherits the workspace target."),
        ],
    },
    Command {
        name: "selection",
        group: "workspace",
        effect: Effect::Read,
        description: "What the user picked in the TUI's Workspace: the repositories checked for Merge checked and the source branches selected in each (saved by the TUI as it changes).",
        params: &[REPOS],
    },
    Command {
        name: "workspace_export",
        group: "workspace",
        effect: Effect::Config,
        description: "Export the workspace (repositories, names, notes, groups, targets, settings; never connection results) to a JSON bundle, like Settings → x.",
        params: &[needed("file", Kind::Text, "Where to write the bundle.")],
    },
    Command {
        name: "workspace_import",
        group: "workspace",
        effect: Effect::Replace,
        description: "Replace the workspace with an exported bundle, like Settings → I. Every repository in it must exist on this machine.",
        params: &[needed("file", Kind::Text, "The bundle to read."), CONFIRM],
    },
    Command {
        name: "presets",
        group: "workspace",
        effect: Effect::Read,
        description: "The saved workspace presets with their repositories and target.",
        params: &[],
    },
    Command {
        name: "preset_save",
        group: "workspace",
        effect: Effect::Config,
        description: "Save the current workspace as a named preset (Settings → s); an existing preset of that name is replaced.",
        params: &[needed("name", Kind::Text, "Preset name, 1–80 characters.")],
    },
    Command {
        name: "preset_load",
        group: "workspace",
        effect: Effect::Replace,
        description: "Replace the workspace with a saved preset (Settings → l).",
        params: &[needed("name", Kind::Text, "The preset."), CONFIRM],
    },
    Command {
        name: "keybindings",
        group: "workspace",
        effect: Effect::Read,
        description: "Every TUI action with its default key, its current key, label and screens, and which ones can be remapped.",
        params: &[],
    },
    Command {
        name: "keybindings_set",
        group: "workspace",
        effect: Effect::Config,
        description: "Remap TUI keys (Settings → K): an object of action id → key; an empty key restores the default. Validated like the configuration.",
        params: &[needed("bindings", Kind::Object, "Action id → key, e.g. {\"repo.merge\": \"M\"}; \"\" restores the default.")],
    },
    Command { name: "settings", group: "workspace", effect: Effect::Read, description: "Read every application setting with its current value.", params: &[] },
    Command {
        name: "settings_set",
        group: "workspace",
        effect: Effect::Config,
        description: "Change application settings (the Settings page). Only the given ones change; the result is validated like the configuration file.",
        params: &[
            param("target", Kind::Text, "Default merge target branch."),
            param("protected_branches", Kind::TextList, "Extra protected branches (main and master always are)."),
            param("workers", Kind::Number, "Session workers, 1–4."),
            param("return_after_merge", Kind::Flag, "Return to the previous branch after a merge."),
            param("import_remote_branches", Kind::Flag, "Sync creates local branches for remote-only ones."),
            param("auto_select_new_branches", Kind::Flag, "Pick new branches automatically in the Workspace."),
            param("ask_push_after_merge_all", Kind::Flag, "Offer to push merge targets after Merge all."),
            param("cache_enabled", Kind::Flag, "Keep a status cache between runs."),
            param("mouse_enabled", Kind::Flag, "Mouse in the TUI."),
            param("language", Kind::Text, "vi or en."),
            param("icons", Kind::Text, "unicode, nerd, ascii or classic."),
            param("theme", Kind::Text, "Color theme (dark, light, contrast, soft, warm)."),
            param("refresh_seconds", Kind::Number, "Periodic refresh in seconds (0 turns it off)."),
            param("auto_fetch_seconds", Kind::Number, "Automatic fetch in seconds (0 turns it off)."),
            param("check_updates", Kind::Flag, "Look for a new version of Kapybara Git once a day while the TUI runs."),
        ],
    },
    Command {
        name: "update_plan",
        group: "workspace",
        effect: Effect::Network,
        description: "Is a newer version of Kapybara Git itself released, and how would this copy be updated? Returns the running and the latest version, how this copy was installed, the command, and `automatic`: true when update_apply can do it, false when the user has to run `command` themselves. Changes nothing.",
        params: &[],
    },
    Command {
        name: "update_apply",
        group: "workspace",
        effect: Effect::Program,
        description: "Update Kapybara Git itself to the `latest` version of update_plan after the user approved it: npm install --global for an npm copy, or the release archive checked against its SHA-256. Refused when update_plan says automatic: false or a different version is out by now. This server and open TUIs keep running the old version until they restart.",
        params: &[needed("version", Kind::Text, "The `latest` version returned by update_plan, which the user approved."), CONFIRM],
    },
    // History and inspection (read-only, like the Branch page).
    Command {
        name: "branches",
        group: "history",
        effect: Effect::Read,
        description: "Local and remote branches of a repository with upstream, ahead/behind, the worktree that has each checked out, and whether the current branch contains them.",
        params: &[REPO],
    },
    Command {
        name: "graph",
        group: "history",
        effect: Effect::Read,
        description: "The commit history of a repository (all branches, or one ref / one file): commits with parents, author, date, decorations and subject, plus tags. `lanes` adds the drawn graph lines.",
        params: &[
            REPO,
            param("ref", Kind::Text, "Only history reachable from this ref."),
            param("path", Kind::Text, "Only commits that touch this file."),
            param("limit", Kind::Number, "Commits to read (default 100, at most 2000)."),
            param("lanes", Kind::Flag, "Include the graph lines as drawn in the Branch page."),
        ],
    },
    Command {
        name: "commit",
        group: "history",
        effect: Effect::Read,
        description: "One commit: author, date, parents, full message and the changed files.",
        params: &[REPO, SHA],
    },
    Command {
        name: "diff",
        group: "history",
        effect: Effect::Read,
        description: "The diff of one file in a commit, line by line with line numbers.",
        params: &[REPO, SHA, FILE, WORD],
    },
    Command {
        name: "compare",
        group: "history",
        effect: Effect::Read,
        description: "Compare two refs: the files that differ between them (like the Branch page's compare).",
        params: &[REPO, needed("from", Kind::Text, "Base revision."), needed("to", Kind::Text, "Revision compared with the base.")],
    },
    Command {
        name: "compare_diff",
        group: "history",
        effect: Effect::Read,
        description: "The diff of one file between two refs.",
        params: &[REPO, needed("from", Kind::Text, "Base revision."), needed("to", Kind::Text, "Compared revision."), FILE, WORD],
    },
    Command {
        name: "inspect",
        group: "history",
        effect: Effect::Read,
        description: "List one kind of repository state: tags, working (changed, staged and untracked files), stash, reflog, worktrees, submodules or conflicts.",
        params: &[REPO, needed("kind", Kind::Text, "tags, working, stash, reflog, worktrees, submodules or conflicts.")],
    },
    Command {
        name: "inspect_diff",
        group: "history",
        effect: Effect::Read,
        description: "The diff behind one item of inspect: a working-tree or conflicted file (staged or not) or a stash entry; for a tag or reflog item, the commit it points at.",
        params: &[
            REPO,
            needed("kind", Kind::Text, "The kind given to inspect."),
            needed("id", Kind::Text, "The item's `id` from inspect."),
            param("sha", Kind::Text, "The item's `sha`, when it has one."),
            param("staged", Kind::Flag, "For a working-tree file: the staged diff."),
        ],
    },
    Command {
        name: "hunks",
        group: "history",
        effect: Effect::Read,
        description: "The unstaged hunks of one file, numbered for operation stage_hunk / stage_lines.",
        params: &[REPO, needed("path", Kind::Text, "File path in the work tree.")],
    },
    Command {
        name: "identity",
        group: "history",
        effect: Effect::Read,
        description: "Git identity (user.name, user.email): global, local to a repository, and effective, with where each comes from.",
        params: &[REPO],
    },
    Command {
        name: "custom_commands",
        group: "history",
        effect: Effect::Read,
        description: "The read-only custom Git commands configured for the TUI.",
        params: &[],
    },
    Command {
        name: "custom_run",
        group: "history",
        effect: Effect::Read,
        description: "Run one configured custom command (only read-only Git: status, log, show, diff, branch) and return its output.",
        params: &[
            REPO,
            needed("name", Kind::Text, "The command's name from custom_commands."),
            param("sha", Kind::Text, "Value for {sha}."),
            param("branch", Kind::Text, "Value for {branch}."),
            param("path", Kind::Text, "Value for {path}."),
        ],
    },
    Command {
        name: "pull_request_url",
        group: "history",
        effect: Effect::Read,
        description: "The GitHub page that opens a pull request for a branch, when origin is on github.com.",
        params: &[REPO, needed("branch", Kind::Text, "The branch.")],
    },
    // Changes to one repository.
    Command {
        name: "branch_create",
        group: "changes",
        effect: Effect::Git,
        description: "Create a local branch at a commit (no checkout, no upstream). Protected names are refused.",
        params: &[
            REPO,
            needed("name", Kind::Text, "New branch name, e.g. feature/login."),
            param("from", Kind::Text, "Start revision (default HEAD)."),
            CONFIRM,
        ],
    },
    Command {
        name: "branch_delete",
        group: "changes",
        effect: Effect::Git,
        description: "Delete a local branch safely (git branch --delete: refused when not fully merged or checked out). Never forced.",
        params: &[
            REPO,
            needed("name", Kind::Text, "The branch."),
            param("sha", Kind::Text, "Expected tip (refuses if the branch moved). Default: its current tip."),
            CONFIRM,
        ],
    },
    Command {
        name: "branch_rename",
        group: "changes",
        effect: Effect::Git,
        description: "Rename a local branch. Protected branches are refused.",
        params: &[
            REPO,
            needed("name", Kind::Text, "Current name."),
            needed("new_name", Kind::Text, "New name."),
            param("sha", Kind::Text, "Expected tip. Default: its current tip."),
            CONFIRM,
        ],
    },
    Command {
        name: "tag_create",
        group: "changes",
        effect: Effect::Git,
        description: "Create a tag at a commit: annotated with a message, lightweight without one. Never signed or pushed.",
        params: &[
            REPO,
            needed("name", Kind::Text, "Tag name, e.g. v1.2.0."),
            param("from", Kind::Text, "Revision to tag (default HEAD)."),
            param("message", Kind::Text, "Message of an annotated tag."),
            CONFIRM,
        ],
    },
    Command {
        name: "tag_delete",
        group: "changes",
        effect: Effect::Git,
        description: "Delete a local tag (compare-and-delete: refused if it changed).",
        params: &[REPO, needed("name", Kind::Text, "The tag."), param("object_sha", Kind::Text, "Expected tag object. Default: its current value."), CONFIRM],
    },
    Command {
        name: "tag_push",
        group: "changes",
        effect: Effect::Remote,
        description: "Push one tag to a remote. Never force, never pushes branches or other tags.",
        params: &[
            REPO,
            needed("name", Kind::Text, "The tag."),
            needed("remote", Kind::Text, "Remote name."),
            param("object_sha", Kind::Text, "Expected tag object. Default: its current value."),
            CONFIRM,
        ],
    },
    Command {
        name: "tag_changes",
        group: "changes",
        effect: Effect::Read,
        description: "The commits of a tag since an earlier one (release notes), newest first, at most 300; like c on the Tag tab, where the earlier tag is the next one down the version order. Without previous: the tag's whole history.",
        params: &[REPO, needed("name", Kind::Text, "The tag."), param("previous", Kind::Text, "The earlier tag.")],
    },
    Command {
        name: "tag_remote_status",
        group: "changes",
        effect: Effect::Network,
        description: "Which remotes have which tags (git ls-remote --tags per remote): name → object for each remote, or that remote's error. Compare with the local tags of inspect kind=tags to see what is local only or differs.",
        params: &[REPO],
    },
    Command {
        name: "tag_delete_remote",
        group: "changes",
        effect: Effect::Remote,
        description: "Delete one tag on a remote, like X on the Tags page. Refused unless the remote tag is still the local tag object (force-with-lease); never touches branches or other tags. The local tag stays.",
        params: &[
            REPO,
            needed("name", Kind::Text, "The tag."),
            needed("remote", Kind::Text, "Remote name."),
            param("object_sha", Kind::Text, "Expected tag object. Default: its current value."),
            CONFIRM,
        ],
    },
    Command {
        name: "pull",
        group: "changes",
        effect: Effect::Git,
        description: "Pull one local branch (default: the checked-out one) like p in the Workspace: fetch its upstream and fast-forward it at once. Nothing to bring in reports upToDate. A diverged branch is not touched: the answer gives ahead/behind and remoteSha for operation_plan rebase {sha} or merge {sha, from} on the checked-out branch.",
        params: &[REPO, param("branch", Kind::Text, "Local branch. Default: the checked-out one."), CONFIRM],
    },
    Command {
        name: "commit_suggest",
        group: "changes",
        effect: Effect::Read,
        description: "What the commit prompt offers: a whole suggested subject (branch prefix or a conventional type the files imply, a verb, what changed), the prefix alone, the recent subjects of HEAD, the subject length limit, whether anything is staged, and the files the commit takes with their line counts (leftOut: changes a staged commit leaves out; conflicts: files to resolve first).",
        params: &[REPO],
    },
    Command {
        name: "commit_push_plan",
        group: "changes",
        effect: Effect::Read,
        description: "Preview Commit & Push like the working tree's c menu: the commit (staged content, or everything with all) and the push of the checked-out branch to its upstream, else the only remote or origin. Returns a `plan` for commit_push_apply and a `preview` to show the user; one approval covers both.",
        params: &[REPO, needed("message", Kind::Text, "Commit message."), param("all", Kind::Flag, "Stage every change first (git add -A).")],
    },
    Command {
        name: "commit_push_apply",
        group: "changes",
        effect: Effect::Remote,
        description: "Run a plan of commit_push_plan after the user approved it: commit, then push the new commit only to the confirmed remote, branch and URL (planned again for the new HEAD; refused if it changed). A failed push keeps the commit and says so. Never forces.",
        params: &[needed("plan", Kind::Object, "The `plan` returned by commit_push_plan, unchanged."), CONFIRM],
    },
    Command {
        name: "transfer_plan",
        group: "changes",
        effect: Effect::Network,
        description: "Preview pulling (fast-forward only) or pushing one local branch, like p/P in the Workspace and Branch. Fetches the remote branch to compare. Returns a `plan` for transfer_apply and a `preview` to show the user. A pull plan with both `ahead` and `behind` above zero diverged and cannot be applied: offer operation_plan rebase {sha: remoteSha} or merge {sha: remoteSha, from} on the checked-out branch instead.",
        params: &[
            REPO,
            needed("direction", Kind::Text, "pull or push."),
            needed("branch", Kind::Text, "Local branch."),
            param("remote", Kind::Text, "Remote for a branch without upstream (push)."),
        ],
    },
    Command {
        name: "transfer_apply",
        group: "changes",
        effect: Effect::Remote,
        description: "Run a plan of transfer_plan after the user approved it. Refused when the branch, its upstream or the remote changed since. Pull only fast-forwards; push never forces.",
        params: &[needed("plan", Kind::Object, "The `plan` returned by transfer_plan, unchanged."), CONFIRM],
    },
    Command {
        name: "operation_plan",
        group: "changes",
        effect: Effect::Read,
        description: "Preview a working-tree or history operation on the checked-out branch (stage, commit, stash, cherry-pick, revert, rebase, squash/fixup, continue/abort/skip, bisect, worktrees, submodules, staging hunks). Returns a `plan` for operation_apply and a `preview` to show the user. The checked-out branch must not be protected.",
        params: &[REPO, needed("operation", Kind::Object, OPERATION_HELP)],
    },
    Command {
        name: "operation_apply",
        group: "changes",
        effect: Effect::Git,
        description: "Run a plan of operation_plan after the user approved it. Refused when HEAD, the branch, the index, the work tree or the stash changed since the preview.",
        params: &[needed("plan", Kind::Object, "The `plan` returned by operation_plan, unchanged."), CONFIRM],
    },
    Command {
        name: "identity_inherit",
        group: "changes",
        effect: Effect::Git,
        description: "Remove the local user.name and user.email of a repository so it uses the global identity.",
        params: &[REPO, CONFIRM],
    },
    Command {
        name: "identity_set",
        group: "changes",
        effect: Effect::Git,
        description: "Set user.name or user.email in the global Git configuration or in one repository.",
        params: &[
            needed("scope", Kind::Text, "global or local."),
            needed("key", Kind::Text, "name or email."),
            needed("value", Kind::Text, "The new value."),
            param("repo", Kind::Text, "The repository, for scope local."),
            CONFIRM,
        ],
    },
];

pub fn find(name: &str) -> Option<&'static Command> {
    let wanted = name.replace('-', "_");
    COMMANDS.iter().find(|command| command.name == wanted)
}

pub fn schema(command: &Command) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for param in command.params {
        let mut schema = match param.kind {
            Kind::Text => json!({"type": "string"}),
            Kind::TextList => json!({"type": "array", "items": {"type": "string"}}),
            Kind::Flag => json!({"type": "boolean"}),
            Kind::Number => json!({"type": "integer", "minimum": 0}),
            Kind::Object => json!({"type": "object"}),
            Kind::Objects => json!({"type": "array", "items": {"type": "object"}}),
        };
        schema["description"] = json!(param.description);
        if param.name == "confirm" {
            schema["const"] = json!(true);
        }
        properties.insert(param.name.to_string(), schema);
        if param.required {
            required.push(param.name);
        }
    }
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// One command for `kapygit ai help <command>`.
pub fn describe(command: &Command) -> Value {
    json!({
        "name": command.name.replace('_', "-"),
        "tool": command.name,
        "group": command.group,
        "effect": command.effect.name(),
        "needsConfirmation": command.effect.needs_confirmation(),
        "description": command.description,
        "parameters": schema(command),
    })
}

/// Every command, for `kapygit ai help`.
pub fn help() -> Value {
    json!({
        "usage": "kapygit ai <command> [--<parameter> value]... [--repo R] [--yes] [--json '{…}'] [--config FILE] [--lang vi|en] [--compact]",
        "options": "Parameter names take dashes on the command line (--new-name x). Lists repeat (--repo a --repo b); flags are --word, --no-word or --word true|false; objects and plans take JSON text, a file or - for stdin. Words after the command are repositories. `kapygit ai help <command>` shows one command.",
        "output": "One JSON object: {ok, command, data} or {ok: false, command, error: {kind, message}, data?}. Exit code 0 ok, 1 refused or failed, 2 usage or missing confirmation.",
        "errorKinds": ["usage", "confirmation_required", "refused", "git", "io", "git_unavailable", "internal"],
        "effects": {
            "read": "never changes anything",
            "network-read": "contacts remotes; local branches unchanged",
            "workspace-config": "changes the Kapybara Git configuration only",
            "repository-write": "changes a repository; needs --yes",
            "remote-write": "pushes; needs --yes",
            "program-update": "replaces the Kapybara Git program itself; needs --yes",
        },
        "workflows": {
            "merge": ["status", "sync --yes (optional: latest remote state)", "merge-plan > plan.json; show data.preview", "merge-apply --plans plan.json --yes after approval"],
            "pull or push one branch": ["transfer-plan --direction pull --branch B > plan.json; show data.preview", "transfer-apply --plan plan.json --yes after approval"],
            "stage and commit": ["inspect --kind working", "operation-plan --operation '{\"kind\":\"stage\",\"paths\":[…]}' > plan.json", "operation-apply --plan plan.json --yes", "operation-plan --operation '{\"kind\":\"commit\",\"message\":\"…\"}' > plan.json", "operation-apply --plan plan.json --yes"],
        },
        "mcp": "kapygit mcp serves the same commands as MCP tools over stdio (tool names use underscores).",
        "commands": COMMANDS.iter().map(describe).collect::<Vec<_>>(),
    })
}

/// One MCP tool.
pub fn tool(command: &Command) -> Value {
    json!({
        "name": command.name,
        "title": command.name.replace('_', " "),
        "description": command.description,
        "inputSchema": schema(command),
        "annotations": {
            "readOnlyHint": matches!(command.effect, Effect::Read),
            "destructiveHint": command.effect.needs_confirmation(),
            "idempotentHint": matches!(command.effect, Effect::Read | Effect::Network),
            "openWorldHint": matches!(command.effect, Effect::Network | Effect::Remote | Effect::Program) || command.name == "sync",
        },
    })
}
