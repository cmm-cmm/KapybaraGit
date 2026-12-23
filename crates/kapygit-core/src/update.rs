//! Is a newer Kapybara Git released, and how does this copy get it?
//!
//! The newest version is the highest `v<major>.<minor>.<patch>` tag of the public repository,
//! read with `git ls-remote`: Git is there anyway and already knows the user's proxy. How a copy
//! is updated depends on how it was installed, which its path tells ([`detect`]):
//!
//! - a global npm install runs `npm install --global` for that exact version;
//! - an archive from GitHub Releases is downloaded again (`curl`), checked against the release's
//!   `SHA256SUMS.txt`, started once to prove that it runs here, and swapped in;
//! - every other way (Scoop, Homebrew, Cargo, pnpm, npx…) belongs to a tool that keeps its own
//!   records, so the user gets its command instead ([`Plan::automatic`] is false).
//!
//! Nothing is installed without the caller asking for it: a check only reads.

use crate::error::{Error, Result};
use crate::git::runner::{GitOptions, run};
use crate::t;
use crate::time::{iso, parse_iso};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where the project lives; tags name the released versions.
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The TUI looks for a new version at most this often.
pub const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The Rust target of the release archive that runs on this machine, when there is one.
const TARGET: Option<&str> = if cfg!(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64")) {
    Some("x86_64-unknown-linux-gnu")
} else if cfg!(all(target_os = "linux", target_env = "gnu", target_arch = "aarch64")) {
    Some("aarch64-unknown-linux-gnu")
} else if cfg!(all(windows, any(target_arch = "x86_64", target_arch = "aarch64"))) {
    Some("x86_64-pc-windows-msvc")
} else {
    None
};

/// A released version. Pre-releases have no `Version`: they are never offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// `2.5.1` or `v2.5.1`, and nothing else.
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse::<u32>().ok()).flatten()
        });
        let version = Version { major: parts.next()??, minor: parts.next()??, patch: parts.next()?? };
        parts.next().is_none().then_some(version)
    }

    /// Whether this release is newer than the running `current`; a pre-release (`2.6.0-rc.1`) is
    /// older than the release of the same number.
    pub fn is_newer_than(self, current: &str) -> bool {
        let (base, pre) = match current.split_once(['-', '+']) {
            Some((base, _)) => (base, current.contains('-')),
            None => (current, false),
        };
        Version::parse(base).is_some_and(|base| if pre { self >= base } else { self > base })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Where versions and archives are read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// A Git URL whose tags are the releases.
    pub repository: String,
    /// The folder with one `v<version>` folder of archives per release.
    pub downloads: String,
}

impl Source {
    pub fn official() -> Source {
        Source { repository: REPOSITORY.into(), downloads: format!("{REPOSITORY}/releases/download") }
    }

    /// The official source. In the test driver: the folder in `KAPYGIT_TEST_UPDATE_SOURCE`
    /// (`repo.git` and `downloads`), or none at all, so tests never reach the network.
    pub fn for_process() -> Option<Source> {
        if std::env::var("KAPYGIT_TEST_DRIVER").as_deref() != Ok("1") {
            return Some(Source::official());
        }
        let folder = PathBuf::from(std::env::var_os("KAPYGIT_TEST_UPDATE_SOURCE")?);
        let downloads = folder.join("downloads").to_string_lossy().replace('\\', "/");
        Some(Source {
            repository: folder.join("repo.git").to_string_lossy().into_owned(),
            downloads: format!("file://{}{downloads}", if downloads.starts_with('/') { "" } else { "/" }),
        })
    }
}

/// The page with the notes and files of a release.
pub fn release_url(version: Version) -> String {
    format!("{REPOSITORY}/releases/tag/v{version}")
}

/// The newest released version, asked from the network.
pub fn latest(source: &Source) -> Result<Version> {
    let options = GitOptions { timeout: Duration::from_secs(20), max_output: 1024 * 1024, ..GitOptions::default() };
    // No credential helper: a public repository needs none, and no window may open for this.
    let args = ["-c", "credential.helper=", "ls-remote", "--tags", "--refs", "--", &source.repository, "refs/tags/v*"];
    let output =
        run(&std::env::temp_dir(), &args, &options).map_err(|error| Error::refused(t!("Không kiểm tra được bản mới. Cần mạng tới GitHub.\n{0}", error)))?;
    newest_tag(&output).ok_or_else(|| Error::refused(t!("Không thấy phiên bản nào đã phát hành.")))
}

fn newest_tag(refs: &str) -> Option<Version> {
    refs.lines().filter_map(|line| Version::parse(line.rsplit_once("refs/tags/")?.1.trim())).max()
}

// ---- The last check, kept between runs ----------------------------------------------------------

/// What the last check found, saved next to the configuration so that starting the TUI does not
/// ask the network each time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastCheck {
    pub at_millis: i64,
    pub latest: Version,
}

impl LastCheck {
    /// Whether the next automatic check is due. A time in the future (a corrected clock) counts.
    pub fn is_due(&self, now_millis: i64) -> bool {
        !(0..CHECK_EVERY.as_millis() as i64).contains(&(now_millis - self.at_millis))
    }
}

fn check_file(config: &Path) -> PathBuf {
    config.with_file_name("update-check.json")
}

pub fn load_check(config: &Path) -> Option<LastCheck> {
    let value: Value = serde_json::from_str(&std::fs::read_to_string(check_file(config)).ok()?).ok()?;
    Some(LastCheck { at_millis: parse_iso(value["checkedAt"].as_str()?)?, latest: Version::parse(value["latest"].as_str()?)? })
}

/// Best effort: without the file the next start simply checks again. The configuration folder is
/// never created for it (`sudo kapygit update` must not leave a folder owned by root).
pub fn save_check(config: &Path, check: LastCheck) {
    if config.parent().is_some_and(Path::is_dir) {
        let text = json!({"checkedAt": iso(check.at_millis), "latest": check.latest.to_string()}).to_string();
        let _ = crate::config::write_private(&check_file(config), &text);
    }
}

// ---- How this copy was installed ----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Method {
    /// `npm install --global kapygit`, into this prefix.
    Npm {
        prefix: PathBuf,
    },
    /// A dependency of some project's `node_modules`.
    NpmProject,
    Npx,
    Pnpm,
    Yarn,
    Bun,
    Volta,
    Scoop,
    Homebrew,
    Cargo,
    /// Built in a source checkout (`target/release/kapygit`).
    Source,
    /// A file from GitHub Releases, wherever the user put it.
    Download,
}

impl Method {
    /// A stable name for scripts and agents.
    pub fn id(&self) -> &'static str {
        match self {
            Method::Npm { .. } => "npm",
            Method::NpmProject => "npm-project",
            Method::Npx => "npx",
            Method::Pnpm => "pnpm",
            Method::Yarn => "yarn",
            Method::Bun => "bun",
            Method::Volta => "volta",
            Method::Scoop => "scoop",
            Method::Homebrew => "homebrew",
            Method::Cargo => "cargo",
            Method::Source => "source",
            Method::Download => "download",
        }
    }
    pub fn label(&self) -> String {
        match self {
            Method::Npm { .. } => t!("npm (toàn máy)"),
            Method::NpmProject => t!("npm (trong một project)"),
            Method::Npx => "npx".into(),
            Method::Pnpm => "pnpm".into(),
            Method::Yarn => "Yarn".into(),
            Method::Bun => "Bun".into(),
            Method::Volta => "Volta".into(),
            Method::Scoop => "Scoop".into(),
            Method::Homebrew => "Homebrew".into(),
            Method::Cargo => "Cargo".into(),
            Method::Source => t!("tự build từ mã nguồn"),
            Method::Download => t!("file tải từ GitHub Releases"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    /// The executable that runs now.
    pub executable: PathBuf,
    pub method: Method,
}

impl Install {
    pub fn of_this_process() -> Result<Install> {
        let executable = std::env::current_exe()?;
        // Linux names a replaced executable `<path> (deleted)`; the new one is at `<path>`.
        let executable = match executable.to_str().and_then(|text| text.strip_suffix(" (deleted)")) {
            Some(path) if !executable.exists() => PathBuf::from(path),
            _ => executable,
        };
        Ok(detect(executable, std::env::var_os("CARGO_HOME").map(PathBuf::from).as_deref()))
    }
}

/// How the executable at this path was installed, from the folders it lies in.
pub fn detect(executable: PathBuf, cargo_home: Option<&Path>) -> Install {
    let folders: Vec<String> = executable.parent().into_iter().flat_map(Path::components).map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let within = |name: &str| folders.iter().any(|folder| folder == name);
    let ends = |tail: &[&str]| folders.len() >= tail.len() && folders[folders.len() - tail.len()..].iter().zip(tail).all(|(a, b)| a == b);
    let method = if within("@cmm_cmm") && within("node_modules") {
        if within("_npx") {
            Method::Npx
        } else if within("pnpm") || within(".pnpm") {
            Method::Pnpm
        } else if within(".bun") {
            Method::Bun
        } else if within(".volta") {
            Method::Volta
        } else if within("yarn") && within("global") {
            Method::Yarn
        } else {
            npm_prefix(&executable).map(|prefix| Method::Npm { prefix }).unwrap_or(Method::NpmProject)
        }
    } else if within("scoop") && within("apps") {
        Method::Scoop
    } else if within("cellar") {
        Method::Homebrew
    } else if ends(&[".cargo", "bin"]) || cargo_home.is_some_and(|home| executable.parent() == Some(&home.join("bin"))) {
        Method::Cargo
    } else if crate::workspace::app_checkout(&executable).is_some() {
        Method::Source
    } else {
        Method::Download
    };
    Install { executable, method }
}

/// The prefix of a global npm install: the folder whose `node_modules` (`lib/node_modules` except
/// on Windows) holds the package and that has the `kapygit` command npm made.
fn npm_prefix(executable: &Path) -> Option<PathBuf> {
    // The outermost `node_modules`: npm nests the platform package under `kapygit`'s own.
    let modules = executable.ancestors().filter(|dir| dir.file_name().is_some_and(|name| name == "node_modules")).last()?;
    let parent = modules.parent()?;
    if cfg!(windows) {
        return parent.join("kapygit.cmd").is_file().then(|| parent.to_path_buf());
    }
    let prefix = parent.parent().filter(|_| parent.file_name().is_some_and(|name| name == "lib"))?;
    prefix.join("bin").join("kapygit").symlink_metadata().is_ok().then(|| prefix.to_path_buf())
}

// ---- What updating means here -------------------------------------------------------------------

/// How this copy gets to `latest`, ready to show before anything changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub latest: Version,
    pub install: Install,
    /// [`apply`] can do it. Otherwise the user runs `command`.
    pub automatic: bool,
    /// What runs, or what the user has to run. Empty when there is no single command.
    pub command: String,
    /// Why it is not automatic, or what else to know.
    pub note: String,
}

/// The archive of `version` for this machine: its name without extension, and its file name.
fn archive(version: Version) -> Option<(String, String)> {
    let folder = format!("kapygit-{version}-{}", TARGET?);
    let file = format!("{folder}.{}", if cfg!(windows) { "zip" } else { "tar.gz" });
    Some((folder, file))
}

pub fn plan(install: Install, latest: Version, source: &Source) -> Plan {
    let manual = |command: String, note: String| (false, command, note);
    let npm = format!("npm install --global kapygit@{latest}");
    let (automatic, command, note) = match &install.method {
        Method::Npm { prefix } => {
            let modules = if cfg!(windows) { prefix.join("node_modules") } else { prefix.join("lib").join("node_modules") };
            if writable(&modules.join("kapygit")) && writable(&modules) {
                (true, npm, String::new())
            } else {
                manual(as_administrator(&npm), no_permission(&modules))
            }
        }
        Method::Download => match (archive(latest), install.executable.parent()) {
            (None, _) | (_, None) => manual(String::new(), t!("Chưa có file chạy sẵn cho máy này. Build lại từ mã nguồn, hoặc xem {0}", release_url(latest))),
            (Some((_, file)), Some(folder)) if writable(folder) => (true, format!("{}/v{latest}/{file}", source.downloads), String::new()),
            (_, Some(folder)) => manual(as_administrator(&format!("{} update", shown(&install.executable))), no_permission(folder)),
        },
        Method::NpmProject => manual(format!("npm install kapygit@{latest}"), t!("Chạy trong project có cài kapygit.")),
        Method::Npx => manual(format!("npx kapygit@{latest}"), t!("npx giữ bản đã tải; ghi rõ phiên bản để lấy bản mới.")),
        Method::Pnpm => manual(format!("pnpm add --global kapygit@{latest}"), String::new()),
        Method::Yarn => manual(format!("yarn global add kapygit@{latest}"), String::new()),
        Method::Bun => manual(format!("bun add --global kapygit@{latest}"), String::new()),
        Method::Volta => manual(format!("volta install kapygit@{latest}"), String::new()),
        Method::Scoop => manual("scoop update kapygit".into(), t!("Thoát Kapybara Git trước khi chạy.")),
        Method::Homebrew => manual("brew upgrade kapygit".into(), String::new()),
        Method::Cargo => manual(format!("cargo install --locked --git {REPOSITORY} --tag v{latest} kapygit"), String::new()),
        Method::Source => manual("git pull && cargo build --release".into(), t!("Chạy trong thư mục mã nguồn.")),
    };
    Plan { latest, install, automatic, command, note }
}

fn as_administrator(command: &str) -> String {
    if cfg!(windows) { command.to_string() } else { format!("sudo {command}") }
}
fn no_permission(folder: &Path) -> String {
    if cfg!(windows) {
        t!("Không ghi được vào {0}. Mở terminal bằng quyền Administrator rồi chạy lệnh trên.", folder.display())
    } else {
        t!("Tài khoản này không ghi được vào {0}.", folder.display())
    }
}
/// A path as it is typed in a shell.
fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text.contains(' ') { format!("\"{text}\"") } else { text.into_owned() }
}

/// Whether this process may create files in `folder`; only trying tells on every system.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".kapygit-write-{}", std::process::id()));
    let made = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    if made {
        let _ = std::fs::remove_file(&probe);
    }
    made
}

/// Runs an automatic plan; `step` hears what happens next. The running process keeps its old
/// code: the new version starts with the next one.
pub fn apply(plan: &Plan, source: &Source, step: &dyn Fn(String)) -> Result<()> {
    let executable = &plan.install.executable;
    remove_leftovers(&plan.install);
    // Another session may have updated this copy already.
    if reported_version(executable).ok() == Some(plan.latest) {
        return Ok(());
    }
    match (&plan.install.method, plan.automatic) {
        (Method::Npm { prefix }, true) => {
            step(t!("Đang chạy {0}…", plan.command));
            npm_install(prefix, executable, plan.latest)?;
        }
        (Method::Download, true) => replace_download(executable, plan.latest, source, step)?,
        _ => return Err(Error::refused(t!("Bản này không tự cập nhật được. {0} {1}", plan.note, plan.command))),
    }
    let now = reported_version(executable)?;
    if now != plan.latest {
        return Err(Error::refused(t!("Đã chạy cập nhật nhưng {0} vẫn là bản {1}, không phải {2}.", executable.display(), now, plan.latest)));
    }
    Ok(())
}

/// `<executable> --version`.
fn reported_version(executable: &Path) -> Result<Version> {
    let text = tool(executable.as_os_str().to_owned(), &["--version".into()], Duration::from_secs(20))?;
    Version::parse(text.trim()).ok_or_else(|| Error::refused(t!("{0} không trả về phiên bản hợp lệ.", executable.display())))
}

fn npm_install(prefix: &Path, executable: &Path, version: Version) -> Result<()> {
    // Windows cannot replace a folder with a running program in it, but it can move the program.
    let aside = if cfg!(windows) { Some(move_aside(executable, prefix)?) } else { None };
    let args = [
        "install".into(),
        "--global".into(),
        // The prefix this copy is in, whichever Node.js comes first on PATH.
        "--prefix".into(),
        prefix.as_os_str().to_owned(),
        "--prefer-online".into(),
        "--no-audit".into(),
        "--no-fund".into(),
        "--loglevel=error".into(),
        format!("kapygit@{version}").into(),
    ];
    let result = tool(if cfg!(windows) { "npm.cmd" } else { "npm" }.into(), &args, Duration::from_secs(600));
    if let Some(aside) = aside
        && !executable.exists()
    {
        let _ = std::fs::rename(aside, executable);
    }
    result.map(|_| ()).map_err(|error| {
        let text = error.to_string();
        if text.contains("ETARGET") || text.contains("No matching version") {
            Error::refused(t!("npm chưa có kapygit {0}. Bản mới lên npm sau GitHub vài phút; thử lại sau.", version))
        } else {
            Error::refused(t!("npm không cài được kapygit {0}:\n{1}", version, text))
        }
    })
}

/// A folder that disappears with its contents when dropped.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn replace_download(executable: &Path, version: Version, source: &Source, step: &dyn Fn(String)) -> Result<()> {
    let (folder, file) = archive(version).ok_or_else(|| Error::refused(t!("Chưa có file chạy sẵn cho máy này.")))?;
    let home = executable.parent().ok_or_else(|| Error::refused("no parent folder"))?;
    // Next to the executable: the same disk, so the last step is one rename.
    let scratch = Scratch(home.join(format!(".kapygit-update-{}", std::process::id())));
    std::fs::create_dir(&scratch.0)?;
    let base = format!("{}/v{version}", source.downloads);
    step(t!("Đang tải {0}…", file));
    let sums = scratch.0.join("SHA256SUMS.txt");
    download(&format!("{base}/SHA256SUMS.txt"), &sums)?;
    let expected = checksum_of(&std::fs::read_to_string(&sums)?, &file)
        .ok_or_else(|| Error::refused(t!("Bản {0} chưa có file cho máy này. Nếu vừa phát hành, thử lại sau vài phút.", version)))?;
    let packed = scratch.0.join(&file);
    download(&format!("{base}/{file}"), &packed)?;
    step(t!("Đang kiểm tra và thay file chạy…"));
    if sha256(&packed)? != expected {
        return Err(Error::refused(t!("{0} tải về không khớp SHA-256 của bản phát hành. Giữ nguyên bản đang dùng.", file)));
    }
    // Under sudo, tar would give the file to the user id that packed it.
    let args = ["--no-same-owner".into(), "-xf".into(), packed.into_os_string(), "-C".into(), scratch.0.clone().into_os_string()];
    tool(system_tool("tar"), &args, Duration::from_secs(120))?;
    let fresh = scratch.0.join(folder).join(if cfg!(windows) { "kapygit.exe" } else { "kapygit" });
    // Proves that it runs on this machine (a new glibc requirement, a security policy) while the
    // old one is still in place.
    if reported_version(&fresh)? != version {
        return Err(Error::refused(t!("File tải về không phải bản {0}. Giữ nguyên bản đang dùng.", version)));
    }
    if !cfg!(windows) {
        std::fs::set_permissions(&fresh, std::fs::metadata(executable)?.permissions())?;
        std::fs::rename(&fresh, executable)?;
        return Ok(());
    }
    let aside = move_aside(executable, home)?;
    rename_patiently(&fresh, executable).inspect_err(|_| {
        let _ = rename_patiently(&aside, executable);
    })
}

/// The SHA-256 that `SHA256SUMS.txt` gives for `file`.
fn checksum_of(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (digest, name) = line.split_once(char::is_whitespace)?;
        let hex = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
        (hex && name.trim().trim_start_matches('*') == file).then(|| digest.to_ascii_lowercase())
    })
}

fn sha256(file: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut handle = std::fs::File::open(file)?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match handle.read(&mut buffer)? {
            0 => break,
            read => hasher.update(&buffer[..read]),
        }
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Fetches `url` with `curl`, over HTTPS only (redirects included) unless it is a local file.
fn download(url: &str, to: &Path) -> Result<()> {
    let protocols = if url.starts_with("file://") { "=file" } else { "=https" };
    let mut args: Vec<std::ffi::OsString> =
        ["--fail", "--location", "--silent", "--show-error", "--connect-timeout", "20", "--max-time", "600"].into_iter().map(Into::into).collect();
    args.extend(["--proto".into(), protocols.into(), "--proto-redir".into(), protocols.into(), "--output".into(), to.as_os_str().to_owned(), url.into()]);
    tool(system_tool("curl"), &args, Duration::from_secs(620)).map(|_| ()).map_err(|error| Error::refused(t!("Không tải được {0}\n{1}", url, error)))
}

/// `curl` and `tar` that come with Windows, by full path: Git for Windows has its own on PATH,
/// and its `tar` reads neither zip files nor `C:\` paths.
fn system_tool(name: &str) -> std::ffi::OsString {
    if cfg!(windows)
        && let Some(root) = std::env::var_os("SystemRoot")
    {
        let path = PathBuf::from(root).join("System32").join(format!("{name}.exe"));
        if path.is_file() {
            return path.into_os_string();
        }
    }
    name.into()
}

/// Runs a program without a window or input and returns its output; its error text on failure.
fn tool(program: std::ffi::OsString, args: &[std::ffi::OsString], timeout: Duration) -> Result<String> {
    let name = Path::new(&program).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let mut command = Command::new(&program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Error::refused(t!("Không tìm thấy {0} trên máy.", name)),
        _ => Error::Io(format!("{name}: {error}")),
    })?;
    // Read on threads of their own, so a program that prints a lot never waits for this one.
    let reader = |stream: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(stream) = stream {
                let _ = stream.take(1024 * 1024).read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).into_owned()
        })
    };
    let out = reader(child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::refused(t!("{0} chạy quá lâu nên đã dừng.", name)));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if status.success() {
        return Ok(out);
    }
    let text = if err.trim().is_empty() { out } else { err };
    let text = text.trim();
    Err(Error::refused(if text.is_empty() { format!("{name}: {status}") } else { format!("{name}: {text}") }))
}

// ---- Windows: a running program can be moved, not overwritten -------------------------------------

/// Moves the running executable out of the way into `folder` (same disk). Windows keeps the file
/// until every process that runs it ends; [`remove_leftovers`] deletes it later.
fn move_aside(executable: &Path, folder: &Path) -> Result<PathBuf> {
    let aside = folder.join(format!("{LEFTOVER}{}-{}", std::process::id(), crate::journal::random_uuid()));
    std::fs::rename(executable, &aside)?;
    Ok(aside)
}
const LEFTOVER: &str = ".kapygit-old-";

/// A virus scanner may hold a file that was just written or started for a moment.
fn rename_patiently(from: &Path, to: &Path) -> Result<()> {
    let mut left = 20;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(_) if left > 0 => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// Deletes executables an earlier update moved aside, once nothing runs them any more.
pub fn remove_leftovers(install: &Install) {
    if !cfg!(windows) {
        return;
    }
    let folder = match &install.method {
        Method::Npm { prefix } => Some(prefix.as_path()),
        Method::Download => install.executable.parent(),
        _ => None,
    };
    for entry in folder.and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(LEFTOVER) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_compare_by_number_and_ignore_everything_else() {
        assert!(version("v2.10.0") > version("2.9.9"));
        for bad in ["", "v2", "2.5", "2.5.1.0", "2.5.1-rc.1", "2.5.x", "+2.5.1", "2..1"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert!(version("2.6.0").is_newer_than("2.5.9"));
        assert!(!version("2.5.1").is_newer_than("2.5.1") && !version("2.5.0").is_newer_than("2.5.1"));
        assert!(version("2.6.0").is_newer_than("2.6.0-rc.1") && !version("2.5.9").is_newer_than("2.6.0-rc.1"));
        let refs = "aaa\trefs/tags/v2.9.0\nbbb\trefs/tags/v2.10.0\nccc\trefs/tags/v3.0.0-beta.1\nddd\trefs/tags/vnext\n";
        assert_eq!(newest_tag(refs), Some(version("2.10.0")));
        assert_eq!(newest_tag(""), None);
    }

    #[test]
    fn the_path_tells_how_a_copy_was_installed() {
        let method = |path: &str| detect(PathBuf::from(path), Some(Path::new("/opt/cargo"))).method.id();
        assert_eq!(method("/home/u/.npm/_npx/1a2b/node_modules/@cmm_cmm/kapygit-linux-x64/bin/kapygit"), "npx");
        assert_eq!(
            method("/home/u/.local/share/pnpm/global/5/.pnpm/@cmm_cmm+kapygit-linux-x64@2.5.1/node_modules/@cmm_cmm/kapygit-linux-x64/bin/kapygit"),
            "pnpm"
        );
        assert_eq!(method("/home/u/.bun/install/global/node_modules/@cmm_cmm/kapygit-linux-x64/bin/kapygit"), "bun");
        assert_eq!(method("/home/u/.config/yarn/global/node_modules/@cmm_cmm/kapygit-linux-x64/bin/kapygit"), "yarn");
        assert_eq!(method("/w/site/node_modules/@cmm_cmm/kapygit-linux-x64/bin/kapygit"), "npm-project");
        assert_eq!(method("/home/linuxbrew/.linuxbrew/Cellar/kapygit/2.5.1/bin/kapygit"), "homebrew");
        assert_eq!(method("/home/u/scoop/apps/kapygit/current/kapygit.exe"), "scoop");
        assert_eq!(method("/home/u/.cargo/bin/kapygit"), "cargo");
        assert_eq!(method("/opt/cargo/bin/kapygit"), "cargo");
        assert_eq!(method("/usr/local/bin/kapygit"), "download");
        // This test itself was built in the source checkout.
        assert_eq!(detect(std::env::current_exe().unwrap(), None).method, Method::Source);
    }

    #[test]
    fn a_tool_that_owns_the_copy_keeps_updating_it() {
        let source = Source::official();
        let install = Install { executable: PathBuf::from("/x/kapygit"), method: Method::Cargo };
        let cargo = plan(install, version("2.6.0"), &source);
        assert!(!cargo.automatic);
        assert_eq!(cargo.command, format!("cargo install --locked --git {REPOSITORY} --tag v2.6.0 kapygit"));
        assert!(apply(&cargo, &source, &|_| {}).is_err(), "a manual plan never runs");
    }

    #[test]
    fn a_checksum_belongs_to_exactly_one_file() {
        let digest = "A".repeat(64);
        let sums = format!("{digest}  kapygit-2.6.0-x.zip\n{} *other.zip\nshort  bad.zip\n", "b".repeat(64));
        assert_eq!(checksum_of(&sums, "kapygit-2.6.0-x.zip"), Some("a".repeat(64)));
        assert_eq!(checksum_of(&sums, "other.zip"), Some("b".repeat(64)));
        assert_eq!(checksum_of(&sums, "bad.zip"), None);
        assert_eq!(checksum_of(&sums, "x.zip"), None);
    }

    #[test]
    fn the_last_check_is_kept_for_a_day() {
        let dir = Scratch(std::env::temp_dir().join(format!("kapygit-update-check-{}", std::process::id())));
        let config = dir.0.join("config.json");
        let check = LastCheck { at_millis: 1_794_061_509_123, latest: version("2.6.0") };
        save_check(&config, check);
        assert!(!dir.0.exists(), "the folder is not created for it");
        std::fs::create_dir_all(&dir.0).unwrap();
        assert_eq!(load_check(&config), None);
        save_check(&config, check);
        assert_eq!(load_check(&config), Some(check));
        let day = CHECK_EVERY.as_millis() as i64;
        assert!(!check.is_due(check.at_millis) && !check.is_due(check.at_millis + day - 1));
        assert!(check.is_due(check.at_millis + day) && check.is_due(check.at_millis - 1));
    }
}
