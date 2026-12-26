//! Keyboard and mouse handling, ported from `input()`, `dialogKey`, the `*Keys` functions of
//! `src/cli.ts` and `src/inspect-controller.ts`.

use super::flows::{self, R, run, run_operation};
use super::progress::Operation;
use super::*;
use crate::runtime;
use kapygit_core::actions::{Context, context_actions, validate_bindings};
use kapygit_core::config::{repo_info, scan_repos, update_repo_info};
use kapygit_core::git::graph::GraphData;
use kapygit_core::git::identity::{GitIdentity, IdentityKey, IdentityScope};
use kapygit_core::git::inspect::{InspectData, InspectKind, WorktreeInfo};
use kapygit_core::git::operations::{ConflictSide, GitOperation, ResetMode};
use kapygit_core::git::refs::{BranchSelection, TagRemote, TagSelection};
use kapygit_core::git::runner::git;
use kapygit_core::git::status::{assert_merge_target, protected_branch_names};
use kapygit_core::git::transfer::TransferKind;
use kapygit_core::i18n::language;
use kapygit_core::jobs::{self, editing};
use kapygit_core::journal::Level;
use kapygit_core::workspace::group_name;
use kapygit_tui::input::Key;
use kapygit_tui::mouse::{Button, Hit, MouseEvent};
use kapygit_tui::views::commit::CommitBrowser;
use kapygit_tui::views::graph::BranchMode;
use kapygit_tui::views::inspect::{InspectBrowser, inspect_context, inspect_title, multi_select};
use kapygit_tui::views::progress::Loading;
use kapygit_tui::views::settings::{
    ICONS_ROW, LANGUAGE_ROW, LAST_APP_ROW, Section, SettingsChange, THEME_ROW, VERSION_ROW, next_icons, next_language, next_theme, toggle_row,
};
use serde_json::Value;
use std::path::Path;

fn name(key: &Key) -> &str {
    key.name.as_deref().unwrap_or("")
}
fn key(name: &str) -> Key {
    Key { name: Some(name.into()), ..Key::default() }
}
fn s(text: &Option<String>) -> &str {
    text.as_deref().unwrap_or("")
}

/// A keypress from the terminal: clears the one-shot notice and runs the handler.
pub fn keyboard_input(app: &Shared, text: Option<String>, key: Key) {
    // Tests of the crash recovery: in the test driver only, `!` panics inside a task.
    if app.test_driver && text.as_deref() == Some("!") && std::env::var_os("KAPYGIT_TEST_PANIC").is_some() {
        let app = app.clone();
        crate::runtime::spawn(async move {
            app.s.borrow_mut().busy = "test".into();
            panic!("test panic");
        });
        return;
    }
    {
        let mut s = app.s.borrow_mut();
        s.driver_input_revision += 1;
        s.last_click.2 = 0;
    }
    // Esc is offered on the status line and in the open dialog while the work can stop.
    if name(&key) == "escape" && app.stop_operation() {
        return;
    }
    app.s.borrow_mut().notice.clear();
    let view = frame::background_modal(app.modal());
    app.clear_view_notice(&view);
    spawn_input(app, Box::pin(input(app.clone(), text, key, false, false)));
}

fn spawn_input(app: &Shared, future: Fut) {
    let revision = app.view_revision();
    app.activity.set(app.activity.get() + 1);
    let app = app.clone();
    runtime::spawn(async move {
        if let Err(error) = future.await {
            if revision == app.view_revision() {
                input_error(&app, &error);
            } else {
                app.log(&error_string(&error), LogContext { level: Some(Level::Error), ..LogContext::default() });
            }
        }
        app.activity.set(app.activity.get() - 1);
        app.render_urgent();
    });
}

fn input_error(app: &Shared, error: &str) {
    let text = error_string(error);
    app.log(&text, LogContext { level: Some(Level::Error), ..LogContext::default() });
    flows::failure_dialog(app, &t!("Không thực hiện được"), &text);
    app.render();
}

pub fn paste_input(app: &Shared, text: String) {
    let searchable = app.modal().is_some_and(|m| {
        let m = m.borrow();
        m.help || (m.kind == Some(ModalKind::Menu) && (m.command_context.is_some() || m.repo_picker))
    });
    if app.prompt().is_some() || searchable {
        let normalized = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
        let clean: String = normalized.chars().filter(|c| !((*c as u32) <= 0x1f || (0x7f..=0x9f).contains(&(*c as u32)))).collect();
        if !clean.is_empty() {
            keyboard_input(app, Some(clean), Key::default());
        }
    }
}

/// A mouse report: right click goes back, double clicks open, the wheel scrolls.
pub fn mouse_input(app: &Shared, mut event: MouseEvent) {
    {
        let mut s = app.s.borrow_mut();
        s.driver_input_revision += 1;
    }
    let (cols, rows) = app.size.get();
    let (disabled, stopping) = {
        let s = app.s.borrow();
        (s.config.mouse_enabled == Some(false), s.exiting || s.shutting_down)
    };
    if disabled || stopping || event.x >= cols.saturating_sub(2) || event.y >= rows.saturating_sub(1) {
        app.render_urgent();
        return;
    }
    if event.scroll == 0 {
        app.s.borrow_mut().notice.clear();
        let view = frame::background_modal(app.modal());
        app.clear_view_notice(&view);
    }
    if app.busy() {
        // One thing can be clicked while an operation runs: the button that stops it.
        let hit = app.mouse.borrow().hit(&event);
        if event.scroll == 0 && matches!(hit, Some(Hit::Target { name: "op.stop", .. })) {
            app.stop_operation();
        }
        app.render_urgent();
        return;
    }
    if event.button == Button::Right {
        app.s.borrow_mut().last_click.2 = 0;
        spawn_input(app, Box::pin(press_canonical_owned(app.clone(), "Esc".into())));
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    {
        let mut s = app.s.borrow_mut();
        if event.scroll == 0 {
            let (x, y, time) = s.last_click;
            event.double = event.x == x && event.y == y && now.saturating_sub(time) < 350;
            s.last_click = (event.x, event.y, if event.double { 0 } else { now });
        } else {
            s.last_click.2 = 0;
        }
    }
    let hit = app.mouse.borrow().hit(&event);
    let app2 = app.clone();
    spawn_input(
        app,
        Box::pin(async move {
            if let Some(hit) = hit {
                dispatch_hit(&app2, hit, event).await?;
            }
            flows::save_context_soon(&app2);
            app2.render();
            Ok(())
        }),
    );
}

async fn press_canonical_owned(app: Shared, name: String) -> R {
    press_canonical(&app, &name).await
}

/// Presses a key by its canonical (unremapped) meaning — used for list double-clicks,
/// checkboxes and right-click back so custom keybindings cannot break mouse interactions.
fn press_canonical(app: &Shared, name: &str) -> Fut {
    press_key_inner(app, name, true)
}

/// Presses the key named on a button (`Enter`, `Esc`, `Ctrl+P`, a letter…).
pub fn press_key(app: &Shared, name: &str) -> Fut {
    press_key_inner(app, name, false)
}

fn press_key_inner(app: &Shared, name: &str, canonical: bool) -> Fut {
    let alias = match name {
        "Enter" => "return",
        "Esc" => "escape",
        "Space" => "space",
        "Tab" => "tab",
        other => other,
    };
    let ctrl = name.len() == 6 && name.starts_with("Ctrl+") && name.as_bytes()[5].is_ascii_uppercase();
    let key_name = if ctrl { name[5..].to_lowercase() } else { alias.to_string() };
    let text = if name.chars().count() == 1 { Some(name.to_string()) } else { None };
    Box::pin(input(app.clone(), text, Key { name: Some(key_name), ctrl, ..Key::default() }, canonical, false))
}

async fn dispatch_hit(app: &Shared, hit: Hit, event: MouseEvent) -> R {
    let delta = event.scroll as isize;
    match hit {
        Hit::Key(name) => press_key(app, &name).await,
        Hit::Absorb | Hit::ScrollKeys | Hit::MenuItem(_) => Ok(()),
        Hit::Scroll { list } => {
            scroll(app, list, delta).await;
            Ok(())
        }
        Hit::Row { list, index } => row(app, list, index, event.double).await,
        Hit::Target { name: "dialog.scroll", .. } => {
            dialog_scroll(app, delta * 3);
            Ok(())
        }
        Hit::Target { name, index } => target(app, name, index, event.double).await,
    }
}

async fn scroll(app: &Shared, list: &str, delta: isize) {
    match list {
        "ws-repos" => {
            app.s.borrow_mut().pane = 0;
            app.step_repo(delta * 3);
        }
        "ws-branches" => {
            let count = app.branches().len() as isize;
            let mut s = app.s.borrow_mut();
            s.pane = 1;
            s.branch_cursor = (s.branch_cursor as isize + delta * 3).clamp(0, (count - 1).max(0)) as usize;
        }
        "logs" => {
            let app2 = app.clone();
            let journal = app2.journal.borrow();
            app.s.borrow_mut().log_browser.move_by(&journal, delta * 3);
        }
        "workers" => {
            let cursor = app.modal().and_then(|m| m.borrow().cursor).unwrap_or(0) as isize;
            flows::select_worker_job(app, cursor + delta * 3);
        }
        "graph-branches" | "graph-commits" => {
            if let Some(browser) = app.graph() {
                let (root, reference, limit, limited) = {
                    let mut b = browser.borrow_mut();
                    b.focus = if list == "graph-branches" { 0 } else { 1 };
                    b.move_by(delta * 3);
                    (b.data.root.to_string_lossy().into_owned(), b.data.reference.clone(), b.data.limit, b.data.limited)
                };
                if list == "graph-commits" && delta > 0 {
                    load_more_at_end(app, &browser, root, reference, limit, limited).await;
                }
            }
        }
        "commit-files" | "commit-diff" => {
            if let Some(browser) = app.commit_browser() {
                let mut b = browser.borrow_mut();
                b.focus = if list == "commit-files" { 0 } else { 1 };
                b.move_by(delta * 3);
            }
        }
        "inspect-items" | "inspect-preview" => {
            if let Some(browser) = app.inspect() {
                let mut b = browser.borrow_mut();
                b.focus = if list == "inspect-items" { 0 } else { 1 };
                b.move_by(delta * 3);
            }
        }
        "settings-app" => {
            if let Some(browser) = app.settings() {
                let mut b = browser.borrow_mut();
                b.app_cursor = (b.app_cursor as isize + delta).clamp(0, LAST_APP_ROW as isize) as usize;
            }
        }
        "settings-identity" => {
            if let Some(browser) = app.settings() {
                let mut b = browser.borrow_mut();
                b.cursor = (b.cursor as isize + delta).clamp(0, 1) as usize;
            }
        }
        _ => {}
    }
}

async fn row(app: &Shared, list: &str, index: usize, double: bool) -> R {
    match list {
        // A click highlights a folder; a second click on it (or a double click) opens it.
        "dialog-folders" => {
            if let Some(prompt) = app.prompt() {
                let mut p = prompt.borrow_mut();
                p.refresh_folders();
                let again = p.folders.as_ref().is_some_and(|b| b.selected == Some(index));
                if double || again {
                    p.open_folder(Some(index));
                } else if let Some(browser) = p.folders.as_mut() {
                    browser.selected = Some(index);
                }
            }
            app.s.borrow_mut().dialog_focus = 0;
        }
        "ws-repos" => {
            let focused = {
                let s = app.s.borrow();
                s.repo_cursor == index && s.pane == 0
            };
            select_repo(app, index);
            if double && focused {
                press_canonical(app, "Enter").await?;
            }
        }
        "ws-branches" => {
            let focused = {
                let s = app.s.borrow();
                s.branch_cursor == index && s.pane == 1
            };
            {
                let mut s = app.s.borrow_mut();
                s.pane = 1;
                s.branch_cursor = index;
            }
            if double && focused {
                press_canonical(app, "Space").await?;
            }
        }
        "logs" => {
            let focused = app.s.borrow().log_browser.cursor == index;
            {
                let app2 = app.clone();
                let journal = app2.journal.borrow();
                let mut s = app.s.borrow_mut();
                let cursor = s.log_browser.cursor as isize;
                s.log_browser.move_by(&journal, index as isize - cursor);
            }
            if double && focused {
                press_canonical(app, "Enter").await?;
            }
        }
        "workers" => {
            let cursor = app.modal().and_then(|m| m.borrow().cursor).unwrap_or(0);
            flows::select_worker_job(app, index as isize);
            if double && index == cursor {
                press_canonical(app, "Enter").await?;
            }
        }
        "graph-branches" => {
            let Some(browser) = app.graph() else { return Ok(()) };
            let focused = {
                let mut b = browser.borrow_mut();
                let focused = b.focus == 0 && b.branch_cursor == index;
                b.focus = 0;
                b.branch_cursor = index;
                focused
            };
            if double && focused {
                press_canonical(app, "Enter").await?;
            }
        }
        "graph-commits" => {
            let Some(browser) = app.graph() else { return Ok(()) };
            let focused = {
                let mut b = browser.borrow_mut();
                let focused = b.focus == 1 && b.commit_cursor == index;
                b.focus = 1;
                b.commit_cursor = index;
                focused
            };
            if double && focused {
                press_canonical(app, "Enter").await?;
            }
        }
        "commit-files" => {
            if let Some(browser) = app.commit_browser() {
                let mut b = browser.borrow_mut();
                b.focus = 0;
                b.file_cursor = index;
            }
            press_canonical(app, "Enter").await?;
        }
        "inspect-items" => {
            if let Some(browser) = app.inspect() {
                let mut b = browser.borrow_mut();
                if b.cursor != index {
                    b.cursor = index;
                    b.preview.clear();
                    b.offset = 0;
                }
                b.focus = 0;
            }
            if double {
                press_canonical(app, "Enter").await?;
            }
        }
        "settings-app" => {
            if let Some(browser) = app.settings() {
                browser.borrow_mut().app_cursor = index;
            }
            if double {
                press_canonical(app, "Enter").await?;
            }
        }
        "settings-identity" => {
            if let Some(browser) = app.settings() {
                browser.borrow_mut().cursor = index;
            }
            if double {
                press_canonical(app, "Enter").await?;
            }
        }
        "dialog" => {
            if let Some(m) = app.modal().filter(|m| m.borrow().kind == Some(ModalKind::Menu)) {
                m.borrow_mut().offset = index as isize;
                app.s.borrow_mut().dialog_focus = 0;
                if double {
                    activate_dialog(app, true).await?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn select_repo(app: &Shared, index: usize) {
    let mut s = app.s.borrow_mut();
    if s.repo_cursor != index {
        s.branch_cursor = 0;
    }
    s.repo_cursor = index;
    s.pane = 0;
}

async fn target(app: &Shared, target: &str, index: usize, double: bool) -> R {
    match target {
        "ws-pane" => app.s.borrow_mut().pane = index,
        "ws-overview" => {
            let focused = app.s.borrow().pane == 2;
            app.s.borrow_mut().pane = 2;
            if double
                && focused
                && let Some(root) = app.current()
            {
                flows::details(app, &root);
            }
        }
        "ws-repo-check" => {
            select_repo(app, index);
            press_canonical(app, "Space").await?;
        }
        "ws-branch-check" => {
            {
                let mut s = app.s.borrow_mut();
                s.pane = 1;
                s.branch_cursor = index;
            }
            press_canonical(app, "Space").await?;
        }
        "graph-focus" => {
            if let Some(b) = app.graph() {
                b.borrow_mut().focus = index;
            }
        }
        "commit-focus" => {
            if let Some(b) = app.commit_browser() {
                b.borrow_mut().focus = index;
            }
        }
        "inspect-focus" => {
            if let Some(b) = app.inspect() {
                b.borrow_mut().focus = index;
            }
        }
        "inspect-check" => {
            if let Some(b) = app.inspect() {
                let mut b = b.borrow_mut();
                if b.cursor != index {
                    b.cursor = index;
                    b.preview.clear();
                    b.offset = 0;
                }
            }
            press_canonical(app, "Space").await?;
        }
        "identity-scope" => {
            if let Some(b) = app.settings() {
                b.borrow_mut().choose(if index == 0 { IdentityScope::Global } else { IdentityScope::Local });
            }
        }
        "app.update" => super::update::check_and_offer(app).await,
        "dialog.primary" => activate_dialog(app, true).await?,
        "dialog.cancel" => activate_dialog(app, false).await?,
        "dialog.focus" => app.s.borrow_mut().dialog_focus = 0,
        "dialog.scroll" => {}
        _ => {}
    }
    Ok(())
}

/// Dialog wheel: the menu selection or the dialog text.
pub fn dialog_scroll(app: &Shared, delta: isize) {
    if let Some(prompt) = app.prompt().filter(|p| p.borrow().folders.is_some()) {
        // The wheel moves through the folders one row per notch.
        prompt.borrow_mut().step_folder(delta.signum());
    } else if let Some(m) = app.modal().filter(|m| m.borrow().kind == Some(ModalKind::Menu)) {
        let mut m = m.borrow_mut();
        let len = m.menu.len().max(1) as isize;
        m.offset = (m.offset + delta).clamp(0, len - 1);
    } else {
        let mut s = app.s.borrow_mut();
        s.dialog_offset = (s.dialog_offset as isize + delta).max(0) as usize;
    }
}

pub fn interaction_dialog(app: &Shared) -> Option<Owner> {
    if let Some(prompt) = app.prompt() {
        return Some(Owner::Prompt(prompt));
    }
    app.modal().filter(|m| matches!(m.borrow().kind, None | Some(ModalKind::Menu))).map(Owner::Modal)
}

pub fn sync_dialog(app: &Shared) {
    let owner = interaction_dialog(app);
    let same = match (&owner, &app.s.borrow().dialog_owner) {
        (Some(a), Some(b)) => a.same(b),
        (None, None) => true,
        _ => false,
    };
    if !same {
        let focus = {
            let s = app.s.borrow();
            let m = s.modal.as_ref().map(|m| (m.borrow().kind, m.borrow().confirm));
            if s.prompt.is_some() || m.is_some_and(|(k, _)| k == Some(ModalKind::Menu)) {
                0
            } else {
                // A confirmation starts on its main button too: Enter agrees everywhere.
                1
            }
        };
        let mut s = app.s.borrow_mut();
        s.dialog_opened = std::time::Instant::now();
        s.dialog_owner = owner;
        s.dialog_offset = 0;
        s.dialog_cache = Default::default();
        s.dialog_focus = focus;
    }
}

fn activate_dialog(app: &Shared, primary: bool) -> Fut {
    let app = app.clone();
    Box::pin(async move {
        if app.busy() {
            return Ok(());
        }
        if !primary {
            return input(app.clone(), None, key("escape"), true, true).await;
        }
        let modal = app.modal();
        let (menu, confirm) = modal.as_ref().map(|m| (m.borrow().kind == Some(ModalKind::Menu), m.borrow().confirm)).unwrap_or((false, false));
        if app.prompt().is_some() || menu {
            input(app.clone(), None, key("return"), true, true).await
        } else if confirm {
            input(app.clone(), Some("y".into()), key("y"), true, true).await
        } else {
            input(app.clone(), None, key("escape"), true, true).await
        }
    })
}

/// How long a new confirmation ignores Enter.
const CONFIRM_GUARD: std::time::Duration = std::time::Duration::from_millis(300);

enum Handled {
    No,
    Yes,
    Async(Fut),
}

fn dialog_key(app: &Shared, text: &Option<String>, key: &Key) -> Handled {
    if interaction_dialog(app).is_none() || (key.ctrl && name(key) == "c") {
        return Handled::No;
    }
    sync_dialog(app);
    let prompt = app.prompt().is_some();
    let modal = app.modal();
    let (menu, confirm) = modal.as_ref().map(|m| (m.borrow().kind == Some(ModalKind::Menu), m.borrow().confirm)).unwrap_or((false, false));
    let choices: &[usize] = if prompt || menu {
        &[0, 1, 2]
    } else if confirm {
        &[1, 2]
    } else {
        &[1]
    };
    let k = name(key);
    // In a path field Tab browses folders (`prompt_keys`); it moves to the buttons from there.
    let browsing = app.prompt().is_some_and(|p| p.borrow().folders.is_some());
    if browsing && k == "tab" && !key.shift && app.s.borrow().dialog_focus == 0 {
        return Handled::No;
    }
    if k == "tab" || (!prompt && (k == "left" || k == "right")) {
        let delta: isize = if key.shift || k == "left" { -1 } else { 1 };
        let mut s = app.s.borrow_mut();
        let position = choices.iter().position(|&c| c == s.dialog_focus).map(|p| p as isize).unwrap_or(-1);
        s.dialog_focus = choices[((position + delta + choices.len() as isize) % choices.len() as isize) as usize];
        return Handled::Yes;
    }
    let focus = app.s.borrow().dialog_focus;
    // An Enter/Space pressed twice, or held, must not agree to a confirmation the first press opened.
    let guarded = modal.as_ref().is_some_and(|m| m.borrow().guard);
    if ((confirm && focus == 1) || (menu && guarded))
        && (k == "return" || (k == "space" && focus != 0))
        && app.s.borrow().dialog_opened.elapsed() < CONFIRM_GUARD
    {
        return Handled::Yes;
    }
    if k == "return" || (k == "space" && focus != 0) {
        return Handled::Async(activate_dialog(app, focus != 2));
    }
    if !prompt && confirm && s(text) == "n" {
        return Handled::Async(activate_dialog(app, false));
    }
    let scroll = |app: &Shared| {
        let mut st = app.s.borrow_mut();
        match k {
            "up" => st.dialog_offset = st.dialog_offset.saturating_sub(1),
            "down" => st.dialog_offset += 1,
            "pageup" => st.dialog_offset = st.dialog_offset.saturating_sub(8),
            "pagedown" => st.dialog_offset += 8,
            _ => {}
        }
    };
    if !prompt && confirm && s(text) != "y" && k != "escape" {
        scroll(app);
        return Handled::Yes;
    }
    if !prompt && !menu && !confirm && k != "escape" {
        if let Some(view) = modal.as_ref().filter(|m| m.borrow().help)
            && (text.as_deref().is_some_and(|t| !t.chars().any(char::is_control)) || k == "backspace")
            && !key.ctrl
            && !key.meta
        {
            filter_help_dialog(app, view, text.as_deref(), k == "backspace");
            return Handled::Yes;
        }
        scroll(app);
        return Handled::Yes;
    }
    if prompt
        && ((text.is_some() && !key.ctrl && !key.meta)
            || matches!(k, "backspace" | "delete" | "left" | "right" | "home" | "end")
            || (key.ctrl && matches!(k, "u" | "w")))
    {
        app.s.borrow_mut().dialog_focus = 0;
    }
    if menu && ["up", "down", "pageup", "pagedown", "home", "end"].contains(&k) {
        app.s.borrow_mut().dialog_focus = 0;
    }
    Handled::No
}

/// Typing in a help dialog filters its shortcut list; Backspace takes the last letter back.
fn filter_help_dialog(app: &Shared, view: &ModalRef, text: Option<&str>, backspace: bool) {
    let mut m = view.borrow_mut();
    let mut query = m.query.clone().unwrap_or_default();
    if backspace {
        query.pop();
    } else if let Some(text) = text {
        query = kapygit_core::workspace::utf16_prefix(&(query + &safe(text)), 100);
    }
    m.lines = flows::filter_help(&m.help_all, &query);
    m.query = Some(query);
    drop(m);
    app.s.borrow_mut().dialog_offset = 0;
}

fn physical_key(text: &Option<String>, key: &Key) -> Option<String> {
    if key.ctrl {
        return Some(format!("Ctrl+{}", name(key).to_uppercase()));
    }
    match name(key) {
        "return" => Some("Enter".into()),
        "escape" => Some("Esc".into()),
        "space" => Some("Space".into()),
        "tab" => Some("Tab".into()),
        _ => text.clone(),
    }
}

/// The key handler (`input()` in TypeScript).
pub fn input(app: Shared, text: Option<String>, key: Key, canonical: bool, from_dialog: bool) -> Fut {
    Box::pin(async move { input_inner(&app, text, key, canonical, from_dialog).await })
}

async fn input_inner(app: &Shared, mut text: Option<String>, key: Key, canonical: bool, from_dialog: bool) -> R {
    if key.ctrl || key.meta {
        text = None;
    }
    if !from_dialog {
        match dialog_key(app, &text, &key) {
            Handled::Yes => {
                app.render();
                return Ok(());
            }
            Handled::Async(future) => {
                future.await?;
                app.render();
                return Ok(());
            }
            Handled::No => {}
        }
    }
    let identity_page = kind_of(&app.modal()) == Some(ModalKind::Settings) && app.settings().is_some_and(|b| b.borrow().section == Section::Git);
    if !canonical && interaction_dialog(app).is_none() && !identity_page {
        let physical = physical_key(&text, &key);
        let state = app.action_state(None);
        let candidates = state.context.map(|c| context_actions(c, "")).unwrap_or_default();
        let bindings = app.config().keybindings.clone().unwrap_or_default();
        if let Some(physical) = &physical {
            if let Some(custom) = candidates.iter().find(|a| bindings.get(a.id) == Some(physical))
                && custom.key != physical
            {
                let names = |k: &str| match k {
                    "Enter" => "return".to_string(),
                    "Space" => "space".into(),
                    "Tab" => "tab".into(),
                    "Esc" => "escape".into(),
                    other => other.to_string(),
                };
                return input(app.clone(), Some(custom.key.to_string()), self::key(&names(custom.key)), true, false).await;
            }
            if candidates.iter().any(|a| a.key == physical && bindings.get(a.id).is_some_and(|b| b != physical)) {
                return Ok(());
            }
        }
    }
    let t_ = s(&text).to_string();
    let k = name(&key).to_string();
    if (key.ctrl && k == "c") || (t_ == "q" && interaction_dialog(app).is_none()) {
        flows::request_quit(app);
        return Ok(());
    }
    if app.s.borrow().exiting || app.s.borrow().shutting_down {
        return Ok(());
    }
    let view = app.modal();
    let view_kind = kind_of(&view);
    // The worker screen opened from Settings goes back there.
    if k == "escape"
        && interaction_dialog(app).is_none()
        && view_kind == Some(ModalKind::Workers)
        && let Some(parent) = view.as_ref().and_then(|v| v.borrow().parent.clone())
    {
        app.set_modal(Some(parent));
        app.render();
        return Ok(());
    }
    // Main pages are selected explicitly. Back returns detail panels to their list.
    if k == "escape"
        && interaction_dialog(app).is_none()
        && (view.is_none() || matches!(view_kind, Some(ModalKind::Graph | ModalKind::Logs | ModalKind::Workers | ModalKind::Settings)))
    {
        if view.is_none() {
            app.s.borrow_mut().pane = 0;
        }
        if view_kind == Some(ModalKind::Graph)
            && let Some(graph) = app.graph().filter(|g| g.borrow().focus == 1)
        {
            app.bump_revision();
            graph.borrow_mut().focus = 0;
        }
        app.render();
        return Ok(());
    }
    if interaction_dialog(app).is_none() && t_ == "?" && !matches!(view_kind, Some(ModalKind::Graph | ModalKind::Commit)) && !identity_page {
        let context = app.action_state(None).context;
        if app.busy() {
            app.bump_revision();
        }
        let name = context.map(|c| c.name()).unwrap_or("inspect");
        let notes = if context == Some(Context::Workspace) {
            let mut notes = flows::workspace_notes();
            notes.push(String::new());
            notes.push(t!("Cấu hình: {0}", app.file.display()));
            notes.push(format!("Log: {}", app.journal.borrow().file.display()));
            notes
        } else {
            Vec::new()
        };
        let lines = flows::help_lines(app, context, &notes);
        app.set_modal(Some(modal(Modal {
            title: t!("PHÍM TẮT · ") + &name.to_uppercase(),
            parent: view,
            help_all: lines.clone(),
            lines,
            help: true,
            ..Modal::default()
        })));
        app.render();
        return Ok(());
    }
    if interaction_dialog(app).is_none() && t_ == "D" && !app.busy() {
        let jobs = app.pool.jobs();
        let mut lines = vec![
            format!("Kapybara Git {} · Rust · {}", kapygit_tui::views::common::app_version(), app.git_version),
            format!("Worker {} · busy {}", app.pool.size(), app.pool.has_work() || app.activity.get() > 0),
            crate::memory_line(),
        ];
        for job in jobs.iter().rev().take(30).rev() {
            let ms = match (job.started_at, job.ended_at) {
                (Some(start), Some(end)) => end - start,
                _ => 0,
            };
            lines.push(t!(
                "{0} · {1} · {2}ms · Git {3} lệnh / {4}ms",
                job.kind,
                flows_job_status(job.status),
                ms,
                job.commands.unwrap_or(0),
                flows::js_number(job.git_ms.unwrap_or(0.0))
            ));
        }
        app.set_modal(Some(modal(Modal { title: t!("CHẨN ĐOÁN PHIÊN · chỉ đọc"), parent: view, lines, ..Modal::default() })));
        app.render();
        return Ok(());
    }
    if k == "escape" && app.prompt().is_none() {
        app.bump_revision();
    }
    // `.` opens the command menu too: VS Code, Cursor and Windsurf keep Ctrl+P (Quick Open) in
    // their integrated terminals, so it never reaches the application there.
    let command_menu = (key.ctrl && k == "p") || (t_ == "." && !key.ctrl && !key.meta);
    if interaction_dialog(app).is_none() && command_menu && !app.busy() {
        let context = app.action_state(None).context.unwrap_or(Context::Tools);
        let menu = flows::command_items(app, context, "", view.clone());
        app.set_modal(Some(modal(Modal {
            title: t!("TÌM LỆNH · gõ để lọc"),
            kind: Some(ModalKind::Menu),
            command_context: Some(context),
            query: Some(String::new()),
            parent: view,
            menu,
            ..Modal::default()
        })));
        app.render();
        return Ok(());
    }
    if interaction_dialog(app).is_none() && !key.ctrl && !key.meta && (["1", "2", "3", "4", "5", "6"].contains(&t_.as_str()) || t_ == ",") {
        if app.busy() {
            app.s.borrow_mut().ignored_key = t_.clone();
            app.render();
            return Ok(());
        }
        app.bump_revision();
        {
            let mut s = app.s.borrow_mut();
            s.navigation.reset(None);
            s.modal = None;
        }
        match t_.as_str() {
            "3" => {
                if app.current().is_some() {
                    flows::open_stash_page(app).await;
                } else {
                    app.message("STASH", &t!("Thêm repository bằng phím a để xem stash."));
                }
            }
            "4" => {
                if app.current().is_some() {
                    flows::open_tags_page(app).await;
                } else {
                    app.message("TAG", &t!("Thêm repository bằng phím a để xem tag."));
                }
            }
            "5" => flows::show_logs(app, None),
            "2" => {
                if let Some(root) = app.current() {
                    flows::load_graph(app, root, None, 200, false, true).await;
                } else {
                    app.message("BRANCH", &t!("Thêm repository bằng phím a để xem lịch sử commit."));
                }
            }
            "6" | "," => flows::open_settings(app).await,
            _ => {}
        }
        app.render();
        return Ok(());
    }
    let busy_allowed = {
        let prompt_kind = app.prompt().map(|p| p.borrow().kind);
        let m = view.as_ref().map(|m| m.borrow());
        prompt_kind == Some("search")
            || view_kind == Some(ModalKind::Logs)
            || m.as_ref().is_some_and(|m| m.back_to_logs || m.back_to_commit)
            || ["w", "l", "L", "i", "?"].contains(&t_.as_str())
            || ["up", "down", "tab", "left", "right", "escape", "pageup", "pagedown"].contains(&k.as_str())
    };
    if app.busy() && !busy_allowed {
        // Say why the key did nothing instead of silently dropping it.
        app.s.borrow_mut().ignored_key = if !t_.trim().is_empty() { t_.clone() } else { k.clone() };
        app.render();
        return Ok(());
    }
    if app.prompt().is_some() {
        return prompt_keys(app, &text, &key).await;
    }
    if !app.busy() && (view.is_none() || view_kind == Some(ModalKind::Graph)) {
        if t_ == "O" {
            open_folder(app).await;
            app.render();
            return Ok(());
        }
        if t_ == ":" {
            custom_command(app);
            app.render();
            return Ok(());
        }
        let views = [
            ("T", InspectKind::Tags),
            ("z", InspectKind::Working),
            ("S", InspectKind::Stash),
            ("G", InspectKind::Reflog),
            ("W", InspectKind::Worktrees),
            ("U", InspectKind::Submodules),
        ];
        if let Some((_, kind)) = views.iter().find(|(key, _)| *key == t_) {
            let root =
                if view_kind == Some(ModalKind::Graph) { app.graph().map(|g| g.borrow().data.root.to_string_lossy().into_owned()) } else { app.current() };
            // A stopped merge: `z` goes where the next step is, the conflicts or the finish.
            let merge = root.as_ref().and_then(|r| app.s.borrow().snapshots.get(r).filter(|s| s.operation == "MERGE_HEAD").map(|s| s.changes.conflicts));
            if t_ == "z"
                && let (Some(conflicts), Some(root)) = (merge, root.clone())
            {
                let kind = if conflicts > 0 { InspectKind::Conflicts } else { InspectKind::Working };
                flows::open_inspect(app, kind, Some(root.clone())).await;
                if conflicts == 0 {
                    flows::after_merge_step(app, app.modal(), root, &GitOperation::Stage { paths: Vec::new() });
                }
                app.render();
                return Ok(());
            }
            flows::open_inspect(app, *kind, root).await;
            app.render();
            return Ok(());
        }
        if view.is_none() && t_ == "/" {
            let origin = app.s.borrow().repo_cursor;
            app.set_prompt(Some(Prompt { origin: Some(origin), ..prompt("repo-search", t!("Tìm repo:"), "") }));
            app.render();
            return Ok(());
        }
    }
    if let Some(view) = view {
        match view_kind {
            Some(ModalKind::Inspect) if app.inspect().is_some() => {
                inspect_keys(app, &view, &text, &key).await?;
                app.render();
                return Ok(());
            }
            Some(ModalKind::Settings) if app.settings().is_some() => return settings_keys(app, &text, &key).await,
            Some(ModalKind::Commit) if app.commit_browser().is_some() => return commit_keys(app, &view, &text, &key).await,
            Some(ModalKind::Graph) if app.graph().is_some() => return graph_keys(app, &view, &text, &key).await,
            Some(ModalKind::Menu) => {
                menu_keys(app, &view, &text, &key).await?;
                app.render();
                return Ok(());
            }
            Some(ModalKind::Logs) => {
                // The repo switcher: [ ] step through every repository and each one, r lists them.
                if t_ == "[" || t_ == "]" {
                    flows::step_page_repo(app, &view, if t_ == "[" { -1 } else { 1 }).await;
                } else if t_ == "r" {
                    flows::choose_page_repo(app);
                } else {
                    log_keys(app, &t_, &k);
                }
                app.render();
                return Ok(());
            }
            Some(ModalKind::Workers) => {
                let cursor = view.borrow().cursor.unwrap_or(0) as isize;
                match (k.as_str(), t_.as_str()) {
                    ("up", _) | (_, "k") => flows::select_worker_job(app, cursor - 1),
                    ("down", _) | (_, "j") => flows::select_worker_job(app, cursor + 1),
                    ("pageup", _) => flows::select_worker_job(app, cursor - 8),
                    ("pagedown", _) => flows::select_worker_job(app, cursor + 8),
                    ("home", _) => flows::select_worker_job(app, 0),
                    ("end", _) => flows::select_worker_job(app, app.pool.jobs().len() as isize - 1),
                    ("return", _) => flows::worker_details(app),
                    _ => {}
                }
                app.render();
                return Ok(());
            }
            _ => {}
        }
        let confirm = view.borrow().confirm;
        if k == "escape" || (!confirm && k == "return") {
            app.set_modal(back_target(&view));
        } else if k == "up" {
            view.borrow_mut().offset -= 1;
        } else if k == "down" {
            view.borrow_mut().offset += 1;
        } else if k == "pageup" {
            view.borrow_mut().offset -= 8;
        } else if k == "pagedown" {
            view.borrow_mut().offset += 8;
        } else if t_ == "y" && view.borrow().action.is_some() {
            let (action, back_to_graph, parent, title, done, operation) = {
                let m = view.borrow();
                (m.action.clone().unwrap(), m.back_to_graph, m.parent.clone(), m.title.clone(), m.done.clone(), m.operation.clone())
            };
            app.set_modal(parent);
            // The same feedback for every confirmed write, unless the action opened its own dialog.
            let operation = operation.map(|operation| operation()).unwrap_or_else(|| Operation::new(title.clone()));
            let operation = operation.success(done.unwrap_or_else(|| t!("Hoàn tất: {0}", title)));
            let inner = app.clone();
            run_operation(app, operation, async move { action(inner).await }, if back_to_graph { Some(ReturnTo::Graph) } else { None }, true).await;
        }
        app.render();
        return Ok(());
    }
    workspace_keys(app, &text, &key).await
}

fn flows_job_status(status: JobStatus) -> &'static str {
    match status {
        JobStatus::Queued => "queued",
        JobStatus::Running => "running",
        JobStatus::Success => "success",
        JobStatus::Failed => "failed",
    }
}

async fn open_folder(app: &Shared) {
    let graph_view = kind_of(&app.modal()) == Some(ModalKind::Graph);
    let root = if graph_view { app.graph().map(|g| g.borrow().data.root.to_string_lossy().into_owned()) } else { app.current() };
    let browser = if graph_view { app.graph() } else { None };
    let revision = app.view_revision();
    let Some(root) = root else {
        app.message(&t!("Mở thư mục repo"), &t!("Chọn hoặc thêm repository trước khi mở thư mục."));
        return;
    };
    let inner = app.clone();
    run(
        app,
        t!("Mở thư mục repo"),
        async move {
            let app = inner;
            let shell = Rc::new(Cell::new(false));
            let flag = shell.clone();
            let opener_app = app.clone();
            kapygit_core::tools::open_folder(Path::new(&root), &|request| {
                flag.set(request.interactive);
                if request.interactive {
                    let mut result = Ok(());
                    let request = request.clone();
                    let app = opener_app.clone();
                    // The shell owns the terminal until it exits.
                    app.s.borrow_mut().external_active = true;
                    crate::terminal::suspend(&app);
                    crate::terminal::write_plain(&t!("\nKapybara Git · {0}\nGõ exit hoặc Ctrl+D để quay lại TUI.\n\n", safe(&request.cwd.to_string_lossy())));
                    if let Err(error) = kapygit_core::tools::launch_folder(&request) {
                        result = Err(error);
                    }
                    crate::terminal::resume(&app);
                    {
                        let mut s = app.s.borrow_mut();
                        s.external_active = false;
                        s.previous_screen.clear();
                    }
                    result
                } else {
                    kapygit_core::tools::launch_folder(request)
                }
            })
            .map_err(|e| e.to_string())?;
            if shell.get() {
                flows::refresh(&app, false, None).await;
                if let Some(browser) = browser.filter(|b| revision == app.view_revision() && app.graph().is_some_and(|g| Rc::ptr_eq(&g, b))) {
                    let (reference, limit, file_path) = {
                        let d = &browser.borrow().data;
                        (d.reference.clone(), d.limit, d.file_path.clone())
                    };
                    let data = app.work_as::<GraphData>(editing::graph(&root, reference, limit, file_path), 1).await?;
                    if revision == app.view_revision() && app.graph().is_some_and(|g| Rc::ptr_eq(&g, &browser)) {
                        browser.borrow_mut().replace(data, true);
                    }
                }
            }
            let message = if shell.get() { t!("Đã quay lại TUI từ shell của repo") } else { t!("Đã mở thư mục repo") };
            app.log(&message, LogContext::action("repo.openFolder").repo(&root).level(Level::Success));
            Ok(())
        },
        if graph_view { Some(ReturnTo::Graph) } else { None },
        false,
    )
    .await;
}

fn custom_command(app: &Shared) {
    let graph_view = app.modal().is_some();
    let context = if graph_view { "graph" } else { "workspace" };
    let root = if graph_view { app.graph().map(|g| g.borrow().data.root.to_string_lossy().into_owned()) } else { app.current() };
    let commands: Vec<_> = app.config().custom_commands.clone().unwrap_or_default().into_iter().filter(|c| c.contexts.iter().any(|x| x == context)).collect();
    if commands.is_empty() {
        let parent = app.modal();
        let example = serde_json::json!({"name": t!("Lịch sử gọn"), "executable": "git", "args": ["log", "--oneline", "--max-count=30"], "contexts": ["workspace", "graph"]});
        app.set_modal(Some(modal(Modal {
            title: t!("CUSTOM COMMAND · cấu hình JSON"),
            parent,
            lines: vec![
                t!("Thêm customCommands vào cấu hình hoặc nhập workspace có cấu hình này."),
                t!("Chỉ nhận Git read-only; không chạy shell hoặc executable tùy ý."),
                serde_json::to_string_pretty(&example).unwrap_or_default(),
                t!("{sha}, {branch}, {path} được thay vào từng đối số, không chèn vào shell."),
            ],
            ..Modal::default()
        })));
        return;
    }
    let Some(root) = root else { return };
    let items = commands
        .into_iter()
        .map(|command| {
            let root = root.clone();
            let label = command.name.clone();
            MenuItem::new(
                label,
                act(move |app| {
                    let (root, command) = (root.clone(), command.clone());
                    async move {
                        let parent = app.modal();
                        let revision = app.view_revision();
                        let inner = app.clone();
                        run(
                            &app,
                            safe(&command.name),
                            async move {
                                let app = inner;
                                let graph = app.graph();
                                let sha = graph.as_ref().and_then(|g| g.borrow().selected_commit().map(|c| c.sha.clone())).unwrap_or_else(|| "HEAD".into());
                                let branch = graph.as_ref().and_then(|g| g.borrow_mut().selected_branch().reference).unwrap_or_else(|| {
                                    format!("refs/heads/{}", app.s.borrow().snapshots.get(&root).map(|s| s.branch.clone()).unwrap_or_else(|| "dev".into()))
                                });
                                let path = graph.as_ref().and_then(|g| g.borrow().data.file_path.clone()).unwrap_or_default();
                                let values = kapygit_core::git::custom::CommandValues { sha, branch, path };
                                let output = app.work_as::<String>(editing::custom_read(&root, command.clone(), values), 1).await?;
                                if revision == app.view_revision() {
                                    app.set_modal(Some(modal(Modal {
                                        title: command.name.clone(),
                                        lines: redact(&output).split('\n').map(str::to_string).collect(),
                                        parent,
                                        ..Modal::default()
                                    })));
                                }
                                Ok(())
                            },
                            None,
                            false,
                        )
                        .await;
                        Ok(())
                    }
                }),
            )
            .glyph(kapygit_tui::render::icons::Glyph::Terminal)
        })
        .collect();
    flows::child_menu(app, &t!("CUSTOM COMMAND · chỉ đọc"), items);
}

async fn menu_keys(app: &Shared, view: &ModalRef, text: &Option<String>, key: &Key) -> R {
    let k = name(key);
    let len = view.borrow().menu.len();
    match k {
        "escape" => app.set_modal(back_target(view)),
        "up" => view.borrow_mut().offset -= 1,
        "down" => view.borrow_mut().offset += 1,
        "pageup" => view.borrow_mut().offset -= 8,
        "pagedown" => view.borrow_mut().offset += 8,
        "home" => view.borrow_mut().offset = 0,
        "end" => view.borrow_mut().offset = (len.max(1) - 1) as isize,
        "return" => {
            let offset = view.borrow().offset;
            let item = if offset >= 0 { view.borrow().menu.get(offset as usize).cloned() } else { None };
            if let Some(item) = item {
                if let Some(action) = item.action {
                    action(app.clone()).await?;
                } else if let Some(k) = item.key {
                    app.set_modal(None);
                    input(app.clone(), Some(k.clone()), self::key(&k), true, false).await?;
                }
            }
        }
        _ => {
            let (searchable, command_context, repo_picker, parent) = {
                let m = view.borrow();
                (m.command_context.is_some() || m.repo_picker, m.command_context, m.repo_picker, m.parent.clone())
            };
            if searchable && (text.is_some() || k == "backspace") && !key.ctrl && !key.meta {
                let query = {
                    let m = view.borrow();
                    let current = m.query.clone().unwrap_or_default();
                    if k == "backspace" {
                        let mut chars: Vec<char> = current.chars().collect();
                        chars.pop();
                        chars.into_iter().collect()
                    } else {
                        let next = current + &safe(s(text));
                        kapygit_core::workspace::utf16_prefix(&next, 1000)
                    }
                };
                let menu = if repo_picker {
                    flows::repo_picker_items(app, &query, parent.as_ref().expect("picker parent"))
                } else {
                    flows::command_items(app, command_context.unwrap_or(Context::Tools), &query, parent)
                };
                let mut m = view.borrow_mut();
                m.title = if repo_picker {
                    t!("CHỌN REPO · danh sách Workspace")
                } else {
                    t!("TÌM LỆNH · {0}", if query.is_empty() { t!("gõ để lọc") } else { query.clone() })
                };
                m.query = Some(query);
                m.menu = menu;
                m.offset = 0;
            }
        }
    }
    Ok(())
}

fn log_keys(app: &Shared, t_: &str, k: &str) {
    let page = app.s.borrow().visible_log_rows as isize;
    let app2 = app.clone();
    let journal = app2.journal.borrow();
    let roots = app.config().repos.clone();
    let selected = {
        let mut s = app.s.borrow_mut();
        let browser = &mut s.log_browser;
        match (k, t_) {
            ("up", _) | (_, "k") => browser.move_by(&journal, -1),
            ("down", _) | (_, "j") => browser.move_by(&journal, 1),
            ("pageup", _) => browser.move_by(&journal, -page),
            ("pagedown", _) => browser.move_by(&journal, page),
            ("home", _) => browser.jump(&journal, false),
            ("end", _) => browser.jump(&journal, true),
            ("return", _) => {
                return {
                    let entry = browser.selected(&journal);
                    drop(s);
                    if let Some(entry) = entry {
                        app.log_details(&entry);
                    }
                };
            }
            (_, "r") => browser.cycle_repo(&journal, &roots),
            (_, "v") => browser.cycle_level(),
            (_, "e") => browser.toggle_errors(),
            (_, "s") => browser.toggle_session(&journal),
            (_, "f") => browser.toggle_live(&journal),
            (_, "0") => browser.reset_filters(),
            (_, "/") => {
                let query = browser.filter.query.clone().unwrap_or_default();
                drop(s);
                app.set_prompt(Some(prompt("search", t!("Tìm log:"), query)));
                return;
            }
            (_, "p") => {
                drop(s);
                let lines = vec![
                    t!("Tệp: {0}", journal.file.display()),
                    t!("Định dạng: JSONL · UTF-8"),
                    t!("Xoay vòng: {0} MiB/tệp · 3 tệp", flows::js_number(journal.max_bytes as f64 / 1024.0 / 1024.0)),
                    t!("TUI nạp tối đa: {0} bản ghi gần nhất", journal.max_entries),
                    t!("Phiên hiện tại: {0}", journal.session),
                    if journal.error().is_empty() {
                        t!("Log được ghi tự động; khi thoát, ứng dụng chờ ghi xong trước khi đóng.")
                    } else {
                        journal.error()
                    },
                ];
                app.set_modal(Some(modal(Modal { title: "LOG STORAGE".into(), back_to_logs: true, lines, ..Modal::default() })));
                return;
            }
            _ => {}
        }
        None::<()>
    };
    let _ = selected;
}

/// Keys on the Workspace page (repo list, branch list and overview).
async fn workspace_keys(app: &Shared, text: &Option<String>, key: &Key) -> R {
    let visible = app.visible_repos();
    let root = {
        let s = app.s.borrow();
        if visible.contains(&s.repo_cursor) { s.config.repos.get(s.repo_cursor).cloned() } else { None }
    };
    let t_ = s(text);
    let k = name(key);
    let pane = app.s.borrow().pane;
    if (t_ == "p" || t_ == "P") && root.is_some() {
        flows::transfer_workspace_branch(app, if t_ == "p" { TransferKind::Pull } else { TransferKind::Push }).await;
        app.render();
        return Ok(());
    }
    if t_ == "u" && root.is_some() {
        flows::pull_all_workspace(app).await;
        app.render();
        return Ok(());
    }
    if t_ == "o" && root.is_some() {
        let root = root.clone().unwrap();
        let list: Vec<&'static kapygit_core::actions::Action> = flows::REPO_MENU.iter().map(|id| App::find_action(id)).collect();
        let menu = flows::action_items(app, &list, "workspace", None, &HashSet::new(), false);
        app.set_modal(Some(modal(Modal { title: format!("ACTIONS · {}", app.label(&root)), kind: Some(ModalKind::Menu), menu, ..Modal::default() })));
    } else if k == "return" && root.is_some() {
        let root = root.clone().unwrap();
        if pane == 0 {
            app.s.borrow_mut().pane = 2;
        } else if pane == 2 {
            flows::details(app, &root);
        } else if let Some(branch) = {
            let cursor = app.s.borrow().branch_cursor;
            app.branches().get(cursor).cloned()
        } {
            let protected = is_protected_branch(&branch.name, &app.protected());
            let lines = [
                format!("Repo: {}", app.label(&root)),
                format!("Branch: {}", branch.name),
                t!("Upstream: {0}", if branch.upstream.is_empty() { t!("Chưa có") } else { branch.upstream.clone() }),
                format!("Ahead: {} · behind: {}", branch.ahead, branch.behind),
                if protected { t!("Nhánh được bảo vệ · chỉ xem/pull.") } else { t!("Space để chọn/bỏ nhánh nguồn trong danh sách.") },
            ];
            app.message(&format!("BRANCH · {}", branch.name), &lines.join("\n"));
        }
    } else if k == "tab" {
        let order = [0usize, 2, 1];
        let position = order.iter().position(|&p| p == pane).unwrap_or(0);
        app.s.borrow_mut().pane = order[(position + if key.shift { 2 } else { 1 }) % 3];
    } else if k == "left" || k == "right" {
        app.s.borrow_mut().pane = if k == "left" { 0 } else { 1 };
    } else if k == "up" || t_ == "k" {
        if pane == 1 {
            let mut s = app.s.borrow_mut();
            s.branch_cursor = s.branch_cursor.saturating_sub(1);
        } else if pane == 0 {
            app.step_repo(-1);
        }
    } else if k == "down" || t_ == "j" {
        if pane == 1 {
            let count = app.branches().len();
            let mut s = app.s.borrow_mut();
            s.branch_cursor = (s.branch_cursor + 1).min(count.saturating_sub(1));
        } else if pane == 0 {
            app.step_repo(1);
        }
    } else if pane != 2 && ["home", "end", "pageup", "pagedown"].contains(&k) {
        let delta: isize = match k {
            "home" => isize::MIN,
            "end" => isize::MAX,
            "pageup" => -8,
            _ => 8,
        };
        if pane == 1 {
            let count = app.branches().len() as isize;
            let mut s = app.s.borrow_mut();
            let next = if delta == isize::MIN {
                0
            } else if delta == isize::MAX {
                count - 1
            } else {
                s.branch_cursor as isize + delta
            };
            s.branch_cursor = next.clamp(0, (count - 1).max(0)) as usize;
        } else {
            app.step_repo(delta);
        }
    } else if k == "space" && root.is_some() {
        let root = root.clone().unwrap();
        if pane == 0 {
            let check = !app.s.borrow().checked.contains(&root);
            set_checked(app, vec![root], check);
        } else if pane == 1 {
            let name = app.branches().get(app.s.borrow().branch_cursor).map(|b| b.name.clone());
            let protected = app.protected();
            let mut s = app.s.borrow_mut();
            if let (Some(name), Some(picks)) = (name, s.selected.get_mut(&root))
                && !is_protected_branch(&name, &protected)
                && !picks.remove(&name)
            {
                picks.insert(name);
            }
        }
    } else if t_ == "v" {
        if pane == 0 {
            let repos: Vec<String> = {
                let s = app.s.borrow();
                visible.iter().filter_map(|&i| s.config.repos.get(i).cloned()).collect()
            };
            if !repos.is_empty() {
                let check = {
                    let s = app.s.borrow();
                    repos.iter().any(|r| !s.checked.contains(r))
                };
                set_checked(app, repos, check);
            }
        } else if pane == 1
            && let Some(root) = root.clone()
        {
            let protected = app.protected();
            let allowed: BTreeSet<String> = app.branches().iter().filter(|b| !is_protected_branch(&b.name, &protected)).map(|b| b.name.clone()).collect();
            let mut s = app.s.borrow_mut();
            let all = s.selected.get(&root).map(|p| p.len()) == Some(allowed.len());
            s.selected.insert(root, if all { BTreeSet::new() } else { allowed });
        }
    } else if (t_ == "n" || t_ == "N") && !app.config().repos.is_empty() {
        flows::jump_to_attention(app, if t_ == "n" { 1 } else { -1 });
    } else if t_ == "V" {
        flows::cycle_repo_filter(app);
    } else if t_ == "a" {
        app.set_prompt(Some(path_prompt("add", t!("Đường dẫn repo:"), app.current().as_deref())));
    } else if t_ == "s" {
        app.set_prompt(Some(path_prompt("scan", t!("Thư mục quét:"), app.current().as_deref())));
    } else if t_ == "t" {
        match root.clone() {
            Some(current) => app
                .set_prompt(Some(Prompt {
                    root: Some(current), ..prompt("repo-target", t!("Nhánh đích repo (trống = kế thừa):"), app.target_for(None))
                })),
            None => app.set_prompt(Some(prompt("target", t!("Nhánh merge mặc định:"), app.config().target.clone()))),
        }
    } else if t_ == "r" {
        let inner = app.clone();
        let operation = Operation::new(t!("Đọc lại trạng thái")).over(&app.config().repos, "status").success(t!("Đã đọc lại trạng thái"));
        run_operation(
            app,
            operation,
            async move {
                flows::refresh(&inner, false, None).await;
                Ok(())
            },
            None,
            false,
        )
        .await;
    } else if t_ == "e" && root.is_some() {
        let root = root.clone().unwrap();
        let name = repo_info(&app.config(), &root).name;
        app.set_prompt(Some(Prompt { root: Some(root), ..prompt("name", t!("Tên hiển thị:"), name) }));
    } else if t_ == "E" && root.is_some() {
        flows::rename_repo(app, root.as_deref().unwrap());
    } else if t_ == "i" && root.is_some() {
        flows::details(app, root.as_deref().unwrap());
    } else if t_ == "g" && root.is_some() {
        flows::load_graph(app, root.clone().unwrap(), None, 200, false, true).await;
    } else if t_ == "c" && root.is_some() {
        flows::check_repos(app, vec![root.clone().unwrap()]);
    } else if t_ == "K" && root.is_some() {
        flows::quick_commit(app, root.clone().unwrap()).await;
    } else if t_ == "Z" && root.is_some() {
        flows::quick_stash(app, root.clone().unwrap(), None, None).await;
    } else if t_ == "C" {
        flows::check_repos(app, app.config().repos.clone());
    } else if t_ == "w" {
        // The workers are shown in Settings.
        flows::open_settings(app).await;
    } else if t_ == "F" {
        let inner = app.clone();
        let operation = Operation::new("Fetch all").over(&app.config().repos, "fetch").success(t!("Đã fetch {0} repo", app.config().repos.len()));
        run_operation(app, operation, async move { flows::fetch_all_repos(&inner).await }, None, true).await;
    } else if t_ == "f" && root.is_some() {
        let (inner, root) = (app.clone(), root.clone().unwrap());
        let operation =
            Operation::new(t!("Đồng bộ · {0}", app.label(&root))).over(std::slice::from_ref(&root), "sync").success(t!("Đã đồng bộ {0}", app.label(&root)));
        run_operation(
            app,
            operation,
            async move {
                let import = inner.config().import_remote_branches != Some(false);
                inner.work(jobs::sync(vec![root], import)).await?;
                flows::wait_metadata(&inner).await;
                Ok(())
            },
            None,
            true,
        )
        .await;
    } else if t_ == "m" && root.is_some() {
        let root = root.clone().unwrap();
        merge_with_target(app, vec![root], false, Vec::new(), t!("Đồng bộ và xem trước merge"));
    } else if t_ == "b" {
        let roots: Vec<String> = {
            let s = app.s.borrow();
            s.config.repos.iter().filter(|r| s.checked.contains(*r)).cloned().collect()
        };
        merge_with_target(app, roots, false, Vec::new(), t!("Đồng bộ và xem trước merge"));
    } else if t_ == "B" {
        // Repos added by starting inside their folder stay out of Merge all until checked once.
        // An unchecked repo stays out too, whether or not its mark was saved yet.
        let config = app.config();
        let checked = app.s.borrow().checked.clone();
        let skipped: Vec<String> = config
            .repos
            .iter()
            .filter(|r| !checked.contains(*r) || config.metadata.as_ref().and_then(|m| m.get(*r)).and_then(|i| i.merge_all) == Some(false))
            .cloned()
            .collect();
        let roots: Vec<String> = config.repos.iter().filter(|r| !skipped.contains(r)).cloned().collect();
        merge_with_target(app, roots, true, skipped, t!("Đồng bộ và xem trước merge"));
    } else if t_ == "x" && root.is_some() {
        let root = root.clone().unwrap();
        let action_root = root.clone();
        app.set_modal(Some(modal(Modal {
            title: t!("BỎ REPO KHỎI DANH SÁCH"),
            lines: vec![root.clone(), String::new(), t!("Chỉ sửa cấu hình; thư mục repo giữ nguyên.")],
            confirm: true,
            primary: Some(t!("Bỏ khỏi danh sách")),
            danger: Some(true),
            done: Some(t!("Đã bỏ {0} khỏi danh sách", app.label(&root))),
            action: Some(act(move |app| {
                let root = action_root.clone();
                async move {
                    let key = root.clone();
                    flows::persist(&app, move |current| {
                        let mut next = current.clone();
                        next.repos.retain(|r| *r != key);
                        if let Some(metadata) = next.metadata.as_mut() {
                            metadata.remove(&key);
                        }
                        Ok(next)
                    })
                    .await?;
                    {
                        let mut s = app.s.borrow_mut();
                        s.checked.remove(&root);
                        s.snapshots.remove(&root);
                        s.selected.remove(&root);
                        s.known.remove(&root);
                        s.errors.remove(&root);
                        s.graph_repos.remove(&root);
                        s.read_epochs.remove(&root);
                    }
                    app.log(&t!("Đã bỏ {0} khỏi danh sách", root), LogContext::action("repo.remove").repo(&root));
                    Ok(())
                }
            })),
            ..Modal::default()
        })));
    } else if t_ == "A" && root.is_some() {
        let root = root.clone().unwrap();
        let action_root = root.clone();
        app.set_modal(Some(modal(Modal {
            title: t!("HỦY MERGE ĐANG CHỜ"),
            primary: Some("Abort".into()),
            danger: Some(true),
            done: Some(t!("Đã hủy merge đang chờ")),
            lines: vec![root, t!("git merge --abort sẽ bỏ các chỉnh sửa xử lý xung đột của merge hiện tại.")],
            confirm: true,
            action: Some(act(move |app| {
                let root = action_root.clone();
                async move {
                    app.work(jobs::abort(&root)).await?;
                    app.s.borrow_mut().merge_resume = None;
                    Ok(())
                }
            })),
            ..Modal::default()
        })));
    } else if t_ == "l" {
        flows::show_logs(app, None);
    } else if t_ == "L" && root.is_some() {
        flows::show_logs(app, root.clone());
    }
    flows::save_context_soon(app);
    app.render();
    Ok(())
}

fn utf16_chars(value: &str) -> Vec<char> {
    value.chars().collect()
}

/// Keys for the folder list of a path prompt; `false` leaves the key to the text field.
/// ↑↓ and PgUp/PgDn highlight a folder, Tab (or → at the end of the text) opens it, and Enter
/// takes the highlighted folder as the value before the prompt is submitted.
fn folder_keys(app: &Shared, prompt: &PromptRef, key: &Key, at_end: bool) -> bool {
    let k = name(key);
    let mut p = prompt.borrow_mut();
    p.refresh_folders();
    let highlighted = p.folders.as_ref().and_then(|b| b.selected.and_then(|index| b.listing.folders.get(index)).cloned());
    match k {
        "up" | "down" | "pageup" | "pagedown" => {
            p.step_folder(match k {
                "up" => -1,
                "down" => 1,
                "pageup" => -8,
                _ => 8,
            });
            true
        }
        "tab" if !key.shift => {
            let moved = if highlighted.is_some() { p.open_folder(None) } else { p.complete_folder() };
            if !moved {
                // Nothing to open or complete: Tab goes on to the buttons, as in other prompts.
                drop(p);
                app.s.borrow_mut().dialog_focus = 1;
            }
            true
        }
        "right" if at_end && highlighted.is_some() => p.open_folder(None),
        // `..` is for moving up, never an answer.
        "return" if highlighted.as_ref().is_some_and(|folder| folder.up) => p.open_folder(None),
        "return" => {
            if let Some(folder) = highlighted {
                p.value = folder.value;
                p.cursor = None;
            }
            false
        }
        _ => false,
    }
}

/// Keys while a prompt (dialog field or inline search) is open.
async fn prompt_keys(app: &Shared, text: &Option<String>, key: &Key) -> R {
    let Some(prompt_ref) = app.prompt() else { return Ok(()) };
    let k = name(key);
    let (mut chars, cursor, before, kind) = {
        let p = prompt_ref.borrow();
        let chars = utf16_chars(&p.value);
        let cursor = p.cursor.unwrap_or(chars.len()).min(chars.len());
        (chars, cursor, p.value.clone(), p.kind)
    };
    if prompt_ref.borrow().folders.is_some() && folder_keys(app, &prompt_ref, key, cursor >= chars.len()) {
        app.render();
        return Ok(());
    }
    if k == "escape" {
        let origin = prompt_ref.borrow().origin;
        if kind == "repo-search"
            && let Some(origin) = origin
        {
            let mut s = app.s.borrow_mut();
            s.repo_cursor = origin;
            s.branch_cursor = 0;
        }
        app.set_prompt(None);
    } else if kind == "repo-search" && (k == "up" || k == "down") {
        flows::step_repo_match(app, if k == "up" { -1 } else { 1 });
    } else if !prompt_ref.borrow().history.is_empty() && (k == "up" || k == "down") {
        // ↑ walks back through the history, ↓ forward and finally to what was typed.
        let mut p = prompt_ref.borrow_mut();
        let next = match (p.history_index, k == "up") {
            (None, true) => Some(0),
            (Some(index), true) => Some((index + 1).min(p.history.len() - 1)),
            (Some(0), false) | (None, false) => None,
            (Some(index), false) => Some(index - 1),
        };
        if p.history_index.is_none() && next.is_some() {
            p.typed = Some(p.value.clone());
        }
        p.value = match next {
            Some(index) => p.history[index].clone(),
            None => p.typed.take().unwrap_or_else(|| p.value.clone()),
        };
        p.history_index = next;
        p.cursor = None;
        p.error = None;
    } else if key.ctrl && k == "u" {
        let mut p = prompt_ref.borrow_mut();
        p.value.clear();
        p.cursor = Some(0);
        p.error = None;
    } else if key.ctrl && k == "w" {
        let head: String = chars[..cursor].iter().collect();
        // /\S+\s*$/: drop the last word and the spaces after it.
        let trimmed = head.trim_end_matches(char::is_whitespace);
        let word_start = trimmed.char_indices().rev().find(|(_, c)| c.is_whitespace()).map(|(i, c)| i + c.len_utf8()).unwrap_or(0);
        let head = if trimmed.len() < head.len() || !trimmed.is_empty() { head[..word_start].to_string() } else { head };
        let tail: String = chars[cursor..].iter().collect();
        let mut p = prompt_ref.borrow_mut();
        p.cursor = Some(head.chars().count());
        p.value = head + &tail;
        p.error = None;
    } else if k == "left" {
        prompt_ref.borrow_mut().cursor = Some(cursor.saturating_sub(1));
    } else if k == "right" {
        prompt_ref.borrow_mut().cursor = Some((cursor + 1).min(chars.len()));
    } else if k == "home" {
        prompt_ref.borrow_mut().cursor = Some(0);
    } else if k == "end" {
        prompt_ref.borrow_mut().cursor = Some(chars.len());
    } else if k == "backspace" {
        if cursor > 0 {
            chars.remove(cursor - 1);
        }
        let mut p = prompt_ref.borrow_mut();
        p.value = chars.iter().collect();
        p.cursor = Some(cursor.saturating_sub(1));
        p.error = None;
    } else if k == "delete" {
        if cursor < chars.len() {
            chars.remove(cursor);
        }
        let mut p = prompt_ref.borrow_mut();
        p.value = chars.iter().collect();
        p.cursor = Some(cursor);
        p.error = None;
    } else if k == "return" {
        submit_prompt(app, prompt_ref.clone()).await;
        return Ok(());
    } else if let Some(typed) = text.as_ref().filter(|_| !key.ctrl && !key.meta && !["up", "down", "tab"].contains(&k)) {
        let inserted: Vec<char> = safe(typed).chars().take(1000usize.saturating_sub(chars.len())).collect();
        let count = inserted.len();
        chars.splice(cursor..cursor, inserted);
        let mut p = prompt_ref.borrow_mut();
        p.value = chars.iter().collect();
        p.cursor = Some(cursor + count);
        p.error = None;
    }
    if app.prompt().is_some_and(|p| p.borrow().kind == "repo-search" && p.borrow().value != before) {
        flows::follow_repo_search(app);
    }
    app.render();
    Ok(())
}

async fn submit_prompt(app: &Shared, p: PromptRef) {
    let parent = app.modal();
    let revision = app.view_revision();
    let form = Rc::new(ActiveForm { prompt: p.clone(), parent: parent.clone() });
    {
        let mut s = app.s.borrow_mut();
        s.prompt = None;
        s.active_form = Some(form.clone());
    }
    let result = submit(app, &p).await;
    if let Err(error) = result
        && revision == app.view_revision()
    {
        let mut s = app.s.borrow_mut();
        s.modal = parent;
        p.borrow_mut().error = Some(redact(&error));
        s.prompt = Some(p.clone());
        s.dialog_focus = 0;
    }
    {
        let mut s = app.s.borrow_mut();
        if s.active_form.as_ref().is_some_and(|f| Rc::ptr_eq(f, &form)) {
            s.active_form = None;
        }
    }
    app.render();
}

async fn submit(app: &Shared, p: &PromptRef) -> R {
    let (kind, value, root, sha, draft, origin) = {
        let p = p.borrow();
        (p.kind, p.value.clone(), p.root.clone(), p.sha.clone(), p.draft_name.clone(), p.origin)
    };
    let _ = origin;
    let revision = app.view_revision();
    match kind {
        "tool-value" | "commit-message" => {
            let accept = p.borrow().accept.clone();
            if let Some(accept) = accept {
                accept(app.clone(), value).await?;
            }
            return Ok(());
        }
        "inspect-search" => {
            if let Some(browser) = app.inspect() {
                let mut b = browser.borrow_mut();
                b.query = value;
                b.cursor = 0;
                b.preview.clear();
            }
            return Ok(());
        }
        "repo-search" => {
            // The cursor already follows the typed text; an unmatched query stays open.
            if !value.trim().is_empty() && app.repo_matches(&value).is_empty() {
                p.borrow_mut().error = Some(t!("Không tìm thấy repository phù hợp."));
                app.s.borrow_mut().prompt = Some(p.clone());
            } else {
                flows::save_context_soon(app);
            }
            return Ok(());
        }
        "history-path" => {
            if let Some(browser) = app.graph() {
                let (root, reference, limit) = {
                    let mut b = browser.borrow_mut();
                    b.data.file_path = Some(value.trim().to_string()).filter(|v| !v.is_empty());
                    (b.data.root.to_string_lossy().into_owned(), b.data.reference.clone(), b.data.limit)
                };
                flows::load_graph(app, root, reference, limit, true, false).await;
            }
            return Ok(());
        }
        "branch-rename" => {
            let (root, name) = (root.unwrap_or_default(), value.trim().to_string());
            let branch = BranchSelection { name: draft.unwrap_or_default(), sha: sha.unwrap_or_default() };
            if name.is_empty() {
                return Err(t!("Vui lòng nhập tên branch."));
            }
            let parent = app.modal();
            let (action_root, action_name, action_branch, action_parent) = (root.clone(), name.clone(), branch.clone(), parent.clone());
            app.set_modal(Some(modal(Modal {
                title: t!("ĐỔI TÊN BRANCH LOCAL"),
                primary: Some(t!("Đổi tên")),
                done: Some(t!("Đã đổi tên branch {0} → {1}", branch.name, name)),
                lines: vec![
                    format!("Repo: {}", app.label(&root)),
                    format!("{} → {name}", branch.name),
                    format!("SHA: {}", branch.sha),
                    t!("Chỉ đổi tên local; không đổi branch remote."),
                ],
                confirm: true,
                parent,
                back_to_graph: true,
                action: Some(act(move |app| {
                    let (root, name, branch, parent) = (action_root.clone(), action_name.clone(), action_branch.clone(), action_parent.clone());
                    async move {
                        app.work(editing::branch_rename(&root, branch.clone(), &name, app.protected())).await?;
                        if let Some(graph) = app.graph() {
                            let (reference, limit, file_path) = {
                                let d = &graph.borrow().data;
                                let old = format!("refs/heads/{}", branch.name);
                                (
                                    if d.reference.as_deref() == Some(old.as_str()) { Some(format!("refs/heads/{name}")) } else { d.reference.clone() },
                                    d.limit,
                                    d.file_path.clone(),
                                )
                            };
                            let data = app.work_as::<GraphData>(editing::graph(&root, reference, limit, file_path), 1).await?;
                            let mut g = graph.borrow_mut();
                            g.replace(data, true);
                            g.branch_query.clear();
                            g.branch_cursor = g.options().iter().position(|o| o.branch.as_ref().is_some_and(|b| b.name == name)).unwrap_or(0);
                        }
                        app.set_modal(parent);
                        Ok(())
                    }
                })),
                ..Modal::default()
            })));
            return Ok(());
        }
        "branch-name" => {
            let (root, name, sha) = (root.unwrap_or_default(), value.trim().to_string(), sha.unwrap_or_default());
            if name.is_empty() {
                return Err(t!("Vui lòng nhập tên branch mới, ví dụ feature/login."));
            }
            let parent = app.modal();
            let from_inspect = parent.as_ref().is_some_and(|p| p.borrow().kind == Some(ModalKind::Inspect));
            let back_to_graph = parent.as_ref().is_some_and(|p| p.borrow().kind == Some(ModalKind::Graph));
            let (a_root, a_name, a_sha, a_parent) = (root.clone(), name.clone(), sha.clone(), parent.clone());
            app.set_modal(Some(modal(Modal {
                title: t!("TẠO BRANCH LOCAL"),
                back_to_graph,
                parent,
                confirm: true,
                primary: Some(t!("Tạo")),
                done: Some(t!("Đã tạo branch local {0}", name)),
                lines: vec![
                    format!("Repo: {}", app.label(&root)),
                    format!("Branch: {name}"),
                    t!("Commit gốc: {0}", sha),
                    String::new(),
                    t!("Tạo branch local tại commit này; giữ nguyên branch đang checkout và working tree."),
                ],
                action: Some(act(move |app| {
                    let (root, name, sha, parent) = (a_root.clone(), a_name.clone(), a_sha.clone(), a_parent.clone());
                    async move {
                        if from_inspect {
                            let revision = app.view_revision();
                            app.work(editing::branch_create(&root, &name, &sha, app.protected())).await?;
                            if let Some(browser) = parent.as_ref().and_then(|p| p.borrow().browser.clone()) {
                                let kind = browser.borrow().data.kind;
                                let data = app.work_as::<InspectData>(editing::inspect(&root, kind), 1).await?;
                                browser.borrow_mut().replace(data);
                            }
                            if revision == app.view_revision() {
                                app.set_modal(parent);
                            }
                            Ok(())
                        } else {
                            flows::apply_graph_branch(&app, flows::BranchRequest::Create { root, name, sha }).await
                        }
                    }
                })),
                ..Modal::default()
            })));
            return Ok(());
        }
        "tag-name" => {
            if value.trim().is_empty() {
                return Err(t!("Vui lòng nhập tên tag."));
            }
            app.set_prompt(Some(Prompt {
                root,
                sha,
                draft_name: Some(value.trim().to_string()),
                ..prompt("tag-message", t!("Chú thích (bỏ trống = lightweight):"), "")
            }));
            return Ok(());
        }
        "tag-message" => {
            let (root, name, sha, annotation) = (root.unwrap_or_default(), draft.unwrap_or_default(), sha.unwrap_or_default(), value.trim().to_string());
            let parent = app.modal();
            let from_inspect = parent.as_ref().is_some_and(|p| p.borrow().kind == Some(ModalKind::Inspect));
            let back_to_graph = parent.as_ref().is_some_and(|p| p.borrow().kind == Some(ModalKind::Graph));
            let mut lines = vec![
                format!("Repo: {}", app.label(&root)),
                format!("Tag: {name}"),
                format!("Commit: {sha}"),
                t!("Loại: {0}", if annotation.is_empty() { "Lightweight".to_string() } else { t!("Annotated (có chú thích)") }),
            ];
            if !annotation.is_empty() {
                lines.push(t!("Chú thích: {0}", annotation));
            }
            lines.push(String::new());
            lines.push(t!("Tạo tại commit đã chọn, chưa push lên remote."));
            let action_parent = parent.clone();
            app.set_modal(Some(modal(Modal {
                title: t!("TẠO TAG"),
                back_to_graph,
                parent,
                confirm: true,
                primary: Some(t!("Tạo")),
                done: Some(t!("Đã tạo tag {0}", name)),
                lines,
                action: Some(act(move |app| {
                    let (root, parent) = (root.clone(), action_parent.clone());
                    let task = editing::tag_create(&root, &name, &sha, &annotation);
                    async move {
                        if from_inspect {
                            let revision = app.view_revision();
                            app.work(task).await?;
                            if let Some(browser) = parent.as_ref().and_then(|p| p.borrow().browser.clone()) {
                                let kind = browser.borrow().data.kind;
                                let data = app.work_as::<InspectData>(editing::inspect(&root, kind), 1).await?;
                                browser.borrow_mut().replace(data);
                                if kind == InspectKind::Tags {
                                    flows::load_tag_remotes(&app, &browser, &root, true);
                                }
                            }
                            if revision == app.view_revision() {
                                app.set_modal(parent);
                            }
                            Ok(())
                        } else {
                            flows::apply_graph_tag(&app, task).await
                        }
                    }
                })),
                ..Modal::default()
            })));
            return Ok(());
        }
        _ => {}
    }
    if value.trim().is_empty() && ["add", "scan", "target"].contains(&kind) {
        return Err(t!("Vui lòng nhập giá trị trước khi tiếp tục."));
    }
    match kind {
        "repo-name" => {
            let root = root.unwrap_or_default();
            let name = flows::rename_display(&root, &value);
            let (inner, r, n) = (app.clone(), root.clone(), name.clone());
            let graph = kind_of(&app.modal()) == Some(ModalKind::Graph);
            run(
                app,
                t!("Đổi tên hiển thị"),
                async move {
                    if !inner.config().repos.contains(&r) {
                        return Err(t!("Repo chưa được thêm vào quản lý."));
                    }
                    let (key, value) = (r.clone(), n.clone());
                    flows::persist(&inner, move |current| update_repo_info(current, &key, |info| info.name = value.clone())).await?;
                    inner.log(&t!("Đổi tên hiển thị {0} thành {1}", r, n), LogContext::action("repo.rename").repo(&r).level(Level::Success));
                    Ok(())
                },
                if graph { Some(ReturnTo::Graph) } else { None },
                false,
            )
            .await;
            if app.label(&root) == safe(&name) {
                app.notify(&t!("Đã đổi tên hiển thị thành {0}", name), NoticeLevel::Success);
            }
        }
        "name" => {
            let root = root.unwrap_or_default();
            let notes = repo_info(&app.config(), &root).notes;
            app.set_prompt(Some(Prompt {
                draft_name: Some(flows::rename_display(&root, &value)), root: Some(root), ..prompt("notes", t!("Ghi chú:"), notes)
            }));
        }
        "notes" => {
            // Name and notes are saved here; the group step that follows can be left as it is.
            let root = root.unwrap_or_default();
            let (name, notes) = (draft.unwrap_or_default(), kapygit_core::workspace::utf16_prefix(value.trim(), 1000));
            let (inner, r) = (app.clone(), root.clone());
            run(
                app,
                t!("Lưu cấu hình"),
                async move {
                    let key = r.clone();
                    flows::persist(&inner, move |current| {
                        update_repo_info(current, &key, |info| {
                            info.name = name.clone();
                            info.notes = notes.clone();
                        })
                    })
                    .await?;
                    inner.log(&t!("Đã lưu tên hiển thị và ghi chú"), LogContext::action("repo.edit").repo(&r).level(Level::Success));
                    Ok(())
                },
                None,
                false,
            )
            .await;
            if app.config().repos.contains(&root) {
                let group = repo_info(&app.config(), &root).group.unwrap_or_default();
                app.set_prompt(Some(Prompt { root: Some(root), ..prompt("group", t!("Nhóm (trống = không nhóm; V lọc theo nhóm):"), group) }));
            }
        }
        "search" => {
            app.s.borrow_mut().log_browser.search(value.trim());
            app.set_modal(Some(screen(ModalKind::Logs)));
        }
        "graph-search" => {
            if let Some(browser) = app.graph() {
                browser.borrow_mut().search(value.trim());
                app.set_modal(Some(screen(ModalKind::Graph)));
            }
        }
        "diff-search" => {
            if let Some(browser) = app.commit_browser() {
                browser.borrow_mut().search(value.trim());
                app.set_modal(Some(screen(ModalKind::Commit)));
            }
        }
        "worker-count" => {
            flows::set_worker_count(app, value.trim().parse::<f64>().unwrap_or(f64::NAN)).await;
        }
        "protected-branches" => {
            let inner = app.clone();
            run(
                app,
                t!("Lưu nhánh bảo vệ"),
                async move {
                    let parts: Vec<String> = value.split(|c: char| c.is_whitespace() || c == ',' || c == ';').map(str::to_string).collect();
                    let names = protected_branch_names(&parts);
                    let cwd = inner.current().map(std::path::PathBuf::from).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
                    for name in &names {
                        git(&cwd, &["check-ref-format", "--branch", name]).map_err(|e| e.to_string())?;
                    }
                    let saved = names.clone();
                    flows::persist(&inner, move |current| Ok(Config { protected_branches: Some(saved.clone()), ..current.clone() })).await?;
                    {
                        let mut s = inner.s.borrow_mut();
                        for picks in s.selected.values_mut() {
                            picks.retain(|name| !is_protected_branch(name, &names));
                        }
                    }
                    if let Some(browser) = inner.settings() {
                        let mut b = browser.borrow_mut();
                        b.protected_branches = names.clone();
                        b.notice = t!("Đã lưu nhánh bảo vệ. main/master luôn được giữ.");
                    }
                    flows::save_context_soon(&inner);
                    if revision == inner.view_revision() {
                        inner.set_modal(Some(screen(ModalKind::Settings)));
                    }
                    Ok(())
                },
                Some(ReturnTo::Settings),
                false,
            )
            .await;
        }
        "identity" if app.settings().is_some() => {
            let (scope, identity_key) = {
                let p = p.borrow();
                (p.scope.unwrap_or(IdentityScope::Global), p.identity_key.unwrap_or(IdentityKey::Name))
            };
            let inner = app.clone();
            run(
                app,
                t!("Lưu {0} ({1})", identity_key.as_str(), scope.as_str()),
                async move {
                    let data =
                        inner.work_as::<GitIdentity>(editing::config_set(root.clone(), scope, identity_key, &value, inner.config().repos.clone()), 1).await?;
                    if let Some(browser) = inner.settings() {
                        let values = if scope == IdentityScope::Global { Some(data.global.clone()) } else { data.local.clone() };
                        let actual = values.map(|v| if identity_key == IdentityKey::Name { v.name.value } else { v.email.value });
                        let mut b = browser.borrow_mut();
                        b.data = data;
                        b.notice = if actual.as_deref() == Some(value.trim()) {
                            t!("Đã lưu {0} ({1}).", identity_key.as_str(), scope.as_str())
                        } else {
                            t!("Đã ghi cấu hình; include có thể ghi đè. Nhấn i xem nguồn.")
                        };
                    }
                    if revision == inner.view_revision() {
                        inner.set_modal(Some(screen(ModalKind::Settings)));
                    }
                    Ok(())
                },
                Some(ReturnTo::Settings),
                true,
            )
            .await;
        }
        _ => {
            let inner = app.clone();
            let settings_page = kind_of(&app.modal()) == Some(ModalKind::Settings);
            run(
                app,
                t!("Lưu cấu hình"),
                async move {
                    let app = inner;
                    match kind {
                        "add" => flows::add_repos(&app, vec![value.trim().to_string()], true).await?,
                        "scan" => {
                            let roots = scan_repos(Path::new(&flows::expanded(value.trim()))).map_err(|e| e.to_string())?;
                            if roots.is_empty() {
                                return Err(t!("Không tìm thấy repo trong phạm vi 2 cấp thư mục."));
                            }
                            flows::add_repos(&app, roots, true).await?;
                        }
                        "target" | "repo-target" => {
                            let target = value.trim().to_string();
                            let config = app.config();
                            assert_merge_target(if target.is_empty() { &config.target } else { &target }, &config.protected()).map_err(|e| e.to_string())?;
                            if !target.is_empty() {
                                let cwd = root
                                    .clone()
                                    .or_else(|| app.current())
                                    .map(std::path::PathBuf::from)
                                    .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
                                git(&cwd, &["check-ref-format", "--branch", &target]).map_err(|e| e.to_string())?;
                            }
                            if kind == "repo-target" {
                                let (key, value) = (root.clone().unwrap_or_default(), target.clone());
                                flows::persist(&app, move |current| {
                                    update_repo_info(current, &key, |info| info.target = Some(value.clone()).filter(|v| !v.is_empty()))
                                })
                                .await?;
                            } else {
                                let value = target.clone();
                                flows::persist(&app, move |current| Ok(Config { target: value.clone(), ..current.clone() })).await?;
                            }
                            let repos = app.config().repos.clone();
                            for repo in &repos {
                                let target = app.target_for(Some(repo));
                                if let Some(picks) = app.s.borrow_mut().selected.get_mut(repo) {
                                    picks.remove(&target);
                                }
                            }
                            flows::save_context_soon(&app);
                            let shown = if target.is_empty() { t!("kế thừa mặc định") } else { target.clone() };
                            app.log(
                                &t!("Đổi nhánh đích thành {0}", shown),
                                LogContext { repo: root.clone(), action: Some("target.change".into()), level: None },
                            );
                            if kind_of(&app.modal()) == Some(ModalKind::Settings)
                                && let Some(browser) = app.settings()
                            {
                                flows::configure_settings(&app);
                                browser.borrow_mut().notice = t!("Đã lưu nhánh merge đích.");
                            }
                        }
                        "group" => {
                            let group = group_name(&value);
                            let (key, saved) = (root.clone().unwrap_or_default(), group.clone());
                            flows::persist(&app, move |current| update_repo_info(current, &key, |info| info.group = saved.clone())).await?;
                            let filter = app.s.borrow().repo_filter.clone();
                            if group.is_none()
                                && let RepoFilter::Group(name) = &filter
                            {
                                let config = app.config();
                                if !config.repos.iter().any(|r| config.metadata.as_ref().and_then(|m| m.get(r)).and_then(|i| i.group.as_ref()) == Some(name)) {
                                    flows::set_repo_filter(&app, RepoFilter::All);
                                }
                            }
                            let message = match &group {
                                Some(group) => t!("Đã đặt nhóm {0}", group),
                                None => t!("Đã bỏ nhóm của repo"),
                            };
                            app.log(&message, LogContext { repo: root.clone(), action: Some("repo.group".into()), level: Some(Level::Success) });
                        }
                        _ => {}
                    }
                    Ok(())
                },
                if settings_page { Some(ReturnTo::Settings) } else { None },
                kind == "add" || kind == "scan",
            )
            .await;
        }
    }
    Ok(())
}

/// Keys on the Settings page (app settings and Git identity).
async fn settings_keys(app: &Shared, text: &Option<String>, key: &Key) -> R {
    let Some(browser) = app.settings() else { return Ok(()) };
    let t_ = s(text);
    let k = name(key);
    if t_ == "o" || t_ == "d" {
        let mut b = browser.borrow_mut();
        b.section = if t_ == "o" { Section::App } else { Section::Git };
        b.notice.clear();
        drop(b);
        app.render();
        return Ok(());
    }
    let section = browser.borrow().section;
    if section == Section::App {
        let cursor = browser.borrow().app_cursor;
        if t_ == "x" {
            let default = format!("{}.export.json", app.file.display());
            flows::ask_value(
                app,
                &t!("Xuất workspace tới file JSON:"),
                &default,
                accept(|app, value| async move {
                    let target = crate::args_absolute(&value);
                    if target == app.file {
                        return Err(t!("Chọn file xuất khác cấu hình đang dùng."));
                    }
                    let path = target.clone();
                    flows::confirm_action(
                        &app,
                        &t!("XUẤT WORKSPACE"),
                        vec![target.display().to_string(), t!("Gồm cấu hình app và context repo; không gồm danh tính Git hoặc cache kết nối.")],
                        act(move |app| {
                            let path = path.clone();
                            async move {
                                flows::persist_context(&app).await?;
                                flows::export(&path, &app.config())
                            }
                        }),
                        None,
                        None,
                        None,
                        None,
                    );
                    Ok(())
                }),
            );
        } else if t_ == "I" {
            flows::ask_value(
                app,
                &t!("Nhập workspace từ file JSON:"),
                "",
                accept(|app, value| async move {
                    let config = flows::import(Path::new(&value))?;
                    flows::use_workspace(&app, config).await
                }),
            );
        } else if t_ == "s" {
            let b = browser.clone();
            flows::ask_value(
                app,
                &t!("Tên preset:"),
                "",
                accept(move |app, name| {
                    let b = b.clone();
                    async move {
                        flows::persist_context(&app).await?;
                        flows::preset(&app.file, &name, &app.config())?;
                        b.borrow_mut().notice = t!("Đã lưu preset {0}.", name);
                        Ok(())
                    }
                }),
            );
        } else if t_ == "l" {
            let revision = app.view_revision();
            let presets = flows::presets(&app.file)?;
            if revision != app.view_revision() {
                return Ok(());
            }
            let items = presets
                .into_iter()
                .map(|(name, value)| {
                    MenuItem::new(
                        name,
                        act(move |app| {
                            let value = value.clone();
                            async move { flows::use_workspace(&app, value).await }
                        }),
                    )
                    .glyph(kapygit_tui::render::icons::Glyph::Keys)
                })
                .collect();
            flows::child_menu(app, &t!("PRESETS · chọn bộ cấu hình"), items);
        } else if t_ == "K" {
            let items = kapygit_core::actions::all()
                .iter()
                .filter(|a| a.group != kapygit_core::actions::Group::Navigate && !["app.quit", "app.commands"].contains(&a.id))
                .map(|action| {
                    let action: &'static kapygit_core::actions::Action = action;
                    let b = browser.clone();
                    MenuItem::new(
                        format!("{} · {}", action.id, app.effective_key(action)),
                        act(move |app| {
                            let b = b.clone();
                            async move {
                                let current = app.config().keybindings.clone().and_then(|k| k.get(action.id).cloned()).unwrap_or_default();
                                flows::ask_value(
                                    &app,
                                    &t!("Phím cho {0} (trống = mặc định):", action.id),
                                    &current,
                                    accept(move |app, value| {
                                        let b = b.clone();
                                        async move {
                                            let mut next = app.config().keybindings.clone().unwrap_or_default();
                                            if value.is_empty() {
                                                next.remove(action.id);
                                            } else {
                                                next.insert(action.id.to_string(), value.clone());
                                            }
                                            let as_value = serde_json::to_value(&next).unwrap_or(Value::Null);
                                            validate_bindings(&as_value).map_err(|e| e.to_string())?;
                                            flows::persist(&app, move |current| Ok(Config { keybindings: Some(next.clone()), ..current.clone() })).await?;
                                            b.borrow_mut().notice = t!("Đã lưu phím; menu và footer dùng cùng action.");
                                            Ok(())
                                        }
                                    }),
                                );
                                Ok(())
                            }
                        }),
                    )
                    .glyph(kapygit_tui::render::icons::Glyph::Keys)
                })
                .collect();
            flows::child_menu(app, &t!("KEYBINDINGS · chọn action"), items);
        } else if t_ == "v" {
            flows::advanced_settings(app);
        } else if k == "up" || t_ == "k" {
            let mut b = browser.borrow_mut();
            b.app_cursor = b.app_cursor.saturating_sub(1);
        } else if k == "down" || t_ == "j" {
            let mut b = browser.borrow_mut();
            b.app_cursor = (b.app_cursor + 1).min(LAST_APP_ROW);
        } else if k == "left" || k == "right" {
            let direction: i8 = if k == "left" { -1 } else { 1 };
            let change = browser.borrow().adjust_app(direction);
            match change {
                Some(SettingsChange::WorkerCount(_)) => flows::adjust_workers(app, direction).await?,
                Some(SettingsChange::Language(next)) => flows::choose_language(app, next).await?,
                Some(SettingsChange::Icons(next)) => flows::choose_icons(app, next).await?,
                Some(SettingsChange::Theme(next)) => flows::choose_theme(app, next).await?,
                Some(SettingsChange::Toggle(toggle, value)) => flows::set_toggle(app, toggle, Some(value)).await?,
                None => {}
            }
        } else if t_ == "+" || t_ == "-" || t_ == "=" {
            browser.borrow_mut().app_cursor = 0;
            flows::adjust_workers(app, if t_ == "-" { -1 } else { 1 }).await?;
        } else if t_ == "w" {
            flows::edit_app_setting(app, Some(0));
        } else if t_ == "t" {
            flows::edit_app_setting(app, Some(1));
        } else if t_ == "b" {
            flows::edit_app_setting(app, Some(2));
        } else if t_ == "p" {
            flows::edit_app_setting(app, Some(5));
        } else if t_ == "c" || (k == "return" && cursor == 3) {
            flows::set_toggle(app, kapygit_tui::views::settings::Toggle::CacheEnabled, None).await?;
        } else if t_ == "m" || (k == "return" && cursor == 4) {
            flows::set_toggle(app, kapygit_tui::views::settings::Toggle::MouseEnabled, None).await?;
        } else if t_ == "a" {
            browser.borrow_mut().app_cursor = 6;
            flows::set_toggle(app, kapygit_tui::views::settings::Toggle::AskPushAfterMergeAll, None).await?;
        } else if t_ == "n" || (k == "return" && cursor == LANGUAGE_ROW) {
            browser.borrow_mut().app_cursor = LANGUAGE_ROW;
            flows::choose_language(app, next_language(language(), 1)).await?;
        } else if k == "return" && cursor == ICONS_ROW {
            flows::choose_icons(app, next_icons(kapygit_tui::render::icons::icon_set(), 1)).await?;
        } else if k == "return" && cursor == THEME_ROW {
            flows::choose_theme(app, next_theme(&kapygit_tui::render::screen::rendering().theme, 1)).await?;
        } else if t_ == "U" || (k == "return" && cursor == VERSION_ROW) {
            browser.borrow_mut().app_cursor = VERSION_ROW;
            super::update::check_and_offer(app).await;
        } else if k == "return" && toggle_row(cursor).is_some() {
            flows::set_toggle(app, toggle_row(cursor).unwrap(), None).await?;
        } else if k == "return" {
            flows::edit_app_setting(app, None);
        } else if t_ == "u"
            && let Some(current) = app.current()
        {
            let config = app.config();
            assert_merge_target(&config.target, &config.protected()).map_err(|e| e.to_string())?;
            let key = current.clone();
            flows::persist(app, move |c| update_repo_info(c, &key, |info| info.target = None)).await?;
            let target = app.target_for(None);
            if let Some(picks) = app.s.borrow_mut().selected.get_mut(&current) {
                picks.remove(&target);
            }
            flows::save_context_soon(app);
            let mut b = browser.borrow_mut();
            b.repo_target = None;
            b.notice = t!("Repo dùng nhánh mặc định: {0}", app.config().target);
        }
        app.render();
        return Ok(());
    }
    if k == "up" || t_ == "k" {
        browser.borrow_mut().cursor = 0;
    } else if k == "down" || t_ == "j" {
        browser.borrow_mut().cursor = 1;
    } else if k == "tab" {
        let next = if browser.borrow().scope == IdentityScope::Global { IdentityScope::Local } else { IdentityScope::Global };
        browser.borrow_mut().choose(next);
    } else if k == "left" || k == "right" {
        browser.borrow_mut().choose(if k == "left" { IdentityScope::Global } else { IdentityScope::Local });
    } else if t_ == "g" {
        browser.borrow_mut().choose(IdentityScope::Global);
    } else if t_ == "l" {
        browser.borrow_mut().choose(IdentityScope::Local);
    } else if k == "return" {
        flows::edit_identity(app, None);
    } else if t_ == "n" {
        flows::edit_identity(app, Some(IdentityKey::Name));
    } else if t_ == "e" {
        flows::edit_identity(app, Some(IdentityKey::Email));
    } else if t_ == "r" {
        flows::open_settings(app).await;
    } else if t_ == "u" && browser.borrow().scope == IdentityScope::Local && browser.borrow().data.root.is_some() {
        let root = browser.borrow().data.root.as_ref().unwrap().to_string_lossy().into_owned();
        let b = browser.clone();
        let action_root = root.clone();
        app.set_modal(Some(modal(Modal {
            title: t!("DÙNG DANH TÍNH GIT KẾ THỪA"),
            lines: vec![
                root,
                String::new(),
                t!("Xóa user.name và user.email trực tiếp trong cấu hình local của repo."),
                t!("Git sẽ dùng cấu hình còn lại (global/system/include)."),
            ],
            confirm: true,
            back_to_settings: true,
            primary: Some(t!("Dùng kế thừa")),
            action: Some(act(move |app| {
                let (b, root) = (b.clone(), action_root.clone());
                async move {
                    let revision = app.view_revision();
                    let data = app.work_as::<GitIdentity>(editing::config_inherit(&root), 1).await?;
                    let still = data.local.as_ref().is_some_and(|l| !l.name.value.is_empty() || !l.email.value.is_empty());
                    {
                        let mut b = b.borrow_mut();
                        b.data = data;
                        b.notice = if still {
                            t!("Đã bỏ khóa trực tiếp; include vẫn còn. Nhấn i xem nguồn.")
                        } else {
                            t!("Đã xóa khóa local; Git dùng cấu hình kế thừa.")
                        };
                    }
                    if revision == app.view_revision() {
                        app.set_modal(Some(screen(ModalKind::Settings)));
                    }
                    Ok(())
                }
            })),
            ..Modal::default()
        })));
    } else if t_ == "i" || t_ == "?" {
        let b = browser.borrow();
        let data = &b.data;
        let mut lines = vec![
            app.git_version.clone(),
            t!("Repo: {0}", data.root.as_ref().map(|r| r.display().to_string()).unwrap_or_else(|| t!("(chưa chọn)"))),
            t!("Phạm vi chỉnh sửa: {0}", b.scope.as_str()),
            String::new(),
        ];
        for (scope, values) in [("GLOBAL", Some(&data.global)), ("LOCAL", data.local.as_ref()), ("EFFECTIVE", data.effective.as_ref())] {
            if let Some(values) = values {
                let or = |v: &str, fallback: String| if v.is_empty() { fallback } else { v.to_string() };
                lines.push(scope.into());
                lines.push(t!("user.name: {0}", or(&values.name.value, t!("(trống)"))));
                lines.push(t!("Nguồn: {0}", or(&values.name.origin, t!("(chưa có)"))));
                lines.push(t!("user.email: {0}", or(&values.email.value, t!("(trống)"))));
                lines.push(t!("Nguồn: {0}", or(&values.email.origin, t!("(chưa có)"))));
                lines.push(String::new());
            }
        }
        lines.extend([
            data.local_error.clone().unwrap_or_default(),
            t!("Enter/n/e: chỉnh và lưu từng trường. g/l/Tab: chọn global hoặc local."),
            t!("Global là mặc định của người dùng hiện tại; cấu hình riêng có thể ghi đè."),
            t!("u ở local: bỏ khóa riêng và dùng cấu hình kế thừa. Danh tính áp dụng cho commit mới."),
            t!("Cấu hình ứng dụng: {0}", app.file.display()),
            format!("Log: {}", app.journal.borrow().file.display()),
            t!("Nhánh đích: {0}", app.config().target),
        ]);
        drop(b);
        let parent = app.modal();
        app.set_modal(Some(modal(Modal { title: t!("SETTINGS · nguồn cấu hình Git"), parent, back_to_settings: true, lines, ..Modal::default() })));
    }
    app.render();
    Ok(())
}

/// Keys in the commit / file diff viewer.
async fn commit_keys(app: &Shared, view: &ModalRef, text: &Option<String>, key: &Key) -> R {
    let Some(browser) = app.commit_browser() else { return Ok(()) };
    let t_ = s(text);
    let k = name(key);
    if k == "escape" || k == "backspace" {
        if browser.borrow().focus == 1 {
            browser.borrow_mut().focus = 0;
        } else {
            let parent = view.borrow().parent.clone();
            app.set_modal(parent.or_else(|| app.graph().map(|_| screen(ModalKind::Graph))));
        }
    } else if k == "tab" {
        let mut b = browser.borrow_mut();
        b.focus = if b.focus == 1 { 0 } else { 1 };
    } else if k == "up" || t_ == "k" {
        browser.borrow_mut().move_by(-1);
    } else if k == "down" || t_ == "j" {
        browser.borrow_mut().move_by(1);
    } else if k == "pageup" {
        browser.borrow_mut().move_by(-10);
    } else if k == "pagedown" {
        browser.borrow_mut().move_by(10);
    } else if k == "home" {
        browser.borrow_mut().jump(false);
    } else if k == "end" {
        browser.borrow_mut().jump(true);
    } else if k == "left" || t_ == "h" {
        let mut b = browser.borrow_mut();
        b.horizontal = b.horizontal.saturating_sub(8);
    } else if k == "right" || t_ == "l" {
        browser.borrow_mut().horizontal += 8;
    } else if t_ == "n" || t_ == "N" {
        let mut b = browser.borrow_mut();
        b.focus = 1;
        b.next_match(t_ == "n");
    } else if t_ == "/" {
        let b = browser.borrow();
        let (label, value) = if b.focus == 1 { (t!("Tìm trong diff:"), b.diff_query.clone()) } else { (t!("Tìm file:"), b.file_query.clone()) };
        drop(b);
        app.set_prompt(Some(prompt("diff-search", label, value)));
    } else if t_ == "r" && browser.borrow().loaded_index.is_some() {
        let index = browser.borrow().loaded_index.unwrap();
        flows::load_commit_file(app, index).await;
    } else if t_ == "v" && browser.borrow().loaded_index.is_some() {
        let index = browser.borrow().loaded_index.unwrap();
        let word = {
            let mut b = browser.borrow_mut();
            b.word = !b.word;
            b.word
        };
        flows::load_commit_file(app, index).await;
        browser.borrow_mut().notice = if word { t!("Word diff: [-xóa-] {+thêm+}") } else { "Unified diff".into() };
    } else if t_ == "E" && browser.borrow().selected_file().is_some() {
        let (from, root, sha, file) = {
            let b = browser.borrow();
            let comparison = app.s.borrow().comparison.as_ref().map(|c| c.from_sha.clone());
            (comparison.or_else(|| b.data.parents.first().cloned()), b.data.root.clone(), b.data.sha.clone(), b.selected_file().unwrap().0.path)
        };
        match from {
            None => browser.borrow_mut().notice = t!("Root commit không có ref gốc để mở difftool."),
            Some(from) => {
                let inner = app.clone();
                run(
                    app,
                    t!("Mở difftool"),
                    async move {
                        flows::with_external_terminal(&inner, || kapygit_core::tools::external_diff(&root, &from, &sha, &file).map_err(|e| e.to_string())).await
                    },
                    Some(ReturnTo::Commit),
                    false,
                )
                .await;
            }
        }
    } else if t_ == "0" {
        let mut b = browser.borrow_mut();
        b.file_query.clear();
        b.diff_query.clear();
        b.file_cursor = 0;
        b.notice.clear();
    } else if k == "return" && browser.borrow().focus == 0 && browser.borrow().selected_file().is_some() {
        let index = browser.borrow().selected_file().unwrap().1;
        browser.borrow_mut().focus = 1;
        flows::load_commit_file(app, index).await;
    } else if t_ == "i" {
        let b = browser.borrow();
        let data = &b.data;
        let mut lines = vec![
            format!("SHA: {}", data.sha),
            t!("Tác giả: {0} <{1}>", data.author, data.email),
            t!("Ngày: {0}", data.date),
            format!("Parents: {}", if data.parents.is_empty() { "(root commit)".to_string() } else { data.parents.join(", ") }),
            if data.parents.len() > 1 { t!("Merge commit: diff so với parent đầu tiên.") } else { String::new() },
            String::new(),
            "MESSAGE".into(),
            data.body.clone(),
            String::new(),
            format!("FILES · {}", data.files.len()),
        ];
        lines.extend(data.files.iter().map(|f| format!("{} {}{}", f.status, f.old_path.as_ref().map(|o| format!("{o} → ")).unwrap_or_default(), f.path)));
        let lines: Vec<String> = lines.iter().flat_map(|l| l.split('\n').map(str::to_string).collect::<Vec<_>>()).collect();
        let title = format!("COMMIT INFO · {}", data.short_sha);
        drop(b);
        app.set_modal(Some(modal(Modal { title, parent: Some(view.clone()), back_to_commit: true, lines, ..Modal::default() })));
    } else if t_ == "?" {
        let lines = vec![
            t!("Tab: chuyển danh sách file / nội dung diff. ↑↓, PgUp/PgDn, Home/End: di chuyển."),
            t!("Enter ở danh sách file: mở diff. ←→ hoặc h/l: cuộn ngang phần code."),
            t!("Xanh: dòng thêm (+), đỏ: dòng xóa (−). Hai cột số là dòng cũ / dòng mới."),
            t!("A file mới, M chỉnh sửa, D xóa, R đổi tên. File binary hiển thị thông báo thay vì diff văn bản."),
            t!("/: tìm file hoặc nội dung theo cột đang mở. n/N: kết quả diff tiếp/trước. 0: bỏ tìm kiếm."),
            t!("i: message đầy đủ, tác giả, SHA, parents và danh sách file. r: đọc lại diff."),
            t!("Merge commit được so với parent đầu tiên; root commit hiển thị các file mới."),
            t!("Esc/Backspace: từ diff về danh sách file; ở danh sách quay lại màn hình đã mở commit."),
        ];
        app.set_modal(Some(modal(Modal {
            title: t!("COMMIT DIFF · phím tắt"),
            parent: Some(view.clone()),
            back_to_commit: true,
            help_all: lines.clone(),
            lines,
            help: true,
            ..Modal::default()
        })));
    }
    app.render();
    Ok(())
}

/// Reads a longer history of `root`; the graph's own footer says so meanwhile.
async fn load_more(app: &Shared, browser: &Rc<RefCell<GraphBrowser>>, root: String, reference: Option<String>, limit: usize) {
    if browser.borrow().loading_more.is_some() {
        return;
    }
    browser.borrow_mut().loading_more = Some(Loading::start());
    flows::load_graph(app, root, reference, limit, true, false).await;
    browser.borrow_mut().loading_more = None;
}

/// Selects the tip of `branch` in the whole-repository graph, loading up to 1,000 commits to
/// reach it. A tip older than that is reported; `M` can still show that branch's history alone.
async fn show_branch_tip(app: &Shared, browser: &Rc<RefCell<GraphBrowser>>, root: String, branch: &str, sha: &str) {
    let find = |browser: &Rc<RefCell<GraphBrowser>>| browser.borrow().data.commits.iter().position(|commit| commit.sha == sha);
    let mut found = find(browser);
    let (limit, limited) = {
        let d = &browser.borrow().data;
        (d.limit, d.limited)
    };
    if found.is_none() && limited && limit < 1000 {
        load_more(app, browser, root, None, 1000).await;
        found = find(browser);
    }
    let mut b = browser.borrow_mut();
    b.focus = 1;
    match found {
        Some(index) => {
            b.commit_cursor = index;
            b.notice = t!("{0}: commit mới nhất của nhánh trong graph chung.", branch);
        }
        None => b.notice = t!("{0}: commit mới nhất nằm ngoài {1} commit đã tải. M › Chỉ xem lịch sử nhánh này.", branch, b.data.commits.len()),
    }
}

/// Moving onto the last loaded commit loads more history, as `+` does, so scrolling does not
/// stop at 200 commits.
async fn load_more_at_end(app: &Shared, browser: &Rc<RefCell<GraphBrowser>>, root: String, reference: Option<String>, limit: usize, limited: bool) {
    let at_end = {
        let b = browser.borrow();
        b.focus == 1 && b.commit_cursor + 1 >= b.data.commits.len() && !b.data.commits.is_empty()
    };
    if at_end && limited && limit < 1000 {
        load_more(app, browser, root, reference, (limit * 2).min(1000)).await;
    }
}

/// Keys on the Branch page (branch list and Git graph).
async fn graph_keys(app: &Shared, view: &ModalRef, text: &Option<String>, key: &Key) -> R {
    let Some(browser) = app.graph() else { return Ok(()) };
    let t_ = s(text);
    let k = name(key);
    let (root, reference, limit, limited, file_path) = {
        let d = &browser.borrow().data;
        (d.root.to_string_lossy().into_owned(), d.reference.clone(), d.limit, d.limited, d.file_path.clone())
    };
    if t_ == "e" {
        flows::choose_page_repo(app);
    } else if t_ == "E" {
        flows::rename_repo(app, &root);
    } else if t_ == "[" || t_ == "]" {
        flows::step_page_repo(app, view, if t_ == "[" { -1 } else { 1 }).await;
    } else if k == "tab" {
        let mut b = browser.borrow_mut();
        b.focus = if b.focus == 1 { 0 } else { 1 };
    } else if k == "up" || t_ == "k" {
        browser.borrow_mut().move_by(-1);
    } else if k == "down" || t_ == "j" {
        browser.borrow_mut().move_by(1);
        load_more_at_end(app, &browser, root, reference, limit, limited).await;
    } else if k == "pageup" {
        browser.borrow_mut().move_by(-8);
    } else if k == "pagedown" {
        browser.borrow_mut().move_by(8);
        load_more_at_end(app, &browser, root, reference, limit, limited).await;
    } else if k == "home" {
        browser.borrow_mut().jump(false);
    } else if k == "end" {
        browser.borrow_mut().jump(true);
        load_more_at_end(app, &browser, root, reference, limit, limited).await;
    } else if k == "left" || t_ == "h" {
        let mut b = browser.borrow_mut();
        b.horizontal = b.horizontal.saturating_sub(6);
    } else if k == "right" || t_ == "l" {
        browser.borrow_mut().horizontal += 6;
    } else if t_ == "v" {
        browser.borrow_mut().cycle_branches();
    } else if t_ == "n" || t_ == "N" {
        let mut b = browser.borrow_mut();
        b.focus = 1;
        b.next_match(t_ == "n");
    } else if t_ == "/" {
        let b = browser.borrow();
        let (label, value) =
            if b.focus == 1 { (t!("Tìm commit (SHA/message/tác giả):"), b.commit_query.clone()) } else { (t!("Tìm branch:"), b.branch_query.clone()) };
        drop(b);
        app.set_prompt(Some(prompt("graph-search", label, value)));
    } else if t_ == "r" {
        flows::load_graph(app, root, reference, limit, true, false).await;
    } else if t_ == "C" {
        flows::open_inspect(app, InspectKind::Working, Some(root)).await;
    } else if t_ == "p" {
        flows::transfer_graph_branch(app, TransferKind::Pull).await;
    } else if t_ == "u" {
        flows::pull_all_graph(app).await;
    } else if t_ == "P" {
        flows::transfer_graph_branch(app, TransferKind::Push).await;
    } else if t_ == "a" {
        {
            let mut b = browser.borrow_mut();
            b.branch_query.clear();
            b.branch_cursor = 0;
        }
        flows::load_graph(app, root, None, limit, false, false).await;
    } else if t_ == "t" {
        let b = browser.borrow();
        let commit = b.selected_commit().cloned();
        let tags: Vec<_> = commit.as_ref().map(|c| b.data.tags.iter().filter(|t| t.sha == c.sha).cloned().collect()).unwrap_or_default();
        let lines = if tags.is_empty() {
            vec![t!("Commit đang chọn không có tag.")]
        } else {
            tags.iter()
                .flat_map(|tag| {
                    let annotated = tag.kind == kapygit_core::git::graph::TagKind::Annotated;
                    let mut lines = vec![
                        format!("Tag: {}", tag.name),
                        format!("Ref: {}", tag.reference),
                        format!("Commit: {}", tag.sha),
                        t!("Loại: {0}", if annotated { t!("Annotated (có chú thích)") } else { "Lightweight".into() }),
                    ];
                    if annotated {
                        let summary = tag.subject.replace("\r\n", " ").replace('\n', " ");
                        lines.push(t!("Người tạo: {0}", if tag.tagger.is_empty() { "—" } else { &tag.tagger }));
                        lines.push(t!("Ngày: {0}", if tag.date.is_empty() { "—" } else { &tag.date }));
                        lines.push(t!("Tóm tắt: {0}", if summary.is_empty() { "—".to_string() } else { summary }));
                    }
                    lines.push(String::new());
                    lines
                })
                .collect()
        };
        let title = format!("TAGS{}", commit.map(|c| format!(" · {}", c.short_sha)).unwrap_or_default());
        drop(b);
        app.set_modal(Some(modal(Modal { title, lines, parent: Some(view.clone()), back_to_graph: true, ..Modal::default() })));
    } else if t_ == "c" {
        let commit = browser.borrow().selected_commit().cloned();
        match commit {
            Some(commit) => app.set_prompt(Some(Prompt {
                root: Some(root),
                sha: Some(commit.sha.clone()),
                ..prompt("tag-name", t!("Tên tag tại {0}:", commit.short_sha), "")
            })),
            None => browser.borrow_mut().notice = t!("Repo chưa có commit để tạo tag."),
        }
    } else if t_ == "d" {
        flows::choose_graph_tag(app, true);
    } else if t_ == "K" {
        flows::choose_graph_tag(app, false);
    } else if t_ == "b" {
        let sha = {
            let mut b = browser.borrow_mut();
            let branch = if b.focus == 0 { b.selected_branch().branch.map(|x| x.sha) } else { None };
            branch.or_else(|| b.selected_commit().map(|c| c.sha.clone()))
        };
        match sha {
            Some(sha) => app.set_prompt(Some(Prompt {
                root: Some(root),
                sha: Some(sha.clone()),
                ..prompt("branch-name", t!("Tên branch mới tại {0}:", &sha[..8.min(sha.len())]), "")
            })),
            None => browser.borrow_mut().notice = t!("Repo chưa có commit để tạo branch."),
        }
    } else if t_ == "x" {
        flows::delete_graph_branch(app);
    } else if t_ == "R" {
        let branch = browser.borrow_mut().selected_branch().branch;
        let reason = kapygit_core::actions::disabled_reason(App::find_action("branch.rename"), &app.action_state(Some("graph")));
        if !reason.is_empty() {
            browser.borrow_mut().notice = reason;
        } else if let Some(branch) = branch {
            app.set_prompt(Some(Prompt {
                draft_name: Some(branch.name.clone()),
                sha: Some(branch.sha.clone()),
                root: Some(root),
                ..prompt("branch-rename", t!("Tên branch mới:"), branch.name.clone())
            }));
        }
    } else if t_ == "i" {
        let branch = browser.borrow_mut().selected_branch().branch;
        let parent = Some(view.clone());
        let revision = app.view_revision();
        let inner = app.clone();
        run(
            app,
            t!("Đọc thông tin branch"),
            async move {
                let trees = inner.work_as::<Vec<WorktreeInfo>>(editing::worktree_info(&root), 1).await?;
                if revision == inner.view_revision() {
                    let lines = match &branch {
                        Some(branch) => {
                            let mut lines = vec![
                                format!("Branch: {}", branch.name),
                                format!("Ref: {}", branch.reference),
                                format!("SHA: {}", branch.sha),
                                t!("Upstream: {0}", if branch.upstream.is_empty() { t!("Chưa đặt") } else { branch.upstream.clone() }),
                                format!("Ahead: {} · behind: {}", branch.ahead, branch.behind),
                            ];
                            lines.extend(trees.iter().filter(|t| t.branch == branch.name).map(|t| format!("Worktree: {}", t.path)));
                            lines
                        }
                        None => trees.iter().map(|t| format!("{} · {}", if t.branch.is_empty() { "(detached)" } else { &t.branch }, t.path)).collect(),
                    };
                    inner.set_modal(Some(modal(Modal { title: "BRANCH · upstream / worktree".into(), parent, lines, ..Modal::default() })));
                }
                Ok(())
            },
            Some(ReturnTo::Graph),
            false,
        )
        .await;
    } else if t_ == "F" {
        app.set_prompt(Some(prompt("history-path", t!("Lọc lịch sử theo file (trống = tất cả):"), file_path.unwrap_or_default())));
    } else if t_ == "y" {
        let value = {
            let mut b = browser.borrow_mut();
            if b.focus == 0 {
                let option = b.selected_branch();
                option.reference.map(|_| option.name)
            } else {
                b.selected_commit().map(|c| c.sha.clone())
            }
        };
        match value {
            None => {
                let focus = browser.borrow().focus;
                browser.borrow_mut().notice =
                    if focus == 0 { t!("Chọn một branch để sao chép tên.") } else { t!("Chưa có commit để sao chép SHA.") };
            }
            Some(value) => {
                let b = browser.clone();
                run(
                    app,
                    t!("Sao chép"),
                    async move {
                        kapygit_core::tools::copy_text(&value).map_err(|e| e.to_string())?;
                        b.borrow_mut().notice = t!("Đã sao chép {0} vào clipboard.", value);
                        Ok(())
                    },
                    Some(ReturnTo::Graph),
                    false,
                )
                .await;
            }
        }
    } else if t_ == "B" {
        let branch = browser.borrow_mut().selected_branch().branch;
        match branch.filter(|b| b.kind == BranchKind::Local) {
            None => browser.borrow_mut().notice = t!("Chọn branch local để mở trang tạo PR."),
            Some(branch) => {
                run(
                    app,
                    t!("Mở trang Pull Request"),
                    async move {
                        let url = kapygit_core::tools::pull_request_url(Path::new(&root), &branch.name).map_err(|e| e.to_string())?;
                        kapygit_core::tools::open_url(&url).map_err(|e| e.to_string())
                    },
                    Some(ReturnTo::Graph),
                    false,
                )
                .await;
            }
        }
    } else if k == "space" {
        let branch = {
            let mut b = browser.borrow_mut();
            if b.focus == 0 { b.selected_branch().branch } else { None }
        };
        match branch {
            None => browser.borrow_mut().notice = t!("Chọn branch ở cột trái để checkout."),
            Some(branch) if branch.current => browser.borrow_mut().notice = t!("Đang ở branch {0}.", branch.name),
            Some(branch) => flows::preview_operation(app, GitOperation::Checkout { branch: branch.name }, root).await,
        }
    } else if t_ == "M" {
        let (branch, commit, remotes) = {
            let mut b = browser.borrow_mut();
            let branch = if b.focus == 0 { b.selected_branch().branch } else { None };
            let remotes: Vec<String> =
                b.data.branches.iter().filter(|x| x.kind == kapygit_core::git::graph::BranchKind::Remote).map(|x| x.name.clone()).collect();
            (branch, if b.focus == 0 { None } else { b.selected_commit().cloned() }, remotes)
        };
        if branch.is_none() && commit.is_none() {
            browser.borrow_mut().notice = t!("Chọn branch hoặc commit để mở Git workflow.");
        } else {
            let mut items: Vec<MenuItem> = Vec::new();
            let preview = |label: String, operation: GitOperation, root: String| {
                let glyph = kapygit_tui::views::menu::operation_glyph(&operation);
                MenuItem::new(
                    label,
                    act(move |app| {
                        let (operation, root) = (operation.clone(), root.clone());
                        async move {
                            flows::preview_operation(&app, operation, root).await;
                            Ok(())
                        }
                    }),
                )
                .glyph(glyph)
            };
            if let Some(branch) = branch.clone().filter(|x| !x.current) {
                let name = branch.name.clone();
                let current = browser.borrow().data.branches.iter().find(|x| x.current).map(|x| x.name.clone()).unwrap_or_else(|| "HEAD".into());
                items.push(preview(
                    t!("Merge {0} vào {1} (branch hiện tại)", name, current),
                    GitOperation::Merge { sha: branch.sha.clone(), from: name.clone() },
                    root.clone(),
                ));
                items.push(preview(t!("Rebase {0} lên {1}", current, name), GitOperation::Rebase { sha: branch.sha.clone() }, root.clone()));
                items.push(preview(t!("Checkout {0}", name), GitOperation::Checkout { branch: name.clone() }, root.clone()));
            }
            if let Some(branch) = branch.clone() {
                let (r, reference, limit) = (root.clone(), branch.reference.clone(), limit);
                items.push(
                    MenuItem::new(
                        t!("Chỉ xem lịch sử của {0}", branch.name),
                        act(move |app| {
                            let (r, reference) = (r.clone(), reference.clone());
                            async move {
                                flows::load_graph(&app, r, Some(reference), limit, false, false).await;
                                Ok(())
                            }
                        }),
                    )
                    .glyph(kapygit_tui::render::icons::Glyph::Branch),
                );
            }
            if let Some(branch) = branch.filter(|x| x.kind == kapygit_core::git::graph::BranchKind::Local) {
                let (r, local, current) = (root.clone(), branch.name.clone(), branch.upstream.clone());
                let choices = remotes.clone();
                items.push(
                    MenuItem::new(
                        t!("Đặt upstream cho {0}", local),
                        act(move |app| {
                            let (r, local, current, choices) = (r.clone(), local.clone(), current.clone(), choices.clone());
                            async move {
                                let mut menu: Vec<MenuItem> = choices
                                    .into_iter()
                                    .map(|upstream| {
                                        let (r, local) = (r.clone(), local.clone());
                                        MenuItem::new(
                                            upstream.clone(),
                                            act(move |app| {
                                                let operation = GitOperation::SetUpstream { branch: local.clone(), upstream: upstream.clone() };
                                                let r = r.clone();
                                                async move {
                                                    flows::preview_operation(&app, operation, r).await;
                                                    Ok(())
                                                }
                                            }),
                                        )
                                        .glyph(kapygit_tui::render::icons::Glyph::Remote)
                                    })
                                    .collect();
                                if !current.is_empty() {
                                    let operation = GitOperation::SetUpstream { branch: local.clone(), upstream: String::new() };
                                    let glyph = kapygit_tui::views::menu::operation_glyph(&operation);
                                    menu.push(
                                        MenuItem::new(
                                            operation.label(),
                                            act(move |app| {
                                                let (operation, r) = (operation.clone(), r.clone());
                                                async move {
                                                    flows::preview_operation(&app, operation, r).await;
                                                    Ok(())
                                                }
                                            }),
                                        )
                                        .glyph(glyph),
                                    );
                                }
                                if menu.is_empty() {
                                    return Err(t!("Chưa có nhánh remote nào. Fetch trước."));
                                }
                                flows::child_menu(&app, &t!("UPSTREAM CHO {0}", local), menu);
                                Ok(())
                            }
                        }),
                    )
                    .glyph(kapygit_tui::render::icons::Glyph::Remote),
                );
            }
            if let Some(commit) = commit {
                let sha = commit.sha.clone();
                for operation in [
                    GitOperation::CherryPick { sha: sha.clone() },
                    GitOperation::Revert { sha: sha.clone() },
                    GitOperation::Rebase { sha: sha.clone() },
                    GitOperation::Squash { sha: sha.clone() },
                    GitOperation::Fixup { sha: sha.clone() },
                    GitOperation::Drop { sha: sha.clone() },
                    GitOperation::MoveUp { sha: sha.clone() },
                    GitOperation::MoveDown { sha: sha.clone() },
                    GitOperation::Reset { sha: sha.clone(), mode: ResetMode::Soft },
                    GitOperation::Reset { sha: sha.clone(), mode: ResetMode::Mixed },
                ] {
                    let label = format!("{} · {}", operation.label(), &sha[..8]);
                    items.push(preview(label, operation, root.clone()));
                }
                let (reword_root, reword_sha, subject) = (root.clone(), sha.clone(), commit.subject.clone());
                items.push(
                    MenuItem::new(
                        format!("{} · {}", t!("Sửa message commit (reword)"), &sha[..8]),
                        act(move |app| {
                            let (root, sha, subject) = (reword_root.clone(), reword_sha.clone(), subject.clone());
                            async move {
                                flows::ask_value(
                                    &app,
                                    &t!("Tiêu đề mới (giữ phần thân message):"),
                                    &subject,
                                    accept(move |app, message| {
                                        let (root, sha) = (root.clone(), sha.clone());
                                        async move {
                                            flows::preview_operation(&app, GitOperation::Reword { sha, message, keep_body: true }, root).await;
                                            Ok(())
                                        }
                                    }),
                                );
                                Ok(())
                            }
                        }),
                    )
                    .glyph(kapygit_tui::render::icons::Glyph::Edit),
                );
                let (bisect_root, bisect_sha) = (root.clone(), sha.clone());
                items.push(
                    MenuItem::new(
                        t!("Bisect · mốc A là good, commit đang chọn là bad"),
                        act(move |app| {
                            let (root, sha) = (bisect_root.clone(), bisect_sha.clone());
                            async move {
                                let marked = app.s.borrow().marked_ref.clone().filter(|m| m.0 == root);
                                let Some(marked) = marked else { return Err(t!("Đánh dấu commit good bằng m trước.")) };
                                flows::preview_operation(&app, GitOperation::BisectStart { good: marked.1, bad: sha }, root).await;
                                Ok(())
                            }
                        }),
                    )
                    .glyph(kapygit_tui::render::icons::Glyph::Bisect),
                );
            }
            for operation in [
                GitOperation::Continue,
                GitOperation::Skip,
                GitOperation::Abort,
                GitOperation::BisectGood,
                GitOperation::BisectBad,
                GitOperation::BisectSkip,
                GitOperation::BisectReset,
            ] {
                let root = root.clone();
                let glyph = kapygit_tui::views::menu::operation_glyph(&operation);
                items.push(
                    MenuItem::new(
                        operation.label(),
                        act(move |app| {
                            let (operation, root) = (operation.clone(), root.clone());
                            async move {
                                flows::preview_operation(&app, operation, root).await;
                                Ok(())
                            }
                        }),
                    )
                    .glyph(glyph),
                );
            }
            flows::child_menu(app, &t!("GIT WORKFLOW · local, có preview"), items);
        }
    } else if t_ == "m" || t_ == "o" {
        let (sha, label) = {
            let mut b = browser.borrow_mut();
            let branch = if b.focus == 0 { b.selected_branch().branch } else { None };
            let commit = b.selected_commit().cloned();
            (
                branch.as_ref().map(|x| x.sha.clone()).or_else(|| commit.as_ref().map(|c| c.sha.clone())),
                branch.map(|x| x.reference).or(commit.map(|c| c.short_sha)).unwrap_or_default(),
            )
        };
        let marked = app.s.borrow().marked_ref.clone();
        if let Some(sha) = sha.clone().filter(|_| t_ == "m") {
            app.s.borrow_mut().marked_ref = Some((root.clone(), sha, label.clone()));
            browser.borrow_mut().notice = t!("Ref A: {0}. Chọn ref thứ hai rồi nhấn o để so sánh.", label);
        } else if let (Some(sha), Some(marked)) = (sha, marked.filter(|m| m.0 == root)) {
            let parent = Some(view.clone());
            let revision = app.view_revision();
            let inner = app.clone();
            let from = marked.1;
            run(
                app,
                t!("So sánh hai ref"),
                async move {
                    let result = inner.work_as::<kapygit_core::git::inspect::Comparison>(editing::compare(&root, &from, &sha), 1).await?;
                    if revision != inner.view_revision() {
                        return Ok(());
                    }
                    let mut commit = CommitBrowser::new(result.data.clone());
                    if !result.data.files.is_empty() {
                        let diff = inner.work_as::<kapygit_core::git::graph::FileDiff>(editing::compare_diff(&root, result.clone(), 0, false), 1).await?;
                        commit.load(0, diff);
                    }
                    if revision != inner.view_revision() {
                        return Ok(());
                    }
                    let mut s = inner.s.borrow_mut();
                    s.comparison = Some(result);
                    s.commit = Some(Rc::new(RefCell::new(commit)));
                    s.modal = Some(modal(Modal { title: t!("SO SÁNH HAI REF"), kind: Some(ModalKind::Commit), parent, ..Modal::default() }));
                    Ok(())
                },
                Some(ReturnTo::Graph),
                false,
            )
            .await;
        } else {
            browser.borrow_mut().notice = t!("Nhấn m để đánh dấu ref A trước khi so sánh.");
        }
    } else if t_ == "+" || t_ == "=" {
        if limited && limit < 1000 {
            load_more(app, &browser, root, reference, (limit * 2).min(1000)).await;
        } else {
            browser.borrow_mut().notice = if limited {
                t!("Đang hiển thị giới hạn 1.000 commit. Chọn branch để thu hẹp lịch sử.")
            } else {
                t!("Đã hiển thị toàn bộ lịch sử trong phạm vi này.")
            };
        }
    } else if k == "return" {
        let focus = browser.borrow().focus;
        if focus == 0 {
            // The graph stays the whole repository's: Enter on a branch moves to its tip there.
            let option = browser.borrow_mut().selected_branch();
            {
                let mut b = browser.borrow_mut();
                b.focus = 1;
                b.horizontal = 0;
            }
            if reference.is_some() {
                flows::load_graph(app, root.clone(), None, limit, false, false).await;
            }
            if let Some(branch) = option.branch {
                show_branch_tip(app, &browser, root, &branch.name, &branch.sha).await;
            }
        } else {
            // The borrow ends here, before the awaited load repaints.
            let commit = browser.borrow().selected_commit().cloned();
            if let Some(commit) = commit {
                flows::load_commit(app, root, commit.sha).await;
            }
        }
    } else if t_ == "?" {
        let notes = vec![
            t!("Tab: chuyển cột branch / lịch sử. ↑↓ hoặc j/k: chọn branch hoặc commit."),
            t!("C: stage/unstage, xem diff và commit trên HEAD hiện tại; Esc quay lại Branch."),
            t!("p: pull branch local đang chọn theo upstream, chỉ fast-forward. P: chọn remote và push branch."),
            t!("Pull fast-forward chạy ngay, chỉ hỏi khi nhánh phân kỳ; push cần preview + xác nhận; main/master và nhánh bảo vệ chỉ được pull."),
            t!(
                "Graph luôn là graph chung của repo. Enter ở branch: nhảy tới commit mới nhất của nhánh. Enter ở commit: xem tác giả, message đầy đủ và file thay đổi."
            ),
            t!("M: merge nhánh đang chọn vào branch hiện tại, rebase, checkout, hoặc chỉ xem lịch sử của nhánh; mọi thao tác ghi có xem trước."),
            t!("L luôn cyan, R luôn tím, kể cả dòng L/R đồng nhất. HEAD = hiện tại; ◆ = merge commit."),
            t!("Tag màu vàng trên commit. t: tên, loại, commit và chú thích tag; / cũng tìm được tên tag."),
            t!("c: tạo tag tại commit đang chọn; chú thích trống = lightweight, có nội dung = annotated."),
            t!("d: chọn và xóa tag local. K: chọn tag và remote để push. Mỗi thao tác cần xác nhận."),
            t!("b: tạo branch local từ branch ở cột trái hoặc commit ở cột phải; không checkout."),
            t!("x: xóa branch local đã chọn; ở dòng tất cả sẽ mở danh sách chọn. Cần xác nhận y."),
            t!("Không xóa branch được bảo vệ, branch đang checkout/worktree hoặc branch chưa merge."),
            t!("a: xem tất cả branch. v: đổi loại branch local / remote / tất cả."),
            t!("/: tìm branch hoặc tìm commit theo cột đang mở. n/N: kết quả commit tiếp/trước."),
            t!("←→ hoặc h/l: cuộn ngang. PgUp/PgDn, Home/End: di chuyển nhanh."),
            t!("+ hoặc ↓ ở commit cuối: tải thêm lịch sử, từ 200 đến tối đa 1.000 commit. r: tải lại."),
            t!("Duyệt branch/commit không checkout. Tạo/xóa branch chỉ tác động local sau xác nhận."),
            t!("Esc: từ Git Graph về danh sách branch; ở danh sách giữ nguyên màn hình Branch."),
            t!("Chọn 1–6 hoặc click tab để đổi màn hình chính. Chi tiết commit giữ nguyên vị trí khi quay lại."),
        ];
        let lines = flows::help_lines(app, Some(Context::Graph), &notes);
        app.set_modal(Some(modal(Modal {
            title: t!("BRANCH · phím tắt"),
            parent: Some(view.clone()),
            back_to_graph: true,
            help_all: lines.clone(),
            lines,
            help: true,
            ..Modal::default()
        })));
    }
    let _ = BranchMode::All;
    app.render();
    Ok(())
}

/// Reads the text of the details panel for item `id`. The list stays usable meanwhile: a text
/// that arrives after the cursor moved on, or after a newer read, is dropped.
async fn read_preview(app: &Shared, browser: &Rc<RefCell<InspectBrowser>>, label: String, id: &str, task: jobs::Task) {
    let mark = Loading::start();
    browser.borrow_mut().loading_preview = Some(mark);
    let (inner, b, id) = (app.clone(), browser.clone(), id.to_string());
    flows::run_read(app, label, async move {
        let text = inner.work_as::<String>(task, 1).await;
        let mut b = b.borrow_mut();
        if b.loading_preview != Some(mark) {
            return Ok(());
        }
        b.loading_preview = None;
        let selected = b.selected().map(|item| item.id);
        if selected.as_deref() == Some(id.as_str()) {
            b.preview = text?;
            b.offset = 0;
            b.focus = 1;
        }
        Ok(())
    })
    .await;
}

/// Keys in an inspector, ported from `src/inspect-controller.ts`.
async fn inspect_keys(app: &Shared, view: &ModalRef, text: &Option<String>, key: &Key) -> R {
    let Some(browser) = app.inspect() else { return Ok(()) };
    let t_ = s(text);
    let k = name(key);
    let (root, kind) = {
        let d = &browser.borrow().data;
        (d.root.to_string_lossy().into_owned(), d.kind)
    };
    let item = browser.borrow().selected();
    let parent = view.borrow().parent.clone();
    if k == "escape" {
        if browser.borrow().focus == 1 {
            browser.borrow_mut().focus = 0;
        } else if view.borrow().main_page.is_some() {
            // A main page: Esc never switches between the tabs.
        } else {
            app.bump_revision();
            app.set_modal(parent);
        }
        return Ok(());
    }
    if k == "tab" {
        let mut b = browser.borrow_mut();
        b.focus = if b.focus == 1 { 0 } else { 1 };
        return Ok(());
    }
    // Stash and Tag tabs switch repositories like Branch.
    if view.borrow().main_page.is_some() && (t_ == "[" || t_ == "]" || t_ == "e") {
        if t_ == "e" {
            flows::choose_page_repo(app);
        } else {
            flows::step_page_repo(app, view, if t_ == "[" { -1 } else { 1 }).await;
        }
        return Ok(());
    }
    if k == "left" || k == "right" {
        browser.borrow_mut().focus = if k == "left" { 0 } else { 1 };
        return Ok(());
    }
    let moves = [("up", -1isize), ("down", 1), ("pageup", -8), ("pagedown", 8)];
    if let Some((_, delta)) = moves.iter().find(|(name, _)| *name == k) {
        browser.borrow_mut().move_by(*delta);
        return Ok(());
    }
    if t_ == "k" || t_ == "j" {
        browser.borrow_mut().move_by(if t_ == "k" { -1 } else { 1 });
        return Ok(());
    }
    if k == "home" || k == "end" {
        let mut b = browser.borrow_mut();
        if b.focus == 1 {
            b.offset = if k == "home" { 0 } else { b.preview.split('\n').count().saturating_sub(1) };
        } else {
            b.cursor = if k == "home" { 0 } else { b.items().len().saturating_sub(1) };
            b.preview.clear();
            b.offset = 0;
        }
        return Ok(());
    }
    if t_ == "/" {
        let query = browser.borrow().query.clone();
        app.set_prompt(Some(prompt("inspect-search", t!("Tìm trong danh sách:"), query)));
        return Ok(());
    }
    if k == "space"
        && let Some(item) = &item
        && multi_select(kind)
    {
        let mut b = browser.borrow_mut();
        if !b.checked.remove(&item.id) {
            b.checked.insert(item.id.clone());
        }
        return Ok(());
    }
    if t_ == "?" {
        let lines: Vec<String> =
            kapygit_core::actions::context_actions(inspect_context(kind), "").iter().map(|a| format!("{:<8} {}", app.effective_key(a), a.label())).collect();
        app.set_modal(Some(modal(Modal {
            title: t!("PHÍM TẮT · ") + &kind.as_str().to_uppercase(),
            help_all: lines.clone(),
            lines,
            parent: app.modal(),
            help: true,
            ..Modal::default()
        })));
        return Ok(());
    }
    let refresh = {
        let (browser, root) = (browser.clone(), root.clone());
        move |app: Shared| {
            let (browser, root) = (browser.clone(), root.clone());
            async move {
                let data = app.work_as::<InspectData>(editing::inspect(&root, kind), 1).await?;
                browser.borrow_mut().replace(data);
                // Tags: a push or a delete changed the remotes too.
                if kind == InspectKind::Tags {
                    flows::load_tag_remotes(&app, &browser, &root, true);
                }
                Ok::<(), String>(())
            }
        }
    };
    if t_ == "r" {
        let (inner, f, b) = (app.clone(), refresh.clone(), browser.clone());
        let mark = Loading::start();
        b.borrow_mut().loading = Some(mark);
        flows::run_read(app, t!("Đọc lại {0}", inspect_title(kind).to_lowercase()), async move { f(inner).await }).await;
        let mut b = b.borrow_mut();
        if b.loading == Some(mark) {
            b.loading = None;
        }
        return Ok(());
    }
    if k == "return"
        && let Some(item) = item.clone()
    {
        if matches!(kind, InspectKind::Working | InspectKind::Stash | InspectKind::Conflicts) {
            let staged = browser.borrow().staged;
            let task = editing::inspect_diff(&root, kind, &item.id, item.sha.clone(), staged);
            read_preview(app, &browser, t!("Đọc diff · {0}", safe(&item.label)), &item.id, task).await;
        } else if kind == InspectKind::Worktrees && item.path.is_some() {
            open_repo(app, item.path.clone().unwrap()).await;
        } else if kind == InspectKind::Submodules && item.path.is_some() {
            open_repo(app, Path::new(&root).join(item.path.clone().unwrap()).to_string_lossy().into_owned()).await;
        } else if let Some(sha) = item.sha {
            flows::load_commit(app, root, sha).await;
        }
        return Ok(());
    }
    if t_ == "b"
        && kind != InspectKind::Stash
        && let Some(sha) = item.as_ref().and_then(|i| i.sha.clone())
    {
        let label = if kind == InspectKind::Tags {
            t!("Tên branch mới từ tag {0}:", item.as_ref().map(|i| i.id.clone()).unwrap_or_default())
        } else {
            t!("Tên branch phục hồi:")
        };
        app.set_prompt(Some(Prompt { root: Some(root), sha: Some(sha), ..prompt("branch-name", label, "") }));
        return Ok(());
    }
    if kind == InspectKind::Tags
        && t_ == "c"
        && let Some(item) = item.clone()
    {
        // The release before this one is the next tag down the version order.
        let previous = {
            let b = browser.borrow();
            let position = b.data.items.iter().position(|i| i.id == item.id);
            position.and_then(|index| b.data.items.get(index + 1)).map(|i| i.id.clone())
        };
        let task = editing::tag_changes(&root, &item.id, previous);
        read_preview(app, &browser, t!("Đọc thay đổi của tag {0}", safe(&item.id)), &item.id, task).await;
        return Ok(());
    }
    if kind == InspectKind::Tags && t_ == "n" {
        // A new tag at HEAD: the same name and annotation prompts as in Branch.
        let (inner, r) = (app.clone(), root.clone());
        run(
            app,
            t!("Đọc commit đang mở"),
            async move {
                let sha = inner.work_as::<String>(editing::head_sha(&r), 1).await?;
                inner.set_prompt(Some(Prompt { root: Some(r.clone()), sha: Some(sha), ..prompt("tag-name", t!("Tên tag mới ở HEAD:"), "") }));
                Ok(())
            },
            None,
            false,
        )
        .await;
        return Ok(());
    }
    if kind == InspectKind::Tags
        && t_ == "X"
        && let Some(item) = item.clone().filter(|i| i.object_sha.is_some())
    {
        let tag = TagSelection { name: item.id.clone(), object_sha: item.object_sha.clone().unwrap() };
        let holders: Vec<String> = browser
            .borrow()
            .remote_tags
            .as_ref()
            .map(|remotes| remotes.iter().filter(|remote| remote.tags.contains_key(&tag.name)).map(|remote| remote.remote.clone()).collect())
            .unwrap_or_default();
        if holders.is_empty() {
            browser.borrow_mut().notice = t!("Chưa remote nào có tag {0} (hoặc remote chưa đọc xong).", tag.name);
            return Ok(());
        }
        let menu = holders
            .into_iter()
            .map(|remote| {
                let (r, tag, b) = (root.clone(), tag.clone(), browser.clone());
                MenuItem::new(
                    remote.clone(),
                    act(move |app| {
                        let (r, tag, b, remote) = (r.clone(), tag.clone(), b.clone(), remote.clone());
                        async move {
                            let lines = vec![
                                format!("Tag: {}", tag.name),
                                format!("Remote: {remote}"),
                                t!("Đối tượng: {0}", tag.object_sha),
                                t!("Chỉ xóa tag này trên remote, khi nó vẫn là đúng đối tượng trên; giữ tag local và mọi branch."),
                            ];
                            let done = t!("Đã xóa tag trên {0}", remote);
                            // Back to the Tags page, not to the remote menu.
                            let page = app.modal().and_then(|menu| menu.borrow().parent.clone());
                            flows::confirm_action(
                                &app,
                                &t!("XÓA TAG TRÊN REMOTE"),
                                lines,
                                act(move |app| {
                                    let (r, tag, b, remote) = (r.clone(), tag.clone(), b.clone(), remote.clone());
                                    async move {
                                        app.work(editing::tag_delete_remote(&r, tag, &remote)).await?;
                                        flows::load_tag_remotes(&app, &b, &r, true);
                                        Ok(())
                                    }
                                }),
                                Some(page),
                                Some(t!("Xóa")),
                                Some(true),
                                Some(done),
                            );
                            Ok(())
                        }
                    }),
                )
                .glyph(kapygit_tui::render::icons::Glyph::Remote)
            })
            .collect();
        flows::child_menu(app, &t!("XÓA TAG {0} · chọn remote", tag.name), menu);
        return Ok(());
    }
    if multi_select(kind) {
        let paths: Vec<String> = {
            let b = browser.borrow();
            if !b.checked.is_empty() {
                b.data.items.iter().filter(|i| b.checked.contains(&i.id)).filter_map(|i| i.path.clone()).collect()
            } else {
                item.as_ref().and_then(|i| i.path.clone()).into_iter().collect()
            }
        };
        match t_ {
            "s" if !paths.is_empty() => flows::preview_operation(app, GitOperation::Stage { paths }, root).await,
            "u" if !paths.is_empty() => flows::preview_operation(app, GitOperation::Unstage { paths }, root).await,
            "c" => {
                let (branch, staged) = {
                    let b = browser.borrow();
                    (b.data.branch.clone(), b.data.items.iter().any(|item| item.staged))
                };
                flows::ask_commit_message(app, root.clone(), &branch, staged);
            }
            "S" => {
                let (branch, staged, files, checked) = {
                    let b = browser.borrow();
                    let files: Vec<String> = b.data.items.iter().filter_map(|i| i.path.clone()).collect();
                    let checked: Vec<String> = b.data.items.iter().filter(|i| b.checked.contains(&i.id)).filter_map(|i| i.path.clone()).collect();
                    (b.data.branch.clone(), b.data.items.iter().any(|i| i.staged), files, checked)
                };
                flows::stash_save_menu(app, root.clone(), &branch, &files, checked, Some(staged));
            }
            "v" => {
                let mut b = browser.borrow_mut();
                b.staged = !b.staged;
                b.preview.clear();
                b.notice = if b.staged { "Diff index (staged)".into() } else { "Diff working tree".into() };
            }
            "f" => flows::open_inspect(app, InspectKind::Conflicts, Some(root)).await,
            "e" if item.as_ref().is_some_and(|i| i.path.is_some()) => {
                let file = Path::new(&root).join(item.unwrap().path.unwrap());
                let (inner, b, r) = (app.clone(), browser.clone(), root.clone());
                run(
                    app,
                    t!("Mở editor"),
                    async move {
                        let protected = inner.protected();
                        flows::with_external_terminal(&inner, || kapygit_core::tools::open_editor(Path::new(&r), &file, &protected).map_err(|e| e.to_string()))
                            .await?;
                        let data = inner.work_as::<InspectData>(editing::inspect(&r, kind), 1).await?;
                        b.borrow_mut().replace(data);
                        Ok(())
                    },
                    None,
                    false,
                )
                .await;
            }
            "m" => {
                // Only the steps the operation in progress takes: a merge has no commit to skip
                // and no bisect to mark.
                let operation_now = app.s.borrow().snapshots.get(&root).map(|s| s.operation.clone()).unwrap_or_default();
                let choices: Vec<(GitOperation, Option<String>)> = match operation_now.as_str() {
                    "MERGE_HEAD" => vec![
                        (GitOperation::Continue, Some(t!("Hoàn tất merge (tạo merge commit)"))),
                        (GitOperation::Abort, Some(t!("Hủy merge, trở về như trước khi merge"))),
                    ],
                    "rebase-merge" | "rebase-apply" | "CHERRY_PICK_HEAD" | "REVERT_HEAD" => {
                        vec![(GitOperation::Continue, None), (GitOperation::Skip, None), (GitOperation::Abort, None)]
                    }
                    "BISECT_LOG" => vec![
                        (GitOperation::BisectGood, None),
                        (GitOperation::BisectBad, None),
                        (GitOperation::BisectSkip, None),
                        (GitOperation::BisectReset, None),
                    ],
                    _ => [
                        GitOperation::Continue,
                        GitOperation::Skip,
                        GitOperation::Abort,
                        GitOperation::BisectGood,
                        GitOperation::BisectBad,
                        GitOperation::BisectSkip,
                        GitOperation::BisectReset,
                    ]
                    .into_iter()
                    .map(|operation| (operation, None))
                    .collect(),
                };
                let items = choices
                    .into_iter()
                    .map(|(operation, label)| {
                        let root = root.clone();
                        let glyph = kapygit_tui::views::menu::operation_glyph(&operation);
                        MenuItem::new(
                            label.unwrap_or_else(|| operation.label()),
                            act(move |app| {
                                let (operation, root) = (operation.clone(), root.clone());
                                async move {
                                    flows::preview_operation(&app, operation, root).await;
                                    Ok(())
                                }
                            }),
                        )
                        .glyph(glyph)
                    })
                    .collect();
                let title = match operation_now.as_str() {
                    "MERGE_HEAD" => t!("MERGE ĐANG CHỜ · hoàn tất hoặc hủy"),
                    _ => t!("WORKFLOW · tiếp tục / hủy"),
                };
                flows::child_menu(app, &title, items);
            }
            "d" if kind == InspectKind::Working && !paths.is_empty() => flows::preview_operation(app, GitOperation::Discard { paths }, root).await,
            "i" if kind == InspectKind::Working && item.as_ref().is_some_and(|i| i.path.is_some() && i.label.starts_with("??")) => {
                let path = item.unwrap().path.unwrap();
                let items = [GitOperation::Ignore { path: path.clone(), local: false }, GitOperation::Ignore { path: path.clone(), local: true }]
                    .into_iter()
                    .map(|operation| {
                        let root = root.clone();
                        let glyph = kapygit_tui::views::menu::operation_glyph(&operation);
                        MenuItem::new(
                            operation.label(),
                            act(move |app| {
                                let (operation, root) = (operation.clone(), root.clone());
                                async move {
                                    flows::preview_operation(&app, operation, root).await;
                                    Ok(())
                                }
                            }),
                        )
                        .glyph(glyph)
                    })
                    .collect();
                flows::child_menu(app, &t!("IGNORE {0}", path), items);
            }
            "i" if kind == InspectKind::Working => browser.borrow_mut().notice = t!("Chỉ ignore được file chưa theo dõi (??)."),
            "o" | "t" if item.as_ref().is_some_and(|i| i.path.is_some() && (kind == InspectKind::Conflicts || i.conflict)) => {
                let path = item.unwrap().path.unwrap();
                let side = if t_ == "o" { ConflictSide::Ours } else { ConflictSide::Theirs };
                flows::preview_operation(app, GitOperation::Resolve { path, side }, root).await;
            }
            "h" if item.as_ref().is_some_and(|i| i.path.is_some()) => {
                let name = item.unwrap().path.unwrap();
                let (inner, b, r) = (app.clone(), browser.clone(), root.clone());
                run(app, t!("Đọc các đoạn thay đổi"), async move { hunk_menu(&inner, &b, r, name).await }, None, false).await;
            }
            _ => {}
        }
    } else if kind == InspectKind::Stash {
        if t_ == "s" {
            let (branch, files) = {
                let b = browser.borrow();
                (b.data.branch.clone(), b.data.working.clone())
            };
            flows::quick_stash(app, root.clone(), Some(branch), Some(files)).await;
        } else if t_ == "n" {
            let branch = browser.borrow().data.branch.clone();
            flows::stash_save_menu(app, root.clone(), &branch, &[], Vec::new(), None);
        } else if t_ == "b"
            && let Some(item) = item.clone().filter(|i| i.sha.is_some())
        {
            let (id, sha) = (item.id.clone(), item.sha.clone().unwrap());
            let r = root.clone();
            flows::ask_value(
                app,
                &t!("Tên branch mới cho {0}:", id),
                "",
                accept(move |app, name| {
                    let (root, id, sha) = (r.clone(), id.clone(), sha.clone());
                    async move {
                        flows::preview_operation(&app, GitOperation::StashBranch { id, sha, name }, root).await;
                        Ok(())
                    }
                }),
            );
        } else if t_ == "R"
            && let Some(item) = item.clone().filter(|i| i.sha.is_some())
        {
            let (id, sha) = (item.id.clone(), item.sha.clone().unwrap());
            let current = item.stash.as_ref().map(|s| s.message.clone()).unwrap_or_default();
            let r = root.clone();
            flows::ask_value(
                app,
                &t!("Tên mới cho {0}:", id),
                &current,
                accept(move |app, message| {
                    let (root, id, sha) = (r.clone(), id.clone(), sha.clone());
                    async move {
                        flows::preview_operation(&app, GitOperation::StashRename { id, sha, message }, root).await;
                        Ok(())
                    }
                }),
            );
        } else if let Some(item) = item.filter(|i| i.sha.is_some() && ["a", "p", "d"].contains(&t_)) {
            let (id, sha) = (item.id.clone(), item.sha.clone().unwrap());
            let operation = match t_ {
                "a" => GitOperation::StashApply { id, sha },
                "p" => GitOperation::StashPop { id, sha },
                _ => GitOperation::StashDrop { id, sha },
            };
            flows::preview_operation(app, operation, root).await;
        }
    } else if kind == InspectKind::Worktrees {
        if t_ == "n" {
            let r = root.clone();
            flows::ask_value(
                app,
                &t!("Branch local cho worktree mới:"),
                "",
                accept(move |app, branch| {
                    let root = r.clone();
                    async move {
                        let base = Path::new(&root);
                        let name = base.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let suggested = base.parent().unwrap_or(base).join(format!("{name}-{}", branch.replace('/', "-")));
                        let r = root.clone();
                        flows::ask_value(
                            &app,
                            &t!("Đường dẫn worktree mới:"),
                            &suggested.to_string_lossy(),
                            accept(move |app, location| {
                                let (root, branch) = (r.clone(), branch.clone());
                                async move {
                                    flows::preview_operation(&app, GitOperation::WorktreeAdd { location, branch }, root).await;
                                    Ok(())
                                }
                            }),
                        );
                        Ok(())
                    }
                }),
            );
        } else if t_ == "d"
            && let Some(path) = item.and_then(|i| i.path)
        {
            flows::preview_operation(app, GitOperation::WorktreeRemove { location: path }, root).await;
        }
    } else if kind == InspectKind::Submodules && t_ == "u" {
        if let Some(path) = item.and_then(|i| i.path) {
            flows::preview_operation(app, GitOperation::SubmoduleUpdate { path }, root).await;
        }
    } else if kind == InspectKind::Tags
        && let Some(item) = item.filter(|i| i.object_sha.is_some())
    {
        let tag = TagSelection { name: item.id.clone(), object_sha: item.object_sha.clone().unwrap() };
        if t_ == "d" {
            let (r, tg, f) = (root.clone(), tag.clone(), refresh.clone());
            flows::confirm_action(
                app,
                &t!("XÓA TAG LOCAL"),
                vec![
                    format!("Tag: {}", item.id),
                    format!("Commit: {}", item.sha.clone().unwrap_or_else(|| "undefined".into())),
                    t!("Chỉ xóa local; giữ tag trên remote."),
                ],
                act(move |app| {
                    let (root, tag, f) = (r.clone(), tg.clone(), f.clone());
                    async move {
                        app.work(editing::tag_delete(&root, tag)).await?;
                        f(app.clone()).await
                    }
                }),
                None,
                None,
                None,
                None,
            );
        }
        if t_ == "p" {
            let (inner, r, f) = (app.clone(), root.clone(), refresh.clone());
            run(
                app,
                t!("Đọc danh sách remote"),
                async move {
                    let remotes = inner.work_as::<Vec<TagRemote>>(editing::tag_remotes(&r), 1).await?;
                    if remotes.is_empty() {
                        return Err(t!("Repo chưa có remote."));
                    }
                    let items = remotes
                        .into_iter()
                        .map(|remote| {
                            let (r, tag, f) = (r.clone(), tag.clone(), f.clone());
                            MenuItem::new(
                                remote.name.clone(),
                                act(move |app| {
                                    let (r, tag, f, remote) = (r.clone(), tag.clone(), f.clone(), remote.clone());
                                    async move {
                                        let mut lines = vec![format!("Tag: {}", tag.name), format!("Remote: {}", remote.name)];
                                        lines.extend(remote.urls.iter().cloned());
                                        lines.push(t!("Chỉ push tag này; không force và không push branch."));
                                        let name = remote.name.clone();
                                        // Back to the Tags page, not to the remote menu.
                                        let page = app.modal().and_then(|menu| menu.borrow().parent.clone());
                                        flows::confirm_action(
                                            &app,
                                            "PUSH TAG",
                                            lines,
                                            act(move |app| {
                                                let (r, tag, f, name) = (r.clone(), tag.clone(), f.clone(), name.clone());
                                                async move {
                                                    app.work(editing::tag_push(&r, tag, &name)).await?;
                                                    f(app.clone()).await
                                                }
                                            }),
                                            Some(page),
                                            None,
                                            None,
                                            None,
                                        );
                                        Ok(())
                                    }
                                }),
                            )
                            .glyph(kapygit_tui::render::icons::Glyph::Remote)
                        })
                        .collect();
                    flows::child_menu(&inner, &t!("PUSH TAG · chọn remote"), items);
                    Ok(())
                },
                None,
                false,
            )
            .await;
        }
    }
    Ok(())
}

async fn open_repo(app: &Shared, location: String) {
    let revision = app.view_revision();
    let destination: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let (inner, dest) = (app.clone(), destination.clone());
    run(
        app,
        t!("Mở repository"),
        async move {
            flows::add_repos(&inner, vec![location.clone()], true).await?;
            *dest.borrow_mut() = Some(kapygit_core::git::paths::repository(Path::new(&location)).map_err(|e| e.to_string())?.to_string_lossy().into_owned());
            Ok(())
        },
        None,
        true,
    )
    .await;
    let destination = destination.borrow().clone();
    if let Some(destination) = destination.filter(|_| revision == app.view_revision()) {
        {
            let mut s = app.s.borrow_mut();
            s.repo_cursor = s.config.repos.iter().position(|r| *r == destination).unwrap_or(0);
            s.branch_cursor = 0;
        }
        app.bump_revision();
        app.set_modal(None);
    }
}

async fn hunk_menu(app: &Shared, browser: &Rc<RefCell<InspectBrowser>>, root: String, name: String) -> R {
    let (_, hunks) = app.work_as::<(String, Vec<String>)>(editing::hunks(&root, &name), 1).await?;
    let items = hunks
        .into_iter()
        .enumerate()
        .map(|(index, hunk)| {
            let (b, root, name) = (browser.clone(), root.clone(), name.clone());
            let label = format!("{} · {}", index + 1, hunk.split('\n').next().unwrap_or(""));
            MenuItem::new(
                label,
                act(move |app| {
                    let (b, root, name, hunk) = (b.clone(), root.clone(), name.clone(), hunk.clone());
                    async move {
                        {
                            let mut b = b.borrow_mut();
                            b.preview = hunk.split('\n').enumerate().map(|(i, line)| format!("{i:>3} {line}")).collect::<Vec<_>>().join("\n");
                            b.offset = 0;
                        }
                        let preview_b = b.clone();
                        let (r1, n1, r2, n2) = (root.clone(), name.clone(), root.clone(), name.clone());
                        flows::child_menu(
                            &app,
                            &t!("STAGE HUNK / DÒNG · xem preview tại diff"),
                            vec![
                                MenuItem::new(
                                    t!("Xem hunk có số dòng"),
                                    act(move |app| {
                                        let lines: Vec<String> = preview_b.borrow().preview.split('\n').map(str::to_string).collect();
                                        let parent = app.modal();
                                        app.set_modal(Some(modal(Modal {
                                            title: t!("HUNK · số dòng để chọn dải"), lines, parent, ..Modal::default()
                                        })));
                                        async { Ok(()) }
                                    }),
                                )
                                .glyph(kapygit_tui::render::icons::Glyph::Diff),
                                MenuItem::new(
                                    t!("Stage toàn bộ hunk"),
                                    act(move |app| {
                                        let (root, name) = (r1.clone(), n1.clone());
                                        async move {
                                            flows::preview_operation(&app, GitOperation::StageHunk { path: name, hunk: index }, root).await;
                                            Ok(())
                                        }
                                    }),
                                )
                                .glyph(kapygit_tui::render::icons::Glyph::Stage),
                                MenuItem::new(
                                    t!("Stage dải dòng thay đổi (số dòng trong hunk, header là 0)"),
                                    act(move |app| {
                                        let (root, name) = (r2.clone(), n2.clone());
                                        async move {
                                            flows::ask_value(
                                                &app,
                                                &t!("Dải dòng trong hunk, ví dụ 1-3:"),
                                                "",
                                                accept(move |app, value| {
                                                    let (root, name) = (root.clone(), name.clone());
                                                    async move {
                                                        let value = value.trim().to_string();
                                                        let (first, last) = match value.split_once('-') {
                                                            Some((a, b)) => (a.parse::<usize>().ok(), b.parse::<usize>().ok()),
                                                            None => (value.parse::<usize>().ok(), value.parse::<usize>().ok()),
                                                        };
                                                        let valid = value.chars().all(|c| c.is_ascii_digit() || c == '-') && !value.is_empty();
                                                        let (Some(first), Some(last)) = (first, last).filter_none(valid) else {
                                                            return Err(t!("Nhập số dòng hoặc dải, ví dụ 1-3."));
                                                        };
                                                        flows::preview_operation(&app, GitOperation::StageLines { path: name, hunk: index, first, last }, root)
                                                            .await;
                                                        Ok(())
                                                    }
                                                }),
                                            );
                                            Ok(())
                                        }
                                    }),
                                )
                                .glyph(kapygit_tui::render::icons::Glyph::Lines),
                            ],
                        );
                        Ok(())
                    }
                }),
            )
            .glyph(kapygit_tui::render::icons::Glyph::Lines)
        })
        .collect();
    flows::child_menu(app, &format!("HUNKS · {name}"), items);
    Ok(())
}

trait FilterNone {
    fn filter_none(self, keep: bool) -> Self;
}
impl FilterNone for (Option<usize>, Option<usize>) {
    fn filter_none(self, keep: bool) -> Self {
        if keep { self } else { (None, None) }
    }
}

/// Checks or unchecks repos in the Workspace. The mark is also what Merge all (B) goes by: an
/// unchecked repo is saved as left out of Merge all, a checked one joins it again.
fn set_checked(app: &Shared, roots: Vec<String>, check: bool) {
    {
        let mut s = app.s.borrow_mut();
        for root in &roots {
            if check {
                s.checked.insert(root.clone());
            } else {
                s.checked.remove(root);
            }
        }
    }
    let config = app.config();
    let wanted = if check { None } else { Some(false) };
    let changed: Vec<String> =
        roots.into_iter().filter(|root| config.metadata.as_ref().and_then(|m| m.get(root)).and_then(|i| i.merge_all) != wanted).collect();
    if changed.is_empty() {
        return;
    }
    let app2 = app.clone();
    runtime::spawn(async move {
        let result = flows::persist(&app2, move |current| {
            let update = move |info: &mut kapygit_core::config::RepoInfo| info.merge_all = wanted;
            let changes: Vec<kapygit_core::config::RepoChange> = changed
                .iter()
                .filter(|root| current.repos.contains(*root))
                .map(|root| (root.clone(), &update as &dyn Fn(&mut kapygit_core::config::RepoInfo)))
                .collect();
            kapygit_core::config::update_repo_infos(current, &changes)
        })
        .await;
        if let Err(error) = result {
            app2.log(&error_string(&error), LogContext::action("storage").level(Level::Error));
        }
    });
}

/// m, b and B open the target picker first; nothing is synced until a target is chosen.
fn merge_with_target(app: &Shared, roots: Vec<String>, merge_all: bool, skipped: Vec<String>, label: String) {
    if app.busy() {
        return;
    }
    if let Err(text) = flows::choose_target(app, roots, merge_all, skipped, label) {
        app.message(&t!("Đã dừng · xem chi tiết"), &text);
    }
}
