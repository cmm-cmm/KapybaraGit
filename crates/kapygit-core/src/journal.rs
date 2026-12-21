//! Persistent activity log: JSONL records next to the configuration, written in batches by a
//! background thread, rotated across three files and bounded in memory.

use crate::t;
use crate::text::clean;
use crate::time::{now_iso, parse_iso};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Success,
    Error,
}

/// Sessions started by `kapygit ai` / `kapygit mcp` begin with this, so the TUI can mark what an
/// AI agent did.
pub const AGENT_SESSION_PREFIX: &str = "ai-";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: String,
    pub session: String,
    pub timestamp: String,
    pub level: Level,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub message: String,
}

impl LogEntry {
    /// Written by an AI agent session (`kapygit ai`, `kapygit mcp`).
    pub fn from_agent(&self) -> bool {
        self.session.starts_with(AGENT_SESSION_PREFIX)
    }
}

#[derive(Clone, Debug, Default)]
pub struct LogContext {
    pub level: Option<Level>,
    pub action: Option<String>,
    pub repo: Option<String>,
}
impl LogContext {
    pub fn action(action: &str) -> LogContext {
        LogContext { action: Some(action.to_string()), ..LogContext::default() }
    }
    pub fn repo(mut self, repo: &str) -> LogContext {
        self.repo = Some(repo.to_string());
        self
    }
    pub fn level(mut self, level: Level) -> LogContext {
        self.level = Some(level);
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct LogFilter {
    pub repo: Option<String>,
    pub errors_only: bool,
    pub level: Option<Level>,
    pub session: Option<String>,
    pub query: Option<String>,
}

/// `<config dir>/<config name>.logs/activity.jsonl`.
pub fn journal_path(config: &Path) -> PathBuf {
    let absolute = if config.is_absolute() { config.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(config) };
    let stem = absolute.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    absolute.parent().unwrap_or(Path::new(".")).join(format!("{stem}.logs")).join("activity.jsonl")
}

pub fn filter_entries<'a>(entries: &'a [LogEntry], filter: &LogFilter) -> Vec<&'a LogEntry> {
    let query = filter.query.as_ref().map(|query| query.to_lowercase());
    entries
        .iter()
        .filter(|entry| {
            filter.repo.as_ref().map(|repo| entry.repo.as_ref() == Some(repo)).unwrap_or(true)
                && (!filter.errors_only || entry.level == Level::Error)
                && filter.level.map(|level| entry.level == level).unwrap_or(true)
                // The bare agent prefix stands for every AI agent session.
                && filter.session.as_ref().map(|session| if session == AGENT_SESSION_PREFIX { entry.from_agent() } else { &entry.session == session }).unwrap_or(true)
                && query
                    .as_ref()
                    .map(|query| format!("{} {} {}", entry.message, entry.action, entry.repo.as_deref().unwrap_or("")).to_lowercase().contains(query))
                    .unwrap_or(true)
        })
        .collect()
}

/// A random version-4 UUID from the standard library's per-process random hash keys.
pub fn random_uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut bytes = [0u8; 16];
    for (index, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
        hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        hasher.write_usize(index);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

enum Command {
    Write(LogEntry),
    Separator(bool),
    Flush(Sender<()>),
}

/// JSONL journal with serialized background writes, bounded memory and three rotating files.
pub struct Journal {
    pub file: PathBuf,
    pub session: String,
    pub max_bytes: u64,
    pub max_entries: usize,
    pub entries: Vec<LogEntry>,
    revision: u64,
    error: Arc<Mutex<String>>,
    sender: Sender<Command>,
    /// How far [`Journal::absorb`] has read the current file.
    seen: u64,
    /// End offset after our own appends when no external write intervened, so `absorb` skips
    /// re-reading bytes this session itself wrote.
    own_end: Arc<std::sync::atomic::AtomicU64>,
}

impl Journal {
    pub fn new(file: PathBuf) -> Journal {
        Journal::with_limits(file, 2 * 1024 * 1024, 2000, None)
    }

    /// `on_write` runs on the writer thread after each written batch (for example to repaint).
    pub fn with_limits(file: PathBuf, max_bytes: u64, max_entries: usize, on_write: Option<Box<dyn Fn() + Send>>) -> Journal {
        let (sender, receiver) = channel();
        let error = Arc::new(Mutex::new(String::new()));
        let own_end = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let writer = Writer { file: file.clone(), max_bytes, separator: false, error: error.clone(), on_write, own_end: own_end.clone() };
        thread::Builder::new().name("kapygit-journal".into()).spawn(move || writer.run(receiver)).expect("journal thread");
        Journal { file, session: random_uuid(), max_bytes, max_entries, entries: Vec::new(), revision: 0, error, sender, seen: 0, own_end }
    }

    /// Changes whenever entries are loaded or appended.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The last write failure, empty when the last write succeeded.
    pub fn error(&self) -> String {
        self.error.lock().map(|error| error.clone()).unwrap_or_default()
    }

    /// Records a write failure (also used by tests and screens that show the error state).
    pub fn set_error(&self, message: &str) {
        if let Ok(mut error) = self.error.lock() {
            *error = message.to_string();
        }
    }

    /// Reads the most recent `max_entries` records from the current and rotated files.
    pub fn load(&mut self) -> crate::Result<()> {
        let mut entries: Vec<LogEntry> = Vec::new();
        let mut separator = false;
        for suffix in ["", ".1", ".2"] {
            if entries.len() >= self.max_entries {
                break;
            }
            let file = PathBuf::from(format!("{}{suffix}", self.file.display()));
            let size = match std::fs::metadata(&file) {
                Ok(info) => info.len(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            if size > self.max_bytes + 64_000 {
                return Err(crate::Error::Refused(t!("Log vượt giới hạn: {0}", file.display())));
            }
            let contents = std::fs::read_to_string(&file)?;
            if suffix.is_empty() {
                separator = !contents.is_empty() && !contents.ends_with('\n');
            }
            for line in contents.split('\n').rev() {
                if entries.len() >= self.max_entries {
                    break;
                }
                // An incomplete or corrupt record is skipped; the others are kept.
                if let Ok(mut entry) = serde_json::from_str::<LogEntry>(line)
                    && parse_iso(&entry.timestamp).is_some()
                {
                    entry.message = clean(&entry.message);
                    entries.push(entry);
                }
            }
        }
        entries.reverse();
        self.entries = entries;
        self.seen = std::fs::metadata(&self.file).map(|info| info.len()).unwrap_or(0);
        self.own_end.store(self.seen, std::sync::atomic::Ordering::SeqCst);
        self.revision += 1;
        let _ = self.sender.send(Command::Separator(separator));
        Ok(())
    }

    pub fn append(&mut self, message: &str, context: LogContext) -> LogEntry {
        let entry = LogEntry {
            id: random_uuid(),
            session: self.session.clone(),
            timestamp: now_iso(),
            level: context.level.unwrap_or(Level::Info),
            action: context.action.unwrap_or_else(|| "app".into()),
            repo: context.repo,
            message: clean(message),
        };
        self.entries.push(entry.clone());
        if self.entries.len() > self.max_entries {
            let excess = self.entries.len() - self.max_entries;
            self.entries.drain(..excess);
        }
        self.revision += 1;
        let _ = self.sender.send(Command::Write(entry.clone()));
        entry
    }

    /// Adds the entries other processes (another TUI, `kapygit ai`, `kapygit mcp`) appended to
    /// the file since the last call, in time order. Returns whether any were added. Only complete
    /// lines are read; after a rotation the new file is read from the start, skipping entries
    /// already known.
    pub fn absorb(&mut self) -> bool {
        let Ok(info) = std::fs::metadata(&self.file) else { return false };
        let length = info.len();
        let own = self.own_end.load(std::sync::atomic::Ordering::SeqCst);
        if length == own {
            self.seen = own;
            return false;
        }
        if length == self.seen {
            return false;
        }
        let start = if length < self.seen { 0 } else { self.seen };
        let Ok(mut file) = std::fs::File::open(&self.file) else { return false };
        use std::io::{Read, Seek, SeekFrom};
        if file.seek(SeekFrom::Start(start)).is_err() {
            return false;
        }
        let mut bytes = Vec::new();
        if file.take(length - start).read_to_end(&mut bytes).is_err() {
            return false;
        }
        let complete = bytes.iter().rposition(|byte| *byte == b'\n').map(|at| at + 1).unwrap_or(0);
        self.seen = start + complete as u64;
        self.own_end.store(self.seen, std::sync::atomic::Ordering::SeqCst);
        let known: std::collections::HashSet<String> = self.entries.iter().rev().take(self.max_entries).map(|entry| entry.id.clone()).collect();
        let mut added = false;
        for line in String::from_utf8_lossy(&bytes[..complete]).split('\n') {
            let Ok(mut entry) = serde_json::from_str::<LogEntry>(line) else { continue };
            if entry.session == self.session || known.contains(&entry.id) || parse_iso(&entry.timestamp).is_none() {
                continue;
            }
            entry.message = clean(&entry.message);
            // Keep time order: an entry from another process can be older than our last one.
            let at = self.entries.iter().rposition(|existing| existing.timestamp <= entry.timestamp).map(|index| index + 1).unwrap_or(0);
            self.entries.insert(at, entry);
            added = true;
        }
        if added {
            if self.entries.len() > self.max_entries {
                let excess = self.entries.len() - self.max_entries;
                self.entries.drain(..excess);
            }
            self.revision += 1;
        }
        added
    }

    pub fn filter(&self, filter: &LogFilter) -> Vec<&LogEntry> {
        filter_entries(&self.entries, filter)
    }

    /// Waits until every appended entry is on disk (or its write failed).
    pub fn flush(&self) {
        let (done, wait) = channel();
        if self.sender.send(Command::Flush(done)).is_ok() {
            let _ = wait.recv();
        }
    }
}

struct Writer {
    file: PathBuf,
    max_bytes: u64,
    /// The file ends without a newline (an interrupted write): start with one.
    separator: bool,
    error: Arc<Mutex<String>>,
    on_write: Option<Box<dyn Fn() + Send>>,
    own_end: Arc<std::sync::atomic::AtomicU64>,
}

impl Writer {
    fn run(mut self, receiver: Receiver<Command>) {
        while let Ok(command) = receiver.recv() {
            let mut batch = Vec::new();
            let mut flushes = Vec::new();
            let mut handle = |command: Command, this: &mut Writer| match command {
                Command::Write(entry) => batch.push(entry),
                Command::Separator(value) => this.separator = value,
                Command::Flush(done) => flushes.push(done),
            };
            handle(command, &mut self);
            while let Ok(more) = receiver.try_recv() {
                handle(more, &mut self);
            }
            for chunk in batch.chunks(128) {
                let result = self.write_batch(chunk);
                if let Ok(mut error) = self.error.lock() {
                    *error = match result {
                        Ok(()) => String::new(),
                        Err(failure) => {
                            self.separator = true;
                            t!("Không lưu được log: {0}", failure)
                        }
                    };
                }
                if let Some(notify) = &self.on_write {
                    notify();
                }
            }
            for done in flushes {
                let _ = done.send(());
            }
        }
    }

    fn rotate(&self) -> std::io::Result<()> {
        let name = |suffix: &str| PathBuf::from(format!("{}{suffix}", self.file.display()));
        match std::fs::remove_file(name(".2")) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        for (from, to) in [(".1", ".2"), ("", ".1")] {
            match std::fs::rename(name(from), name(to)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    fn append(&mut self, chunk: &str) -> std::io::Result<()> {
        if chunk.is_empty() {
            return Ok(());
        }
        let before = std::fs::metadata(&self.file).map(|info| info.len()).unwrap_or(0);
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&self.file)?.write_all(chunk.as_bytes())?;
        // Advance `own_end` only when nothing else appended to the file ahead of us.
        let _ = self.own_end.compare_exchange(before, before + chunk.len() as u64, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst);
        self.separator = false;
        Ok(())
    }

    fn write_batch(&mut self, entries: &[LogEntry]) -> std::io::Result<()> {
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut size = match std::fs::metadata(&self.file) {
            Ok(info) => info.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error),
        };
        let mut chunk = String::new();
        for entry in entries {
            let line = format!("{}{}\n", if self.separator && chunk.is_empty() { "\n" } else { "" }, serde_json::to_string(entry).unwrap_or_default());
            let length = line.len() as u64;
            let pending = size + chunk.len() as u64;
            if pending > 0 && pending + length > self.max_bytes {
                self.append(&chunk)?;
                chunk.clear();
                self.rotate()?;
                self.own_end.store(0, std::sync::atomic::Ordering::SeqCst);
                size = 0;
            }
            chunk.push_str(&line);
            if chunk.len() >= 64 * 1024 {
                self.append(&chunk)?;
                size += chunk.len() as u64;
                chunk.clear();
            }
        }
        self.append(&chunk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kapygit-journal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn keeps_order_rotates_on_record_boundaries_and_reloads_recent_entries() {
        let dir = dir("rotate");
        let file = dir.join("activity.jsonl");
        let mut journal = Journal::with_limits(file.clone(), 600, 50, None);
        for index in 0..20 {
            journal.append(&format!("entry {index} https://u:p@host/x"), LogContext::action("test").repo("/r").level(Level::Success));
        }
        journal.flush();
        assert!(journal.error().is_empty());
        assert!(PathBuf::from(format!("{}.1", file.display())).exists());
        for suffix in ["", ".1", ".2"] {
            let path = PathBuf::from(format!("{}{suffix}", file.display()));
            if let Ok(text) = std::fs::read_to_string(&path) {
                assert!(text.lines().all(|line| serde_json::from_str::<LogEntry>(line).is_ok()), "{suffix}");
                assert!(std::fs::metadata(&path).unwrap().len() <= 600);
            }
        }
        let mut reloaded = Journal::with_limits(file.clone(), 600, 50, None);
        reloaded.load().unwrap();
        let messages: Vec<&str> = reloaded.entries.iter().map(|entry| entry.message.as_str()).collect();
        assert_eq!(messages.last(), Some(&"entry 19 https://[redacted]@host/x"));
        assert!(messages.windows(2).all(|pair| pair[0] < pair[1] || pair[0].len() < pair[1].len()));
        assert_eq!(reloaded.filter(&LogFilter { query: Some("ENTRY 19".into()), ..LogFilter::default() }).len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn entries_other_processes_append_are_absorbed_once_and_in_time_order() {
        let dir = dir("absorb");
        let file = dir.join("activity.jsonl");
        let mut tui = Journal::new(file.clone());
        tui.load().unwrap();
        tui.append("tui", LogContext::default());
        tui.flush();
        let mut agent = Journal::new(file.clone());
        agent.session = format!("{AGENT_SESSION_PREFIX}{}", agent.session);
        agent.append("agent", LogContext::action("ai.merge"));
        agent.flush();
        assert!(tui.absorb());
        assert!(!tui.absorb(), "nothing new the second time");
        let messages: Vec<&str> = tui.entries.iter().map(|entry| entry.message.as_str()).collect();
        assert_eq!(messages, ["tui", "agent"], "own entries are not read back");
        assert!(tui.entries[1].from_agent() && !tui.entries[0].from_agent());
        // Half a line is left for the next call.
        use std::io::Write;
        let mut handle = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        let line = serde_json::to_string(&LogEntry { message: "late".into(), id: "x".into(), ..tui.entries[1].clone() }).unwrap();
        handle.write_all(&line.as_bytes()[..10]).unwrap();
        assert!(!tui.absorb());
        handle.write_all(&line.as_bytes()[10..]).unwrap();
        handle.write_all(b"\n").unwrap();
        assert!(tui.absorb());
        assert_eq!(tui.entries.last().unwrap().message, "late");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_partial_last_line_is_skipped_and_followed_by_a_newline() {
        let dir = dir("partial");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("activity.jsonl");
        std::fs::write(&file, "{\"id\":\"1\",\"session\":\"s\",\"timestamp\":\"2026-01-01T00:00:00.000Z\",\"level\":\"info\",\"action\":\"a\",\"message\":\"ok\"}\n{\"id\":\"2\",\"sess").unwrap();
        let mut journal = Journal::new(file.clone());
        journal.load().unwrap();
        assert_eq!(journal.entries.len(), 1);
        journal.append("next", LogContext::default());
        journal.flush();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.ends_with("\"message\":\"next\"}\n") && text.contains("\"sess\n{"));
        assert_eq!(journal_path(&dir.join("work.json")), dir.join("work.logs").join("activity.jsonl"));
        assert_ne!(random_uuid(), random_uuid());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn absorb_skips_own_appends_while_still_reading_external_entries() {
        let dir = dir("own-end");
        let file = dir.join("activity.jsonl");
        let mut tui = Journal::new(file.clone());
        tui.load().unwrap();
        tui.append("first", LogContext::default());
        tui.append("second", LogContext::default());
        tui.flush();
        let size = std::fs::metadata(&file).unwrap().len();
        assert_eq!(tui.own_end.load(std::sync::atomic::Ordering::SeqCst), size);
        // Fast path: advances seen to own_end without re-reading own bytes.
        assert!(!tui.absorb());
        assert_eq!(tui.seen, size);
        // External write after own_end is still detected and absorbed.
        let mut agent = Journal::new(file.clone());
        agent.session = format!("{AGENT_SESSION_PREFIX}{}", agent.session);
        agent.append("from-agent", LogContext::action("ai.status"));
        agent.flush();
        assert!(tui.absorb());
        let messages: Vec<&str> = tui.entries.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["first", "second", "from-agent"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
