//! Repository roots and path comparison that survives Windows 8.3 names, symlinks, slash styles
//! and case differences.

use super::runner::git;
use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

/// The top-level work tree containing `input`, resolved to its real path.
pub fn repository(input: &Path) -> Result<PathBuf> {
    let absolute = if input.is_absolute() { input.to_path_buf() } else { std::env::current_dir()?.join(input) };
    // Git cannot start in a missing folder; say so instead of the OS error it would report.
    if !absolute.is_dir() {
        return Err(Error::refused(crate::t!("Không tìm thấy thư mục: {0}", absolute.display())));
    }
    match git(&absolute, &["rev-parse", "--show-toplevel"]) {
        Ok(top) => real_path(Path::new(&top)),
        // The runner sets LC_ALL=C, so Git's wording is stable.
        Err(error) if error.git_output().contains("not a git repository") => {
            Err(Error::refused(crate::t!("Không phải repository Git: {0}", absolute.display())))
        }
        Err(error) => Err(error),
    }
}

/// The real path without Windows `\\?\` verbatim prefixes.
pub fn real_path(path: &Path) -> Result<PathBuf> {
    let resolved = std::fs::canonicalize(path).map_err(|error| Error::Io(format!("{}: {error}", path.display())))?;
    Ok(strip_verbatim(resolved))
}

fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

/// A form for comparing locations: real path when it exists, unified separators, and on
/// Windows lower case. Missing paths compare as written.
pub fn canonical_path(location: &Path) -> String {
    let absolute = if location.is_absolute() {
        location.to_path_buf()
    } else {
        std::env::current_dir().map(|dir| dir.join(location)).unwrap_or_else(|_| location.to_path_buf())
    };
    let resolved = real_path(&absolute).unwrap_or(absolute);
    let text = resolved.to_string_lossy().to_string();
    if cfg!(windows) {
        text.replace('/', "\\").trim_end_matches('\\').to_lowercase()
    } else {
        let trimmed = text.trim_end_matches('/');
        if trimmed.is_empty() { "/".to_string() } else { trimmed.to_string() }
    }
}

/// True when both refer to the same directory.
pub fn same_path(a: &Path, b: &Path) -> bool {
    a == b || canonical_path(a) == canonical_path(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_path_ignores_trailing_separators_and_dot_segments() {
        let dir = std::env::temp_dir();
        assert!(same_path(&dir, &dir.join(".")));
        assert!(!same_path(&dir.join("a-missing"), &dir.join("b-missing")));
        let mut trailing = dir.to_string_lossy().to_string();
        trailing.push(std::path::MAIN_SEPARATOR);
        assert!(same_path(&dir, Path::new(&trailing)));
    }
}
