//! Optional external tools: folder opener or shell, editor, difftool, clipboard and the GitHub
//! pull-request page. Ported from `src/external-tools.ts`. Nothing runs through a shell; the
//! caller suspends the TUI before an interactive tool takes the terminal.

use crate::error::{Error, Result};
use crate::git::operations::writable_branch;
use crate::git::paths::{real_path, repository};
use crate::git::refs::is_sha;
use crate::git::runner::git;
use crate::t;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `name` on PATH (with `.exe` on Windows), or `name` itself when it is an existing absolute path.
pub fn executable(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        return path.exists().then(|| path.to_path_buf());
    }
    let paths = std::env::var_os("PATH").or_else(|| std::env::var_os("Path"))?;
    for dir in std::env::split_paths(&paths) {
        let mut candidates = vec![dir.join(name)];
        if cfg!(windows) {
            candidates.push(dir.join(format!("{name}.exe")));
        }
        if let Some(found) = candidates.into_iter().find(|candidate| candidate.is_file()) {
            return Some(found);
        }
    }
    None
}

fn base(command: &str) -> String {
    Path::new(command).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| command.to_string())
}

fn launch(command: &Path, args: &[&str], inherit: bool, env: &[(&str, &str)]) -> Result<()> {
    let mut process = Command::new(command);
    process.args(args);
    for (key, value) in env {
        process.env(key, value);
    }
    if !inherit {
        process.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    }
    let status = process.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::refused(t!(
            "{0} thoát với mã {1}.",
            base(&command.to_string_lossy()),
            status.code().map(|c| c.to_string()).unwrap_or_else(|| "null".into())
        )))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderRequest {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    /// A shell that takes over the terminal until it exits.
    pub interactive: bool,
}

/// How `O` opens `root` on `platform` (`windows`, `macos`, `linux`…) with environment `env`.
pub fn folder_opener(root: &Path, platform: &str, env: &HashMap<String, String>) -> FolderRequest {
    let var = |name: &str| env.get(name).map(String::as_str).filter(|value| !value.is_empty());
    let mode = var("KAPYGIT_FOLDER_MODE");
    let system_root = var("SystemRoot").unwrap_or("C:\\Windows");
    let powershell = format!("{system_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let request = |command: String, args: Vec<&str>, env: Vec<(String, String)>, interactive: bool| FolderRequest {
        command,
        args: args.into_iter().map(str::to_string).collect(),
        env,
        cwd: root.to_path_buf(),
        interactive,
    };
    if platform == "windows" {
        let shell = var("SHELL").filter(|shell| {
            let bytes = shell.as_bytes();
            shell.starts_with("\\\\") || (bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/'))
        });
        if mode == Some("shell") {
            return match shell {
                Some(shell) => request(shell.to_string(), vec!["-i"], Vec::new(), true),
                None => request(powershell, vec!["-NoLogo", "-NoProfile"], Vec::new(), true),
            };
        }
        return request(
            powershell,
            vec!["-NoProfile", "-NonInteractive", "-Command", "Invoke-Item -LiteralPath $env:KAPYGIT_OPEN_FOLDER -ErrorAction Stop"],
            vec![("KAPYGIT_OPEN_FOLDER".into(), root.to_string_lossy().into_owned())],
            false,
        );
    }
    let ssh = var("SSH_CONNECTION").is_some() || var("SSH_TTY").is_some();
    // macOS has no DISPLAY to check: it opens Finder unless asked for a shell or reached over SSH.
    let unix_shell = match platform {
        "linux" => mode == Some("shell") || (mode != Some("desktop") && (ssh || (var("DISPLAY").is_none() && var("WAYLAND_DISPLAY").is_none()))),
        "macos" => mode == Some("shell") || (mode != Some("desktop") && ssh),
        _ => false,
    };
    if unix_shell {
        let shell = var("SHELL").filter(|shell| shell.starts_with('/')).unwrap_or("/bin/sh");
        return request(shell.to_string(), vec!["-i"], Vec::new(), true);
    }
    let root_text = root.to_string_lossy().into_owned();
    FolderRequest {
        command: if platform == "macos" { "open".into() } else { "xdg-open".into() },
        args: vec![root_text],
        env: Vec::new(),
        cwd: root.to_path_buf(),
        interactive: false,
    }
}

pub fn launch_folder(request: &FolderRequest) -> Result<()> {
    let mut process = Command::new(&request.command);
    process.args(&request.args).current_dir(&request.cwd);
    for (key, value) in &request.env {
        process.env(key, value);
    }
    if !request.interactive {
        process.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    }
    let output = process.spawn().and_then(|child| child.wait_with_output())?;
    if output.status.success() || (request.interactive && output.status.code().is_some()) {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let detail = if stderr.is_empty() { t!("mã {0}", output.status.code().map(|c| c.to_string()).unwrap_or_else(|| "null".into())) } else { stderr };
    Err(Error::refused(t!("{0} không mở được thư mục: {1}", base(&request.command), detail)))
}

pub fn environment() -> HashMap<String, String> {
    std::env::vars().collect()
}

pub fn open_folder(root: &Path, open: &dyn Fn(&FolderRequest) -> Result<()>) -> Result<()> {
    let request = folder_opener(&repository(root)?, std::env::consts::OS, &environment());
    match open(&request) {
        Err(Error::Io(message)) if message.contains("os error 2") => {
            let what = if request.interactive { "shell".to_string() } else { t!("trình mở thư mục") };
            let hint = if request.interactive {
                if cfg!(windows) {
                    t!(" Kiểm tra biến SHELL hoặc bỏ biến này để dùng PowerShell.")
                } else {
                    t!(" Kiểm tra biến SHELL hoặc đặt SHELL=/bin/sh.")
                }
            } else if cfg!(target_os = "linux") {
                t!(" Dùng KAPYGIT_FOLDER_MODE=shell để mở shell tại repo.")
            } else {
                t!(" Kiểm tra trình quản lý tệp của hệ điều hành.")
            };
            Err(Error::refused(t!("Không tìm thấy {0}: {1}.{2}", what, base(&request.command), hint)))
        }
        other => other,
    }
}

/// Opens `file` (inside `root`, never through a symlink leaving it) in `KAPYGIT_EDITOR`/`EDITOR`.
pub fn open_editor(root: &Path, file: &Path, protected: &[String]) -> Result<()> {
    writable_branch(root, protected)?;
    let absolute = if file.is_absolute() { file.to_path_buf() } else { std::env::current_dir()?.join(file) };
    if !absolute.starts_with(root) || absolute == root {
        return Err(Error::refused(t!("Chỉ mở file trong repo đã chọn.")));
    }
    let (real, real_root) = (real_path(&absolute)?, real_path(root)?);
    if !real.starts_with(&real_root) || real == real_root {
        return Err(Error::refused(t!("Không mở editor cho symlink trỏ ra ngoài repo.")));
    }
    let editor = std::env::var("KAPYGIT_EDITOR").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| {
        if cfg!(windows) {
            format!("{}\\System32\\notepad.exe", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))
        } else {
            std::env::var("EDITOR").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "vi".into())
        }
    });
    let Some(command) = executable(&editor) else {
        return Err(Error::refused(t!("Không tìm thấy editor. Đặt KAPYGIT_EDITOR là đường dẫn executable (không gồm đối số).")));
    };
    launch(&command, &[&absolute.to_string_lossy()], true, &[])
}

pub fn external_diff(root: &Path, from: &str, to: &str, file: &str) -> Result<()> {
    if !is_sha(from) || !is_sha(to) || Path::new(file).is_absolute() || file.split(['/', '\\']).any(|part| part == "..") {
        return Err(Error::refused(t!("Ref hoặc file không hợp lệ cho difftool.")));
    }
    let Some(command) = executable("git") else { return Err(Error::refused(t!("Không tìm thấy Git."))) };
    let root_text = root.to_string_lossy();
    launch(&command, &["-C", &root_text, "--literal-pathspecs", "difftool", "--no-prompt", from, to, "--", file], true, &[])
}

pub fn copy_text(value: &str) -> Result<()> {
    if cfg!(windows) {
        let command = executable("powershell.exe").unwrap_or_else(|| PathBuf::from("powershell.exe"));
        return launch(
            &command,
            &["-NoProfile", "-NonInteractive", "-Command", "Set-Clipboard -Value $env:KAPYGIT_CLIPBOARD"],
            false,
            &[("KAPYGIT_CLIPBOARD", value)],
        );
    }
    let preferred = if cfg!(target_os = "macos") { "pbcopy" } else { "wl-copy" };
    let Some(command) = executable(preferred).or_else(|| executable("xclip")) else {
        return Err(Error::refused(t!("Không có công cụ clipboard. Sao chép SHA/tên từ màn hình chi tiết.")));
    };
    let args: &[&str] = if command.ends_with("xclip") { &["-selection", "clipboard"] } else { &[] };
    let mut child = Command::new(&command).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(value.as_bytes())?;
    }
    if child.wait()?.success() { Ok(()) } else { Err(Error::refused(t!("Không ghi được clipboard."))) }
}

fn encode_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The GitHub "compare" page for `branch` when `origin` is on github.com.
pub fn pull_request_url(root: &Path, branch: &str) -> Result<String> {
    let remote = git(root, &["remote", "get-url", "origin"])?;
    let rest = remote.strip_prefix("https://github.com/").or_else(|| remote.strip_prefix("git@github.com:"));
    let parsed = rest.and_then(|rest| {
        let (owner, repo) = rest.split_once('/')?;
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        let valid = |part: &str| !part.is_empty() && !part.contains('/') && !part.chars().any(char::is_whitespace);
        (valid(owner) && valid(repo)).then(|| (owner.to_string(), repo.to_string()))
    });
    let Some((owner, repo)) = parsed else {
        return Err(Error::refused(t!("Tích hợp PR hiện hỗ trợ origin trên github.com. Repo local vẫn dùng bình thường.")));
    };
    Ok(format!("https://github.com/{}/{}/compare/{}?expand=1", encode_component(&owner), encode_component(&repo), encode_component(branch)))
}

pub fn open_url(url: &str) -> Result<()> {
    if !url.starts_with("https://github.com/") {
        return Err(Error::refused(t!("URL không thuộc GitHub.")));
    }
    if cfg!(windows) {
        let command = executable("powershell.exe").unwrap_or_else(|| PathBuf::from("powershell.exe"));
        return launch(
            &command,
            &["-NoProfile", "-NonInteractive", "-Command", "Start-Process -FilePath $env:KAPYGIT_OPEN_URL"],
            false,
            &[("KAPYGIT_OPEN_URL", url)],
        );
    }
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let command = executable(opener).unwrap_or_else(|| PathBuf::from(opener));
    launch(&command, &[url], false, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }
    #[test]
    fn folders_open_a_shell_without_a_desktop_or_over_ssh() {
        let root = Path::new("/repo");
        assert!(folder_opener(root, "linux", &env(&[])).interactive);
        assert_eq!(folder_opener(root, "linux", &env(&[("DISPLAY", ":0")])).command, "xdg-open");
        assert!(folder_opener(root, "linux", &env(&[("DISPLAY", ":0"), ("SSH_TTY", "/dev/pts/1")])).interactive);
        assert_eq!(folder_opener(root, "macos", &env(&[])).command, "open");
        let shell = folder_opener(root, "macos", &env(&[("KAPYGIT_FOLDER_MODE", "shell"), ("SHELL", "/bin/zsh")]));
        assert_eq!((shell.command.as_str(), shell.interactive), ("/bin/zsh", true));
        assert_eq!(folder_opener(root, "linux", &env(&[("KAPYGIT_FOLDER_MODE", "desktop")])).command, "xdg-open");
        let windows = folder_opener(root, "windows", &env(&[("SystemRoot", "D:\\Win")]));
        assert!(windows.command.starts_with("D:\\Win\\System32") && !windows.interactive);
        assert_eq!(folder_opener(root, "windows", &env(&[("KAPYGIT_FOLDER_MODE", "shell"), ("SHELL", "C:\\bash.exe")])).command, "C:\\bash.exe");
    }
    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(encode_component("feature/a b"), "feature%2Fa%20b");
        assert_eq!(encode_component("ổ"), "%E1%BB%95");
    }
}
