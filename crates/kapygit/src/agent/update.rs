//! `update_plan` and `update_apply`: a newer version of Kapybara Git itself.

use super::{Failure, Outcome, Params, Session};
use kapygit_core::journal::Level;
use kapygit_core::t;
use kapygit_core::time::now_millis;
use kapygit_core::update::{self, Install, LastCheck, Plan, Source};
use serde_json::json;

const RUNNING: &str = env!("CARGO_PKG_VERSION");

impl Session {
    fn newest(&self) -> Result<(Plan, Source), Failure> {
        let source = Source::for_process().ok_or_else(|| Failure::new("refused", "no update source in the test driver"))?;
        let latest = update::latest(&source)?;
        update::save_check(&self.file, LastCheck { at_millis: now_millis(), latest });
        Ok((update::plan(Install::of_this_process()?, latest, &source), source))
    }

    pub(super) fn update_plan(&self) -> Outcome {
        let (plan, _) = self.newest()?;
        let newer = plan.latest.is_newer_than(RUNNING);
        Ok(json!({
            "running": RUNNING,
            "latest": plan.latest.to_string(),
            "updateAvailable": newer,
            "installedWith": plan.install.method.id(),
            "executable": plan.install.executable,
            "automatic": newer && plan.automatic,
            "command": newer.then_some(plan.command),
            "note": Some(plan.note).filter(|note| newer && !note.is_empty()),
            "releaseNotes": update::release_url(plan.latest),
        }))
    }

    pub(super) fn update_apply(&mut self, params: &Params) -> Outcome {
        let approved = params.required("version")?;
        let (plan, source) = self.newest()?;
        let latest = plan.latest;
        if approved.trim_start_matches('v') != latest.to_string() {
            return Err(Failure::new("refused", t!("Bản mới nhất là {0}, không phải {1}. Gọi lại update_plan và hỏi người dùng.", latest, approved)));
        }
        if !latest.is_newer_than(RUNNING) {
            return Ok(json!({"running": RUNNING, "installed": RUNNING, "note": t!("Đang dùng bản mới nhất.")}));
        }
        update::apply(&plan, &source, &|_| {})?;
        self.log(&t!("Đã cập nhật Kapybara Git {0} → {1}", RUNNING, latest), "app.update", None, Level::Success);
        Ok(json!({
            "running": RUNNING,
            "installed": latest.to_string(),
            "note": "Restart this MCP server and any open kapygit TUI to use the new version.",
        }))
    }
}
