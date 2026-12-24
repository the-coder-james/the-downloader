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
/// alive until yt-dlp has exited. From the built-in browser, only the
/// cookies of the sites of `urls` (the address and its referer) are passed.
pub async fn args(app: &AppHandle, s: &Settings, urls: &[Option<&str>]) -> (Vec<String>, Option<CookieFile>) {
    let sites = sites_of(urls);
    match s.cookie_source.as_str() {
        "none" => (vec![], None),
        "builtin" => match export_builtin(app, &sites).await {
            Some(f) => (vec!["--cookies".into(), f.0.to_string_lossy().into_owned()], Some(f)),
            None => (vec![], None),
        },
        browser => (vec!["--cookies-from-browser".into(), browser.to_string()], None),
    }
}

/// Writes the built-in browser's cookies in Netscape format. Needs a browser
/// tab to be open (all tabs share one profile).
async fn export_builtin(app: &AppHandle, sites: &[String]) -> Option<CookieFile> {
    let webview = crate::browser::any_webview(app)?;
    // Reading cookies on the main thread deadlocks on Windows: use a worker.
    let mut cookies = tauri::async_runtime::spawn_blocking(move || webview.cookies()).await.ok()?.ok()?;
    cookies.retain(|c| c.domain().is_some_and(|d| for_sites(d, sites)));
    if cookies.is_empty() {
        return None;
    }
    let dir = dir(app)?;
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
    // From here on the guard removes the file, also when writing fails.
    let guard = CookieFile(path);
    file.write_all(text.as_bytes()).ok()?;
    Some(guard)
}

/// A host's site: its registrable domain ("video.example.co.uk" →
/// "example.co.uk"), or the host itself (an IP address, "localhost").
fn site(host: &str) -> String {
    let host = host.trim_start_matches('.').trim_end_matches('.').to_ascii_lowercase();
    psl::domain_str(&host).map(str::to_string).unwrap_or(host)
}

fn sites_of(urls: &[Option<&str>]) -> Vec<String> {
    let mut sites: Vec<String> = urls
        .iter()
        .flatten()
        .filter_map(|u| url::Url::parse(u).ok()?.host_str().map(site))
        .collect();
    sites.dedup();
    sites
}

/// Whether a cookie set for `domain` belongs to one of `sites`.
fn for_sites(domain: &str, sites: &[String]) -> bool {
    sites.contains(&site(domain))
}

fn dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_cache_dir().ok().map(|d| d.join("cookies"))
}

/// Removes cookie files a crash or a quit during a download left behind
/// (at start-up and on quit). Only the app's own `<uuid>.txt` files.
pub fn sweep(app: &AppHandle) {
    if let Some(d) = dir(app) {
        sweep_dir(&d);
    }
}

fn sweep_dir(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let ours = name.strip_suffix(".txt").is_some_and(|stem| uuid::Uuid::parse_str(stem).is_ok());
        if ours && std::fs::remove_file(e.path()).is_ok() {
            log::info!("removed a leftover cookie file");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeps_only_its_own_files() {
        let d = std::env::temp_dir().join(format!("tdl-cookies-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        let ours = d.join(format!("{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&ours, "# Netscape HTTP Cookie File").unwrap();
        std::fs::write(d.join("notes.txt"), "keep").unwrap();
        std::fs::write(d.join(format!("{}.json", uuid::Uuid::new_v4())), "keep").unwrap();
        sweep_dir(&d);
        assert!(!ours.exists());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn passes_only_the_sites_cookies() {
        let sites = sites_of(&[Some("https://video.example.co.uk/watch?v=1"), Some("https://www.news.test/article"), None]);
        assert_eq!(sites, vec!["example.co.uk", "news.test"]);
        assert!(for_sites(".example.co.uk", &sites));
        assert!(for_sites("login.example.co.uk", &sites));
        assert!(for_sites("news.test", &sites));
        assert!(!for_sites("other.co.uk", &sites), "a different site under the same suffix");
        assert!(!for_sites(".bank.test", &sites));
        assert!(!for_sites("co.uk", &sites));
        let local = sites_of(&[Some("http://192.168.1.20:8096/video.m3u8")]);
        assert!(for_sites("192.168.1.20", &local) && !for_sites("192.168.1.21", &local));
        assert!(sites_of(&[Some("not a url"), None]).is_empty());
    }

    #[test]
    fn the_guard_removes_its_file() {
        let p = std::env::temp_dir().join(format!("{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&p, "x").unwrap();
        drop(CookieFile(p.clone()));
        assert!(!p.exists());
    }
}
