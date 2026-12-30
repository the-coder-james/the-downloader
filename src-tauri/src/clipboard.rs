//! The opt-in clipboard watcher (Settings → Downloads → "Copied links").
//!
//! When the main window gets focus and the setting is on, the copied text is
//! read once. If it is a single link to a video site or to a media file, the
//! UI offers to download it. Nothing is read in the background, and nothing
//! is read while the setting is off. The UI never gets clipboard access
//! itself.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_clipboard_manager::ClipboardExt;

use crate::detect::{classify, clean_url};
use crate::state::AppState;
use crate::state::Recover;

/// The last text looked at, so the same copy is offered only once.
static LAST_SEEN: Mutex<String> = Mutex::new(String::new());

#[derive(Serialize, Clone)]
pub struct ClipboardLink {
    pub url: String,
}

/// Video sites yt-dlp supports, and the path parts that mark a video address
/// (found anywhere in the path, as in `/someone/status/1`; an empty list
/// means every page on the site). Matches the host and its
/// subdomains. A curated list on purpose: offering every copied link would
/// be noise.
const SITES: &[(&str, &[&str])] = &[
    ("youtube.com", &["/watch", "/shorts/", "/live/", "/playlist", "/embed/"]),
    ("youtu.be", &[]),
    ("vimeo.com", &[]),
    ("dailymotion.com", &["/video/", "/playlist/"]),
    ("dai.ly", &[]),
    ("twitch.tv", &["/videos/", "/clip/"]),
    ("clips.twitch.tv", &[]),
    ("tiktok.com", &["/video/", "/t/"]),
    ("vm.tiktok.com", &[]),
    ("instagram.com", &["/reel/", "/reels/", "/p/", "/tv/"]),
    ("x.com", &["/status/"]),
    ("twitter.com", &["/status/"]),
    ("facebook.com", &["/watch", "/videos/", "/reel/"]),
    ("fb.watch", &[]),
    ("reddit.com", &["/comments/"]),
    ("v.redd.it", &[]),
    ("bsky.app", &["/post/"]),
    ("streamable.com", &[]),
    ("soundcloud.com", &[]),
    ("bandcamp.com", &["/track/", "/album/"]),
    ("mixcloud.com", &[]),
    ("bilibili.com", &["/video/"]),
    ("b23.tv", &[]),
    ("nicovideo.jp", &["/watch/"]),
    ("rumble.com", &[]),
    ("odysee.com", &[]),
    ("kick.com", &["/videos/", "/clips/"]),
    ("loom.com", &["/share/"]),
    ("ted.com", &["/talks/"]),
    ("archive.org", &["/details/"]),
    ("vk.com", &["/video", "/clip"]),
    ("vkvideo.ru", &[]),
    ("ok.ru", &["/video/"]),
    ("pinterest.com", &["/pin/"]),
    ("threads.net", &["/post/"]),
    ("9gag.com", &["/gag/"]),
];

/// The link in `text`, if it is one worth offering: a single http(s) address
/// on a known video site, or of a media file or stream.
pub fn video_link(text: &str) -> Option<Url> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let url = clean_url(text)?;
    if classify(&url, None).is_some() {
        return Some(url);
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path();
    let known = SITES.iter().any(|(site, paths)| {
        let on_site = host == *site || host.ends_with(&format!(".{site}"));
        on_site && (paths.is_empty() || paths.iter().any(|p| path.contains(p)))
    });
    // A site's home page is not a video.
    (known && path.len() > 1).then_some(url)
}

/// Reads the clipboard once and tells the UI about a new video link.
pub fn check(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.settings().watch_clipboard {
        return;
    }
    let Ok(text) = app.clipboard().read_text() else { return };
    if text.len() > 4096 {
        return;
    }
    {
        let mut last = LAST_SEEN.locked();
        if *last == text {
            return;
        }
        *last = text.clone();
    }
    let Some(url) = video_link(&text) else { return };
    let url = url.to_string();
    // Already in the Downloads list: nothing to offer.
    if state.jobs.locked().values().any(|j| j.info.url == url) {
        return;
    }
    let _ = app.emit_to("main", "clipboard-link", ClipboardLink { url });
}

/// Forget the last copy, so turning the setting on offers what is copied now.
pub fn reset() {
    LAST_SEEN.locked().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(s: &str) -> bool {
        video_link(s).is_some()
    }

    #[test]
    fn offers_video_pages_and_media_files() {
        assert!(offered("https://www.youtube.com/watch?v=abc123"));
        assert!(offered("https://youtu.be/abc123"));
        assert!(offered("  https://vimeo.com/123456  "));
        assert!(offered("https://x.com/someone/status/1234"));
        assert!(offered("https://m.youtube.com/shorts/xyz"));
        assert!(offered("https://www.reddit.com/r/videos/comments/abc/title/"));
        assert!(offered("https://cdn.example.net/v/master.m3u8?sig=1"));
        assert!(offered("https://cdn.example.net/files/movie.mp4"));
    }

    #[test]
    fn ignores_everything_else() {
        assert!(!offered("https://www.youtube.com/"));
        assert!(!offered("https://www.youtube.com/@channel/about"));
        assert!(!offered("https://x.com/someone"));
        assert!(!offered("https://example.com/article"));
        assert!(!offered("https://notyoutube.com/watch?v=1"));
        assert!(!offered("https://cdn.example.net/seg-12.ts"));
        assert!(!offered("look at https://youtu.be/abc123"));
        assert!(!offered("javascript:alert(1)"));
        assert!(!offered("file:///Users/me/movie.mp4"));
        assert!(!offered(""));
        assert!(!offered("some copied text"));
    }
}
