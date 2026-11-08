//! The Logs page matches the TypeScript renderLogs output (tests/golden/logs.json).

use kapygit_core::i18n::{Language, set_language};
use kapygit_core::journal::{Journal, LogEntry};
use kapygit_tui::render::screen;
use kapygit_tui::views::logs::{LogBrowser, render_logs};
use serde_json::Value;

fn last(root: &str) -> String {
    root.rsplit('/').next().unwrap_or(root).to_string()
}

#[test]
fn logs_match_the_typescript_output() {
    screen::init_color(&["--no-color".to_string()]);
    screen::use_utc_times(true);
    // The recorded output is the 1.x look.
    kapygit_tui::render::icons::set_icon_set(kapygit_tui::render::icons::IconSet::Classic);
    let golden: Value = serde_json::from_str(include_str!("golden/logs.json")).unwrap();
    let entries: Vec<LogEntry> = serde_json::from_value(golden["entries"].clone()).unwrap();
    let mut failures = Vec::new();
    for case in golden["cases"].as_array().unwrap() {
        set_language(Language::parse(case["lang"].as_str().unwrap()).unwrap());
        let mut journal = Journal::new(std::env::temp_dir().join(format!("kapygit-golden-logs-{}.jsonl", std::process::id())));
        journal.entries = entries.clone();
        journal.session = "s1".into();
        journal.set_error(case["error"].as_str().unwrap());
        let mut browser = LogBrowser::new();
        match case["scenario"].as_str().unwrap() {
            "moved" => browser.move_by(&journal, 3),
            "level" => browser.cycle_level(),
            "repo" => browser.cycle_repo(&journal, &["/r/api".into(), "/r/web".into()]),
            "errors" => browser.toggle_errors(),
            "session" => browser.toggle_session(&journal),
            "search" => browser.search("message 1"),
            "none" => browser.search("zzz"),
            "end" => browser.jump(&journal, true),
            _ => {}
        }
        let out = render_logs(&mut browser, &journal, case["size"].as_u64().unwrap() as usize, case["height"].as_u64().unwrap() as usize, &last, None);
        let expected: Vec<String> = case["out"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
        if out != expected {
            let diff: Vec<String> = out
                .iter()
                .zip(&expected)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .take(2)
                .map(|(i, (a, b))| format!("    {i}: rust {a:?}\n       ts   {b:?}"))
                .collect();
            failures.push(format!("{} {} {}:\n{}", case["lang"], case["scenario"], case["size"], diff.join("\n")));
        }
    }
    set_language(Language::Vi);
    assert!(failures.is_empty(), "{} log cases differ:\n{}", failures.len(), failures.join("\n"));
}
