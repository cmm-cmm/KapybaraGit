//! Commands for AI agents and scripts: every feature of the TUI without a terminal.
//!
//! - `kapygit ai <command> [options]` runs one command and prints one JSON object:
//!   `{"ok": true, "command": …, "data": …}` or `{"ok": false, "command": …, "error": {"kind": …,
//!   "message": …}}`. Exit code 0 on success, 1 when Git or a safeguard refused, 2 for a usage
//!   error or a missing confirmation.
//! - `kapygit mcp` serves the same commands as tools of a Model Context Protocol server over
//!   stdio (newline-delimited JSON-RPC 2.0), for Claude and other MCP clients.
//!
//! [`catalog`] lists the commands; both front ends and `kapygit ai help` are generated from it.
//! The safeguards of the TUI hold here too:
//!
//! - reads never change a repository;
//! - a command that changes a repository ([`catalog::Effect::Git`]), a remote ([`catalog::Effect::Remote`])
//!   or the program itself ([`catalog::Effect::Program`])
//!   refuses to run without an explicit confirmation (`--yes`, or `"confirm": true`);
//! - merges, single-branch pull/push and every working-tree or history operation go through a
//!   preview first: the `*_plan` command records exactly what it showed, and the matching
//!   `*_apply` command refuses the plan when anything changed since;
//! - protected branches are never written, and nothing is forced. Only `tag_push` and a push
//!   from `transfer_apply` send anything to a remote.

mod catalog;
mod changes;
mod clients;
mod guide;
mod history;
mod update;
mod workspace;

use catalog::{COMMANDS, Command, Kind};
use kapygit_core::config::{Config, config_file, load_config, update_config_file};
use kapygit_core::git::runtime::{GitAvailability, git_help, note_git_version, probe_git};
use kapygit_core::git::{self, same_path};
use kapygit_core::journal::{Journal, Level, LogContext, journal_path};
use kapygit_core::t;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Why a command did not complete.
#[derive(Debug, Clone)]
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
            kapygit_core::Error::Cancelled => "cancelled",
        };
        Failure::new(kind, error.to_string())
    }
}

type Outcome = Result<Value, Failure>;

/// The configuration file and the activity log shared with the TUI.
pub struct Session {
    file: PathBuf,
    journal: Journal,
    git_ready: Option<Result<(), Failure>>,
}

impl Session {
    pub fn new(file: PathBuf) -> Session {
        let mut journal = Journal::new(journal_path(&file));
        // The TUI marks entries of agent sessions.
        journal.session = format!("{}{}", kapygit_core::journal::AGENT_SESSION_PREFIX, journal.session);
        let _ = journal.load();
        Session { file, journal, git_ready: None }
    }

    /// The configuration as it is on disk now (the TUI may have changed it).
    fn config(&self) -> Result<Config, Failure> {
        load_config(&self.file).map_err(Failure::from)
    }

    /// Merges `change` into the configuration on disk, like every save of the TUI.
    fn save(&self, change: impl FnOnce(&Config) -> kapygit_core::Result<Config>) -> Result<Config, Failure> {
        let memory = load_config(&self.file).unwrap_or_else(|_| Config::empty());
        update_config_file(&self.file, &memory, None, change).map(|(config, _)| config).map_err(Failure::from)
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
            // Why, and what to tell the person: install, update or fix PATH.
            problem => {
                let help = git_help(&problem);
                let message = help.as_ref().map(|help| help.message.clone()).unwrap_or_default();
                Err(Failure::new("git_unavailable", message).with(json!({
                    "git": help,
                    "next": t!("Cài hoặc cập nhật Git theo git.steps, kiểm tra bằng git --version, rồi gọi lại lệnh."),
                })))
            }
        });
        ready.clone()
    }

    /// Runs `name` with `params` (a JSON object) and returns the response envelope.
    pub fn call(&mut self, name: &str, params: &Value) -> Value {
        let Some(found) = catalog::find(name) else {
            return envelope(name, Err(Failure::usage(t!("Không có lệnh {0}. Xem `kapygit ai help`.", name))));
        };
        // A panic fails this command only: the CLI still prints JSON and the MCP server keeps serving.
        let result = self.require_git().and_then(|_| {
            crate::crash::guarded(|| {
                if std::env::var_os("KAPYGIT_TEST_PANIC").is_some_and(|name| name == found.name) {
                    panic!("test panic in {}", found.name);
                }
                self.run(found, params)
            })
            .unwrap_or_else(|message| Err(Failure::new("internal", t!("Lỗi nội bộ: {0}", message))))
        });
        if found.effect.changes() {
            match &result {
                Err(failure) if failure.kind != "confirmation_required" && failure.kind != "usage" => {
                    self.log(&failure.message, &format!("ai.{}", found.name), None, Level::Error)
                }
                _ => {}
            }
        }
        self.journal.flush();
        envelope(found.name, result)
    }

    fn run(&mut self, found: &Command, params: &Value) -> Outcome {
        let empty = Map::new();
        let object = match params {
            Value::Object(object) => object,
            Value::Null => &empty,
            _ => return Err(Failure::usage(t!("Tham số phải là một object JSON."))),
        };
        let known: HashSet<&str> = found.params.iter().map(|param| param.name).collect();
        // `confirm` on a read is harmless (the CLI's `--yes` on any command).
        if let Some(unknown) = object.keys().find(|key| !known.contains(key.as_str()) && *key != "confirm") {
            return Err(Failure::usage(t!("Lệnh {0} không có tham số {1}.", found.name, unknown)));
        }
        if let Some(missing) = found.params.iter().find(|param| param.required && param.name != "confirm" && object.get(param.name).is_none_or(Value::is_null))
        {
            return Err(Failure::usage(t!("Lệnh {0} cần tham số {1}.", found.name, missing.name)));
        }
        if found.effect.needs_confirmation() && object.get("confirm").and_then(Value::as_bool) != Some(true) {
            return Err(Failure::new(
                "confirmation_required",
                if found.effect == catalog::Effect::Program {
                    t!("{0} thay chính chương trình Kapybara Git. Hỏi người dùng trước, rồi chạy lại với --yes (MCP: \"confirm\": true).", found.name)
                } else {
                    t!("{0} thay đổi repo hoặc remote. Cho người dùng xem thay đổi, rồi chạy lại với --yes (MCP: \"confirm\": true).", found.name)
                },
            ));
        }
        let p = Params(params);
        match found.name {
            "repos" => self.repos(),
            "status" => self.status(&p),
            "check" => self.check(&p),
            "fetch" => self.fetch(&p),
            "sync" => self.sync(&p),
            "pull_all" => self.pull_all(&p),
            "merge_plan" => self.merge_plan(&p),
            "merge_apply" => self.merge_apply(&p),
            "merge_abort" => self.merge_abort(&p),
            "logs" => self.logs(&p),
            "repo_add" => self.repo_add(&p),
            "repo_remove" => self.repo_remove(&p),
            "repo_edit" => self.repo_edit(&p),
            "settings" => self.settings(),
            "settings_set" => self.settings_set(&p),
            "update_plan" => self.update_plan(),
            "update_apply" => self.update_apply(&p),
            "branches" => self.branches(&p),
            "graph" => self.graph(&p),
            "commit" => self.commit(&p),
            "diff" => self.diff(&p),
            "compare" => self.compare(&p),
            "compare_diff" => self.compare_diff(&p),
            "inspect" => self.inspect(&p),
            "inspect_diff" => self.inspect_diff(&p),
            "hunks" => self.hunks(&p),
            "identity" => self.identity(&p),
            "custom_commands" => self.custom_commands(),
            "custom_run" => self.custom_run(&p),
            "pull_request_url" => self.pull_request_url(&p),
            "branch_create" => self.branch_create(&p),
            "branch_delete" => self.branch_delete(&p),
            "branch_rename" => self.branch_rename(&p),
            "tag_create" => self.tag_create(&p),
            "tag_delete" => self.tag_delete(&p),
            "tag_push" => self.tag_push(&p),
            "tag_remote_status" => self.tag_remote_status(&p),
            "tag_changes" => self.tag_changes(&p),
            "pull" => self.pull(&p),
            "commit_suggest" => self.commit_suggest(&p),
            "commit_push_plan" => self.commit_push_plan(&p),
            "commit_push_apply" => self.commit_push_apply(&p),
            "tag_delete_remote" => self.tag_delete_remote(&p),
            "transfer_plan" => self.transfer_plan(&p),
            "transfer_apply" => self.transfer_apply(&p),
            "operation_plan" => self.operation_plan(&p),
            "operation_apply" => self.operation_apply(&p),
            "identity_set" => self.identity_set(&p),
            "identity_inherit" => self.identity_inherit(&p),
            "selection" => self.selection(&p),
            "workspace_export" => self.workspace_export(&p),
            "workspace_import" => self.workspace_import(&p),
            "presets" => self.presets(),
            "preset_save" => self.preset_save(&p),
            "preset_load" => self.preset_load(&p),
            "keybindings" => self.keybindings(),
            "keybindings_set" => self.keybindings_set(&p),
            other => unreachable!("no handler for {other}"),
        }
    }

    /// The one repository a command works on: `repo`, else the work tree around the current
    /// directory, else the only repository of the workspace.
    fn repo(&self, params: &Params) -> Result<String, Failure> {
        let config = self.config()?;
        if let Some(repo) = params.text("repo")? {
            return Ok(resolve(&config, &[repo])?.remove(0));
        }
        if let Ok(top) = git::repository(Path::new(".")) {
            return Ok(config.repos.iter().find(|root| same_path(Path::new(root), &top)).cloned().unwrap_or_else(|| top.to_string_lossy().into_owned()));
        }
        match config.repos.as_slice() {
            [only] => Ok(only.clone()),
            _ => Err(Failure::usage(t!("Chọn repo bằng --repo (workspace có {0} repo).", config.repos.len()))),
        }
    }
}

/// Typed access to a command's JSON parameters.
struct Params<'a>(&'a Value);

impl Params<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }
    fn text(&self, name: &str) -> Result<Option<String>, Failure> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(value)) if !value.trim().is_empty() => Ok(Some(value.trim().to_string())),
            Some(Value::String(_)) => Ok(None),
            Some(Value::Number(number)) => Ok(Some(number.to_string())),
            Some(_) => Err(Failure::usage(t!("{0} phải là chuỗi.", name))),
        }
    }
    /// A string kept exactly as given (commit messages, notes), `""` included.
    fn raw(&self, name: &str) -> Result<Option<String>, Failure> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            Some(_) => Err(Failure::usage(t!("{0} phải là chuỗi.", name))),
        }
    }
    fn required(&self, name: &str) -> Result<String, Failure> {
        self.text(name)?.ok_or_else(|| Failure::usage(t!("Thiếu {0}.", name)))
    }
    fn texts(&self, name: &str) -> Result<Vec<String>, Failure> {
        match self.get(name) {
            None => Ok(Vec::new()),
            Some(Value::String(value)) => Ok(vec![value.clone()]),
            Some(Value::Array(items)) => {
                items.iter().map(|item| item.as_str().map(str::to_string).ok_or_else(|| Failure::usage(t!("{0} phải là danh sách chuỗi.", name)))).collect()
            }
            Some(_) => Err(Failure::usage(t!("{0} phải là danh sách chuỗi.", name))),
        }
    }
    fn flag(&self, name: &str) -> Result<Option<bool>, Failure> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(Failure::usage(t!("{0} phải là true hoặc false.", name))),
        }
    }
    fn number(&self, name: &str) -> Result<Option<u64>, Failure> {
        match self.get(name) {
            None => Ok(None),
            Some(value) => value.as_u64().map(Some).ok_or_else(|| Failure::usage(t!("{0} phải là số nguyên không âm.", name))),
        }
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
                || kapygit_core::config::repo_name(config, root) == name.as_str()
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

/// `kapygit ai …`: returns the exit code.
fn install_crash_log(argv: &[String]) {
    let file = argv
        .iter()
        .position(|arg| arg == "--config")
        .and_then(|index| argv.get(index + 1))
        .map(|value| crate::args_absolute(value))
        .unwrap_or_else(config_file);
    crate::crash::install(journal_path(&file).with_file_name("crash.log"));
}

pub fn run_cli(argv: &[String]) -> i32 {
    install_crash_log(argv);
    let mut compact = false;
    let mut config: Option<PathBuf> = None;
    // Global options may come before the command.
    let mut index = 0;
    while index < argv.len() && argv[index].starts_with('-') {
        match argv[index].as_str() {
            "--config" | "--lang" => index += 1,
            _ => {}
        }
        index += 1;
    }
    let name = argv.get(index).cloned().unwrap_or_else(|| "help".into());
    let mut rest: Vec<String> = argv[..index.min(argv.len())].to_vec();
    rest.extend(argv.iter().skip(index + 1).cloned());
    let print = |value: &Value, compact: bool| {
        let text = if compact { serde_json::to_string(value) } else { serde_json::to_string_pretty(value) }.unwrap_or_default();
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{text}");
        let _ = out.flush();
    };
    if name == "guide" {
        print!("{}", guide::markdown());
        return 0;
    }
    if name == "skill" {
        return guide::skill_command(&rest);
    }
    if matches!(name.as_str(), "help" | "--help" | "-h") {
        compact = rest.iter().any(|arg| arg == "--compact");
        // The first word that is not an option or the value of --config / --lang.
        let topic = rest
            .iter()
            .enumerate()
            .find(|(at, arg)| !arg.starts_with('-') && (*at == 0 || !matches!(rest[at - 1].as_str(), "--config" | "--lang")))
            .map(|(_, arg)| arg.clone());
        let data = match topic.as_deref().map(catalog::find) {
            Some(Some(found)) => catalog::describe(found),
            Some(None) => {
                print(&envelope("help", Err(Failure::usage(t!("Không có lệnh {0}. Xem `kapygit ai help`.", topic.unwrap_or_default())))), compact);
                return 2;
            }
            None => catalog::help(),
        };
        print(&json!({"ok": true, "command": "help", "data": data}), compact);
        return 0;
    }
    let parsed = catalog::find(&name)
        .ok_or_else(|| t!("Không có lệnh {0}. Xem `kapygit ai help`.", name))
        .and_then(|found| parse_options(found, &rest, &mut compact, &mut config));
    let params = match parsed {
        Ok(params) => params,
        Err(message) => {
            print(&envelope(&name.replace('-', "_"), Err(Failure::usage(message))), compact);
            return 2;
        }
    };
    let mut session = Session::new(config.unwrap_or_else(config_file));
    let response = session.call(&name, &Value::Object(params));
    print(&response, compact);
    match response["error"]["kind"].as_str() {
        None => 0,
        Some("usage") | Some("confirmation_required") => 2,
        Some(_) => 1,
    }
}

/// Turns `--name value` options into the command's JSON parameters, using the parameter kinds
/// of [`catalog`]: `--repo` and `--branch` fill `repos`/`branches` or `repo`/`branch`, whichever
/// the command has; `--yes` is `confirm`; a list option may repeat; a flag may be written
/// `--word`, `--no-word` or `--word true|false`; an object or list of objects takes JSON text, a
/// file, or `-` for stdin; `--json '{…}'` sets several at once. Words after the command fill
/// `repos` or `repo`.
fn parse_options(found: &Command, argv: &[String], compact: &mut bool, config: &mut Option<PathBuf>) -> Result<Map<String, Value>, String> {
    let mut params = Map::new();
    let has = |name: &str| found.params.iter().any(|param| param.name == name);
    let param = |name: &str| found.params.iter().find(|param| param.name == name);
    let mut i = 0;
    while i < argv.len() {
        let arg = argv[i].as_str();
        let mut value = |what: &str| -> Result<String, String> {
            i += 1;
            argv.get(i).cloned().ok_or_else(|| t!("{0} cần một giá trị.", what))
        };
        match arg {
            "--yes" | "-y" => {
                params.insert("confirm".into(), json!(true));
            }
            "--compact" => *compact = true,
            "--no-color" | "--color" => {}
            "--lang" => {
                value(arg)?;
            }
            "--config" => *config = Some(crate::args_absolute(&value(arg)?)),
            "--json" => match serde_json::from_str::<Value>(&value(arg)?) {
                Ok(Value::Object(object)) => params.extend(object),
                _ => return Err(t!("--json cần một object JSON.")),
            },
            other if other.starts_with("--") => {
                let word = other.trim_start_matches("--").replace('-', "_");
                let (word, negated) = match word.strip_prefix("no_") {
                    Some(rest) if param(rest).is_some_and(|p| p.kind == Kind::Flag) => (rest.to_string(), true),
                    _ => (word, false),
                };
                let name = match word.as_str() {
                    "repo" if has("repos") => "repos".to_string(),
                    "branch" if has("branches") => "branches".to_string(),
                    "plan" if has("plans") => "plans".to_string(),
                    "plans" if has("plan") => "plan".to_string(),
                    _ => word,
                };
                let Some(found_param) = param(&name) else { return Err(t!("Tùy chọn không hợp lệ: {0}", other)) };
                let parsed = match found_param.kind {
                    Kind::Flag => {
                        let next = argv.get(i + 1).map(String::as_str);
                        let given = match next {
                            Some("true") | Some("false") => {
                                i += 1;
                                next == Some("true")
                            }
                            _ => true,
                        };
                        json!(given != negated)
                    }
                    Kind::Number => {
                        let given = value(other)?;
                        json!(given.parse::<u64>().map_err(|_| t!("{0} phải là số nguyên không âm.", name))?)
                    }
                    Kind::Text => json!(value(other)?),
                    Kind::TextList => {
                        let given = value(other)?;
                        let entry = params.entry(name.clone()).or_insert_with(|| json!([]));
                        if let Some(items) = entry.as_array_mut() {
                            items.push(json!(given));
                        }
                        i += 1;
                        continue;
                    }
                    Kind::Object | Kind::Objects => read_json(&value(other)?, &name)?,
                };
                params.insert(name, parsed);
            }
            other if other.starts_with('-') && other.len() > 1 => return Err(t!("Tùy chọn không hợp lệ: {0}", other)),
            other => {
                if has("repos") {
                    let entry = params.entry("repos".to_string()).or_insert_with(|| json!([]));
                    if let Some(items) = entry.as_array_mut() {
                        items.push(json!(other));
                    }
                } else if has("repo") && !params.contains_key("repo") {
                    params.insert("repo".into(), json!(other));
                } else {
                    return Err(t!("Thừa tham số: {0}", other));
                }
            }
        }
        i += 1;
    }
    Ok(params)
}

/// JSON given inline, in a file, or on stdin (`-`). For `plans`/`plan`, the whole output of the
/// plan command or its `data` is accepted too.
fn read_json(source: &str, name: &str) -> Result<Value, String> {
    let trimmed = source.trim_start();
    let text = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        source.to_string()
    } else if source == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).map_err(|error| error.to_string())?;
        text
    } else {
        std::fs::read_to_string(source).map_err(|error| t!("Không đọc được {0}: {1}", source, error))?
    };
    let value: Value = serde_json::from_str(&text).map_err(|error| t!("{0} không phải JSON: {1}", source, error))?;
    let unwrap = |value: &Value| -> Option<Value> {
        let data = value.get("data").unwrap_or(value);
        data.get(name).cloned()
    };
    Ok(match name {
        "plans" if !value.is_array() => unwrap(&value).ok_or_else(|| t!("{0} không chứa plans của merge-plan.", source))?,
        "plan" if value.get("plan").is_some() || value.get("data").is_some() => unwrap(&value).ok_or_else(|| t!("{0} không chứa plan.", source))?,
        _ => value,
    })
}

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Kapybara Git manages a workspace of local Git repositories, with every feature of its terminal UI available as a tool: workspace and settings, status, sync and merge across repositories, branch graph, commits, diffs, comparisons, working tree, stash, reflog, worktrees, submodules, tags, branches, single-branch pull/push, staging, commits and history operations. Start with `repos` or `status`. Tools marked destructive need `confirm: true`: show the user what will change and get their approval first. Merges, branch pull/push and working-tree or history operations take two steps: call the `*_plan` tool, show its `preview` to the user, and after approval pass its plan unchanged to the matching `*_apply` tool, which refuses it if anything changed since. Protected branches (main, master and any configured) are never written and nothing is forced; only tag_push, tag_delete_remote, commit_push_apply and a push through transfer_apply contact a remote with changes.";

/// `kapygit mcp`: answers JSON-RPC requests, one per line on stdin, until stdin closes.
pub fn serve_mcp(argv: &[String]) -> i32 {
    install_crash_log(argv);
    match argv.first().map(String::as_str) {
        Some("config") => return clients::print_config(&argv[1..]),
        Some("install") => return clients::install(&argv[1..]),
        Some("status") => return clients::status(&argv[1..]),
        Some("--help" | "-h" | "help") => {
            println!(
                "{}",
                t!(
                    "kapygit mcp [--config FILE]: máy chủ MCP qua stdio.\nkapygit mcp config <client> [--project] [--config FILE] [--command kapygit]: in mục cấu hình cho client.\nkapygit mcp install <client> [--project] [--config FILE] [--command kapygit] [--dry-run]: ghi mục đó vào tệp cấu hình của client.\nkapygit mcp status: client nào đã có kapybara-git.\nClient: codex, opencode, claude-code, claude-desktop, antigravity, cursor, vscode, gemini, windsurf.\nkapygit ai skill install <claude-code|codex> [--project]: cài hướng dẫn dùng Kapybara Git làm skill cho agent."
                )
            );
            return 0;
        }
        _ => {}
    }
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
    let id = message.get("id").cloned()?;
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
            let version = PROTOCOL_VERSIONS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOL_VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}, "prompts": {"listChanged": false}, "resources": {"listChanged": false, "subscribe": false}},
                "serverInfo": {"name": "kapybara-git", "title": "Kapybara Git", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "prompts/list" => Ok(guide::prompt_list()),
        "prompts/get" => guide::prompt_get(&params).map_err(|message| (-32602, message)),
        "resources/list" => Ok(guide::resource_list()),
        "resources/templates/list" => Ok(json!({"resourceTemplates": []})),
        "resources/read" => guide::resource_read(session, &params).map_err(|message| (-32602, message)),
        "tools/list" => Ok(json!({"tools": COMMANDS.iter().map(catalog::tool).collect::<Vec<_>>()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            if catalog::find(name).is_none() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_follow_the_parameter_kinds_of_each_command() {
        let args = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (mut compact, mut config) = (false, None);
        let merge = catalog::find("merge-plan").unwrap();
        let params =
            parse_options(merge, &args(&["api", "--repo", "web", "--branch", "a", "--branch", "b", "--target", "dev"]), &mut compact, &mut config).unwrap();
        assert_eq!(Value::Object(params), json!({"repos": ["api", "web"], "branches": ["a", "b"], "target": "dev"}));
        let diff = catalog::find("diff").unwrap();
        let params = parse_options(diff, &args(&["--repo", "api", "--sha", "abc", "--file", "2", "--word", "--yes"]), &mut compact, &mut config).unwrap();
        assert_eq!(Value::Object(params), json!({"repo": "api", "sha": "abc", "file": "2", "word": true, "confirm": true}));
        let settings = catalog::find("settings_set").unwrap();
        let params = parse_options(settings, &args(&["--no-return-after-merge", "--workers", "3", "--compact"]), &mut compact, &mut config).unwrap();
        assert_eq!(Value::Object(params), json!({"return_after_merge": false, "workers": 3}));
        assert!(compact);
        let operation = catalog::find("operation_plan").unwrap();
        let params = parse_options(operation, &args(&["--operation", r#"{"kind":"commit","message":"x"}"#]), &mut compact, &mut config).unwrap();
        assert_eq!(params["operation"]["kind"], "commit");
        assert!(parse_options(merge, &args(&["--bogus"]), &mut compact, &mut config).is_err());
        assert!(parse_options(diff, &args(&["--sha"]), &mut compact, &mut config).is_err());
    }

    #[test]
    fn every_command_has_a_description_and_known_parameter_kinds() {
        let mut names = HashSet::new();
        for command in COMMANDS {
            assert!(names.insert(command.name), "{} twice", command.name);
            assert!(command.description.len() > 20, "{}", command.name);
            assert_eq!(command.effect.needs_confirmation(), command.params.iter().any(|p| p.name == "confirm"), "{}", command.name);
        }
    }
}
