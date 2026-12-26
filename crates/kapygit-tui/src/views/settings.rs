//! Settings: application options and Git identity. Ported from `src/settings-view.ts`.

use crate::mouse::{Areas, Hit, shift};
use crate::render::screen::{color as c, fit, panel, stack_panels, surface, viewport, width};
use crate::views::common::{button, buttons};
use crate::views::progress::{Loading, placeholder, spinner};
use kapygit_core::git::identity::{ConfigValue, GitIdentity, IdentityKey, IdentityScope};
use kapygit_core::git::status::protected_branch_names;
use kapygit_core::i18n::Language;
use kapygit_core::t;
use kapygit_core::text::safe;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    CacheEnabled,
    MouseEnabled,
    AskPushAfterMergeAll,
    AutoSelectNewBranches,
    ImportRemoteBranches,
    ReturnAfterMerge,
    CheckUpdates,
}

/// The on/off setting shown on `row` of Settings · app.
pub fn toggle_row(row: usize) -> Option<Toggle> {
    match row {
        3 => Some(Toggle::CacheEnabled),
        4 => Some(Toggle::MouseEnabled),
        6 => Some(Toggle::AskPushAfterMergeAll),
        7 => Some(Toggle::AutoSelectNewBranches),
        8 => Some(Toggle::ImportRemoteBranches),
        9 => Some(Toggle::ReturnAfterMerge),
        VERSION_ROW => Some(Toggle::CheckUpdates),
        _ => None,
    }
}
pub const LANGUAGE_ROW: usize = 10;
pub const ICONS_ROW: usize = 11;
pub const THEME_ROW: usize = 12;
/// The running version and whether a newer one is out: Enter checks or updates, ←→ turns the
/// daily check off or on.
pub const VERSION_ROW: usize = 13;
pub const LAST_APP_ROW: usize = VERSION_ROW;

/// What is known about newer versions of Kapybara Git.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VersionState {
    /// Not checked yet.
    #[default]
    Unknown,
    Checking,
    /// The last check found nothing newer.
    Current,
    /// This version is out.
    Newer(String),
    /// This version was installed and runs from the next start.
    Installed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsChange {
    WorkerCount(u8),
    Toggle(Toggle, bool),
    Language(Language),
    Icons(crate::render::icons::IconSet),
    Theme(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    App,
    Git,
}

#[derive(Clone, Debug, Default)]
pub struct AppSettings {
    pub worker_count: Option<u8>,
    pub target: Option<String>,
    pub repo_target: Option<String>,
    pub cache_enabled: Option<bool>,
    pub mouse_enabled: Option<bool>,
    pub ask_push_after_merge_all: Option<bool>,
    pub return_after_merge: Option<bool>,
    pub auto_select_new_branches: Option<bool>,
    pub import_remote_branches: Option<bool>,
    pub check_updates: Option<bool>,
    pub protected_branches: Vec<String>,
    pub language: Option<Language>,
}

pub struct SettingsBrowser {
    /// How the session's workers are doing (`2 worker · 1 đang chạy · 0 chờ`), filled in by the app.
    pub workers: String,
    /// One line per worker and per running or queued task, shown under the settings.
    pub worker_lines: Vec<String>,
    pub data: GitIdentity,
    pub scope: IdentityScope,
    pub cursor: usize,
    pub section: Section,
    pub app_cursor: usize,
    pub worker_count: u8,
    pub target: String,
    pub repo_target: Option<String>,
    pub cache_enabled: bool,
    pub mouse_enabled: bool,
    pub ask_push_after_merge_all: bool,
    pub return_after_merge: bool,
    pub auto_select_new_branches: bool,
    pub import_remote_branches: bool,
    pub check_updates: bool,
    /// Filled in by the app, like `workers`.
    pub version: VersionState,
    pub protected_branches: Vec<String>,
    pub language: Language,
    pub notice: String,
    /// The Git identity being read.
    pub loading: Option<Loading>,
}

impl SettingsBrowser {
    pub fn new(data: GitIdentity, settings: &AppSettings) -> SettingsBrowser {
        let mut browser = SettingsBrowser {
            data,
            scope: IdentityScope::Global,
            cursor: 0,
            section: Section::App,
            app_cursor: 0,
            worker_count: 2,
            workers: String::new(),
            worker_lines: Vec::new(),
            target: "dev".into(),
            repo_target: None,
            cache_enabled: true,
            mouse_enabled: true,
            ask_push_after_merge_all: false,
            return_after_merge: true,
            auto_select_new_branches: false,
            import_remote_branches: true,
            check_updates: true,
            version: VersionState::Unknown,
            protected_branches: protected_branch_names(&[]),
            language: Language::Vi,
            notice: String::new(),
            loading: None,
        };
        browser.configure(settings);
        browser
    }
    pub fn configure(&mut self, settings: &AppSettings) {
        self.worker_count = settings.worker_count.unwrap_or(2);
        self.target = settings.target.clone().filter(|target| !target.is_empty()).unwrap_or_else(|| "dev".into());
        self.repo_target = settings.repo_target.clone();
        self.cache_enabled = settings.cache_enabled != Some(false);
        self.mouse_enabled = settings.mouse_enabled != Some(false);
        self.ask_push_after_merge_all = settings.ask_push_after_merge_all == Some(true);
        self.return_after_merge = settings.return_after_merge != Some(false);
        self.auto_select_new_branches = settings.auto_select_new_branches == Some(true);
        self.import_remote_branches = settings.import_remote_branches != Some(false);
        self.check_updates = settings.check_updates != Some(false);
        self.protected_branches = protected_branch_names(&settings.protected_branches);
        self.language = settings.language.unwrap_or(Language::Vi);
    }
    pub fn toggle_value(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::CacheEnabled => self.cache_enabled,
            Toggle::MouseEnabled => self.mouse_enabled,
            Toggle::AskPushAfterMergeAll => self.ask_push_after_merge_all,
            Toggle::AutoSelectNewBranches => self.auto_select_new_branches,
            Toggle::ImportRemoteBranches => self.import_remote_branches,
            Toggle::ReturnAfterMerge => self.return_after_merge,
            Toggle::CheckUpdates => self.check_updates,
        }
    }
    pub fn adjust_app(&self, direction: i8) -> Option<SettingsChange> {
        if self.app_cursor == 0 {
            return Some(SettingsChange::WorkerCount((self.worker_count as i8 + direction).clamp(1, 4) as u8));
        }
        if let Some(toggle) = toggle_row(self.app_cursor) {
            return Some(SettingsChange::Toggle(toggle, direction > 0));
        }
        if self.app_cursor == LANGUAGE_ROW {
            return Some(SettingsChange::Language(next_language(self.language, direction)));
        }
        if self.app_cursor == ICONS_ROW {
            return Some(SettingsChange::Icons(next_icons(crate::render::icons::icon_set(), direction)));
        }
        if self.app_cursor == THEME_ROW {
            return Some(SettingsChange::Theme(next_theme(&crate::render::screen::rendering().theme, direction)));
        }
        None
    }
    pub fn key(&self) -> IdentityKey {
        if self.cursor == 0 { IdentityKey::Name } else { IdentityKey::Email }
    }
    pub fn value(&self, key: IdentityKey) -> ConfigValue {
        let values = if self.scope == IdentityScope::Global { Some(&self.data.global) } else { self.data.local.as_ref() };
        values.map(|values| if key == IdentityKey::Name { values.name.clone() } else { values.email.clone() }).unwrap_or_default()
    }
    pub fn choose(&mut self, scope: IdentityScope) {
        if scope == IdentityScope::Local && self.data.local.is_none() {
            self.notice = self.data.local_error.clone().unwrap_or_else(|| t!("Thêm hoặc chọn một repo để chỉnh cấu hình local."));
            return;
        }
        self.scope = scope;
        self.notice.clear();
    }
}

pub fn next_icons(current: crate::render::icons::IconSet, direction: i8) -> crate::render::icons::IconSet {
    let all = crate::render::icons::IconSet::ALL;
    let index = all.iter().position(|set| *set == current).unwrap_or(0) as isize;
    all[((index + direction as isize).rem_euclid(all.len() as isize)) as usize]
}

/// The theme after (or before, with a negative `direction`) `current`; an unknown name counts as `dark`.
pub fn next_theme(current: &str, direction: i8) -> &'static str {
    let all = kapygit_core::config::THEMES;
    let index = all.iter().position(|theme| *theme == current).unwrap_or(0) as isize;
    all[((index + direction as isize).rem_euclid(all.len() as isize)) as usize]
}

/// The name of `theme` shown in Settings, in the display language.
pub fn theme_label(theme: &str) -> String {
    match theme {
        "light" => t!("sáng"),
        "contrast" => t!("tương phản cao"),
        "soft" => t!("dịu"),
        "warm" => t!("ấm"),
        _ => t!("tối"),
    }
}

pub fn next_language(current: Language, direction: i8) -> Language {
    let all = Language::ALL;
    let index = all.iter().position(|language| *language == current).unwrap_or(0) as isize;
    all[((index + direction as isize).rem_euclid(all.len() as isize)) as usize]
}

/// The theme's name and a strip of its accent colors, so the row shows what the theme looks like.
fn theme_value() -> String {
    let theme = crate::render::screen::rendering().theme;
    let block = if crate::render::icons::icons().is_ascii() { "#" } else { "■" };
    let swatch: String = [c::cyan(block), c::blue(block), c::green(block), c::violet(block), c::yellow(block), c::red(block)].concat();
    format!("{} {swatch}", c::cyan(&theme_label(&theme)))
}

/// The running version, then what is known about newer ones.
fn version_value(state: &VersionState) -> String {
    let current = c::bold(&c::cyan(crate::views::common::app_version()));
    let icons = crate::render::icons::icons();
    match state {
        VersionState::Unknown => current,
        VersionState::Checking => format!("{current}  {}", c::muted(&format!("{} {}", spinner(), t!("đang kiểm tra")))),
        VersionState::Current => format!("{current}  {}", c::green(&t!("{0} mới nhất", icons.clean))),
        VersionState::Newer(version) => format!("{current}  {}", c::yellow(&t!("{0} có bản {1}", icons.ahead, version))),
        VersionState::Installed(version) => format!("{current}  {}", c::green(&t!("{0} đã cài {1}", icons.clean, version))),
    }
}

/// What the setting on `row` does, for the line under the list.
fn describe(row: usize) -> String {
    match row {
        0 => t!("Số repo được đọc cùng lúc. Việc chờ mạng chạy riêng, không chiếm worker."),
        1 => t!("Nhánh nhận merge khi repo không đặt đích riêng."),
        2 => t!("Nhánh nhận merge của riêng repo đang chọn."),
        3 => t!("Mở lại chương trình là thấy ngay trạng thái lần trước, trong lúc đọc mới."),
        4 => t!("Bấm, cuộn và chuột phải để quay lại. Tắt nếu muốn bôi đen chữ bằng chuột."),
        5 => t!("Không bao giờ được chọn làm nguồn hay đích merge."),
        6 => t!("Merge xong thì hỏi có push nhánh đích không."),
        7 => t!("Nhánh mới của người khác được chọn sẵn cho lần merge sau."),
        8 => t!("Khi đồng bộ, nhánh chỉ có trên remote được tạo ở máy."),
        9 => t!("Merge xong thì repo quay về nhánh đang làm."),
        LANGUAGE_ROW => t!("Ngôn ngữ của toàn bộ giao diện."),
        ICONS_ROW => t!("Chọn ascii nếu terminal hiện ô vuông thay cho ký hiệu."),
        THEME_ROW => t!("Màu của giao diện, đổi là thấy ngay."),
        _ => t!("Enter để kiểm tra bản mới ngay. Không tự cài khi chưa hỏi."),
    }
}

pub fn render_settings(browser: &mut SettingsBrowser, size: usize, height: usize, git_version: &str, mouse: Option<&mut dyn Areas>) -> Vec<String> {
    let mut mouse = mouse;
    let tabs =
        buttons(&[button("o", &t!("Ứng dụng")), button("d", "Git identity")], shift(mouse.as_deref_mut(), 2, 2).as_mut().map(|m| m as &mut dyn Areas), None);
    if browser.section == Section::App {
        // Reserve rows for tabs (1), Repo line (1 when height >= 13), footer (1 when height >= 11)
        // and the panel frame (3), so the footer line is never clipped on 24–30 row terminals.
        let count = height
            .saturating_sub(if height >= 13 {
                6
            } else if height >= 11 {
                5
            } else {
                4
            })
            .max(1);
        if let Some(mouse) = mouse.as_deref_mut() {
            mouse.add_area(0, 3, size, count, None, Some(Hit::Scroll { list: "settings-app" }));
        }
        let mut rows = vec![tabs];
        let labels = [
            t!("Số worker"),
            t!("Đích merge mặc định"),
            t!("Đích merge của repo"),
            t!("Cache trạng thái Git"),
            t!("Chuột trong TUI"),
            t!("Nhánh bảo vệ"),
            t!("Hỏi push sau Merge"),
            t!("Tự chọn nhánh mới"),
            t!("Tạo nhánh từ remote"),
            t!("Về nhánh cũ sau merge"),
            t!("Ngôn ngữ"),
            t!("Bộ icon"),
            t!("Theme màu"),
            t!("Phiên bản"),
        ];
        let icons = crate::render::icons::icons();
        let on_off = |value: bool| {
            if value {
                c::green(&crate::render::icons::with_icon(icons.on, &t!("BẬT")))
            } else {
                c::muted(&crate::render::icons::with_icon(icons.off, &t!("TẮT")))
            }
        };
        let values = [
            c::bold(&c::cyan(&browser.worker_count.to_string())),
            c::violet(&safe(&browser.target)),
            if browser.data.root.is_some() {
                c::violet(&safe(&browser.repo_target.clone().unwrap_or_else(|| t!("{0} (kế thừa)", browser.target))))
            } else {
                match browser.loading {
                    Some(loading) => placeholder(loading, &t!("đang đọc")),
                    None => c::muted(&t!("(chưa chọn repo)")),
                }
            },
            on_off(browser.cache_enabled),
            on_off(browser.mouse_enabled),
            c::yellow(&safe(&browser.protected_branches.join(", "))),
            on_off(browser.ask_push_after_merge_all),
            on_off(browser.auto_select_new_branches),
            on_off(browser.import_remote_branches),
            on_off(browser.return_after_merge),
            c::cyan(browser.language.name()),
            c::cyan(&crate::render::icons::with_icon(icons.settings, crate::render::icons::icon_set().name())),
            theme_value(),
            t!("{0} · tự kiểm tra {1}", version_value(&browser.version), on_off(browser.check_updates)),
        ];
        // The longest label plus a gap, so a long name never runs into its value (classic keeps
        // the 1.x column).
        let label_size = if icons.decorated { labels.iter().map(|label| width(label)).max().unwrap_or(0).max(19) + 2 } else { 21 };
        for (_, index) in viewport(&labels, browser.app_cursor, count) {
            let y = rows.len() + 2;
            if let Some(mouse) = mouse.as_deref_mut() {
                mouse.add_area(2, y, size.saturating_sub(4), 1, Some(Hit::Row { list: "settings-app", index }), None);
            }
            let prefix = format!(" {} {} {}", if browser.app_cursor == index { "›" } else { " " }, fit(&labels[index], label_size), values[index]);
            // With an icon set, how to change a value shows on the selected row only, so the list
            // reads as names and values (classic keeps a hint on every row, as in 1.x).
            let hint = !icons.decorated || browser.app_cursor == index;
            let extra = if index == 0 {
                let x = 2 + width(&prefix) + 2;
                let keys = buttons(&[button("-", ""), button("+", "")], shift(mouse.as_deref_mut(), x, y).as_mut().map(|m| m as &mut dyn Areas), None);
                let range = t!("←→ · 1–4 · mặc định theo CPU (2–4)");
                // The live status first (it is what the row is for now), the editing hint after.
                match (browser.workers.is_empty(), hint) {
                    (true, true) => t!("  {0} {1}", keys, c::dim(&range)),
                    (true, false) => format!("  {keys}"),
                    (false, true) => format!("  {keys} {} {}", c::cyan(&browser.workers), c::dim(&format!("· {range}"))),
                    (false, false) => format!("  {keys} {}", c::cyan(&browser.workers)),
                }
            } else if !hint {
                String::new()
            } else if index == 2 {
                c::dim(&t!(" · u kế thừa"))
            } else if index == VERSION_ROW {
                c::dim(&match browser.version {
                    VersionState::Newer(_) => t!(" · Enter / U cập nhật · ←→ tự kiểm tra"),
                    VersionState::Installed(_) => t!(" · thoát rồi mở lại để dùng"),
                    _ => t!(" · Enter / U kiểm tra · ←→ tự kiểm tra"),
                })
            } else if toggle_row(index).is_some() {
                c::dim(&t!(" · ← tắt · → bật · Enter đổi"))
            } else if index == LANGUAGE_ROW {
                c::dim(" · n · ←→ · Enter · Tiếng Việt / English")
            } else if index == ICONS_ROW {
                c::dim(&t!(" · ←→ · Enter · unicode / nerd (cần Nerd Font) / ascii / classic"))
            } else if index == THEME_ROW {
                c::dim(&t!(" · ←→ · Enter · tối / sáng / tương phản cao / dịu / ấm"))
            } else {
                String::new()
            };
            let row = fit(&(prefix + &extra), size.saturating_sub(4));
            rows.push(if browser.app_cursor == index { surface(&row, 24) } else { row });
        }
        if height >= 13 {
            rows.push(c::dim(&t!(
                "Repo: {0}",
                safe(&browser.data.root.as_ref().map(|root| root.to_string_lossy().into_owned()).unwrap_or_else(|| t!("(chưa chọn)")))
            )));
        }
        // The workers right here: they are the app's own processes, not a page of their own.
        let room = height.saturating_sub(if height >= 11 { 4 } else { 3 }).saturating_sub(rows.len());
        if !browser.worker_lines.is_empty() && room >= 3 {
            rows.push(String::new());
            rows.extend(browser.worker_lines.iter().take(room - 1).map(|line| fit(line, size.saturating_sub(4))));
        }
        let bottom = height.saturating_sub(if height >= 11 { 4 } else { 3 });
        // What the selected setting does, in words, when there is a row to spare.
        let explain = icons.decorated && height >= 11 && rows.len() < bottom;
        while rows.len() < bottom - usize::from(explain) {
            rows.push(String::new());
        }
        if explain {
            rows.push(fit(&format!("{} {}", c::cyan("›"), describe(browser.app_cursor)), size.saturating_sub(4)));
        }
        if height >= 11 {
            rows.push(c::muted(&t!("Tự lưu cấu hình ứng dụng và ngữ cảnh từng repo.")));
        }
        return panel(&crate::render::icons::with_icon(crate::render::icons::icons().settings, &t!("SETTINGS · ỨNG DỤNG")), &rows, size, height, true);
    }
    let effective_height = if height >= 17 { 7 } else { 0 };
    let edit_height = height - if effective_height > 0 { effective_height - 1 } else { 0 };
    let expanded = edit_height >= 13;
    if let Some(mouse) = mouse.as_deref_mut() {
        mouse.add_area(2, 3, 10, 1, Some(Hit::Target { name: "identity-scope", index: 0 }), None);
        mouse.add_area(14, 3, 14, 1, Some(Hit::Target { name: "identity-scope", index: 1 }), None);
        mouse.add_area(0, 4, size, edit_height.saturating_sub(4), None, Some(Hit::Scroll { list: "settings-identity" }));
    }
    let mut rows = vec![tabs];
    let scope = |name: &str, active: bool| if active { surface(&format!(" {name} "), 24) } else { c::muted(&format!(" {name} ")) };
    rows.push(format!(
        "{}  {}  {}",
        scope("g GLOBAL", browser.scope == IdentityScope::Global),
        scope("l REPO LOCAL", browser.scope == IdentityScope::Local),
        c::green(&format!("● {}", safe(git_version)))
    ));
    rows.push(c::muted(&if browser.scope == IdentityScope::Global {
        t!("Global: danh tính commit mặc định của người dùng hiện tại.")
    } else {
        format!("Local: {}", safe(&browser.data.root.as_ref().map(|root| root.to_string_lossy().into_owned()).unwrap_or_default()))
    }));
    if expanded {
        rows.push(String::new());
    }
    for (index, key) in [IdentityKey::Name, IdentityKey::Email].into_iter().enumerate() {
        if let Some(mouse) = mouse.as_deref_mut() {
            let (y, h) = if expanded { (6 + index * 2, 2) } else { (5 + index, 1) };
            mouse.add_area(2, y, size.saturating_sub(4), h, Some(Hit::Row { list: "settings-identity", index }), None);
        }
        let entry = browser.value(key);
        let value = if let Some(loading) = browser.loading.filter(|_| entry.value.is_empty()) {
            placeholder(loading, &t!("đang đọc"))
        } else if entry.value.is_empty() {
            c::yellow(&t!("(chưa thiết lập)"))
        } else {
            c::bold(&safe(&entry.value))
        };
        let row = format!(" {} {} {value}", if browser.cursor == index { "›" } else { " " }, fit(key.as_str(), 14));
        rows.push(if browser.cursor == index { c::selected(&fit(&row, size.saturating_sub(4))) } else { row });
        if expanded {
            let origin = if browser.loading.is_some() && entry.origin.is_empty() {
                String::new()
            } else if !entry.origin.is_empty() {
                entry.origin.clone()
            } else if browser.scope == IdentityScope::Local {
                t!("kế thừa global/system")
            } else {
                t!("chưa có giá trị global")
            };
            rows.push(if origin.is_empty() { String::new() } else { c::dim(&t!("   Nguồn: {0}", origin)) });
        }
    }
    while rows.len() < edit_height.saturating_sub(4) {
        rows.push(String::new());
    }
    rows.push(c::muted(&t!("Mỗi trường được kiểm tra và lưu riêng vào cấu hình Git.")));
    let editor = panel(&crate::render::icons::with_icon(crate::render::icons::icons().settings, "SETTINGS · GIT IDENTITY"), &rows, size, edit_height, true);
    if effective_height == 0 {
        return editor;
    }
    let details = match &browser.data.effective {
        Some(effective) => {
            let unset = || c::yellow(&t!("Chưa thiết lập"));
            let name = if safe(&effective.name.value).is_empty() { unset() } else { safe(&effective.name.value) };
            let email = if safe(&effective.email.value).is_empty() { unset() } else { safe(&effective.email.value) };
            vec![
                c::muted(&format!("Repo: {}", safe(&browser.data.root.as_ref().map(|root| root.to_string_lossy().into_owned()).unwrap_or_default()))),
                t!("{0} {1}", c::cyan("user.name "), name),
                t!("{0} {1}", c::cyan("user.email"), email),
                c::dim(&t!("Git dùng giá trị hiệu lực này khi tạo commit mới. i để xem nguồn cấu hình.")),
            ]
        }
        None if browser.loading.is_some() => vec![placeholder(browser.loading.unwrap(), &t!("Đang đọc danh tính Git"))],
        None => vec![
            c::muted(&browser.data.local_error.clone().unwrap_or_else(|| t!("Chưa chọn repo."))),
            t!("Global được dùng khi repo không có cấu hình riêng."),
            t!("Thêm repo để xem danh tính hiệu lực cho repo đó."),
            String::new(),
        ],
    };
    stack_panels(&[editor, panel(&t!("EFFECTIVE IDENTITY · danh tính Git đang dùng"), &details, size, effective_height, false)], true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::icons::{IconSet, icon_set, set_icon_set};
    use crate::views::dialog::{DialogKind, DialogModel, render_dialog};
    use kapygit_core::git::identity::{ConfigValue, IdentityValues};

    #[test]
    fn settings_keeps_its_footer_visible_at_every_height_from_11_up() {
        let data = GitIdentity {
            root: Some(std::path::PathBuf::from("/r/api")),
            global: IdentityValues { name: ConfigValue::default(), email: ConfigValue::default() },
            ..GitIdentity::default()
        };
        let mut browser = SettingsBrowser::new(data, &AppSettings::default());
        for height in 11..=25 {
            let lines: Vec<String> =
                render_settings(&mut browser, 96, height, "git version 2.43.0", None).into_iter().map(|line| kapygit_core::text::plain(&line)).collect();
            assert_eq!(lines.len(), height, "height {height}");
            assert!(lines.iter().any(|line| line.contains("Tự lưu cấu hình")), "footer clipped at height {height}:\n{}", lines.join("\n"));
            if height >= 13 {
                assert!(lines.iter().any(|line| line.contains("Repo: /r/api")), "repo line missing at height {height}:\n{}", lines.join("\n"));
            }
        }
    }

    #[test]
    fn ascii_icon_set_uses_ascii_borders_in_panels_and_dialogs() {
        let previous = icon_set();
        set_icon_set(IconSet::Ascii);
        let boxed = panel("TITLE", &["hello".into()], 20, 5, false);
        assert!(boxed.iter().all(|line| kapygit_core::text::plain(line).is_ascii()), "{boxed:?}");
        let mut cache = crate::views::dialog::DialogCache::default();
        let model = DialogModel { lines: vec!["body".into()], ..DialogModel::new(DialogKind::Message, "Hello") };
        let layout = render_dialog(&vec![" ".repeat(60); 20], 60, 20, &model, None, &mut cache);
        let box_chars = ['╭', '╮', '╰', '╯', '─', '│', '├', '┤', '×', '■'];
        assert!(layout.lines.iter().all(|line| !kapygit_core::text::plain(line).chars().any(|ch| box_chars.contains(&ch))), "{:?}", layout.lines);
        set_icon_set(previous);
    }
}
