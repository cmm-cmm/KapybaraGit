//! Remote reachability: `ls-remote` with a short time limit, once per host while it answers.

use super::runner::{GitOptions, run};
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

/// How long a host that answered stays "online" for other remotes on the same host.
const HOST_REUSE: Duration = Duration::from_secs(120);

/// Hosts that answered recently: host → (when, latency in ms).
static HOSTS: std::sync::Mutex<Option<std::collections::HashMap<String, (Instant, u64)>>> = std::sync::Mutex::new(None);

/// The network host of a remote URL (`https://host/…`, `ssh://user@host:22/…`, `user@host:path`),
/// lowercased; `None` for local paths and `file://` URLs, which are always checked one by one.
pub fn remote_host(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some((scheme, rest)) = url.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        let authority = rest.split('/').next()?;
        let host = authority.rsplit('@').next()?;
        return (!host.is_empty()).then(|| host.to_ascii_lowercase());
    }
    // scp-like `user@host:path`: a colon before any slash, and not a Windows drive (`C:\`).
    let colon = url.find(':')?;
    if url[..colon].contains('/') || colon <= 1 {
        return None;
    }
    let host = url[..colon].rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Reachability of every remote. A remote whose host answered another check in the last
/// [`HOST_REUSE`] counts as online without a new `ls-remote`. With 40 repositories on one host, a
/// start makes one network round trip instead of 40. Failures are never reused: each failing
/// remote is checked itself.
pub fn check_connection(cwd: &Path) -> Result<Connection> {
    let mut remotes = Vec::new();
    for (name, url) in super::status::remote_urls(cwd)? {
        let name = name.as_str();
        let host = remote_host(&url);
        let reused = host.as_ref().and_then(|host| {
            let guard = HOSTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.as_ref()?.get(host).filter(|(at, _)| at.elapsed() < HOST_REUSE).map(|(_, latency)| *latency)
        });
        if let Some(latency_ms) = reused {
            remotes.push(RemoteCheck { name: name.to_string(), online: true, latency_ms, error: None });
            continue;
        }
        let start = Instant::now();
        let result = run(cwd, &["ls-remote", "--symref", "--", name, "HEAD"], &GitOptions { timeout: Duration::from_secs(15), ..GitOptions::default() });
        let latency_ms = start.elapsed().as_millis() as u64;
        remotes.push(match result {
            Ok(_) => {
                if let Some(host) = host {
                    let mut guard = HOSTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    guard.get_or_insert_with(Default::default).insert(host, (Instant::now(), latency_ms));
                }
                RemoteCheck { name: name.to_string(), online: true, latency_ms, error: None }
            }
            // Asked to stop: nothing was learned about the remote.
            Err(error @ crate::Error::Cancelled) => return Err(error),
            Err(error) => RemoteCheck { name: name.to_string(), online: false, latency_ms, error: Some(error.to_string()) },
        });
    }
    Ok(Connection { checked_at: crate::time::now_iso(), remotes })
}

#[cfg(test)]
mod tests {
    use super::remote_host;

    #[test]
    fn hosts_of_remote_urls() {
        assert_eq!(remote_host("https://github.com/cmm-cmm/KapybaraGit.git").as_deref(), Some("github.com"));
        assert_eq!(remote_host("https://token@GitHub.com/a/b").as_deref(), Some("github.com"));
        assert_eq!(remote_host("ssh://git@gitlab.example.com:2222/a/b.git").as_deref(), Some("gitlab.example.com:2222"));
        assert_eq!(remote_host("git@github.com:cmm-cmm/KapybaraGit.git").as_deref(), Some("github.com"));
        assert_eq!(remote_host("/srv/git/repo.git"), None);
        assert_eq!(remote_host("../remote.git"), None);
        assert_eq!(remote_host("file:///srv/git/repo.git"), None);
        assert_eq!(remote_host("C:\\repos\\x.git"), None);
    }
}
