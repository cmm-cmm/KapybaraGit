//! One error type for the core: a Git command that failed (with its output), or a refusal with
//! a translated, user-facing message.

use crate::t;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `git <args>` exited unsuccessfully, timed out or produced too much output.
    Git { args: Vec<String>, output: String, code: Option<i32> },
    /// A safeguard refused the operation, or input was invalid. The text is already translated.
    Refused(String),
    /// File system or process failure outside Git.
    Io(String),
    /// The user asked the operation to stop, and it did at a safe point.
    Cancelled,
}

impl Error {
    pub fn refused(message: impl Into<String>) -> Self {
        Error::Refused(message.into())
    }
    /// The Git output of a failed command, empty for other errors.
    pub fn git_output(&self) -> &str {
        match self {
            Error::Git { output, .. } => output,
            _ => "",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Git { args, output, .. } => {
                let text = output.trim();
                if text.is_empty() { write!(f, "git {} failed", args.join(" ")) } else { f.write_str(text) }
            }
            Error::Refused(message) | Error::Io(message) => f.write_str(message),
            Error::Cancelled => f.write_str(&t!("Đã dừng theo yêu cầu.")),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error.to_string())
    }
}

/// What to do about a failed Git command, in plain words, from the text it printed. Git runs with
/// `LC_ALL=C`, so its messages are always English. `None` when the text says enough by itself.
pub fn advice(output: &str) -> Option<String> {
    let text = output.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&["could not resolve host", "could not resolve hostname", "network is unreachable", "no route to host", "temporary failure in name resolution"]) {
        Some(t!("Không tới được máy chủ remote. Kiểm tra mạng, VPN hoặc proxy rồi thử lại."))
    } else if has(&["connection refused", "connection timed out", "operation timed out", "connection reset", "git timeout"]) {
        Some(t!("Remote không trả lời kịp. Thử lại sau, hoặc nhấn c để kiểm tra kết nối."))
    } else if has(&[
        "authentication failed",
        "could not read username",
        "could not read password",
        "permission denied (publickey",
        "invalid username or token",
        "terminal prompts disabled",
    ]) {
        Some(t!("Remote từ chối đăng nhập. Chạy git fetch trong terminal một lần để đăng nhập, hoặc kiểm tra SSH key."))
    } else if has(&["repository not found", "does not appear to be a git repository", "could not read from remote repository"]) {
        Some(t!("Không tìm thấy repo trên remote, hoặc tài khoản này không có quyền. Kiểm tra URL bằng git remote -v."))
    } else if has(&["index.lock", "cannot lock ref", "another git process seems to be running"]) {
        Some(t!("Một tiến trình Git khác đang giữ repo. Đợi nó xong rồi thử lại."))
    } else if has(&["[rejected]", "non-fast-forward", "fetch first"]) {
        Some(t!("Remote có commit mới hơn. Pull rồi push lại."))
    } else if has(&["unable to access"]) && !has(&["returned error"]) {
        // Any other reason why the address did not answer (a proxy, a certificate…).
        Some(t!("Không tới được máy chủ remote. Kiểm tra mạng, VPN hoặc proxy rồi thử lại."))
    } else {
        None
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_git_failures_come_with_what_to_do() {
        for text in [
            "fatal: unable to access 'https://x/': Could not resolve host: x",
            "fatal: unable to access 'https://x/': CONNECT tunnel failed, response 403",
            "ssh: connect to host x port 22: Connection refused",
            "git@x: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            "fatal: Unable to create '/r/.git/index.lock': File exists.",
            " ! [rejected]        dev -> dev (fetch first)",
        ] {
            assert!(advice(text).is_some(), "{text}");
        }
        // A login problem is named as one, though Git adds the general line under it.
        assert_ne!(advice("Permission denied (publickey).\nCould not read from remote repository."), advice("Could not read from remote repository."));
        assert_eq!(advice("fatal: bad object HEAD"), None);
    }
}
