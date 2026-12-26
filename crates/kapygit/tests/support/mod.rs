//! A made-up release 99.0.1 on disk, and copies of kapygit installed in the ways that update
//! themselves. The binary reads it through `KAPYGIT_TEST_UPDATE_SOURCE` in test-driver mode.
#![allow(dead_code)] // Each test file uses its own part.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const NEW: &str = "99.0.1";
pub const EXE: &str = if cfg!(windows) { "kapygit.exe" } else { "kapygit" };

const TARGET: &str = if cfg!(windows) {
    "x86_64-pc-windows-msvc"
} else if cfg!(target_arch = "aarch64") {
    "aarch64-unknown-linux-gnu"
} else {
    "x86_64-unknown-linux-gnu"
};

pub struct Release {
    pub dir: PathBuf,
    /// The value of `KAPYGIT_TEST_UPDATE_SOURCE`.
    pub source: PathBuf,
    /// A program that says it is version 99.0.1.
    pub fresh: PathBuf,
    pub config: PathBuf,
}

impl Drop for Release {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn succeed(command: &mut Command) {
    let output = command.output().unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(output.status.success(), "{command:?}: {}", String::from_utf8_lossy(&output.stderr));
}

/// Copies a program that a test starts right after. On Unix `cp` does it: while this process had
/// the copy open for writing, a program started by another test's thread could inherit the file,
/// and Linux refuses to start a file that is open for writing ("Text file busy").
pub fn place(program: &Path, to: &Path) {
    if cfg!(windows) {
        std::fs::copy(program, to).unwrap();
    } else {
        succeed(Command::new("cp").arg(program).arg(to));
    }
}

impl Release {
    pub fn new(name: &str) -> Release {
        let dir = std::env::temp_dir().join(format!("kapygit-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let source = dir.join("source");
        let repo = source.join("repo.git");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| {
            succeed(
                Command::new("git")
                    .args(args)
                    .current_dir(&repo)
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .envs(["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"].map(|key| (key, "release@example.test"))),
            )
        };
        git(&["init", "-q", "--initial-branch=main"]);
        git(&["-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "release"]);
        // The highest number wins, not the last tag; a pre-release is never offered.
        for tag in [&format!("v{NEW}"), "v2.0.0", "v100.0.0-rc.1", "nightly"] {
            git(&["-c", "tag.gpgsign=false", "tag", tag]);
        }

        let program = dir.join("fresh.rs");
        std::fs::write(&program, format!("fn main() {{ println!(\"{NEW}\"); }}")).unwrap();
        let fresh = dir.join("fresh").join(EXE);
        std::fs::create_dir_all(fresh.parent().unwrap()).unwrap();
        succeed(Command::new("rustc").arg(&program).arg("-o").arg(&fresh).current_dir(&dir));

        let release = Release { config: dir.join("config.json"), source, fresh, dir };
        release.publish();
        std::fs::write(&release.config, r#"{"version":1,"target":"dev","repos":[]}"#).unwrap();
        release
    }

    fn downloads(&self) -> PathBuf {
        self.source.join("downloads").join(format!("v{NEW}"))
    }

    /// The archive as the release workflow packs it, and its checksum.
    fn publish(&self) {
        let folder = format!("kapygit-{NEW}-{TARGET}");
        let staging = self.dir.join("staging");
        std::fs::create_dir_all(staging.join(&folder)).unwrap();
        place(&self.fresh, &staging.join(&folder).join(EXE));
        std::fs::create_dir_all(self.downloads()).unwrap();
        let file = format!("{folder}.{}", if cfg!(windows) { "zip" } else { "tar.gz" });
        let archive = self.downloads().join(&file);
        if cfg!(windows) {
            let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("tar.exe");
            succeed(Command::new(tar).args(["-a", "-cf"]).arg(&archive).arg(&folder).current_dir(&staging));
        } else {
            succeed(Command::new("tar").arg("-czf").arg(&archive).arg(&folder).current_dir(&staging));
        }
        let digest: String = Sha256::digest(std::fs::read(&archive).unwrap()).iter().map(|byte| format!("{byte:02x}")).collect();
        std::fs::write(self.downloads().join("SHA256SUMS.txt"), format!("{digest}  {file}\n")).unwrap();
    }

    /// Replaces the published checksum with one that no file has.
    pub fn break_checksum(&self) {
        let sums = self.downloads().join("SHA256SUMS.txt");
        let text = std::fs::read_to_string(&sums).unwrap();
        std::fs::write(&sums, format!("{}{}", "0".repeat(64), &text[64..])).unwrap();
    }

    /// kapygit as someone unpacks it from a release.
    pub fn download_install(&self) -> PathBuf {
        let folder = self.dir.join("my tools");
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join(EXE);
        place(Path::new(env!("CARGO_BIN_EXE_kapygit")), &exe);
        exe
    }

    /// kapygit as `npm install --global` lays it out, next to a stand-in for npm that copies the
    /// new program over the old one. Returns the executable and the folder to put on PATH.
    pub fn npm_install(&self) -> (PathBuf, PathBuf) {
        let prefix = self.dir.join("npm prefix");
        let modules = if cfg!(windows) { prefix.join("node_modules") } else { prefix.join("lib").join("node_modules") };
        let package = modules.join("kapygit").join("node_modules").join("@cmm_cmm").join("kapygit-test");
        let exe = package.join("bin").join(EXE);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        place(Path::new(env!("CARGO_BIN_EXE_kapygit")), &exe);
        let command = if cfg!(windows) { prefix.join("kapygit.cmd") } else { prefix.join("bin").join("kapygit") };
        std::fs::create_dir_all(command.parent().unwrap()).unwrap();
        std::fs::write(&command, "launcher").unwrap();

        let tools = self.dir.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        let log = self.dir.join("npm.log");
        let (fresh, package, exe_text, log) = (self.fresh.display(), package.display(), exe.display(), log.display());
        // Like npm, it moves the package folder first: Windows refuses that while a program in
        // the folder runs.
        if cfg!(windows) {
            let script = format!(
                "@echo off\r\necho %* > \"{log}\"\r\nif exist \"{log}.fail\" (\r\n  echo npm error code ETARGET 1>&2\r\n  exit /b 1\r\n)\r\nmove \"{package}\" \"{package}-old\" >nul || exit /b 3\r\nmove \"{package}-old\" \"{package}\" >nul || exit /b 4\r\ncopy /y \"{fresh}\" \"{exe_text}\" >nul || exit /b 5\r\n"
            );
            std::fs::write(tools.join("npm.cmd"), script).unwrap();
        } else {
            let script = format!(
                "#!/bin/sh\necho \"$@\" > \"{log}\"\nif [ -e \"{log}.fail\" ]; then echo 'npm error code ETARGET' >&2; exit 1; fi\nmv \"{package}\" \"{package}-old\" && mv \"{package}-old\" \"{package}\" && rm \"{exe_text}\" && cp \"{fresh}\" \"{exe_text}\"\n"
            );
            std::fs::write(tools.join("npm"), script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(tools.join("npm"), std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        (exe, tools)
    }

    /// Everything a run of an installed copy needs in its environment.
    pub fn prepare(&self, command: &mut Command) {
        command
            .env("KAPYGIT_TEST_DRIVER", "1")
            .env("KAPYGIT_TEST_UPDATE_SOURCE", &self.source)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Git refuses a repository whose folder belongs to someone else (some CI runners).
            .envs([("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "safe.directory"), ("GIT_CONFIG_VALUE_0", "*")])
            .current_dir(&self.dir);
    }
}

pub fn version_of(exe: &Path) -> String {
    let output = Command::new(exe).arg("--version").output().unwrap_or_else(|error| panic!("{}: {error}", exe.display()));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// What an update left next to the program.
pub fn leftovers(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".kapygit"))
        .collect()
}
