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
    pub max_concurrent: u32,
    pub home_page: String,
    pub show_overlay: bool,
    /// Check the app's own yt-dlp weekly and update it when a new release is out.
    pub auto_update_tools: bool,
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
            max_concurrent: 3,
            home_page: "https://duckduckgo.com/".into(),
            show_overlay: true,
            auto_update_tools: true,
            // Child webviews are least tested on Linux: start with a window there.
            browser_mode: if cfg!(target_os = "linux") { "window".into() } else { "embedded".into() },
            remember_history: true,
            watch_clipboard: false,
            embed_subtitles: true,
            extra_lists: Vec::new(),
            dns_over_https: "off".into(),
            safe_browsing: false,
            scriptlets: false,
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
        if self.dns_over_https != "off" && !crate::doh::provider_ids().contains(&self.dns_over_https.as_str()) {
            self.dns_over_https = "off".into();
        }
        let optional = crate::blocker::optional_ids();
        self.extra_lists.retain(|id| optional.contains(&id.as_str()));
        self.extra_lists.sort();
        self.extra_lists.dedup();
        self.ad_allowlist = self
            .ad_allowlist
            .iter()
            .map(|h| h.trim().trim_start_matches("www.").to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        self.ad_allowlist.sort();
        self.ad_allowlist.dedup();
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
    std::fs::write(path, text).map_err(|e| e.to_string())
}
