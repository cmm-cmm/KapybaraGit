//! One error type for the core: a Git command that failed (with its output), or a refusal with
//! a translated, user-facing message.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `git <args>` exited unsuccessfully, timed out or produced too much output.
    Git { args: Vec<String>, output: String, code: Option<i32> },
    /// A safeguard refused the operation, or input was invalid. The text is already translated.
    Refused(String),
    /// File system or process failure outside Git.
    Io(String),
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
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
