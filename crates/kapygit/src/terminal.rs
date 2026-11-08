//! The terminal: raw mode, the alternate screen, mouse and paste reporting, handing the
//! terminal to an external program, and reading stdin on its own thread.

use crate::LoopEvent;
use crate::app::Shared;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

pub const MOUSE_ON: &str = "\x1b[?1000h\x1b[?1006h";
pub const MOUSE_OFF: &str = "\x1b[?1006l\x1b[?1000l";
pub const PASTE_ON: &str = "\x1b[?2004h";
pub const PASTE_OFF: &str = "\x1b[?2004l";

/// While set, the stdin thread leaves input to the external program.
static PAUSED: AtomicBool = AtomicBool::new(false);
/// Set by the stdin thread once it has seen [`PAUSED`] and stopped reading.
static PAUSE_SEEN: AtomicBool = AtomicBool::new(false);

/// Stops the stdin thread and waits until it is no longer reading, so bytes typed for the
/// external program are not taken by the TUI.
fn pause_reader() {
    PAUSE_SEEN.store(false, Ordering::SeqCst);
    PAUSED.store(true, Ordering::SeqCst);
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
    while !PAUSE_SEEN.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

pub fn write_plain(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

pub fn write_line(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

/// Whether stdin and stdout are a terminal, asked once before the stdin thread starts.
///
/// On Windows, asking about a synchronous pipe handle (`is_terminal` reads its file name) waits
/// for a `ReadFile` another thread has pending on it. With piped input the stdin thread is
/// always in such a read, so asking again at exit would hang until the next key arrives.
pub fn is_tty() -> bool {
    use std::io::IsTerminal;
    static TTY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TTY.get_or_init(|| std::io::stdin().is_terminal() && std::io::stdout().is_terminal())
}

pub fn enter(test_driver: bool, mouse: bool) {
    if is_tty() {
        let _ = crossterm::terminal::enable_raw_mode();
    }
    if !test_driver {
        write_plain(&format!("\x1b[?1049h\x1b[?25l\x1b[2J{PASTE_ON}{}", if mouse { MOUSE_ON } else { MOUSE_OFF }));
        crate::crash::terminal_active(true);
    }
}

pub fn mouse_mode(app: &Shared, on: bool) {
    if !app.test_driver {
        write_plain(if on { MOUSE_ON } else { MOUSE_OFF });
    }
}

/// Gives the terminal to an external program.
pub fn suspend(app: &Shared) {
    pause_reader();
    crate::crash::terminal_active(false);
    if is_tty() {
        let _ = crossterm::terminal::disable_raw_mode();
    }
    if !app.test_driver {
        write_plain(&format!("{PASTE_OFF}{MOUSE_OFF}\x1b[?1049l\x1b[?25h"));
    }
}

/// Takes the terminal back after an external program.
pub fn resume(app: &Shared) {
    if is_tty() {
        let _ = crossterm::terminal::enable_raw_mode();
    }
    if !app.test_driver {
        let mouse = app.s.borrow().config.mouse_enabled != Some(false);
        write_plain(&format!("\x1b[?1049h\x1b[?25l{PASTE_ON}{}", if mouse { MOUSE_ON } else { MOUSE_OFF }));
        crate::crash::terminal_active(true);
    }
    app.terminal.borrow_mut().reset();
    PAUSED.store(false, Ordering::SeqCst);
}

pub fn cleanup(app: &Shared) {
    {
        let mut s = app.s.borrow_mut();
        if s.exiting {
            return;
        }
        s.exiting = true;
    }
    crate::crash::terminal_active(false);
    if is_tty() {
        let _ = crossterm::terminal::disable_raw_mode();
    }
    if app.test_driver {
        write_line(&serde_json::json!({"type": "exit"}).to_string());
    } else {
        write_plain(&format!("{PASTE_OFF}{MOUSE_OFF}\x1b[0m\x1b[?25h\x1b[?1049l"));
    }
}

/// The terminal size, or `KAPYGIT_TEST_COLS`/`ROWS` (default 100 × 30) without one.
pub fn size(test_driver: bool) -> (usize, usize) {
    let env = |name: &str, fallback: usize| std::env::var(name).ok().and_then(|v| v.parse().ok()).filter(|v| *v > 0).unwrap_or(fallback);
    if !test_driver && let Ok((cols, rows)) = crossterm::terminal::size() {
        return (cols as usize, rows as usize);
    }
    (env("KAPYGIT_TEST_COLS", 100), env("KAPYGIT_TEST_ROWS", 30))
}

#[cfg(unix)]
fn readable(timeout_ms: i32) -> bool {
    let mut descriptor = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd for stdin, read-only.
    unsafe { libc::poll(&mut descriptor, 1, timeout_ms) > 0 }
}
#[cfg(not(unix))]
fn readable(_timeout_ms: i32) -> bool {
    true
}

/// Reads stdin bytes on a thread; pauses while an external program owns the terminal.
pub fn spawn_reader(sender: Sender<LoopEvent>) {
    std::thread::Builder::new()
        .name("kapygit-stdin".into())
        .spawn(move || {
            let mut stdin = std::io::stdin();
            let mut buffer = [0u8; 8192];
            loop {
                if PAUSED.load(Ordering::SeqCst) {
                    PAUSE_SEEN.store(true, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    continue;
                }
                if !readable(20) || PAUSED.load(Ordering::SeqCst) {
                    continue;
                }
                match stdin.read(&mut buffer) {
                    Ok(0) | Err(_) => {
                        let _ = sender.send(LoopEvent::InputClosed);
                        return;
                    }
                    Ok(read) => {
                        if sender.send(LoopEvent::Input(buffer[..read].to_vec())).is_err() {
                            return;
                        }
                    }
                }
            }
        })
        .expect("stdin thread");
}
