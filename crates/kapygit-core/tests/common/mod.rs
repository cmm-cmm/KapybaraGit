//! Fixtures for Git integration tests: temporary repositories with a local bare remote, and a
//! private global Git configuration so tests never read or change the user's.
#![allow(dead_code)]

use kapygit_core::git::git;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};

static ISOLATE: Once = Once::new();
static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Points GIT_CONFIG_GLOBAL at an empty file and disables the system configuration.
pub fn isolate() {
    ISOLATE.call_once(|| {
        let file = std::env::temp_dir().join(format!("kapygit-test-gitconfig-{}", std::process::id()));
        std::fs::write(&file, "[commit]\n\tgpgsign = false\n[core]\n\tautocrlf = false\n").expect("write gitconfig");
        // SAFETY: called once, before this test process starts any Git command.
        unsafe {
            std::env::set_var("GIT_CONFIG_GLOBAL", &file);
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        }
    });
}

/// A directory removed when dropped.
pub struct TempDir(pub PathBuf);
impl TempDir {
    pub fn new(prefix: &str) -> TempDir {
        isolate();
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        TempDir(kapygit_core::git::paths::real_path(&path).expect("real path"))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn run(dir: &Path, args: &[&str]) -> String {
    git(dir, args).unwrap_or_else(|error| panic!("git {}: {error}", args.join(" ")))
}

pub fn identity(dir: &Path) {
    for (key, value) in [("user.name", "Test"), ("user.email", "test@example.test"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        run(dir, &["config", key, value]);
    }
}

/// Writes `file` and commits it; returns the new HEAD.
pub fn commit(dir: &Path, file: &str, contents: &str) -> String {
    std::fs::write(dir.join(file), contents).expect("write file");
    run(dir, &["add", "--", file]);
    run(dir, &["commit", "-m", &format!("update {file}")]);
    run(dir, &["rev-parse", "HEAD"])
}

pub struct Fixture {
    pub dir: TempDir,
    pub remote: PathBuf,
    pub seed: PathBuf,
    pub local: PathBuf,
}

/// A bare remote on `dev`, a seed clone that pushes to it, and the local clone under test.
pub fn fixture() -> Fixture {
    let dir = TempDir::new("kapygit-core");
    let root = dir.path().to_path_buf();
    let (remote, seed, local) = (root.join("remote.git"), root.join("seed"), root.join("local"));
    run(&root, &["init", "--bare", "--initial-branch=dev", remote.to_str().unwrap()]);
    run(&root, &["init", "--initial-branch=dev", seed.to_str().unwrap()]);
    identity(&seed);
    commit(&seed, "base.txt", "base\n");
    run(&seed, &["remote", "add", "origin", remote.to_str().unwrap()]);
    run(&seed, &["push", "-u", "origin", "dev"]);
    run(&root, &["clone", "-c", "core.autocrlf=false", remote.to_str().unwrap(), local.to_str().unwrap()]);
    identity(&local);
    Fixture { dir, remote, seed, local }
}

/// Sets the modification time of a file or directory. Windows needs write-attribute access, and
/// opens a directory only with backup semantics.
pub fn set_modified(path: &Path, time: std::time::SystemTime) -> std::io::Result<()> {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        std::fs::File::options().access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path)?
    };
    #[cfg(not(windows))]
    let file = std::fs::File::open(path)?;
    file.set_modified(time)
}
