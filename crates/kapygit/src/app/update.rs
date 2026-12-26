//! Newer versions of Kapybara Git in the TUI: the daily check, the marks in the header and in
//! Settings, and the dialogs of Settings → `U`. What updating does is in
//! [`kapygit_core::update`].

use super::flows::run;
use super::keys::interaction_dialog;
use super::{Act, Modal, NoticeLevel, Shared, act, modal};
use crate::runtime::{self, off_thread, sleep};
use kapygit_core::journal::{Level, LogContext};
use kapygit_core::t;
use kapygit_core::time::now_millis;
use kapygit_core::update::{self, CHECK_EVERY, Install, LastCheck, Plan, Source, Version};
use kapygit_tui::render::icons::icons;
use kapygit_tui::views::common::app_version;
use kapygit_tui::views::settings::VersionState;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type R<T = ()> = Result<T, String>;

/// After a check that failed (offline, a proxy), the next automatic one waits this long.
const RETRY: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Default)]
pub struct UpdateState {
    source: Option<Source>,
    /// What the last check found, newer or not.
    latest: Option<Version>,
    /// Installed by this session; it runs from the next start.
    installed: Option<Version>,
    checking: bool,
    /// When the next automatic check is due.
    next: Option<Instant>,
}

impl UpdateState {
    /// The state at start: the saved result of an earlier check, unless checks are off.
    pub fn at_start(file: &Path, enabled: bool) -> UpdateState {
        let source = Source::for_process();
        if source.is_none() || !enabled {
            return UpdateState { source, next: Some(Instant::now()), ..UpdateState::default() };
        }
        let saved = update::load_check(file);
        let now = now_millis();
        let wait = saved.filter(|check| !check.is_due(now)).map(|check| CHECK_EVERY.saturating_sub(Duration::from_millis((now - check.at_millis) as u64)));
        UpdateState { source, latest: saved.map(|check| check.latest), next: Some(Instant::now() + wait.unwrap_or_default()), ..UpdateState::default() }
    }
}

fn newer(state: &UpdateState) -> Option<Version> {
    state.latest.filter(|latest| latest.is_newer_than(app_version()))
}

/// The mark next to the version in the header.
pub fn header_mark(app: &Shared) -> Option<String> {
    let state = app.update.borrow();
    match state.installed {
        Some(version) => Some(t!("{0} {1} sau khi mở lại", icons().clean, version)),
        None => newer(&state).map(|version| format!("{} {version}", icons().ahead)),
    }
}

/// The version row of Settings.
pub fn settings_state(app: &Shared) -> VersionState {
    let state = app.update.borrow();
    match (state.installed, state.checking, newer(&state), state.latest) {
        (Some(version), ..) => VersionState::Installed(version.to_string()),
        (_, true, ..) => VersionState::Checking,
        (_, _, Some(version), _) => VersionState::Newer(version.to_string()),
        (_, _, None, Some(_)) => VersionState::Current,
        _ => VersionState::Unknown,
    }
}

/// Keeps what a check found, for this session and the next starts.
fn found(app: &Shared, latest: Version) {
    let mut state = app.update.borrow_mut();
    state.latest = Some(latest);
    state.next = Some(Instant::now() + CHECK_EVERY);
    drop(state);
    let (file, check) = (app.file.clone(), LastCheck { at_millis: now_millis(), latest });
    std::thread::spawn(move || update::save_check(&file, check));
}

/// Called once a second: looks for a new version once a day, in the background.
pub fn tick(app: &Shared) {
    {
        let state = app.update.borrow();
        let due = state.next.is_some_and(|next| next <= Instant::now());
        if !due || state.checking || state.installed.is_some() || state.source.is_none() {
            return;
        }
        let s = app.s.borrow();
        if s.config.check_updates == Some(false) || s.exiting || s.shutting_down || !s.busy.is_empty() {
            return;
        }
    }
    let Some(source) = app.update.borrow().source.clone() else { return };
    app.update.borrow_mut().checking = true;
    let app = app.clone();
    runtime::spawn(async move {
        let result = off_thread(app.wake.clone(), move || {
            // An update by an earlier Windows session left its old executable behind.
            if let Ok(install) = Install::of_this_process() {
                update::remove_leftovers(&install);
            }
            update::latest(&source)
        })
        .await;
        app.update.borrow_mut().checking = false;
        match result {
            Ok(Ok(latest)) => {
                found(&app, latest);
                if latest.is_newer_than(app_version()) && app.s.borrow().notice.is_empty() {
                    app.notify(&t!("Có Kapybara Git {0} · mở Settings (6) rồi nhấn U để cập nhật", latest), NoticeLevel::Info);
                }
            }
            // Being offline is no news; Settings → U says why when the user asks.
            _ => app.update.borrow_mut().next = Some(Instant::now() + RETRY),
        }
        app.render();
    });
}

/// Settings → `U`, Enter on the version row, or a click on the header mark: checks now, then
/// offers the update or says how to get it.
pub async fn check_and_offer(app: &Shared) {
    if app.busy() || interaction_dialog(app).is_some() {
        return;
    }
    let (source, installed) = {
        let state = app.update.borrow();
        (state.source.clone(), state.installed)
    };
    if let Some(version) = installed {
        offer_quit(app, version);
        return;
    }
    let Some(source) = source else { return };
    let revision = app.view_revision();
    let flow = app.clone();
    run(
        app,
        t!("Kiểm tra bản mới"),
        async move {
            let app = flow;
            let asked = source.clone();
            let latest = off_thread(app.wake.clone(), move || update::latest(&asked)).await?.map_err(|error| error.to_string())?;
            found(&app, latest);
            if revision != app.view_revision() {
                return Ok(());
            }
            let checked = source.clone();
            let plan = off_thread(app.wake.clone(), move || Install::of_this_process().map(|install| update::plan(install, latest, &checked)))
                .await?
                .map_err(|error| error.to_string())?;
            if latest.is_newer_than(app_version()) {
                offer(&app, plan, source);
            } else {
                app.message(
                    &t!("KAPYBARA GIT {0}", app_version()),
                    &t!("Đang dùng bản mới nhất.\n\nCách cài: {0}\n{1}", plan.install.method.label(), plan.install.executable.display()),
                );
                if let Some(message) = app.modal() {
                    message.borrow_mut().about_app = true;
                }
            }
            Ok(())
        },
        None,
        false,
    )
    .await;
}

/// The lines every offer starts with.
fn summary(plan: &Plan) -> Vec<String> {
    vec![
        format!("{} → {}", app_version(), plan.latest),
        String::new(),
        t!("Cách cài: {0}", plan.install.method.label()),
        plan.install.executable.display().to_string(),
        t!("Có gì mới: {0}", update::release_url(plan.latest)),
        String::new(),
    ]
}

fn offer(app: &Shared, plan: Plan, source: Source) {
    let version = plan.latest;
    let mut lines = summary(&plan);
    let (heading, primary, action): (_, _, Act) = if plan.automatic {
        lines.push(match &plan.install.method {
            update::Method::Npm { .. } => t!("Sẽ chạy: {0}", plan.command),
            _ => t!("Sẽ tải file bên dưới, kiểm tra SHA-256 rồi thay file chạy:\n{0}", plan.command),
        });
        lines.push(t!("Cấu hình, workspace và log giữ nguyên."));
        (t!("CẬP NHẬT"), t!("Cập nhật"), act(move |app| install(app, plan.clone(), source.clone())))
    } else if plan.command.is_empty() {
        lines.push(plan.note);
        let parent = app.modal();
        app.set_modal(Some(modal(Modal {
            title: t!("KAPYBARA GIT {0}", version),
            heading: Some(t!("CÓ BẢN MỚI")),
            about_app: true,
            lines: split(lines),
            parent,
            ..Modal::default()
        })));
        return;
    } else {
        lines.push(t!("Để cập nhật, chạy lệnh này trong terminal:"));
        lines.push(plan.command.clone());
        if !plan.note.is_empty() {
            lines.push(String::new());
            lines.push(plan.note.clone());
        }
        let command = plan.command;
        (
            t!("CÓ BẢN MỚI"),
            t!("Sao chép lệnh"),
            act(move |app| {
                let command = command.clone();
                async move {
                    let copied = command.clone();
                    if off_thread(app.wake.clone(), move || kapygit_core::tools::copy_text(&copied)).await?.is_err() {
                        app.message(&t!("Không ghi được clipboard."), &command);
                    }
                    Ok(())
                }
            }),
        )
    };
    let parent = app.modal();
    app.set_modal(Some(modal(Modal {
        title: t!("KAPYBARA GIT {0}", version),
        heading: Some(heading),
        about_app: true,
        lines: split(lines),
        parent,
        confirm: true,
        done: Some(t!("Đã sao chép lệnh cập nhật vào clipboard.")),
        primary: Some(primary),
        action: Some(action),
        ..Modal::default()
    })));
}

fn split(lines: Vec<String>) -> Vec<String> {
    lines.iter().flat_map(|line| line.split('\n')).map(str::to_string).collect()
}

/// Runs the plan while the status line follows its steps.
async fn install(app: Shared, plan: Plan, source: Source) -> R {
    let step = Arc::new(Mutex::new(t!("Đang cập nhật lên {0}…", plan.latest)));
    let running = Arc::new(());
    {
        // Ends by itself once `install` has returned and dropped `running`.
        let (app, step, running) = (app.clone(), step.clone(), Arc::downgrade(&running));
        runtime::spawn(async move {
            while running.upgrade().is_some() {
                app.s.borrow_mut().busy = step.lock().map(|text| text.clone()).unwrap_or_default();
                app.render();
                sleep(Duration::from_millis(100)).await;
            }
        });
    }
    let version = plan.latest;
    let result = off_thread(app.wake.clone(), move || {
        update::apply(&plan, &source, &|text| {
            if let Ok(mut step) = step.lock() {
                *step = text;
            }
        })
    })
    .await;
    drop(running);
    result?.map_err(|error| error.to_string())?;
    app.update.borrow_mut().installed = Some(version);
    app.log(&t!("Đã cập nhật Kapybara Git {0} → {1}", app_version(), version), LogContext::action("app.update").level(Level::Success));
    offer_quit(&app, version);
    Ok(())
}

fn offer_quit(app: &Shared, version: Version) {
    let parent = app.modal();
    app.set_modal(Some(modal(Modal {
        title: t!("KAPYBARA GIT {0}", version),
        heading: Some(t!("ĐÃ CẬP NHẬT")),
        about_app: true,
        lines: vec![
            t!("Phiên này vẫn chạy bản {0}. Thoát rồi chạy lại kapygit để dùng bản {1}.", app_version(), version),
            t!("Máy chủ MCP đang mở trong AI client cũng cần khởi động lại."),
        ],
        parent,
        confirm: true,
        primary: Some(t!("Thoát")),
        done: Some(t!("Đang thoát, chờ worker dừng và lưu log")),
        action: Some(act(|app| async move {
            super::flows::request_quit(&app);
            Ok(())
        })),
        ..Modal::default()
    })));
}
