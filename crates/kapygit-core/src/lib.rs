//! Kapybara Git core: Git operations, configuration, journal and translations.
//! Nothing here draws on the terminal; the `kapygit-tui` crate renders, `kapygit` wires them.

pub mod actions;
pub mod cancel;
pub mod config;
pub mod error;
pub mod folders;
pub mod git;
pub mod i18n;
pub mod jobs;
pub mod journal;
pub mod search;
pub mod text;
pub mod time;
pub mod tools;
pub mod update;
pub mod workspace;

pub use error::{Error, Result};
