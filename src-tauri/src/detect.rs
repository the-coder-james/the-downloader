//! Media the built-in browser reports, and how a URL is classified.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::state::now_ms;

const MAX_DETECTED: usize = 300;
const MAX_URL_LEN: usize = 8192;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DetectedMedia {
    pub id: String,
    pub url: String,
    /// "hls" | "dash" | "mss" | "video" | "audio"
    pub kind: String,
    pub mime: Option<String>,
    pub page_url: String,
    pub page_title: String,
    pub frame_url: String,
    pub detected_at: u64,
}

/// What the injected script sends. Everything in it comes from an untrusted
/// page, so it is validated before use.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MediaReport {
    /// "stream" (seen on the network), "element" (a <video>/<audio> src) or "picked" (user clicked)
    pub kind: String,
    pub url: Option<String>,
    pub mime: Option<String>,
    pub frame_url: Option<String>,
    pub title: Option<String>,
    pub candidates: Option<Vec<String>>,
    pub is_blob: Option<bool>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
    /// The `blob:` URL of a whole-file Blob the clicked video plays (mime "blob").
    #[serde(default)]
    pub blob_url: Option<String>,
    /// The `blob:` URL of the MediaSource the clicked video plays (mime "mse").
    #[serde(default)]
    pub mse_url: Option<String>,
}

/// A `blob:http(s)://…` URL of a reasonable length with no odd characters.
pub fn clean_blob_url(raw: &str) -> Option<String> {
    let ok = raw.len() <= 512
        && (raw.starts_with("blob:https://") || raw.starts_with("blob:http://"))
        && raw.chars().all(|c| c.is_ascii_graphic() && !"\"'<>\\`".contains(c));
    ok.then(|| raw.to_string())
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PickedVideo {
    pub page_url: String,
    pub page_title: String,
    pub frame_url: String,
    /// The element's real URL when it is not a blob.
    pub direct_url: Option<String>,
    pub is_blob: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
    /// Streams seen on the page, most likely first.
    pub candidates: Vec<DetectedMedia>,
    /// Set when the video plays a whole file the page holds: it can be saved
    /// from the page itself (see blobsave.rs).
    pub blob_url: Option<String>,
    /// Set when the video plays from a MediaSource: it can be recorded from
    /// the player (see mserec.rs).
    pub mse_url: Option<String>,
    /// The tab it was picked in.
    pub tab: Option<String>,
}

/// Returns a clean http(s) URL, or None.
pub fn clean_url(raw: &str) -> Option<Url> {
    if raw.len() > MAX_URL_LEN {
        return None;
    }
    let u = Url::parse(raw.trim()).ok()?;
    matches!(u.scheme(), "http" | "https").then_some(u)
}

fn clip(s: Option<String>, max: usize) -> String {
    let s = s.unwrap_or_default();
    s.chars().take(max).collect()
}

/// Works out what kind of media a URL is, from its extension or MIME type.
/// Returns None for things that are not media, and for single segments of a
/// stream (.ts, .m4s ...), which are useless on their own.
pub fn classify(url: &Url, mime: Option<&str>) -> Option<&'static str> {
    let path = url.path().to_ascii_lowercase();
    let mime = mime.unwrap_or("").to_ascii_lowercase();
    let ext = path.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e);

    if mime.contains("mpegurl") || ext == Some("m3u8") {
        return Some("hls");
    }
    if mime.contains("dash+xml") || ext == Some("mpd") {
        return Some("dash");
    }
    if path.ends_with("/manifest") && (path.contains(".ism/") || path.contains(".isml/")) {
        return Some("mss");
    }
    // Stream segments: skip.
    if matches!(ext, Some("ts" | "m4s" | "m4f" | "m4v_seg" | "cmfv" | "cmfa" | "vtt" | "key")) {
        return None;
    }
    if matches!(ext, Some("mp4" | "webm" | "mov" | "m4v" | "mkv" | "flv" | "ogv" | "3gp"))
        || mime.starts_with("video/")
    {
        // Segment-style names that use the .mp4 extension.
        let file = path.rsplit('/').next().unwrap_or("");
        if file.starts_with("seg") || file.starts_with("init") || file.starts_with("chunk") {
            return None;
        }
        return Some("video");
    }
    if matches!(ext, Some("m4a" | "mp3" | "ogg" | "opus" | "wav" | "flac")) || mime.starts_with("audio/") {
        return Some("audio");
    }
    None
}

/// Rank used to order candidates: manifests first, then files.
pub fn rank(kind: &str) -> u8 {
    match kind {
        "hls" | "dash" | "mss" => 0,
        "video" => 1,
        _ => 2,
    }
}

/// Adds a report to the list. Returns the new entry if it was not seen before.
pub fn record(
    list: &mut Vec<DetectedMedia>,
    report: &MediaReport,
    page_url: &str,
    page_title: &str,
) -> Option<DetectedMedia> {
    let url = clean_url(report.url.as_deref()?)?;
    let kind = classify(&url, report.mime.as_deref())?;
    if !may_point_at(page_url, &url) {
        return None;
    }
    let url_s = url.to_string();
    if list.iter().any(|d| d.url == url_s) {
        return None;
    }
    let entry = DetectedMedia {
        id: uuid::Uuid::new_v4().to_string(),
        url: url_s,
        kind: kind.to_string(),
        mime: report.mime.clone().map(|m| m.chars().take(100).collect()),
        page_url: page_url.to_string(),
        page_title: if page_title.is_empty() { clip(report.title.clone(), 300) } else { page_title.to_string() },
        frame_url: report
            .frame_url
            .as_deref()
            .and_then(clean_url)
            .map(|u| u.to_string())
            .unwrap_or_else(|| page_url.to_string()),
        detected_at: now_ms(),
    };
    list.push(entry.clone());
    if list.len() > MAX_DETECTED {
        let excess = list.len() - MAX_DETECTED;
        list.drain(..excess);
    }
    Some(entry)
}

/// Whether a page may hand the app this address: an address on this computer
/// or the local network only comes from a page that is local itself, so a
/// site can't aim yt-dlp at a router or a local server.
pub fn may_point_at(page_url: &str, target: &Url) -> bool {
    !crate::proxy::names_local_host(target) || Url::parse(page_url).is_ok_and(|p| crate::proxy::names_local_host(&p))
}

/// Limits "picked" reports: a page can send them itself, without any click.
#[derive(Default)]
pub struct PickLimiter {
    last: std::collections::HashMap<String, std::time::Instant>,
}

/// Limits all page reports per tab: a burst of `REPORT_BURST`, then
/// `REPORT_RATE` per second. A page that sends found-media reports in a loop
/// (each new address reaches the UI as an event) is held to that.
#[derive(Default)]
pub struct ReportLimiter {
    buckets: std::collections::HashMap<String, (f64, std::time::Instant)>,
}

pub const REPORT_BURST: f64 = 200.0;
pub const REPORT_RATE: f64 = 20.0;

impl ReportLimiter {
    pub fn allow(&mut self, tab: &str, now: std::time::Instant) -> bool {
        if self.buckets.len() > 64 {
            // Tabs come and go: forget the ones that are full again.
            self.buckets.retain(|_, (tokens, at)| *tokens + now.duration_since(*at).as_secs_f64() * REPORT_RATE < REPORT_BURST);
        }
        let (tokens, at) = self.buckets.entry(tab.to_string()).or_insert((REPORT_BURST, now));
        *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * REPORT_RATE).min(REPORT_BURST);
        *at = now;
        if *tokens < 1.0 {
            return false;
        }
        *tokens -= 1.0;
        true
    }
}

/// One pick per tab in this time.
pub const PICK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

impl PickLimiter {
    /// Whether a pick from `tab` at `now` is let through (and remembered).
    pub fn allow(&mut self, tab: &str, now: std::time::Instant) -> bool {
        self.last.retain(|_, at| now.duration_since(*at) < PICK_INTERVAL);
        if self.last.contains_key(tab) {
            return false;
        }
        self.last.insert(tab.to_string(), now);
        true
    }
}

/// Builds the "user clicked this video" payload from a report and the list of
/// streams already seen on the same page.
pub fn picked(
    list: &[DetectedMedia],
    report: &MediaReport,
    page_url: &str,
    page_title: &str,
) -> PickedVideo {
    let allowed = |u: Url| may_point_at(page_url, &u).then_some(u);
    let frame_url = report
        .frame_url
        .as_deref()
        .and_then(clean_url)
        .and_then(allowed)
        .map(|u| u.to_string())
        .unwrap_or_else(|| page_url.to_string());
    let hinted: Vec<String> = report
        .candidates
        .clone()
        .unwrap_or_default()
        .into_iter()
        .take(50)
        .filter_map(|c| clean_url(&c).and_then(allowed).map(|u| u.to_string()))
        .collect();

    // Streams the clicked frame saw, plus everything else seen on this page.
    let mut candidates: Vec<DetectedMedia> = list
        .iter()
        .filter(|d| hinted.contains(&d.url) || d.page_url == page_url || d.frame_url == frame_url)
        .cloned()
        .collect();
    candidates.sort_by_key(|d| {
        (
            rank(&d.kind),
            if hinted.contains(&d.url) { 0 } else { 1 },
            std::cmp::Reverse(d.detected_at),
        )
    });
    candidates.truncate(20);

    let direct_url = report
        .url
        .as_deref()
        .and_then(clean_url)
        .and_then(allowed)
        .map(|u| u.to_string());
    PickedVideo {
        page_url: page_url.to_string(),
        page_title: if page_title.is_empty() { clip(report.title.clone(), 300) } else { page_title.to_string() },
        frame_url,
        direct_url,
        is_blob: report.is_blob.unwrap_or(false),
        width: report.width,
        height: report.height,
        duration: report.duration.filter(|d| d.is_finite()),
        candidates,
        blob_url: report
            .blob_url
            .as_deref()
            .filter(|_| report.mime.as_deref() == Some("blob"))
            .and_then(clean_blob_url),
        mse_url: report
            .mse_url
            .as_deref()
            .filter(|_| report.mime.as_deref() == Some("mse"))
            .and_then(clean_blob_url),
        tab: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_targets_only_from_local_pages() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(!may_point_at("https://site.test/watch", &u("http://192.168.1.1/x.m3u8")));
        assert!(!may_point_at("https://site.test/watch", &u("http://localhost:9000/admin")));
        assert!(may_point_at("https://site.test/watch", &u("https://cdn.test/x.m3u8")));
        assert!(may_point_at("http://192.168.1.20:8096/web", &u("http://192.168.1.20:8096/video.m3u8")), "a local media server's own page");
        let mut list = Vec::new();
        let report = |url: &str| MediaReport {
            kind: "stream".into(), url: Some(url.into()), mime: None, frame_url: None, title: None, candidates: None,
            is_blob: None, width: None, height: None, duration: None, blob_url: None, mse_url: None,
        };
        assert!(record(&mut list, &report("http://127.0.0.1:8080/live.m3u8"), "https://site.test/", "").is_none());
        assert!(record(&mut list, &report("https://cdn.test/live.m3u8"), "https://site.test/", "").is_some());
        let picked = picked(&list, &MediaReport { kind: "picked".into(), url: Some("http://10.0.0.1/v.mp4".into()), frame_url: Some("http://10.0.0.1/".into()), ..report("http://10.0.0.1/v.mp4") }, "https://site.test/", "");
        assert_eq!(picked.direct_url, None);
        assert_eq!(picked.frame_url, "https://site.test/");
    }

    #[test]
    fn limits_reports_per_tab() {
        let mut l = ReportLimiter::default();
        let t0 = std::time::Instant::now();
        let burst = (0..1000).filter(|_| l.allow("tab-1", t0)).count();
        assert_eq!(burst as f64, REPORT_BURST, "a burst, then nothing");
        assert!(l.allow("tab-2", t0), "other tabs have their own");
        let later = t0 + std::time::Duration::from_secs(1);
        let refilled = (0..1000).filter(|_| l.allow("tab-1", later)).count();
        assert_eq!(refilled as f64, REPORT_RATE, "then the rate per second");
    }

    #[test]
    fn limits_picks_per_tab() {
        let mut l = PickLimiter::default();
        let t0 = std::time::Instant::now();
        assert!(l.allow("tab-1", t0));
        assert!(!l.allow("tab-1", t0 + std::time::Duration::from_millis(500)), "a repeat within 2 s is dropped");
        assert!(l.allow("tab-2", t0 + std::time::Duration::from_millis(500)), "other tabs are not affected");
        assert!(l.allow("tab-1", t0 + PICK_INTERVAL), "allowed again after 2 s");
        // A page sending picks in a loop gets one through every 2 s.
        let mut l = PickLimiter::default();
        let let_through = (0..100).filter(|i| l.allow("tab-9", t0 + std::time::Duration::from_millis(100 * i))).count();
        assert_eq!(let_through, 5);
    }

    fn k(u: &str) -> Option<&'static str> {
        classify(&Url::parse(u).unwrap(), None)
    }

    #[test]
    fn classifies_manifests_and_files() {
        assert_eq!(k("https://cdn.example.com/v/master.m3u8?token=1"), Some("hls"));
        assert_eq!(k("https://cdn.example.com/v/stream.mpd"), Some("dash"));
        assert_eq!(k("https://cdn.example.com/v/a.ism/Manifest"), Some("mss"));
        assert_eq!(k("https://cdn.example.com/v/movie.mp4"), Some("video"));
        assert_eq!(k("https://cdn.example.com/v/song.m4a"), Some("audio"));
    }

    #[test]
    fn skips_segments_and_other_files() {
        assert_eq!(k("https://cdn.example.com/v/seg-12.ts"), None);
        assert_eq!(k("https://cdn.example.com/v/chunk-1.m4s"), None);
        assert_eq!(k("https://cdn.example.com/v/init.mp4"), None);
        assert_eq!(k("https://cdn.example.com/app.js"), None);
        assert_eq!(k("https://cdn.example.com/v/thumb.jpg"), None);
    }

    #[test]
    fn uses_mime_type() {
        let u = Url::parse("https://cdn.example.com/playlist?id=3").unwrap();
        assert_eq!(classify(&u, Some("application/vnd.apple.mpegurl")), Some("hls"));
        assert_eq!(classify(&u, Some("application/dash+xml")), Some("dash"));
        assert_eq!(classify(&u, Some("text/html")), None);
    }

    #[test]
    fn rejects_non_http() {
        assert!(clean_url("blob:https://x.com/abc").is_none());
        assert!(clean_url("file:///etc/passwd").is_none());
        assert!(clean_url("https://x.com/a.m3u8").is_some());
    }

    #[test]
    fn records_once() {
        let mut list = Vec::new();
        let r = MediaReport {
            kind: "stream".into(),
            url: Some("https://x.com/a.m3u8".into()),
            mime: None,
            frame_url: None,
            title: Some("T".into()),
            candidates: None,
            is_blob: None,
            width: None,
            height: None,
            duration: None,
            blob_url: None,
            mse_url: None,
        };
        assert!(record(&mut list, &r, "https://x.com/", "").is_some());
        assert!(record(&mut list, &r, "https://x.com/", "").is_none());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, "hls");
    }

    #[test]
    fn blob_urls_are_checked() {
        assert!(clean_blob_url("blob:https://v.test/4f1c-9a").is_some());
        assert!(clean_blob_url("blob:null/4f1c").is_none());
        assert!(clean_blob_url("https://v.test/x.mp4").is_none());
        assert!(clean_blob_url("blob:https://v.test/a\"+alert(1)+\"").is_none());
        assert!(clean_blob_url("blob:https://v.test/a b").is_none());
        assert!(clean_blob_url(&format!("blob:https://v.test/{}", "a".repeat(600))).is_none());
    }
}
