//! Cookies for yt-dlp: either exported from the built-in browser (so a video
//! behind a login you made there still downloads), or read by yt-dlp straight
//! from an installed browser with --cookies-from-browser.

use std::io::Write;
use std::path::PathBuf;

use tauri::{AppHandle, Manager};

use crate::settings::Settings;

/// A cookies.txt file that is deleted when dropped.
pub struct CookieFile(PathBuf);

impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// yt-dlp arguments for the chosen cookie source. Keep the returned guard
/// alive until yt-dlp has exited.
pub async fn args(app: &AppHandle, s: &Settings) -> (Vec<String>, Option<CookieFile>) {
    match s.cookie_source.as_str() {
        "none" => (vec![], None),
        "builtin" => match export_builtin(app).await {
            Some(f) => (vec!["--cookies".into(), f.0.to_string_lossy().into_owned()], Some(f)),
            None => (vec![], None),
        },
        browser => (vec!["--cookies-from-browser".into(), browser.to_string()], None),
    }
}

/// Writes the built-in browser's cookies in Netscape format. Needs a browser
/// tab to be open (all tabs share one profile).
async fn export_builtin(app: &AppHandle) -> Option<CookieFile> {
    let webview = crate::browser::any_webview(app)?;
    // Reading cookies on the main thread deadlocks on Windows: use a worker.
    let cookies = tauri::async_runtime::spawn_blocking(move || webview.cookies()).await.ok()?.ok()?;
    if cookies.is_empty() {
        return None;
    }
    let dir = app.path().app_cache_dir().ok()?.join("cookies");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{}.txt", uuid::Uuid::new_v4()));

    let mut text = String::from("# Netscape HTTP Cookie File\n");
    for c in &cookies {
        let Some(domain) = c.domain() else { continue };
        let include_sub = domain.starts_with('.');
        let expires = c.expires_datetime().map(|t| t.unix_timestamp().max(0)).unwrap_or(0);
        let prefix = if c.http_only().unwrap_or(false) { "#HttpOnly_" } else { "" };
        text.push_str(&format!(
            "{prefix}{domain}\t{}\t{}\t{}\t{expires}\t{}\t{}\n",
            if include_sub { "TRUE" } else { "FALSE" },
            c.path().unwrap_or("/"),
            if c.secure().unwrap_or(false) { "TRUE" } else { "FALSE" },
            c.name(),
            c.value(),
        ));
    }

    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path).ok()?;
    file.write_all(text.as_bytes()).ok()?;
    Some(CookieFile(path))
}
