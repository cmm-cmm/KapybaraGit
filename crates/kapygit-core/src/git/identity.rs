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

fn read_value(cwd: &Path, scope: Option<IdentityScope>, key: IdentityKey) -> Result<ConfigValue> {
    let flag = scope.map(|scope| format!("--{}", scope.as_str()));
    let mut args: Vec<&str> = vec!["config"];
    if let Some(flag) = &flag {
        args.push(flag);
    }
    args.extend(["--includes", "--null", "--show-origin", "--get", key.as_str()]);
    match git(cwd, &args) {
        Ok(output) => Ok(match output.split_once('\0') {
            Some((origin, value)) => ConfigValue { origin: origin.to_string(), value: value.strip_suffix('\0').unwrap_or(value).to_string() },
            None => ConfigValue { origin: String::new(), value: output },
        }),
        Err(error) if exit_code(&error) == Some(1) => Ok(ConfigValue::default()),
        Err(error) => Err(error),
    }
}

fn read_values(cwd: &Path, scope: Option<IdentityScope>) -> Result<IdentityValues> {
    Ok(IdentityValues { name: read_value(cwd, scope, IdentityKey::Name)?, email: read_value(cwd, scope, IdentityKey::Email)? })
}

fn current_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir())
}

pub fn read_identity(root: Option<&Path>) -> Result<GitIdentity> {
    let (mut valid, mut local_error) = (None, None);
    if let Some(root) = root {
        match repository(root) {
            Ok(path) => valid = Some(path),
            Err(_) => local_error = Some(t!("Repo không truy cập được. Chọn repo hợp lệ để sửa cấu hình local.")),
        }
    }
    let cwd = valid.clone().unwrap_or_else(current_dir);
    let global = read_values(&cwd, Some(IdentityScope::Global))?;
    let Some(valid) = valid else { return Ok(GitIdentity { root: root.map(Path::to_path_buf), global, local_error, ..GitIdentity::default() }) };
    Ok(GitIdentity {
        local: Some(read_values(&valid, Some(IdentityScope::Local))?),
        effective: Some(read_values(&valid, None)?),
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
}
