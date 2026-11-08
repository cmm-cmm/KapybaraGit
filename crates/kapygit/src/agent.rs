//! Commands for AI agents and scripts.
//!
//! - `kapygit ai <command> [options]` runs one command without a terminal and prints one JSON
//!   object: `{"ok": true, "command": …, "data": …}` or `{"ok": false, "command": …, "error":
//!   {"kind": …, "message": …}}`. Exit code 0 on success, 1 when Git or a safeguard refused, 2 for
//!   a usage error.
//! - `kapygit mcp` serves the same commands as tools of a Model Context Protocol server over
//!   stdio (newline-delimited JSON-RPC 2.0), for Claude and other MCP clients.
//!
//! The safeguards of the TUI hold here too. Reads never change a repository. `sync`,
//! `merge_apply` and `merge_abort` change local branches, so they refuse to run without an
//! explicit confirmation (`--yes`, or `"confirm": true`). A merge always goes through a preview
//! first: `merge_plan` records the exact SHAs it showed, and `merge_apply` takes that plan and
//! refuses it when any branch moved, the tree is dirty or a branch is protected. Nothing pushes.

use kapygit_core::config::{Config, config_file, load_config, merge_target, repo_name, update_config_file, update_repo_info};
use kapygit_core::git::runtime::{GitAvailability, note_git_version, probe_git};
use kapygit_core::git::status::{is_protected_branch, protected_branch_names};
use kapygit_core::git::{self, MergePlan, same_path};
use kapygit_core::journal::{Journal, Level, LogContext, LogFilter, journal_path};
use kapygit_core::t;
use kapygit_core::time::now_iso;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One parameter of a command, as the MCP input schema and `help` describe it.
struct Param {
    name: &'static str,
    kind: Kind,
    description: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    TextList,
    Flag,
    Number,
    Plans,
}

struct Command {
    name: &'static str,
    description: &'static str,
    /// Changes a repository or its local branches (needs a confirmation).
    writes: bool,
    /// Talks to remotes.
    network: bool,
    params: &'static [Param],
}

const REPOS: Param = Param {
    name: "repos",
    kind: Kind::TextList,
    description: "Repositories to use: configured path, display name or folder name, or the path of any Git work tree. Empty: every configured repository.",
};
const CONFIRM: Param =
    Param { name: "confirm", kind: Kind::Flag, description: "Must be true. Only set it after showing the user what will change and getting their approval." };

const COMMANDS: &[Command] = &[
    Command {
        name: "repos",
        description: "List the repositories of the Kapybara Git workspace with their merge target, group, notes and last sync/merge/connection results. Read-only.",
        writes: false,
        network: false,
        params: &[],
    },
    Command {
        name: "status",
        description: "Read each repository: checked-out branch, uncommitted changes, operation in progress, remotes, and every local branch with its upstream, ahead/behind counts, whether the merge target already contains it, and whether it is protected. Read-only.",
        writes: false,
        network: false,
        params: &[REPOS],
    },
    Command {
        name: "check",
        description: "Check that the remotes of each repository answer (git ls-remote with a short time limit). Read-only for the repository; the result is saved in the workspace metadata.",
        writes: false,
        network: true,
        params: &[REPOS],
    },
    Command {
        name: "fetch",
        description: "Fetch every remote of each repository (git fetch --all --prune). Updates remote-tracking refs only: local branches, HEAD and the work tree do not change.",
        writes: false,
        network: true,
        params: &[REPOS],
    },
    Command {
        name: "sync",
        description: "Fetch, then fast-forward local branches to their upstream (and, when enabled in settings, create local branches for remote-only ones). Never resets, rebases or forces; a diverged branch or a dirty tree stops it. Every repository is checked clean before any changes. Needs confirm: true.",
        writes: true,
        network: true,
        params: &[REPOS, CONFIRM],
    },
    Command {
        name: "merge_plan",
        description: "Preview a merge of local branches into the merge target of each repository, without changing anything. By default every branch with commits the target lacks (protected branches and the target itself excluded). Returns the plans (exact SHAs) to pass to merge_apply and a readable preview to show the user. Does not fetch: run sync first to merge the latest remote state.",
        writes: false,
        network: false,
        params: &[
            REPOS,
            Param { name: "target", kind: Kind::Text, description: "Merge target branch for every repository. Default: each repository's configured target." },
            Param { name: "branches", kind: Kind::TextList, description: "Only these source branches (by name). Default: every branch with new commits." },
        ],
    },
    Command {
        name: "merge_apply",
        description: "Run plans from merge_plan: checks again that no branch moved, the tree is clean and nothing is protected, then merges each source SHA into its target (a conflict stops the batch; merges already done are kept). Returns to the previously checked-out branch when that setting is on. Never pushes. Needs confirm: true, after the user approved the preview.",
        writes: true,
        network: false,
        params: &[Param { name: "plans", kind: Kind::Plans, description: "The plans array returned by merge_plan, unchanged." }, CONFIRM],
    },
    Command {
        name: "merge_abort",
        description: "Abort the merge in progress (after a conflict) in one repository: git merge --abort. Needs confirm: true.",
        writes: true,
        network: false,
        params: &[Param { name: "repo", kind: Kind::Text, description: "The repository with the merge in progress." }, CONFIRM],
    },
    Command {
        name: "logs",
        description: "Read the Kapybara Git activity log (the same entries as the Logs page), newest last. Read-only.",
        writes: false,
        network: false,
        params: &[
            Param { name: "repo", kind: Kind::Text, description: "Only entries of this repository." },
            Param { name: "level", kind: Kind::Text, description: "info, success or error." },
            Param { name: "query", kind: Kind::Text, description: "Only entries whose text contains this." },
            Param { name: "limit", kind: Kind::Number, description: "How many of the newest entries (default 50, at most 500)." },
        ],
    },
];

fn command(name: &str) -> Option<&'static Command> {
    let wanted = name.replace('-', "_");
    COMMANDS.iter().find(|command| command.name == wanted)
}

/// Why a command did not complete.
#[derive(Debug)]
pub struct Failure {
    kind: &'static str,
    message: String,
    data: Option<Value>,
}

impl Failure {
    fn new(kind: &'static str, message: impl Into<String>) -> Failure {
        Failure { kind, message: message.into(), data: None }
    }
    fn with(mut self, data: Value) -> Failure {
        self.data = Some(data);
        self
    }
    fn usage(message: impl Into<String>) -> Failure {
        Failure::new("usage", message)
    }
}

impl From<kapygit_core::Error> for Failure {
    fn from(error: kapygit_core::Error) -> Failure {
        let kind = match error {
            kapygit_core::Error::Git { .. } => "git",
            kapygit_core::Error::Refused(_) => "refused",
            kapygit_core::Error::Io(_) => "io",
        };
        Failure::new(kind, error.to_string())
    }
}

type Outcome = Result<Value, Failure>;

/// The configuration file and the activity log shared with the TUI.
pub struct Session {
    file: PathBuf,
    journal: Journal,
    git_ready: Option<Result<(), String>>,
}

impl Session {
    pub fn new(file: PathBuf) -> Session {
        let mut journal = Journal::new(journal_path(&file));
        let _ = journal.load();
        Session { file, journal, git_ready: None }
    }

    /// The configuration as it is on disk now (the TUI may have changed it).
    fn config(&self) -> Result<Config, Failure> {
        load_config(&self.file).map_err(Failure::from)
    }

    fn save(&self, change: impl FnOnce(&Config) -> kapygit_core::Result<Config>) {
        let memory = load_config(&self.file).unwrap_or_else(|_| Config::empty());
        if let Err(error) = update_config_file(&self.file, &memory, None, change) {
            self.journal.set_error(&error.to_string());
        }
    }

    fn log(&mut self, message: &str, action: &str, repo: Option<&str>, level: Level) {
        let mut context = LogContext::action(action).level(level);
        if let Some(repo) = repo {
            context = context.repo(repo);
        }
        self.journal.append(message, context);
    }

    fn require_git(&mut self) -> Result<(), Failure> {
        let ready = self.git_ready.get_or_insert_with(|| match probe_git(Duration::from_secs(5)) {
            GitAvailability::Ready(version) => {
                note_git_version(&version);
                Ok(())
            }
            GitAvailability::Missing(message) | GitAvailability::Unavailable(message) => Err(message),
        });
        ready.clone().map_err(|message| Failure::new("git_unavailable", message))
    }

    /// Runs `name` with `params` (a JSON object) and returns the response envelope.
    pub fn call(&mut self, name: &str, params: &Value) -> Value {
        let Some(found) = command(name) else {
            return envelope(name, Err(Failure::usage(t!("Không có lệnh {0}. Xem `kapygit ai help`.", name))));
        };
        let result = self.require_git().and_then(|_| self.run(found, params));
        if let Err(failure) = &result {
            if found.writes && failure.kind != "confirmation_required" {
                self.log(&failure.message, &format!("ai.{}", found.name), None, Level::Error);
            }
        }
        self.journal.flush();
        envelope(found.name, result)
    }

    fn run(&mut self, found: &Command, params: &Value) -> Outcome {
        let known: HashSet<&str> = found.params.iter().map(|param| param.name).collect();
        if let Some(object) = params.as_object() {
            // `confirm` on a read is harmless (the CLI's `--yes` on any command).
            if let Some(unknown) = object.keys().find(|key| !known.contains(key.as_str()) && *key != "confirm") {
                return Err(Failure::usage(t!("Lệnh {0} không có tham số {1}.", found.name, unknown)));
            }
        } else if !params.is_null() {
            return Err(Failure::usage(t!("Tham số phải là một object JSON.")));
        }
        if found.writes && params.get("confirm").and_then(Value::as_bool) != Some(true) {
            return Err(Failure::new(
                "confirmation_required",
                t!("{0} thay đổi nhánh local. Cho người dùng xem thay đổi, rồi chạy lại với --yes (MCP: \"confirm\": true).", found.name),
            ));
        }
        match found.name {
            "repos" => self.repos(),
            "status" => self.status(params),
            "check" => self.check(params),
            "fetch" => self.fetch(params),
            "sync" => self.sync(params),
            "merge_plan" => self.merge_plan(params),
            "merge_apply" => self.merge_apply(params),
            "merge_abort" => self.merge_abort(params),
            "logs" => self.logs(params),
            _ => unreachable!("every command has a handler"),
        }
    }

    fn repos(&self) -> Outcome {
        let config = self.config()?;
        let repos: Vec<Value> = config
            .repos
            .iter()
            .map(|root| {
                let info = config.metadata.as_ref().and_then(|m| m.get(root));
                json!({
                    "path": root,
                    "name": repo_name(&config, root),
                    "target": merge_target(&config, Some(root)),
                    "group": info.and_then(|i| i.group.clone()),
                    "notes": info.map(|i| i.notes.clone()).filter(|n| !n.is_empty()),
                    "exists": Path::new(root).is_dir(),
                    "lastSyncAt": info.and_then(|i| i.last_sync_at.clone()),
                    "lastMergeAt": info.and_then(|i| i.last_merge_at.clone()),
                    "connection": info.and_then(|i| i.connection.clone()),
                })
            })
            .collect();
        Ok(json!({
            "configFile": self.file,
            "target": config.target,
            "protectedBranches": protected_branch_names(&config.protected()),
            "returnAfterMerge": config.return_after_merge != Some(false),
            "importRemoteBranches": config.import_remote_branches != Some(false),
            "repos": repos,
        }))
    }

    fn status(&self, params: &Value) -> Outcome {
        let config = self.config()?;
        let protected = config.protected();
        let roots = resolve(&config, &texts(params, "repos")?)?;
        let repos: Vec<Value> = roots
            .iter()
            .map(|root| {
                let target = merge_target(&config, Some(root));
                match git::status_for_display(Path::new(root), Some(&target)) {
                    Ok(state) => {
                        let branches: Vec<Value> = state
                            .branches
                            .iter()
                            .map(|branch| {
                                json!({
                                    "name": branch.name, "sha": branch.sha, "current": branch.current,
                                    "upstream": (!branch.upstream.is_empty()).then_some(&branch.upstream),
                                    "ahead": branch.ahead, "behind": branch.behind,
                                    "inTarget": branch.merged,
                                    "protected": is_protected_branch(&branch.name, &protected),
                                })
                            })
                            .collect();
                        json!({
                            "path": root, "name": repo_name(&config, root), "target": target,
                            "branch": state.branch, "uncommittedChanges": state.dirty,
                            "operation": (!state.operation.is_empty()).then_some(&state.operation),
                            "remotes": state.remotes,
                            "targetExists": state.branches.iter().any(|b| b.name == target),
                            "branchesWithNewCommits": state.branches.iter().filter(|b| !b.merged && b.name != target && !is_protected_branch(&b.name, &protected)).count(),
                            "branches": branches,
                        })
                    }
                    Err(error) => json!({"path": root, "name": repo_name(&config, root), "error": error.to_string()}),
                }
            })
            .collect();
        Ok(json!({"repos": repos}))
    }

    fn check(&mut self, params: &Value) -> Outcome {
        let config = self.config()?;
        let roots = resolve(&config, &texts(params, "repos")?)?;
        let mut repos = Vec::new();
        for root in &roots {
            match git::check_connection(Path::new(root)) {
                Ok(connection) => {
                    let online = connection.remotes.iter().all(|remote| remote.online);
                    let message = if connection.remotes.is_empty() {
                        t!("Repo local, chưa cấu hình remote")
                    } else {
                        connection
                            .remotes
                            .iter()
                            .map(|r| format!("{}: {} ({}ms)", r.name, if r.online { "online" } else { "offline" }, r.latency_ms))
                            .collect::<Vec<_>>()
                            .join(" | ")
                    };
                    self.log(&message, "connection", Some(root), if online { Level::Success } else { Level::Error });
                    if config.repos.contains(root) {
                        let saved = connection.clone();
                        self.save(|current| update_repo_info(current, root, |info| info.connection = Some(saved.clone())));
                    }
                    repos.push(json!({"path": root, "name": repo_name(&config, root), "online": online, "remotes": connection.remotes}));
                }
                Err(error) => repos.push(json!({"path": root, "name": repo_name(&config, root), "error": error.to_string()})),
            }
        }
        Ok(json!({"repos": repos}))
    }

    fn fetch(&mut self, params: &Value) -> Outcome {
        let config = self.config()?;
        let roots = resolve(&config, &texts(params, "repos")?)?;
        let mut repos = Vec::new();
        for root in &roots {
            let messages = std::cell::RefCell::new(Vec::new());
            let result = git::fetch_remotes(Path::new(root), &|message| messages.borrow_mut().push(message.to_string()));
            let messages = messages.into_inner();
            for message in &messages {
                self.log(message, "fetch", Some(root), Level::Info);
            }
            match result {
                Ok(()) => {
                    self.log(&t!("Fetch hoàn tất"), "fetch.complete", Some(root), Level::Success);
                    repos.push(json!({"path": root, "name": repo_name(&config, root), "ok": true, "log": messages}));
                }
                Err(error) => {
                    self.log(&error.to_string(), "fetch", Some(root), Level::Error);
                    repos.push(json!({"path": root, "name": repo_name(&config, root), "ok": false, "error": error.to_string(), "log": messages}));
                }
            }
        }
        Ok(json!({"repos": repos}))
    }

    fn sync(&mut self, params: &Value) -> Outcome {
        let config = self.config()?;
        let roots = resolve(&config, &texts(params, "repos")?)?;
        // Like the TUI: every repository is checked before any changes.
        let dirty: Vec<Value> =
            roots.iter().filter_map(|root| git::assert_clean(Path::new(root)).err().map(|error| json!({"path": root, "error": error.to_string()}))).collect();
        if !dirty.is_empty() {
            return Err(
                Failure::new("refused", t!("Chưa đồng bộ repo nào: {0} repo chưa sạch hoặc đang có thao tác dở.", dirty.len())).with(json!({"repos": dirty}))
            );
        }
        let import = config.import_remote_branches != Some(false);
        let mut done = Vec::new();
        for root in &roots {
            let messages = std::cell::RefCell::new(Vec::new());
            let result = git::synchronize(Path::new(root), &|message| messages.borrow_mut().push(message.to_string()), import);
            let messages = messages.into_inner();
            for message in &messages {
                self.log(message, "sync", Some(root), Level::Info);
            }
            if let Err(error) = result {
                let failure = Failure::from(error);
                return Err(Failure::new(failure.kind, format!("{}: {}", repo_name(&config, root), failure.message))
                    .with(json!({"synced": done, "failed": root, "log": messages})));
            }
            self.log(&t!("Đồng bộ hoàn tất"), "sync.complete", Some(root), Level::Success);
            if config.repos.contains(root) {
                let at = now_iso();
                self.save(|current| update_repo_info(current, root, |info| info.last_sync_at = Some(at.clone())));
            }
            done.push(json!({"path": root, "name": repo_name(&config, root), "log": messages}));
        }
        Ok(json!({"synced": done}))
    }

    fn merge_plan(&mut self, params: &Value) -> Outcome {
        let config = self.config()?;
        let protected = config.protected();
        let roots = resolve(&config, &texts(params, "repos")?)?;
        let target = text(params, "target")?;
        let branches = texts(params, "branches")?;
        let picked: Option<HashSet<String>> = (!branches.is_empty()).then(|| branches.iter().cloned().collect());
        let (mut plans, mut nothing, mut errors) = (Vec::new(), Vec::new(), Vec::new());
        for root in &roots {
            let target = target.clone().unwrap_or_else(|| merge_target(&config, Some(root)));
            match git::plan_merge(Path::new(root), &target, picked.as_ref(), &protected) {
                Ok(mut plan) => {
                    if let Some(picked) = &picked {
                        let found: HashSet<&str> = plan.sources.iter().map(|s| s.name.as_str()).collect();
                        let missing: Vec<&String> = picked.iter().filter(|name| !found.contains(name.as_str())).collect();
                        if !missing.is_empty() {
                            errors.push(json!({"path": root, "error": t!("Không có nhánh có thể merge: {0}", missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))}));
                        }
                    } else {
                        // As in the Workspace: branches the target already contains are left out.
                        plan.sources.retain(|source| source.commits > 0);
                    }
                    if plan.sources.is_empty() {
                        nothing.push(json!({"path": root, "target": target}));
                    } else {
                        plans.push(plan);
                    }
                }
                Err(error) => errors.push(json!({"path": root, "error": error.to_string()})),
            }
        }
        let return_to_branch = config.return_after_merge != Some(false);
        let (title, lines) = kapygit_core::workspace::merge_preview(&plans, return_to_branch, &[]);
        // The first two lines say the TUI fetched and synced first; this command does not.
        let preview: Vec<String> = std::iter::once(title).chain(lines.into_iter().skip(2)).collect();
        Ok(json!({
            "plans": plans,
            "preview": preview,
            "nothingToMerge": nothing,
            "errors": errors,
            "returnToBranch": return_to_branch,
            "next": if plans.is_empty() { Value::Null } else { json!("merge_apply with these plans and confirm: true (CLI: kapygit ai merge-apply --plan <file with this output> --yes)") },
        }))
    }

    fn merge_apply(&mut self, params: &Value) -> Outcome {
        let config = self.config()?;
        let plans: Vec<MergePlan> = match params.get("plans") {
            Some(value) => serde_json::from_value(value.clone()).map_err(|error| Failure::usage(t!("plans không hợp lệ: {0}", error)))?,
            None => return Err(Failure::usage(t!("Thiếu plans (kết quả của merge_plan)."))),
        };
        if plans.is_empty() {
            return Err(Failure::usage(t!("plans rỗng: không có gì để merge.")));
        }
        let protected = config.protected();
        let return_to_branch = config.return_after_merge != Some(false);
        let log = std::cell::RefCell::new(Vec::<(String, String)>::new());
        let mut merged: Vec<String> = Vec::new();
        let result = git::execute_plans(
            &plans,
            &|message, path| log.borrow_mut().push((path.to_string_lossy().into_owned(), message.to_string())),
            &mut |plan| merged.push(plan.path.to_string_lossy().into_owned()),
            &protected,
            return_to_branch,
        );
        let log = log.into_inner();
        for (path, message) in &log {
            self.log(message, "merge", Some(path), Level::Info);
        }
        let at = now_iso();
        for path in &merged {
            if let Some(root) = config.repos.iter().find(|root| same_path(Path::new(root), Path::new(path))) {
                self.log(&t!("Merge hoàn tất"), "merge.complete", Some(root), Level::Success);
                self.save(|current| update_repo_info(current, root, |info| info.last_merge_at = Some(at.clone())));
            }
        }
        let lines: Vec<Value> = log.iter().map(|(path, message)| json!({"path": path, "message": message})).collect();
        match result {
            Ok(()) => Ok(json!({"merged": merged, "log": lines, "pushed": false})),
            Err(error) => Err(Failure::from(error).with(json!({"merged": merged, "log": lines, "hint": "After a conflict the repository stays on the target branch with the merge in progress: resolve it with Git, or call merge_abort."}))),
        }
    }

    fn merge_abort(&mut self, params: &Value) -> Outcome {
        let config = self.config()?;
        let Some(repo) = text(params, "repo")? else { return Err(Failure::usage(t!("Thiếu repo."))) };
        let root = resolve(&config, &[repo])?.remove(0);
        git::abort_merge(Path::new(&root))?;
        self.log(&t!("Đã abort merge"), "merge.abort", Some(&root), Level::Success);
        Ok(json!({"path": root, "aborted": true}))
    }

    fn logs(&mut self, params: &Value) -> Outcome {
        let _ = self.journal.load();
        let config = self.config()?;
        let repo = match text(params, "repo")? {
            Some(repo) => Some(resolve(&config, &[repo])?.remove(0)),
            None => None,
        };
        let level = match text(params, "level")?.as_deref() {
            None => None,
            Some("info") => Some(Level::Info),
            Some("success") => Some(Level::Success),
            Some("error") => Some(Level::Error),
            Some(other) => return Err(Failure::usage(t!("level phải là info, success hoặc error (không phải {0}).", other))),
        };
        let limit = match params.get("limit") {
            None | Some(Value::Null) => 50,
            Some(value) => value.as_u64().filter(|n| *n > 0).ok_or_else(|| Failure::usage(t!("limit phải là số nguyên dương.")))?.min(500) as usize,
        };
        let filter = LogFilter { repo, level, query: text(params, "query")?, ..LogFilter::default() };
        let entries = self.journal.filter(&filter);
        let shown = &entries[entries.len().saturating_sub(limit)..];
        Ok(json!({"total": entries.len(), "entries": shown}))
    }
}

fn envelope(name: &str, result: Outcome) -> Value {
    match result {
        Ok(data) => json!({"ok": true, "command": name, "data": data}),
        Err(failure) => {
            let mut value = json!({"ok": false, "command": name, "error": {"kind": failure.kind, "message": failure.message}});
            if let Some(data) = failure.data {
                value["data"] = data;
            }
            value
        }
    }
}

fn text(params: &Value, name: &str) -> Result<Option<String>, Failure> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(Some(value.trim().to_string())),
        Some(Value::String(_)) => Ok(None),
        Some(_) => Err(Failure::usage(t!("{0} phải là chuỗi.", name))),
    }
}

fn texts(params: &Value, name: &str) -> Result<Vec<String>, Failure> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(value)) => Ok(vec![value.clone()]),
        Some(Value::Array(items)) => {
            items.iter().map(|item| item.as_str().map(str::to_string).ok_or_else(|| Failure::usage(t!("{0} phải là danh sách chuỗi.", name)))).collect()
        }
        Some(_) => Err(Failure::usage(t!("{0} phải là danh sách chuỗi.", name))),
    }
}

/// The work trees `names` stand for: a configured repository (by path, display name or folder
/// name), else any Git work tree at that path. No names: every configured repository.
fn resolve(config: &Config, names: &[String]) -> Result<Vec<String>, Failure> {
    if names.is_empty() {
        if config.repos.is_empty() {
            return Err(Failure::usage(t!("Workspace chưa có repo. Truyền đường dẫn repo (--repo) hoặc thêm repo trong TUI.")));
        }
        return Ok(config.repos.clone());
    }
    let mut roots: Vec<String> = Vec::new();
    for name in names {
        let path = Path::new(name);
        let configured = config.repos.iter().find(|root| {
            *root == name
                || repo_name(config, root) == name.as_str()
                || Path::new(root).file_name().is_some_and(|base| base == name.as_str())
                || (path.is_absolute() || name.contains(['/', '\\'])) && same_path(Path::new(root), path)
        });
        let root = match configured {
            Some(root) => root.clone(),
            None => match git::repository(path) {
                Ok(top) => config.repos.iter().find(|root| same_path(Path::new(root), &top)).cloned().unwrap_or_else(|| top.to_string_lossy().into_owned()),
                Err(_) => return Err(Failure::usage(t!("Không tìm thấy repo {0} trong workspace hoặc trên đĩa.", name))),
            },
        };
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    Ok(roots)
}

fn schema(command: &Command) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for param in command.params {
        let schema = match param.kind {
            Kind::Text => json!({"type": "string"}),
            Kind::TextList => json!({"type": "array", "items": {"type": "string"}}),
            Kind::Flag => json!({"type": "boolean"}),
            Kind::Number => json!({"type": "integer", "minimum": 1}),
            Kind::Plans => json!({"type": "array", "items": {"type": "object"}}),
        };
        let mut schema = schema;
        schema["description"] = json!(param.description);
        properties.insert(param.name.to_string(), schema);
        if matches!(param.kind, Kind::Plans) || param.name == "confirm" || (command.name == "merge_abort" && param.name == "repo") {
            required.push(param.name);
        }
    }
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// The commands with their parameters, for `kapygit ai help`.
fn help() -> Value {
    let commands: Vec<Value> = COMMANDS
        .iter()
        .map(|command| {
            json!({
                "name": command.name.replace('_', "-"),
                "description": command.description,
                "writes": command.writes,
                "network": command.network,
                "parameters": schema(command)["properties"],
            })
        })
        .collect();
    json!({
        "usage": "kapygit ai <command> [--repo R]... [--target T] [--branch B]... [--plan FILE|-] [--level L] [--limit N] [--query Q] [--yes] [--config FILE] [--lang vi|en] [--compact]",
        "output": "One JSON object: {ok, command, data} or {ok: false, command, error: {kind, message}, data?}. Exit code 0 ok, 1 refused or failed, 2 usage.",
        "errorKinds": ["usage", "confirmation_required", "refused", "git", "io", "git_unavailable"],
        "mergeWorkflow": ["status", "sync --yes (optional, to merge the latest remote state)", "merge-plan > plan.json, show data.preview to the user", "merge-apply --plan plan.json --yes after the user approves"],
        "mcp": "kapygit mcp serves the same commands as MCP tools over stdio.",
        "commands": commands,
    })
}

/// `kapygit ai …`: returns the exit code.
pub fn run_cli(argv: &[String]) -> i32 {
    let mut config: Option<PathBuf> = None;
    let mut params = Map::new();
    let mut compact = false;
    let mut name: Option<String> = None;
    let list = |params: &mut Map<String, Value>, key: &str, value: String| {
        let entry = params.entry(key.to_string()).or_insert_with(|| json!([]));
        if let Some(items) = entry.as_array_mut() {
            items.push(json!(value));
        }
    };
    let mut usage_error: Option<String> = None;
    let mut i = 0;
    while i < argv.len() {
        let arg = argv[i].as_str();
        let mut value = || {
            i += 1;
            argv.get(i).cloned()
        };
        match arg {
            "--yes" | "-y" => {
                params.insert("confirm".into(), json!(true));
            }
            "--compact" => compact = true,
            "--help" | "-h" => name = Some("help".into()),
            "--no-color" | "--color" => {}
            "--lang" => {
                value();
            }
            "--config" | "--repo" | "--target" | "--branch" | "--plan" | "--level" | "--limit" | "--query" => {
                let Some(given) = value() else {
                    usage_error = Some(t!("{0} cần một giá trị.", arg));
                    break;
                };
                match arg {
                    "--config" => config = Some(crate::args_absolute(&given)),
                    "--repo" => list(&mut params, "repos", given),
                    "--branch" => list(&mut params, "branches", given),
                    "--target" => {
                        params.insert("target".into(), json!(given));
                    }
                    "--level" => {
                        params.insert("level".into(), json!(given));
                    }
                    "--query" => {
                        params.insert("query".into(), json!(given));
                    }
                    "--limit" => match given.parse::<u64>() {
                        Ok(n) => {
                            params.insert("limit".into(), json!(n));
                        }
                        Err(_) => {
                            usage_error = Some(t!("limit phải là số nguyên dương."));
                            break;
                        }
                    },
                    _ => match read_plans(&given) {
                        Ok(plans) => {
                            params.insert("plans".into(), plans);
                        }
                        Err(message) => {
                            usage_error = Some(message);
                            break;
                        }
                    },
                }
            }
            other if other.starts_with('-') => {
                usage_error = Some(t!("Tùy chọn không hợp lệ: {0}", other));
                break;
            }
            other if name.is_none() => name = Some(other.to_string()),
            // Extra words are repositories (`kapygit ai status repo-a repo-b`).
            other => list(
                &mut params,
                if name.as_deref() == Some("merge-abort") || name.as_deref() == Some("merge_abort") { "repo" } else { "repos" },
                other.to_string(),
            ),
        }
        i += 1;
    }
    // `merge-abort REPO` takes one repository, not a list.
    if let Some(Value::Array(items)) = params.get("repo").cloned() {
        params.insert("repo".into(), items.first().cloned().unwrap_or(Value::Null));
    }
    let print = |value: &Value| {
        let text = if compact { serde_json::to_string(value) } else { serde_json::to_string_pretty(value) }.unwrap_or_default();
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{text}");
        let _ = out.flush();
    };
    let name = name.unwrap_or_else(|| "help".into());
    if let Some(message) = usage_error {
        print(&envelope(&name, Err(Failure::usage(message))));
        return 2;
    }
    if name == "help" || name == "--help" {
        print(&json!({"ok": true, "command": "help", "data": help()}));
        return 0;
    }
    let mut session = Session::new(config.unwrap_or_else(config_file));
    let response = session.call(&name, &Value::Object(params));
    print(&response);
    match response["error"]["kind"].as_str() {
        None => 0,
        Some("usage") | Some("confirmation_required") => 2,
        Some(_) => 1,
    }
}

/// The plans in a file (or `-` for stdin): the output of `merge-plan` as printed, its `data`, or
/// the plans array itself.
fn read_plans(source: &str) -> Result<Value, String> {
    let text = if source == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).map_err(|error| error.to_string())?;
        text
    } else {
        std::fs::read_to_string(source).map_err(|error| t!("Không đọc được {0}: {1}", source, error))?
    };
    let value: Value = serde_json::from_str(&text).map_err(|error| t!("{0} không phải JSON: {1}", source, error))?;
    let plans = if value.is_array() { Some(value) } else { value.get("plans").or_else(|| value.get("data").and_then(|d| d.get("plans"))).cloned() };
    plans.filter(Value::is_array).ok_or_else(|| t!("{0} không chứa plans của merge-plan.", source))
}

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Kapybara Git manages a workspace of local Git repositories: it reads their branches, syncs them with their remotes (fast-forward only) and merges feature branches into each repository's merge target. Start with `repos` or `status`. Writes (`sync`, `merge_apply`, `merge_abort`) need `confirm: true`: show the user what will change and get their approval first. To merge, call `merge_plan`, show its `preview` to the user, and after approval pass its `plans` unchanged to `merge_apply`. Nothing is ever pushed.";

/// `kapygit mcp`: answers JSON-RPC requests, one per line on stdin, until stdin closes.
pub fn serve_mcp(argv: &[String]) -> i32 {
    let config = argv.iter().position(|arg| arg == "--config").and_then(|index| argv.get(index + 1)).map(|value| crate::args_absolute(value));
    let mut session = Session::new(config.unwrap_or_else(config_file));
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|message| answer(&mut session, message)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(message) => answer(&mut session, &message),
            Err(error) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("Parse error: {error}")}})),
        };
        if let Some(reply) = reply {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{}", serde_json::to_string(&reply).unwrap_or_default());
            let _ = out.flush();
        }
    }
    0
}

/// The reply to one JSON-RPC message; `None` for notifications.
fn answer(session: &mut Session, message: &Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let id = id?;
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
            let version = PROTOCOL_VERSIONS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOL_VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "kapybara-git", "title": "Kapybara Git", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": COMMANDS.iter().map(tool).collect::<Vec<_>>()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            if command(name).is_none() {
                Err((-32602, format!("Unknown tool: {name}")))
            } else {
                let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let response = session.call(name, &arguments);
                let failed = response["ok"] != true;
                Ok(json!({
                    "content": [{"type": "text", "text": serde_json::to_string_pretty(&response).unwrap_or_default()}],
                    "structuredContent": response,
                    "isError": failed,
                }))
            }
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    })
}

fn tool(command: &Command) -> Value {
    json!({
        "name": command.name,
        "title": command.name.replace('_', " "),
        "description": command.description,
        "inputSchema": schema(command),
        "annotations": {
            "readOnlyHint": !command.writes && command.name != "check" && command.name != "fetch",
            "destructiveHint": command.writes,
            "idempotentHint": !command.writes,
            "openWorldHint": command.network,
        },
    })
}

/// The language saved in the configuration, unless `--lang` or `KAPYGIT_LANG` chose one.
pub fn use_saved_language(argv: &[String]) {
    if kapygit_core::i18n::startup_language(argv, std::env::var("KAPYGIT_LANG").ok().as_deref()).is_some() {
        return;
    }
    let file = argv
        .iter()
        .position(|arg| arg == "--config")
        .and_then(|index| argv.get(index + 1))
        .map(|value| crate::args_absolute(value))
        .unwrap_or_else(config_file);
    if let Some(language) = load_config(&file).ok().and_then(|config| config.language()) {
        kapygit_core::i18n::set_language(language);
    }
}
