//! Terminal rendering and screens of Kapybara Git. Nothing here starts processes or runs Git:
//! screens receive data read by `kapygit-core` and return actions.

pub mod help;
pub mod input;
pub mod mouse;
pub mod navigation;
pub mod render;
pub mod views;
