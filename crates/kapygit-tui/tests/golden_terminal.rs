//! Frame painting emits the same bytes as the TypeScript TerminalFrame (tests/golden/terminal.json).

use kapygit_tui::render::terminal::TerminalFrame;
use serde_json::Value;

#[test]
fn frame_updates_match_the_typescript_terminal_renderer() {
    kapygit_tui::render::icons::set_icon_set(kapygit_tui::render::icons::IconSet::Classic);
    let cases: Vec<Value> = serde_json::from_str(include_str!("golden/terminal.json")).unwrap();
    for case in &cases {
        let canvas = case["canvas"].as_str().unwrap();
        let mut frame = TerminalFrame::default();
        for (index, step) in case["frames"].as_array().unwrap().iter().enumerate() {
            let lines: Vec<String> = step["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
            let out = frame.paint(&lines, step["columns"].as_u64().unwrap() as usize, step["rows"].as_u64().unwrap() as usize, canvas);
            assert_eq!(out, case["out"][index].as_str().unwrap(), "frame {index} of {:?} (canvas {:?})", lines, canvas);
        }
    }
}
