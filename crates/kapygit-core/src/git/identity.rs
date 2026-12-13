//! `user.name` / `user.email` in the global and local Git configuration, ported from
//! `src/git-identity.ts`. One field per write; Git's own config lock protects it.

use super::paths::repository;
use super::runner::{exit_code, git};
use crate::error::{Error, Result};
use crate::t;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IdentityScope {
    Global,
    Local,
}
impl IdentityScope {
    pub fn as_str(self) -> &'static str {
        match self {
            IdentityScope::Global => "global",
            IdentityScope::Local => "local",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IdentityKey {
    Name,
    Email,
}
impl IdentityKey {
    pub fn as_str(self) -> &'static str {
        match self {
            IdentityKey::Name => "user.name",
            IdentityKey::Email => "user.email",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigValue {
    pub value: String,
    pub origin: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityValues {
    pub name: ConfigValue,
    pub email: ConfigValue,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitIdentity {
    pub root: Option<PathBuf>,
    pub global: IdentityValues,
    pub local: Option<IdentityValues>,
    pub effective: Option<IdentityValues>,
    pub local_error: Option<String>,
}

/// One `user.name` / `user.email` entry: `(scope, origin, key, value)`, in the order Git reads
/// them (system, global, local, worktree, command), so the last one of a key is in effect.
type Entry = (String, String, String, String);

/// Every identity entry in one Git process: on Windows each process costs 40–80 ms, and the
/// Settings page needs three scopes of two keys.
fn read_entries(cwd: &Path) -> Result<Vec<Entry>> {
    let args = ["config", "--includes", "--null", "--show-origin", "--show-scope", "--get-regexp", "^user\\.(name|email)$"];
    let output = match git(cwd, &args) {
        Ok(output) => output,
        Err(error) if exit_code(&error) == Some(1) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(parse_entries(&output))
}

/// `scope\0origin\0key\nvalue\0` records of `git config --null --show-scope --show-origin`.
fn parse_entries(output: &str) -> Vec<Entry> {
    let fields: Vec<&str> = output.split('\0').collect();
    fields
        .chunks(3)
        .filter(|chunk| chunk.len() == 3)
        .map(|chunk| {
            let (key, value) = chunk[2].split_once('\n').unwrap_or((chunk[2], ""));
            (chunk[0].to_string(), chunk[1].to_string(), key.to_lowercase(), value.to_string())
        })
        .collect()
}

/// The values of `scope` (`None`: the ones in effect) from [`read_entries`].
fn values(entries: &[Entry], scope: Option<IdentityScope>) -> IdentityValues {
    let pick = |key: IdentityKey| {
        entries
            .iter()
            .rev()
            .find(|(entry_scope, _, entry_key, _)| entry_key == key.as_str() && scope.is_none_or(|scope| entry_scope == scope.as_str()))
            .map(|(_, origin, _, value)| ConfigValue { origin: origin.clone(), value: value.clone() })
            .unwrap_or_default()
    };
    IdentityValues { name: pick(IdentityKey::Name), email: pick(IdentityKey::Email) }
}

fn current_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir())
}

/// The identity of `root`, reused while no configuration file changed (opening Settings again
/// starts no Git process then; see [`super::fingerprint`]).
pub fn read_identity(root: Option<&Path>) -> Result<GitIdentity> {
    let layout = root.and_then(super::fingerprint::layout);
    match (root, layout) {
        (Some(root), Some(layout)) => super::fingerprint::config(&layout, root, "identity", || read_identity_now(Some(root))),
        _ => read_identity_now(root),
    }
}

/// [`read_identity`] without reuse.
pub fn read_identity_now(root: Option<&Path>) -> Result<GitIdentity> {
    let (mut valid, mut local_error) = (None, None);
    // The repository check and the configuration at once (two Git processes): a folder that is
    // not a repository still answers with the global entries, the only ones used then.
    let cwd = root.filter(|root| root.is_dir()).map(Path::to_path_buf).unwrap_or_else(current_dir);
    let (checked, entries) = std::thread::scope(|scope| {
        let checked = super::runner::spawn(scope, || root.map(repository));
        (super::runner::joined(checked), read_entries(&cwd))
    });
    match checked {
        Some(Ok(path)) => valid = Some(path),
        Some(Err(_)) => local_error = Some(t!("Repo không truy cập được. Chọn repo hợp lệ để sửa cấu hình local.")),
        None => {}
    }
    let entries = entries?;
    let global = values(&entries, Some(IdentityScope::Global));
    let Some(valid) = valid else { return Ok(GitIdentity { root: root.map(Path::to_path_buf), global, local_error, ..GitIdentity::default() }) };
    Ok(GitIdentity {
        local: Some(values(&entries, Some(IdentityScope::Local))),
        effective: Some(values(&entries, None)),
        root: Some(valid),
        global,
        local_error: None,
    })
}

pub fn validate_identity(key: IdentityKey, input: &str) -> Result<String> {
    if input.chars().any(|c| (c as u32) < 0x20 || c == '\x7f' || c == '<' || c == '>') {
        return Err(Error::refused(t!("Không dùng ký tự điều khiển hoặc dấu < > trong danh tính Git.")));
    }
    let value = input.trim();
    if value.is_empty() {
        return Err(Error::refused(t!("{0} không được để trống.", key.as_str())));
    }
    let length = value.encode_utf16().count();
    if key == IdentityKey::Name && length > 120 {
        return Err(Error::refused(t!("Tên tác giả tối đa 120 ký tự.")));
    }
    if key == IdentityKey::Email {
        let valid = value
            .split_once('@')
            .is_some_and(|(user, host)| !user.is_empty() && !host.is_empty() && !host.contains('@') && !value.chars().any(char::is_whitespace));
        if length > 254 || !valid {
            return Err(Error::refused(t!("Email không hợp lệ. Ví dụ: you@example.com")));
        }
    }
    Ok(value.to_string())
}

pub fn write_identity(scope: IdentityScope, key: IdentityKey, input: &str, root: Option<&Path>) -> Result<GitIdentity> {
    let value = validate_identity(key, input)?;
    let cwd = match (scope, root) {
        (IdentityScope::Local, None) => return Err(Error::refused(t!("Chọn repo trước khi sửa cấu hình local."))),
        (IdentityScope::Local, Some(root)) => repository(root)?,
        (IdentityScope::Global, Some(root)) => repository(root).unwrap_or_else(|_| current_dir()),
        (IdentityScope::Global, None) => current_dir(),
    };
    git(&cwd, &["config", &format!("--{}", scope.as_str()), "--replace-all", "--", key.as_str(), &value])?;
    read_identity(root)
}

/// Removes the local `user.name`/`user.email` so the repository uses the global identity.
pub fn inherit_global_identity(root: &Path) -> Result<GitIdentity> {
    let cwd = repository(root)?;
    for key in [IdentityKey::Name, IdentityKey::Email] {
        match git(&cwd, &["config", "--local", "--unset-all", key.as_str()]) {
            Err(error) if exit_code(&error) != Some(5) => return Err(error),
            _ => {}
        }
    }
    read_identity(Some(root))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_names_and_emails() {
        assert_eq!(validate_identity(IdentityKey::Name, "  Ada Lovelace ").unwrap(), "Ada Lovelace");
        assert!(validate_identity(IdentityKey::Name, "a<b").is_err());
        assert!(validate_identity(IdentityKey::Name, "   ").is_err());
        assert!(validate_identity(IdentityKey::Name, &"x".repeat(121)).is_err());
        assert!(validate_identity(IdentityKey::Email, "you@example.com").is_ok());
        assert!(validate_identity(IdentityKey::Email, "you@@example.com").is_err());
        assert!(validate_identity(IdentityKey::Email, "you example@x").is_err());
    }

    #[test]
    fn one_listing_gives_each_scope_and_the_value_in_effect() {
        let output = "global\0file:C:/home/.gitconfig\0user.name\nGlobal Name\0global\0file:C:/home/.gitconfig\0user.email\ng@x.test\0\
                      local\0file:.git/config\0user.name\nLocal Name\0local\0file:.git/config\0user.name\nLast Local\0";
        let entries = parse_entries(output);
        assert_eq!(entries.len(), 4);
        let global = values(&entries, Some(IdentityScope::Global));
        assert_eq!((global.name.value.as_str(), global.email.value.as_str()), ("Global Name", "g@x.test"));
        assert_eq!(global.name.origin, "file:C:/home/.gitconfig");
        let local = values(&entries, Some(IdentityScope::Local));
        assert_eq!((local.name.value.as_str(), local.email.value.as_str()), ("Last Local", ""));
        // In effect: the last entry Git read, whatever its scope.
        let effective = values(&entries, None);
        assert_eq!((effective.name.value.as_str(), effective.email.value.as_str()), ("Last Local", "g@x.test"));
        assert!(parse_entries("").is_empty());
    }
}
