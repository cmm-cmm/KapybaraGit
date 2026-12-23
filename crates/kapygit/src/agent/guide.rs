//! What tells an AI agent how to use Kapybara Git, generated from [`catalog`](super::catalog):
//!
//! - `kapygit ai guide`: the whole guide in Markdown;
//! - `kapygit ai skill install <client>`: the guide as an agent skill (`SKILL.md`) for Claude Code
//!   or Codex;
//! - the MCP prompts (ready-made workflows) and resources (workspace, status, selection, log, guide)
//!   of `kapygit mcp`.

use super::Session;
use super::catalog::{COMMANDS, Command, Effect, Kind};
use kapygit_core::t;
use serde_json::{Value, json};
use std::path::PathBuf;

const SKILL_NAME: &str = "kapybara-git";
const SKILL_DESCRIPTION: &str = "Manage a workspace of many local Git repositories with Kapybara Git (`kapygit ai`): status across repositories, fast-forward sync, previewed merges of feature branches into each repository's target, branches, tags, commits, diffs, stash, rebase, bisect, worktrees and single-branch pull/push. Use it when the user works with several repositories at once, wants feature branches merged into dev, or asks for anything Kapybara Git does.";

fn usage(command: &Command) -> String {
    let mut line = format!("kapygit ai {}", command.name.replace('_', "-"));
    for param in command.params.iter().filter(|p| p.required && p.name != "confirm") {
        let flag = param.name.replace('_', "-");
        line.push_str(&match param.kind {
            Kind::Object | Kind::Objects => format!(" --{flag} <json|file>"),
            Kind::Flag => format!(" --{flag}"),
            _ => format!(" --{flag} <{flag}>"),
        });
    }
    if command.effect.needs_confirmation() {
        line.push_str(" --yes");
    }
    line
}

/// The guide in Markdown.
pub fn markdown() -> String {
    let mut out = String::from(
        "# Kapybara Git for AI agents\n\n\
Kapybara Git manages a workspace of local Git repositories. Every feature of its terminal UI is a command of `kapygit ai` (one JSON object out) and a tool of the MCP server `kapygit mcp` (same names with underscores). A running TUI shows what you do, marked with ✦.\n\n\
## Rules\n\n\
- Read first: `repos`, `status`, `selection`, `graph`, `commit`, `diff`, `inspect` never change anything.\n\
- Commands marked **confirm** change a repository, a remote or the whole workspace. They refuse to run without `--yes` (MCP: `\"confirm\": true`). Show the user what will change and get their approval before you confirm.\n\
- Merges, single-branch pull/push and working-tree or history operations take two steps: run the `*-plan` command, show its `preview` to the user, then pass its plan unchanged to the `*-apply` command. Apply refuses a plan when anything changed since the preview: make a new plan then.\n\
- Protected branches (main, master and configured ones) are never written. Nothing is forced. Only `tag-push` and a push through `transfer-apply` send anything to a remote.\n\
- Output: `{\"ok\": true, \"data\": …}` or `{\"ok\": false, \"error\": {\"kind\", \"message\"}}`. Kinds: usage, confirmation_required, refused (a safeguard), git, io, git_unavailable. Exit code 0, 1 (refused/failed) or 2 (usage/confirmation).\n\
- `--repo` takes a configured path, display name or folder name, or any Git work tree; without it, one-repository commands use the work tree around the current directory.\n\n\
## Workflows\n\n\
- **Merge new branches:** `status` → optionally `sync --yes` → `merge-plan > plan.json` (or `merge-plan --selection` for what the user picked in the TUI) → show `data.preview` → after approval `merge-apply --plans plan.json --yes`. After a conflict: resolve with Git or `merge-abort <repo> --yes`.\n\
- **Commit:** `inspect <repo> --kind working` → `operation-plan <repo> --operation '{\"kind\":\"stage\",\"paths\":[…]}' > p.json` → `operation-apply --plan p.json --yes` → the same with `{\"kind\":\"commit\",\"message\":\"…\"}`.\n\
- **Pull or push one branch:** `transfer-plan <repo> --direction pull|push --branch B > p.json` → show `data.preview` → `transfer-apply --plan p.json --yes`.\n\
- **Review a branch:** `compare <repo> --from dev --to B` → `compare-diff … --file <path>` for each file.\n\n\
## Commands\n",
    );
    for (group, title) in [("workspace", "Workspace"), ("history", "History and inspection (read-only)"), ("changes", "Changes to a repository")] {
        out.push_str(&format!("\n### {title}\n\n"));
        for command in COMMANDS.iter().filter(|c| c.group == group) {
            let mark = match command.effect {
                Effect::Read => "",
                Effect::Network => " · network",
                Effect::Config => " · workspace config",
                Effect::Replace | Effect::Git | Effect::Remote | Effect::Program => " · **confirm**",
            };
            out.push_str(&format!("- `{}`{mark}: {}\n", usage(command), command.description));
            let optional: Vec<String> = command.params.iter().filter(|p| !p.required).map(|p| format!("`--{}`", p.name.replace('_', "-"))).collect();
            if !optional.is_empty() {
                out.push_str(&format!("  Options: {}.\n", optional.join(", ")));
            }
        }
    }
    out.push_str("\n`kapygit ai help <command>` gives the JSON schema of a command's parameters.\n");
    out
}

/// `SKILL.md`: front matter, then the guide.
fn skill() -> String {
    format!("---\nname: {SKILL_NAME}\ndescription: {SKILL_DESCRIPTION}\n---\n\n{}", markdown())
}

fn skill_file(client: &str, project: bool) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let cwd = std::env::current_dir().unwrap_or_default();
    let dir = match (client, project) {
        ("claude-code" | "claude", false) => home.join(".claude").join("skills"),
        ("claude-code" | "claude", true) => cwd.join(".claude").join("skills"),
        // Codex reads user skills from $HOME/.agents/skills and repository skills from
        // .agents/skills; it does not look in $CODEX_HOME/skills (developers.openai.com/codex/skills).
        ("codex", false) => home.join(".agents").join("skills"),
        ("codex", true) => cwd.join(".agents").join("skills"),
        _ => return None,
    };
    Some(dir.join(SKILL_NAME).join("SKILL.md"))
}

/// `kapygit ai skill install|show <client> [--project] [--dry-run]`.
pub fn skill_command(argv: &[String]) -> i32 {
    let words: Vec<&str> = argv.iter().map(String::as_str).filter(|a| !a.starts_with('-')).collect();
    let flag = |name: &str| argv.iter().any(|a| a == name);
    let usage = t!("Dùng: kapygit ai skill install|show <client> [--project] [--dry-run]. Client: claude-code, codex.");
    let (Some(action), Some(client)) = (words.first(), words.get(1)) else {
        eprintln!("{usage}");
        return 2;
    };
    let Some(file) = skill_file(&client.to_ascii_lowercase(), flag("--project")) else {
        eprintln!("{usage}");
        return 2;
    };
    let text = skill();
    match *action {
        "show" => {
            println!("{}", t!("# {0}:", file.display()));
            print!("{text}");
            0
        }
        "install" if flag("--dry-run") => {
            println!("{}", t!("# {0} sẽ thành:", file.display()));
            print!("{text}");
            0
        }
        "install" => {
            let before = std::fs::read_to_string(&file).ok();
            if before.as_deref() == Some(text.as_str()) {
                println!("{}", t!("{0} đã có kapybara-git, không đổi gì.", file.display()));
                return 0;
            }
            let result = (|| -> std::io::Result<()> {
                std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
                if let Some(before) = &before {
                    std::fs::write(file.with_extension("md.bak"), before)?;
                }
                std::fs::write(&file, &text)
            })();
            match result {
                Ok(()) => {
                    println!("{}", t!("Đã cài skill kapybara-git: {0}", file.display()));
                    0
                }
                Err(error) => {
                    eprintln!("{}", t!("Không ghi được {0}: {1}", file.display(), error));
                    1
                }
            }
        }
        _ => {
            eprintln!("{usage}");
            2
        }
    }
}

struct Prompt {
    name: &'static str,
    description: &'static str,
    arguments: &'static [(&'static str, bool, &'static str)],
    text: &'static str,
}

const PROMPTS: &[Prompt] = &[
    Prompt {
        name: "workspace_report",
        description: "Report the state of every repository in the workspace.",
        arguments: &[],
        text: "Report on my Kapybara Git workspace. Call `repos` and `status` (and `check` if remotes matter). Summarize per repository: checked-out branch, uncommitted changes, any operation in progress, branches with commits their merge target lacks, branches behind their upstream, unreachable remotes. Flag what needs my attention first. Do not change anything.",
    },
    Prompt {
        name: "merge_new_branches",
        description: "Merge every branch with new commits into each repository's target, with a preview first.",
        arguments: &[
            ("target", false, "Merge target for every repository (default: each repository's own)."),
            ("repos", false, "Comma-separated repositories (default: all)."),
        ],
        text: "Merge the feature branches of my Kapybara Git workspace into their target{target}{repos}. Steps: call `status`; if branches are behind their remotes, propose `sync` and wait for my approval before calling it with confirm: true. Then call `merge_plan`, show me its `preview` and the repositories with errors or nothing to merge, and wait for my approval. Only then call `merge_apply` with the plans unchanged and confirm: true. If it reports a conflict, show the files and ask whether to resolve or call `merge_abort`. Never push.",
    },
    Prompt {
        name: "merge_my_selection",
        description: "Merge exactly the repositories and branches picked in the TUI.",
        arguments: &[],
        text: "Merge what I picked in the Kapybara Git TUI. Call `selection` and show me the checked repositories and selected branches, then call `merge_plan` with selection: true and show its `preview`. After my approval call `merge_apply` with the plans unchanged and confirm: true. Never push.",
    },
    Prompt {
        name: "commit_changes",
        description: "Stage and commit the changes of one repository, previewing each step.",
        arguments: &[("repo", true, "The repository."), ("message", false, "Commit message (default: proposed from the changes).")],
        text: "Commit the changes in repository {repo} with Kapybara Git. Call `inspect` with kind working, read the diffs that matter with `inspect_diff`, and propose which files to stage and a commit message{message}. After my approval: `operation_plan` with {\"kind\": \"stage\", \"paths\": […]}, show the preview, `operation_apply` with confirm: true; then the same with {\"kind\": \"commit\", \"message\": …}. If the checked-out branch is protected, stop and tell me.",
    },
    Prompt {
        name: "review_branch",
        description: "Review what a branch changes against its target, read-only.",
        arguments: &[
            ("repo", true, "The repository."),
            ("branch", true, "The branch to review."),
            ("target", false, "Base branch (default: the repository's merge target)."),
        ],
        text: "Review branch {branch} of repository {repo} with Kapybara Git, read-only. Use `status` to find the merge target{target}, `compare` from the target to the branch, and `compare_diff` for each changed file; use `graph` with ref set to the branch for its commits. Summarize what the branch does, risky changes, and whether it is ready to merge. Do not change anything.",
    },
    Prompt {
        name: "sync_workspace",
        description: "Bring every repository up to date with its remotes (fast-forward only).",
        arguments: &[],
        text: "Bring my Kapybara Git workspace up to date. Call `check`, then `status`. Tell me which repositories have uncommitted changes or operations in progress (sync would refuse them) and which branches are behind. After my approval call `sync` with confirm: true, then `status` again and report what moved.",
    },
];

pub fn prompt_list() -> Value {
    let prompts: Vec<Value> = PROMPTS
        .iter()
        .map(|prompt| {
            json!({
                "name": prompt.name,
                "description": prompt.description,
                "arguments": prompt.arguments.iter().map(|(name, required, description)| json!({"name": name, "description": description, "required": required})).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({"prompts": prompts})
}

pub fn prompt_get(params: &Value) -> Result<Value, String> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let Some(prompt) = PROMPTS.iter().find(|p| p.name == name) else { return Err(format!("Unknown prompt: {name}")) };
    let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let mut text = prompt.text.to_string();
    for (argument, required, _) in prompt.arguments {
        let value = arguments.get(*argument).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
        if *required && value.is_none() {
            return Err(format!("Missing argument: {argument}"));
        }
        let filled = match (*argument, value) {
            (_, None) if !required => String::new(),
            ("target", Some(v)) => format!(" (target: {v})"),
            ("repos", Some(v)) => format!(" (repositories: {v})"),
            ("message", Some(v)) => format!(" (use this message: {v})"),
            (_, Some(v)) => v.to_string(),
            (_, None) => String::new(),
        };
        text = text.replace(&format!("{{{argument}}}"), &filled);
    }
    Ok(json!({"description": prompt.description, "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}))
}

const RESOURCES: [(&str, &str, &str, &str); 5] = [
    ("kapygit://guide", "guide", "text/markdown", "How to use Kapybara Git's tools: rules, workflows, every command."),
    ("kapygit://workspace", "workspace", "application/json", "The repositories of the workspace (the `repos` tool)."),
    ("kapygit://status", "status", "application/json", "Status of every repository (the `status` tool)."),
    ("kapygit://selection", "selection", "application/json", "Repositories and branches picked in the TUI (the `selection` tool)."),
    ("kapygit://logs", "logs", "application/json", "The 50 newest activity log entries (the `logs` tool)."),
];

pub fn resource_list() -> Value {
    let resources: Vec<Value> =
        RESOURCES.iter().map(|(uri, name, mime, description)| json!({"uri": uri, "name": name, "mimeType": mime, "description": description})).collect();
    json!({"resources": resources})
}

pub fn resource_read(session: &mut Session, params: &Value) -> Result<Value, String> {
    let uri = params.get("uri").and_then(Value::as_str).unwrap_or_default();
    let Some((_, _, mime, _)) = RESOURCES.iter().find(|(known, ..)| *known == uri) else { return Err(format!("Unknown resource: {uri}")) };
    let text = if uri == "kapygit://guide" {
        markdown()
    } else {
        let command = uri.trim_start_matches("kapygit://");
        let command = if command == "workspace" { "repos" } else { command };
        let response = session.call(command, &json!({}));
        serde_json::to_string_pretty(&response).unwrap_or_default()
    };
    Ok(json!({"contents": [{"uri": uri, "mimeType": mime, "text": text}]}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guide_names_every_command_and_the_prompts_fill_their_arguments() {
        let guide = markdown();
        for command in COMMANDS {
            assert!(guide.contains(&format!("`kapygit ai {}", command.name.replace('_', "-"))), "{} missing", command.name);
        }
        assert!(guide.contains("kapygit ai merge-apply --plans <json|file> --yes"));
        assert!(skill().starts_with("---\nname: kapybara-git\ndescription: "));
        let filled = prompt_get(&json!({"name": "review_branch", "arguments": {"repo": "api", "branch": "feature/x"}})).unwrap();
        let text = filled["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.contains("branch feature/x of repository api") && !text.contains('{'), "{text}");
        assert!(prompt_get(&json!({"name": "review_branch", "arguments": {"repo": "api"}})).is_err());
        assert!(prompt_get(&json!({"name": "nope"})).is_err());
        for prompt in PROMPTS {
            assert!(
                !prompt_get(&json!({"name": prompt.name, "arguments": {"repo": "r", "branch": "b"}})).unwrap()["messages"][0]["content"]["text"]
                    .as_str()
                    .unwrap()
                    .contains("{repo")
            );
        }
    }
}
