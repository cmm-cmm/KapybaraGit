//! kapygit's command line, ported from `src/cli-args.ts`. `--help`, `--version` and
//! `--diagnostics` are answered before this runs.

use kapygit_core::i18n::Language;
use kapygit_core::t;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliArguments {
    /// Absolute path of `--config`, when given.
    pub config: Option<PathBuf>,
    /// Repository paths to add, in order.
    pub paths: Vec<String>,
    /// Directories passed with `--scan`.
    pub scans: Vec<String>,
    pub logs: bool,
    pub settings: bool,
    pub workspace: bool,
}

const FLAGS: [&str; 9] = ["--logs", "--settings", "--workspace", "--color", "--no-color", "--help", "-h", "--version", "--diagnostics"];

fn absolute(cwd: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    let joined = if path.is_absolute() { path.to_path_buf() } else { cwd.join(path) };
    let mut out = PathBuf::new();
    for part in joined.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Fails with a translated message naming the first invalid option.
pub fn parse_arguments(argv: &[String], cwd: &Path) -> Result<CliArguments, String> {
    let has = |flag: &str| argv.iter().any(|arg| arg == flag);
    let mut result = CliArguments { logs: has("--logs"), settings: has("--settings"), workspace: has("--workspace"), ..CliArguments::default() };
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        if FLAGS.contains(&arg.as_str()) {
            i += 1;
            continue;
        }
        if arg == "--lang" {
            i += 1;
            if argv.get(i).and_then(|value| Language::parse(value)).is_none() {
                return Err(t!("--lang cần vi hoặc en."));
            }
        } else if arg == "--config" || arg == "--scan" {
            i += 1;
            let Some(value) = argv.get(i).filter(|value| !value.is_empty()) else { return Err(t!("{0} cần một đường dẫn.", arg)) };
            if arg == "--config" {
                result.config = Some(absolute(cwd, value));
            } else {
                result.scans.push(value.clone());
            }
        } else if arg.starts_with('-') {
            return Err(t!("Tùy chọn không hợp lệ: {0}", arg));
        } else {
            result.paths.push(arg.clone());
        }
        i += 1;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn parses_paths_scans_and_flags() {
        let parsed = parse_arguments(&args(&["a", "--scan", "dir", "--config", "c.json", "--logs", "--lang", "en", "--no-color"]), Path::new("/w")).unwrap();
        assert_eq!(parsed.paths, ["a"]);
        assert_eq!(parsed.scans, ["dir"]);
        assert_eq!(parsed.config, Some(PathBuf::from("/w/c.json")));
        assert!(parsed.logs && !parsed.settings);
        assert!(parse_arguments(&args(&["--lang", "fr"]), Path::new("/")).is_err());
        assert!(parse_arguments(&args(&["--config"]), Path::new("/")).is_err());
        assert!(parse_arguments(&args(&["--bogus"]), Path::new("/")).is_err());
    }
}
