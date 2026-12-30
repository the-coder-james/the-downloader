//! The built-in browser.
//!
//! Two modes (Settings → Browser):
//! * **embedded** (default on macOS and Windows): each tab is a child webview
//!   of the main window, placed over a slot in the Browser view. The UI
//!   reports the slot's position; native webviews always draw above the HTML,
//!   so the UI also hides the active tab whenever something must be on top
//!   (another view, the pick dialog).
//! * **window** (default on Linux): one tab in a separate window.
//!
//! Every tab loads through the filtering proxy, shares one browser profile
//! and gets the media detector in every frame.

use serde::{Deserialize, Serialize};
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewUrl, Wry};

use crate::detect::{self, PickedVideo};
use crate::state::AppState;
use crate::state::Recover;

/// Webview label in window mode, and the label of that window.
pub const WINDOW_TAB: &str = "browser";
pub const WINDOW_LABEL: &str = "browser-window";
pub const TAB_PREFIX: &str = "tab-";
pub const MAX_TABS: usize = 12;

/// Fixed id for the browser's own cookie/storage profile on macOS.
#[cfg(target_os = "macos")]
const PROFILE_ID: [u8; 16] = *b"tdl-browser-v1\0\0";

const DETECTOR_JS: &str = include_str!("detector.js");

pub fn is_browser_label(label: &str) -> bool {
    label == WINDOW_TAB || label.starts_with(TAB_PREFIX)
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: String,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub zoom: f64,
}

/// The slot the active tab is drawn in, in logical pixels of the main window.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Default)]
pub struct Browser {
    pub tabs: Vec<Tab>,
    pub active: Option<String>,
    next_id: u32,
    bounds: Option<Bounds>,
    /// Whether the UI currently has room for the active tab (embedded mode).
    visible: bool,
    /// The warning page each tab was sent to (show_danger): only that page
    /// keeps the blocked address in the address bar, not any `data:` page.
    warning_pages: std::collections::HashMap<String, String>,
}

impl Browser {
    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }
    fn tab_mut(&mut self, id: &str) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.as_deref().and_then(|id| self.tab(id))
    }

    /// Removes a tab. If it was the active one, the tab that takes its place
    /// becomes active (the next one, or the previous when it was last), like
    /// browsers do.
    fn remove_tab(&mut self, id: &str) {
        let index = self.tabs.iter().position(|t| t.id == id);
        self.tabs.retain(|t| t.id != id);
        self.warning_pages.remove(id);
        if self.active.as_deref() == Some(id) {
            let next = index.map(|i| i.min(self.tabs.len().saturating_sub(1)));
            self.active = next.and_then(|i| self.tabs.get(i)).map(|t| t.id.clone());
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshot {
    /// "embedded" or "window"
    pub mode: String,
    pub tabs: Vec<Tab>,
    pub active: Option<String>,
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

fn mode(app: &AppHandle) -> String {
    app.state::<AppState>().settings().browser_mode
}

pub fn snapshot(app: &AppHandle) -> BrowserSnapshot {
    let state = app.state::<AppState>();
    let b = state.browser.locked();
    BrowserSnapshot { mode: mode(app), tabs: b.tabs.clone(), active: b.active.clone() }
}

/// Tells the UI and the blocker what is open.
pub fn changed(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (active, all) = {
        let b = state.browser.locked();
        (
            b.active_tab().map(|t| t.url.clone()).unwrap_or_default(),
            b.tabs.iter().map(|t| t.url.clone()).collect::<Vec<_>>(),
        )
    };
    state.blocker.set_pages(&active, &all);
    let _ = app.emit_to("main", "browser-state", snapshot(app));
}

/// The page shown in a browser webview: (url, title).
pub fn page_of(app: &AppHandle, label: &str) -> (String, String) {
    let state = app.state::<AppState>();
    let b = state.browser.locked();
    b.tab(label).map(|t| (t.url.clone(), t.title.clone())).unwrap_or_default()
}

/// Any open browser webview (they all share one profile), for cookies.
pub fn any_webview(app: &AppHandle) -> Option<Webview> {
    let state = app.state::<AppState>();
    let ids: Vec<String> = state.browser.locked().tabs.iter().map(|t| t.id.clone()).collect();
    ids.iter().find_map(|id| app.get_webview(id))
}

fn notify_blocked(app: &AppHandle, url: &Url, reason: &str) {
    let _ = app.emit_to("main", "navigation-blocked", BlockedNavigation { url: url.to_string(), reason: reason.into() });
}

/// Escapes text for HTML.
fn html_escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// The warning shown in a tab instead of a site on a malware or phishing
/// list: a self-contained `data:` page (no network, no detector, no IPC).
/// Why a site was blocked, for the warning page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Danger {
    /// On the malware/phishing filter lists.
    Lists,
    /// Reported by Google Safe Browsing, with its threat type.
    Google(&'static str),
}

pub const DANGER_TITLE: &str = "Dangerous site blocked";
pub const DANGER_TITLE_JA: &str = "危険なサイトをブロックしました";

/// The warning page, in Japanese when `ja`.
pub fn danger_page(blocked: &Url, why: Danger, ja: bool) -> Url {
    let host = html_escape(blocked.host_str().unwrap_or(""));
    let (reason, note) = match why {
        Danger::Lists if ja => (
            format!("<b>{host}</b> は既知のマルウェアまたはフィッシングサイトのリストに載っているため、The Downloader は開きませんでした。このサイトからは何も読み込まれていません。"),
            "リスト: URLhaus、phishing filter、HaGeZi Threat Intelligence。誤りだと確信できる場合は、設定 → 保護 でマルウェアのブロックをオフにできます。".to_string(),
        ),
        Danger::Google(threat) if ja => (
            format!("Google セーフ ブラウジングは <b>{host}</b> を{}として報告しています。The Downloader は表示を止めました。", crate::safebrowsing::describe_ja(threat)),
            "Google による注意喚起です。Google のリストが誤っていることもあります。誤りだと確信できる場合は、設定 → 保護 でこのチェックをオフにできます。".to_string(),
        ),
        Danger::Lists => (
            format!("<b>{host}</b> is on a list of known malware or phishing sites, so The Downloader did not open it. Nothing was loaded from it."),
            "Lists: URLhaus, phishing filter and HaGeZi Threat Intelligence. If you are sure this is a mistake, you can turn off malware blocking in Settings → Protection.".to_string(),
        ),
        Danger::Google(threat) => (
            format!("Google Safe Browsing reports <b>{host}</b> as {}. The Downloader stopped showing it.", crate::safebrowsing::describe(threat)),
            "Advisory provided by Google. Google's lists can be wrong; if you are sure this is a mistake, you can turn the check off in Settings → Protection.".to_string(),
        ),
    };
    let address: String = html_escape(&blocked.as_str().chars().take(300).collect::<String>());
    let (lang, title, back) = if ja { ("ja", DANGER_TITLE_JA, "戻る") } else { ("en", DANGER_TITLE, "Go back") };
    let html = format!(
        r#"<!doctype html><html lang="{lang}"><head><meta charset="utf-8"><title>{title}</title>
<meta name="viewport" content="width=device-width,initial-scale=1"><style>
:root {{ color-scheme: light dark; }}
body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; font: 15px/1.5 -apple-system, "Segoe UI", system-ui, sans-serif; background: #fff5f5; color: #1f1f24; }}
@media (prefers-color-scheme: dark) {{ body {{ background: #1c1416; color: #f1e9ea; }} .muted {{ color: #c9b8bb; }} code {{ background: #2b1f22; }} }}
main {{ max-width: 560px; padding: 32px; }}
h1 {{ font-size: 24px; margin: 0 0 12px; color: #b91c1c; }}
@media (prefers-color-scheme: dark) {{ h1 {{ color: #f87171; }} }}
.muted {{ color: #5b4a4d; font-size: 13.5px; }}
code {{ display: block; padding: 8px 10px; border-radius: 6px; background: #fde8e8; word-break: break-all; font-size: 13px; margin: 12px 0; }}
button {{ font: inherit; padding: 8px 16px; border-radius: 7px; border: 0; background: #b91c1c; color: #fff; font-weight: 600; cursor: pointer; }}
</style></head><body><main>
<h1>{title}</h1>
<p>{reason}</p>
<code>{address}</code>
<p class="muted">{note}</p>
<p><button id="back" hidden>{back}</button></p>
<script>if (history.length > 1) {{ const b = document.getElementById("back"); b.hidden = false; b.onclick = () => history.back(); }}</script>
</main></body></html>"#
    );
    // Percent-encode everything but unreserved characters.
    let encoded: String = html
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    Url::parse(&format!("data:text/html;charset=utf-8,{encoded}")).expect("a valid data URL")
}

/// Shows the warning page in a tab, keeping the blocked address in the
/// address bar.
fn show_danger(app: &AppHandle, label: &str, blocked: &Url, why: Danger) {
    let page = danger_page(blocked, why, app.state::<AppState>().japanese());
    {
        let state = app.state::<AppState>();
        let mut b = state.browser.locked();
        b.warning_pages.insert(label.to_string(), page.to_string());
        if let Some(tab) = b.tab_mut(label) {
            tab.url = blocked.to_string();
            tab.title = if state.japanese() { DANGER_TITLE_JA } else { DANGER_TITLE }.into();
            tab.loading = false;
        }
    }
    changed(app);
    let app = app.clone();
    let label = label.to_string();
    // Not from inside the navigation callback: navigate a moment later.
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview(&label) {
            let _ = w.navigate(page);
        }
    });
}

fn navigation_allowed(app: &AppHandle, label: &str, url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => {}
        "about" | "blob" | "data" => return true,
        _ => {
            notify_blocked(app, url, "scheme");
            return false;
        }
    }
    if is_app_origin(url) {
        return false;
    }
    if app.state::<AppState>().blocker.is_malicious(url.as_str()) {
        notify_blocked(app, url, "malware");
        show_danger(app, label, url, Danger::Lists);
        return false;
    }
    if state_safe_browsing_on(app) {
        let checker = app.state::<AppState>().safe_browsing.clone();
        // Known unsafe (fresh verdict): don't load it at all.
        if let Some(threat) = checker.cached(url).and_then(|t| t.into_iter().next()) {
            notify_blocked(app, url, "malware");
            show_danger(app, label, url, Danger::Google(static_threat(&threat)));
            return false;
        }
        // Otherwise check alongside the load; replace the page if Google reports it.
        let (app, label, url) = (app.clone(), label.to_string(), url.clone());
        tauri::async_runtime::spawn(async move {
            match checker.check(&url).await {
                Ok(threats) if !threats.is_empty() => {
                    let still_there = page_of(&app, &label).0 == url.as_str() || page_of(&app, &label).0.is_empty();
                    if still_there {
                        notify_blocked(&app, &url, "malware");
                        show_danger(&app, &label, &url, Danger::Google(static_threat(&threats[0])));
                    }
                }
                Ok(_) => {}
                Err(e) => log::warn!("Safe Browsing check failed: {e}"),
            }
        });
    }
    true
}

fn state_safe_browsing_on(app: &AppHandle) -> bool {
    app.state::<AppState>().settings().safe_browsing
}

/// Threat names as static strings (for the warning page).
fn static_threat(t: &str) -> &'static str {
    match t {
        "SOCIAL_ENGINEERING" => "SOCIAL_ENGINEERING",
        "MALWARE" => "MALWARE",
        "UNWANTED_SOFTWARE" => "UNWANTED_SOFTWARE",
        _ => "POTENTIALLY_HARMFUL_APPLICATION",
    }
}

fn script(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    DETECTOR_JS
        .replace("__TDL_TOKEN__", &state.script_token)
        .replace("__TDL_LANG__", if state.japanese() { "ja" } else { "en" })
}

/// A browser webview with the proxy, profile, detector and policies.
fn webview_builder(app: &AppHandle, label: &str, url: Url) -> Result<WebviewBuilder<Wry>, String> {
    let state = app.state::<AppState>();
    let proxy = Url::parse(&format!("http://127.0.0.1:{}", state.proxy_port)).map_err(|e| e.to_string())?;
    let profile_dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("browser-profile");

    let nav_app = app.clone();
    let nav_label = label.to_string();
    let popup_app = app.clone();
    let download_app = app.clone();
    let load_app = app.clone();
    let title_app = app.clone();
    let popup_label = label.to_string();

    let first_scriptlets = crate::pagescript::initial(app, label, url.as_str());
    let builder = WebviewBuilder::new(label, WebviewUrl::External(url))
        // A separate profile keeps site cookies away from the app UI. On
        // Windows it is required, because the proxy is a WebView2 launch
        // argument and different arguments need different data folders.
        .data_directory(profile_dir)
        .proxy_url(proxy)
        .initialization_script_for_all_frames(script(app))
        .on_navigation(move |url| {
            let allowed = navigation_allowed(&nav_app, &nav_label, url);
            if allowed {
                // Before the page loads: full-address ad rules on or off for its site.
                crate::cblock::apply(&nav_app, &nav_label, url.as_str());
                crate::pagescript::apply(&nav_app, &nav_label, url.as_str());
            }
            allowed
        })
        .on_new_window(move |url, _features| {
            let state = popup_app.state::<AppState>();
            let opener_url = page_of(&popup_app, &popup_label).0;
            let allowed = crate::settings::popup_allowed(&state.settings(), &opener_url);
            if !allowed || state.blocker.is_malicious(url.as_str()) {
                notify_blocked(&popup_app, &url, "popup");
            } else {
                // Embedded: open in a new tab. Window mode: in the same tab.
                // Never on this (main) thread: creating a webview waits on it.
                let app = popup_app.clone();
                let opener = popup_label.clone();
                tauri::async_runtime::spawn(async move {
                    if mode(&app) == "embedded" {
                        let _ = new_tab(&app, Some(url)).await;
                    } else if let Some(w) = app.get_webview(&opener) {
                        let _ = w.navigate(url);
                    }
                });
            }
            NewWindowResponse::Deny
        })
        .on_download(move |webview, event| {
            if let DownloadEvent::Requested { url, .. } = event {
                let (page_url, page_title) = page_of(&download_app, webview.label());
                if detect::classify(&url, None).is_some() {
                    // A media file: hand it to the downloader instead.
                    let picked = PickedVideo {
                        page_url,
                        page_title,
                        frame_url: String::new(),
                        direct_url: Some(url.to_string()),
                        is_blob: false,
                        width: None,
                        height: None,
                        duration: None,
                        candidates: vec![],
                        blob_url: None,
                        mse_url: None,
                        tab: Some(webview.label().to_string()),
                    };
                    let _ = download_app.emit_to("main", "media-picked", picked);
                    focus_main(&download_app);
                } else {
                    // Anything else (installers, archives...) is refused.
                    notify_blocked(&download_app, &url, "download");
                }
                return false;
            }
            true
        })
        .on_page_load(move |webview, payload| {
            let state = load_app.state::<AppState>();
            let finished = {
                let mut b = state.browser.locked();
                // Our own warning page keeps the blocked address shown; any
                // other data: page shows its own address.
                let ours = b.warning_pages.get(webview.label()).is_some_and(|p| p == payload.url().as_str());
                if ours {
                    if let Some(tab) = b.tab_mut(webview.label()) {
                        tab.loading = matches!(payload.event(), PageLoadEvent::Started);
                    }
                    None
                } else { b.tab_mut(webview.label()).map(|tab| {
                    let url = payload.url().to_string();
                    if tab.url != url {
                        tab.title.clear();
                    }
                    tab.url = url;
                    tab.loading = matches!(payload.event(), PageLoadEvent::Started);
                    (tab.url.clone(), tab.title.clone())
                }) }
            };
            if let (Some((url, title)), PageLoadEvent::Finished) = (finished, payload.event()) {
                record_visit(&load_app, &url, &title);
            }
            changed(&load_app);
        })
        .on_document_title_changed(move |webview, title| {
            let title: String = title.chars().take(300).collect();
            let state = title_app.state::<AppState>();
            let url = state.browser.locked().tab_mut(webview.label()).map(|tab| {
                tab.title = title.clone();
                tab.url.clone()
            });
            if let Some(url) = url {
                state.places.set_title(&url, &title);
            }
            if webview.label() == WINDOW_TAB {
                if let Some(w) = title_app.get_window(WINDOW_LABEL) {
                    let _ = w.set_title(&format!("{title} — The Downloader"));
                }
            }
            changed(&title_app);
        });

    #[cfg(target_os = "macos")]
    let builder = builder.profile_identifier(PROFILE_ID);
    let builder = match first_scriptlets {
        Some(js) => builder.initialization_script(js),
        None => builder,
    };

    Ok(builder)
}

/// Adds a page to the history, when history is on.
fn record_visit(app: &AppHandle, url: &str, title: &str) {
    let state = app.state::<AppState>();
    if state.settings().remember_history && state.places.visit(url, title) {
        places_changed(app);
    }
}

/// Tells the UI that bookmarks or history changed (it re-reads what it shows).
pub fn places_changed(app: &AppHandle) {
    let _ = app.emit_to("main", "places-changed", ());
}

/// Whether `label` is the page being shown (the active tab, or the browser window's page).
pub fn is_active(app: &AppHandle, label: &str) -> bool {
    app.state::<AppState>().browser.locked().active.as_deref() == Some(label)
}

pub fn focus_main(app: &AppHandle) {
    if let Some(main) = app.get_window("main") {
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

pub(crate) fn home(app: &AppHandle) -> Url {
    normalize_input(&app.state::<AppState>().settings().home_page)
        .unwrap_or_else(|_| Url::parse("https://duckduckgo.com/").unwrap())
}

/// Shows the active tab in the slot (or hides it) and hides all others.
fn arrange(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (ids, active, bounds, visible) = {
        let b = state.browser.locked();
        (b.tabs.iter().map(|t| t.id.clone()).collect::<Vec<_>>(), b.active.clone(), b.bounds, b.visible)
    };
    for id in ids.iter().filter(|id| id.starts_with(TAB_PREFIX)) {
        let Some(w) = app.get_webview(id) else { continue };
        if Some(id) == active.as_ref() && visible {
            if let Some(r) = bounds {
                let _ = w.set_position(LogicalPosition::new(r.x, r.y));
                let _ = w.set_size(LogicalSize::new(r.width.max(1.0), r.height.max(1.0)));
            }
            let _ = w.show();
            if cfg!(debug_assertions) {
                if let (Ok(b), Some(main)) = (w.bounds(), app.get_window("main")) {
                    let f = main.scale_factor().unwrap_or(1.0);
                    let p = b.position.to_logical::<f64>(f);
                    let s = b.size.to_logical::<f64>(f);
                    log::info!("{id} shown at {:.0},{:.0} {:.0}x{:.0} (logical)", p.x, p.y, s.width, s.height);
                }
            }
        } else {
            let _ = w.hide();
        }
    }
}

/// Opens a new tab (embedded mode) and makes it active. Returns its id.
pub async fn new_tab(app: &AppHandle, url: Option<Url>) -> Result<String, String> {
    if mode(app) != "embedded" {
        open_window(app, url.unwrap_or_else(|| home(app)))?;
        return Ok(WINDOW_TAB.into());
    }
    let url = url.unwrap_or_else(|| home(app));
    let state = app.state::<AppState>();
    let (id, bounds) = {
        let mut b = state.browser.locked();
        if b.tabs.len() >= MAX_TABS {
            return Err(format!("You can have up to {MAX_TABS} tabs open. Close one first."));
        }
        b.next_id += 1;
        let id = format!("{TAB_PREFIX}{}", b.next_id);
        b.tabs.push(Tab { id: id.clone(), url: url.to_string(), title: String::new(), loading: true, zoom: 1.0 });
        b.active = Some(id.clone());
        (id, b.bounds)
    };
    let url_string = url.to_string();
    let first = first_address(app, &url);
    let builder = webview_builder(app, &id, first.clone())?;
    let window = app.get_window("main").ok_or("The main window is missing")?;
    let r = bounds.unwrap_or(Bounds { x: 0.0, y: 0.0, width: 1.0, height: 1.0 });
    // add_child waits for the main thread: keep it off the async workers.
    let created = tauri::async_runtime::spawn_blocking(move || {
        window
            .add_child(builder, LogicalPosition::new(r.x, r.y), LogicalSize::new(r.width.max(1.0), r.height.max(1.0)))
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Err(e) = created {
        let mut b = state.browser.locked();
        b.tabs.retain(|t| t.id != id);
        b.active = b.tabs.last().map(|t| t.id.clone());
        drop(b);
        changed(app);
        return Err(format!("Could not open a tab: {e}"));
    }
    // Closed (Ctrl/Cmd+W, or a mode change) while its page view was being
    // created: close the view too, or it would float over the window.
    if state.browser.locked().tab(&id).is_none() {
        if let Some(w) = app.get_webview(&id) {
            let _ = w.close();
        }
        arrange(app);
        return Err("The tab was closed".into());
    }
    crate::cblock::apply(app, &id, &url_string);
    crate::pagescript::apply(app, &id, &url_string);
    continue_to(app, &id, &first, url);
    arrange(app);
    changed(app);
    Ok(id)
}

/// The address a new page view starts at. On Windows and Linux, scripts can
/// only be added to a view that exists, so a first page with scriptlets is
/// opened after a blank start (macOS puts them in at creation instead).
fn first_address(app: &AppHandle, url: &Url) -> Url {
    let needs_scripts = !cfg!(target_os = "macos") && !app.state::<AppState>().blocker.scriptlet_js(url.as_str()).is_empty();
    if needs_scripts {
        Url::parse("about:blank").expect("a valid URL")
    } else {
        url.clone()
    }
}

/// After `first_address` started a view blank: its scripts are in, go on.
fn continue_to(app: &AppHandle, label: &str, first: &Url, url: Url) {
    if first != &url {
        if let Some(w) = app.get_webview(label) {
            let _ = w.navigate(url);
        }
    }
}

/// Window mode: the single browser window, created or reused.
fn open_window(app: &AppHandle, url: Url) -> Result<(), String> {
    if let Some(w) = app.get_webview(WINDOW_TAB) {
        w.navigate(url).map_err(|e| e.to_string())?;
        if let Some(win) = app.get_window(WINDOW_LABEL) {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
        return Ok(());
    }
    let state = app.state::<AppState>();
    {
        let mut b = state.browser.locked();
        b.tabs = vec![Tab { id: WINDOW_TAB.into(), url: url.to_string(), title: String::new(), loading: true, zoom: 1.0 }];
        b.active = Some(WINDOW_TAB.into());
    }
    let window = tauri::window::WindowBuilder::new(app, WINDOW_LABEL)
        .title("Browser — The Downloader")
        .inner_size(1280.0, 840.0)
        .min_inner_size(640.0, 480.0)
        .build()
        .map_err(|e| e.to_string())?;
    let size = window
        .inner_size()
        .ok()
        .zip(window.scale_factor().ok())
        .map(|(s, f)| s.to_logical::<f64>(f))
        .unwrap_or(LogicalSize::new(1280.0, 840.0));
    let url_string = url.to_string();
    let first = first_address(app, &url);
    window
        .add_child(webview_builder(app, WINDOW_TAB, first.clone())?.auto_resize(), LogicalPosition::new(0.0, 0.0), size)
        .map_err(|e| e.to_string())?;
    crate::cblock::apply(app, WINDOW_TAB, &url_string);
    crate::pagescript::apply(app, WINDOW_TAB, &url_string);
    continue_to(app, WINDOW_TAB, &first, url);
    let closed_app = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            crate::cblock::forget(WINDOW_TAB);
            crate::pagescript::forget(WINDOW_TAB);
            let state = closed_app.state::<AppState>();
            let mut b = state.browser.locked();
            b.tabs.clear();
            b.active = None;
            drop(b);
            changed(&closed_app);
        }
    });
    changed(app);
    Ok(())
}

/// Opens a page: in the active tab, or a new tab / the window if none.
pub async fn open(app: &AppHandle, url: Option<Url>) -> Result<String, String> {
    let url = url.unwrap_or_else(|| home(app));
    if mode(app) == "window" {
        open_window(app, url.clone())?;
        return Ok(url.to_string());
    }
    let active = app.state::<AppState>().browser.locked().active.clone();
    match active.and_then(|id| app.get_webview(&id)) {
        Some(w) => w.navigate(url.clone()).map_err(|e| e.to_string())?,
        None => {
            new_tab(app, Some(url.clone())).await?;
        }
    }
    Ok(url.to_string())
}

pub fn active_webview(app: &AppHandle) -> Result<Webview, String> {
    let active = app.state::<AppState>().browser.locked().active.clone();
    active.and_then(|id| app.get_webview(&id)).ok_or_else(|| "No page is open".to_string())
}

pub fn select_tab(app: &AppHandle, id: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut b = state.browser.locked();
        if b.tab(id).is_none() {
            return Err("No such tab".into());
        }
        b.active = Some(id.to_string());
    }
    arrange(app);
    changed(app);
    Ok(())
}

pub fn close_tab(app: &AppHandle, id: &str) -> Result<(), String> {
    if id == WINDOW_TAB {
        if let Some(w) = app.get_window(WINDOW_LABEL) {
            let _ = w.close();
        }
        return Ok(());
    }
    if let Some(w) = app.get_webview(id) {
        let _ = w.close();
    }
    crate::cblock::forget(id);
    crate::pagescript::forget(id);
    let state = app.state::<AppState>();
    state.browser.locked().remove_tab(id);
    arrange(app);
    changed(app);
    Ok(())
}

pub fn close_all(app: &AppHandle) {
    let ids: Vec<String> = app.state::<AppState>().browser.locked().tabs.iter().map(|t| t.id.clone()).collect();
    for id in ids {
        let _ = close_tab(app, &id);
    }
}

/// Where the UI's slot is, and whether the tab may be shown.
pub fn set_layout(app: &AppHandle, bounds: Option<Bounds>, visible: bool) {
    if cfg!(debug_assertions) {
        log::info!("layout: visible={visible} bounds={bounds:?}");
    }
    let state = app.state::<AppState>();
    {
        let mut b = state.browser.locked();
        if bounds.is_some() {
            b.bounds = bounds;
        }
        b.visible = visible;
    }
    arrange(app);
}

/// "in", "out" or "reset". Returns the new zoom factor.
pub fn zoom(app: &AppHandle, step: &str) -> Result<f64, String> {
    const LEVELS: [f64; 13] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
    let w = active_webview(app)?;
    let state = app.state::<AppState>();
    let mut b = state.browser.locked();
    let tab = b.tab_mut(w.label()).ok_or("No such tab")?;
    let current = tab.zoom;
    tab.zoom = match step {
        "in" => LEVELS.iter().copied().find(|l| *l > current + 0.001).unwrap_or(3.0),
        "out" => LEVELS.iter().rev().copied().find(|l| *l < current - 0.001).unwrap_or(0.5),
        _ => 1.0,
    };
    let z = tab.zoom;
    drop(b);
    w.set_zoom(z).map_err(|e| e.to_string())?;
    changed(app);
    Ok(z)
}

/// A same-origin URL change without a page load (history.pushState).
pub fn spa_navigated(app: &AppHandle, label: &str, url: &str, title: Option<&str>) {
    let Some(new) = detect::clean_url(url) else { return };
    let state = app.state::<AppState>();
    {
        let mut b = state.browser.locked();
        let Some(tab) = b.tab_mut(label) else { return };
        let same_origin = Url::parse(&tab.url).map(|old| old.origin() == new.origin()).unwrap_or(false);
        if !same_origin || tab.url == new.as_str() {
            return;
        }
        tab.url = new.to_string();
        if let Some(t) = title {
            tab.title = t.chars().take(300).collect();
        }
    }
    record_visit(app, new.as_str(), title.unwrap_or(""));
    changed(app);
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

    fn decode_data_url(u: &Url) -> String {
        let payload = u.as_str().split_once(',').unwrap().1;
        let bytes = payload.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap(), 16).unwrap());
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn danger_page_is_self_contained_and_escaped() {
        let blocked = Url::parse("http://evil.test/login?next=<script>alert(1)</script>&a=\"b\"").unwrap();
        let page = danger_page(&blocked, Danger::Lists, false);
        assert_eq!(page.scheme(), "data");
        let html = decode_data_url(&page);
        assert!(html.contains("<title>Dangerous site blocked</title>"));
        assert!(html.contains("<b>evil.test</b>"));
        // Only the page's own script, and nothing loaded from anywhere.
        assert_eq!(html.matches("<script").count(), 1);
        assert!(!html.contains("alert(1)</script>"));
        assert!(!html.contains(" src=") && !html.contains(" href="));
        let google = decode_data_url(&danger_page(&blocked, Danger::Google("SOCIAL_ENGINEERING"), false));
        assert!(google.contains("Advisory provided by Google") && google.contains("phishing"));
        let ja = decode_data_url(&danger_page(&blocked, Danger::Google("MALWARE"), true));
        assert!(ja.contains(r#"<html lang="ja">"#) && ja.contains("<title>危険なサイトをブロックしました</title>"));
        assert!(ja.contains("<b>evil.test</b>") && ja.contains("マルウェア") && ja.contains(">戻る<"));
        assert_eq!(ja.matches("<script").count(), 1);
        // Markup characters in what is shown are escaped.
        assert_eq!(html_escape("<a href=\"x\">'&"), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;");
    }

    #[test]
    fn closing_a_tab_activates_its_neighbour() {
        let tab = |id: &str| Tab { id: id.into(), url: String::new(), title: String::new(), loading: false, zoom: 1.0 };
        let mut b = Browser { tabs: vec![tab("a"), tab("b"), tab("c")], active: Some("b".into()), ..Browser::default() };
        b.warning_pages.insert("b".into(), "data:text/html,x".into());
        b.remove_tab("b");
        assert_eq!(b.active.as_deref(), Some("c"), "the next tab takes its place");
        assert!(b.warning_pages.is_empty(), "its warning page is forgotten");
        b.remove_tab("c");
        assert_eq!(b.active.as_deref(), Some("a"), "the last one closed: the previous");
        b.tabs.push(tab("d"));
        b.remove_tab("d");
        assert_eq!(b.active.as_deref(), Some("a"), "closing another tab keeps the active one");
        b.remove_tab("a");
        assert_eq!((b.tabs.len(), b.active.as_deref()), (0, None));
        b.remove_tab("nothing");
        assert_eq!(b.active, None);
    }

    #[test]
    fn knows_browser_labels() {
        assert!(is_browser_label("browser"));
        assert!(is_browser_label("tab-3"));
        assert!(!is_browser_label("main"));
        assert!(!is_browser_label("browser-window"));
    }
}
