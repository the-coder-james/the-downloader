//! The built-in browser: a separate window that loads remote pages through
//! the filtering proxy, with the media detector injected into every frame.

use serde::Serialize;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindowBuilder};

use crate::detect::{self, PickedVideo};
use crate::state::AppState;

pub const LABEL: &str = "browser";

/// Fixed id for the browser's own cookie/storage profile on macOS.
#[cfg(target_os = "macos")]
const PROFILE_ID: [u8; 16] = *b"tdl-browser-v1\0\0";

const DETECTOR_JS: &str = include_str!("detector.js");

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserState {
    pub url: String,
    pub title: String,
    pub loading: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BlockedNavigation {
    pub url: String,
    /// "malware", "scheme", "popup" or "download"
    pub reason: String,
}

/// Turns what the user typed into a URL: a full address, a bare domain, or
/// otherwise a web search.
pub fn normalize_input(input: &str) -> Result<Url, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("Type an address or a search".into());
    }
    if let Ok(u) = Url::parse(s) {
        if matches!(u.scheme(), "http" | "https") {
            return Ok(u);
        }
    }
    let looks_like_host = !s.contains(char::is_whitespace)
        && (s.contains('.') || s.starts_with("localhost"))
        && !s.starts_with('.');
    if looks_like_host {
        if let Ok(u) = Url::parse(&format!("https://{s}")) {
            return Ok(u);
        }
    }
    Url::parse_with_params("https://duckduckgo.com/", &[("q", s)]).map_err(|e| e.to_string())
}

/// Hosts that would give a remote page the app's own origin.
fn is_app_origin(url: &Url) -> bool {
    matches!(url.host_str(), Some("tauri.localhost" | "ipc.localhost" | "asset.localhost"))
}

fn navigation_allowed(app: &AppHandle, url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => {}
        "about" | "blob" | "data" => return true,
        _ => {
            let _ = app.emit_to(
                "main",
                "navigation-blocked",
                BlockedNavigation { url: url.to_string(), reason: "scheme".into() },
            );
            return false;
        }
    }
    if is_app_origin(url) {
        return false;
    }
    let state = app.state::<AppState>();
    if state.blocker.is_malicious(url.as_str()) {
        let _ = app.emit_to(
            "main",
            "navigation-blocked",
            BlockedNavigation { url: url.to_string(), reason: "malware".into() },
        );
        return false;
    }
    true
}

fn emit_state(app: &AppHandle, loading: bool) {
    let page = app.state::<AppState>().page.read().unwrap().clone();
    let _ = app.emit_to("main", "browser-state", BrowserState { url: page.url, title: page.title, loading });
}

fn script(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    DETECTOR_JS.replace("__TDL_TOKEN__", &state.script_token)
}

pub fn open(app: &AppHandle, url: Url) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.navigate(url).map_err(|e| e.to_string())?;
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }

    let state = app.state::<AppState>();
    let proxy = Url::parse(&format!("http://127.0.0.1:{}", state.proxy_port)).map_err(|e| e.to_string())?;
    let profile_dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("browser-profile");

    let nav_app = app.clone();
    let popup_app = app.clone();
    let download_app = app.clone();
    let load_app = app.clone();
    let title_app = app.clone();

    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
        .title("Browser — The Downloader")
        .inner_size(1280.0, 840.0)
        .min_inner_size(640.0, 480.0)
        // A separate profile keeps site cookies away from the app UI. On
        // Windows it is required, because the proxy is a WebView2 launch
        // argument and different arguments need different data folders.
        .data_directory(profile_dir)
        .proxy_url(proxy)
        .initialization_script_for_all_frames(script(app))
        .on_navigation(move |url| navigation_allowed(&nav_app, url))
        .on_new_window(move |url, _features| {
            let state = popup_app.state::<AppState>();
            let block_popups = state.settings().block_popups;
            if block_popups || state.blocker.is_malicious(url.as_str()) {
                let _ = popup_app.emit_to(
                    "main",
                    "navigation-blocked",
                    BlockedNavigation { url: url.to_string(), reason: "popup".into() },
                );
            } else if let Some(w) = popup_app.get_webview_window(LABEL) {
                // Single-tab browser: open the link in the same window.
                tauri::async_runtime::spawn(async move {
                    let _ = w.navigate(url);
                });
            }
            NewWindowResponse::Deny
        })
        .on_download(move |_webview, event| {
            if let DownloadEvent::Requested { url, .. } = event {
                let state = download_app.state::<AppState>();
                let page = state.page.read().unwrap().clone();
                if detect::classify(&url, None).is_some() {
                    // A media file: hand it to the downloader instead.
                    let picked = PickedVideo {
                        page_url: page.url,
                        page_title: page.title,
                        frame_url: String::new(),
                        direct_url: Some(url.to_string()),
                        is_blob: false,
                        width: None,
                        height: None,
                        duration: None,
                        candidates: vec![],
                    };
                    let _ = download_app.emit_to("main", "media-picked", picked);
                    if let Some(main) = download_app.get_webview_window("main") {
                        let _ = main.set_focus();
                    }
                } else {
                    // Anything else (installers, archives...) is refused.
                    let _ = download_app.emit_to(
                        "main",
                        "navigation-blocked",
                        BlockedNavigation { url: url.to_string(), reason: "download".into() },
                    );
                }
                return false;
            }
            true
        })
        .on_page_load(move |_window, payload| {
            let state = load_app.state::<AppState>();
            match payload.event() {
                PageLoadEvent::Started => {
                    let url = payload.url().to_string();
                    state.blocker.set_page(&url);
                    let mut page = state.page.write().unwrap();
                    if page.url != url {
                        page.title.clear();
                    }
                    page.url = url;
                    drop(page);
                    emit_state(&load_app, true);
                }
                PageLoadEvent::Finished => {
                    state.page.write().unwrap().url = payload.url().to_string();
                    emit_state(&load_app, false);
                }
            }
        })
        .on_document_title_changed(move |window, title| {
            let state = title_app.state::<AppState>();
            state.page.write().unwrap().title = title.chars().take(300).collect();
            let _ = window.set_title(&format!("{title} — The Downloader"));
            emit_state(&title_app, false);
        });

    #[cfg(target_os = "macos")]
    let builder = builder.profile_identifier(PROFILE_ID);

    let window = builder.build().map_err(|e| e.to_string())?;
    let closed_app = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let state = closed_app.state::<AppState>();
            *state.page.write().unwrap() = Default::default();
            let _ = closed_app.emit_to("main", "browser-closed", ());
        }
    });
    Ok(())
}

pub fn window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    app.get_webview_window(LABEL).ok_or_else(|| "The browser is not open".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_what_the_user_types() {
        assert_eq!(normalize_input("https://a.com/x").unwrap().as_str(), "https://a.com/x");
        assert_eq!(normalize_input("vimeo.com").unwrap().as_str(), "https://vimeo.com/");
        assert_eq!(normalize_input("localhost:3000").unwrap().as_str(), "https://localhost:3000/");
        assert!(normalize_input("cat videos").unwrap().as_str().starts_with("https://duckduckgo.com/?q=cat+videos"));
        assert!(normalize_input("file:///etc/passwd").unwrap().as_str().starts_with("https://duckduckgo.com/"));
        assert!(normalize_input("  ").is_err());
    }

    #[test]
    fn spots_app_origins() {
        assert!(is_app_origin(&Url::parse("http://tauri.localhost/index.html").unwrap()));
        assert!(!is_app_origin(&Url::parse("https://example.com/").unwrap()));
    }
}
