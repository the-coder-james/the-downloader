//! User settings, stored as JSON in the app config directory.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub const QUALITIES: &[&str] = &["best", "2160", "1440", "1080", "720", "480", "360", "audio"];
pub const CONTAINERS: &[&str] = &["mp4", "mkv", "webm"];
pub const AUDIO_FORMATS: &[&str] = &["best", "mp3", "m4a", "opus"];
pub const COOKIE_SOURCES: &[&str] = &[
    "none", "builtin", "chrome", "firefox", "safari", "edge", "brave", "chromium", "opera", "vivaldi",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub download_dir: String,
    /// Empty means "find it automatically".
    pub ytdlp_path: String,
    pub ffmpeg_path: String,
    pub default_quality: String,
    pub container: String,
    pub audio_format: String,
    /// Where yt-dlp gets cookies from: "none", "builtin" (the app's own browser),
    /// or a browser name passed to --cookies-from-browser.
    pub cookie_source: String,
    pub block_ads: bool,
    pub block_malware: bool,
    pub block_popups: bool,
    /// Sites (hostnames) where ad blocking is switched off. Malware blocking still applies.
    pub ad_allowlist: Vec<String>,
    /// Sites whose pages may open pop-ups (as new tabs) while pop-ups are blocked.
    pub popup_allowlist: Vec<String>,
    pub max_concurrent: u32,
    pub home_page: String,
    pub show_overlay: bool,
    /// Check the app's own yt-dlp weekly and update it when a new release is out.
    pub auto_update_tools: bool,
    /// Check GitHub once a day for a newer version of the app and say so
    /// (it never downloads or installs it).
    pub check_app_updates: bool,
    /// "embedded" (tabs inside the main window) or "window" (a separate window).
    pub browser_mode: String,
    /// Record pages visited in the built-in browser (for suggestions and History).
    pub remember_history: bool,
    /// When the app gets focus, offer to download a video link that was copied.
    pub watch_clipboard: bool,
    /// Subtitles go inside the video file (true) or next to it as .srt files.
    pub embed_subtitles: bool,
    /// Optional filter lists switched on (ids from blocker::LISTS).
    pub extra_lists: Vec<String>,
    /// "off" or a DNS-over-HTTPS provider for the built-in browser (doh.rs).
    pub dns_over_https: String,
    /// Check page addresses with Google Safe Browsing (needs the user's API
    /// key, kept in the system's credential store, not here).
    pub safe_browsing: bool,
    /// Run uBlock-style scriptlets from the ad lists (scriptlets.rs).
    pub scriptlets: bool,
    /// yt-dlp --limit-rate, e.g. "2M" (bytes/s); empty for no limit.
    pub rate_limit: String,
    /// yt-dlp --proxy for downloads (http, https, socks5); empty for none.
    pub download_proxy: String,
    /// File name pattern: "title-id", "title", "uploader-title" or "date-title".
    pub file_names: String,
    /// Interface language: "system" (follow the OS), "en" or "ja".
    pub language: String,
}

pub const LANGUAGES: &[&str] = &["system", "en", "ja"];

/// Site names as typed ("www.Example.com ", "https://news.test/x") → "example.com", "news.test"; sorted, once each.
fn clean_hosts(list: &[String]) -> Vec<String> {
    let mut hosts: Vec<String> = list
        .iter()
        .map(|h| {
            let h = h.trim();
            let h = url::Url::parse(h).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| h.to_string());
            h.trim_start_matches("www.").to_ascii_lowercase()
        })
        .filter(|h| !h.is_empty() && !h.contains(char::is_whitespace))
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

/// Whether a page at `opener` may open a pop-up: pop-ups are allowed, or its
/// site is on the pop-up allow-list (that site and its subdomains).
pub fn popup_allowed(s: &Settings, opener: &str) -> bool {
    if !s.block_popups {
        return true;
    }
    let host = url::Url::parse(opener).ok().and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase())).unwrap_or_default();
    !host.is_empty() && s.popup_allowlist.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// What a save changes that needs more than storing the new settings.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    /// Tabs and the browser window must close.
    pub browser_mode: bool,
    /// The clipboard watcher was switched on.
    pub clipboard_on: bool,
    /// Scriptlets were switched on or off.
    pub scriptlets: bool,
}

impl Changes {
    pub fn between(old: &Settings, new: &Settings) -> Changes {
        Changes {
            browser_mode: old.browser_mode != new.browser_mode,
            clipboard_on: new.watch_clipboard && !old.watch_clipboard,
            scriptlets: old.scriptlets != new.scriptlets,
        }
    }
}

pub const FILE_NAMES: &[&str] = &["title-id", "title", "uploader-title", "date-title"];

/// "500K", "2M", "1.5M", "1G" (bytes per second).
pub fn valid_rate(r: &str) -> bool {
    let r = r.trim();
    let digits = r.trim_end_matches(['K', 'M', 'G', 'k', 'm', 'g']);
    !digits.is_empty() && digits.len() + 1 >= r.len() && digits.parse::<f64>().is_ok_and(|v| v > 0.0 && v < 1e6)
}

/// A proxy address yt-dlp accepts: http, https, socks4, socks5 or socks5h, with a host.
pub fn valid_proxy(p: &str) -> bool {
    url::Url::parse(p.trim())
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "socks4" | "socks5" | "socks5h") && u.host_str().is_some())
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            download_dir: String::new(),
            ytdlp_path: String::new(),
            ffmpeg_path: String::new(),
            default_quality: "best".into(),
            container: "mp4".into(),
            audio_format: "mp3".into(),
            cookie_source: "builtin".into(),
            block_ads: true,
            block_malware: true,
            block_popups: true,
            ad_allowlist: Vec::new(),
            popup_allowlist: Vec::new(),
            max_concurrent: 3,
            home_page: "https://duckduckgo.com/".into(),
            show_overlay: true,
            auto_update_tools: true,
            check_app_updates: true,
            // Child webviews are least tested on Linux: start with a window there.
            browser_mode: if cfg!(target_os = "linux") { "window".into() } else { "embedded".into() },
            remember_history: true,
            watch_clipboard: false,
            embed_subtitles: true,
            extra_lists: Vec::new(),
            dns_over_https: "off".into(),
            safe_browsing: false,
            scriptlets: false,
            rate_limit: String::new(),
            download_proxy: String::new(),
            file_names: "title-id".into(),
            language: "system".into(),
        }
    }
}

impl Settings {
    /// Replaces unknown values with defaults so the rest of the app can trust them.
    pub fn sanitize(&mut self) {
        let d = Settings::default();
        if !QUALITIES.contains(&self.default_quality.as_str()) {
            self.default_quality = d.default_quality;
        }
        if !CONTAINERS.contains(&self.container.as_str()) {
            self.container = d.container;
        }
        if !AUDIO_FORMATS.contains(&self.audio_format.as_str()) {
            self.audio_format = d.audio_format;
        }
        if !COOKIE_SOURCES.contains(&self.cookie_source.as_str()) {
            self.cookie_source = d.cookie_source;
        }
        if !matches!(self.browser_mode.as_str(), "embedded" | "window") {
            self.browser_mode = d.browser_mode;
        }
        self.max_concurrent = self.max_concurrent.clamp(1, 8);
        self.rate_limit = self.rate_limit.trim().to_string();
        if !self.rate_limit.is_empty() && !valid_rate(&self.rate_limit) {
            self.rate_limit.clear();
        }
        self.download_proxy = self.download_proxy.trim().to_string();
        if !self.download_proxy.is_empty() && !valid_proxy(&self.download_proxy) {
            self.download_proxy.clear();
        }
        if !FILE_NAMES.contains(&self.file_names.as_str()) {
            self.file_names = d.file_names.clone();
        }
        if !LANGUAGES.contains(&self.language.as_str()) {
            self.language = d.language.clone();
        }
        if self.dns_over_https != "off" && !crate::doh::provider_ids().contains(&self.dns_over_https.as_str()) {
            self.dns_over_https = "off".into();
        }
        let optional = crate::blocker::optional_ids();
        self.extra_lists.retain(|id| optional.contains(&id.as_str()));
        self.extra_lists.sort();
        self.extra_lists.dedup();
        self.ad_allowlist = clean_hosts(&self.ad_allowlist);
        self.popup_allowlist = clean_hosts(&self.popup_allowlist);
        if url::Url::parse(&self.home_page)
            .map(|u| !matches!(u.scheme(), "http" | "https"))
            .unwrap_or(true)
        {
            self.home_page = d.home_page;
        }
    }
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Settings {
    let mut s: Settings = file(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if s.download_dir.trim().is_empty() {
        s.download_dir = app
            .path()
            .download_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    s.sanitize();
    s
}

pub fn save(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let path = file(app).ok_or("no config directory")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    // It can hold a proxy password: readable by the user only.
    crate::files::write_private(&path, text.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_rates_and_proxies() {
        for ok in ["500K", "2M", "1.5M", "1G", "800000", "2m"] {
            assert!(valid_rate(ok), "{ok}");
        }
        for bad in ["", "M", "-2M", "2MB", "2M; rm -rf ~", "0", "abc"] {
            assert!(!valid_rate(bad), "{bad}");
        }
        for ok in ["http://proxy.local:3128", "socks5://127.0.0.1:9050", "socks5h://user:pw@host:1080"] {
            assert!(valid_proxy(ok), "{ok}");
        }
        for bad in ["", "proxy:3128", "file:///etc/passwd", "ftp://x", "http://"] {
            assert!(!valid_proxy(bad), "{bad}");
        }
    }

    #[test]
    fn pop_ups_only_from_allowed_sites() {
        let mut s = Settings { popup_allowlist: vec![" www.Bank.test ".into(), "https://tickets.test/buy".into(), "".into(), "two words".into()], ..Settings::default() };
        s.sanitize();
        assert_eq!(s.popup_allowlist, vec!["bank.test", "tickets.test"]);
        assert!(s.block_popups, "blocked by default");
        assert!(popup_allowed(&s, "https://www.bank.test/login"));
        assert!(popup_allowed(&s, "https://pay.tickets.test/"));
        assert!(!popup_allowed(&s, "https://ads.example/"));
        assert!(!popup_allowed(&s, "https://notbank.test/"), "not a lookalike");
        assert!(!popup_allowed(&s, "about:blank"));
        assert!(popup_allowed(&Settings { block_popups: false, ..Settings::default() }, "https://ads.example/"));
    }

    #[test]
    fn sees_every_change_in_one_save() {
        let old = Settings::default();
        // The other browser mode (the default differs by OS: "window" on Linux).
        let other_mode = if old.browser_mode == "window" { "embedded" } else { "window" };
        let new = Settings { browser_mode: other_mode.into(), scriptlets: !old.scriptlets, watch_clipboard: true, ..Settings::default() };
        assert_eq!(Changes::between(&old, &new), Changes { browser_mode: true, clipboard_on: true, scriptlets: true });
        assert_eq!(Changes::between(&new, &new), Changes::default());
        let off = Settings { watch_clipboard: false, ..new.clone() };
        assert!(!Changes::between(&new, &off).clipboard_on, "switching the watcher off needs no reset");
    }

    #[test]
    fn sanitize_drops_bad_values() {
        let mut s = Settings { rate_limit: "fast".into(), download_proxy: "nope".into(), file_names: "../x".into(), language: "xx".into(), ..Settings::default() };
        s.sanitize();
        assert!(s.rate_limit.is_empty() && s.download_proxy.is_empty());
        assert_eq!(s.file_names, "title-id");
        assert_eq!(s.language, "system");
    }
}
