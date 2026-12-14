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
    // `KAPYGIT_BLESS=<file>` writes `[index, out]` for differing cases (see golden_views.rs).
    let mut blessed: Vec<Value> = Vec::new();
    for (index, case) in golden["cases"].as_array().unwrap().iter().enumerate() {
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
            blessed.push(json!([index, actual]));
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
    if let Ok(file) = std::env::var("KAPYGIT_BLESS") {
        std::fs::write(file, serde_json::to_string(&blessed).unwrap()).unwrap();
        return;
    }
    assert!(failures.is_empty(), "{} dialog cases differ:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn a_heading_replaces_the_kind_label_and_text_rows_set_the_dialog_height() {
    screen::init_color(&["--no-color".to_string()]);
    kapygit_tui::render::icons::set_icon_set(kapygit_tui::render::icons::IconSet::Classic);
    set_language(Language::Vi);
    let background = vec![String::new(); 36];
    let mut model = DialogModel::new(DialogKind::Message, "PHÍM TẮT · LOGS");
    model.lines = (1..=19).map(|n| format!("key {n}")).collect();
    let short = render_dialog(&background, 120, 36, &model, None, &mut DialogCache::default());
    assert_eq!(short.visible_rows, 14, "the 1.x size stays the default");
    assert!(short.lines.iter().any(|line| line.contains("THÔNG BÁO")));

    model.heading = Some("TRỢ GIÚP".to_string());
    model.text_rows = 24;
    let tall = render_dialog(&background, 120, 36, &model, None, &mut DialogCache::default());
    assert_eq!(tall.visible_rows, 22, "36 rows leave room for 22 lines");
    assert!(tall.lines.iter().any(|line| line.contains("TRỢ GIÚP")));
    assert!(!tall.lines.iter().any(|line| line.contains("THÔNG BÁO")));
    assert!(tall.lines.iter().any(|line| line.contains("key 19")), "all 19 shortcuts show without scrolling");

    model.lines = (1..=40).map(|n| format!("key {n}")).collect();
    let taller = render_dialog(&vec![String::new(); 50], 120, 50, &model, None, &mut DialogCache::default());
    assert_eq!(taller.visible_rows, 24, "at most text_rows");

    let mut menu = DialogModel::new(DialogKind::Menu, "Menu");
    menu.items = (1..=17).map(|n| format!("item {n}")).collect();
    assert_eq!(render_dialog(&background, 120, 36, &menu, None, &mut DialogCache::default()).visible_rows, 10);
    menu.menu_rows = 16;
    assert_eq!(render_dialog(&background, 120, 36, &menu, None, &mut DialogCache::default()).visible_rows, 16);
}
