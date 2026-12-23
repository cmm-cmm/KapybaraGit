//! Workspace commands: repositories, status, connection checks, fetch, sync, merges, the
//! activity log, the repository list and the application settings.

use super::{Failure, Outcome, Params, Session, resolve};
use kapygit_core::config::{Config, merge_target, parse_config, repo_name, scan_repos, to_value, update_repo_info};
use kapygit_core::git::status::{assert_merge_target, is_protected_branch, protected_branch_names};
use kapygit_core::git::{self, MergePlan, same_path};
use kapygit_core::journal::{Level, LogFilter};
use kapygit_core::t;
use kapygit_core::time::now_iso;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

/// `~` and `~/…` as the shell would expand them.
fn expanded(input: &str) -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    if input == "~" {
        home
    } else if let Some(rest) = input.strip_prefix("~/") {
        Path::new(&home).join(rest).to_string_lossy().into_owned()
    } else {
        input.to_string()
    }
}

/// `(checked, selected branches, known branches)` of a repository as the TUI saved them. A
/// repository the TUI never saw a context for counts as checked with nothing picked.
fn context(config: &Config, root: &str) -> (bool, Vec<String>, Vec<String>) {
    match config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|info| info.context.as_ref()) {
        Some(context) => (context.checked, context.selected.clone(), context.known.clone()),
        None => (true, Vec::new(), Vec::new()),
    }
}

/// `next` with every repository resolved to its work tree on this machine, as the TUI applies an
/// imported workspace or a preset.
fn on_this_machine(next: &Config) -> Result<Config, Failure> {
    let mut roots = Vec::new();
    for root in &next.repos {
        roots.push(
            git::repository(Path::new(root))
                .map_err(|_| Failure::new("refused", t!("Repo trong workspace không có trên máy này: {0}", root)))?
                .to_string_lossy()
                .into_owned(),
        );
    }
    let mut value = serde_json::to_value(next).map_err(|error| Failure::new("io", error.to_string()))?;
    let metadata: serde_json::Map<String, Value> = next
        .repos
        .iter()
        .enumerate()
        .filter_map(|(index, root)| {
            next.metadata.as_ref().and_then(|m| m.get(root)).map(|info| (roots[index].clone(), serde_json::to_value(info).unwrap_or(Value::Null)))
        })
        .collect();
    value["repos"] = Value::from(roots.clone());
    value["metadata"] = Value::Object(metadata);
    match next.active_repo.as_ref().and_then(|active| next.repos.iter().position(|root| root == active)) {
        Some(index) => value["activeRepo"] = Value::from(roots[index].clone()),
        None => {
            if let Some(object) = value.as_object_mut() {
                object.remove("activeRepo");
            }
        }
    }
    parse_config(&value).map_err(Failure::from)
}

/// Settings parameters and the configuration keys they set.
const SETTINGS: [(&str, &str); 15] = [
    ("target", "target"),
    ("protected_branches", "protectedBranches"),
    ("workers", "workerCount"),
    ("return_after_merge", "returnAfterMerge"),
    ("import_remote_branches", "importRemoteBranches"),
    ("auto_select_new_branches", "autoSelectNewBranches"),
    ("ask_push_after_merge_all", "askPushAfterMergeAll"),
    ("cache_enabled", "cacheEnabled"),
    ("mouse_enabled", "mouseEnabled"),
    ("language", "language"),
    ("icons", "icons"),
    ("theme", "theme"),
    ("refresh_seconds", "refreshSeconds"),
    ("auto_fetch_seconds", "autoFetchSeconds"),
    ("check_updates", "checkUpdates"),
];

fn settings_value(config: &Config) -> Value {
    json!({
        "target": config.target,
        "protected_branches": config.protected(),
        "protectedAlways": protected_branch_names(&[]),
        "workers": config.workers(),
        "return_after_merge": config.return_after_merge != Some(false),
        "import_remote_branches": config.import_remote_branches != Some(false),
        "auto_select_new_branches": config.auto_select_new_branches == Some(true),
        "ask_push_after_merge_all": config.ask_push_after_merge_all == Some(true),
        "cache_enabled": config.cache_enabled != Some(false),
        "mouse_enabled": config.mouse_enabled != Some(false),
        "language": config.language.clone().unwrap_or_else(|| "vi".into()),
        "icons": config.icons.clone().unwrap_or_else(|| "unicode".into()),
        "theme": config.theme.clone().unwrap_or_else(|| "dark".into()),
        "refresh_seconds": config.refresh_seconds.unwrap_or(15),
        "auto_fetch_seconds": config.auto_fetch_seconds.unwrap_or(0),
        "check_updates": config.check_updates != Some(false),
    })
}

impl Session {
    pub(super) fn repos(&self) -> Outcome {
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

    pub(super) fn status(&self, params: &Params) -> Outcome {
        let config = self.config()?;
        let protected = config.protected();
        let roots = resolve(&config, &params.texts("repos")?)?;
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

    pub(super) fn check(&mut self, params: &Params) -> Outcome {
        let config = self.config()?;
        let roots = resolve(&config, &params.texts("repos")?)?;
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
                        let _ = self.save(|current| update_repo_info(current, root, |info| info.connection = Some(saved.clone())));
                    }
                    repos.push(json!({"path": root, "name": repo_name(&config, root), "online": online, "remotes": connection.remotes}));
                }
                Err(error) => repos.push(json!({"path": root, "name": repo_name(&config, root), "error": error.to_string()})),
            }
        }
        Ok(json!({"repos": repos}))
    }

    pub(super) fn fetch(&mut self, params: &Params) -> Outcome {
        let config = self.config()?;
        let roots = resolve(&config, &params.texts("repos")?)?;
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

    pub(super) fn sync(&mut self, params: &Params) -> Outcome {
        let config = self.config()?;
        let roots = resolve(&config, &params.texts("repos")?)?;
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
                let _ = self.save(|current| update_repo_info(current, root, |info| info.last_sync_at = Some(at.clone())));
            }
            done.push(json!({"path": root, "name": repo_name(&config, root), "log": messages}));
        }
        Ok(json!({"synced": done}))
    }

    pub(super) fn pull_all(&mut self, params: &Params) -> Outcome {
        let config = self.config()?;
        let roots = resolve(&config, &params.texts("repos")?)?;
        let mut done: Vec<Value> = Vec::new();
        for root in &roots {
            let messages = std::cell::RefCell::new(Vec::new());
            let result = git::pull_all(Path::new(root), &|message| messages.borrow_mut().push(message.to_string()));
            let messages = messages.into_inner();
            for message in &messages {
                self.log(message, "pull.all", Some(root), Level::Info);
            }
            let summary = match result {
                Ok(summary) => summary,
                Err(error) => {
                    let failure = Failure::from(error);
                    return Err(Failure::new(failure.kind, format!("{}: {}", repo_name(&config, root), failure.message))
                        .with(json!({"pulled": done, "failed": root, "log": messages})));
                }
            };
            let level = if summary.skipped.is_empty() { Level::Success } else { Level::Info };
            self.log(
                &t!("Pull all: {0} cập nhật, {1} tạo mới, {2} bỏ qua", summary.updated.len(), summary.created.len(), summary.skipped.len()),
                "pull.all.complete",
                Some(root),
                level,
            );
            if config.repos.contains(root) {
                let at = now_iso();
                let _ = self.save(|current| update_repo_info(current, root, |info| info.last_sync_at = Some(at.clone())));
            }
            let mut entry = serde_json::to_value(&summary).unwrap_or_default();
            entry["name"] = json!(repo_name(&config, root));
            done.push(entry);
        }
        Ok(json!({"pulled": done}))
    }

    pub(super) fn merge_plan(&mut self, params: &Params) -> Outcome {
        let config = self.config()?;
        let protected = config.protected();
        let mut roots = resolve(&config, &params.texts("repos")?)?;
        let target = params.text("target")?;
        let branches = params.texts("branches")?;
        let from_selection = params.flag("selection")? == Some(true);
        if from_selection && !branches.is_empty() {
            return Err(Failure::usage(t!("Dùng selection hoặc branches, không dùng cả hai.")));
        }
        if from_selection {
            roots.retain(|root| context(&config, root).0);
        }
        let given: Option<HashSet<String>> = (!branches.is_empty()).then(|| branches.iter().cloned().collect());
        let (mut plans, mut nothing, mut errors) = (Vec::new(), Vec::new(), Vec::new());
        for root in &roots {
            let target = target.clone().unwrap_or_else(|| merge_target(&config, Some(root)));
            // The TUI's picks of this repository, when asked for.
            let picked: Option<HashSet<String>> = if from_selection { Some(context(&config, root).1.into_iter().collect()) } else { given.clone() };
            if picked.as_ref().is_some_and(HashSet::is_empty) {
                nothing.push(json!({"path": root, "target": target}));
                continue;
            }
            match git::plan_merge(Path::new(root), &target, picked.as_ref(), &protected) {
                Ok(mut plan) => {
                    if let Some(picked) = &picked {
                        let found: HashSet<&str> = plan.sources.iter().map(|s| s.name.as_str()).collect();
                        let missing: Vec<&str> = picked.iter().filter(|name| !found.contains(name.as_str())).map(String::as_str).collect();
                        if !missing.is_empty() {
                            errors.push(json!({"path": root, "error": t!("Không có nhánh có thể merge: {0}", missing.join(", "))}));
                        }
                    } else {
                        // As in the Workspace: branches the target already contains are left out.
                        plan.sources.retain(|source| source.commits > 0);
                    }
                    if plan.sources.is_empty() {
                        nothing.push(json!({"path": root, "target": target}));
                    } else {
                        // A prediction that fails only leaves the plan without it.
                        let _ = git::predict_conflicts(&mut plan);
                        plans.push(plan);
                    }
                }
                Err(error) => errors.push(json!({"path": root, "error": error.to_string()})),
            }
        }
        let return_to_branch = config.return_after_merge != Some(false);
        let (title, lines) = kapygit_core::workspace::merge_preview(&plans, return_to_branch, &[], git::OnConflict::Stop);
        // The first two lines say the TUI fetched and synced first; this command does not.
        let preview: Vec<String> = std::iter::once(title).chain(lines.into_iter().skip(2)).collect();
        Ok(json!({
            "plans": plans,
            "preview": preview,
            "nothingToMerge": nothing,
            "errors": errors,
            "returnToBranch": return_to_branch,
            "next": if plans.is_empty() { Value::Null } else { json!("merge_apply with these plans and confirm: true (CLI: kapygit ai merge-apply --plans <file with this output> --yes)") },
        }))
    }

    pub(super) fn merge_apply(&mut self, params: &Params) -> Outcome {
        let config = self.config()?;
        let plans: Vec<MergePlan> = serde_json::from_value(params.get("plans").cloned().unwrap_or(Value::Null))
            .map_err(|error| Failure::usage(t!("plans không hợp lệ: {0}", error)))?;
        if plans.is_empty() {
            return Err(Failure::usage(t!("plans rỗng: không có gì để merge.")));
        }
        let on_conflict = match params.text("on_conflict")?.as_deref() {
            None | Some("stop") => git::OnConflict::Stop,
            Some("skip_repo") => git::OnConflict::SkipRepo,
            Some(other) => return Err(Failure::usage(t!("on_conflict không hợp lệ: {0} (stop hoặc skip_repo).", other))),
        };
        let protected = config.protected();
        let return_to_branch = config.return_after_merge != Some(false);
        let log = std::sync::Mutex::new(Vec::<(String, String)>::new());
        let mut merged: Vec<String> = Vec::new();
        let result = git::execute_plans(
            &plans,
            &|message, path| log.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push((path.to_string_lossy().into_owned(), message.to_string())),
            &mut |plan| merged.push(plan.path.to_string_lossy().into_owned()),
            &protected,
            return_to_branch,
            on_conflict,
        );
        let log = log.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
        for (path, message) in &log {
            self.log(message, "merge", Some(path), Level::Info);
        }
        let at = now_iso();
        for path in &merged {
            self.log(&t!("Merge hoàn tất"), "merge.complete", Some(path), Level::Success);
            if let Some(root) = config.repos.iter().find(|root| same_path(Path::new(root), Path::new(path))) {
                let _ = self.save(|current| update_repo_info(current, root, |info| info.last_merge_at = Some(at.clone())));
            }
        }
        let lines: Vec<Value> = log.iter().map(|(path, message)| json!({"path": path, "message": message})).collect();
        match result {
            Ok(skipped) => Ok(json!({"merged": merged, "skipped": skipped, "log": lines, "pushed": false})),
            Err(error) => Err(Failure::from(error).with(json!({
                "merged": merged,
                "log": lines,
                "hint": "After a conflict the repository stays on the target branch with the merge in progress: resolve it with Git, or call merge_abort.",
            }))),
        }
    }

    pub(super) fn merge_abort(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        git::abort_merge(Path::new(&root))?;
        self.log(&t!("Đã abort merge"), "merge.abort", Some(&root), Level::Success);
        Ok(json!({"path": root, "aborted": true}))
    }

    pub(super) fn logs(&mut self, params: &Params) -> Outcome {
        let _ = self.journal.load();
        let config = self.config()?;
        let repo = match params.text("repo")? {
            Some(repo) => Some(resolve(&config, &[repo])?.remove(0)),
            None => None,
        };
        let level = match params.text("level")?.as_deref() {
            None => None,
            Some("info") => Some(Level::Info),
            Some("success") => Some(Level::Success),
            Some("error") => Some(Level::Error),
            Some(other) => return Err(Failure::usage(t!("level phải là info, success hoặc error (không phải {0}).", other))),
        };
        let limit = params.number("limit")?.unwrap_or(50).clamp(1, 500) as usize;
        let filter = LogFilter { repo, level, query: params.text("query")?, ..LogFilter::default() };
        let entries = self.journal.filter(&filter);
        let shown = &entries[entries.len().saturating_sub(limit)..];
        Ok(json!({"total": entries.len(), "entries": shown}))
    }

    pub(super) fn repo_add(&mut self, params: &Params) -> Outcome {
        let (paths, scans) = (params.texts("paths")?, params.texts("scan")?);
        if paths.is_empty() && scans.is_empty() {
            return Err(Failure::usage(t!("Cần paths hoặc scan.")));
        }
        let mut roots: Vec<String> = Vec::new();
        for path in &paths {
            let root = git::repository(Path::new(&expanded(path)))?.to_string_lossy().into_owned();
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        for directory in &scans {
            for root in scan_repos(Path::new(&expanded(directory)))? {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        let before = self.config()?;
        let added: Vec<String> = roots.iter().filter(|root| !before.repos.iter().any(|known| same_path(Path::new(known), Path::new(root)))).cloned().collect();
        let adding = added.clone();
        self.save(move |current| {
            let mut repos = current.repos.clone();
            for root in &adding {
                if !repos.contains(root) {
                    repos.push(root.clone());
                }
            }
            Ok(Config { repos, ..current.clone() })
        })?;
        for root in &added {
            self.log(&t!("Đã thêm repo: {0}", root), "repo.add", Some(root), Level::Success);
        }
        let already: Vec<&String> = roots.iter().filter(|root| !added.contains(root)).collect();
        Ok(json!({"added": added, "alreadyInWorkspace": already}))
    }

    pub(super) fn repo_remove(&mut self, params: &Params) -> Outcome {
        let config = self.config()?;
        let mut removed = Vec::new();
        for name in params.texts("repos")? {
            let root = resolve(&config, std::slice::from_ref(&name))?.remove(0);
            if !config.repos.contains(&root) {
                return Err(Failure::usage(t!("{0} không nằm trong workspace.", name)));
            }
            removed.push(root);
        }
        let removing = removed.clone();
        self.save(move |current| {
            let mut next = current.clone();
            next.repos.retain(|root| !removing.contains(root));
            if let Some(metadata) = next.metadata.as_mut() {
                metadata.retain(|root, _| !removing.contains(root));
            }
            if next.active_repo.as_ref().is_some_and(|active| removing.contains(active)) {
                next.active_repo = None;
            }
            Ok(next)
        })?;
        for root in &removed {
            self.log(&t!("Đã gỡ repo khỏi workspace: {0}", root), "repo.remove", Some(root), Level::Success);
        }
        Ok(json!({"removed": removed, "filesKept": true}))
    }

    pub(super) fn repo_edit(&mut self, params: &Params) -> Outcome {
        let root = self.repo(params)?;
        let config = self.config()?;
        if !config.repos.contains(&root) {
            return Err(Failure::usage(t!("{0} không nằm trong workspace. Thêm bằng repo_add trước.", root)));
        }
        let name = params.raw("name")?;
        let notes = params.raw("notes")?;
        let group = params.raw("group")?;
        let target = params.raw("target")?;
        if name.is_none() && notes.is_none() && group.is_none() && target.is_none() {
            return Err(Failure::usage(t!("Cần ít nhất một trong name, notes, group, target.")));
        }
        if let Some(target) = target.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            assert_merge_target(target, &config.protected())?;
        }
        let base = Path::new(&root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.clone());
        let saved = self.save(|current| {
            update_repo_info(current, &root, |info| {
                if let Some(name) = &name {
                    info.name = if name.trim().is_empty() { base.clone() } else { name.trim().to_string() };
                }
                if let Some(notes) = &notes {
                    info.notes = notes.clone();
                }
                if let Some(group) = &group {
                    info.group = kapygit_core::workspace::group_name(group);
                }
                if let Some(target) = &target {
                    info.target = Some(target.trim().to_string()).filter(|t| !t.is_empty());
                }
            })
        })?;
        self.log(&t!("Đã cập nhật thông tin repo"), "repo.edit", Some(&root), Level::Success);
        let info = saved.metadata.as_ref().and_then(|m| m.get(&root));
        Ok(json!({
            "path": root,
            "name": repo_name(&saved, &root),
            "notes": info.map(|i| i.notes.clone()),
            "group": info.and_then(|i| i.group.clone()),
            "target": merge_target(&saved, Some(&root)),
        }))
    }

    pub(super) fn settings(&self) -> Outcome {
        let config = self.config()?;
        Ok(json!({"configFile": self.file, "settings": settings_value(&config)}))
    }

    pub(super) fn settings_set(&mut self, params: &Params) -> Outcome {
        let mut changes: Vec<(&str, Value)> = Vec::new();
        for (name, key) in SETTINGS {
            if let Some(value) = params.get(name) {
                changes.push((key, value.clone()));
            }
        }
        if changes.is_empty() {
            return Err(Failure::usage(t!("Không có thiết lập nào để đổi.")));
        }
        let protected = self.config()?.protected();
        if let Some(Value::String(target)) = params.get("target") {
            assert_merge_target(target, &protected)?;
        }
        let summary: Vec<String> = changes.iter().map(|(key, value)| format!("{key}={value}")).collect();
        let saved = self.save(move |current| {
            let mut object = to_value(current);
            for (key, value) in changes {
                object.insert(key.to_string(), value);
            }
            parse_config(&Value::Object(object))
        })?;
        self.log(&t!("Đã đổi thiết lập: {0}", summary.join(", ")), "settings", None, Level::Success);
        Ok(
            json!({"settings": settings_value(&saved), "note": "A running TUI picks up the new settings when it next reads the configuration (on its next save or restart)."}),
        )
    }
}

impl Session {
    pub(super) fn selection(&self, params: &Params) -> Outcome {
        let config = self.config()?;
        let names = params.texts("repos")?;
        let roots = if names.is_empty() { config.repos.clone() } else { resolve(&config, &names)? };
        let repos: Vec<Value> = roots
            .iter()
            .map(|root| {
                let (checked, selected, known) = context(&config, root);
                json!({"path": root, "name": repo_name(&config, root), "checked": checked, "selectedBranches": selected, "knownBranches": known})
            })
            .collect();
        Ok(json!({"repos": repos, "note": "merge_plan with selection: true merges exactly these picks."}))
    }

    pub(super) fn workspace_export(&mut self, params: &Params) -> Outcome {
        let file = crate::args_absolute(&expanded(&params.required("file")?));
        let config = self.config()?;
        kapygit_core::config::profiles::export_workspace(&file, &config)?;
        self.log(&t!("Đã xuất workspace: {0}", file.display()), "workspace.export", None, Level::Success);
        Ok(json!({"file": file, "repos": config.repos.len()}))
    }

    fn replace_workspace(&mut self, next: Config, source: &str) -> Outcome {
        let next = on_this_machine(&next)?;
        let applied = next.clone();
        let saved = self.save(move |_| Ok(applied.clone()))?;
        self.log(&t!("Đã áp dụng workspace: {0}", source), "workspace.apply", None, Level::Success);
        Ok(json!({"source": source, "repos": saved.repos, "target": saved.target, "note": "A running TUI shows the new workspace after a restart."}))
    }

    pub(super) fn workspace_import(&mut self, params: &Params) -> Outcome {
        let file = crate::args_absolute(&expanded(&params.required("file")?));
        let next = kapygit_core::config::profiles::import_workspace(&file)?;
        self.replace_workspace(next, &file.to_string_lossy())
    }

    pub(super) fn presets(&self) -> Outcome {
        let presets = kapygit_core::config::profiles::list_presets(&self.file)?;
        let list: Vec<Value> = presets.iter().map(|(name, config)| json!({"name": name, "repos": config.repos, "target": config.target})).collect();
        Ok(json!({"presets": list}))
    }

    pub(super) fn preset_save(&mut self, params: &Params) -> Outcome {
        let name = params.required("name")?;
        kapygit_core::config::profiles::save_preset(&self.file, &name, &self.config()?)?;
        self.log(&t!("Đã lưu preset {0}.", name), "preset.save", None, Level::Success);
        Ok(json!({"saved": name}))
    }

    pub(super) fn preset_load(&mut self, params: &Params) -> Outcome {
        let name = params.required("name")?;
        let mut presets = kapygit_core::config::profiles::list_presets(&self.file)?;
        let Some(next) = presets.remove(&name) else { return Err(Failure::usage(t!("Không có preset {0}.", name))) };
        self.replace_workspace(next, &name)
    }

    pub(super) fn keybindings(&self) -> Outcome {
        let custom = self.config()?.keybindings.unwrap_or_default();
        let actions: Vec<Value> = kapygit_core::actions::all()
            .iter()
            .map(|action| {
                let fixed = action.group == kapygit_core::actions::Group::Navigate || ["app.quit", "app.commands"].contains(&action.id);
                json!({
                    "id": action.id,
                    "label": action.label(),
                    "defaultKey": action.key,
                    "key": custom.get(action.id).map(String::as_str).unwrap_or(action.key),
                    "screens": action.contexts.iter().map(|c| format!("{c:?}").to_lowercase()).collect::<Vec<_>>(),
                    "remappable": !fixed,
                })
            })
            .collect();
        Ok(json!({"actions": actions}))
    }

    pub(super) fn keybindings_set(&mut self, params: &Params) -> Outcome {
        let Some(Value::Object(changes)) = params.get("bindings").cloned() else {
            return Err(Failure::usage(t!("bindings phải là object action → phím.")));
        };
        let mut next = self.config()?.keybindings.unwrap_or_default();
        for (id, key) in &changes {
            match key.as_str() {
                Some("") => {
                    next.remove(id);
                }
                Some(key) => {
                    next.insert(id.clone(), key.to_string());
                }
                None => return Err(Failure::usage(t!("Phím của {0} phải là chuỗi.", id))),
            }
        }
        let validated = kapygit_core::actions::validate_bindings(&serde_json::to_value(&next).unwrap_or(Value::Null))?;
        let saved = validated.clone();
        self.save(move |current| Ok(Config { keybindings: Some(saved.clone()), ..current.clone() }))?;
        self.log(&t!("Đã lưu phím; menu và footer dùng cùng action."), "keybindings", None, Level::Success);
        Ok(json!({"keybindings": validated}))
    }
}
