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
    assert_eq!(tools, ["repos", "status", "check", "fetch", "sync", "merge_plan", "merge_apply", "merge_abort", "logs"]);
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
