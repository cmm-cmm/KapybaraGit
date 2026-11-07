//! Remote reachability: one `ls-remote` per remote with a short time limit.

use super::runner::{GitOptions, git, run};
use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCheck {
    pub name: String,
    pub online: bool,
    pub latency_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub checked_at: String,
    pub remotes: Vec<RemoteCheck>,
}

pub fn check_connection(cwd: &Path) -> Result<Connection> {
    let mut remotes = Vec::new();
    for name in git(cwd, &["remote"])?.lines().filter(|line| !line.is_empty()) {
        let start = Instant::now();
        let result = run(cwd, &["ls-remote", "--symref", "--", name, "HEAD"], &GitOptions { timeout: Duration::from_secs(15), ..GitOptions::default() });
        let latency_ms = start.elapsed().as_millis() as u64;
        remotes.push(match result {
            Ok(_) => RemoteCheck { name: name.to_string(), online: true, latency_ms, error: None },
            Err(error) => RemoteCheck { name: name.to_string(), online: false, latency_ms, error: Some(error.to_string()) },
        });
    }
    Ok(Connection { checked_at: crate::time::now_iso(), remotes })
}
