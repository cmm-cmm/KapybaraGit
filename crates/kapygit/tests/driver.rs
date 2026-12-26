//! Runs the real `kapygit` binary in test-driver mode (one JSON frame per line on stdout, keys on
//! stdin) against temporary repositories. CI runs this on Linux and Windows, so it covers
//! process start-up, terminal-free rendering and the Workspace rules on every platform.

mod support;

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
    errors: std::sync::Arc<std::sync::Mutex<String>>,
    /// Held while the app runs; see [`ALONE`].
    _shared: Option<std::sync::RwLockReadGuard<'static, ()>>,
}

/// The latency test measures the app, not a machine busy with the other driver tests and their
/// Git processes: every app holds this lock shared, the latency test takes it alone.
static ALONE: std::sync::RwLock<()> = std::sync::RwLock::new(());

impl App {
    fn start(config: &Path, cwd: &Path) -> App {
        App::start_with(config, cwd, &[])
    }

    fn start_with(config: &Path, cwd: &Path, env: &[(&str, &str)]) -> App {
        let shared = ALONE.read().unwrap_or_else(|poison| poison.into_inner());
        let mut app = App::spawn(config, cwd, env);
        app._shared = Some(shared);
        app
    }

    fn spawn(config: &Path, cwd: &Path, env: &[(&str, &str)]) -> App {
        App::spawn_program(Command::new(env!("CARGO_BIN_EXE_kapygit")), config, cwd, env)
    }

    fn spawn_program(mut program: Command, config: &Path, cwd: &Path, env: &[(&str, &str)]) -> App {
        let mut child = program
            .args(["--no-color", "--config", config.to_str().unwrap()])
            .current_dir(cwd)
            .env("KAPYGIT_TEST_DRIVER", "1")
            .env("KAPYGIT_TEST_COLS", "110")
            .env("KAPYGIT_TEST_ROWS", "36")
            .env("KAPYGIT_LANG", "vi")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start kapygit");
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();
        // Keep stderr for the failure message (and so a full pipe never blocks the app).
        let errors = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let sink = errors.clone();
        let mut stderr = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut stderr, &mut text);
            sink.lock().unwrap().push_str(&text);
        });
        let (sender, frames) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(frame) = serde_json::from_str::<Value>(&line)
                    && sender.send(frame).is_err()
                {
                    return;
                }
            }
        });
        App { child, stdin, frames, last: None, errors, _shared: None }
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
            // Frames after q (shutdown progress) are kept for the failure message.
            while let Ok(frame) = self.frames.try_recv() {
                self.last = Some(frame);
            }
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.code().unwrap_or(-1);
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                std::thread::sleep(Duration::from_millis(200));
                let last = self.last.as_ref().map(|f| format!("busy={} view={}\n{}", f["busy"], f["view"], lines(f).join("\n"))).unwrap_or_default();
                panic!("kapygit did not exit after q\n--- last frame ---\n{last}\n--- stderr ---\n{}", self.errors.lock().unwrap());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A failed test must not leave the app running: on Windows it keeps the test runner's output
/// pipe open, so `cargo test` would wait for it forever.
impl Drop for App {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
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

#[test]
fn the_unicode_icon_set_draws_boxes_tabs_and_states() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-icons-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    git(&root, &["branch", "same-as-dev"]);
    git(&root, &["switch", "-q", "-c", "topic"]);
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    git(&root, &["add", "b.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "topic"]);
    git(&root, &["switch", "-q", "dev"]);
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode")]);
    let frame = app.wait("the Workspace with icons", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "topic"));
    let all = lines(&frame).join("\n");
    // At 110 columns every tab keeps its name: the optional counts make room first.
    for expected in ["1 ⌂ Workspace", "2 ⎇ Branch", "6 ☼ Settings", "╭", "╰", "⌂ REPO TRONG WORKSPACE", "⎇ NHÁNH NGUỒN · merge vào dev", "[■]", "✎ repo"]
    {
        assert!(all.contains(expected), "missing {expected:?} in:\n{all}");
    }
    // The box no longer repeats the ✓ that marks a clean repository next to it.
    assert!(!all.contains("[✓]"), "{all}");
    // Branches the target contains sit under a divider that counts them.
    let rows = lines(&frame);
    let divider = rows.iter().position(|l| l.contains("── ✓ 1 nhánh đã có trong dev ──")).expect("divider");
    assert!(rows[divider - 1].contains("topic") && rows[divider + 1].contains("same-as-dev"), "{all}");
    // Settings lists the set and can switch to ASCII on the spot.
    app.send("6");
    let settings = app.wait("Settings", |f| f["view"] == "settings" && shows(f, "Bộ icon") && shows(f, "Chuột trong TUI"));
    // How to change a value shows on the selected row only.
    let hints = |frame: &Value| lines(frame).iter().filter(|l| l.contains("← tắt · → bật · Enter đổi")).count();
    assert_eq!(hints(&settings), 0, "{}", lines(&settings).join("\n"));
    app.send("jjj");
    let toggle = app.wait("the cache row", |f| f["selection"]["settings"] == 3);
    assert_eq!(hints(&toggle), 1, "{}", lines(&toggle).join("\n"));
    assert!(row(&toggle, "← tắt · → bật").contains("Cache trạng thái Git"), "{}", lines(&toggle).join("\n"));
    app.send(&"j".repeat(8));
    app.wait("the icon row", |f| f["selection"]["settings"] == 11);
    app.send("\x1b[D");
    app.wait("the classic set", |f| shows(f, "Bộ icon") && shows(f, "classic") && shows(f, "┌"));
    assert_eq!(app.quit(), 0);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(saved["icons"], "classic");
}

#[test]
fn typing_filters_the_shortcut_list_and_the_graph_loads_more_at_its_end() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-help-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    // 250 commits, more than the 200 the graph shows first.
    let mut stream = String::new();
    for i in 1..=250 {
        stream
            .push_str(&format!("commit refs/heads/dev\nmark :{i}\ncommitter Dev <dev@example.com> {} +0000\ndata 10\ncommit {i:03}\n", 1_700_000_000 + i * 60));
        if i > 1 {
            stream.push_str(&format!("from :{}\n", i - 1));
        }
        stream.push_str(&format!("M 644 inline a.txt\ndata {}\n{i}\n\n", format!("{i}\n").len()));
    }
    let mut import = Command::new("git").args(["fast-import", "--quiet"]).current_dir(&root).stdin(Stdio::piped()).spawn().unwrap();
    import.stdin.take().unwrap().write_all(stream.as_bytes()).unwrap();
    assert!(import.wait().unwrap().success());
    git(&root, &["reset", "-q", "--hard", "dev"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start(&config, &dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "repo"));
    app.send("?");
    // The list's own row; the key bar under the dialog also names "Merge tất cả".
    let merge_all = "B        Merge tất cả";
    app.wait("the shortcut list", |f| shows(f, "PHÍM TẮT") && shows(f, "Gõ để lọc phím tắt") && shows(f, merge_all));
    // Marks are optional: "them" finds "Thêm repo"; the other keys leave.
    app.send("them");
    let frame = app.wait("the filtered list", |f| shows(f, "/ them") && shows(f, "Thêm repo"));
    assert!(!shows(&frame, merge_all), "{}", lines(&frame).join("\n"));
    app.send("\x7f\x7f\x7f\x7f");
    app.wait("the whole list again", |f| shows(f, "Gõ để lọc phím tắt") && shows(f, merge_all));
    app.send("zzz");
    app.wait("no match", |f| shows(f, "Không có phím tắt nào khớp."));
    app.send("\x1b");
    app.wait("the Workspace again", |f| !shows(f, "PHÍM TẮT"));

    app.send("2");
    app.wait("the first 200 commits", |f| shows(f, "200 commit"));
    app.send("\t");
    app.send("\x1b[F");
    // The whole history now; the cursor stays on the commit it reached.
    let frame = app.wait("more history after reaching the end", |f| shows(f, "250 commit"));
    assert!(!shows(&frame, "+ tải thêm") && shows(&frame, "commit 051"), "{}", lines(&frame).join("\n"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn the_common_80_by_24_terminal_gets_the_full_interface() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-small-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    git(&root, &["switch", "-q", "-c", "topic"]);
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    git(&root, &["add", "b.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "topic"]);
    git(&root, &["switch", "-q", "dev"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode"), ("KAPYGIT_TEST_COLS", "80"), ("KAPYGIT_TEST_ROWS", "24")]);
    let frame = app.wait("the Workspace at 80 × 24", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "topic"));
    let all = lines(&frame);
    assert_eq!(all.len(), 23, "every row but the last is drawn");
    // The counts share the tab row instead of taking a third header row.
    assert!(all[1].contains("1 ⌂ Workspace") && all[1].contains("1 repo · 0 online"), "{}", all[1]);
    assert!(all[2].starts_with('╭'), "{}", all[2]);
    app.send("m");
    app.wait("the target picker", |f| shows(f, "CHỌN NHÁNH ĐÍCH") && shows(f, "Đích theo cấu hình: dev"));
    app.send("\r");
    app.wait("the merge confirmation", |f| f["confirm"] == true && shows(f, "MERGE 1 REPO"));
    app.send("\x1b");
    app.wait("the Workspace again", |f| f["confirm"] == false);
    assert_eq!(app.quit(), 0);
}

#[test]
fn merge_asks_for_the_target_branch_and_merges_into_the_one_chosen() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-merge-target-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    git(&root, &["branch", "release"]);
    // dev collected work since release was cut.
    std::fs::write(root.join("c.txt"), "c\n").unwrap();
    git(&root, &["add", "c.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "collected on dev"]);
    git(&root, &["switch", "-q", "-c", "topic"]);
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    git(&root, &["add", "b.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "topic"]);
    git(&root, &["switch", "-q", "dev"]);
    let dev = git(&root, &["rev-parse", "dev"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start(&config, &dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "topic"));
    app.send("m");
    let frame = app.wait("the target picker", |f| shows(f, "MERGE · CHỌN NHÁNH ĐÍCH"));
    // The configured target comes first; the other local branches follow in natural order.
    let all = lines(&frame).join("\n");
    let (configured, release, typed) = (all.find("Đích theo cấu hình: dev"), all.find("release"), all.find("Nhập tên nhánh khác"));
    assert!(configured.is_some() && release.is_some() && typed.is_some(), "{all}");
    assert!(configured < release && release < typed, "{all}");
    // Nothing is synced or planned until a target is chosen.
    assert_eq!(frame["confirm"], false);
    app.send("\x1b[B");
    app.send("\r");
    let frame = app.wait("the merge confirmation into release", |f| f["confirm"] == true && shows(f, "MERGE 1 REPO → release"));
    assert!(shows(&frame, "→ dev") && shows(&frame, "→ topic"), "{}", lines(&frame).join("\n"));
    app.send("y");
    app.wait("the merge result", |f| f["view"] == "dialog" && !f["busy"].as_bool().unwrap_or(true) && shows(f, "Đã merge vào nhánh đích"));
    let release = git(&root, &["rev-parse", "release"]);
    assert_eq!(git(&root, &["merge-base", "--is-ancestor", "topic", "release"]), "");
    // The configured target joins as a source when merging elsewhere.
    assert_eq!(git(&root, &["merge-base", "--is-ancestor", "dev", "release"]), "");
    assert_ne!(release, dev, "release moved");
    assert_eq!(git(&root, &["rev-parse", "dev"]), dev, "the configured target is untouched");
    assert_eq!(git(&root, &["branch", "--show-current"]), "dev", "back on the branch it started on");
    app.send("\r");
    app.wait("the closed message", |f| f["view"] != "dialog");
    // Again into release: release already has dev, so dev is not a source this time.
    app.send("m");
    app.wait("the target picker again", |f| shows(f, "Nhập tên nhánh khác"));
    app.send("\x1b[B");
    app.send("\r");
    let frame = app.wait("the second confirmation", |f| f["confirm"] == true && !f["busy"].as_bool().unwrap_or(true) && shows(f, "MERGE 1 REPO → release"));
    assert!(!shows(&frame, " dev  · ") && shows(&frame, "topic  · 0 commit"), "{}", lines(&frame).join("\n"));
    app.send("\x1b");
    app.wait("the Workspace", |f| f["confirm"] == false && f["view"] != "dialog");
    // The last item takes a typed name; a repo without that branch stops before any merge.
    app.send("m");
    app.wait("the target picker again", |f| shows(f, "Nhập tên nhánh khác"));
    app.send("\x1b[B\x1b[B\x1b[B");
    app.send("\r");
    app.wait("the branch prompt", |f| shows(f, "Nhánh đích:"));
    app.send("nope");
    app.send("\r");
    // The error stays under the prompt so the name can be fixed.
    app.wait("the missing branch", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "nope|") && shows(f, "Không có nhánh local no"));
    assert_eq!(git(&root, &["rev-parse", "release"]), release, "nothing merged");
    app.send("\x1b");
    app.wait("the picker behind the prompt", |f| f["view"] == "menu" && !shows(f, "Nhánh đích:"));
    app.send("\x1b");
    app.wait("the Workspace", |f| f["view"] != "menu");
    assert_eq!(app.quit(), 0);
}

#[test]
fn predicted_conflicts_show_their_files_and_a_stopped_merge_says_what_to_do() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-merge-conflict-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    let commit = |file: &str, text: &str, message: &str| {
        std::fs::write(root.join(file), text).unwrap();
        git(&root, &["add", file]);
        git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", message]);
    };
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    // The app merges in this repository itself: CI runners have no global identity to fall back on.
    git(&root, &["config", "user.name", "Driver"]);
    git(&root, &["config", "user.email", "driver@example.test"]);
    commit("a.txt", "base\n", "base");
    git(&root, &["switch", "-q", "-c", "topic"]);
    commit("a.txt", "topic\n", "topic");
    git(&root, &["switch", "-q", "-c", "tidy", "dev"]);
    commit("b.txt", "tidy\n", "tidy");
    git(&root, &["switch", "-q", "dev"]);
    commit("a.txt", "dev\n", "dev");
    let dev = git(&root, &["rev-parse", "dev"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();
    // A choice that writes ignores Enter for 300 ms after it opens.
    let settle = || std::thread::sleep(Duration::from_millis(400));

    let mut app = App::start(&config, &dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "topic") && shows(f, "tidy"));
    app.send("m");
    app.wait("the target picker", |f| shows(f, "Đích theo cấu hình: dev"));
    app.send("\r");
    // One dialog: the predicted conflict with its file, and the choices that run the merge.
    let frame = app.wait("the conflict choice", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "MERGE 1 REPO → dev · 1 NHÁNH SẼ XUNG ĐỘT"));
    assert!(shows(&frame, "repo · topic → dev: a.txt") && shows(&frame, "1 nhánh còn lại merge sạch."), "{}", lines(&frame).join("\n"));
    assert!(
        shows(&frame, "Merge tất cả, dừng ở xung đột để xử lý") && shows(&frame, "Chỉ merge 1 nhánh không xung đột, để lại 1 nhánh"),
        "{}",
        lines(&frame).join("\n")
    );
    // One repository: there is no other repository to go on with.
    assert!(!shows(&frame, "repo nào xung đột"), "{}", lines(&frame).join("\n"));
    assert_eq!(git(&root, &["rev-parse", "dev"]), dev, "nothing merged yet");
    settle();
    app.send("\x1b[B");
    app.send("\r");
    let frame = app.wait("the summary", |f| f["view"] == "dialog" && !f["busy"].as_bool().unwrap_or(true) && shows(f, "Merge hoàn tất"));
    assert!(shows(&frame, "Để lại vì dự báo xung đột (chưa merge): repo · topic"), "{}", lines(&frame).join("\n"));
    assert_eq!(git(&root, &["merge-base", "--is-ancestor", "tidy", "dev"]), "", "tidy merged");
    assert!(Command::new("git").args(["merge-base", "--is-ancestor", "topic", "dev"]).current_dir(&root).status().unwrap().code() == Some(1), "topic left out");
    app.send("\r");
    app.wait("the closed message", |f| f["view"] != "dialog" && !f["busy"].as_bool().unwrap_or(true));

    // Again with topic: the merge stops, and the dialog says where and what to do next.
    app.send("m");
    app.wait("the target picker", |f| shows(f, "Đích theo cấu hình: dev"));
    app.send("\r");
    app.wait("the conflict choice", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "NHÁNH SẼ XUNG ĐỘT"));
    settle();
    app.send("\r");
    let frame = app.wait("the conflict dialog", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "XUNG ĐỘT KHI MERGE"));
    assert!(shows(&frame, "repo: topic → dev xung đột ở 1 file") && shows(&frame, "! a.txt"), "{}", lines(&frame).join("\n"));
    assert!(shows(&frame, "Bản ours = dev (nhánh đích) · bản theirs = topic"), "{}", lines(&frame).join("\n"));
    assert!(shows(&frame, "Giải quyết xung đột ngay") && shows(&frame, "Hủy merge này (git merge --abort)"), "{}", lines(&frame).join("\n"));
    assert!(root.join(".git").join("MERGE_HEAD").exists(), "the merge waits for the user");
    // Abort from the dialog, behind the usual confirmation.
    settle();
    app.send("\x1b[B");
    app.send("\r");
    app.wait("the abort preview", |f| f["confirm"] == true && shows(f, "HỦY WORKFLOW"));
    app.send("y");
    app.wait("the aborted merge", |f| !f["busy"].as_bool().unwrap_or(true) && f["view"] != "dialog");
    assert!(!root.join(".git").join("MERGE_HEAD").exists());
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
    assert_eq!(app.quit(), 0);
}

#[test]
fn a_resolved_conflict_offers_to_finish_the_merge() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-merge-finish-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    let commit = |file: &str, text: &str, message: &str| {
        std::fs::write(root.join(file), text).unwrap();
        git(&root, &["add", file]);
        git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", message]);
    };
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    git(&root, &["config", "user.name", "Driver"]);
    git(&root, &["config", "user.email", "driver@example.test"]);
    git(&root, &["config", "core.autocrlf", "false"]);
    commit("a.txt", "base\n", "base");
    git(&root, &["switch", "-q", "-c", "topic"]);
    commit("a.txt", "topic\n", "topic");
    git(&root, &["switch", "-q", "dev"]);
    commit("a.txt", "dev\n", "dev");
    // A merge already stopped outside the app.
    let _ = Command::new("git").args(["merge", "--no-edit", "topic"]).current_dir(&root).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(root.join(".git").join("MERGE_HEAD").exists());
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();
    let mut app = App::start(&config, &dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "MERGE_HEAD"));
    // z goes straight to the conflicted files; t keeps topic's side.
    app.send("z");
    app.wait("the conflicts", |f| shows(f, "CONFLICTS") && shows(f, "a.txt"));
    app.send("t");
    app.wait("the resolve preview", |f| f["confirm"] == true && shows(f, "GIỮ BẢN THEIRS"));
    app.send("y");
    let frame = app.wait("the finish question", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "Đã xử lý hết xung đột · topic → dev"));
    assert!(shows(&frame, "Hoàn tất merge (tạo merge commit)"), "{}", lines(&frame).join("\n"));
    std::thread::sleep(Duration::from_millis(100));
    app.send("\r");
    app.wait("the continue preview", |f| f["confirm"] == true && shows(f, "TIẾP TỤC WORKFLOW"));
    app.send("y");
    app.wait("the finished merge", |f| !f["busy"].as_bool().unwrap_or(true) && f["confirm"] != true);
    assert!(!root.join(".git").join("MERGE_HEAD").exists());
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "topic\n");
    assert!(git(&root, &["log", "-1", "--format=%s"]).contains("topic"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn what_an_ai_agent_does_shows_up_in_the_running_tui() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-agent-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode")]);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "dev"));
    let output = Command::new(env!("CARGO_BIN_EXE_kapygit"))
        .args(["ai", "branch-create", "--repo", "repo", "--name", "from-agent", "--yes", "--lang", "vi", "--config", config.to_str().unwrap()])
        .current_dir(&dir.0)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    let frame = app.wait("the agent's entry in Activity", |f| shows(f, "Đã tạo branch from-agent"));
    assert!(row(&frame, "Đã tạo branch from-agent").contains("✦ repo"), "{}", row(&frame, "Đã tạo branch from-agent"));
    // The header says an agent is at work.
    assert!(lines(&frame)[0].contains("✦ AI · vừa xong"), "{}", lines(&frame)[0]);
    assert_eq!(app.quit(), 0);
}

#[test]
fn settings_and_repos_an_agent_saves_apply_without_a_restart() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-reload-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let config = dir.0.join("config.json");
    let mut roots = Vec::new();
    for name in ["repo", "other"] {
        let root = dir.0.join(name);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "--initial-branch=dev"]);
        std::fs::write(root.join("a.txt"), "base\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
        roots.push(root);
    }
    let repo = roots[0].to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();
    let agent = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_kapygit"))
            .arg("ai")
            .args(args)
            .args(["--lang", "vi", "--config", config.to_str().unwrap()])
            .current_dir(&dir.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    };

    let mut app = App::start(&config, &dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "1 repo"));
    // A repo the agent adds joins the running session.
    agent(&["repo-add", "--paths", roots[1].to_str().unwrap()]);
    app.wait("the agent's repo, read and selected", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "other") && shows(f, "2 chọn"));
    // A setting with a visible effect applies at once.
    agent(&["settings-set", "--language", "en"]);
    app.wait("the English interface", |f| shows(f, "2 selected"));
    assert_eq!(app.quit(), 0);
    // The session saved on the way out without undoing the agent's changes.
    let saved = std::fs::read_to_string(&config).unwrap();
    assert!(saved.contains("\"language\": \"en\"") && saved.contains("other"), "{saved}");
}

#[test]
fn a_task_that_panics_is_reported_and_the_tui_keeps_working() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-panic-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_TEST_PANIC", "1")]);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "dev"));
    app.send("!");
    let frame = app.wait("the error dialog", |f| shows(f, "Lỗi nội bộ") && f["busy"] == false);
    assert!(shows(&frame, "test panic"), "{}", lines(&frame).join("\n"));
    // Still responsive: close the dialog, switch pages, quit normally.
    app.send("\x1b");
    app.wait("the Workspace again", |f| f["dialog"].is_null() && f["view"] == "workspace");
    app.send("5");
    app.wait("the Logs page", |f| f["view"] == "logs" && shows(f, "crash"));
    assert_eq!(app.quit(), 0);
    let log = std::fs::read_to_string(dir.0.join("config.logs").join("crash.log")).unwrap();
    assert!(log.contains("test panic") && log.contains("thread main"), "{log}");
}

/// Presses and releases a mouse button at a 0-based cell, as an SGR mouse report.
fn click(app: &mut App, button: u8, x: usize, y: usize) {
    app.send(&format!("\x1b[<{button};{};{}M\x1b[<{button};{};{}m", x + 1, y + 1, x + 1, y + 1));
}
/// The 0-based cell where `text` starts on the first row showing it.
fn cell(frame: &Value, text: &str) -> (usize, usize) {
    let all = lines(frame);
    let y = all.iter().position(|line| line.contains(text)).unwrap_or_else(|| panic!("no {text:?} in:\n{}", all.join("\n")));
    let x = all[y].chars().count() - all[y].split_once(text).unwrap().1.chars().count() - text.chars().count();
    (x, y)
}

#[test]
fn adding_a_repository_browses_folders_with_keys_and_mouse() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-browse-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(dir.0.join("notes")).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    let config = dir.0.join("config.json");
    std::fs::write(&config, r#"{"version":1,"target":"dev","refreshSeconds":0,"repos":[]}"#).unwrap();
    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode")]);
    app.wait("the empty Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && f["view"] == "workspace");
    let open = |app: &mut App| {
        app.send("a");
        app.wait("the folders of the working folder", |f| f["prompt"] == "add" && shows(f, "⎇ repo") && shows(f, "▸ notes"))
    };
    let closed = |app: &mut App, what: &str| {
        app.wait(what, |f| f["prompt"].is_null() && f["dialog"].is_null());
    };

    // The field is one rounded box; the folders start next to it.
    let frame = open(&mut app);
    assert!(shows(&frame, "╭──") && shows(&frame, "repo Git"), "{}", lines(&frame).join("\n"));
    // Esc, right click and the Esc · Hủy button all close the dialog.
    app.send("\x1b");
    closed(&mut app, "Esc to close the dialog");
    let frame = open(&mut app);
    let (x, y) = cell(&frame, "notes");
    click(&mut app, 2, x, y);
    closed(&mut app, "a right click to close the dialog");
    let frame = open(&mut app);
    let (x, y) = cell(&frame, "Esc · Hủy");
    click(&mut app, 0, x, y);
    closed(&mut app, "the cancel button to close the dialog");

    // Tab completes a typed name; a missing folder says so instead of a Git error.
    open(&mut app);
    app.send("no");
    app.wait("the typed filter", |f| shows(f, "▸ notes") && !shows(f, "⎇ repo"));
    app.send("\t");
    let frame = app.wait("the notes folder opened", |f| shows(f, "Không có thư mục con phù hợp"));
    assert!(lines(&frame).iter().any(|l| l.contains(&format!("notes{}", std::path::MAIN_SEPARATOR))), "{}", lines(&frame).join("\n"));
    app.send("\x15nope\r");
    app.wait("the missing folder error", |f| f["prompt"] == "add" && shows(f, "Không tìm thấy thư mục"));
    app.send("\x1b");
    closed(&mut app, "Esc after an error");

    // A click highlights the repository, the primary button adds it.
    let frame = open(&mut app);
    let (x, y) = cell(&frame, "⎇ repo");
    click(&mut app, 0, x, y);
    let frame = app.wait("the highlighted repository", |f| shows(f, "› ⎇ repo"));
    let (x, y) = cell(&frame, "Enter · Tiếp tục");
    click(&mut app, 0, x, y);
    app.wait("the added repository", |f| f["prompt"].is_null() && shows(f, "1/1 repo"));
    assert_eq!(app.quit(), 0);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(saved["repos"].as_array().map(Vec::len), Some(1), "{saved}");
}

/// A bare remote, a `seed` clone that publishes to it and the `repo` clone the app manages
/// (`dev` tracks `origin/dev`), with a configuration listing `repo`.
struct Remote {
    dir: Temp,
    seed: PathBuf,
    root: PathBuf,
    config: PathBuf,
}

impl Remote {
    fn new(name: &str) -> Remote {
        let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&dir.0);
        let (remote, seed, root) = (dir.0.join("remote.git"), dir.0.join("seed"), dir.0.join("repo"));
        std::fs::create_dir_all(&seed).unwrap();
        git(&dir.0, &["init", "-q", "--bare", "--initial-branch=dev", remote.to_str().unwrap()]);
        git(&seed, &["init", "-q", "--initial-branch=dev"]);
        std::fs::write(seed.join("a.txt"), "base\n").unwrap();
        git(&seed, &["add", "a.txt"]);
        git(&seed, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
        git(&seed, &["remote", "add", "origin", remote.to_str().unwrap()]);
        git(&seed, &["push", "-q", "-u", "origin", "dev"]);
        // A global core.autocrlf would check files out with CRLF and change what the tests read back.
        git(&dir.0, &["clone", "-q", "-c", "core.autocrlf=false", remote.to_str().unwrap(), root.to_str().unwrap()]);
        // The app commits in this clone itself: CI runners have no global identity to fall back on.
        git(&root, &["config", "user.name", "Driver"]);
        git(&root, &["config", "user.email", "driver@example.test"]);
        let config = dir.0.join("config.json");
        let repo = root.to_string_lossy().replace('\\', "/");
        std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();
        Remote { dir, seed, root, config }
    }
    /// Commits `file` on the seed's current branch and pushes it.
    fn publish(&self, file: &str) {
        std::fs::write(self.seed.join(file), file).unwrap();
        git(&self.seed, &["add", file]);
        git(&self.seed, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", file]);
        git(&self.seed, &["push", "-q", "-u", "origin", "HEAD"]);
    }
    fn start(&self) -> App {
        let mut app = App::start(&self.config, &self.dir.0);
        app.wait("the repo", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "repo"));
        app
    }
}

#[test]
fn branch_page_pulls_with_the_workspace_key_and_dot_opens_the_command_menu() {
    let fixture = Remote::new("branch-keys");
    let (seed, root) = (&fixture.seed, &fixture.root);
    fixture.publish("b.txt");
    let mut app = fixture.start();
    app.send("2");
    let frame = app.wait("the Branch page", |f| f["view"] == "graph" && !f["busy"].as_bool().unwrap_or(true) && shows(f, "L/R dev"));
    assert!(shows(&frame, "p  Pull branch   u  Pull all   P  Push branch"), "{}", lines(&frame).join("\n"));
    // `p` pulls on Branch as on Workspace (it was `f` before 2.0.0-alpha.3).
    app.send("\x1b[B");
    app.wait("the dev row", |f| row(f, "L/R dev").contains('›'));
    app.send("p");
    app.wait("the pull result", |f| shows(f, "Đã pull dev"));
    assert_eq!(git(root, &["rev-parse", "dev"]), git(seed, &["rev-parse", "dev"]));
    // `.` opens the command menu where terminals keep Ctrl+P for themselves.
    app.send(".");
    app.wait("the command menu", |f| shows(f, "TÌM LỆNH"));
    app.send("\x1b");
    app.wait("the closed menu", |f| !shows(f, "TÌM LỆNH"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn pull_fast_forwards_at_once_and_asks_only_when_the_branch_diverged() {
    let fixture = Remote::new("pull");
    let (seed, root) = (&fixture.seed, &fixture.root);
    let publish = |file: &str| fixture.publish(file);
    publish("b.txt");
    let mut app = fixture.start();
    app.send("p");
    let frame = app.wait("the pull result", |f| shows(f, "Đã pull dev"));
    assert!(!shows(&frame, "PULL BRANCH"), "a fast-forward needs no confirmation");
    assert_eq!(git(root, &["rev-parse", "dev"]), git(seed, &["rev-parse", "dev"]));
    // Both sides moved: a menu offers rebase or merge, and nothing changes until one is confirmed.
    std::fs::write(root.join("local.txt"), "local\n").unwrap();
    git(root, &["add", "local.txt"]);
    git(root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "local"]);
    publish("c.txt");
    let local = git(root, &["rev-parse", "dev"]);
    app.send("p");
    let frame = app.wait("the divergence menu", |f| shows(f, "PHÂN KỲ"));
    assert!(shows(&frame, "Rebase commit local lên origin/dev") && shows(&frame, "Merge origin/dev vào dev") && shows(&frame, "Hủy"));
    assert_eq!(git(root, &["rev-parse", "dev"]), local);
    app.send("\x1b");
    app.wait("the closed menu", |f| !shows(f, "PHÂN KỲ"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn pull_all_reports_updated_created_and_skipped_branches() {
    let fixture = Remote::new("pull-all");
    let (seed, root) = (&fixture.seed, &fixture.root);
    fixture.publish("b.txt");
    git(seed, &["switch", "-q", "-c", "feature/new"]);
    fixture.publish("feature.txt");
    // A local branch that diverged from its upstream is skipped, never reset.
    git(seed, &["switch", "-q", "-c", "topic", "dev"]);
    fixture.publish("topic.txt");
    git(root, &["fetch", "-q"]);
    git(root, &["switch", "-q", "topic"]);
    std::fs::write(root.join("mine.txt"), "mine\n").unwrap();
    git(root, &["add", "mine.txt"]);
    git(root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "mine"]);
    let mine = git(root, &["rev-parse", "topic"]);
    git(root, &["switch", "-q", "dev"]);
    fixture.publish("topic2.txt");
    let mut app = fixture.start();
    app.send("u");
    let frame = app.wait("the pull all report", |f| shows(f, "PULL ALL"));
    assert!(shows(&frame, "PULL ALL · CÓ NHÁNH BỊ BỎ QUA"), "{}", lines(&frame).join("\n"));
    assert!(shows(&frame, "↓ dev  thêm 1 commit ← origin/dev"), "{}", lines(&frame).join("\n"));
    assert!(shows(&frame, "+ feature/new  nhánh mới ← origin/feature/new"));
    assert!(shows(&frame, "! topic: topic phân kỳ với origin/topic"));
    assert_eq!(git(root, &["rev-parse", "dev"]), git(seed, &["rev-parse", "dev"]));
    assert_eq!(git(root, &["rev-parse", "feature/new"]), git(seed, &["rev-parse", "feature/new"]));
    assert_eq!(git(root, &["rev-parse", "topic"]), mine);
    app.send("\x1b");
    app.wait("the closed report", |f| !shows(f, "PULL ALL"));
    assert_eq!(app.quit(), 0);
}

/// Every key gets its screen within 150 ms (`KAPYGIT_LATENCY_BUDGET_MS` to change): pages and
/// dialogs open at once and fill in when Git answers, since each Git process alone costs
/// 40–80 ms on Windows. The median of three tries keeps one slow scheduler tick from failing it.
#[test]
fn keys_open_their_screen_within_the_latency_budget() {
    let budget: u128 = std::env::var("KAPYGIT_LATENCY_BUDGET_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    // Alone: the other driver tests wait, so a busy machine does not count as a slow app.
    let _alone = ALONE.write().unwrap_or_else(|poison| poison.into_inner());
    let fixture = Remote::new("latency");
    let mut app = App::spawn(&fixture.config, &fixture.dir.0, &[]);
    app.wait("the repo", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "repo"));
    type Shown = fn(&Value) -> bool;
    let probes: [(&str, &str, Shown, &str); 8] = [
        ("a", "add repo", |f| f["prompt"] == "add", "\x1b"),
        ("\x10", "command menu", |f| f["dialog"].is_object(), "\x1b"),
        ("2", "Branch", |f| f["view"] == "graph", "1"),
        ("3", "Stash", |f| f["page"] == "stash", "1"),
        ("4", "Tag", |f| f["page"] == "tags", "1"),
        ("5", "Logs", |f| f["view"] == "logs", "1"),
        ("6", "Settings", |f| f["view"] == "settings", "1"),
        ("z", "Working tree", |f| f["view"] == "inspect", "1"),
    ];
    let mut slow = Vec::new();
    for (key, view, shown, back) in probes {
        let mut times = Vec::new();
        for _ in 0..3 {
            app.wait("the Workspace", |f| f["view"] == "workspace" && f["prompt"].is_null() && f["dialog"].is_null());
            let start = Instant::now();
            app.send(key);
            app.wait(view, shown);
            times.push(start.elapsed().as_millis());
            app.send(back);
        }
        times.sort();
        if times[1] > budget {
            slow.push(format!("{key:?} → {view}: {times:?} ms"));
        }
    }
    assert!(slow.is_empty(), "slower than {budget} ms:\n{}", slow.join("\n"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn the_working_tree_groups_files_and_counts_lines_with_icons() {
    let fixture = Remote::new("stage-info");
    let root = &fixture.root;
    std::fs::write(root.join("a.txt"), "base\nmore\n").unwrap();
    git(root, &["add", "a.txt"]);
    std::fs::write(root.join("a.txt"), "base\nmore\nlater\n").unwrap();
    std::fs::write(root.join("new.txt"), "x\ny\n").unwrap();
    let mut app = App::start_with(&fixture.config, &fixture.dir.0, &[("KAPYGIT_ICONS", "unicode")]);
    let frame = app.wait("the repo", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "chưa stage"));
    assert!(shows(&frame, "1 staged · 1 chưa stage · 1 mới"), "{}", lines(&frame).join("\n"));
    app.send("z");
    let frame = app.wait("the working tree", |f| f["view"] == "inspect" && shows(f, "MỘT PHẦN ĐÃ STAGE"));
    assert!(shows(&frame, "MỘT PHẦN ĐÃ STAGE · 1") && shows(&frame, "FILE MỚI · 1"), "{}", lines(&frame).join("\n"));
    assert!(shows(&frame, "1 staged · 1 chưa stage · 1 mới"), "{}", lines(&frame).join("\n"));
    assert!(row(&frame, "new.txt").contains("+2"), "{}", row(&frame, "new.txt"));
    app.send("1");
    assert_eq!(app.quit(), 0);
}

#[test]
fn commit_and_push_runs_behind_one_confirmation() {
    let fixture = Remote::new("commit-push");
    let root = &fixture.root;
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    let mut app = fixture.start();
    app.send("z");
    app.wait("the working tree", |f| f["view"] == "inspect" && shows(f, "b.txt"));
    app.send("c");
    let frame = app.wait("the commit prompt", |f| f["prompt"] == "commit-message" && shows(f, "↑ gợi ý: add b.txt"));
    assert!(shows(&frame, "Tiêu đề 0/72 ký tự"), "{}", lines(&frame).join("\n"));
    // What the commit takes in: nothing is staged, so every change, with its line count.
    assert!(shows(&frame, "CHƯA STAGE") && shows(&frame, "? b.txt") && shows(&frame, "commit sẽ stage cả 1 file"), "{}", lines(&frame).join("\n"));
    // ↑ recalls the suggestion, then the last subject; ↓ goes back to what was typed.
    app.send("\x1b[A");
    app.wait("the suggested subject", |f| shows(f, "add b.txt") && shows(f, "↑↓ gợi ý và message gần đây"));
    app.send("\x1b[A");
    app.wait("the recalled subject", |f| shows(f, "base"));
    app.send("\x1b[B");
    app.send("\x1b[B");
    app.send("Add b");
    app.wait("the typed message", |f| shows(f, "Tiêu đề 5/72 ký tự"));
    app.send("\r");
    let frame = app.wait("the commit menu", |f| shows(f, "COMMIT · chưa stage gì"));
    assert!(shows(&frame, "Stage tất cả rồi Commit & Push"), "{}", lines(&frame).join("\n"));
    app.send("\x1b[B");
    app.send("\r");
    let frame = app.wait("the commit and push preview", |f| f["confirm"] == true && shows(f, "COMMIT & PUSH"));
    assert!(shows(&frame, "b.txt") && shows(&frame, "Sau khi commit thành công, push commit mới:"), "{}", lines(&frame).join("\n"));
    assert_eq!(
        git(&fixture.seed, &["ls-remote", "origin", "dev"]).split('\t').next().unwrap(),
        git(root, &["rev-parse", "HEAD"]),
        "nothing is written before y"
    );
    app.send("y");
    app.wait("the result", |f| shows(f, "Đã commit và push dev → origin"));
    assert_eq!(git(root, &["log", "-1", "--format=%s"]), "Add b");
    assert_eq!(git(&fixture.seed, &["ls-remote", "origin", "dev"]).split('\t').next().unwrap(), git(root, &["rev-parse", "HEAD"]));
    app.send("1");
    assert_eq!(app.quit(), 0);
}

#[test]
fn the_stash_tab_and_workers_in_settings() {
    let fixture = Remote::new("stash-tab");
    let root = &fixture.root;
    std::fs::write(root.join("note.txt"), "later\n").unwrap();
    git(root, &["stash", "push", "-q", "--include-untracked", "-m", "hello"]);
    let mut app = fixture.start();
    let frame = app.wait("the tabs", |f| shows(f, "3 Stash"));
    assert!(shows(&frame, "4 Tag") && shows(&frame, "5 Logs") && shows(&frame, "6 Settings") && !shows(&frame, "Workers"), "{}", lines(&frame)[1]);
    app.send("3");
    let frame = app.wait("the Stash tab", |f| f["page"] == "stash" && shows(f, "stash@{0} · hello · 1 file"));
    assert!(shows(&frame, "Nhánh lúc lưu: dev"), "{}", lines(&frame).join("\n"));
    // A main page: Esc stays.
    app.send("\x1b");
    app.send("j");
    let frame = app.wait("the Stash tab after Esc", |f| f["page"] == "stash" && !f["busy"].as_bool().unwrap_or(true));
    assert_eq!(frame["view"], "inspect");
    // The workers live in Settings now.
    app.send("6");
    let frame = app.wait("Settings", |f| f["view"] == "settings" && shows(f, "WORKER 1") && shows(f, "JOB QUEUE"));
    assert!(shows(&frame, "IDLE") || shows(&frame, "BUSY"), "{}", lines(&frame).join("\n"));
    // w in the Workspace opens Settings too: no worker page of its own.
    app.send("1");
    app.wait("the Workspace", |f| f["view"] == "workspace");
    app.send("w");
    app.wait("Settings from w", |f| f["view"] == "settings" && shows(f, "WORKER 1"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn quick_stash_and_the_apply_forecast() {
    let fixture = Remote::new("quick-stash");
    let root = &fixture.root;
    // A stash holding a.txt, then a.txt changed again: applying it may conflict.
    std::fs::write(root.join("a.txt"), "stashed\n").unwrap();
    git(root, &["stash", "push", "-q", "-m", "hello"]);
    std::fs::write(root.join("a.txt"), "again\n").unwrap();
    std::fs::write(root.join("new.txt"), "new\n").unwrap();
    let mut app = App::start_with(&fixture.config, &fixture.dir.0, &[("KAPYGIT_ICONS", "unicode")]);
    app.wait("the repo", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "repo"));
    app.send("3");
    let frame = app.wait("the forecast", |f| f["page"] == "stash" && shows(f, "1 file đang sửa cũng có trong stash"));
    assert!(row(&frame, "hello").contains("⚠") && row(&frame, "hello").contains("vừa xong · 1f"), "{}", row(&frame, "hello"));
    assert!(shows(&frame, "Lưu trên nhánh đang mở (dev)"), "{}", lines(&frame).join("\n"));
    // s: every change, new files included, under a name that says where and what; one confirmation.
    app.send("s");
    let frame = app.wait("the quick stash preview", |f| f["confirm"] == true && shows(f, "Tên stash: WIP dev: a.txt, new.txt"));
    assert_eq!(git(root, &["stash", "list"]).lines().count(), 1, "nothing is written before y");
    assert!(shows(&frame, "Stash"), "{}", lines(&frame).join("\n"));
    app.send("y");
    let frame = app.wait("the new stash", |f| shows(f, "WIP dev: a.txt, new.txt") && f["confirm"] != true && !f["busy"].as_bool().unwrap_or(true));
    assert_eq!(git(root, &["status", "--porcelain"]), "", "the work tree is clean");
    assert_eq!(git(root, &["stash", "list"]).lines().count(), 2);
    // The new stash is first and the work tree no longer touches either: both are safe now.
    assert!(shows(&frame, "An toàn: working tree không sửa file nào của stash"), "{}", lines(&frame).join("\n"));
    // K in the Workspace with nothing to commit says so instead of a prompt.
    app.send("1");
    app.wait("the Workspace", |f| f["view"] == "workspace");
    app.send("K");
    app.wait("the clean notice", |f| shows(f, "không có gì để commit"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn quick_commit_from_the_workspace_suggests_a_subject() {
    let fixture = Remote::new("quick-commit");
    let root = &fixture.root;
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/guide.md"), "# Guide\n").unwrap();
    git(root, &["add", "docs/guide.md"]);
    std::fs::write(root.join("a.txt"), "left out\n").unwrap();
    let mut app = fixture.start();
    app.send("K");
    let frame = app.wait("the commit prompt", |f| f["prompt"] == "commit-message" && shows(f, "↑ gợi ý: docs: add guide.md"));
    assert!(
        shows(&frame, "SẼ COMMIT") && shows(&frame, "A docs/guide.md") && shows(&frame, "1 thay đổi chưa stage không vào commit này"),
        "{}",
        lines(&frame).join("\n")
    );
    app.send("\x1b[A");
    app.wait("the suggestion in the field", |f| shows(f, "Tiêu đề 18/72 ký tự"));
    app.send("\r");
    app.wait("the commit menu", |f| shows(f, "COMMIT · đã có nội dung staged"));
    app.send("\r");
    app.wait("the commit preview", |f| f["confirm"] == true);
    app.send("y");
    app.wait("the commit", |f| {
        f["confirm"] != true && !f["busy"].as_bool().unwrap_or(true) && git(root, &["log", "-1", "--format=%s"]) == "docs: add guide.md"
    });
    // (the helper trims the leading space of " M a.txt")
    assert_eq!(git(root, &["status", "--porcelain"]), "M a.txt", "the unstaged change stays");
    assert_eq!(app.quit(), 0);
}

#[test]
fn the_tags_page_shows_versions_head_and_remotes_and_deletes_remote_tags() {
    let fixture = Remote::new("tags-page");
    let root = &fixture.root;
    git(root, &["-c", "user.name=T", "-c", "user.email=t@t", "tag", "-a", "v1.0.0", "-m", "First release"]);
    git(root, &["push", "-q", "origin", "v1.0.0"]);
    std::fs::write(root.join("c.txt"), "c\n").unwrap();
    git(root, &["add", "c.txt"]);
    git(root, &["-c", "commit.gpgsign=false", "-c", "user.name=T", "-c", "user.email=t@t", "commit", "-q", "-m", "c"]);
    git(root, &["tag", "v1.1.0"]);
    let mut app = App::start_with(&fixture.config, &fixture.dir.0, &[("KAPYGIT_ICONS", "unicode")]);
    app.wait("the repo", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "repo"));
    // The Tag tab.
    app.send("4");
    let frame = app.wait("the remote marks", |f| f["page"] == "tags" && shows(f, "✓ origin"));
    assert!(row(&frame, "v1.1.0").contains("← HEAD") && row(&frame, "v1.1.0").contains("chỉ local"), "{}", row(&frame, "v1.1.0"));
    assert!(shows(&frame, "2 tag · 1 chỉ local"), "{}", lines(&frame).join("\n"));
    // c: what changed since the release before.
    app.send("c");
    let frame = app.wait("the changes", |f| shows(f, "Thay đổi v1.0.0 → v1.1.0: 1 commit"));
    assert!(shows(&frame, "  c"), "{}", lines(&frame).join("\n"));
    // Tab back to the list (Esc then j at once would read as Alt+j).
    app.send("\t");
    // v1.1.0 (newest) is first: move to v1.0.0 and delete it on origin.
    app.send("j");
    app.wait("v1.0.0 selected", |f| shows(f, "◇ v1.0.0") && shows(f, "đã push, cùng đối tượng"));
    app.send("X");
    app.wait("the remote menu", |f| shows(f, "XÓA TAG v1.0.0 · chọn remote"));
    app.send("\r");
    app.wait("the confirmation", |f| f["confirm"] == true && shows(f, "XÓA TAG TRÊN REMOTE"));
    app.send("y");
    app.wait("both local now", |f| shows(f, "2 tag · 2 chỉ local"));
    assert_eq!(git(&fixture.seed, &["ls-remote", "--tags", "origin"]), "");
    assert_eq!(git(root, &["tag", "--list"]), "v1.0.0\nv1.1.0", "local tags stay");
    app.send("1");
    assert_eq!(app.quit(), 0);
}

#[test]
fn stash_tag_and_logs_switch_repositories_like_branch() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-switch-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let mut roots = Vec::new();
    for name in ["alpha", "beta"] {
        let root = dir.0.join(name);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "--initial-branch=dev"]);
        std::fs::write(root.join("a.txt"), "base\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
        std::fs::write(root.join("a.txt"), format!("{name} work\n")).unwrap();
        git(&root, &["stash", "push", "-q", "-m", &format!("{name} stash")]);
        git(&root, &["tag", &format!("{name}-v1")]);
        roots.push(root.to_string_lossy().replace('\\', "/"));
    }
    let config = dir.0.join("config.json");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{}","{}"]}}"#, roots[0], roots[1])).unwrap();
    let mut app = App::start(&config, &dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "alpha"));
    // Stash: the switcher row, then the next repository.
    app.send("3");
    app.wait("alpha's stash", |f| f["page"] == "stash" && shows(f, "REPO 1/2 · ● alpha") && shows(f, "alpha stash"));
    app.send("]");
    app.wait("beta's stash", |f| f["page"] == "stash" && shows(f, "REPO 2/2 · ● beta") && shows(f, "beta stash"));
    // The Tag tab opens on the repository chosen there; e lists them.
    app.send("4");
    app.wait("beta's tags", |f| f["page"] == "tags" && shows(f, "beta-v1"));
    app.send("e");
    app.wait("the repo list", |f| shows(f, "CHỌN REPO"));
    // Esc and [ sent together would read as the start of an escape sequence.
    app.send("\x1b");
    app.wait("the closed list", |f| f["page"] == "tags" && !shows(f, "CHỌN REPO"));
    app.send("[");
    app.wait("alpha's tags", |f| f["page"] == "tags" && shows(f, "alpha-v1"));
    // Logs: every repository first, then each one.
    app.send("5");
    app.wait("all logs", |f| f["view"] == "logs" && shows(f, "TẤT CẢ REPO"));
    app.send("]");
    app.wait("alpha's logs", |f| f["view"] == "logs" && shows(f, "REPO 1/2 · ● alpha"));
    app.send("[");
    app.wait("all logs again", |f| f["view"] == "logs" && shows(f, "TẤT CẢ REPO"));
    app.send("1");
    assert_eq!(app.quit(), 0);
}

#[test]
fn keys_keep_working_while_a_slow_disk_saves_and_the_change_is_kept() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-slow-save-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    // Every write of the configuration and of the cache takes 1.5 s.
    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode"), ("KAPYGIT_TEST_SAVE_DELAY_MS", "1500")]);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && f["view"] == "workspace");
    app.send("6");
    app.wait("Settings", |f| f["view"] == "settings" && shows(f, "Bộ icon"));
    app.send(&"j".repeat(11));
    app.wait("the icon row", |f| f["selection"]["settings"] == 11);
    app.send("\x1b[D");
    let started = Instant::now();
    // Keys pressed while the save runs: the cursor moves at once, not after the disk.
    app.send("k");
    app.wait("the cursor moved during the save", |f| f["selection"]["settings"] == 10);
    assert!(started.elapsed() < Duration::from_millis(1000), "the key waited {:?} for the disk", started.elapsed());
    app.wait("the classic set", |f| shows(f, "classic") && shows(f, "┌"));
    // Quitting right away still leaves the change on disk.
    assert_eq!(app.quit(), 0);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(saved["icons"], "classic");
}

#[test]
fn the_periodic_refresh_waits_while_the_terminal_window_is_in_the_background() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-focus-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":5,"repos":["{repo}"]}}"#)).unwrap();
    let mut app = App::start(&config, &dir.0);
    let reads = |frame: &Value| frame["statusReads"].as_u64().unwrap_or(0);
    let first = reads(&app.wait("the first status read", |f| !f["busy"].as_bool().unwrap_or(true) && f["statusReads"].as_u64().unwrap_or(0) >= 1));
    app.wait("a periodic refresh", |f| f["statusReads"].as_u64().unwrap_or(0) > first);
    // The window goes to the background: no refresh for more than a period.
    app.send("\x1b[O");
    let before = reads(&app.wait("the frame after losing focus", |_| true));
    std::thread::sleep(Duration::from_millis(6500));
    while let Ok(frame) = app.frames.try_recv() {
        app.last = Some(frame);
    }
    let during = app.last.as_ref().map(reads).unwrap_or(before);
    assert!(during <= before + 1, "refreshed in the background: {before} → {during}");
    // Back in front, the refresh that came due runs at once.
    app.send("\x1b[I");
    app.wait("a refresh after getting focus back", |f| f["statusReads"].as_u64().unwrap_or(0) > during);
    assert_eq!(app.quit(), 0);
}

#[test]
fn the_settings_theme_row_switches_and_saves_the_color_theme() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-theme-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    // Each save takes 300 ms, so presses land while earlier saves still run.
    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode"), ("KAPYGIT_TEST_SAVE_DELAY_MS", "300")]);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && f["view"] == "workspace");
    app.send("6");
    app.wait("Settings", |f| f["view"] == "settings" && shows(f, "Theme màu"));
    app.send(&"j".repeat(12));
    app.wait("the theme row", |f| f["selection"]["settings"] == 12 && shows(f, "tối / sáng"));
    // Right goes to the next theme, left back past dark to the last one, Enter forward again.
    app.send("\x1b[C");
    app.wait("the light theme", |f| shows(f, "Theme màu: sáng"));
    app.send("\x1b[D");
    app.send("\x1b[D");
    app.wait("the warm theme", |f| shows(f, "Theme màu: ấm"));
    app.send("\r");
    app.wait("back to dark", |f| shows(f, "Theme màu: tối"));
    app.send("\x1b[D");
    app.wait("the warm theme again", |f| shows(f, "Theme màu: ấm"));
    // Once the saves are done the row still shows the last choice, and the file holds it.
    app.send("\x1b[A");
    app.wait("the saves done", |f| f["selection"]["settings"] == 11);
    std::thread::sleep(Duration::from_millis(1500));
    app.send("\x1b[B");
    app.wait("the warm row", |f| f["selection"]["settings"] == 12 && shows(f, "Theme màu               ấm"));
    assert_eq!(app.quit(), 0);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(saved["theme"], "warm");
}

/// Moving the Workspace cursor quickly across repositories reads ahead (graph and stashes) only
/// for the one it stops on, and not again for a repo read moments ago. Git is counted with a
/// wrapper put first in PATH (a shell script, so Unix only).
#[cfg(unix)]
#[test]
fn a_quick_scroll_reads_ahead_only_where_the_cursor_stops() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-prefetch-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let mut roots = Vec::new();
    for name in ["alpha", "beta", "gamma"] {
        let root = dir.0.join(name);
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "--initial-branch=dev"]);
        std::fs::write(root.join("a.txt"), "base\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
        roots.push(root.to_string_lossy().into_owned());
    }
    let real_git = std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|p| p.join("git")).find(|p| p.is_file())).expect("git in PATH");
    let wrap = dir.0.join("wrap");
    std::fs::create_dir_all(&wrap).unwrap();
    let log = dir.0.join("git.log");
    std::fs::write(&log, "").unwrap();
    std::fs::write(wrap.join("git"), format!("#!/bin/sh\necho \"${{PWD##*/}}\t$1 $2\" >> '{}'\nexec '{}' \"$@\"\n", log.display(), real_git.display()))
        .unwrap();
    std::fs::set_permissions(wrap.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", wrap.display(), std::env::var("PATH").unwrap());
    let config = dir.0.join("config.json");
    let repos = roots.iter().map(|r| format!("\"{r}\"")).collect::<Vec<_>>().join(",");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":[{repos}]}}"#)).unwrap();

    let mut app = App::start_with(&config, &dir.0, &[("PATH", &path)]);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "gamma"));
    // The first repo is read ahead once the cursor has rested on it.
    std::thread::sleep(Duration::from_millis(1500));
    let stash_reads =
        |name: &str| std::fs::read_to_string(&log).unwrap().lines().filter(|l| l.starts_with(&format!("{name}\t")) && l.ends_with("stash list")).count();
    assert!(stash_reads("alpha") > 0, "alpha was not read ahead:\n{}", std::fs::read_to_string(&log).unwrap());
    let alpha_before = stash_reads("alpha");
    // Down to gamma and back to alpha, many times over, faster than the cursor settles.
    for key in "jjkk".repeat(20).chars() {
        app.send(&key.to_string());
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(1500));
    // beta and gamma were only passed over; alpha, where it stopped, was read moments ago.
    assert_eq!(stash_reads("beta"), 0, "{}", std::fs::read_to_string(&log).unwrap());
    assert_eq!(stash_reads("gamma"), 0, "{}", std::fs::read_to_string(&log).unwrap());
    assert_eq!(stash_reads("alpha"), alpha_before, "{}", std::fs::read_to_string(&log).unwrap());
    assert_eq!(app.quit(), 0);
}

#[test]
fn space_checks_out_a_branch_and_d_discards_into_a_stash() {
    let fixture = Remote::new("checkout-discard");
    let root = &fixture.root;
    git(root, &["branch", "topic"]);
    let mut app = fixture.start();
    app.send("2");
    app.wait("the Branch page", |f| f["view"] == "graph" && !f["busy"].as_bool().unwrap_or(true) && shows(f, "topic"));
    app.send("\x1b[B");
    app.wait("the dev row", |f| row(f, "L/R dev").contains('›'));
    app.send("\x1b[B");
    app.wait("the topic row", |f| row(f, "L topic").contains('›'));
    app.send(" ");
    let frame = app.wait("the checkout preview", |f| f["confirm"] == true && shows(f, "Chuyển sang: topic"));
    assert_eq!(git(root, &["branch", "--show-current"]), "dev", "nothing is written before y: {}", lines(&frame).join("\n"));
    app.send("y");
    app.wait("the checkout result", |f| f["confirm"] != true && !f["busy"].as_bool().unwrap_or(true) && shows(f, "Hoàn tất"));
    assert_eq!(git(root, &["branch", "--show-current"]), "topic");
    // d in the working tree: the change goes into a stash, the file back to HEAD.
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    app.send("z");
    app.wait("the working tree", |f| f["view"] == "inspect" && shows(f, "a.txt"));
    app.send("d");
    let frame = app.wait("the discard preview", |f| f["confirm"] == true && shows(f, "Kapybara Git: discarded changes"));
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "changed\n", "nothing is written before y: {}", lines(&frame).join("\n"));
    app.send("y");
    app.wait("the discard result", |f| f["confirm"] != true && !f["busy"].as_bool().unwrap_or(true) && shows(f, "Hoàn tất"));
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "base\n");
    assert_eq!(git(root, &["stash", "list", "--format=%gs"]), "On topic: Kapybara Git: discarded changes");
    app.send("1");
    assert_eq!(app.quit(), 0);
}

#[test]
fn enter_on_a_branch_keeps_the_whole_graph_and_m_merges_it_behind_an_enter_confirmation() {
    let fixture = Remote::new("branch-merge");
    let root = &fixture.root;
    let commit = |message: &str| {
        std::fs::write(root.join(format!("{message}.txt")), message).unwrap();
        git(root, &["add", "."]);
        git(root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", message]);
    };
    git(root, &["checkout", "-q", "-b", "feature-x"]);
    commit("alpha");
    git(root, &["checkout", "-q", "dev"]);
    commit("beta");
    let mut app = fixture.start();
    app.send("2");
    app.wait("the Branch page", |f| f["view"] == "graph" && !f["busy"].as_bool().unwrap_or(true) && shows(f, "L feature-x"));
    app.send("\x1b[B");
    app.wait("the dev row", |f| row(f, "L dev").contains('›'));
    app.send("\x1b[B");
    app.wait("the feature-x row", |f| row(f, "L feature-x").contains('›'));
    // Enter goes to the branch tip; the commits of other branches stay in the graph.
    app.send("\r");
    let frame = app.wait("the tip of feature-x", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "feature-x: commit mới nhất"));
    assert!(shows(&frame, "beta") && shows(&frame, "alpha"), "the whole graph stays: {}", lines(&frame).join("\n"));
    // M from the branch column offers the merge into the current branch.
    app.send("\t");
    app.send("M");
    app.wait("the workflow menu", |f| shows(f, "Merge feature-x vào dev (branch hiện tại)"));
    app.send("\r");
    let frame = app.wait("the merge preview", |f| f["confirm"] == true && shows(f, "Enter / y"));
    // An Enter at once (a double press) does not agree; a later one does.
    app.send("\r");
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(!git(root, &["log", "--format=%s", "dev"]).contains("alpha"), "nothing is merged before the confirmation: {}", lines(&frame).join("\n"));
    app.send("\r");
    app.wait("the merge result", |f| f["confirm"] != true && !f["busy"].as_bool().unwrap_or(true) && shows(f, "Hoàn tất"));
    assert!(git(root, &["log", "--format=%s", "dev"]).contains("alpha"));
    assert_eq!(git(root, &["branch", "--show-current"]), "dev");
    assert_eq!(app.quit(), 0);
}

#[test]
fn activity_click_opens_logs_and_stash_tag_settings_chrome_stay_aligned() {
    let fixture = Remote::new("tui-audit");
    let root = &fixture.root;
    git(root, &["tag", "-a", "v1.0.0", "-m", "First"]);
    std::fs::write(root.join("a.txt"), "wip\n").unwrap();
    git(root, &["stash", "push", "-q", "-m", "wip stash"]);

    let mut app = App::start_with(&fixture.config, &fixture.dir.0, &[("KAPYGIT_TEST_COLS", "100"), ("KAPYGIT_TEST_ROWS", "30"), ("KAPYGIT_ICONS", "unicode")]);
    let ws = app.wait("the Workspace with Activity", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "HOẠT ĐỘNG GẦN ĐÂY"));
    // Clicking the Activity panel opens Logs (5), not Stash (3).
    let act_y = lines(&ws).iter().position(|line| line.contains("HOẠT ĐỘNG GẦN ĐÂY")).expect("Activity row");
    app.send(&format!("\x1b[<0;10;{}M", act_y + 2));
    app.wait("Logs from Activity click", |f| f["page"] == "logs" && !f["busy"].as_bool().unwrap_or(true));

    // Stash main tab: clean breadcrumb, no misleading Esc at focus 0, Esc danh sách at focus 1.
    app.send("3");
    let stash = app.wait("the Stash tab", |f| f["page"] == "stash" && !f["busy"].as_bool().unwrap_or(true) && shows(f, "wip stash"));
    assert!(!shows(&stash, "› STASH"), "breadcrumb should not repeat STASH:\n{}", lines(&stash).join("\n"));
    assert!(!shows(&stash, "Esc  quay lại"), "main tab should not show Esc quay lại at focus 0:\n{}", lines(&stash).join("\n"));
    app.send("\t");
    let stash_detail = app.wait("Stash detail focus", |f| f["selection"]["inspectFocus"] == 1 && shows(f, "Esc  danh sách"));
    assert!(shows(&stash_detail, "Esc  danh sách"));

    // Clicking the status bar's latest log entry on Stash opens Logs (5).
    let status_y = lines(&stash_detail).iter().position(|line| line.contains("Sẵn sàng")).expect("status row");
    app.send(&format!("\x1b[<0;10;{}M", status_y + 1));
    app.wait("Logs from status bar click", |f| f["page"] == "logs" && !f["busy"].as_bool().unwrap_or(true));

    // Tag main tab: clean breadcrumb and bounded preview scrolling.
    app.send("4");
    let tags = app.wait("the Tag tab", |f| f["page"] == "tags" && !f["busy"].as_bool().unwrap_or(true) && shows(f, "v1.0.0"));
    assert!(!shows(&tags, "› TAGS"), "breadcrumb should not repeat TAGS:\n{}", lines(&tags).join("\n"));
    assert!(!shows(&tags, "Esc  quay lại"), "main tab should not show Esc quay lại at focus 0:\n{}", lines(&tags).join("\n"));
    app.send("\t");
    app.wait("Tag detail focus", |f| f["selection"]["inspectFocus"] == 1);
    app.send(&"\x1b[B".repeat(40));
    let scrolled = app.wait("clamped Tag detail", |f| f["selection"]["inspectOffset"].as_u64().unwrap_or(0) > 0);
    assert!(scrolled["selection"]["inspectOffset"].as_u64().unwrap() < 30, "offset was not clamped: {:?}", scrolled["selection"]);

    // Settings at 100x30 keeps its footer visible instead of clipping it.
    app.send("6");
    let settings = app.wait("Settings at 100x30", |f| f["page"] == "settings" && !f["busy"].as_bool().unwrap_or(true));
    assert!(shows(&settings, "Tự lưu cấu hình ứng dụng và ngữ cảnh từng repo."), "{}", lines(&settings).join("\n"));
    assert_eq!(app.quit(), 0);
}

#[test]
fn tag_tab_create_and_push_return_to_tags_and_branch_help_filters() {
    let fixture = Remote::new("tags-ux");
    let mut app = App::start(&fixture.config, &fixture.dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "repo"));

    // Create a tag from the Tags tab: must stay on Tags with the new tag shown.
    app.send("4");
    app.wait("the Tags tab", |f| f["page"] == "tags" && !f["busy"].as_bool().unwrap_or(true));
    app.send("n");
    app.wait("tag name prompt", |f| f["prompt"] == "tag-name");
    app.send("v2.0.0\r");
    app.wait("tag message prompt", |f| f["prompt"] == "tag-message");
    app.send("\r");
    app.wait("tag create confirmation", |f| f["confirm"] == true && shows(f, "v2.0.0"));
    app.send("y");
    let tags = app
        .wait("Tags tab after creating v2.0.0", |f| f["page"] == "tags" && f["confirm"] != true && !f["busy"].as_bool().unwrap_or(true) && shows(f, "v2.0.0"));
    assert_eq!(tags["page"], "tags");

    // Push the tag from the Tags tab: must return to Tags, not the remote picker menu.
    app.send("p");
    app.wait("push tag remote menu", |f| f["view"] == "menu" && shows(f, "origin"));
    app.send("\r");
    app.wait("push tag confirmation", |f| f["confirm"] == true && shows(f, "PUSH TAG"));
    app.send("y");
    let after_push = app.wait("Tags tab after pushing v2.0.0", |f| f["page"] == "tags" && f["confirm"] != true && !f["busy"].as_bool().unwrap_or(true));
    assert_eq!(after_push["view"], "inspect");

    // Branch help modal (`?`) supports live filtering as the user types.
    app.send("2");
    app.wait("the Branch tab", |f| f["view"] == "graph" && !f["busy"].as_bool().unwrap_or(true));
    app.send("?");
    app.wait("Branch help modal", |f| f["view"] == "dialog" && shows(f, "Gõ để lọc phím tắt"));
    app.send("1–6");
    let filtered = app.wait("filtered Branch help", |f| f["view"] == "dialog" && shows(f, "Chọn 1–6 hoặc click tab"));
    assert!(shows(&filtered, "/ 1–6|"), "{}", lines(&filtered).join("\n"));
    app.send("\x1b");
    app.wait("closed help", |f| f["view"] == "graph");
    assert_eq!(app.quit(), 0);
}

#[test]
fn workspace_filter_protects_hidden_repos_and_tab_two_survives_remapping() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-filter-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let clean = dir.0.join("alpha-clean");
    let dirty = dir.0.join("beta-dirty");
    for repo in [&clean, &dirty] {
        std::fs::create_dir_all(repo).unwrap();
        git(repo, &["init", "-q", "--initial-branch=dev"]);
        std::fs::write(repo.join("a.txt"), "base\n").unwrap();
        git(repo, &["add", "a.txt"]);
        git(repo, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    }
    std::fs::write(dirty.join("untracked.txt"), "dirty\n").unwrap();
    let config = dir.0.join("config.json");
    let r1 = clean.to_string_lossy().replace('\\', "/");
    let r2 = dirty.to_string_lossy().replace('\\', "/");
    // Remap repo.graph from `g` to `;` so `g` is unbound on Workspace.
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{r1}","{r2}"],"keybindings":{{"repo.graph":";"}}}}"#))
        .unwrap();

    let mut app = App::start(&config, &dir.0);
    app.wait("both repos loaded", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "alpha-clean") && shows(f, "beta-dirty"));

    // Pressing `2` must still open Branch even when `repo.graph` was remapped away from `g`.
    app.send("2");
    app.wait("Branch opened via tab 2 despite remap", |f| f["view"] == "graph" && !f["busy"].as_bool().unwrap_or(true));
    app.send("1");
    app.wait("back on Workspace", |f| f["view"] == "workspace");

    // Cycle filter to Attention (`V`): only beta-dirty is visible. Pressing `v` toggles only visible repos.
    app.send("V");
    app.wait("Attention filter", |f| shows(f, "REPOSITORIES · cần chú ý 1/2") && shows(f, "beta-dirty"));
    // Both repos started checked; pressing `v` unchecks only beta-dirty (leaving alpha-clean checked = 1 chọn).
    app.send("v");
    let after_v = app.wait("only visible repo toggled", |f| shows(f, "1 chọn"));
    assert!(shows(&after_v, "1 chọn"), "{}", lines(&after_v).join("\n"));

    // Cycle filter from Attention -> Changes -> Errors (0 repos match).
    app.send("VV");
    app.wait("Errors filter with 0 repos", |f| shows(f, "REPOSITORIES · lỗi / offline 0/2"));
    // Pressing `x` on an empty filtered list must NOT open the remove-repo dialog for a hidden repo.
    app.send("x");
    app.send("5");
    app.wait("Logs opened without a remove dialog appearing", |f| f["page"] == "logs" && f["confirm"] != true);
    assert_eq!(app.quit(), 0);
}

#[test]
fn a_new_version_shows_in_the_header_and_installs_from_settings() {
    use support::{NEW, Release, version_of};
    let release = Release::new("tui");
    let exe = release.download_install();
    let start = || {
        let shared = ALONE.read().unwrap_or_else(|poison| poison.into_inner());
        let mut program = Command::new(&exe);
        release.prepare(&mut program);
        let mut app = App::spawn_program(program, &release.config, &release.dir, &[]);
        app._shared = Some(shared);
        app
    };
    // The daily check runs by itself: the mark in the header, and a line that says where to go.
    let mut app = start();
    let frame = app.wait("the header mark", |f| shows(f, &format!("↑ {NEW}")) && shows(f, "nhấn U để cập nhật"));
    assert!(lines(&frame)[0].contains(&format!("v{} ↑ {NEW}", env!("CARGO_PKG_VERSION"))), "{}", lines(&frame)[0]);

    // The version row: ← turns the daily check off.
    app.send("6");
    app.wait("Settings", |f| f["view"] == "settings" && shows(f, "Phiên bản") && shows(f, "tự kiểm tra BẬT"));
    app.send(&"j".repeat(20));
    app.wait("the last row", |f| f["selection"]["settings"] == 13);
    app.send("\x1b[D");
    app.wait("the check off", |f| shows(f, "tự kiểm tra TẮT"));
    app.send("\x1b[C");
    app.wait("the check on", |f| shows(f, "tự kiểm tra BẬT"));

    // U checks again and shows what will happen; Esc changes nothing.
    app.send("U");
    app.wait("the offer", |f| shows(f, "SHA-256") && shows(f, "file tải từ GitHub Releases"));
    app.send("\x1b");
    app.wait("the offer closed", |f| !shows(f, "SHA-256") && f["busy"] == false);
    assert_eq!(version_of(&exe), env!("CARGO_PKG_VERSION"));

    app.send("U");
    app.wait("the offer again", |f| shows(f, "SHA-256"));
    app.send("y");
    app.wait("the update done", |f| shows(f, "ĐÃ CẬP NHẬT") && f["busy"] == false);
    assert_eq!(version_of(&exe), NEW);
    app.send("\x1b");
    let frame = app.wait("the row says so", |f| !shows(f, "ĐÃ CẬP NHẬT") && shows(f, "đã cài") && shows(f, NEW));
    assert!(lines(&frame)[0].contains("sau khi mở lại"), "{}", lines(&frame)[0]);
    assert_eq!(app.quit(), 0);
}

#[test]
fn a_copy_built_from_source_gets_the_command_and_a_saved_check_is_not_repeated() {
    use support::{NEW, Release};
    let release = Release::new("source");
    let start = || {
        let shared = ALONE.read().unwrap_or_else(|poison| poison.into_inner());
        let mut program = Command::new(env!("CARGO_BIN_EXE_kapygit"));
        release.prepare(&mut program);
        let mut app = App::spawn_program(program, &release.config, &release.dir, &[]);
        app._shared = Some(shared);
        app
    };
    let mut app = start();
    app.wait("the header mark", |f| shows(f, &format!("↑ {NEW}")));
    app.send("6");
    app.wait("Settings", |f| f["view"] == "settings");
    app.send("U");
    app.wait("the command", |f| shows(f, "git pull && cargo build --release") && shows(f, "Sao chép lệnh"));
    app.send("\x1b");
    app.wait("the dialog closed", |f| !shows(f, "Sao chép lệnh"));
    assert_eq!(app.quit(), 0);

    // The next start within a day knows it from the saved check: the source is gone by now.
    std::fs::remove_dir_all(&release.source).unwrap();
    let mut app = start();
    app.wait("the saved mark", |f| shows(f, &format!("↑ {NEW}")));
    assert_eq!(app.quit(), 0);
}

/// A repository whose remote `origin` is `url`.
#[cfg(unix)]
fn repository_with_remote(root: &Path, url: &str) {
    std::fs::create_dir_all(root).unwrap();
    git(root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(root, &["add", "a.txt"]);
    git(root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    git(root, &["remote", "add", "origin", url]);
    git(root, &["config", "protocol.ext.allow", "always"]);
}

#[cfg(unix)]
#[test]
fn a_slow_fetch_shows_how_far_it_is_stops_with_esc_and_does_not_hold_the_exit() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-stop-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let (bare, fast, slow) = (dir.0.join("bare.git"), dir.0.join("fast"), dir.0.join("slow"));
    std::fs::create_dir_all(&dir.0).unwrap();
    git(&dir.0, &["init", "-q", "--bare", bare.to_str().unwrap()]);
    repository_with_remote(&fast, bare.to_str().unwrap());
    // This remote takes the connection and never answers.
    repository_with_remote(&slow, "ext::sleep 60");
    let config = dir.0.join("config.json");
    let repos = format!("\"{}\",\"{}\"", fast.display(), slow.display());
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":[{repos}]}}"#)).unwrap();

    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode")]);
    // The connection check of `slow` is still waiting: nothing else waits for it.
    app.wait("both repositories", |f| shows(f, "Sẵn sàng") && !shows(f, "đang đọc trạng thái"));
    app.send("F");
    let frame = app.wait("one of two repositories fetched", |f| shows(f, "Fetch all") && shows(f, "1/2") && shows(f, "đang fetch"));
    let status = row(&frame, "Fetch all");
    assert!(status.contains("slow") && status.trim_end().ends_with("Esc dừng"), "{status}");
    assert!(shows(&frame, "xong"), "{}", lines(&frame).join("\n"));
    // A key that has to wait says so and leaves the progress in place.
    app.send("m");
    let frame = app.wait("the ignored key", |f| shows(f, "chưa nhận phím m"));
    assert!(row(&frame, "Fetch all").contains("1/2"), "{}", lines(&frame).join("\n"));
    let asked = Instant::now();
    app.send("\x1b");
    app.wait("the stopped fetch", |f| shows(f, "■ Đã dừng: Fetch all · 1/2 repo đã xong"));
    assert!(asked.elapsed() < Duration::from_secs(5), "stopped after {:?}", asked.elapsed());
    // Usable at once, and leaving does not wait for the remote that never answers.
    app.send("2");
    app.wait("the Branch page", |f| f["view"] == "graph" && shows(f, "base"));
    let left = Instant::now();
    assert_eq!(app.quit(), 0);
    assert!(left.elapsed() < Duration::from_secs(5), "left after {:?}", left.elapsed());
}

#[cfg(unix)]
#[test]
fn a_page_says_it_is_reading_until_git_answers_whatever_key_is_pressed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-loading-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let root = dir.0.join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "the only commit"]);
    std::fs::write(root.join("a.txt"), "stashed\n").unwrap();
    git(&root, &["stash", "push", "-q", "-m", "the only stash"]);
    // A Git that takes its time, as on Windows with a virus scanner.
    let bin = dir.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let real = Command::new("sh").args(["-c", "command -v git"]).output().unwrap();
    let real = String::from_utf8_lossy(&real.stdout).trim().to_string();
    std::fs::write(bin.join("git"), format!("#!/bin/sh\nsleep 0.4\nexec '{real}' \"$@\"\n")).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let config = dir.0.join("config.json");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{}"]}}"#, root.display())).unwrap();

    let mut app = App::start_with(&config, &dir.0, &[("KAPYGIT_ICONS", "unicode"), ("PATH", &path)]);
    // Page keys work while the repositories are still being read.
    app.wait("the first frames", |f| shows(f, "Đọc trạng thái repo"));
    app.send("2");
    app.wait("the graph being read", |f| f["view"] == "graph" && shows(f, "Đang đọc lịch sử commit") && shows(f, "Đọc Git graph · repo"));
    app.send("\tjk");
    // Until the commits are there, every frame says they are being read, never that there are none.
    app.wait("the commits", |f| {
        assert!(!shows(f, "Repo chưa có commit") && !shows(f, "0 commit"), "{}", lines(f).join("\n"));
        let done = shows(f, "the only commit");
        assert!(done || shows(f, "Đang đọc lịch sử commit"), "{}", lines(f).join("\n"));
        done
    });
    app.send("3");
    app.wait("the stashes being read", |f| shows(f, "Đang đọc stash"));
    app.send("j");
    app.wait("the stash", |f| {
        assert!(!shows(f, "Chưa có stash nào") && !shows(f, "Không có mục phù hợp"), "{}", lines(f).join("\n"));
        shows(f, "the only stash")
    });
    assert_eq!(app.quit(), 0);
}

#[test]
fn a_finished_fetch_says_so_on_the_status_line() {
    let dir = Temp(std::env::temp_dir().join(format!("kapygit-driver-fetched-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let (bare, root) = (dir.0.join("bare.git"), dir.0.join("repo"));
    std::fs::create_dir_all(&root).unwrap();
    git(&dir.0, &["init", "-q", "--bare", bare.to_str().unwrap()]);
    git(&root, &["init", "-q", "--initial-branch=dev"]);
    std::fs::write(root.join("a.txt"), "base\n").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    git(&root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&root, &["push", "-q", "-u", "origin", "dev"]);
    let config = dir.0.join("config.json");
    let repo = root.to_string_lossy().replace('\\', "/");
    std::fs::write(&config, format!(r#"{{"version":1,"target":"dev","refreshSeconds":0,"repos":["{repo}"]}}"#)).unwrap();

    let mut app = App::start(&config, &dir.0);
    app.wait("the Workspace", |f| !f["busy"].as_bool().unwrap_or(true) && shows(f, "online"));
    app.send("F");
    app.wait("the result", |f| shows(f, "✓ Đã fetch 1 repo"));
    app.send("f");
    app.wait("the synced repository", |f| shows(f, "✓ Đã đồng bộ repo"));
    assert_eq!(app.quit(), 0);
}
