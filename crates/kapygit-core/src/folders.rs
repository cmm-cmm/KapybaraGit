//! Folder suggestions for path fields (Add repository, Scan folder): the subfolders of the
//! folder being typed, narrowed by the part after the last separator, with Git repositories
//! marked. Reads the file system only; nothing here runs Git.

use std::path::{Path, PathBuf};

/// At most this many folders are listed, so a huge folder stays responsive.
pub const LIMIT: usize = 400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// The name shown in the list (`..` for the parent).
    pub name: String,
    /// The field value that opens this folder: its path followed by a separator.
    pub value: String,
    /// The folder holds a `.git` entry (a work tree or a linked worktree).
    pub repository: bool,
    /// The `..` row.
    pub up: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The folder whose children are listed.
    pub folder: String,
    /// `..` first when the folder has a parent, then the matching subfolders.
    pub folders: Vec<Folder>,
    /// More folders matched than [`LIMIT`].
    pub truncated: bool,
    /// The folder could not be read (missing, no permission).
    pub unreadable: bool,
}

fn is_separator(ch: char) -> bool {
    ch == '/' || (cfg!(windows) && ch == '\\')
}

/// Lists the folders `value` points into. `value` up to its last separator names the folder
/// (relative to `cwd`; `~` is the home folder); the rest narrows names by prefix, ignoring case.
/// An empty `value` lists `cwd`. Hidden folders show only when the filter starts with a dot.
pub fn list(value: &str, cwd: &Path, home: Option<&Path>) -> Listing {
    let value = value.trim_start();
    // `D:` alone means the root of that drive.
    let drive = cfg!(windows) && value.len() == 2 && value.ends_with(':') && value.as_bytes()[0].is_ascii_alphabetic();
    let (head, filter) = match value.rfind(is_separator) {
        _ if drive => (format!("{value}\\"), ""),
        Some(index) => (value[..=index].to_string(), &value[index + 1..]),
        None => (String::new(), value),
    };
    let separator = head.chars().rev().find(|ch| is_separator(*ch)).unwrap_or(std::path::MAIN_SEPARATOR);
    let folder: PathBuf = match head.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(is_separator) => match home {
            Some(home) => home.join(rest.trim_start_matches(is_separator)),
            None => cwd.join(&head),
        },
        _ if head.is_empty() => cwd.to_path_buf(),
        _ => cwd.join(&head),
    };
    // Values keep what was typed; a bare filter continues from the absolute `cwd`.
    let base = if head.is_empty() {
        let mut text = cwd.to_string_lossy().into_owned();
        if !text.ends_with(is_separator) {
            text.push(separator);
        }
        text
    } else {
        head.clone()
    };
    let mut listing = Listing { folder: base.clone(), ..Listing::default() };
    let trimmed = PathBuf::from(folder.to_string_lossy().trim_end_matches(is_separator).to_string());
    if let Some(parent) = trimmed.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        let mut text = parent.to_string_lossy().into_owned();
        if !text.ends_with(is_separator) {
            text.push(separator);
        }
        listing.folders.push(Folder { name: "..".into(), value: text, repository: false, up: true });
    }
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(_) => {
            listing.unreadable = true;
            return listing;
        }
    };
    let wanted = filter.to_lowercase();
    let show_hidden = filter.starts_with('.');
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .filter(|entry| show_hidden || !hidden(entry))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.to_lowercase().starts_with(&wanted))
        .collect();
    names.sort_by(|a, b| crate::text::natural_cmp(&a.to_lowercase(), &b.to_lowercase()));
    listing.truncated = names.len() > LIMIT;
    names.truncate(LIMIT);
    listing.folders.extend(names.into_iter().map(|name| {
        let repository = folder.join(&name).join(".git").exists();
        Folder { value: format!("{base}{name}{separator}"), name, repository, up: false }
    }));
    listing
}

/// Dot folders everywhere, and folders Windows marks hidden (`$Recycle.Bin`, `AppData`…).
fn hidden(entry: &std::fs::DirEntry) -> bool {
    entry.file_name().to_string_lossy().starts_with('.') || hidden_attribute(entry)
}

#[cfg(windows)]
fn hidden_attribute(entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    entry.metadata().is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
}

#[cfg(not(windows))]
fn hidden_attribute(_entry: &std::fs::DirEntry) -> bool {
    false
}

/// The longest start all `names` share, ignoring case (spelled as in the first), for Tab completion.
pub fn common_prefix(names: &[&str]) -> String {
    let Some(first) = names.first() else { return String::new() };
    let mut end = first.len();
    for name in &names[1..] {
        end = first
            .char_indices()
            .zip(name.chars())
            .take_while(|((_, a), b)| a.to_lowercase().eq(b.to_lowercase()))
            .last()
            .map(|((index, ch), _)| index + ch.len_utf8())
            .unwrap_or(0)
            .min(end);
    }
    first[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("kapygit-folders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["alpha", "Beta", "app10", "app9", ".hidden", "repo/.git"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join("file.txt"), "x").unwrap();
        Temp(dir)
    }

    fn names(listing: &Listing) -> Vec<&str> {
        listing.folders.iter().map(|folder| folder.name.as_str()).collect()
    }

    #[test]
    fn a_folder_lists_its_subfolders_in_natural_order_and_marks_repositories() {
        let dir = fixture("list");
        let sep = std::path::MAIN_SEPARATOR;
        let typed = format!("{}{sep}", dir.0.display());
        let listing = list(&typed, Path::new("."), None);
        assert!(!listing.unreadable);
        assert_eq!(names(&listing), vec!["..", "alpha", "app9", "app10", "Beta", "repo"]);
        let repo = listing.folders.iter().find(|folder| folder.name == "repo").unwrap();
        assert!(repo.repository && repo.value == format!("{typed}repo{sep}"));
        assert!(!listing.folders.iter().any(|folder| folder.name == "alpha" && folder.repository));
        // `..` goes to the parent folder.
        assert_eq!(listing.folders[0].value, format!("{}{sep}", dir.0.parent().unwrap().display()));
    }

    #[test]
    fn the_text_after_the_last_separator_narrows_names_and_reveals_hidden_folders() {
        let dir = fixture("filter");
        let sep = std::path::MAIN_SEPARATOR;
        let base = format!("{}{sep}", dir.0.display());
        assert_eq!(names(&list(&format!("{base}AP"), Path::new("."), None)), vec!["..", "app9", "app10"]);
        assert_eq!(names(&list(&format!("{base}."), Path::new("."), None)), vec!["..", ".hidden"]);
        // A bare name continues from the working folder, written out in full.
        let relative = list("be", &dir.0, None);
        assert_eq!(names(&relative), vec!["..", "Beta"]);
        assert_eq!(relative.folders[1].value, format!("{base}Beta{sep}"));
        // `~/` is the home folder.
        assert_eq!(names(&list("~/rep", Path::new("."), Some(&dir.0))), vec!["..", "repo"]);
    }

    #[test]
    fn a_missing_folder_is_reported_unreadable() {
        let dir = fixture("missing");
        let listing = list(&format!("{}{}nope{}", dir.0.display(), std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR), Path::new("."), None);
        assert!(listing.unreadable);
        assert_eq!(names(&listing), vec![".."]);
    }

    #[test]
    fn completion_keeps_the_start_all_names_share() {
        assert_eq!(common_prefix(&["app9", "App10"]), "app");
        assert_eq!(common_prefix(&["alpha"]), "alpha");
        assert_eq!(common_prefix(&["alpha", "beta"]), "");
        assert_eq!(common_prefix(&[]), "");
    }
}
