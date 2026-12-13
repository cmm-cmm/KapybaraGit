//! `kapygit ai …` and `kapygit mcp` against temporary repositories, through the real binary.

use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Agent")
        .env("GIT_AUTHOR_EMAIL", "agent@example.test")
        .env("GIT_COMMITTER_NAME", "Agent")
        .env("GIT_COMMITTER_EMAIL", "agent@example.test")
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", file]);
}

struct Workspace {
    dir: PathBuf,
    repo: PathBuf,
    config: PathBuf,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A repo on `dev` with `feature/a` (one new commit), `old` (same as dev) and `main` (protected,
/// one new commit), cloned from a bare remote.
fn workspace(name: &str) -> Workspace {
    let dir = std::env::temp_dir().join(format!("kapygit-agent-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let remote = dir.join("remote.git");
    git(&dir, &["init", "-q", "--bare", "--initial-branch=dev", remote.to_str().unwrap()]);
    let repo = dir.join("repo");
    git(&dir, &["clone", "-q", remote.to_str().unwrap(), repo.to_str().unwrap()]);
    git(&repo, &["switch", "-q", "-c", "dev"]);
    // Commands that write objects themselves (annotated tags, commits) need an identity; CI
    // runners have no global one.
    git(&repo, &["config", "user.name", "Agent"]);
    git(&repo, &["config", "user.email", "agent@example.test"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    git(&repo, &["config", "tag.gpgsign", "false"]);
    commit(&repo, "base.txt", "base\n");
    git(&repo, &["push", "-q", "-u", "origin", "dev"]);
    git(&repo, &["branch", "old"]);
    for branch in ["feature/a", "main"] {
        git(&repo, &["switch", "-q", "-c", branch, "dev"]);
        commit(&repo, &format!("{}.txt", branch.replace('/', "-")), branch);
    }
    git(&repo, &["switch", "-q", "dev"]);
    let config = dir.join("config.json");
    let root = repo.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","repos":["{root}"]}}"#)).unwrap();
    Workspace { dir, repo, config }
}

fn ai(ws: &Workspace, args: &[&str]) -> (i32, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_kapygit"))
        .arg("ai")
        .args(args)
        .args(["--config", ws.config.to_str().unwrap(), "--lang", "en"])
        .current_dir(&ws.dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run kapygit ai");
    let text = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("not JSON ({error}): {text}"));
    (output.status.code().unwrap_or(-1), value)
}

#[test]
fn an_agent_reads_previews_and_merges_only_after_confirming() {
    let ws = workspace("merge");
    let (code, status) = ai(&ws, &["status"]);
    assert_eq!(code, 0, "{status}");
    let repo = &status["data"]["repos"][0];
    assert_eq!(repo["branch"], "dev");
    let branch = |name: &str| repo["branches"].as_array().unwrap().iter().find(|b| b["name"] == name).cloned().unwrap();
    assert_eq!(branch("old")["inTarget"], true);
    assert_eq!(branch("feature/a")["inTarget"], false);
    assert_eq!(branch("main")["protected"], true);
    assert_eq!(repo["branchesWithNewCommits"], 1);

    // The preview: only the branch with new commits; protected and already merged ones left out.
    let (code, plan) = ai(&ws, &["merge-plan"]);
    assert_eq!(code, 0, "{plan}");
    let sources: Vec<&str> = plan["data"]["plans"][0]["sources"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(sources, ["feature/a"]);
    assert!(plan["data"]["preview"][0].as_str().unwrap().starts_with("MERGE 1 REPO"), "{plan}");
    let file = ws.dir.join("plan.json");
    std::fs::write(&file, plan.to_string()).unwrap();

    // Without the confirmation nothing happens.
    let before = git(&ws.repo, &["rev-parse", "dev"]);
    let (code, refused) = ai(&ws, &["merge-apply", "--plan", file.to_str().unwrap()]);
    assert_eq!((code, refused["error"]["kind"].as_str()), (2, Some("confirmation_required")), "{refused}");
    assert_eq!(git(&ws.repo, &["rev-parse", "dev"]), before);

    let (code, merged) = ai(&ws, &["merge-apply", "--plan", file.to_str().unwrap(), "--yes"]);
    assert_eq!(code, 0, "{merged}");
    assert_eq!(merged["data"]["pushed"], false);
    assert_eq!(git(&ws.repo, &["merge-base", "--is-ancestor", "feature/a", "dev"]), "");
    // Nothing was pushed.
    assert_eq!(git(&ws.repo, &["rev-parse", "origin/dev"]), before);

    // The same plan again: dev moved since the preview, so it is refused.
    let (code, stale) = ai(&ws, &["merge-apply", "--plan", file.to_str().unwrap(), "--yes"]);
    assert_eq!((code, stale["error"]["kind"].as_str()), (1, Some("refused")), "{stale}");

    // The run is in the activity log the TUI shows, and the repo metadata says when it merged.
    let (_, logs) = ai(&ws, &["logs", "--level", "success"]);
    assert!(logs["data"]["entries"].as_array().unwrap().iter().any(|e| e["action"] == "merge.complete"), "{logs}");
    let (_, repos) = ai(&ws, &["repos"]);
    assert!(repos["data"]["repos"][0]["lastMergeAt"].is_string(), "{repos}");
}

#[test]
fn writes_keep_the_dirty_tree_and_protected_branch_safeguards() {
    let ws = workspace("guards");
    std::fs::write(ws.repo.join("base.txt"), "edited\n").unwrap();
    let (code, plan) = ai(&ws, &["merge-plan"]);
    assert_eq!(code, 0);
    assert!(plan["data"]["plans"].as_array().unwrap().is_empty());
    assert!(!plan["data"]["errors"].as_array().unwrap().is_empty(), "a dirty tree is reported: {plan}");
    let (code, sync) = ai(&ws, &["sync", "--yes"]);
    assert_eq!((code, sync["error"]["kind"].as_str()), (1, Some("refused")), "{sync}");
    std::fs::write(ws.repo.join("base.txt"), "base\n").unwrap();

    // A protected branch can neither be the target nor a source.
    let (_, into_main) = ai(&ws, &["merge-plan", "--target", "main"]);
    assert!(!into_main["data"]["errors"].as_array().unwrap().is_empty(), "{into_main}");
    let (_, from_main) = ai(&ws, &["merge-plan", "--branch", "main"]);
    assert!(from_main["data"]["plans"].as_array().unwrap().is_empty(), "{from_main}");

    // A plan edited to include main is refused at apply time.
    let (_, plan) = ai(&ws, &["merge-plan"]);
    let mut plans = plan["data"]["plans"].clone();
    let main = git(&ws.repo, &["rev-parse", "main"]);
    plans[0]["sources"].as_array_mut().unwrap().push(json!({"name": "main", "sha": main, "commits": 1}));
    let file = ws.dir.join("edited.json");
    std::fs::write(&file, plans.to_string()).unwrap();
    let (code, refused) = ai(&ws, &["merge-apply", "--plan", file.to_str().unwrap(), "--yes"]);
    assert_eq!(code, 1, "{refused}");
    let merged = Command::new("git").args(["merge-base", "--is-ancestor", "feature/a", "dev"]).current_dir(&ws.repo).status().unwrap();
    assert!(!merged.success(), "nothing was merged");

    // The merge operation refuses main as a source too, under its own name or another one.
    for from in ["main", "feature/a"] {
        let operation = json!({"kind": "merge", "sha": main, "from": from}).to_string();
        let (code, refused) = ai(&ws, &["operation-plan", "--repo", "repo", "--operation", &operation]);
        assert_eq!((code, refused["error"]["kind"].as_str()), (1, Some("refused")), "{from}: {refused}");
    }
    let dev = git(&ws.repo, &["rev-parse", "dev"]);
    let feature = git(&ws.repo, &["rev-parse", "feature/a"]);
    let operation = json!({"kind": "merge", "sha": feature, "from": "feature/a"}).to_string();
    let (code, plan) = ai(&ws, &["operation-plan", "--repo", "repo", "--operation", &operation]);
    assert_eq!(code, 0, "a source that is not protected still plans: {plan}");
    assert_eq!(git(&ws.repo, &["rev-parse", "dev"]), dev);
}

#[test]
fn sync_fast_forwards_from_the_remote() {
    let ws = workspace("sync");
    let other = ws.dir.join("other");
    git(&ws.dir, &["clone", "-q", ws.dir.join("remote.git").to_str().unwrap(), other.to_str().unwrap()]);
    commit(&other, "remote.txt", "remote\n");
    git(&other, &["push", "-q"]);
    let (code, synced) = ai(&ws, &["sync", "repo", "--yes"]);
    assert_eq!(code, 0, "{synced}");
    assert_eq!(git(&ws.repo, &["rev-parse", "dev"]), git(&other, &["rev-parse", "HEAD"]));
    let (code, unknown) = ai(&ws, &["status", "--repo", "no-such-repo"]);
    assert_eq!((code, unknown["error"]["kind"].as_str()), (2, Some("usage")));
}

#[test]
fn pull_all_fast_forwards_and_creates_branches_and_reports_what_it_skipped() {
    let ws = workspace("pull-all");
    let other = ws.dir.join("other");
    git(&ws.dir, &["clone", "-q", ws.dir.join("remote.git").to_str().unwrap(), other.to_str().unwrap()]);
    commit(
        &other,
        "remote.txt",
        "remote
",
    );
    git(&other, &["push", "-q"]);
    git(&other, &["switch", "-q", "-c", "shared"]);
    commit(
        &other,
        "shared.txt",
        "shared
",
    );
    git(&other, &["push", "-q", "-u", "origin", "shared"]);
    // The checked-out dev has changes: it stays, the rest still moves.
    std::fs::write(
        ws.repo.join("base.txt"),
        "changed
",
    )
    .unwrap();
    let before = git(&ws.repo, &["rev-parse", "dev"]);
    let (code, pulled) = ai(&ws, &["pull_all", "--yes"]);
    assert_eq!(code, 0, "{pulled}");
    let repo = &pulled["data"]["pulled"][0];
    assert_eq!(repo["created"][0]["branch"], "shared", "{pulled}");
    assert_eq!(repo["skipped"][0]["branch"], "dev", "{pulled}");
    assert_eq!(git(&ws.repo, &["rev-parse", "dev"]), before);
    assert_eq!(git(&ws.repo, &["rev-parse", "shared"]), git(&other, &["rev-parse", "shared"]));
    git(&ws.repo, &["checkout", "--", "base.txt"]);
    let (code, pulled) = ai(&ws, &["pull_all", "--yes"]);
    assert_eq!((code, pulled["data"]["pulled"][0]["updated"][0]["commits"].as_u64()), (0, Some(1)), "{pulled}");
}

#[test]
fn pull_fast_forwards_and_reports_a_divergence_without_touching_it() {
    let ws = workspace("pull");
    let other = ws.dir.join("other");
    git(&ws.dir, &["clone", "-q", ws.dir.join("remote.git").to_str().unwrap(), other.to_str().unwrap()]);
    commit(&other, "remote.txt", "remote\n");
    git(&other, &["push", "-q"]);
    let (code, refused) = ai(&ws, &["pull"]);
    assert_eq!((code, refused["error"]["kind"].as_str()), (2, Some("confirmation_required")), "{refused}");
    let (code, pulled) = ai(&ws, &["pull", "--yes"]);
    assert_eq!((code, pulled["data"]["pulled"].as_u64()), (0, Some(1)), "{pulled}");
    assert_eq!(git(&ws.repo, &["rev-parse", "dev"]), git(&other, &["rev-parse", "HEAD"]));
    let (_, again) = ai(&ws, &["pull", "--yes"]);
    assert_eq!(again["data"]["upToDate"], true, "{again}");
    // Both sides move: nothing is changed, the answer says how to combine them.
    commit(&ws.repo, "local.txt", "local\n");
    commit(&other, "remote2.txt", "remote\n");
    git(&other, &["push", "-q"]);
    let local = git(&ws.repo, &["rev-parse", "dev"]);
    let (code, diverged) = ai(&ws, &["pull", "--yes"]);
    assert_eq!((code, diverged["error"]["kind"].as_str()), (1, Some("refused")), "{diverged}");
    assert_eq!((diverged["data"]["ahead"].as_u64(), diverged["data"]["behind"].as_u64()), (Some(1), Some(1)), "{diverged}");
    assert_eq!(git(&ws.repo, &["rev-parse", "dev"]), local);
}

#[test]
fn commit_suggestions_and_commit_and_push_behind_one_plan() {
    let ws = workspace("commit-push");
    git(&ws.repo, &["switch", "-q", "-c", "feature/ABC-12-login"]);
    git(&ws.repo, &["push", "-q", "-u", "origin", "feature/ABC-12-login"]);
    let (code, suggest) = ai(&ws, &["commit_suggest"]);
    assert_eq!(code, 0, "{suggest}");
    assert_eq!((suggest["data"]["prefix"].as_str(), suggest["data"]["staged"].as_bool()), (Some("ABC-12: "), Some(false)), "{suggest}");
    assert!(suggest["data"]["recent"].as_array().unwrap().iter().any(|s| s.as_str() == Some("base.txt")), "{suggest}");
    std::fs::write(ws.repo.join("login.txt"), "login\n").unwrap();
    let (code, plan) = ai(&ws, &["commit_push_plan", "--message", "ABC-12: Add login", "--all"]);
    assert_eq!(code, 0, "{plan}");
    assert!(plan["data"]["preview"].as_array().unwrap().iter().any(|line| line.as_str().unwrap_or("").contains("login.txt")), "{plan}");
    let file = ws.dir.join("commit-push.json");
    std::fs::write(&file, plan.to_string()).unwrap();
    let (code, refused) = ai(&ws, &["commit_push_apply", "--plan", file.to_str().unwrap()]);
    assert_eq!((code, refused["error"]["kind"].as_str()), (2, Some("confirmation_required")), "{refused}");
    let (code, done) = ai(&ws, &["commit_push_apply", "--plan", file.to_str().unwrap(), "--yes"]);
    assert_eq!(code, 0, "{done}");
    let head = git(&ws.repo, &["rev-parse", "HEAD"]);
    assert_eq!(done["data"]["head"].as_str(), Some(head.as_str()));
    assert_eq!(git(&ws.dir.join("remote.git"), &["rev-parse", "feature/ABC-12-login"]), head);
    assert_eq!(git(&ws.repo, &["log", "-1", "--format=%s"]), "ABC-12: Add login");
}

#[test]
fn the_mcp_server_lists_and_calls_the_same_tools() {
    let ws = workspace("mcp");
    let mut child = Command::new(env!("CARGO_BIN_EXE_kapygit"))
        .args(["mcp", "--config", ws.config.to_str().unwrap(), "--lang", "en"])
        .current_dir(&ws.dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let messages = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "merge_plan", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "sync", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "bogus", "arguments": {}}}),
    ];
    {
        let mut stdin = child.stdin.take().unwrap();
        for message in &messages {
            writeln!(stdin, "{message}").unwrap();
        }
    }
    let output = child.wait_with_output().unwrap();
    let replies: Vec<Value> = String::from_utf8_lossy(&output.stdout).lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(replies.len(), 5, "notifications get no reply: {replies:?}");
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "kapybara-git");
    let tools: Vec<&str> = replies[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    // The tool list and `kapygit ai help` come from the same table.
    let (_, help) = ai(&ws, &["help"]);
    let commands: Vec<String> = help["data"]["commands"].as_array().unwrap().iter().map(|c| c["tool"].as_str().unwrap().to_string()).collect();
    assert_eq!(tools, commands);
    for name in [
        "status",
        "merge_plan",
        "graph",
        "commit",
        "diff",
        "inspect",
        "branch_create",
        "tag_push",
        "transfer_plan",
        "operation_plan",
        "settings_set",
        "repo_add",
    ] {
        assert!(tools.contains(&name), "{name} missing from {tools:?}");
    }
    let sync = replies[1]["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "sync").unwrap();
    assert_eq!(sync["annotations"]["destructiveHint"], true);
    assert_eq!(sync["inputSchema"]["required"], json!(["confirm"]));
    let plan = &replies[2]["result"];
    assert_eq!(plan["isError"], false);
    assert_eq!(plan["structuredContent"]["data"]["plans"][0]["sources"][0]["name"], "feature/a");
    assert_eq!(replies[3]["result"]["isError"], true);
    assert_eq!(replies[3]["result"]["structuredContent"]["error"]["kind"], "confirmation_required");
    assert_eq!(replies[4]["error"]["code"], -32602);
}

fn data(ws: &Workspace, args: &[&str]) -> Value {
    let (code, value) = ai(ws, args);
    assert_eq!(code, 0, "kapygit ai {args:?}: {value}");
    value["data"].clone()
}

/// Writes the `data` of a plan command to a file and returns its path.
fn plan_file(ws: &Workspace, name: &str, value: &Value) -> String {
    let file = ws.dir.join(name);
    std::fs::write(&file, value.to_string()).unwrap();
    file.to_string_lossy().into_owned()
}

#[test]
fn history_reads_cover_the_branch_page() {
    let ws = workspace("history");
    let graph = data(&ws, &["graph", "--repo", "repo", "--limit", "10"]);
    let subjects: Vec<&str> = graph["commits"].as_array().unwrap().iter().map(|c| c["subject"].as_str().unwrap()).collect();
    assert!(subjects.contains(&"feature-a.txt") && subjects.contains(&"base.txt"), "{subjects:?}");
    assert!(graph.get("rows").is_none(), "lanes only on request");
    assert!(data(&ws, &["graph", "--repo", "repo", "--lanes"])["rows"].is_array());
    let sha = git(&ws.repo, &["rev-parse", "feature/a"]);
    let commit = data(&ws, &["commit", "--repo", "repo", "--sha", "feature/a"]);
    assert_eq!(commit["sha"], sha.as_str());
    assert_eq!(commit["files"][0]["path"], "feature-a.txt");
    let diff = data(&ws, &["diff", "--repo", "repo", "--sha", &sha, "--file", "feature-a.txt"]);
    assert_eq!(diff["additions"], 1);
    let compare = data(&ws, &["compare", "--repo", "repo", "--from", "dev", "--to", "feature/a"]);
    assert_eq!(compare["files"].as_array().unwrap().len(), 1);
    assert_eq!(data(&ws, &["compare-diff", "--repo", "repo", "--from", "dev", "--to", "feature/a", "--file", "0"])["additions"], 1);
    let branches = data(&ws, &["branches", "--repo", "repo"]);
    assert!(branches["branches"].as_array().unwrap().iter().any(|b| b["name"] == "origin/dev" && b["kind"] == "remote"), "{branches}");
    std::fs::write(ws.repo.join("new.txt"), "new\n").unwrap();
    let working = data(&ws, &["inspect", "--repo", "repo", "--kind", "working"]);
    assert!(working["items"].as_array().unwrap().iter().any(|item| item["id"] == "new.txt"), "{working}");
    assert!(data(&ws, &["inspect-diff", "--repo", "repo", "--kind", "working", "--id", "new.txt"])["diff"].as_str().unwrap().contains("new"));
    let (code, bad) = ai(&ws, &["inspect", "--repo", "repo", "--kind", "nope"]);
    assert_eq!((code, bad["error"]["kind"].as_str()), (2, Some("usage")));
}

#[test]
fn stage_and_commit_go_through_a_plan_that_goes_stale() {
    let ws = workspace("commit");
    git(&ws.repo, &["switch", "-q", "feature/a"]);
    git(&ws.repo, &["config", "user.name", "Agent"]);
    git(&ws.repo, &["config", "user.email", "agent@example.test"]);
    git(&ws.repo, &["config", "commit.gpgsign", "false"]);
    std::fs::write(ws.repo.join("work.txt"), "work\n").unwrap();
    let stage = data(&ws, &["operation-plan", "--repo", "repo", "--operation", r#"{"kind":"stage","paths":["work.txt"]}"#]);
    assert!(!stage["preview"].as_array().unwrap().is_empty());
    let file = plan_file(&ws, "stage.json", &stage);
    // Something changes after the preview: the plan is refused.
    std::fs::write(ws.repo.join("other.txt"), "other\n").unwrap();
    let (code, stale) = ai(&ws, &["operation-apply", "--plan", &file, "--yes"]);
    assert_eq!((code, stale["error"]["kind"].as_str()), (1, Some("refused")), "{stale}");
    std::fs::remove_file(ws.repo.join("other.txt")).unwrap();
    let stage = data(&ws, &["operation-plan", "--repo", "repo", "--operation", r#"{"kind":"stage","paths":["work.txt"]}"#]);
    let file = plan_file(&ws, "stage.json", &stage);
    let (code, refused) = ai(&ws, &["operation-apply", "--plan", &file]);
    assert_eq!(code, 2, "no confirmation: {refused}");
    data(&ws, &["operation-apply", "--plan", &file, "--yes"]);
    let commit = data(&ws, &["operation-plan", "--repo", "repo", "--operation", r#"{"kind":"commit","message":"Add work"}"#]);
    let file = plan_file(&ws, "commit.json", &commit);
    let applied = data(&ws, &["operation-apply", "--plan", &file, "--yes"]);
    assert_eq!(applied["uncommittedChanges"], 0);
    assert_eq!(git(&ws.repo, &["log", "-1", "--format=%s"]), "Add work");

    // Reword the new commit through the same plan/apply, keeping its body.
    let head = git(&ws.repo, &["rev-parse", "HEAD"]);
    let operation = json!({"kind": "reword", "sha": head, "message": "Add work, reworded", "keep_body": true}).to_string();
    let reword = data(&ws, &["operation-plan", "--repo", "repo", "--operation", &operation]);
    let file = plan_file(&ws, "reword.json", &reword);
    data(&ws, &["operation-apply", "--plan", &file, "--yes"]);
    assert_eq!(git(&ws.repo, &["log", "-1", "--format=%s"]), "Add work, reworded");

    // A protected branch is read-only.
    git(&ws.repo, &["switch", "-q", "main"]);
    let (code, protected) = ai(&ws, &["operation-plan", "--repo", "repo", "--operation", r#"{"kind":"commit","message":"x"}"#]);
    assert_eq!((code, protected["error"]["kind"].as_str()), (1, Some("refused")), "{protected}");
    // Checkout leaves it, though: it writes nothing on main.
    let checkout = data(&ws, &["operation-plan", "--repo", "repo", "--operation", r#"{"kind":"checkout","branch":"feature/a"}"#]);
    let file = plan_file(&ws, "checkout.json", &checkout);
    data(&ws, &["operation-apply", "--plan", &file, "--yes"]);
    assert_eq!(git(&ws.repo, &["branch", "--show-current"]), "feature/a");
}

#[test]
fn branches_tags_and_a_push_of_one_branch() {
    let ws = workspace("refs");
    data(&ws, &["branch-create", "--repo", "repo", "--name", "topic", "--from", "feature/a", "--yes"]);
    assert_eq!(git(&ws.repo, &["rev-parse", "topic"]), git(&ws.repo, &["rev-parse", "feature/a"]));
    data(&ws, &["branch-rename", "--repo", "repo", "--name", "topic", "--new-name", "topic2", "--yes"]);
    let (code, protected) = ai(&ws, &["branch-create", "--repo", "repo", "--name", "master", "--yes"]);
    assert_eq!(code, 1, "{protected}");
    // A stale expected SHA is refused.
    let (code, moved) = ai(&ws, &["branch-delete", "--repo", "repo", "--name", "topic2", "--sha", &git(&ws.repo, &["rev-parse", "dev"]), "--yes"]);
    assert_eq!(code, 1, "{moved}");

    data(&ws, &["tag-create", "--repo", "repo", "--name", "v1.0.0", "--message", "First", "--yes"]);
    let tags = data(&ws, &["inspect", "--repo", "repo", "--kind", "tags"]);
    assert!(tags["items"].as_array().unwrap().iter().any(|t| t["label"].as_str().unwrap_or_default().contains("v1.0.0")), "{tags}");
    data(&ws, &["tag-push", "--repo", "repo", "--name", "v1.0.0", "--remote", "origin", "--yes"]);
    let remote = ws.dir.join("remote.git");
    assert!(!git(&remote, &["tag", "--list", "v1.0.0"]).is_empty());
    data(&ws, &["tag-delete", "--repo", "repo", "--name", "v1.0.0", "--yes"]);

    // Push one branch: preview, then apply.
    let push = data(&ws, &["transfer-plan", "--repo", "repo", "--direction", "push", "--branch", "feature/a", "--remote", "origin"]);
    let file = plan_file(&ws, "push.json", &push);
    let pushed = data(&ws, &["transfer-apply", "--plan", &file, "--yes"]);
    assert_eq!(pushed["pushed"], true);
    assert_eq!(git(&remote, &["rev-parse", "feature/a"]), git(&ws.repo, &["rev-parse", "feature/a"]));
    // main is protected: no push.
    let (code, main) = ai(&ws, &["transfer-plan", "--repo", "repo", "--direction", "push", "--branch", "main", "--remote", "origin"]);
    assert_eq!(code, 1, "{main}");
}

#[test]
fn the_workspace_list_and_settings_change_through_the_configuration() {
    let ws = workspace("config");
    let extra = ws.dir.join("extra");
    std::fs::create_dir_all(&extra).unwrap();
    git(&extra, &["init", "-q", "--initial-branch=dev"]);
    let added = data(&ws, &["repo-add", "--paths", extra.to_str().unwrap()]);
    assert_eq!(added["added"].as_array().unwrap().len(), 1);
    assert_eq!(data(&ws, &["repo-add", "--scan", ws.dir.to_str().unwrap()])["added"].as_array().unwrap().len(), 0);
    data(&ws, &["repo-edit", "--repo", "extra", "--name", "Extra tools", "--group", "tools", "--target", "dev"]);
    let repos = data(&ws, &["repos"]);
    let entry = repos["repos"].as_array().unwrap().iter().find(|r| r["name"] == "Extra tools").cloned().expect("renamed");
    assert_eq!(entry["group"], "tools");
    data(&ws, &["repo-remove", "Extra tools"]);
    assert_eq!(data(&ws, &["repos"])["repos"].as_array().unwrap().len(), 1);
    assert!(extra.join(".git").is_dir(), "files stay on disk");

    let settings = data(&ws, &["settings-set", "--workers", "3", "--no-return-after-merge", "--icons", "ascii", "--protected-branches", "release"]);
    assert_eq!(settings["settings"]["workers"], 3);
    assert_eq!(settings["settings"]["return_after_merge"], false);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&ws.config).unwrap()).unwrap();
    assert_eq!((saved["workerCount"].clone(), saved["icons"].clone()), (json!(3), json!("ascii")));
    // Invalid values are refused and nothing is saved.
    let (code, invalid) = ai(&ws, &["settings-set", "--workers", "9"]);
    assert_ne!(code, 0, "{invalid}");
    assert_eq!(data(&ws, &["settings"])["settings"]["workers"], 3);
    // The protected branch now guards merges.
    let (_, plan) = ai(&ws, &["merge-plan", "--target", "release"]);
    assert!(!plan["data"]["errors"].as_array().unwrap().is_empty(), "{plan}");
}

#[test]
fn mcp_install_registers_the_server_with_codex_and_opencode() {
    let ws = workspace("clients");
    let home = ws.dir.join("home");
    std::fs::create_dir_all(home.join("codex")).unwrap();
    std::fs::write(home.join("codex/config.toml"), "model = \"gpt-5\"\n").unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_kapygit"))
            .arg("mcp")
            .args(args)
            .args(["--config", ws.config.to_str().unwrap(), "--command", "kapygit", "--lang", "en"])
            .current_dir(&ws.dir)
            .env("HOME", &home)
            .env("CODEX_HOME", home.join("codex"))
            .env("XDG_CONFIG_HOME", home.join("xdg"))
            .output()
            .unwrap();
        (output.status.code().unwrap_or(-1), String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let config = ws.config.to_string_lossy().replace('\\', "\\\\");
    for _ in 0..2 {
        assert_eq!(run(&["install", "codex"]).0, 0);
    }
    let toml = std::fs::read_to_string(home.join("codex/config.toml")).unwrap();
    assert_eq!(
        toml,
        format!(
            "model = \"gpt-5\"\n\n[mcp_servers.kapybara-git]\ncommand = \"kapygit\"\nargs = [\"mcp\", \"--config\", \"{config}\"]\ntool_timeout_sec = 600\n"
        )
    );
    assert!(home.join("codex/config.toml.bak").exists());

    assert_eq!(run(&["install", "opencode"]).0, 0);
    let opencode: Value = serde_json::from_str(&std::fs::read_to_string(home.join("xdg/opencode/opencode.json")).unwrap()).unwrap();
    assert_eq!(
        opencode["mcp"]["kapybara-git"],
        json!({"type": "local", "command": ["kapygit", "mcp", "--config", ws.config.to_string_lossy()], "enabled": true})
    );
    assert_eq!(run(&["install", "opencode", "--project"]).0, 0);
    assert!(ws.dir.join("opencode.json").exists());
    assert_eq!(run(&["install", "claude-code", "--project"]).0, 0);
    let claude: Value = serde_json::from_str(&std::fs::read_to_string(ws.dir.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(claude["mcpServers"]["kapybara-git"]["command"], "kapygit");

    // A file with comments is left alone.
    std::fs::write(ws.dir.join("opencode.json"), "{ // mine\n}").unwrap();
    let (code, printed) = run(&["install", "opencode", "--project"]);
    assert_eq!(code, 1);
    assert!(printed.contains("\"kapybara-git\""), "the entry is printed instead: {printed}");
    assert_eq!(std::fs::read_to_string(ws.dir.join("opencode.json")).unwrap(), "{ // mine\n}");
    let (code, snippet) = run(&["config", "codex"]);
    assert_eq!(code, 0);
    assert!(snippet.contains("[mcp_servers.kapybara-git]") && snippet.contains("codex mcp add kapybara-git -- kapygit mcp --config"), "{snippet}");
}

#[test]
fn mcp_install_registers_the_server_with_antigravity() {
    let ws = workspace("antigravity");
    let run = |home: &Path, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kapygit"))
            .arg("mcp")
            .args(args)
            .args(["--command", "kapygit", "--lang", "en"])
            .current_dir(&ws.dir)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .status()
            .unwrap()
            .code()
    };
    let home = ws.dir.join("home");
    assert_eq!(run(&home, &["install", "antigravity"]), Some(0));
    let file = home.join(".gemini/config/mcp_config.json");
    let value: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(value, json!({"mcpServers": {"kapybara-git": {"command": "kapygit", "args": ["mcp"]}}}));
    assert_eq!(run(&home, &["install", "antigravity", "--project"]), Some(0));
    assert!(ws.dir.join(".agents/mcp_config.json").exists());

    // Older versions read ~/.gemini/antigravity/: used when it is the only file there.
    let older_home = ws.dir.join("older");
    let older = older_home.join(".gemini/antigravity/mcp_config.json");
    std::fs::create_dir_all(older.parent().unwrap()).unwrap();
    std::fs::write(&older, r#"{"mcpServers": {"other": {"command": "o"}}}"#).unwrap();
    assert_eq!(run(&older_home, &["install", "agy"]), Some(0));
    let value: Value = serde_json::from_str(&std::fs::read_to_string(&older).unwrap()).unwrap();
    assert_eq!(value["mcpServers"]["other"]["command"], "o");
    assert_eq!(value["mcpServers"]["kapybara-git"]["command"], "kapygit");
    assert!(!older_home.join(".gemini/config/mcp_config.json").exists());
}

#[test]
fn presets_bundles_keys_identity_and_the_tui_selection() {
    let ws = workspace("more");
    // The TUI's picks: only feature/a is selected in this repository.
    let mut saved: Value = serde_json::from_str(&std::fs::read_to_string(&ws.config).unwrap()).unwrap();
    let root = saved["repos"][0].as_str().unwrap().to_string();
    saved["metadata"] = json!({ root.clone(): {"name": "repo", "notes": "", "addedAt": "2026-01-01T00:00:00.000Z", "context": {"checked": true, "selected": ["feature/a"], "known": ["feature/a", "old"]}} });
    std::fs::write(&ws.config, saved.to_string()).unwrap();
    assert_eq!(data(&ws, &["selection"])["repos"][0]["selectedBranches"], json!(["feature/a"]));
    let plan = data(&ws, &["merge-plan", "--selection"]);
    let sources: Vec<&str> = plan["plans"][0]["sources"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(sources, ["feature/a"]);
    let (code, both) = ai(&ws, &["merge-plan", "--selection", "--branch", "old"]);
    assert_eq!(code, 2, "{both}");

    // Export, change, import back (confirmed).
    let bundle = ws.dir.join("bundle.json");
    data(&ws, &["workspace-export", "--file", bundle.to_str().unwrap()]);
    data(&ws, &["settings-set", "--target", "main-line"]);
    let (code, refused) = ai(&ws, &["workspace-import", "--file", bundle.to_str().unwrap()]);
    assert_eq!((code, refused["error"]["kind"].as_str()), (2, Some("confirmation_required")));
    data(&ws, &["workspace-import", "--file", bundle.to_str().unwrap(), "--yes"]);
    assert_eq!(data(&ws, &["settings"])["settings"]["target"], "dev");
    data(&ws, &["preset-save", "--name", "daily"]);
    assert_eq!(data(&ws, &["presets"])["presets"][0]["name"], "daily");
    data(&ws, &["settings-set", "--target", "other"]);
    data(&ws, &["preset-load", "--name", "daily", "--yes"]);
    assert_eq!(data(&ws, &["settings"])["settings"]["target"], "dev");

    // Keys: remap, restore, refuse fixed ones.
    let keys = data(&ws, &["keybindings"]);
    let action = keys["actions"].as_array().unwrap().iter().find(|a| a["remappable"] == true).unwrap()["id"].as_str().unwrap().to_string();
    let set = data(&ws, &["keybindings-set", "--bindings", &json!({ action.clone(): "%" }).to_string()]);
    assert_eq!(set["keybindings"][&action], "%");
    assert!(data(&ws, &["keybindings-set", "--bindings", &json!({ action.clone(): "" }).to_string()])["keybindings"].get(&action).is_none());
    let (code, _) = ai(&ws, &["keybindings-set", "--bindings", r#"{"app.quit": "x"}"#]);
    assert_eq!(code, 1);

    // A local identity removed in favor of the global one.
    git(&ws.repo, &["config", "user.name", "Local Name"]);
    data(&ws, &["identity-inherit", "--repo", "repo", "--yes"]);
    assert!(Command::new("git").args(["config", "--local", "user.name"]).current_dir(&ws.repo).output().unwrap().stdout.is_empty());
}

#[test]
fn the_mcp_server_offers_prompts_resources_and_the_guide() {
    let ws = workspace("prompts");
    let mut child = Command::new(env!("CARGO_BIN_EXE_kapygit"))
        .args(["mcp", "--config", ws.config.to_str().unwrap(), "--lang", "en"])
        .current_dir(&ws.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for message in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "prompts/list"}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "prompts/get", "params": {"name": "commit_changes", "arguments": {"repo": "repo"}}}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "resources/list"}),
            json!({"jsonrpc": "2.0", "id": 5, "method": "resources/read", "params": {"uri": "kapygit://status"}}),
            json!({"jsonrpc": "2.0", "id": 6, "method": "resources/read", "params": {"uri": "kapygit://guide"}}),
            json!({"jsonrpc": "2.0", "id": 7, "method": "prompts/get", "params": {"name": "commit_changes", "arguments": {}}}),
        ] {
            writeln!(stdin, "{message}").unwrap();
        }
    }
    let output = child.wait_with_output().unwrap();
    let replies: Vec<Value> = String::from_utf8_lossy(&output.stdout).lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert!(replies[0]["result"]["capabilities"]["prompts"].is_object() && replies[0]["result"]["capabilities"]["resources"].is_object());
    assert!(replies[1]["result"]["prompts"].as_array().unwrap().iter().any(|p| p["name"] == "merge_new_branches"));
    assert!(replies[2]["result"]["messages"][0]["content"]["text"].as_str().unwrap().contains("repository repo"));
    assert_eq!(replies[3]["result"]["resources"].as_array().unwrap().len(), 5);
    let status: Value = serde_json::from_str(replies[4]["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(status["data"]["repos"][0]["branch"], "dev");
    assert!(replies[5]["result"]["contents"][0]["text"].as_str().unwrap().starts_with("# Kapybara Git for AI agents"));
    assert_eq!(replies[6]["error"]["code"], -32602, "a missing required argument");
}

#[test]
fn skills_and_the_other_clients_install_into_their_folders() {
    let ws = workspace("skills");
    let home = ws.dir.join("home");
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_kapygit"))
            .args(args)
            .args(["--lang", "en"])
            .current_dir(&ws.dir)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("CODEX_HOME", home.join(".codex"))
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("APPDATA", home.join("AppData"))
            .output()
            .unwrap();
        (output.status.code(), String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let (code, guide) = run(&["ai", "guide"]);
    assert_eq!(code, Some(0));
    assert!(guide.contains("kapygit ai merge-plan"));
    assert_eq!(run(&["ai", "skill", "install", "claude-code"]).0, Some(0));
    let skill = std::fs::read_to_string(home.join(".claude/skills/kapybara-git/SKILL.md")).unwrap();
    assert!(skill.starts_with("---\nname: kapybara-git\n"));
    assert_eq!(run(&["ai", "skill", "install", "codex", "--project"]).0, Some(0));
    assert!(ws.dir.join(".agents/skills/kapybara-git/SKILL.md").exists());
    assert_eq!(run(&["ai", "skill", "install", "codex"]).0, Some(0));
    // Codex reads user skills from ~/.agents/skills, not from $CODEX_HOME (set above).
    assert!(home.join(".agents/skills/kapybara-git/SKILL.md").exists());
    assert!(!home.join(".codex/skills").exists());

    for (client, file) in [("cursor", ".cursor/mcp.json"), ("gemini", ".gemini/settings.json"), ("windsurf", ".codeium/windsurf/mcp_config.json")] {
        assert_eq!(run(&["mcp", "install", client, "--command", "kapygit"]).0, Some(0), "{client}");
        let value: Value = serde_json::from_str(&std::fs::read_to_string(home.join(file)).unwrap()).unwrap();
        assert_eq!(value["mcpServers"]["kapybara-git"]["command"], "kapygit", "{client}");
    }
    assert_eq!(run(&["mcp", "install", "vscode", "--project", "--command", "kapygit"]).0, Some(0));
    let vscode: Value = serde_json::from_str(&std::fs::read_to_string(ws.dir.join(".vscode/mcp.json")).unwrap()).unwrap();
    assert_eq!(vscode["servers"]["kapybara-git"], json!({"type": "stdio", "command": "kapygit", "args": ["mcp"]}));
    let (code, status) = run(&["mcp", "status"]);
    assert_eq!(code, Some(0));
    let line = |client: &str, scope: &str| status.lines().find(|l| l.starts_with(client) && l.contains(scope)).unwrap_or_default().to_string();
    assert!(line("cursor", "user").contains("installed"), "{status}");
    assert!(line("vscode", "project").contains("installed"), "{status}");
    assert!(line("codex ", "user").contains("no file"), "{status}");
}

#[test]
fn a_command_that_panics_fails_alone() {
    let ws = workspace("panic");
    let output = Command::new(env!("CARGO_BIN_EXE_kapygit"))
        .args(["ai", "status", "--config", ws.config.to_str().unwrap(), "--lang", "en"])
        .env("KAPYGIT_TEST_PANIC", "status")
        .output()
        .unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!((output.status.code(), value["error"]["kind"].as_str()), (Some(1), Some("internal")), "{value}");
    assert!(String::from_utf8_lossy(&output.stderr).is_empty(), "the panic goes to crash.log, not stderr");
    assert!(std::fs::read_to_string(ws.dir.join("config.logs/crash.log")).unwrap().contains("test panic in status"));

    let mut child = Command::new(env!("CARGO_BIN_EXE_kapygit"))
        .args(["mcp", "--config", ws.config.to_str().unwrap(), "--lang", "en"])
        .env("KAPYGIT_TEST_PANIC", "status")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "status", "arguments": {}}})).unwrap();
        writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "repos", "arguments": {}}})).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    let replies: Vec<Value> = String::from_utf8_lossy(&output.stdout).lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(replies[0]["result"]["isError"], true);
    assert_eq!(replies[1]["result"]["isError"], false, "the server keeps serving");
}

/// Without a usable Git the agent says why and what to run, in data an agent can act on; the TUI
/// shows the same steps instead of starting. A fake `git` stands in for an old and a hung one.
#[cfg(unix)]
#[test]
fn an_unusable_git_is_reported_with_the_steps_that_fix_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("kapygit-agent-nogit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let run = |script: &str, args: &[&str]| {
        let bin = dir.join(format!("bin-{}", script.len()));
        std::fs::create_dir_all(&bin).unwrap();
        let git = bin.join("git");
        std::fs::write(&git, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_kapygit"))
            .args(args)
            .args(["--config", dir.join("config.json").to_str().unwrap(), "--lang", "en"])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("HOME", &dir)
            .stdin(Stdio::null())
            .output()
            .expect("run kapygit");
        (output.status.code().unwrap_or(-1), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
    };
    // Too old: the agent gets the problem, the version found, the minimum and update steps.
    let (code, stdout, _) = run("echo 'git version 2.30.1'", &["ai", "status"]);
    let value: Value = serde_json::from_str(&stdout).unwrap_or_else(|error| panic!("not JSON ({error}): {stdout}"));
    assert_eq!(code, 1, "{value}");
    assert_eq!(value["error"]["kind"], "git_unavailable");
    let git = &value["data"]["git"];
    assert_eq!(
        (git["problem"].as_str(), git["found"].as_str(), git["minimum"].as_str()),
        (Some("outdated"), Some("git version 2.30.1"), Some("2.38.2")),
        "{value}"
    );
    assert!(!git["steps"].as_array().unwrap().is_empty() && value["data"]["next"].is_string(), "{value}");
    // Hung: no install steps, a hint to check PATH and permissions; the TUI exits with the same.
    let (code, _, stderr) = run("sleep 30", &[]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("Git is not ready") && stderr.contains("did not respond") && stderr.contains("git --version"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}
