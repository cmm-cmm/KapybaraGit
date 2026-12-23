//! Page chrome and rows match the TypeScript output (tests/golden/views.json) in both languages.

use kapygit_core::git::{Branch, RepoStatus};
use kapygit_core::i18n::{Language, set_language};
use kapygit_core::jobs::{Job, JobStatus, WorkerState, WorkerStatus};
use kapygit_core::journal::LogEntry;
use kapygit_tui::render::screen::{self, color};
use kapygit_tui::views::common::*;
use serde_json::Value;

fn s(value: &Value) -> String {
    value.as_str().expect("string").to_string()
}
fn n(value: &Value) -> usize {
    value.as_u64().expect("number") as usize
}
fn items(value: &Value) -> Vec<Button> {
    value.as_array().unwrap().iter().map(|item| button(item["key"].as_str().unwrap(), item["label"].as_str().unwrap())).collect()
}
fn buttons_value(items: &[Button]) -> Value {
    items.iter().map(|(key, label)| serde_json::json!({"key": key, "label": label})).collect::<Vec<_>>().into()
}
fn last_segment(root: &str) -> String {
    root.rsplit('/').next().unwrap_or(root).to_string()
}
fn worker(value: &Value) -> WorkerStatus {
    WorkerStatus {
        number: n(&value["number"]),
        thread_id: value["threadId"].to_string(),
        status: match value["status"].as_str().unwrap() {
            "busy" => WorkerState::Busy,
            "failed" => WorkerState::Failed,
            _ => WorkerState::Idle,
        },
        heartbeat: value["heartbeat"].as_i64().unwrap(),
        job: value["job"].as_str().map(str::to_string),
        completed: value["completed"].as_u64().unwrap(),
        retiring: value["retiring"].as_bool().unwrap_or(false),
    }
}
fn job(value: &Value) -> Job {
    Job {
        id: s(&value["id"]),
        kind: Box::leak(s(&value["kind"]).into_boxed_str()),
        roots: value["roots"].as_array().unwrap().iter().map(s).collect(),
        status: match value["status"].as_str().unwrap() {
            "success" => JobStatus::Success,
            "failed" => JobStatus::Failed,
            "running" => JobStatus::Running,
            _ => JobStatus::Queued,
        },
        created_at: value["createdAt"].as_i64().unwrap(),
        started_at: value["startedAt"].as_i64(),
        ended_at: value["endedAt"].as_i64(),
        worker: value["worker"].as_u64().map(|n| n as usize),
        message: s(&value["message"]),
        commands: None,
        git_ms: None,
        failed_commands: None,
        priority: 0,
    }
}

#[test]
fn views_match_the_typescript_output_in_both_languages() {
    screen::init_color(&["--no-color".to_string()]);
    screen::use_utc_times(true);
    // The recorded output is the 1.x look.
    kapygit_tui::render::icons::set_icon_set(kapygit_tui::render::icons::IconSet::Classic);
    set_app_version("1.0.9");
    let cases: Vec<Value> = serde_json::from_str(include_str!("golden/views.json")).expect("golden json");
    let mut failures = Vec::new();
    // `KAPYGIT_BLESS=<file>` writes the Rust output of differing cases there as `[index, out]`
    // pairs, for recording an intended change (see docs/differences.md).
    let mut blessed: Vec<Value> = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let (name, args, expected) = (case["fn"].as_str().unwrap(), case["args"].as_array().unwrap(), &case["out"]);
        set_language(Language::parse(args[0].as_str().unwrap()).unwrap());
        let actual: Value = match name {
            "buttons" => buttons(&items(&args[1]), None, args[2].as_u64().map(|n| n as usize)).into(),
            "flowButtons" => flow_buttons(&items(&args[1]), n(&args[2]), None).into(),
            "footerActions" => buttons_value(&footer_actions(args[1].as_bool().unwrap(), args[2].as_bool().unwrap(), args[3].as_u64().map(|n| n as usize))),
            "selectionIndicator" => selection_indicator(args[1].as_bool().unwrap()).into(),
            "repositoryRows" => {
                let snapshot: Option<RepoStatus> = serde_json::from_value(args[5].clone()).unwrap();
                let connection = ConnectionLabel { text: s(&args[7]["text"]), color: color::green };
                repository_rows(
                    &s(&args[1]),
                    args[2].as_bool().unwrap(),
                    args[3].as_bool().unwrap(),
                    args[4].as_bool().unwrap(),
                    snapshot.as_ref(),
                    args[6].as_bool().unwrap(),
                    &connection,
                    n(&args[8]),
                    args[9].as_bool().unwrap(),
                    args[10].as_bool().unwrap(),
                )
                .into()
            }
            "branchLabel" => {
                let branch: Branch = serde_json::from_value(args[2].clone()).unwrap();
                branch_label(&s(&args[1]), &branch, n(&args[3]) as u32, args[4].as_bool().unwrap(), plain_tint, false).into()
            }
            "branchRow" => {
                let branch: Branch = serde_json::from_value(args[1].clone()).unwrap();
                branch_row(&branch, args[2].as_bool().unwrap(), args[3].as_bool().unwrap(), args[4].as_bool().unwrap(), n(&args[5]), &[], n(&args[7]) as u32)
                    .into()
            }
            "header" => {
                let state = &args[3];
                let header_state = HeaderState {
                    page: Some(Page::Graph),
                    repos: n(&state["repos"]),
                    clean: n(&state["clean"]),
                    online: n(&state["online"]),
                    checked: n(&state["checked"]),
                    target: s(&state["target"]),
                    workers: n(&state["workers"]),
                    active: n(&state["active"]),
                    queued: n(&state["queued"]),
                    crumbs: state["crumbs"].as_array().unwrap().iter().map(s).collect(),
                    agent_minutes: None,
                    update: None,
                };
                header(n(&args[1]), args[2].as_bool().unwrap(), &header_state, None).into()
            }
            "activity" => {
                let entries: Vec<LogEntry> = serde_json::from_value(args[1].clone()).unwrap();
                activity(&entries, n(&args[2]), n(&args[3]), &last_segment, &s(&args[4])).into()
            }
            "workerView" => {
                let workers: Vec<WorkerStatus> = args[1].as_array().unwrap().iter().map(worker).collect();
                let jobs: Vec<Job> = args[2].as_array().unwrap().iter().map(job).collect();
                worker_view(&workers, &jobs, n(&args[3]), n(&args[4]), n(&args[5]), &last_segment, None, n(&args[6]), 0).into()
            }
            other => panic!("unknown golden function {other}"),
        };
        if &actual != expected {
            blessed.push(serde_json::json!([index, actual.clone()]));
            failures.push(format!("{name}({}):\n  rust: {actual}\n  ts:   {expected}", serde_json::to_string(args).unwrap()));
        }
    }
    set_language(Language::Vi);
    if let Ok(file) = std::env::var("KAPYGIT_BLESS") {
        std::fs::write(file, serde_json::to_string(&blessed).unwrap()).unwrap();
        return;
    }
    assert!(failures.is_empty(), "{} of {} cases differ:\n{}", failures.len(), cases.len(), failures.join("\n"));
}
