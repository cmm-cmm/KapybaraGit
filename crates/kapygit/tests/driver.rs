//! Runs the real `kapygit` binary in test-driver mode (one JSON frame per line on stdout, keys on
//! stdin) against temporary repositories. CI runs this on Linux, macOS and Windows, so it covers
//! process start-up, terminal-free rendering and the Workspace rules on every platform.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Driver")
        .env("GIT_AUTHOR_EMAIL", "driver@example.test")
        .env("GIT_COMMITTER_NAME", "Driver")
        .env("GIT_COMMITTER_EMAIL", "driver@example.test")
        .output()
        .expect("git");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct App {
    child: Child,
    stdin: ChildStdin,
    frames: Receiver<Value>,
    last: Option<Value>,
}

impl App {
    fn start(config: &Path, cwd: &Path) -> App {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kapygit"))
            .args(["--no-color", "--config", config.to_str().unwrap()])
            .current_dir(cwd)
            .env("KAPYGIT_TEST_DRIVER", "1")
            .env("KAPYGIT_TEST_COLS", "110")
            .env("KAPYGIT_TEST_ROWS", "36")
            .env("KAPYGIT_LANG", "vi")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start kapygit");
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();
        let (sender, frames) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(frame) = serde_json::from_str::<Value>(&line) {
                    if sender.send(frame).is_err() {
                        return;
                    }
                }
            }
        });
        App { child, stdin, frames, last: None }
    }

    /// The first frame (after any already received) for which `done` holds.
    fn wait(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        if let Some(last) = &self.last
            && done(last)
        {
            return last.clone();
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.frames.recv_timeout(left) {
                Ok(frame) => {
                    self.last = Some(frame.clone());
                    if done(&frame) {
                        return frame;
                    }
                }
                Err(_) => break,
            }
        }
        panic!("no frame with {what}; last frame:\n{}", self.last.as_ref().map(lines).unwrap_or_default().join("\n"));
    }

    fn send(&mut self, keys: &str) {
        self.stdin.write_all(keys.as_bytes()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn quit(mut self) -> i32 {
        self.send("q");
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.code().unwrap_or(-1);
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("kapygit did not exit after q");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn lines(frame: &Value) -> Vec<String> {
    frame["lines"].as_array().map(|lines| lines.iter().filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_default()
}
fn shows(frame: &Value, text: &str) -> bool {
    lines(frame).iter().any(|line| line.contains(text))
}
fn row(frame: &Value, text: &str) -> String {
    lines(frame).into_iter().find(|line| line.contains(text)).unwrap_or_else(|| panic!("no row with {text}"))
}

#[test]
fn workspace_skips_branches_the_target_already_contains_and_quits_cleanly() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    // Same commit as dev: nothing to merge. And two branches with work of their own.
    git(&root, &["branch", "old-copy"]);
    for name in ["feature/b10", "feature/b2"] {
        git(&root, &["switch", "-q", "-c", name, "dev"]);
        std::fs::write(root.join(format!("{}.txt", name.replace('/', "-"))), name).unwrap();
        git(&root, &["add", "."]);
        git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", name]);
    }
    git(&root, &["switch", "-q", "dev"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start(&config, &dir.0);
    let frame = app.wait("the branches of the repo", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "old-copy") && shows(f, "feature/b10"));
    // Branches with commits come first, in natural order; the copy of dev is dimmed and not picked.
    let names: Vec<String> = lines(&frame)
        .into_iter()
        .filter_map(|line| ["feature/b2", "feature/b10", "old-copy"].into_iter().find(|name| line.contains(&format!(" {name} "))).map(str::to_string))
        .collect();
    assert_eq!(names, vec!["feature/b2", "feature/b10", "old-copy"]);
    assert!(row(&frame, "old-copy").contains("○") && row(&frame, "old-copy").contains("đã có trong đích"), "{}", row(&frame, "old-copy"));
    assert!(row(&frame, "feature/b2").contains("●"), "{}", row(&frame, "feature/b2"));
    assert!(shows(&frame, "2/3 nhánh được chọn · 2 có commit mới"));
    // Page keys switch screens.
    app.send("2");
    app.wait("the Branch page", |f| f["view"] == "graph");
    app.send("1");
    app.wait("the Workspace", |f| f["view"] == "workspace");
    assert_eq!(app.quit(), 0);
}
