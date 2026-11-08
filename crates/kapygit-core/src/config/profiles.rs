//! Workspace export/import and named presets, ported from `src/profiles.ts`. Bundles never carry
//! connection results.

use super::{Config, parse_config, write_private};
use crate::error::{Error, Result};
use crate::t;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Serializes writes per process, as the TypeScript queue per file did.
static WRITES: Mutex<()> = Mutex::new(());

fn bundle_value(config: &Config) -> Result<Value> {
    let mut copy = parse_config(&serde_json::to_value(config).map_err(|error| Error::Io(error.to_string()))?)?;
    if let Some(metadata) = copy.metadata.as_mut() {
        for info in metadata.values_mut() {
            info.connection = None;
        }
    }
    Ok(json!({"format": "kapygit.workspace", "version": 1, "config": copy}))
}

pub fn read_bundle(value: &Value) -> Result<Config> {
    if value.get("format") != Some(&json!("kapygit.workspace")) || value.get("version") != Some(&json!(1)) || value.get("config").is_none() {
        return Err(Error::refused(t!("Không phải cấu hình workspace kapygit phiên bản 1.")));
    }
    parse_config(&value["config"])
}

fn presets_file(file: &Path) -> PathBuf {
    PathBuf::from(format!("{}.presets.json", file.display()))
}

pub fn export_workspace(file: &Path, config: &Config) -> Result<()> {
    let value = bundle_value(config)?;
    let _guard = WRITES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    write_private(file, &(serde_json::to_string_pretty(&value).unwrap_or_default() + "\n"))
}

pub fn import_workspace(file: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(file)?;
    read_bundle(&serde_json::from_str(&text).map_err(|error| Error::refused(error.to_string()))?)
}

/// Presets saved next to the configuration, by name.
pub fn list_presets(file: &Path) -> Result<BTreeMap<String, Config>> {
    let text = match std::fs::read_to_string(presets_file(file)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
    };
    let value: Value = serde_json::from_str(&text).map_err(|_| Error::refused(t!("Tệp preset không hợp lệ.")))?;
    let Some(object) = value.as_object() else { return Err(Error::refused(t!("Tệp preset không hợp lệ."))) };
    object.iter().map(|(name, item)| Ok((name.clone(), read_bundle(item)?))).collect()
}

pub fn save_preset(file: &Path, name: &str, config: &Config) -> Result<()> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(|c| (c as u32) < 0x20) {
        return Err(Error::refused(t!("Tên preset cần 1–80 ký tự.")));
    }
    let value = bundle_value(config)?;
    let _guard = WRITES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut presets = serde_json::Map::new();
    for (key, preset) in list_presets(file)? {
        presets.insert(key, bundle_value(&preset)?);
    }
    presets.insert(name.to_string(), value);
    write_private(&presets_file(file), &(serde_json::to_string_pretty(&Value::Object(presets)).unwrap_or_default() + "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_round_trip_without_connection_results() {
        let dir = std::env::temp_dir().join(format!("kapygit-presets-{}", std::process::id()));
        let file = dir.join("config.json");
        let mut config = Config::empty();
        config.target = "main-dev".into();
        save_preset(&file, " team ", &config).unwrap();
        assert!(save_preset(&file, "", &config).is_err());
        let presets = list_presets(&file).unwrap();
        assert_eq!(presets["team"].target, "main-dev");
        export_workspace(&dir.join("export.json"), &config).unwrap();
        assert_eq!(import_workspace(&dir.join("export.json")).unwrap().target, "main-dev");
        assert!(read_bundle(&json!({"format": "other"})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
