//! What a commit is about to take in, and a message suggested from it.
//!
//! The commit prompt shows this while the message is typed: the files and line counts that will be
//! committed (the staged ones, or every change when nothing is staged), and a suggested subject
//! that ↑ recalls before the recent ones.

use super::inspect::{WorkingGroup, working_items};
use super::operations::{commit_prefix, recent_subjects};
use super::runner::git;
use crate::error::Result;
use std::path::Path;

/// One file of the coming commit.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitFile {
    pub path: String,
    /// `M`, `A`, `D`, `R`, `?` (new, not tracked yet), …
    pub code: char,
    /// Line counts; `None` for a binary file or a new file not read yet.
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitContext {
    pub branch: String,
    /// The start the branch name gives (`ABC-12: `, `fix: `), possibly empty.
    pub prefix: String,
    /// A whole subject suggested from the branch and the files.
    pub suggestion: String,
    /// Something is staged: the commit takes the index only. Otherwise it stages every change.
    pub staged: bool,
    /// The files the commit takes, in `git status` order.
    pub files: Vec<CommitFile>,
    pub added: u64,
    pub removed: u64,
    /// Changes left out of a staged commit (unstaged or untracked).
    pub left_out: usize,
    pub conflicts: usize,
    /// Recent subjects of HEAD, newest first.
    pub recent: Vec<String>,
}

/// Reads the work tree, the branch and the recent subjects at once.
pub fn commit_context(root: &Path) -> Result<CommitContext> {
    let (items, branch, recent) = std::thread::scope(|scope| {
        let branch = super::runner::spawn(scope, || git(root, &["branch", "--show-current"]).unwrap_or_default());
        let recent = super::runner::spawn(scope, || recent_subjects(root));
        (working_items(root, None), branch.join().unwrap_or_default(), recent.join().unwrap_or_default())
    });
    let items = items?;
    let changes: Vec<(String, super::inspect::WorkingChange)> =
        items.into_iter().filter_map(|item| item.change.map(|change| (item.path.unwrap_or(item.id), change))).collect();
    let conflicts = changes.iter().filter(|(_, change)| change.group() == WorkingGroup::Conflict).count();
    let staged = changes.iter().any(|(_, change)| matches!(change.group(), WorkingGroup::Staged | WorkingGroup::Partial));
    let mut files = Vec::new();
    let mut left_out = 0;
    for (path, change) in &changes {
        let group = change.group();
        let taken = !staged || matches!(group, WorkingGroup::Staged | WorkingGroup::Partial);
        if !taken {
            left_out += 1;
            continue;
        }
        // A staged commit counts the index side; one that stages everything counts both.
        let lines = if staged {
            change.staged_lines
        } else {
            match (&change.staged_lines, &change.unstaged_lines) {
                (Some(a), Some(b)) => Some(super::inspect::LineCount { added: a.added + b.added, removed: a.removed + b.removed }),
                (a, b) => a.or(*b),
            }
        };
        let code = if staged || change.index != ' ' && change.index != '?' { change.index } else { change.worktree };
        if staged && group == WorkingGroup::Partial {
            left_out += 1;
        }
        files.push(CommitFile { path: path.clone(), code, added: lines.as_ref().map(|l| l.added), removed: lines.as_ref().map(|l| l.removed) });
    }
    let added = files.iter().filter_map(|file| file.added).map(u64::from).sum();
    let removed = files.iter().filter_map(|file| file.removed).map(u64::from).sum();
    let prefix = commit_prefix(&branch);
    let suggestion = suggest_message(&branch, &files);
    Ok(CommitContext { branch, prefix, suggestion, staged, files, added, removed, left_out, conflicts, recent })
}

/// A subject from what changed: the branch's prefix (or a conventional type the files imply), a
/// verb from the kind of change, and what it touched (`docs: update README.md`,
/// `feat: add login (3 files)`). Empty without files.
pub fn suggest_message(branch: &str, files: &[CommitFile]) -> String {
    if files.is_empty() {
        return String::new();
    }
    let prefix = commit_prefix(branch);
    let prefix = if prefix.is_empty() { implied_type(files).map(|kind| format!("{kind}: ")).unwrap_or_default() } else { prefix };
    let all = |codes: &[char]| files.iter().all(|file| codes.contains(&file.code));
    let verb = if all(&['A', '?']) {
        "add"
    } else if all(&['D']) {
        "remove"
    } else if all(&['R']) {
        "rename"
    } else {
        "update"
    };
    let subject = match files {
        [one] => file_name(&one.path).to_string(),
        _ => match common_folder(files) {
            Some(folder) => format!("{folder} ({} files)", files.len()),
            None => {
                let names: Vec<&str> = files.iter().take(2).map(|file| file_name(&file.path)).collect();
                if files.len() > 2 { format!("{} and {} more", names.join(", "), files.len() - 2) } else { names.join(" and ") }
            }
        },
    };
    format!("{prefix}{verb} {subject}")
}

/// `docs`, `test`, `ci` or `build` when every file is of that kind.
fn implied_type(files: &[CommitFile]) -> Option<&'static str> {
    let every = |check: fn(&str) -> bool| files.iter().all(|file| check(&file.path.to_lowercase()));
    if every(|path| path.ends_with(".md") || path.ends_with(".rst") || path.ends_with(".adoc") || path.starts_with("docs/") || path.contains("/docs/")) {
        Some("docs")
    } else if every(|path| {
        path.starts_with("tests/")
            || path.contains("/tests/")
            || path.contains("/test/")
            || path.contains("_test.")
            || path.contains(".test.")
            || path.contains(".spec.")
            || file_name(path).starts_with("test_")
    }) {
        Some("test")
    } else if every(|path| path.starts_with(".github/") || path.starts_with(".gitlab-ci") || path.starts_with(".circleci/") || path == "azure-pipelines.yml") {
        Some("ci")
    } else if every(|path| {
        matches!(
            file_name(path),
            "cargo.toml"
                | "cargo.lock"
                | "package.json"
                | "package-lock.json"
                | "yarn.lock"
                | "pnpm-lock.yaml"
                | "go.mod"
                | "go.sum"
                | "pyproject.toml"
                | "requirements.txt"
        ) || path.starts_with("Dockerfile")
    }) {
        Some("build")
    } else {
        None
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The deepest folder every file is in (its last part: `src/app/x.rs` and `src/app/y.rs` →
/// `app`); `None` at the repository root.
fn common_folder(files: &[CommitFile]) -> Option<String> {
    let folders: Vec<Vec<&str>> = files.iter().map(|file| file.path.split('/').collect::<Vec<_>>()).map(|parts| parts[..parts.len() - 1].to_vec()).collect();
    let first = folders.first()?;
    let depth = (0..first.len()).take_while(|&index| folders.iter().all(|parts| parts.get(index) == first.get(index))).count();
    (depth > 0).then(|| first[depth - 1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, code: char) -> CommitFile {
        CommitFile { path: path.into(), code, added: Some(1), removed: Some(0) }
    }

    #[test]
    fn status_paths_keep_the_first_entry_and_take_the_new_name_of_a_rename() {
        use super::super::inspect::parse_status_paths;
        let output = " M a.txt\0R  new.rs\0old.rs\0?? dir/x.md\0";
        assert_eq!(parse_status_paths(output), vec!["a.txt", "new.rs", "dir/x.md"]);
        assert!(parse_status_paths("").is_empty());
    }

    #[test]
    fn the_suggestion_names_the_change_and_its_place() {
        assert_eq!(suggest_message("dev", &[]), "");
        assert_eq!(suggest_message("dev", &[file("README.md", 'M')]), "docs: update README.md");
        assert_eq!(suggest_message("feature/ABC-12-login", &[file("src/login.rs", 'A')]), "ABC-12: add login.rs");
        assert_eq!(suggest_message("fix/timeout", &[file("src/net/a.rs", 'M'), file("src/net/b.rs", 'M')]), "fix: update net (2 files)");
        assert_eq!(suggest_message("dev", &[file("a.rs", 'D'), file("b.rs", 'D'), file("c.rs", 'D')]), "remove a.rs, b.rs and 1 more");
        assert_eq!(suggest_message("dev", &[file("tests/x.rs", '?'), file("tests/y.rs", 'A')]), "test: add tests (2 files)");
        assert_eq!(suggest_message("dev", &[file("Cargo.toml", 'M'), file("Cargo.lock", 'M')]), "build: update Cargo.toml and Cargo.lock");
        assert_eq!(suggest_message("dev", &[file(".github/workflows/ci.yml", 'M')]), "ci: update ci.yml");
    }
}
