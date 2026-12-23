//! The workspace configuration: repositories, per-repo metadata and application settings.
//! Files are written whole (temp file + rename, owner-only) and every save applies its change
//! to the newest file, so several sessions sharing one configuration keep each other's edits.

pub mod cache;
pub mod profiles;

use crate::actions::{self, validate_bindings};
use crate::error::{Error, Result};
use crate::git::connection::Connection;
use crate::git::custom::{CustomCommand, validate_custom_commands};
use crate::git::paths::repository;
use crate::git::status::protected_branch_names;
use crate::i18n::Language;
use crate::t;
use crate::time::{now_iso, parse_iso};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Ctrl+P keeps this many recently run commands at the top.
pub const RECENT_LIMIT: usize = 5;
/// Color themes, in the order Settings cycles through them. `dark` is the default.
pub const THEMES: [&str; 5] = ["dark", "light", "contrast", "soft", "warm"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RepoContext {
    pub checked: bool,
    pub selected: Vec<String>,
    pub known: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub name: String,
    pub notes: String,
    pub added_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// `Some(false)`: added by starting inside its folder and not yet part of Merge all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_all: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_merge_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<Connection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<RepoContext>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub version: u8,
    pub repos: Vec<String>,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_count: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouse_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_push_after_merge_all: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_after_merge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_select_new_branches: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_remote_branches: Option<bool>,
    /// Look for a new Kapybara Git once a day while the TUI runs (default on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_updates: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protected_branches: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_repo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<BTreeMap<String, RepoInfo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_fetch_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keybindings: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_commands: Option<Vec<CustomCommand>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Symbol set: `unicode` (default), `nerd`, `ascii` or `classic`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icons: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_panel_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_diff: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_commands: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_filter: Option<String>,
}

impl Config {
    pub fn empty() -> Config {
        Config { version: 1, target: "dev".into(), ..Config::default() }
    }
    pub fn protected(&self) -> Vec<String> {
        self.protected_branches.clone().unwrap_or_default()
    }
    pub fn language(&self) -> Option<Language> {
        self.language.as_deref().and_then(Language::parse)
    }
}

/// `$KAPYBARA_GIT_CONFIG`, else `$XDG_CONFIG_HOME/kapybara-git/config.json` (or `~/.config/…`);
/// an existing pre-rename `repo-fleet` configuration is reused when the new one is missing.
pub fn config_file() -> PathBuf {
    for name in ["KAPYBARA_GIT_CONFIG", "REPO_FLEET_CONFIG"] {
        if let Some(value) = std::env::var_os(name).filter(|value| !value.is_empty()) {
            return PathBuf::from(value);
        }
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let preferred = base.join("kapybara-git").join("config.json");
    let legacy = base.join("repo-fleet").join("config.json");
    if !preferred.exists() && legacy.exists() { legacy } else { preferred }
}

fn invalid(message: String) -> Error {
    Error::Refused(message)
}
fn is_date(value: &Value) -> bool {
    value.as_str().and_then(parse_iso_loose).is_some()
}
/// Accepts the ISO forms JavaScript writes (`…Z`, with or without milliseconds).
fn parse_iso_loose(text: &str) -> Option<i64> {
    parse_iso(text)
}
fn has_control(text: &str) -> bool {
    text.chars().any(|ch| (ch as u32) < 0x20 || ch as u32 == 0x7f)
}

/// Validates a parsed configuration file; the messages match the TypeScript version.
pub fn parse_config(data: &Value) -> Result<Config> {
    let object = data.as_object().ok_or_else(|| invalid(t!("Cấu hình không hợp lệ.")))?;
    let repos = object.get("repos").and_then(Value::as_array);
    let target = object.get("target").and_then(Value::as_str).filter(|target| !target.is_empty());
    if object.get("version") != Some(&Value::from(1)) || repos.is_none() || !repos.unwrap().iter().all(Value::is_string) || target.is_none() {
        return Err(invalid(t!("Cấu hình không hợp lệ.")));
    }
    let mut seen = HashSet::new();
    let repos: Vec<String> = repos.unwrap().iter().filter_map(Value::as_str).filter(|root| seen.insert(root.to_string())).map(str::to_string).collect();
    let mut config = Config { version: 1, repos, target: target.unwrap().to_string(), ..Config::default() };
    let bool_field = |name: &str, message: String| -> Result<Option<bool>> {
        match object.get(name) {
            None => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(invalid(message)),
        }
    };
    if let Some(value) = object.get("protectedBranches") {
        let names = value.as_array().filter(|names| names.iter().all(|name| name.as_str().map(|n| !n.trim().is_empty()).unwrap_or(false)));
        let names = names.ok_or_else(|| invalid(t!("Danh sách nhánh bảo vệ không hợp lệ.")))?;
        config.protected_branches = Some(protected_branch_names(&names.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>()));
    }
    if let Some(value) = object.get("workerCount") {
        match value.as_u64().filter(|count| (1..=4).contains(count) && value.is_u64()) {
            Some(count) => config.worker_count = Some(count as u8),
            None => return Err(invalid(t!("Số worker phải là số nguyên từ 1 đến 4."))),
        }
    }
    config.cache_enabled = bool_field("cacheEnabled", t!("Thiết lập cache không hợp lệ."))?;
    config.mouse_enabled = bool_field("mouseEnabled", t!("Thiết lập chuột không hợp lệ."))?;
    config.ask_push_after_merge_all = bool_field("askPushAfterMergeAll", t!("Thiết lập hỏi push sau Merge all không hợp lệ."))?;
    config.return_after_merge = bool_field("returnAfterMerge", t!("Thiết lập quay lại nhánh sau merge không hợp lệ."))?;
    config.auto_select_new_branches = bool_field("autoSelectNewBranches", t!("Thiết lập tự chọn nhánh mới không hợp lệ."))?;
    config.import_remote_branches = bool_field("importRemoteBranches", t!("Thiết lập import nhánh remote không hợp lệ."))?;
    config.check_updates = bool_field("checkUpdates", t!("Thiết lập tự kiểm tra bản mới không hợp lệ."))?;
    if let Some(active) = object.get("activeRepo").and_then(Value::as_str)
        && config.repos.iter().any(|root| root == active)
    {
        config.active_repo = Some(active.to_string());
    }
    if let Some(value) = object.get("metadata") {
        let metadata = value.as_object().ok_or_else(|| invalid(t!("Metadata không hợp lệ.")))?;
        let mut result = BTreeMap::new();
        for root in &config.repos {
            let Some(info) = metadata.get(root) else { continue };
            result.insert(root.clone(), parse_repo_info(root, info)?);
        }
        config.metadata = Some(result);
    }
    for (name, minimum, maximum) in [("refreshSeconds", 5u64, 300u64), ("autoFetchSeconds", 30, 3600)] {
        if let Some(value) = object.get(name) {
            match value.as_u64().filter(|n| *n == 0 || (minimum..=maximum).contains(n)) {
                Some(seconds) if value.is_u64() => {
                    if name == "refreshSeconds" {
                        config.refresh_seconds = Some(seconds as u32)
                    } else {
                        config.auto_fetch_seconds = Some(seconds as u32)
                    }
                }
                _ => return Err(invalid(t!("{0}: dùng 0 để tắt hoặc số giây {1}–{2}.", name, minimum, maximum))),
            }
        }
    }
    if let Some(value) = object.get("keybindings") {
        config.keybindings = Some(validate_bindings(value)?);
    }
    if let Some(value) = object.get("repoFilter") {
        let filter = value.as_str().filter(|filter| {
            ["all", "attention", "changes", "errors"].contains(filter)
                || filter.strip_prefix("group:").map(|group| (1..=40).contains(&group.chars().count()) && !has_control(group)).unwrap_or(false)
        });
        config.repo_filter = Some(filter.ok_or_else(|| invalid(t!("Bộ lọc repo không hợp lệ.")))?.to_string());
    }
    // Unknown or stale ids are dropped rather than failing the whole configuration.
    if let Some(value) = object.get("recentCommands") {
        let items = value.as_array().ok_or_else(|| invalid(t!("recentCommands cần là danh sách action ID.")))?;
        let mut recent: Vec<String> = Vec::new();
        for id in items.iter().filter_map(Value::as_str) {
            if actions::find(id).is_some() && !recent.iter().any(|known| known == id) {
                recent.push(id.to_string());
            }
        }
        recent.truncate(RECENT_LIMIT);
        config.recent_commands = Some(recent);
    }
    if let Some(value) = object.get("customCommands") {
        config.custom_commands = Some(validate_custom_commands(value)?);
    }
    if let Some(value) = object.get("icons") {
        let icons = value
            .as_str()
            .filter(|icons| ["unicode", "nerd", "ascii", "classic"].contains(icons))
            .ok_or_else(|| invalid(t!("Icons cần unicode/nerd/ascii/classic.")))?;
        config.icons = Some(icons.to_string());
    }
    if let Some(value) = object.get("theme") {
        let theme = value.as_str().filter(|theme| THEMES.contains(theme)).ok_or_else(|| invalid(t!("Theme cần dark/light/contrast/soft/warm.")))?;
        config.theme = Some(theme.to_string());
    }
    if let Some(value) = object.get("sidePanelPercent") {
        let percent = value.as_u64().filter(|n| value.is_u64() && (20..=45).contains(n)).ok_or_else(|| invalid(t!("Độ rộng cột trái cần 20–45%.")))?;
        config.side_panel_percent = Some(percent as u8);
    }
    if let Some(value) = object.get("language") {
        let language = value.as_str().filter(|code| Language::parse(code).map(|language| language.code() == *code).unwrap_or(false));
        config.language = Some(language.ok_or_else(|| invalid(t!("Ngôn ngữ cần vi hoặc en.")))?.to_string());
    }
    config.wrap_diff = bool_field("wrapDiff", t!("wrapDiff cần boolean."))?;
    Ok(config)
}

fn parse_repo_info(root: &str, info: &Value) -> Result<RepoInfo> {
    let bad = || invalid(t!("Thông tin repo không hợp lệ: {0}", root));
    let object = info.as_object().ok_or_else(bad)?;
    let name = object.get("name").and_then(Value::as_str).ok_or_else(bad)?;
    let notes = object.get("notes").and_then(Value::as_str).ok_or_else(bad)?;
    let added = object.get("addedAt").filter(|value| is_date(value)).and_then(Value::as_str).ok_or_else(bad)?;
    let mut saved = RepoInfo {
        name: name.chars().take(120).collect(),
        notes: notes.chars().take(1000).collect(),
        added_at: added.to_string(),
        group: None,
        merge_all: None,
        last_sync_at: None,
        last_merge_at: None,
        connection: None,
        target: None,
        context: None,
    };
    if let Some(value) = object.get("target") {
        let target = value.as_str().filter(|target| !target.trim().is_empty()).ok_or_else(|| invalid(t!("Nhánh đích của repo không hợp lệ.")))?;
        saved.target = Some(target.to_string());
    }
    if let Some(value) = object.get("group") {
        let group = value.as_str().filter(|group| !group.trim().is_empty() && group.chars().count() <= 40 && !has_control(group));
        saved.group = Some(group.ok_or_else(|| invalid(t!("Nhóm repo cần 1–40 ký tự trên một dòng.")))?.trim().to_string());
    }
    if let Some(value) = object.get("mergeAll") {
        if value != &Value::Bool(false) {
            return Err(invalid(t!("mergeAll của repo chỉ nhận false.")));
        }
        saved.merge_all = Some(false);
    }
    if let Some(value) = object.get("context") {
        let strings = |field: &str| -> Option<Vec<String>> {
            let mut seen = BTreeSet::new();
            let list = value.get(field)?.as_array()?;
            if !list.iter().all(Value::is_string) {
                return None;
            }
            Some(list.iter().filter_map(Value::as_str).filter(|name| seen.insert(name.to_string())).map(str::to_string).collect())
        };
        match (value.get("checked").and_then(Value::as_bool), strings("selected"), strings("known")) {
            (Some(checked), Some(selected), Some(known)) => saved.context = Some(RepoContext { checked, selected, known }),
            _ => return Err(invalid(t!("Ngữ cảnh repo không hợp lệ."))),
        }
    }
    for key in ["lastSyncAt", "lastMergeAt"] {
        if let Some(value) = object.get(key) {
            if !is_date(value) {
                return Err(invalid(t!("Thời gian {0} không hợp lệ.", key)));
            }
            let text = value.as_str().map(str::to_string);
            if key == "lastSyncAt" { saved.last_sync_at = text } else { saved.last_merge_at = text }
        }
    }
    if let Some(value) = object.get("connection") {
        let connection: Option<Connection> = serde_json::from_value(value.clone()).ok().filter(|c: &Connection| parse_iso_loose(&c.checked_at).is_some());
        saved.connection = Some(connection.ok_or_else(|| invalid(t!("Thông tin kết nối không hợp lệ.")))?);
    }
    Ok(saved)
}

/// Reads and validates `file`; a missing file is an empty workspace targeting `dev`.
pub fn load_config(file: &Path) -> Result<Config> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Config::empty()),
        Err(error) => return Err(invalid(t!("Không đọc được {0}: {1}", file.display(), error))),
    };
    let data: Value = serde_json::from_str(&text).map_err(|error| invalid(t!("Không đọc được {0}: {1}", file.display(), error)))?;
    let config = parse_config(&data).map_err(|error| invalid(t!("Không đọc được {0}: {1}", file.display(), error)))?;
    publish_names(&config);
    Ok(config)
}

/// Writes the whole file through a temporary file and a rename, readable by the owner only.
pub fn save_config(config: &Config, file: &Path) -> Result<()> {
    let text = serde_json::to_string_pretty(config).map_err(|error| Error::Io(error.to_string()))? + "\n";
    write_private(file, &text)
}

/// Replaces `file` atomically (temporary file + rename); the owner alone can read it.
pub fn write_private(file: &Path, text: &str) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A name of its own per write: two threads of one process never share a temporary file.
    let temp = file.with_file_name(format!(
        "{}.{}.{}.tmp",
        file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        std::process::id(),
        crate::journal::random_uuid()
    ));
    let written = (|| -> Result<()> {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut handle = options.open(&temp)?;
        handle.write_all(text.as_bytes())?;
        handle.sync_all()?;
        drop(handle);
        std::fs::rename(&temp, file)?;
        Ok(())
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// How long a save waits for another process (another TUI, an agent or the MCP server) that is
/// saving the same configuration.
const CONFIG_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// An exclusive lock on `<file>.lock`, held for one read-change-write of the configuration. The
/// operating system releases it when the handle is dropped or the process ends, so a process
/// killed while saving never leaves the configuration locked.
fn lock_config(file: &Path) -> Result<std::fs::File> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = format!("{}.lock", file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    let lock = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(file.with_file_name(name))?;
    let start = std::time::Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) if start.elapsed() < CONFIG_LOCK_WAIT => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(Error::refused(t!("Một tiến trình Kapybara Git khác đang lưu cấu hình {0}. Thử lại sau.", file.display())));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
        }
    }
}

/// Size and modification time of the file this session last wrote or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigStamp {
    pub modified_nanos: u128,
    pub size: u64,
}
pub fn config_stamp(file: &Path) -> Option<ConfigStamp> {
    let info = std::fs::metadata(file).ok()?;
    let modified_nanos = info.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(ConfigStamp { modified_nanos, size: info.len() })
}

/// Applies `update` to the newest saved configuration instead of this session's copy; the file
/// is read again only when its size or modification time changed since `known`. The whole
/// read-change-write holds [`lock_config`], so two processes saving at once keep both changes.
/// A file changed elsewhere that no longer reads is refused and left as it is.
pub fn update_config_file(
    file: &Path,
    memory: &Config,
    known: Option<ConfigStamp>,
    update: impl FnOnce(&Config) -> Result<Config>,
) -> Result<(Config, Option<ConfigStamp>)> {
    let _lock = lock_config(file)?;
    let current = config_stamp(file);
    let base = match current {
        Some(stamp) if Some(stamp) != known => load_config(file).map_err(|error| {
            Error::refused(t!("Không lưu: {0}\nFile đã được sửa ngoài Kapybara Git và đang lỗi nên được giữ nguyên. Sửa file rồi thử lại.", error))
        })?,
        _ => memory.clone(),
    };
    let next = update(&base)?;
    publish_names(&next);
    if next == base {
        return Ok((base, current));
    }
    save_config(&next, file)?;
    Ok((next, config_stamp(file)))
}

/// Display names of the repos in the configuration this process read or saved last, for the
/// messages of Git operations that only know the repo's path (merge, sync, refusals).
static NAMES: std::sync::RwLock<BTreeMap<String, String>> = std::sync::RwLock::new(BTreeMap::new());

/// Makes the display names of `config` the ones [`repo_label`] gives.
pub fn publish_names(config: &Config) {
    let names = config.metadata.iter().flatten().map(|(root, info)| (root.clone(), info.name.clone())).collect();
    *NAMES.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = names;
}

/// The display name of the repo at `path` as the user named it, or else its folder name.
pub fn repo_label(path: &Path) -> String {
    let root = path.to_string_lossy();
    let trimmed = root.trim_end_matches(['/', '\\']);
    let names = NAMES.read().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(name) = names.get(root.as_ref()).or_else(|| names.get(trimmed)).filter(|name| !name.trim().is_empty()) {
        return name.clone();
    }
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| root.into_owned())
}

/// Workers when the configuration sets none: one per CPU core, between 2 and 4 (the limit the
/// Settings page allows). Reads still queue per repository; this only lets independent
/// repositories run side by side on bigger machines.
pub fn default_worker_count() -> u8 {
    std::thread::available_parallelism().map(|cores| cores.get()).unwrap_or(2).clamp(2, 4) as u8
}

impl Config {
    /// The configured worker count, or [`default_worker_count`].
    pub fn workers(&self) -> u8 {
        self.worker_count.unwrap_or_else(default_worker_count)
    }
}

/// The display name of `root` without copying its metadata (frames ask for it many times).
pub fn repo_name<'a>(config: &'a Config, root: &'a str) -> std::borrow::Cow<'a, str> {
    match config.metadata.as_ref().and_then(|metadata| metadata.get(root)) {
        Some(info) => std::borrow::Cow::Borrowed(info.name.as_str()),
        None => Path::new(root).file_name().map(|name| name.to_string_lossy()).unwrap_or(std::borrow::Cow::Borrowed(root)),
    }
}

pub fn repo_info(config: &Config, root: &str) -> RepoInfo {
    config.metadata.as_ref().and_then(|metadata| metadata.get(root)).cloned().unwrap_or_else(|| RepoInfo {
        name: Path::new(root).file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| root.to_string()),
        notes: String::new(),
        added_at: now_iso(),
        group: None,
        merge_all: None,
        last_sync_at: None,
        last_merge_at: None,
        connection: None,
        target: None,
        context: None,
    })
}

pub fn merge_target(config: &Config, root: Option<&str>) -> String {
    root.and_then(|root| config.metadata.as_ref()?.get(root)?.target.clone()).unwrap_or_else(|| config.target.clone())
}

/// Applies `change` to the metadata of each repo in `roots`; an unknown repo is refused.
/// A change to one repo's metadata.
pub type RepoChange<'a> = (String, &'a dyn Fn(&mut RepoInfo));

pub fn update_repo_infos(config: &Config, updates: &[RepoChange]) -> Result<Config> {
    if updates.is_empty() {
        return Ok(config.clone());
    }
    let mut next = config.clone();
    let mut metadata = next.metadata.take().unwrap_or_default();
    for (root, change) in updates {
        if !config.repos.contains(root) {
            return Err(invalid(t!("Repo chưa được thêm vào quản lý.")));
        }
        let mut info = metadata.get(root).cloned().unwrap_or_else(|| repo_info(config, root));
        change(&mut info);
        metadata.insert(root.clone(), info);
    }
    next.metadata = Some(metadata);
    Ok(next)
}
pub fn update_repo_info(config: &Config, root: &str, change: impl Fn(&mut RepoInfo)) -> Result<Config> {
    update_repo_infos(config, &[(root.to_string(), &change)])
}

/// Which repos are checked and which branches are selected/known in each.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceContext {
    pub checked: HashSet<String>,
    pub selected: HashMap<String, BTreeSet<String>>,
    pub known: HashMap<String, BTreeSet<String>>,
    pub active_repo: Option<String>,
    /// Repos this session tracks; others (added by another session) keep their saved context.
    pub roots: Option<HashSet<String>>,
}

pub fn update_workspace_context(config: &Config, state: &WorkspaceContext) -> Result<Config> {
    let mut next = config.clone();
    let mut metadata = next.metadata.take().unwrap_or_default();
    for root in &config.repos {
        if state.roots.as_ref().map(|roots| !roots.contains(root)).unwrap_or(false) {
            continue;
        }
        let selected: Vec<String> = state.selected.get(root).map(|set| set.iter().cloned().collect()).unwrap_or_default();
        let known: Vec<String> = state.known.get(root).map(|set| set.iter().cloned().collect()).unwrap_or_default();
        let context = RepoContext { checked: state.checked.contains(root), selected, known };
        let same = |previous: &RepoContext| {
            let sorted = |list: &[String]| list.iter().cloned().collect::<BTreeSet<_>>();
            previous.checked == context.checked && sorted(&previous.selected) == sorted(&context.selected) && sorted(&previous.known) == sorted(&context.known)
        };
        let mut info = metadata.get(root).cloned().unwrap_or_else(|| repo_info(config, root));
        if info.context.as_ref().map(same).unwrap_or(false) {
            continue;
        }
        info.context = Some(context);
        metadata.insert(root.clone(), info);
    }
    next.metadata = Some(metadata);
    let active = state.active_repo.clone().filter(|root| config.repos.contains(root));
    next.active_repo = active;
    Ok(next)
}

/// Repositories at `input` and up to two directory levels below it. Never follows symlinks or
/// enters hidden, `node_modules`, `vendor`, `dist` or `build` directories; stops after 2,000.
pub fn scan_repos(input: &Path) -> Result<Vec<String>> {
    let mut found = BTreeSet::new();
    let mut queue = VecDeque::from([(input.to_path_buf(), 0)]);
    let mut visited = 0;
    while let Some((dir, depth)) = queue.pop_front() {
        visited += 1;
        if visited > 2000 {
            break;
        }
        let entries: Vec<std::fs::DirEntry> = match std::fs::read_dir(&dir) {
            Ok(entries) => entries.filter_map(|entry| entry.ok()).collect(),
            Err(error) if depth == 0 => return Err(error.into()),
            Err(_) => continue,
        };
        if entries.iter().any(|entry| entry.file_name() == ".git") {
            if let Ok(root) = repository(&dir) {
                found.insert(root.to_string_lossy().to_string());
            }
            continue;
        }
        if depth >= 2 {
            continue;
        }
        let mut children: Vec<PathBuf> = entries
            .iter()
            .filter(|entry| entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                !name.starts_with('.') && !["node_modules", "vendor", "dist", "build"].contains(&name.as_str())
            })
            .map(|entry| entry.path())
            .collect();
        children.sort();
        queue.extend(children.into_iter().map(|child| (child, depth + 1)));
    }
    Ok(found.into_iter().collect())
}

/// The configuration as a JSON object, for presets and exports.
pub fn to_value(config: &Config) -> Map<String, Value> {
    match serde_json::to_value(config) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kapygit-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validation_matches_the_typescript_rules() {
        let added = "2026-01-01T00:00:00.000Z";
        let config = parse_config(&json!({"version": 1, "repos": ["/a", "/a", "/b"], "target": "dev", "workerCount": 3, "protectedBranches": ["Release"], "activeRepo": "/missing",
            "recentCommands": ["repo.merge", "nope", "repo.merge"], "repoFilter": "group:api",
            "metadata": {"/a": {"name": "A", "notes": "", "addedAt": added, "group": "api", "mergeAll": false, "context": {"checked": false, "selected": ["x", "x"], "known": []}}}}))
        .unwrap();
        assert_eq!(config.repos, vec!["/a", "/b"]);
        assert_eq!(config.protected_branches.as_deref().unwrap(), ["main", "master", "release"]);
        assert_eq!(config.active_repo, None);
        assert_eq!(config.recent_commands.as_deref().unwrap(), ["repo.merge"]);
        let info = &config.metadata.as_ref().unwrap()["/a"];
        assert_eq!((info.group.as_deref(), info.merge_all, info.context.as_ref().unwrap().selected.len()), (Some("api"), Some(false), 1));
        assert!(parse_config(&json!({"version": 1, "repos": [], "target": "dev", "workerCount": 5})).unwrap_err().to_string().contains("Số worker"));
        assert!(parse_config(&json!({"version": 1, "repos": [], "target": "dev", "refreshSeconds": 3})).is_err());
        assert!(parse_config(&json!({"version": 1, "repos": [], "target": "dev", "language": "EN"})).is_err());
        assert!(parse_config(&json!({"version": 1, "repos": [], "target": "dev", "repoFilter": "group:"})).is_err());
        assert!(parse_config(&json!({"version": 2, "repos": [], "target": "dev"})).is_err());
    }

    #[test]
    fn saving_applies_the_change_to_the_newest_file_so_another_sessions_repos_survive() {
        let dir = temp("sessions");
        let file = dir.join("config.json");
        save_config(&Config { repos: vec!["/api".into()], ..Config::empty() }, &file).unwrap();
        let first = (load_config(&file).unwrap(), config_stamp(&file));
        let (second, _) = update_config_file(&file, &load_config(&file).unwrap(), config_stamp(&file), |current| {
            let mut next = current.clone();
            next.repos.push("/web".into());
            update_repo_info(&next, "/web", |info| {
                info.merge_all = Some(false);
                info.context = Some(RepoContext::default());
            })
        })
        .unwrap();
        assert_eq!(second.repos, vec!["/api", "/web"]);
        let (saved, stamp) =
            update_config_file(&file, &first.0, first.1, |current| Ok(Config { repo_filter: Some("changes".into()), ..current.clone() })).unwrap();
        assert_eq!((saved.repos.len(), saved.repo_filter.as_deref()), (2, Some("changes")));
        let context =
            WorkspaceContext { checked: HashSet::from(["/api".to_string()]), roots: Some(HashSet::from(["/api".to_string()])), ..WorkspaceContext::default() };
        let (with_context, stamp) = update_config_file(&file, &saved, stamp, |current| update_workspace_context(current, &context)).unwrap();
        let metadata = with_context.metadata.as_ref().unwrap();
        assert!(!metadata["/web"].context.as_ref().unwrap().checked && metadata["/api"].context.as_ref().unwrap().checked);
        assert_eq!(load_config(&file).unwrap(), with_context);
        let before = std::fs::read_to_string(&file).unwrap();
        let (same, _) = update_config_file(&file, &with_context, stamp, |current| Ok(current.clone())).unwrap();
        assert_eq!((same, std::fs::read_to_string(&file).unwrap()), (with_context, before));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_file_changed_elsewhere_is_refused_and_kept_until_it_is_fixed() {
        let dir = temp("broken");
        let file = dir.join("config.json");
        save_config(&Config { repos: vec!["/api".into()], ..Config::empty() }, &file).unwrap();
        let (memory, known) = (load_config(&file).unwrap(), config_stamp(&file));
        // Someone is editing the file by hand and saved it half done.
        let broken = "{\"version\": 1, \"repos\": [\"/api\", \"/web\"";
        std::fs::write(&file, broken).unwrap();
        let filter = |current: &Config| Ok(Config { repo_filter: Some("changes".into()), ..current.clone() });
        assert!(update_config_file(&file, &memory, known, filter).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken, "the broken file is left as it was");
        // Once fixed, the next save keeps the hand edit.
        std::fs::write(&file, r#"{"version": 1, "repos": ["/api", "/web"], "target": "dev"}"#).unwrap();
        let (saved, _) = update_config_file(&file, &memory, known, filter).unwrap();
        assert_eq!((saved.repos, saved.repo_filter.as_deref()), (vec!["/api".to_string(), "/web".to_string()], Some("changes")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sessions_saving_at_the_same_time_keep_every_change() {
        let dir = temp("concurrent");
        let file = dir.join("config.json");
        save_config(&Config::empty(), &file).unwrap();
        // Every session read the same configuration, then each adds its own repo at once.
        let (memory, known) = (load_config(&file).unwrap(), config_stamp(&file));
        let sessions = 8;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(sessions));
        let handles: Vec<_> = (0..sessions)
            .map(|index| {
                let (file, memory, barrier) = (file.clone(), memory.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    update_config_file(&file, &memory, known, |current| {
                        let mut next = current.clone();
                        next.repos.push(format!("/repo-{index}"));
                        Ok(next)
                    })
                    .map(|_| ())
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap().unwrap();
        }
        let mut repos = load_config(&file).unwrap().repos;
        repos.sort();
        assert_eq!(repos, (0..sessions).map(|index| format!("/repo-{index}")).collect::<Vec<_>>());
        // A failed change releases the lock and leaves no temporary file behind.
        assert!(update_config_file(&file, &memory, known, |_| Err(Error::refused("no"))).is_err());
        update_config_file(&file, &memory, None, |current| Ok(Config { repo_filter: Some("changes".into()), ..current.clone() })).unwrap();
        let leftovers: Vec<_> =
            std::fs::read_dir(&dir).unwrap().filter_map(|entry| entry.ok()).filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn typescript_files_load_and_round_trip() {
        let text = r#"{"version":1,"repos":["/r"],"target":"dev","askPushAfterMergeAll":true,"metadata":{"/r":{"name":"r","notes":"n","addedAt":"2026-11-07T14:25:09.123Z","lastSyncAt":"2026-11-07T14:25:09Z","connection":{"checkedAt":"2026-11-07T14:25:09.123Z","remotes":[{"name":"origin","online":true,"latencyMs":5}]}}}}"#;
        let config = parse_config(&serde_json::from_str(text).unwrap()).unwrap();
        assert_eq!(config.ask_push_after_merge_all, Some(true));
        let back = parse_config(&serde_json::to_value(&config).unwrap()).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn config_schema_matches_themes_icons_and_remappable_actions() {
        let schema: Value = serde_json::from_str(include_str!("../../../../schema/config.schema.json")).expect("valid schema json");
        let props = schema["properties"].as_object().expect("properties");
        let themes: Vec<&str> = props["theme"]["enum"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(themes, THEMES);
        let icons: Vec<&str> = props["icons"]["enum"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(icons, ["unicode", "nerd", "ascii", "classic"]);
        let schema_kb: BTreeSet<&str> = props["keybindings"]["properties"].as_object().unwrap().keys().map(String::as_str).collect();
        let remappable: BTreeSet<&str> =
            actions::ACTIONS.iter().filter(|a| a.group != actions::Group::Navigate && a.id != "app.quit" && a.id != "app.commands").map(|a| a.id).collect();
        assert_eq!(schema_kb, remappable);
    }
}
