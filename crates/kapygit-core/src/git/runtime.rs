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
    /// Git runs but is older than [`MINIMUM_GIT_VERSION`]: its `git version …` line.
    Outdated(String),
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
        if supported_git_version(&stdout) { GitAvailability::Ready(stdout) } else { GitAvailability::Outdated(stdout) }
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

/// Linux distributions with their own way to install or update Git.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinuxFamily {
    Ubuntu,
    Debian,
    Fedora,
    Arch,
    Suse,
    Alpine,
    Unknown,
}

/// The family of an `/etc/os-release` text, from `ID` and then `ID_LIKE`.
pub fn linux_family(os_release: &str) -> LinuxFamily {
    let field = |name: &str| {
        os_release
            .lines()
            .find_map(|line| line.strip_prefix(name).and_then(|rest| rest.strip_prefix('=')))
            .map(|value| value.trim().trim_matches('"').to_lowercase())
            .unwrap_or_default()
    };
    let (id, like) = (field("ID"), field("ID_LIKE"));
    for word in std::iter::once(id.as_str()).chain(like.split_whitespace()) {
        let family = match word {
            "ubuntu" | "linuxmint" | "pop" | "elementary" | "zorin" => LinuxFamily::Ubuntu,
            "debian" | "raspbian" => LinuxFamily::Debian,
            "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "ol" | "amzn" => LinuxFamily::Fedora,
            "arch" | "manjaro" | "endeavouros" => LinuxFamily::Arch,
            "opensuse" | "opensuse-leap" | "opensuse-tumbleweed" | "sles" | "suse" => LinuxFamily::Suse,
            "alpine" => LinuxFamily::Alpine,
            _ => continue,
        };
        return family;
    }
    LinuxFamily::Unknown
}

fn this_linux() -> LinuxFamily {
    std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .map(|text| linux_family(&text))
        .unwrap_or(LinuxFamily::Unknown)
}

/// The commands that install Git (`update`: bring an old one to the minimum version) on
/// `platform` (`std::env::consts::OS`); `family` matters on Linux only.
pub fn git_install_steps(platform: &str, family: LinuxFamily, update: bool) -> Vec<String> {
    match (platform, update) {
        ("windows", false) => vec!["Windows: winget install --id Git.Git --exact".into(), t!("Hoặc tải Git for Windows: https://git-scm.com/downloads/win")],
        ("windows", true) => vec!["Windows: winget upgrade --id Git.Git --exact".into(), t!("Hoặc tải Git for Windows: https://git-scm.com/downloads/win")],
        ("macos", false) => vec!["macOS: xcode-select --install".into(), t!("Hoặc dùng Homebrew: brew install git")],
        ("macos", true) => vec![
            "macOS: brew install git".into(),
            t!("Git của Xcode có thể cũ hơn: đặt /opt/homebrew/bin (Apple Silicon) hoặc /usr/local/bin (Intel) trước /usr/bin trong PATH."),
        ],
        (_, update) => match family {
            LinuxFamily::Ubuntu if update => vec![
                "Ubuntu: sudo add-apt-repository ppa:git-core/ppa && sudo apt update && sudo apt install git".into(),
                t!("Kho mặc định của Ubuntu LTS có thể cũ hơn Git {0}; PPA git-core có bản mới.", MINIMUM_GIT_VERSION),
            ],
            LinuxFamily::Ubuntu => vec!["Ubuntu: sudo apt install git".into()],
            LinuxFamily::Debian if update => vec![
                "Debian: sudo apt install -t \"$(. /etc/os-release && echo $VERSION_CODENAME)-backports\" git".into(),
                t!("Cần bật kho backports trước: https://backports.debian.org/Instructions/"),
            ],
            LinuxFamily::Debian => vec!["Debian: sudo apt install git".into()],
            LinuxFamily::Fedora => vec![if update { "Fedora / RHEL: sudo dnf upgrade git".into() } else { "Fedora / RHEL: sudo dnf install git".into() }],
            LinuxFamily::Arch => vec![if update { "Arch Linux: sudo pacman -Syu git".into() } else { "Arch Linux: sudo pacman -S git".into() }],
            LinuxFamily::Suse => vec![if update { "openSUSE: sudo zypper update git".into() } else { "openSUSE: sudo zypper install git".into() }],
            LinuxFamily::Alpine => vec![if update { "Alpine: sudo apk upgrade git".into() } else { "Alpine: sudo apk add git".into() }],
            LinuxFamily::Unknown => vec![
                "Ubuntu / Debian: sudo apt install git".into(),
                "Fedora / RHEL: sudo dnf install git".into(),
                "Arch Linux: sudo pacman -S git".into(),
                t!("Bản khác: https://git-scm.com/downloads/linux"),
            ],
        },
    }
}

/// The steps for this machine (see [`git_install_steps`]).
pub fn git_install_instructions(platform: &str) -> Vec<String> {
    git_install_steps(platform, if platform == "linux" { this_linux() } else { LinuxFamily::Unknown }, false)
}

/// Where installers usually put Git, for a Git that is installed but not on `PATH`.
fn usual_git_locations() -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    if cfg!(windows) {
        let mut found = Vec::new();
        for (variable, tail) in [("ProgramFiles", r"Git\cmd\git.exe"), ("ProgramFiles(x86)", r"Git\cmd\git.exe"), ("LOCALAPPDATA", r"Programs\Git\cmd\git.exe")]
        {
            if let Some(base) = std::env::var_os(variable) {
                found.push(PathBuf::from(base).join(tail));
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE") {
            found.push(PathBuf::from(home).join(r"scoop\shims\git.exe"));
        }
        found
    } else {
        ["/opt/homebrew/bin/git", "/usr/local/bin/git", "/usr/bin/git", "/home/linuxbrew/.linuxbrew/bin/git", "/opt/local/bin/git"]
            .iter()
            .map(PathBuf::from)
            .collect()
    }
}

/// A Git executable outside `PATH`, if one of the usual locations has it.
pub fn git_outside_path() -> Option<std::path::PathBuf> {
    usual_git_locations().into_iter().find(|path| path.is_file())
}

/// Why Git cannot be used, in a word an agent can act on, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHelp {
    /// `missing`, `notOnPath`, `outdated` or `broken`.
    pub problem: &'static str,
    pub message: String,
    /// The `git version` line, when Git ran.
    pub found: Option<String>,
    pub minimum: &'static str,
    /// Commands and advice, one per line.
    pub steps: Vec<String>,
}

/// The help for `status`; `None` when Git is ready.
pub fn git_help(status: &GitAvailability) -> Option<GitHelp> {
    let platform = std::env::consts::OS;
    let family = if platform == "linux" { this_linux() } else { LinuxFamily::Unknown };
    let help = |problem, message: String, found: Option<String>, steps| Some(GitHelp { problem, message, found, minimum: MINIMUM_GIT_VERSION, steps });
    match status {
        GitAvailability::Ready(_) => None,
        GitAvailability::Missing(message) => match git_outside_path() {
            Some(path) => {
                let folder = path.parent().map(|folder| folder.display().to_string()).unwrap_or_default();
                let mut steps = vec![t!("Thêm thư mục {0} vào PATH.", folder)];
                steps.push(if cfg!(windows) {
                    t!("Nếu vừa cài Git, chỉ cần mở terminal mới: PATH chỉ cập nhật ở cửa sổ mở sau khi cài.")
                } else {
                    t!("Nếu vừa cài Git, mở terminal mới hoặc chạy lại file cấu hình shell (ví dụ ~/.zshrc).")
                });
                help("notOnPath", t!("Đã cài Git ở {0} nhưng thư mục này không có trong PATH.", path.display()), None, steps)
            }
            None => {
                let mut steps = git_install_steps(platform, family, false);
                if platform == "windows" {
                    steps.push(t!("Cài xong, mở terminal mới để PATH có Git."));
                }
                help("missing", message.clone(), None, steps)
            }
        },
        GitAvailability::Outdated(version) => help(
            "outdated",
            t!("{0}: cần Git >= {1}. Cập nhật Git trước khi chạy.", version, MINIMUM_GIT_VERSION),
            Some(version.clone()),
            git_install_steps(platform, family, true),
        ),
        GitAvailability::Unavailable(message) => help(
            "broken",
            message.clone(),
            None,
            vec![t!("Kiểm tra Git trong PATH và quyền thực thi của chương trình."), t!("Cài lại Git nếu lệnh git --version cũng lỗi.")],
        ),
    }
}

/// The lines shown instead of the TUI when Git cannot be used.
pub fn git_problem_lines(status: &GitAvailability) -> Vec<String> {
    let Some(help) = git_help(status) else { return Vec::new() };
    let mut lines = vec![help.message, String::new()];
    lines.extend(help.steps);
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

    #[test]
    fn linux_families_come_from_id_then_id_like() {
        assert_eq!(linux_family("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n"), LinuxFamily::Ubuntu);
        assert_eq!(linux_family("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"), LinuxFamily::Ubuntu);
        assert_eq!(linux_family("ID=debian\n"), LinuxFamily::Debian);
        assert_eq!(linux_family("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n"), LinuxFamily::Fedora);
        assert_eq!(linux_family("ID=manjaro\nID_LIKE=arch\n"), LinuxFamily::Arch);
        assert_eq!(linux_family("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"), LinuxFamily::Suse);
        assert_eq!(linux_family("ID=alpine\n"), LinuxFamily::Alpine);
        assert_eq!(linux_family("ID=nixos\n"), LinuxFamily::Unknown);
        assert_eq!(linux_family(""), LinuxFamily::Unknown);
    }

    #[test]
    fn an_old_git_gets_update_steps_and_a_missing_one_install_steps() {
        let install = git_install_steps("linux", LinuxFamily::Ubuntu, false);
        assert_eq!(install, vec!["Ubuntu: sudo apt install git"]);
        let update = git_install_steps("linux", LinuxFamily::Ubuntu, true);
        assert!(update[0].contains("ppa:git-core/ppa"), "{update:?}");
        assert!(git_install_steps("windows", LinuxFamily::Unknown, true)[0].contains("winget upgrade"));
        assert!(git_install_steps("linux", LinuxFamily::Unknown, false).len() > 3);
        let outdated = git_help(&GitAvailability::Outdated("git version 2.30.1".into())).unwrap();
        assert_eq!((outdated.problem, outdated.found.as_deref(), outdated.minimum), ("outdated", Some("git version 2.30.1"), MINIMUM_GIT_VERSION));
        let broken = git_help(&GitAvailability::Unavailable("x".into())).unwrap();
        assert_eq!(broken.problem, "broken");
        assert!(git_help(&GitAvailability::Ready("git version 2.45.0".into())).is_none());
        let lines = git_problem_lines(&GitAvailability::Missing("none".into()));
        assert!(lines.iter().any(|line| line.contains("git --version")), "{lines:?}");
    }
}
