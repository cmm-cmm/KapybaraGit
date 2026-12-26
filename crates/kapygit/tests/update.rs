//! Checking for and installing a newer version, through the real binary, against a release on
//! disk (see `support`). CI runs this on Linux and Windows: replacing a running program is where
//! the two differ.

mod support;

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};
use support::{NEW, Release, leftovers, place, version_of};

const RUNNING: &str = env!("CARGO_PKG_VERSION");

/// Runs an installed copy: exit code, stdout, stderr.
fn kapygit(release: &Release, exe: &Path, path: Option<&Path>, args: &[&str]) -> (i32, String, String) {
    let mut command = Command::new(exe);
    release.prepare(&mut command);
    if let Some(folder) = path {
        let rest = std::env::var_os("PATH").unwrap_or_default();
        command.env("PATH", std::env::join_paths(std::iter::once(folder.to_path_buf()).chain(std::env::split_paths(&rest))).unwrap());
    }
    let output = command.args(args).args(["--config", release.config.to_str().unwrap(), "--lang", "en"]).stdin(Stdio::null()).output().unwrap();
    (output.status.code().unwrap_or(-1), String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn a_downloaded_copy_checks_asks_and_replaces_itself() {
    let release = Release::new("download");
    let exe = release.download_install();
    let folder = exe.parent().unwrap();

    let (code, out, err) = kapygit(&release, &exe, None, &["update", "--check"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains(&format!("{RUNNING} → {NEW}")) && out.contains("file from GitHub Releases"), "{out}");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(release.config.with_file_name("update-check.json")).unwrap()).unwrap();
    assert_eq!(saved["latest"], NEW);

    // Without a terminal to ask in and without --yes, nothing changes.
    let (code, _, err) = kapygit(&release, &exe, None, &["update"]);
    assert_eq!(code, 2);
    assert!(err.contains("--yes"), "{err}");
    assert_eq!(version_of(&exe), RUNNING);

    let (code, out, err) = kapygit(&release, &exe, None, &["update", "--yes"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(version_of(&exe), NEW);
    if !cfg!(windows) {
        assert_eq!(leftovers(folder), Vec::<String>::new());
    } else {
        // The old program ran until just now; the next version deletes it.
        assert_eq!(leftovers(folder).len(), 1);
    }
    // Back to a build that knows about updates: any later run cleans up.
    place(Path::new(env!("CARGO_BIN_EXE_kapygit")), &exe);
    assert_eq!(kapygit(&release, &exe, None, &["update", "--check"]).0, 0);
    assert_eq!(leftovers(folder), Vec::<String>::new());
}

#[test]
fn a_download_with_the_wrong_checksum_changes_nothing() {
    let release = Release::new("checksum");
    let exe = release.download_install();
    release.break_checksum();
    let (code, _, err) = kapygit(&release, &exe, None, &["update", "--yes"]);
    assert_eq!(code, 1);
    assert!(err.contains("SHA-256"), "{err}");
    assert_eq!(version_of(&exe), RUNNING);
    assert_eq!(leftovers(exe.parent().unwrap()), Vec::<String>::new());
    assert_eq!(kapygit(&release, &exe, None, &["update", "--what"]).0, 2, "an unknown option is refused");
}

#[test]
fn an_npm_copy_is_updated_by_npm_in_its_own_prefix() {
    let release = Release::new("npm");
    let (exe, tools) = release.npm_install();
    let log = release.dir.join("npm.log");
    let prefix = release.dir.join("npm prefix");

    // A version that npm does not have yet: said in words, and the program is still there.
    let fail = release.dir.join("npm.log.fail");
    std::fs::write(&fail, "").unwrap();
    let (code, out, err) = kapygit(&release, &exe, Some(&tools), &["update", "--yes"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("npm does not have kapygit"), "{err}");
    assert_eq!(version_of(&exe), RUNNING);
    std::fs::remove_file(&fail).unwrap();

    let (code, out, err) = kapygit(&release, &exe, Some(&tools), &["update", "--yes"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains(&format!("npm install --global kapygit@{NEW}")), "{out}");
    assert_eq!(version_of(&exe), NEW);
    let asked = std::fs::read_to_string(&log).unwrap();
    assert!(asked.contains("--global") && asked.contains(prefix.to_str().unwrap()) && asked.contains(&format!("kapygit@{NEW}")), "{asked}");
}

#[test]
fn an_agent_plans_an_update_and_applies_only_the_approved_version() {
    let release = Release::new("agent");
    let exe = release.download_install();
    let ai = |args: &[&str]| {
        let (code, out, err) = kapygit(&release, &exe, None, &[&["ai"], args].concat());
        let value: Value = serde_json::from_str(&out).unwrap_or_else(|error| panic!("{error}: {out}{err}"));
        (code, value)
    };
    let (code, plan) = ai(&["update-plan"]);
    assert_eq!(code, 0, "{plan}");
    let data = &plan["data"];
    assert_eq!((data["running"].as_str(), data["latest"].as_str()), (Some(RUNNING), Some(NEW)));
    assert_eq!((data["updateAvailable"].as_bool(), data["automatic"].as_bool(), data["installedWith"].as_str()), (Some(true), Some(true), Some("download")));

    let (code, refused) = ai(&["update-apply", "--version", NEW]);
    assert_eq!((code, refused["error"]["kind"].as_str()), (2, Some("confirmation_required")));
    let (code, refused) = ai(&["update-apply", "--version", "99.0.0", "--yes"]);
    assert_eq!((code, refused["error"]["kind"].as_str()), (1, Some("refused")), "{refused}");
    assert_eq!(version_of(&exe), RUNNING);

    let (code, done) = ai(&["update-apply", "--version", NEW, "--yes"]);
    assert_eq!((code, done["data"]["installed"].as_str()), (0, Some(NEW)), "{done}");
    assert_eq!(version_of(&exe), NEW);
}
