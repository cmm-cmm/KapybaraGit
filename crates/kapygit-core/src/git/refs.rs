//! Creating, renaming and deleting local branches and tags, ported from `src/git-branches.ts`
//! and `src/git-tags.ts`. Every write checks that the ref still points where the preview said.

use super::runner::{exit_code, git};
use super::status::is_protected_branch;
use crate::error::{Error, Result};
use crate::t;
use std::path::Path;

/// 40 (SHA-1) to 64 (SHA-256) lowercase hex digits.
pub fn is_sha(value: &str) -> bool {
    (40..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchSelection {
    pub name: String,
    pub sha: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagSelection {
    pub name: String,
    pub object_sha: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRemote {
    pub name: String,
    pub urls: Vec<String>,
}

fn validate_branch_name(root: &Path, name: &str, protected: &[String]) -> Result<String> {
    if name.is_empty() || name != name.trim() || name.starts_with('-') || name.starts_with("refs/") {
        return Err(Error::refused(t!("Tên branch không hợp lệ. Ví dụ: feature/login.")));
    }
    if is_protected_branch(name, protected) {
        return Err(Error::refused(t!("{0} là nhánh được bảo vệ (read only); không được tạo hoặc xóa trong Branch.", name)));
    }
    // --branch also rejects HEAD; reject @{-n} expansion so the preview stays exact.
    if git(root, &["check-ref-format", "--branch", name])? != name {
        return Err(Error::refused(t!("Nhập tên branch cụ thể, không dùng cú pháp chuyển nhánh trước đó.")));
    }
    Ok(format!("refs/heads/{name}"))
}

/// `(objectname, symref)` of exactly `reference`, if it exists.
fn read_ref(root: &Path, reference: &str) -> Result<Option<(String, String)>> {
    let output = git(root, &["for-each-ref", "--format=%(refname)%09%(objectname)%09%(symref)", reference])?;
    Ok(output
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .find(|fields| fields[0] == reference)
        .map(|fields| (fields.get(1).copied().unwrap_or("").to_string(), fields.get(2).copied().unwrap_or("").to_string())))
}

pub fn create_branch(root: &Path, name: &str, sha: &str, protected: &[String]) -> Result<()> {
    validate_branch_name(root, name, protected)?;
    if !is_sha(sha) {
        return Err(Error::refused(t!("SHA commit không hợp lệ.")));
    }
    if git(root, &["cat-file", "-t", sha])? != "commit" {
        return Err(Error::refused(t!("Chỉ tạo branch từ commit.")));
    }
    git(root, &["branch", "--no-track", "--", name, sha]).map(|_| ())
}

pub fn delete_branch(root: &Path, branch: &BranchSelection, protected: &[String]) -> Result<()> {
    let reference = validate_branch_name(root, &branch.name, protected)?;
    if !is_sha(&branch.sha) {
        return Err(Error::refused(t!("SHA branch không hợp lệ. Tải lại Branch.")));
    }
    match read_ref(root, &reference)? {
        Some((sha, symref)) if sha == branch.sha && symref.is_empty() => {}
        _ => return Err(Error::refused(t!("Branch đã thay đổi hoặc bị xóa. Nhấn r để tải lại Branch trước khi thử lại."))),
    }
    // Native deletion keeps Git's merged-history and worktree checks and removes the reflog and
    // config. Never -D or --force.
    match git(root, &["branch", "--delete", "--", &branch.name]) {
        Err(error) if error.git_output().contains("not fully merged") => Err(Error::refused(t!(
            "{0} chưa được merge đầy đủ vào upstream hoặc HEAD. Merge trước khi xóa; ứng dụng không xóa cưỡng bức.\n{1}",
            branch.name,
            error.git_output().trim()
        ))),
        other => other.map(|_| ()),
    }
}

pub fn rename_branch(root: &Path, branch: &BranchSelection, name: &str, protected: &[String]) -> Result<()> {
    validate_branch_name(root, &branch.name, protected)?;
    validate_branch_name(root, name, protected)?;
    if !is_sha(&branch.sha) || git(root, &["rev-parse", "--verify", &format!("refs/heads/{}", branch.name)])? != branch.sha {
        return Err(Error::refused(t!("Branch đã thay đổi. Tải lại trước khi đổi tên.")));
    }
    git(root, &["branch", "--move", "--", &branch.name, name]).map(|_| ())
}

pub fn validate_tag_name(root: &Path, name: &str) -> Result<String> {
    if name.is_empty() || name.starts_with('-') || name != name.trim() {
        return Err(Error::refused(t!("Tên tag không hợp lệ. Ví dụ: v1.2.0 hoặc release/v1.2.0.")));
    }
    let reference = format!("refs/tags/{name}");
    git(root, &["check-ref-format", &reference])?;
    Ok(reference)
}

fn verify_tag(root: &Path, tag: &TagSelection) -> Result<String> {
    let reference = validate_tag_name(root, &tag.name)?;
    if !is_sha(&tag.object_sha) {
        return Err(Error::refused(t!("Đối tượng tag không hợp lệ. Tải lại Branch.")));
    }
    match read_ref(root, &reference)? {
        Some((sha, symref)) if sha == tag.object_sha && symref.is_empty() => Ok(reference),
        _ => Err(Error::refused(t!("Tag đã thay đổi hoặc bị xóa. Nhấn r để tải lại Branch trước khi thử lại."))),
    }
}

pub fn create_tag(root: &Path, name: &str, sha: &str, message: &str) -> Result<()> {
    validate_tag_name(root, name)?;
    if !is_sha(sha) {
        return Err(Error::refused(t!("SHA commit không hợp lệ.")));
    }
    if git(root, &["cat-file", "-t", sha])? != "commit" {
        return Err(Error::refused(t!("Chỉ tạo tag cho commit.")));
    }
    // Signing is disabled explicitly so a lightweight tag never opens a signing prompt.
    let message = message.trim();
    let mut args = vec!["tag", "--no-sign"];
    if !message.is_empty() {
        args.extend(["--annotate", "--message", message]);
    }
    args.extend(["--", name, sha]);
    git(root, &args).map(|_| ())
}

pub fn delete_tag(root: &Path, tag: &TagSelection) -> Result<()> {
    let reference = verify_tag(root, tag)?;
    // Compare-and-delete: a tag changed after the confirmation is not removed.
    git(root, &["update-ref", "--no-deref", "-d", &reference, &tag.object_sha]).map(|_| ())
}

pub fn remote_names(root: &Path) -> Result<Vec<String>> {
    Ok(git(root, &["remote"])?.lines().filter(|line| !line.is_empty()).map(str::to_string).collect())
}

pub fn read_tag_remotes(root: &Path) -> Result<Vec<TagRemote>> {
    remote_names(root)?
        .into_iter()
        .map(|name| {
            let urls = git(root, &["remote", "get-url", "--push", "--all", &name])?.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
            Ok(TagRemote { name, urls })
        })
        .collect()
}

pub fn push_tag(root: &Path, tag: &TagSelection, remote: &str) -> Result<()> {
    let reference = verify_tag(root, tag)?;
    if !remote_names(root)?.iter().any(|name| name == remote) {
        return Err(Error::refused(t!("Remote không tồn tại. Tải lại danh sách remote.")));
    }
    // Overrides mirror/followTags settings and pushes the confirmed object, never a branch ref.
    let mirror = format!("remote.{remote}.mirror=false");
    let spec = format!("{}:{reference}", tag.object_sha);
    let pushed =
        git(root, &["-c", &mirror, "push", "--no-mirror", "--no-follow-tags", "--no-force", "--recurse-submodules=no", "--", remote, &spec]).map(|_| ());
    forget_remote_tags(root);
    pushed
}

/// The tags of one remote, as `ls-remote` reports them: name → object.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct RemoteTags {
    pub remote: String,
    pub tags: std::collections::BTreeMap<String, String>,
    /// Why the remote could not be read (offline, no access…); `tags` is empty then.
    pub error: Option<String>,
}

/// `git ls-remote --tags --refs <remote>`: name → object (network).
pub fn remote_tags(root: &Path, remote: &str) -> Result<std::collections::BTreeMap<String, String>> {
    let output = super::runner::git_limited(root, &["ls-remote", "--tags", "--refs", "--", remote], 60_000, 8_000_000, super::runner::Overflow::Error)?;
    Ok(output
        .lines()
        .filter_map(|line| {
            let (sha, reference) = line.split_once('\t')?;
            Some((reference.strip_prefix("refs/tags/")?.to_string(), sha.to_string()))
        })
        .collect())
}

/// How long a remote's tag list is reused by [`tag_remote_status_recent`]: opening the Tag page
/// again within this time does not ask the network again.
pub const REMOTE_TAGS_AGE: std::time::Duration = std::time::Duration::from_secs(60);

type RemoteTagCache = std::collections::HashMap<(std::path::PathBuf, String), (std::time::Instant, std::collections::BTreeMap<String, String>)>;
static REMOTE_TAGS: std::sync::Mutex<Option<RemoteTagCache>> = std::sync::Mutex::new(None);

fn with_remote_tags<T>(f: impl FnOnce(&mut RemoteTagCache) -> T) -> T {
    let mut guard = REMOTE_TAGS.lock().unwrap_or_else(|poison| poison.into_inner());
    f(guard.get_or_insert_with(Default::default))
}

/// Forgets the remote tag lists of `root` (after this program pushed or deleted a tag).
pub fn forget_remote_tags(root: &Path) {
    with_remote_tags(|cache| cache.retain(|(path, _), _| path != root));
}

/// Every remote's tags; a remote that cannot be read keeps its error instead of failing the rest.
/// Always asks the network; the answers are kept for [`tag_remote_status_recent`].
pub fn tag_remote_status(root: &Path) -> Result<Vec<RemoteTags>> {
    remote_tag_status(root, None)
}

/// Like [`tag_remote_status`], reusing a remote's list read less than [`REMOTE_TAGS_AGE`] ago.
pub fn tag_remote_status_recent(root: &Path) -> Result<Vec<RemoteTags>> {
    remote_tag_status(root, Some(REMOTE_TAGS_AGE))
}

fn remote_tag_status(root: &Path, reuse: Option<std::time::Duration>) -> Result<Vec<RemoteTags>> {
    // The remote list is reused while the configuration is unchanged; a fresh read asks Git.
    let remotes = if reuse.is_some() { super::status::remote_names(root)? } else { remote_names(root)? };
    // One `ls-remote` per remote, side by side: each one waits on the network.
    let answers: Vec<Result<std::collections::BTreeMap<String, String>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = remotes
            .iter()
            .map(|remote| {
                super::runner::spawn(scope, move || {
                    let key = (root.to_path_buf(), remote.clone());
                    if let Some(max) = reuse {
                        let kept = with_remote_tags(|cache| cache.get(&key).filter(|(at, _)| at.elapsed() < max).map(|(_, tags)| tags.clone()));
                        if let Some(tags) = kept {
                            return Ok(tags);
                        }
                    }
                    let tags = remote_tags(root, remote)?;
                    with_remote_tags(|cache| cache.insert(key, (std::time::Instant::now(), tags.clone())));
                    Ok(tags)
                })
            })
            .collect();
        handles.into_iter().map(super::runner::joined).collect()
    });
    Ok(remotes
        .into_iter()
        .zip(answers)
        .map(|(remote, answer)| match answer {
            Ok(tags) => RemoteTags { remote, tags, error: None },
            Err(error) => RemoteTags { remote, tags: Default::default(), error: Some(error.to_string()) },
        })
        .collect())
}

/// Deletes `tag` on `remote`, only while the remote tag is still the confirmed local object:
/// `--force-with-lease` refuses a tag someone moved meanwhile. Never touches branches.
pub fn delete_remote_tag(root: &Path, tag: &TagSelection, remote: &str) -> Result<()> {
    let reference = verify_tag(root, tag)?;
    if !remote_names(root)?.iter().any(|name| name == remote) {
        return Err(Error::refused(t!("Remote không tồn tại. Tải lại danh sách remote.")));
    }
    match remote_tags(root, remote)?.get(&tag.name) {
        None => return Err(Error::refused(t!("Remote {0} không có tag {1}.", remote, tag.name))),
        Some(sha) if *sha != tag.object_sha => return Err(Error::refused(t!("Tag {0} trên {1} khác bản local; không xóa.", tag.name, remote))),
        Some(_) => {}
    }
    let mirror = format!("remote.{remote}.mirror=false");
    let lease = format!("--force-with-lease={reference}:{}", tag.object_sha);
    let deleted =
        git(root, &["-c", &mirror, "push", "--no-mirror", "--no-follow-tags", &lease, "--recurse-submodules=no", "--", remote, &format!(":{reference}")])
            .map(|_| ());
    forget_remote_tags(root);
    deleted
}

/// Reads `git config --get key`; an unset key is empty (exit code 1).
pub fn config_value(root: &Path, key: &str) -> Result<String> {
    match git(root, &["config", "--get", key]) {
        Err(error) if exit_code(&error) == Some(1) => Ok(String::new()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognizes_sha1_and_sha256_object_names() {
        assert!(is_sha(&"a".repeat(40)) && is_sha(&"0".repeat(64)));
        assert!(!is_sha(&"a".repeat(39)) && !is_sha(&"A".repeat(40)) && !is_sha(&"g".repeat(40)));
    }
}
