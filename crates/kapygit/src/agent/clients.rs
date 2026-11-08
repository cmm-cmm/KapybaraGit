//! Registers `kapygit mcp` with MCP clients: `kapygit mcp config <client>` prints the entry to
//! add, `kapygit mcp install <client>` writes it into the client's configuration file.
//!
//! | Client | User file | Project file (`--project`) |
//! | --- | --- | --- |
//! | `codex` | `$CODEX_HOME/config.toml` (`~/.codex/config.toml`) | `.codex/config.toml` |
//! | `opencode` | `$XDG_CONFIG_HOME/opencode/opencode.json` (`~/.config/opencode/opencode.json`) | `opencode.json` |
//! | `claude-code` | — (`claude mcp add --scope user`, printed) | `.mcp.json` |
//! | `claude-desktop` | `claude_desktop_config.json` in the app's folder | — |
//! | `cursor` | `~/.cursor/mcp.json` | `.cursor/mcp.json` |
//! | `vscode` | `mcp.json` in the VS Code user profile folder | `.vscode/mcp.json` |
//! | `gemini` (Gemini CLI) | `~/.gemini/settings.json` | `.gemini/settings.json` |
//! | `windsurf` | `~/.codeium/windsurf/mcp_config.json` | — |
//! | `antigravity` | `~/.gemini/config/mcp_config.json` (older versions: `~/.gemini/antigravity/`) | `.agents/mcp_config.json` |
//!
//! Installing keeps everything else in the file, replaces only the `kapybara-git` entry, saves
//! the previous file as `<file>.bak`, and gives the same file when run again. A file the edit
//! cannot read safely (JSON with comments, invalid JSON) is left alone and the entry is printed
//! for adding by hand.

use kapygit_core::t;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

const NAME: &str = "kapybara-git";
/// Long syncs and fetches outlast Codex's default of 60 seconds per tool call.
const CODEX_TOOL_TIMEOUT: u64 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Client {
    Codex,
    OpenCode,
    ClaudeCode,
    ClaudeDesktop,
    Antigravity,
    Cursor,
    VsCode,
    Gemini,
    Windsurf,
}

impl Client {
    const ALL: [Client; 9] = [
        Client::Codex,
        Client::OpenCode,
        Client::ClaudeCode,
        Client::ClaudeDesktop,
        Client::Antigravity,
        Client::Cursor,
        Client::VsCode,
        Client::Gemini,
        Client::Windsurf,
    ];
    fn name(self) -> &'static str {
        match self {
            Client::Codex => "codex",
            Client::OpenCode => "opencode",
            Client::ClaudeCode => "claude-code",
            Client::ClaudeDesktop => "claude-desktop",
            Client::Antigravity => "antigravity",
            Client::Cursor => "cursor",
            Client::VsCode => "vscode",
            Client::Gemini => "gemini",
            Client::Windsurf => "windsurf",
        }
    }
    fn parse(value: &str) -> Option<Client> {
        let value = value.to_ascii_lowercase();
        match value.as_str() {
            "claude" => Some(Client::ClaudeCode),
            "agy" | "google-antigravity" => Some(Client::Antigravity),
            "code" | "vs-code" | "visual-studio-code" | "copilot" => Some(Client::VsCode),
            "gemini-cli" => Some(Client::Gemini),
            _ => Client::ALL.into_iter().find(|client| client.name() == value),
        }
    }
}

/// What starts the server: the executable and its arguments.
struct Server {
    command: String,
    args: Vec<String>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// The file `install` writes, or `None` when the client has no such file for that scope.
fn target(client: Client, project: bool) -> Option<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_default();
    match (client, project) {
        (Client::Codex, false) => Some(env_dir("CODEX_HOME").unwrap_or_else(|| home().join(".codex")).join("config.toml")),
        (Client::Codex, true) => Some(cwd.join(".codex").join("config.toml")),
        (Client::OpenCode, false) => Some(env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")).join("opencode").join("opencode.json")),
        (Client::OpenCode, true) => Some(cwd.join("opencode.json")),
        (Client::ClaudeCode, true) => Some(cwd.join(".mcp.json")),
        (Client::ClaudeCode, false) => None,
        (Client::ClaudeDesktop, false) => Some(claude_desktop_dir().join("claude_desktop_config.json")),
        (Client::ClaudeDesktop, true) => None,
        (Client::Antigravity, false) => Some(antigravity_file()),
        (Client::Antigravity, true) => Some(cwd.join(".agents").join("mcp_config.json")),
        (Client::Cursor, false) => Some(home().join(".cursor").join("mcp.json")),
        (Client::Cursor, true) => Some(cwd.join(".cursor").join("mcp.json")),
        (Client::VsCode, false) => Some(vscode_user_dir().join("mcp.json")),
        (Client::VsCode, true) => Some(cwd.join(".vscode").join("mcp.json")),
        (Client::Gemini, false) => Some(home().join(".gemini").join("settings.json")),
        (Client::Gemini, true) => Some(cwd.join(".gemini").join("settings.json")),
        (Client::Windsurf, false) => Some(home().join(".codeium").join("windsurf").join("mcp_config.json")),
        (Client::Windsurf, true) => None,
    }
}

/// `~/.gemini/config/mcp_config.json`; versions of Antigravity from before that path read
/// `~/.gemini/antigravity/mcp_config.json`, which is used when it is the only one there.
fn antigravity_file() -> PathBuf {
    let gemini = home().join(".gemini");
    let current = gemini.join("config").join("mcp_config.json");
    let older = gemini.join("antigravity").join("mcp_config.json");
    if !current.exists() && older.exists() { older } else { current }
}

/// VS Code's user profile folder, which holds the user `mcp.json`.
fn vscode_user_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library").join("Application Support").join("Code").join("User")
    } else if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| home().join("AppData").join("Roaming")).join("Code").join("User")
    } else {
        env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")).join("Code").join("User")
    }
}

fn claude_desktop_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library").join("Application Support").join("Claude")
    } else if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| home().join("AppData").join("Roaming")).join("Claude")
    } else {
        env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")).join("Claude")
    }
}

/// A TOML basic string.
fn toml_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn codex_block(server: &Server) -> String {
    let args = server.args.iter().map(|arg| toml_string(arg)).collect::<Vec<_>>().join(", ");
    format!("[mcp_servers.{NAME}]\ncommand = {}\nargs = [{args}]\ntool_timeout_sec = {CODEX_TOOL_TIMEOUT}\n", toml_string(&server.command))
}

/// `text` with the `[mcp_servers.kapybara-git]` table (and its sub-tables) replaced by `block`,
/// or `block` appended when the table is missing. Other tables keep their text.
fn upsert_toml(text: &str, block: &str) -> String {
    let headers = [format!("[mcp_servers.{NAME}]"), format!("[mcp_servers.\"{NAME}\"]")];
    let prefixes = [format!("[mcp_servers.{NAME}."), format!("[mcp_servers.\"{NAME}\".")];
    let ours = |line: &str| {
        let line = line.trim();
        headers.iter().any(|header| line == header) || prefixes.iter().any(|prefix| line.starts_with(prefix.as_str()))
    };
    let mut out = String::new();
    let mut inside = false;
    let mut placed = false;
    for line in text.split_inclusive('\n') {
        let header = line.trim_start().starts_with('[');
        if header {
            if ours(line) {
                if !placed {
                    out.push_str(block);
                    placed = true;
                }
                inside = true;
                continue;
            }
            if inside {
                // A table follows ours: keep one blank line between them.
                if !out.ends_with("\n\n") {
                    out.push('\n');
                }
            }
            inside = false;
        }
        if !inside {
            out.push_str(line);
        }
    }
    if !placed {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(block);
    }
    out
}

/// The JSON entry of a client, and the key path that holds the servers.
fn json_entry(client: Client, server: &Server) -> (&'static str, Value) {
    match client {
        Client::OpenCode => {
            let mut command = vec![server.command.clone()];
            command.extend(server.args.iter().cloned());
            ("mcp", json!({"type": "local", "command": command, "enabled": true}))
        }
        // VS Code names the list `servers` and wants the transport.
        Client::VsCode => ("servers", json!({"type": "stdio", "command": server.command, "args": server.args})),
        // Gemini CLI cuts a tool call off after `timeout` milliseconds (10 minutes for long syncs).
        Client::Gemini => ("mcpServers", json!({"command": server.command, "args": server.args, "timeout": CODEX_TOOL_TIMEOUT * 1000})),
        _ => ("mcpServers", json!({"command": server.command, "args": server.args})),
    }
}

/// `text` (a JSON object, or empty) with our entry set under `key`.
fn upsert_json(text: &str, client: Client, server: &Server) -> Result<String, String> {
    let mut root: Map<String, Value> = if text.trim().is_empty() {
        Map::new()
    } else {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(object)) => object,
            Ok(_) => return Err(t!("Tệp không phải object JSON.")),
            Err(error) => return Err(t!("Không đọc được JSON (có thể có chú thích): {0}", error)),
        }
    };
    if client == Client::OpenCode && !root.contains_key("$schema") {
        let mut first = Map::new();
        first.insert("$schema".into(), json!("https://opencode.ai/config.json"));
        first.extend(root);
        root = first;
    }
    let (key, entry) = json_entry(client, server);
    let servers = root.entry(key.to_string()).or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else { return Err(t!("Trường {0} không phải object.", key)) };
    servers.insert(NAME.to_string(), entry);
    Ok(serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default() + "\n")
}

/// The entry as the user would add it by hand.
fn snippet(client: Client, server: &Server) -> String {
    match client {
        Client::Codex => codex_block(server),
        _ => {
            let (key, entry) = json_entry(client, server);
            let mut servers = Map::new();
            servers.insert(NAME.to_string(), entry);
            let mut root = Map::new();
            if client == Client::OpenCode {
                root.insert("$schema".into(), json!("https://opencode.ai/config.json"));
            }
            root.insert(key.into(), Value::Object(servers));
            serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
        }
    }
}

/// A shell command line, quoting what needs it.
fn shell_line(parts: &[String]) -> String {
    parts
        .iter()
        .map(|part| {
            if !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@".contains(c)) {
                part.clone()
            } else {
                format!("'{}'", part.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The equivalent command of the client's own CLI, when it has one.
fn client_command(client: Client, server: &Server, project: bool) -> Option<String> {
    let mut line: Vec<String> = match client {
        Client::Codex => vec!["codex".into(), "mcp".into(), "add".into(), NAME.into(), "--".into()],
        Client::ClaudeCode => {
            vec!["claude".into(), "mcp".into(), "add".into(), "--scope".into(), if project { "project" } else { "user" }.into(), NAME.into(), "--".into()]
        }
        _ => return None,
    };
    line.push(server.command.clone());
    line.extend(server.args.iter().cloned());
    Some(shell_line(&line))
}

struct Options {
    client: Client,
    project: bool,
    dry_run: bool,
    server: Server,
}

fn options(argv: &[String]) -> Result<Options, String> {
    let usage = || {
        t!(
            "Dùng: kapygit mcp config|install <client> [--project] [--config FILE] [--command kapygit] [--dry-run]. Client: {0}.",
            Client::ALL.map(Client::name).join(", ")
        )
    };
    let mut client = None;
    let (mut project, mut dry_run) = (false, false);
    let mut config: Option<PathBuf> = None;
    let mut command: Option<String> = None;
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--project" => project = true,
            "--dry-run" => dry_run = true,
            "--lang" => i += 1,
            "--config" | "--command" => {
                let Some(value) = argv.get(i + 1) else { return Err(usage()) };
                if argv[i] == "--config" {
                    config = Some(crate::args_absolute(value));
                } else {
                    command = Some(value.clone());
                }
                i += 1;
            }
            other if !other.starts_with('-') && client.is_none() => client = Some(Client::parse(other).ok_or_else(usage)?),
            _ => return Err(usage()),
        }
        i += 1;
    }
    let client = client.ok_or_else(usage)?;
    // An absolute path works for clients started outside a shell (no PATH); --command kapygit
    // keeps the entry portable.
    let command = command.unwrap_or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| std::fs::canonicalize(exe).ok())
            .map(|exe| exe.to_string_lossy().into_owned())
            .unwrap_or_else(|| "kapygit".into())
    });
    let mut args = vec!["mcp".to_string()];
    if let Some(config) = config {
        args.extend(["--config".to_string(), config.to_string_lossy().into_owned()]);
    }
    Ok(Options { client, project, dry_run, server: Server { command, args } })
}

/// `kapygit mcp config <client>`: prints where the entry goes and the entry itself.
pub fn print_config(argv: &[String]) -> i32 {
    let options = match options(argv) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return 2;
        }
    };
    let Options { client, project, server, .. } = options;
    match target(client, project) {
        Some(file) => println!("{}", t!("# Thêm vào {0}:", file.display())),
        None => println!("{}", t!("# {0} không có tệp cấu hình cho phạm vi này; dùng lệnh bên dưới.", client.name())),
    }
    if target(client, project).is_some() || client != Client::ClaudeCode {
        println!("{}", snippet(client, &server));
    }
    if let Some(line) = client_command(client, &server, project) {
        println!("{}", t!("# Hoặc chạy:"));
        println!("{line}");
    }
    0
}

/// `kapygit mcp install <client>`: writes the entry into the client's configuration file.
pub fn install(argv: &[String]) -> i32 {
    let options = match options(argv) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return 2;
        }
    };
    let Options { client, project, dry_run, server } = options;
    let Some(file) = target(client, project) else {
        let line = client_command(client, &server, project).unwrap_or_default();
        eprintln!("{}", t!("{0} lưu cấu hình MCP người dùng ở nơi riêng; chạy: {1}", client.name(), line));
        return 1;
    };
    // opencode also reads opencode.jsonc, which may hold comments: never rewrite that one.
    if client == Client::OpenCode && !file.exists() && file.with_extension("jsonc").exists() {
        eprintln!("{}", t!("Có {0} (JSON có chú thích): thêm mục sau bằng tay.", file.with_extension("jsonc").display()));
        println!("{}", snippet(client, &server));
        return 1;
    }
    let before = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            eprintln!("{}", t!("Không đọc được {0}: {1}", file.display(), error));
            return 1;
        }
    };
    let after = match client {
        Client::Codex => Ok(upsert_toml(&before, &codex_block(&server))),
        _ => upsert_json(&before, client, &server),
    };
    let after = match after {
        Ok(after) => after,
        Err(message) => {
            eprintln!("{}", t!("Không sửa {0}: {1}", file.display(), message));
            eprintln!("{}", t!("Thêm mục sau bằng tay:"));
            println!("{}", snippet(client, &server));
            return 1;
        }
    };
    if dry_run {
        println!("{}", t!("# {0} sẽ thành:", file.display()));
        print!("{after}");
        return 0;
    }
    if after == before {
        println!("{}", t!("{0} đã có kapybara-git, không đổi gì.", file.display()));
        return 0;
    }
    let written = (|| -> std::io::Result<()> {
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if !before.is_empty() {
            std::fs::write(backup(&file), &before)?;
        }
        std::fs::write(&file, &after)
    })();
    match written {
        Ok(()) => {
            println!("{}", t!("Đã thêm kapybara-git vào {0}.", file.display()));
            if !before.is_empty() {
                println!("{}", t!("Bản cũ: {0}", backup(&file).display()));
            }
            println!("{}", t!("Khởi động lại {0} để nạp máy chủ MCP.", client.name()));
            0
        }
        Err(error) => {
            eprintln!("{}", t!("Không ghi được {0}: {1}", file.display(), error));
            1
        }
    }
}

fn backup(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    file.with_file_name(name)
}

/// Whether `file` already holds the kapybara-git entry of `client`.
fn installed(client: Client, file: &Path) -> Option<bool> {
    let text = std::fs::read_to_string(file).ok()?;
    Some(match client {
        Client::Codex => text.lines().any(|line| [format!("[mcp_servers.{NAME}]"), format!("[mcp_servers.\"{NAME}\"]")].contains(&line.trim().to_string())),
        _ => {
            let key = json_entry(client, &Server { command: String::new(), args: Vec::new() }).0;
            serde_json::from_str::<Value>(&text).ok().is_some_and(|value| value.get(key).and_then(|servers| servers.get(NAME)).is_some())
        }
    })
}

/// `kapygit mcp status`: every client, its files, and whether kapybara-git is in them.
pub fn status(_argv: &[String]) -> i32 {
    for client in Client::ALL {
        for project in [false, true] {
            let Some(file) = target(client, project) else { continue };
            let state = match installed(client, &file) {
                Some(true) => t!("đã cài"),
                Some(false) => t!("chưa có kapybara-git"),
                None => t!("chưa có tệp"),
            };
            let scope = if project { t!("project") } else { t!("người dùng") };
            println!("{:<15} {:<11} {:<22} {}", client.name(), scope, state, file.display());
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        Server { command: r"C:\Tools\kapygit.exe".into(), args: vec!["mcp".into(), "--config".into(), "/w/a b.json".into()] }
    }

    #[test]
    fn the_codex_table_is_added_once_and_replaced_in_place() {
        let block = codex_block(&server());
        assert_eq!(
            block,
            "[mcp_servers.kapybara-git]\ncommand = \"C:\\\\Tools\\\\kapygit.exe\"\nargs = [\"mcp\", \"--config\", \"/w/a b.json\"]\ntool_timeout_sec = 600\n"
        );
        assert_eq!(upsert_toml("", &block), block);
        let existing = "model = \"o3\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let added = upsert_toml(existing, &block);
        assert_eq!(added, format!("{existing}\n{block}"));
        assert_eq!(upsert_toml(&added, &block), added, "running again changes nothing");
        // An older entry with an env sub-table, between two other tables, is replaced in place.
        let old = "[a]\nx = 1\n\n[mcp_servers.kapybara-git]\ncommand = \"old\"\n\n[mcp_servers.kapybara-git.env]\nA = \"1\"\n\n[b]\ny = 2\n";
        assert_eq!(upsert_toml(old, &block), format!("[a]\nx = 1\n\n{block}\n[b]\ny = 2\n"));
        assert!(upsert_toml("[mcp_servers.\"kapybara-git\"]\ncommand = \"old\"\n", &block).matches("[mcp_servers").count() == 1);
    }

    #[test]
    fn json_clients_keep_the_rest_of_the_file_and_its_order() {
        let text = "{\n  \"theme\": \"x\",\n  \"mcp\": {\n    \"other\": {\"type\": \"local\", \"command\": [\"o\"]}\n  },\n  \"agent\": {}\n}\n";
        let out = upsert_json(text, Client::OpenCode, &server()).unwrap();
        let value: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["mcp"]["other"]["command"][0], "o");
        assert_eq!(
            value["mcp"]["kapybara-git"],
            json!({"type": "local", "command": [r"C:\Tools\kapygit.exe", "mcp", "--config", "/w/a b.json"], "enabled": true})
        );
        let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["$schema", "theme", "mcp", "agent"]);
        assert_eq!(upsert_json(&out, Client::OpenCode, &server()).unwrap(), out);
        let claude = upsert_json("", Client::ClaudeCode, &server()).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&claude).unwrap()["mcpServers"]["kapybara-git"]["args"][0], "mcp");
        assert!(upsert_json("{ // comment\n}", Client::OpenCode, &server()).is_err());
        assert!(upsert_json("[]", Client::ClaudeDesktop, &server()).is_err());
    }

    #[test]
    fn commands_of_the_clients_quote_their_arguments() {
        assert_eq!(
            client_command(Client::Codex, &server(), false).unwrap(),
            r"codex mcp add kapybara-git -- 'C:\Tools\kapygit.exe' mcp --config '/w/a b.json'"
        );
        assert!(client_command(Client::ClaudeCode, &server(), true).unwrap().starts_with("claude mcp add --scope project kapybara-git --"));
        assert_eq!(client_command(Client::OpenCode, &server(), false), None);
        assert_eq!(Client::parse("Claude"), Some(Client::ClaudeCode));
        assert_eq!(Client::parse("OpenCode"), Some(Client::OpenCode));
        assert_eq!(Client::parse("agy"), Some(Client::Antigravity));
        assert_eq!(Client::parse("code"), Some(Client::VsCode));
        let vscode: Value = serde_json::from_str(&upsert_json("", Client::VsCode, &server()).unwrap()).unwrap();
        assert_eq!(vscode["servers"]["kapybara-git"]["type"], "stdio");
        let gemini: Value = serde_json::from_str(&upsert_json("{\"theme\": \"x\"}", Client::Gemini, &server()).unwrap()).unwrap();
        assert_eq!((gemini["theme"].clone(), gemini["mcpServers"]["kapybara-git"]["timeout"].clone()), (json!("x"), json!(600000)));
        assert_eq!(client_command(Client::Antigravity, &server(), false), None);
        let antigravity = upsert_json("{\"mcpServers\": {\"other\": {\"command\": \"o\", \"disabled\": true}}}", Client::Antigravity, &server()).unwrap();
        let value: Value = serde_json::from_str(&antigravity).unwrap();
        assert_eq!(value["mcpServers"]["other"]["disabled"], true);
        assert_eq!(value["mcpServers"]["kapybara-git"]["args"], json!(["mcp", "--config", "/w/a b.json"]));
    }
}
