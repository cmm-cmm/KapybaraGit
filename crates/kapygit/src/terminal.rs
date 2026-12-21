//! The terminal: raw mode, the alternate screen, mouse and paste reporting, handing the
//! terminal to an external program, and reading stdin on its own thread.

use crate::LoopEvent;
use crate::app::Shared;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

pub const MOUSE_ON: &str = "\x1b[?1000h\x1b[?1006h";
pub const MOUSE_OFF: &str = "\x1b[?1006l\x1b[?1000l";
/// Bracketed paste, and focus reporting (mode 1004): while the terminal window is in the
/// background, the periodic refresh and auto-fetch wait ([`crate::app::flows::refresh_tick`]).
pub const PASTE_ON: &str = "\x1b[?2004h\x1b[?1004h";
pub const PASTE_OFF: &str = "\x1b[?1004l\x1b[?2004l";

/// While set, the stdin thread leaves input to the external program.
static PAUSED: AtomicBool = AtomicBool::new(false);
/// Set by the stdin thread once it has seen [`PAUSED`] and stopped reading.
static PAUSE_SEEN: AtomicBool = AtomicBool::new(false);

/// Stops the stdin thread and waits until it is no longer reading, so bytes typed for the
/// external program are not taken by the TUI.
fn pause_reader() {
    PAUSE_SEEN.store(false, Ordering::SeqCst);
    PAUSED.store(true, Ordering::SeqCst);
    #[cfg(windows)]
    console::cancel_read();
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

/// Raw input for the TUI. On Windows the console must also send virtual-terminal sequences:
/// without them it hands over plain characters only, so mouse reports ([`MOUSE_ON`]) and
/// special keys never reach the TUI. QuickEdit is switched off too, or the console keeps left
/// clicks for selecting text. [`raw_off`] puts the console back the way it was.
pub fn raw_on() {
    if is_tty() {
        #[cfg(windows)]
        console::save();
        let _ = crossterm::terminal::enable_raw_mode();
        #[cfg(windows)]
        console::virtual_terminal_input();
    }
}

pub fn raw_off() {
    if is_tty() {
        let _ = crossterm::terminal::disable_raw_mode();
        #[cfg(windows)]
        console::restore();
    }
}

#[cfg(windows)]
mod console {
    use std::sync::atomic::{AtomicU32, Ordering};

    type Handle = *mut core::ffi::c_void;
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const ENABLE_MOUSE_INPUT: u32 = 0x0010;
    const ENABLE_QUICK_EDIT_MODE: u32 = 0x0040;
    const ENABLE_EXTENDED_FLAGS: u32 = 0x0080;
    const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;
    /// The input mode before the TUI changed it; `u32::MAX` while nothing is saved.
    static SAVED: AtomicU32 = AtomicU32::new(u32::MAX);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: Handle, mode: u32) -> i32;
        fn WaitForSingleObject(handle: Handle, millis: u32) -> u32;
        fn CancelIoEx(handle: Handle, overlapped: *const core::ffi::c_void) -> i32;
    }

    const WAIT_OBJECT_0: u32 = 0;

    /// Waits up to `timeout_ms` for console input; pipes (test driver) return immediately.
    pub fn readable(timeout_ms: u32) -> bool {
        if !super::is_tty() {
            return true;
        }
        // SAFETY: the standard input handle is owned by the process.
        unsafe { WaitForSingleObject(GetStdHandle(STD_INPUT_HANDLE), timeout_ms) == WAIT_OBJECT_0 }
    }

    /// Aborts a pending synchronous console read so `pause_reader` hands stdin over cleanly.
    pub fn cancel_read() {
        if super::is_tty() {
            // SAFETY: the standard input handle is owned by the process; null cancels all I/O on it.
            unsafe { CancelIoEx(GetStdHandle(STD_INPUT_HANDLE), core::ptr::null()) };
        }
    }

    fn mode() -> Option<u32> {
        let mut mode = 0;
        // SAFETY: the standard input handle is owned by the process; `mode` is a valid out pointer.
        (unsafe { GetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), &mut mode) } != 0).then_some(mode)
    }
    fn set(mode: u32) {
        // SAFETY: the standard input handle is owned by the process.
        unsafe { SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), mode) };
    }

    /// Remembers the mode the user's console had, once (raw mode is entered again after an
    /// external program).
    pub fn save() {
        if let Some(mode) = mode() {
            let _ = SAVED.compare_exchange(u32::MAX, mode, Ordering::SeqCst, Ordering::SeqCst);
        }
    }
    pub fn virtual_terminal_input() {
        if let Some(mode) = mode() {
            set((mode | ENABLE_VIRTUAL_TERMINAL_INPUT | ENABLE_MOUSE_INPUT | ENABLE_EXTENDED_FLAGS) & !ENABLE_QUICK_EDIT_MODE);
        }
    }
    pub fn restore() {
        let saved = SAVED.load(Ordering::SeqCst);
        if saved != u32::MAX {
            // QuickEdit can only be switched back on together with the extended flag.
            set(saved | ENABLE_EXTENDED_FLAGS);
        }
    }
}

pub fn enter(test_driver: bool, mouse: bool) {
    raw_on();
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
    raw_off();
    if !app.test_driver {
        write_plain(&format!("{PASTE_OFF}{MOUSE_OFF}\x1b[?1049l\x1b[?25h"));
    }
}

/// Takes the terminal back after an external program.
pub fn resume(app: &Shared) {
    raw_on();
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
    raw_off();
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
#[cfg(windows)]
fn readable(timeout_ms: i32) -> bool {
    console::readable(timeout_ms.max(0) as u32)
}
#[cfg(not(any(unix, windows)))]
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
                    Ok(0) => {
                        let _ = sender.send(LoopEvent::InputClosed);
                        return;
                    }
                    Err(_) if PAUSED.load(Ordering::SeqCst) => continue,
                    Err(_) => {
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
