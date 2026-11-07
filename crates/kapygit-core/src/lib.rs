//! Kapybara Git core: Git operations, configuration, journal and translations.
//! Nothing here draws on the terminal; the `kapygit-tui` crate renders, `kapygit` wires them.

pub mod error;
pub mod git;
pub mod i18n;
pub mod time;

pub use error::{Error, Result};
