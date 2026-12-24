//! Commands the UI calls. All but the last two are granted to the main
//! window only (capabilities/main.json); `report_media` and `page_config` are
//! the only ones remote pages in the browser window may call.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, Webview};
use tauri_plugin_opener::OpenerExt;

use crate::blocker::BlockerStatus;
use crate::detect::{self, DetectedMedia, MediaReport};
use crate::jobs::{self, DownloadRequest, JobInfo};
use crate::managed::{self, Tool};
use crate::places::{PlacesList, Suggestion};
use crate::settings::{self, Settings};
use crate::state::{AppState, Stop};
use crate::tools::{self, ToolStatus};
use crate::ytdlp::{self, ProbeRequest, ProbeResult};
use crate::{browser, clipboard, history};

type CmdResult<T> = Result<T, String>;

// ---------- settings & tools ----------

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<'_, AppState>, mut settings: Settings) -> CmdResult<Settings> {
    settings.sanitize();
    settings::save(&app, &settings)?;
    if state.settings().browser_mode != settings.browser_mode {
        // Tabs and the browser window can't move between modes: close them.
        *state.settings.write().unwrap() = settings.clone();
        browser::close_all(&app);
    }
    if settings.watch_clipboard && !state.settings().watch_clipboard {
        // Offer what is copied now, even if it was seen before.
        clipboard::reset();
    }
    state.blocker.configure(settings.block_ads, settings.block_malware, settings.ad_allowlist.clone());
    state.slots.set_limit(settings.max_concurrent as usize);
    *state.settings.write().unwrap() = settings.clone();
    Ok(settings)
}

#[tauri::command]
pub async fn tool_status(app: AppHandle, state: State<'_, AppState>) -> CmdResult<ToolStatus> {
    let s = state.settings();
    Ok(tools::status(&app, &s).await)
}

fn tool(name: &str) -> CmdResult<Tool> {
    Tool::from_name(name).ok_or_else(|| format!("Unknown tool {name}"))
}

/// Downloads, verifies and installs a tool. Returns its version.
#[tauri::command]
pub async fn install_tool(app: AppHandle, name: String) -> CmdResult<Option<String>> {
    managed::install(&app, tool(&name)?).await
}

/// Checks the app's own copies for updates. Returns the names with one.
#[tauri::command]
pub async fn check_tool_updates(app: AppHandle) -> CmdResult<Vec<String>> {
    let mut found = Vec::new();
    for t in Tool::ALL {
        if managed::entry(&app, t).is_some() && managed::check_update(&app, t).await? {
            found.push(t.name().to_string());
        }
    }
    Ok(found)
}

#[tauri::command]
pub fn remove_tool(app: AppHandle, name: String) -> CmdResult<()> {
    managed::remove(&app, tool(&name)?)
}

// ---------- probing & downloading ----------

#[tauri::command]
pub async fn probe(app: AppHandle, request: ProbeRequest) -> CmdResult<ProbeResult> {
    ytdlp::probe(&app, request).await
}

#[tauri::command]
pub fn start_download(app: AppHandle, request: DownloadRequest) -> CmdResult<JobInfo> {
    jobs::start(&app, request)
}

/// Queues several downloads at once (the entries chosen from a playlist).
#[tauri::command]
pub fn start_downloads(app: AppHandle, requests: Vec<DownloadRequest>) -> CmdResult<Vec<JobInfo>> {
    if requests.len() > ytdlp::MAX_PLAYLIST {
        return Err(format!("At most {} downloads can be added at once.", ytdlp::MAX_PLAYLIST));
    }
    Ok(jobs::start_many(&app, requests))
}

/// Starts the same download again (same format and referer) and drops the old entry.
#[tauri::command]
pub fn retry_download(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<JobInfo> {
    let request = {
        let jobs = state.jobs.lock().unwrap();
        let job = jobs.get(&id).ok_or("No such download")?;
        if !job.info.is_finished() {
            return Err("This download is still running".into());
        }
        job.info.request()
    };
    let info = jobs::start(&app, request)?;
    state.jobs.lock().unwrap().remove(&id);
    history::save(&app);
    Ok(info)
}

#[tauri::command]
pub fn remove_job(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    {
        let mut jobs = state.jobs.lock().unwrap();
        if jobs.get(&id).is_some_and(|j| !j.info.is_finished()) {
            return Err("Cancel the download first".into());
        }
        jobs.remove(&id);
    }
    history::save(&app);
    Ok(())
}

/// The saved file of a finished job. Paths come from the job itself, never
/// from the UI, so these commands can only open files the app downloaded.
fn job_file(state: &AppState, id: &str) -> CmdResult<std::path::PathBuf> {
    let jobs = state.jobs.lock().unwrap();
    let path = jobs.get(id).and_then(|j| j.info.file_path.clone()).ok_or("This download has no file")?;
    let path = std::path::PathBuf::from(path);
    if !path.is_file() {
        return Err("The file is no longer there. It may have been moved or deleted.".into());
    }
    Ok(path)
}

#[tauri::command]
pub fn open_file(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let path = job_file(&state, &id)?;
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal_file(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let path = job_file(&state, &id)?;
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cancel_download(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let mut jobs = state.jobs.lock().unwrap();
    let job = jobs.get_mut(&id).ok_or("No such download")?;
    if let Some(tx) = job.cancel.take() {
        let _ = tx.send(Stop::Cancel);
    }
    Ok(())
}

/// Ends a live recording and keeps what was recorded.
#[tauri::command]
pub fn stop_recording(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let mut jobs = state.jobs.lock().unwrap();
    let job = jobs.get_mut(&id).ok_or("No such download")?;
    if !job.info.live {
        return Err("Only live recordings can be stopped and kept".into());
    }
    if let Some(tx) = job.cancel.take() {
        let _ = tx.send(Stop::Keep);
    }
    Ok(())
}

#[tauri::command]
pub fn list_jobs(state: State<'_, AppState>) -> Vec<JobInfo> {
    let mut list: Vec<JobInfo> = state.jobs.lock().unwrap().values().map(|j| j.info.clone()).collect();
    list.sort_by_key(|j| std::cmp::Reverse(j.created_at));
    list
}

#[tauri::command]
pub fn clear_finished(app: AppHandle, state: State<'_, AppState>) {
    state.jobs.lock().unwrap().retain(|_, j| !j.info.is_finished());
    history::save(&app);
}

// ---------- diagnostics ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    /// Plain text to paste into a bug report. Contains no URLs or file names.
    pub text: String,
}

#[tauri::command]
pub async fn diagnostics(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Diagnostics> {
    let s = state.settings();
    let tools = tools::status(&app, &s).await;
    let blocker = state.blocker.status();
    let (total, failed, running) = {
        let jobs = state.jobs.lock().unwrap();
        let failed = jobs.values().filter(|j| j.info.status == jobs::JobStatus::Error).count();
        let running = jobs.values().filter(|j| !j.info.is_finished()).count();
        (jobs.len(), failed, running)
    };
    let recent_errors: Vec<String> = {
        let jobs = state.jobs.lock().unwrap();
        let mut errs: Vec<&JobInfo> = jobs.values().map(|j| &j.info).filter(|j| j.status == jobs::JobStatus::Error).collect();
        errs.sort_by_key(|j| std::cmp::Reverse(j.created_at));
        errs.iter()
            .take(5)
            .map(|j| redact(j.error_detail.as_deref().or(j.error.as_deref()).unwrap_or("")))
            .collect()
    };

    let mut t = String::new();
    t.push_str(&format!("The Downloader {}\n", app.package_info().version));
    t.push_str(&format!("OS: {} {} ({})\n", std::env::consts::OS, std::env::consts::ARCH, os_version()));
    for tool in &tools.tools {
        t.push_str(&format!(
            "{}: {} [{}]{}\n",
            tool.name,
            tool.version.as_deref().unwrap_or("not found"),
            tool.source.map(|s| format!("{s:?}").to_lowercase()).unwrap_or_else(|| "-".into()),
            if tool.update_available { " update available" } else { "" }
        ));
    }
    t.push_str(&format!(
        "Settings: quality={} container={} audio={} cookies={} parallel={} ads={} malware={} popups={} overlay={}\n",
        s.default_quality, s.container, s.audio_format, s.cookie_source, s.max_concurrent,
        s.block_ads, s.block_malware, s.block_popups, s.show_overlay
    ));
    t.push_str(&format!(
        "Shield: ready={} lists={}/{} blocked ads={} threats={}\n",
        blocker.ready,
        blocker.lists.iter().filter(|l| l.downloaded).count(),
        blocker.lists.len(),
        blocker.blocked_ads,
        blocker.blocked_malware
    ));
    t.push_str(&format!("Downloads: {total} in list, {running} running, {failed} failed\n"));
    if !recent_errors.is_empty() {
        t.push_str("Recent errors:\n");
        for e in recent_errors {
            t.push_str(&format!("  - {e}\n"));
        }
    }
    Ok(Diagnostics { text: t })
}

/// Best-effort OS version without another plugin.
fn os_version() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("sw_vers").arg("-productVersion").output() {
            return format!("macOS {}", String::from_utf8_lossy(&out.stdout).trim());
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
            if let Some(line) = text.lines().find(|l| l.starts_with("PRETTY_NAME=")) {
                return line.trim_start_matches("PRETTY_NAME=").trim_matches('"').to_string();
            }
        }
    }
    "unknown version".into()
}

/// Removes URLs and file paths from an error line.
pub fn redact(text: &str) -> String {
    text.split_whitespace()
        .map(|w| {
            let lower = w.to_ascii_lowercase();
            if lower.contains("://") {
                "<url>"
            } else if w.starts_with('/') || w.contains(":\\") || w.starts_with("~/") {
                "<path>"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[tauri::command]
pub fn open_logs(app: AppHandle) -> CmdResult<()> {
    let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

// ---------- built-in browser ----------
// Async, so they never run on the main thread: creating a webview waits on it
// (and deadlocks there on Windows).

#[tauri::command]
pub async fn browser_state(app: AppHandle) -> CmdResult<browser::BrowserSnapshot> {
    Ok(browser::snapshot(&app))
}

/// Opens a page in the active tab (or a new one / the browser window).
#[tauri::command]
pub async fn browser_open(app: AppHandle, url: Option<String>) -> CmdResult<String> {
    let target = match url.filter(|u| !u.trim().is_empty()) {
        Some(u) => Some(browser::normalize_input(&u)?),
        None => None,
    };
    browser::open(&app, target).await
}

#[tauri::command]
pub async fn browser_navigate(app: AppHandle, url: String) -> CmdResult<String> {
    let target = browser::normalize_input(&url)?;
    browser::open(&app, Some(target)).await
}

#[tauri::command]
pub async fn browser_new_tab(app: AppHandle, url: Option<String>) -> CmdResult<String> {
    let target = match url.filter(|u| !u.trim().is_empty()) {
        Some(u) => Some(browser::normalize_input(&u)?),
        None => None,
    };
    browser::new_tab(&app, target).await
}

#[tauri::command]
pub async fn browser_select_tab(app: AppHandle, id: String) -> CmdResult<()> {
    browser::select_tab(&app, &id)
}

#[tauri::command]
pub async fn browser_close_tab(app: AppHandle, id: String) -> CmdResult<()> {
    browser::close_tab(&app, &id)
}

#[tauri::command]
pub async fn browser_history(app: AppHandle, direction: String) -> CmdResult<()> {
    let js = match direction.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        _ => return Err("direction must be back or forward".into()),
    };
    browser::active_webview(&app)?.eval(js).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn browser_reload(app: AppHandle) -> CmdResult<()> {
    browser::active_webview(&app)?.reload().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn browser_close(app: AppHandle) -> CmdResult<()> {
    browser::close_all(&app);
    Ok(())
}

/// Where the Browser view's page slot is (CSS pixels of the UI), and whether
/// the active tab may be shown there. `viewport` is the UI's innerWidth, used
/// to turn CSS pixels into window pixels when the UI is zoomed.
#[tauri::command]
pub async fn browser_set_layout(
    app: AppHandle,
    bounds: Option<browser::Bounds>,
    viewport_width: Option<f64>,
    visible: bool,
) -> CmdResult<()> {
    let scaled = match (bounds, viewport_width) {
        (Some(b), Some(vw)) if vw > 0.0 => {
            let window = app.get_window("main").ok_or("The main window is missing")?;
            let factor = window.scale_factor().map_err(|e| e.to_string())?;
            let logical_width = window.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(factor).width;
            let zoom = (logical_width / vw).clamp(0.25, 5.0);
            Some(browser::Bounds { x: b.x * zoom, y: b.y * zoom, width: b.width * zoom, height: b.height * zoom })
        }
        (b, _) => b,
    };
    browser::set_layout(&app, scaled, visible);
    Ok(())
}

#[tauri::command]
pub async fn browser_zoom(app: AppHandle, step: String) -> CmdResult<f64> {
    browser::zoom(&app, &step)
}

/// Opens the active page in the system's default browser.
#[tauri::command]
pub async fn browser_open_external(app: AppHandle) -> CmdResult<()> {
    let w = browser::active_webview(&app)?;
    let (url, _) = browser::page_of(&app, w.label());
    let url = detect::clean_url(&url).ok_or("This page can't be opened outside the app")?;
    app.opener().open_url(url.as_str(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_detected(state: State<'_, AppState>) -> Vec<DetectedMedia> {
    state.detected.lock().unwrap().clone()
}

#[tauri::command]
pub fn clear_detected(state: State<'_, AppState>) {
    state.detected.lock().unwrap().clear();
}

// ---------- bookmarks & history ----------

#[tauri::command]
pub fn places_list(state: State<'_, AppState>, query: Option<String>) -> PlacesList {
    state.places.list(query.as_deref().unwrap_or(""))
}

/// Address bar suggestions for what the user is typing.
#[tauri::command]
pub fn places_suggest(state: State<'_, AppState>, query: String) -> Vec<Suggestion> {
    if query.len() > 500 {
        return vec![];
    }
    state.places.suggest(&query, 8)
}

#[tauri::command]
pub fn bookmark_add(app: AppHandle, state: State<'_, AppState>, url: String, title: String) -> CmdResult<()> {
    state.places.add_bookmark(&url, &title)?;
    browser::places_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn bookmark_remove(app: AppHandle, state: State<'_, AppState>, url: String) {
    state.places.remove_bookmark(&url);
    browser::places_changed(&app);
}

#[tauri::command]
pub fn history_remove(app: AppHandle, state: State<'_, AppState>, url: String) {
    state.places.remove_visit(&url);
    browser::places_changed(&app);
}

#[tauri::command]
pub fn history_clear(app: AppHandle, state: State<'_, AppState>) {
    state.places.clear_history();
    state.places.save_if_dirty();
    browser::places_changed(&app);
}

// ---------- blocker ----------

#[tauri::command]
pub fn blocker_status(state: State<'_, AppState>) -> BlockerStatus {
    state.blocker.status()
}

#[tauri::command]
pub async fn update_filter_lists(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let blocker = state.blocker.clone();
    blocker.update().await
}

// ---------- called by remote pages in the browser window ----------

fn from_browser(webview: &Webview) -> CmdResult<()> {
    // The capability already limits these commands to the browser window;
    // this is a second check.
    if browser::is_browser_label(webview.label()) {
        Ok(())
    } else {
        Err("not allowed".into())
    }
}

#[tauri::command]
pub fn report_media(app: AppHandle, webview: Webview, state: State<'_, AppState>, report: MediaReport) -> CmdResult<()> {
    from_browser(&webview)?;
    let (mut page_url, page_title) = browser::page_of(&app, webview.label());
    if page_url.is_empty() {
        page_url = webview.url().map(|u| u.to_string()).unwrap_or_default();
    }

    match report.kind.as_str() {
        "stream" | "element" => {
            let added = detect::record(&mut state.detected.lock().unwrap(), &report, &page_url, &page_title);
            if let Some(entry) = added {
                log::info!(
                    "found {} on {} (tab {})",
                    entry.kind,
                    url::Url::parse(&entry.url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default(),
                    webview.label()
                );
                let _ = app.emit_to("main", "media-detected", entry);
            }
        }
        "picked" => {
            // Record the clicked element's own URL first, if it is a real file.
            let _ = detect::record(
                &mut state.detected.lock().unwrap(),
                &MediaReport { kind: "element".into(), ..report_clone(&report) },
                &page_url,
                &page_title,
            );
            let picked = detect::picked(&state.detected.lock().unwrap(), &report, &page_url, &page_title);
            let _ = app.emit_to("main", "media-picked", picked);
            browser::focus_main(&app);
        }
        "navigated" => {
            // history.pushState in a single-page app: same origin only.
            if let Some(url) = report.url.as_deref() {
                browser::spa_navigated(&app, webview.label(), url, report.title.as_deref());
            }
        }
        "drm" => {
            let _ = app.emit_to(
                "main",
                "drm-detected",
                serde_json::json!({ "pageUrl": page_url, "keySystem": report.mime }),
            );
        }
        _ => return Err("unknown report".into()),
    }
    Ok(())
}

fn report_clone(r: &MediaReport) -> MediaReport {
    MediaReport {
        kind: r.kind.clone(),
        url: r.url.clone(),
        mime: r.mime.clone(),
        frame_url: r.frame_url.clone(),
        title: r.title.clone(),
        candidates: None,
        is_blob: r.is_blob,
        width: r.width,
        height: r.height,
        duration: r.duration,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageConfig {
    pub css: Option<String>,
    pub overlay: bool,
}

#[tauri::command]
pub fn page_config(webview: Webview, state: State<'_, AppState>) -> CmdResult<PageConfig> {
    from_browser(&webview)?;
    let url = webview.url().map(|u| u.to_string()).unwrap_or_default();
    Ok(PageConfig { css: state.blocker.cosmetic_css(&url), overlay: state.settings().show_overlay })
}
