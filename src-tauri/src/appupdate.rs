//! Tells the user when a newer version of the app is published on the
//! project's GitHub Releases page. It only checks and links to that page:
//! nothing is downloaded or installed (ADR-0018).
//!
//! It reads where `github.com/<repo>/releases/latest` redirects to (the newest
//! published, non-pre-release version) rather than GitHub's API, whose limit
//! of 60 requests an hour per address is soon used up on shared networks.

use crate::state::{now_ms, AppState, Recover};
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Where releases are published.
const REPO: &str = "the-coder-james/the-downloader";
const LATEST: &str = "https://github.com/the-coder-james/the-downloader/releases/latest";
/// How often a running app checks (and once shortly after start-up).
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);

pub const UNREACHABLE: &str = "Could not reach GitHub to check for a new version.";
pub const UNREADABLE: &str = "GitHub's answer could not be read.";
pub const REFUSED: &str = "GitHub didn't answer the check. Try again later.";
pub const NONE_KNOWN: &str = "No new version is known.";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewVersion {
    pub version: String,
    /// The release page on GitHub, built by the app (not taken from the answer).
    pub url: String,
}

/// What the last check found. Kept for the running app only.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub latest: Option<NewVersion>,
    pub checked_at: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub current: String,
    pub latest: Option<NewVersion>,
    pub checked_at: Option<u64>,
    pub error: Option<String>,
}

/// "v1.2.3" or "1.2.3" → (1, 2, 3). Anything else (pre-releases such as
/// "1.3.0-beta.1", four parts, letters) → None, so it is never offered.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.strip_prefix('v').unwrap_or(s);
    let parts = s
        .split('.')
        .map(|p| (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse().ok()).flatten())
        .collect::<Option<Vec<u64>>>()?;
    match parts[..] {
        [major, minor, patch] => Some((major, minor, patch)),
        _ => None,
    }
}

/// The release that `github.com/<repo>/releases/latest` redirected to, if it
/// is a stable version newer than `current`. With no release published, GitHub
/// redirects to the release list instead: nothing newer.
pub fn newer_than(current: &str, location: &str) -> Option<NewVersion> {
    let to = url::Url::parse(LATEST).ok()?.join(location).ok()?;
    if to.scheme() != "https" || to.host_str() != Some("github.com") || to.query().is_some() {
        return None;
    }
    let tag = to.path().strip_prefix(&format!("/{REPO}/releases/tag/"))?;
    let (latest, now) = (parse_version(tag)?, parse_version(current)?);
    if latest <= now {
        return None;
    }
    // The tag passed parse_version, so it is only digits, dots and a leading v.
    Some(NewVersion {
        version: format!("{}.{}.{}", latest.0, latest.1, latest.2),
        url: format!("https://github.com/{REPO}/releases/tag/{tag}"),
    })
}

async fn fetch_latest(current: &str) -> Result<Option<NewVersion>, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client.head(LATEST).send().await.map_err(|_| UNREACHABLE.to_string())?;
    let status = res.status();
    if status.is_redirection() {
        let location = res
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| UNREADABLE.to_string())?;
        return Ok(newer_than(current, location));
    }
    // The repository is gone or private: nothing to offer.
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    log::warn!("app update check: GitHub answered {status}");
    Err(REFUSED.into())
}

pub fn status(app: &AppHandle) -> Status {
    let known = app.state::<AppState>().app_update.locked().clone();
    Status {
        current: app.package_info().version.to_string(),
        latest: known.latest,
        checked_at: known.checked_at,
        error: known.error,
    }
}

/// Asks GitHub now and keeps the answer. A failed check keeps what an earlier
/// one found.
pub async fn check(app: &AppHandle) -> Status {
    let current = app.package_info().version.to_string();
    let result = fetch_latest(&current).await;
    {
        let state = app.state::<AppState>();
        let mut known = state.app_update.locked();
        known.checked_at = Some(now_ms());
        match result {
            Ok(latest) => {
                known.latest = latest;
                known.error = None;
            }
            Err(e) => known.error = Some(e),
        }
    }
    status(app)
}

/// The release page of the newer version, if one is known.
pub fn release_page(app: &AppHandle) -> Result<String, String> {
    let known = app.state::<AppState>().app_update.locked().clone();
    known.latest.map(|v| v.url).ok_or_else(|| NONE_KNOWN.to_string())
}

/// Shortly after start-up, then once a day while the app runs, if the user
/// leaves "Tell me when a new version is out" on. The UI hears every result
/// (Settings shows when it last checked) and announces each version once.
pub fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            if app.state::<AppState>().settings().check_app_updates {
                let before = app.state::<AppState>().app_update.locked().latest.clone();
                let now = check(&app).await;
                if let Some(v) = now.latest.as_ref().filter(|_| now.latest != before) {
                    log::info!("a newer version of the app is out: {}", v.version);
                }
                let _ = app.emit_to("main", "app-update", &now);
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plain_versions_only() {
        assert_eq!(parse_version("0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_version("v1.12.3"), Some((1, 12, 3)));
        for bad in ["", "v", "1.2", "1.2.3.4", "1.2.3-beta.1", "1.2.x", "v1..3", "1.2.3 ", "+1.2.3", "1.2.9999999999"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }

    const TAG: &str = "https://github.com/the-coder-james/the-downloader/releases/tag/";

    #[test]
    fn offers_only_a_newer_stable_release() {
        let found = newer_than("0.1.0", &format!("{TAG}v0.2.0")).unwrap();
        assert_eq!(found.version, "0.2.0");
        assert_eq!(found.url, format!("{TAG}v0.2.0"));
        assert_eq!(newer_than("0.1.0", "/the-coder-james/the-downloader/releases/tag/0.1.1").unwrap().version, "0.1.1");
        assert_eq!(newer_than("0.9.9", &format!("{TAG}v0.10.0")).unwrap().version, "0.10.0");

        assert_eq!(newer_than("0.2.0", &format!("{TAG}v0.2.0")), None, "same version");
        assert_eq!(newer_than("0.3.0", &format!("{TAG}v0.2.0")), None, "older");
        assert_eq!(newer_than("0.1.0", &format!("{TAG}v0.2.0-rc.1")), None, "pre-release tag");
        assert_eq!(newer_than("0.1.0", &format!("{TAG}nightly")), None, "not a version");
    }

    #[test]
    fn follows_only_this_repositorys_release_pages() {
        // No release yet: GitHub sends the release list.
        assert_eq!(newer_than("0.1.0", "https://github.com/the-coder-james/the-downloader/releases"), None);
        for odd in [
            "https://evil.example/the-coder-james/the-downloader/releases/tag/v9.0.0",
            "http://github.com/the-coder-james/the-downloader/releases/tag/v9.0.0",
            "https://github.com/someone-else/the-downloader/releases/tag/v9.0.0",
            "https://github.com/the-coder-james/the-downloader/releases/tag/v9.0.0/x",
            "https://github.com/the-coder-james/the-downloader/releases/tag/v9.0.0?x=1",
            "https://github.com/the-coder-james/the-downloader/releases/tag/v9.0.0%2F..",
            "//evil.example/the-coder-james/the-downloader/releases/tag/v9.0.0",
            "",
        ] {
            assert_eq!(newer_than("0.1.0", odd), None, "{odd}");
        }
    }

    /// Uses the network: `cargo test -- --ignored real_github_check`.
    #[tokio::test]
    #[ignore]
    async fn real_github_check() {
        // With no release published GitHub redirects to the release list: nothing newer.
        let found = fetch_latest("0.0.1").await.expect("GitHub answered");
        println!("latest release: {found:?}");
        assert_eq!(fetch_latest("999.0.0").await, Ok(None));
    }
}
