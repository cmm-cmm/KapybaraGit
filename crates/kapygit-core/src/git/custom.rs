//! User-defined read-only Git commands from the configuration. Only `git status/log/show/diff/
//! branch` with an allow-listed set of options run, as an argument list without a shell.

use super::runner::{GitOptions, Overflow, run};
use crate::error::{Error, Result};
use crate::t;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomCommand {
    pub name: String,
    pub executable: String,
    pub args: Vec<String>,
    pub contexts: Vec<String>,
}

/// Values substituted for `{sha}`, `{branch}` and `{path}`.
#[derive(Clone, Debug, Default)]
pub struct CommandValues {
    pub sha: String,
    pub branch: String,
    pub path: String,
}

fn is_ref(value: &str) -> bool {
    let hex = (40..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let head = value == "HEAD"
        || value.strip_prefix("HEAD").map(|rest| rest.starts_with(['~', '^']) && rest[1..].bytes().all(|b| b.is_ascii_digit())).unwrap_or(false);
    let full = ["refs/heads/", "refs/tags/", "refs/remotes/"]
        .iter()
        .any(|prefix| value.strip_prefix(prefix).map(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace) && !rest.contains(':')).unwrap_or(false));
    hex || head || full
}

/// The argument list Git receives for `command`, or why it is refused.
pub fn arguments_for(command: &CustomCommand, values: &CommandValues) -> Result<Vec<String>> {
    let mut args: Vec<String> =
        command.args.iter().map(|arg| arg.replace("{sha}", &values.sha).replace("{branch}", &values.branch).replace("{path}", &values.path)).collect();
    if args.is_empty() {
        return Err(Error::refused(t!("Custom command chỉ nhận Git read-only: status/log/show/diff/branch.")));
    }
    let verb = args.remove(0);
    if !["status", "log", "show", "diff", "branch"].contains(&verb.as_str()) {
        return Err(Error::refused(t!("Custom command chỉ nhận Git read-only: status/log/show/diff/branch.")));
    }
    let separator = args.iter().position(|arg| arg == "--");
    let (options, paths): (Vec<String>, Vec<String>) = match separator {
        Some(index) => (args[..index].to_vec(), args[index + 1..].to_vec()),
        None => (args.clone(), Vec::new()),
    };
    let allowed = [
        "--short",
        "--branch",
        "--porcelain",
        "--oneline",
        "--stat",
        "--name-only",
        "--name-status",
        "--all",
        "--list",
        "--remotes",
        "--no-patch",
        "--word-diff=plain",
    ];
    for arg in &options {
        let max_count = arg.strip_prefix("--max-count=").map(|n| !n.is_empty() && n.len() <= 4 && n.bytes().all(|b| b.is_ascii_digit())).unwrap_or(false);
        if arg.starts_with('-') && !allowed.contains(&arg.as_str()) && !max_count {
            return Err(Error::refused(t!("Đối số custom command không được phép: {0}", arg)));
        }
        if !arg.starts_with('-') && (!["log", "show", "diff"].contains(&verb.as_str()) || !is_ref(arg)) {
            return Err(Error::refused(t!("Ref custom command cần SHA, HEAD hoặc refs/heads|tags|remotes đầy đủ.")));
        }
    }
    if verb == "status" && (!paths.is_empty() || options.iter().any(|arg| !["--short", "--branch", "--porcelain"].contains(&arg.as_str()))) {
        return Err(Error::refused(t!("status chỉ nhận --short/--branch/--porcelain.")));
    }
    if verb == "branch" && (!paths.is_empty() || options.iter().any(|arg| !["--list", "--all", "--remotes"].contains(&arg.as_str()))) {
        return Err(Error::refused(t!("branch chỉ nhận --list/--all/--remotes.")));
    }
    if command.executable != "git" {
        return Err(Error::refused(t!("Custom executable ngoài Git chưa được cho phép để giữ chính sách bảo vệ branch.")));
    }
    let mut result = vec!["--literal-pathspecs".to_string(), verb.clone()];
    if ["show", "diff", "log"].contains(&verb.as_str()) {
        result.extend(["--no-ext-diff", "--no-textconv", "--no-color"].map(String::from));
    }
    if verb == "branch" {
        result.push("--list".into());
    }
    result.extend(options.iter().cloned());
    if verb == "log" && !options.iter().any(|arg| arg.starts_with("--max-count=")) {
        result.push("--max-count=200".into());
    }
    if separator.is_some() {
        result.push("--".into());
        result.extend(paths);
    }
    Ok(result)
}

/// Validates the `customCommands` array of the configuration.
pub fn validate_custom_commands(value: &serde_json::Value) -> Result<Vec<CustomCommand>> {
    let Some(items) = value.as_array() else {
        return Err(Error::refused(t!("customCommands phải là array.")));
    };
    let invalid = || Error::refused(t!("Custom command không hợp lệ."));
    let mut commands = Vec::new();
    for item in items {
        let name = item.get("name").and_then(|v| v.as_str()).filter(|name| !name.trim().is_empty()).ok_or_else(invalid)?;
        if item.get("executable").and_then(|v| v.as_str()) != Some("git") {
            return Err(invalid());
        }
        let args = item.get("args").and_then(|v| v.as_array()).ok_or_else(invalid)?;
        let args: Vec<String> = args
            .iter()
            .map(|arg| arg.as_str().filter(|arg| !arg.chars().any(|ch| (ch as u32) < 0x20)).map(str::to_string))
            .collect::<Option<_>>()
            .ok_or_else(invalid)?;
        let contexts = item.get("contexts").and_then(|v| v.as_array()).filter(|contexts| !contexts.is_empty()).ok_or_else(invalid)?;
        let contexts: Vec<String> = contexts
            .iter()
            .map(|context| context.as_str().filter(|context| ["workspace", "graph"].contains(context)).map(str::to_string))
            .collect::<Option<_>>()
            .ok_or_else(invalid)?;
        let command = CustomCommand { name: name.trim().chars().take(80).collect(), executable: "git".into(), args, contexts };
        arguments_for(&command, &CommandValues { sha: "a".repeat(40), branch: "refs/heads/dev".into(), path: "file with spaces.txt".into() })?;
        commands.push(command);
    }
    Ok(commands)
}

pub fn custom_read(root: &Path, command: &CustomCommand, values: &CommandValues) -> Result<String> {
    validate_custom_commands(&serde_json::to_value([command]).map_err(|error| Error::Io(error.to_string()))?)?;
    let args = arguments_for(command, values)?;
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run(root, &refs, &GitOptions { timeout: Duration::from_secs(30), max_output: 4_000_000, overflow: Overflow::Error, ..GitOptions::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn command(args: &[&str]) -> CustomCommand {
        CustomCommand { name: "x".into(), executable: "git".into(), args: args.iter().map(|a| a.to_string()).collect(), contexts: vec!["workspace".into()] }
    }

    #[test]
    fn only_read_only_git_with_allow_listed_options_and_literal_paths() {
        let values = CommandValues { sha: "a".repeat(40), branch: "refs/heads/dev".into(), path: "a b;$(x).txt".into() };
        let log = arguments_for(&command(&["log", "--oneline", "{sha}", "--", "{path}"]), &values).unwrap();
        assert_eq!(log.last().unwrap(), "a b;$(x).txt");
        assert!(log.contains(&"--max-count=200".to_string()) && log.contains(&"--no-ext-diff".to_string()));
        assert!(arguments_for(&command(&["push"]), &values).is_err());
        assert!(arguments_for(&command(&["log", "--output=/tmp/x"]), &values).is_err());
        assert!(arguments_for(&command(&["status", "--", "x"]), &values).is_err());
        assert!(arguments_for(&command(&["show", "main"]), &values).is_err());
        assert!(validate_custom_commands(&json!([{"name": "s", "executable": "sh", "args": ["status"], "contexts": ["workspace"]}])).is_err());
        assert_eq!(
            validate_custom_commands(&json!([{"name": " Status ", "executable": "git", "args": ["status", "--short"], "contexts": ["graph"]}])).unwrap()[0]
                .name,
            "Status"
        );
    }
}
