//! Dialogs match the TypeScript renderDialog output (tests/golden/dialog.json).

use kapygit_core::i18n::{Language, set_language};
use kapygit_tui::render::screen;
use kapygit_tui::views::dialog::{DialogCache, DialogKind, DialogModel, render_dialog};
use serde_json::{Value, json};

#[test]
fn dialogs_match_the_typescript_output() {
    screen::init_color(&["--no-color".to_string()]);
    screen::use_utc_times(true);
    // The recorded output is the 1.x look.
    kapygit_tui::render::icons::set_icon_set(kapygit_tui::render::icons::IconSet::Classic);
    let golden: Value = serde_json::from_str(include_str!("golden/dialog.json")).unwrap();
    let background: Vec<String> = golden["background"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
    let mut failures = Vec::new();
    for case in golden["cases"].as_array().unwrap() {
        let args = case["args"].as_array().unwrap();
        set_language(Language::parse(args[0].as_str().unwrap()).unwrap());
        let m = &args[3];
        let text = |key: &str| m[key].as_str().map(str::to_string);
        let mut model = DialogModel::new(
            match m["kind"].as_str().unwrap() {
                "input" => DialogKind::Input,
                "confirm" => DialogKind::Confirm,
                "menu" => DialogKind::Menu,
                _ => DialogKind::Message,
            },
            m["title"].as_str().unwrap(),
        );
        model.subtitle = text("subtitle");
        model.field = text("field");
        model.value = text("value").unwrap_or_default();
        model.cursor = m["cursor"].as_u64().map(|n| n as usize);
        model.error = text("error");
        model.query = text("query");
        model.primary = text("primary");
        model.danger = m["danger"].as_bool().unwrap_or(false);
        model.focus = m["focus"].as_u64().unwrap_or(0) as usize;
        model.selected = m["selected"].as_u64().unwrap_or(0) as usize;
        model.offset = m["offset"].as_u64().unwrap_or(0) as usize;
        model.lines = m["lines"].as_array().map(|l| l.iter().map(|x| x.as_str().unwrap().to_string()).collect()).unwrap_or_default();
        model.items = m["items"].as_array().map(|l| l.iter().map(|x| x["label"].as_str().unwrap().to_string()).collect()).unwrap_or_default();
        let layout =
            render_dialog(&background, args[1].as_u64().unwrap() as usize, args[2].as_u64().unwrap() as usize, &model, None, &mut DialogCache::default());
        let actual = json!({"lines": layout.lines, "x": layout.x, "y": layout.y, "width": layout.width, "height": layout.height, "visibleRows": layout.visible_rows, "offset": layout.offset});
        if actual != case["out"] {
            let expected = &case["out"];
            let diff: Vec<String> = layout
                .lines
                .iter()
                .enumerate()
                .filter(|(i, l)| expected["lines"][*i].as_str() != Some(l.as_str()))
                .take(3)
                .map(|(i, l)| format!("    {i}: rust {l:?}\n       ts   {:?}", expected["lines"][i]))
                .collect();
            failures.push(format!(
                "{} {} {}x{}: {:?} vs {:?}\n{}",
                args[0],
                m["title"],
                args[1],
                args[2],
                (layout.x, layout.y, layout.width, layout.height, layout.visible_rows, layout.offset),
                (&expected["x"], &expected["y"], &expected["width"], &expected["height"], &expected["visibleRows"], &expected["offset"]),
                diff.join("\n")
            ));
        }
    }
    set_language(Language::Vi);
    assert!(failures.is_empty(), "{} dialog cases differ:\n{}", failures.len(), failures.join("\n"));
}
