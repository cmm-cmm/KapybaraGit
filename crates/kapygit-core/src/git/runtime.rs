//! Is a supported Git installed? Ported from `src/git-runtime.ts`.

use crate::t;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MINIMUM_GIT_VERSION: &str = "2.38.2";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitAvailability {
    Ready(String),
    Missing(String),
    Unavailable(String),
}

/// `(major, minor, patch)` from `git version a.b.c…`.
fn git_version_numbers(value: &str) -> Option<(u32, u32, u32)> {
    let rest = value.find("git version ").map(|at| &value[at + 12..])?;
    let numbers: Vec<u32> = rest.split(|c: char| !c.is_ascii_digit()).take(3).filter_map(|part| part.parse().ok()).collect();
    let [major, minor, patch] = numbers[..] else { return None };
    // The three numbers must be consecutive `a.b.c`.
    rest.starts_with(&format!("{major}.{minor}.{patch}")).then_some((major, minor, patch))
}

pub fn supported_git_version(value: &str) -> bool {
    git_version_numbers(value).is_some_and(|version| version >= (2, 38, 2))
}

static AHEAD_BEHIND: AtomicBool = AtomicBool::new(false);

/// Records what the installed Git can do, from its `git --version` line. Until this is called
/// every read takes the path that works on the minimum supported version.
pub fn note_git_version(value: &str) {
    AHEAD_BEHIND.store(git_version_numbers(value).is_some_and(|version| version >= (2, 41, 0)), Ordering::Relaxed);
}

/// Whether `for-each-ref` knows `%(ahead-behind:…)` (Git 2.41).
pub fn has_ahead_behind() -> bool {
    AHEAD_BEHIND.load(Ordering::Relaxed)
}

pub fn probe_git(timeout: Duration) -> GitAvailability {
    let mut command = Command::new("git");
    command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return GitAvailability::Missing(t!("Không tìm thấy Git. Máy chưa cài Git hoặc Git chưa có trong PATH."));
        }
        Err(error) => return GitAvailability::Unavailable(t!("Không thể chạy Git: {0}", error)),
    };
    let started = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return GitAvailability::Unavailable(t!("Git không phản hồi khi kiểm tra phiên bản."));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(error) => return GitAvailability::Unavailable(t!("Không thể chạy Git: {0}", error)),
        }
    };
    let output = child.wait_with_output().ok();
    let stdout = output.as_ref().map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string()).unwrap_or_default();
    let stderr = output.as_ref().map(|out| String::from_utf8_lossy(&out.stderr).trim().to_string()).unwrap_or_default();
    let looks_like_git = stdout.strip_prefix("git version").is_some_and(|rest| rest.starts_with(char::is_whitespace) && !rest.trim().is_empty());
    if code == Some(0) && looks_like_git {
        if supported_git_version(&stdout) {
            GitAvailability::Ready(stdout)
        } else {
            GitAvailability::Unavailable(t!("{0}: cần Git >= {1}. Cập nhật Git trước khi chạy.", stdout, MINIMUM_GIT_VERSION))
        }
    } else {
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("Exit code {}", code.map(|c| c.to_string()).unwrap_or_else(|| "null".into()))
        };
        GitAvailability::Unavailable(t!("Không thể xác nhận Git hoạt động. {0}", detail))
    }
}

pub fn git_install_instructions(platform: &str) -> Vec<String> {
    match platform {
        "windows" => vec!["Windows: winget install --id Git.Git --exact".into(), t!("Hoặc tải Git for Windows: https://git-scm.com/downloads/win")],
        "macos" => vec!["macOS: xcode-select --install".into(), t!("Hoặc dùng Homebrew: brew install git")],
        _ => vec!["Ubuntu / Debian: sudo apt install git".into(), "Fedora / RHEL: sudo dnf install git".into(), "Arch Linux: sudo pacman -S git".into()],
    }
}

/// The lines shown instead of the TUI when Git cannot be used.
pub fn git_problem_lines(status: &GitAvailability) -> Vec<String> {
    let (message, missing) = match status {
        GitAvailability::Ready(_) => return Vec::new(),
        GitAvailability::Missing(message) => (message.clone(), true),
        GitAvailability::Unavailable(message) => (message.clone(), false),
    };
    let mut lines = vec![message.clone(), String::new()];
    if missing || message.contains(&t!("Cập nhật Git")) {
        lines.extend(git_install_instructions(std::env::consts::OS));
    } else {
        lines.push(t!("Kiểm tra Git trong PATH và quyền thực thi của chương trình."));
    }
    lines.extend([String::new(), t!("Kiểm tra lại bằng: git --version"), t!("Sau đó mở lại Kapybara Git.")]);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_git_from_the_minimum_version() {
        assert!(supported_git_version("git version 2.38.2"));
        assert!(supported_git_version("git version 2.43.0.windows.1"));
        assert!(supported_git_version("git version 3.0.0"));
        assert!(!supported_git_version("git version 2.38.1"));
        assert!(!supported_git_version("git version 2.9"));
        assert!(!supported_git_version("nope"));
        assert!(matches!(probe_git(Duration::from_secs(5)), GitAvailability::Ready(_)));
    }
}
