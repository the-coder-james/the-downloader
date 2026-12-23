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
use crate::settings::{self, Settings};
use crate::state::AppState;
use crate::tools::{self, ToolStatus};
use crate::ytdlp::{self, ProbeRequest, ProbeResult};
use crate::{browser, history};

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
        let _ = tx.send(());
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

#[tauri::command]
pub fn browser_open(app: AppHandle, state: State<'_, AppState>, url: Option<String>) -> CmdResult<String> {
    let target = match url.filter(|u| !u.trim().is_empty()) {
        Some(u) => browser::normalize_input(&u)?,
        None => browser::normalize_input(&state.settings().home_page)?,
    };
    browser::open(&app, target.clone())?;
    Ok(target.to_string())
}

#[tauri::command]
pub fn browser_navigate(app: AppHandle, url: String) -> CmdResult<String> {
    let target = browser::normalize_input(&url)?;
    browser::open(&app, target.clone())?;
    Ok(target.to_string())
}

#[tauri::command]
pub fn browser_history(app: AppHandle, direction: String) -> CmdResult<()> {
    let js = match direction.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        _ => return Err("direction must be back or forward".into()),
    };
    browser::window(&app)?.eval(js).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_reload(app: AppHandle) -> CmdResult<()> {
    browser::window(&app)?.reload().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn browser_close(app: AppHandle) -> CmdResult<()> {
    browser::window(&app)?.close().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_detected(state: State<'_, AppState>) -> Vec<DetectedMedia> {
    state.detected.lock().unwrap().clone()
}

#[tauri::command]
pub fn clear_detected(state: State<'_, AppState>) {
    state.detected.lock().unwrap().clear();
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
    if webview.label() == browser::LABEL {
        Ok(())
    } else {
        Err("not allowed".into())
    }
}

#[tauri::command]
pub fn report_media(app: AppHandle, webview: Webview, state: State<'_, AppState>, report: MediaReport) -> CmdResult<()> {
    from_browser(&webview)?;
    let page = state.page.read().unwrap().clone();
    let page_url = if page.url.is_empty() {
        webview.url().map(|u| u.to_string()).unwrap_or_default()
    } else {
        page.url
    };

    match report.kind.as_str() {
        "stream" | "element" => {
            let added = detect::record(&mut state.detected.lock().unwrap(), &report, &page_url, &page.title);
            if let Some(entry) = added {
                let _ = app.emit_to("main", "media-detected", entry);
            }
        }
        "picked" => {
            // Record the clicked element's own URL first, if it is a real file.
            let _ = detect::record(
                &mut state.detected.lock().unwrap(),
                &MediaReport { kind: "element".into(), ..report_clone(&report) },
                &page_url,
                &page.title,
            );
            let picked = detect::picked(&state.detected.lock().unwrap(), &report, &page_url, &page.title);
            let _ = app.emit_to("main", "media-picked", picked);
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.set_focus();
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
