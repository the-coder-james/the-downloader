//! Commands the UI calls. All but the last two are granted to the main
//! window only (capabilities/main.json); `report_media` and `page_config` are
//! the only ones remote pages in the browser window may call.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, Webview};
use tokio::sync::oneshot;

use crate::blocker::BlockerStatus;
use crate::detect::{self, DetectedMedia, MediaReport};
use crate::jobs::{self, DownloadRequest, JobInfo};
use crate::settings::{self, Settings};
use crate::state::{AppState, Job};
use crate::tools::{self, ToolStatus};
use crate::ytdlp::{self, ProbeRequest, ProbeResult};
use crate::browser;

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
    *state.settings.write().unwrap() = settings.clone();
    Ok(settings)
}

#[tauri::command]
pub async fn tool_status(state: State<'_, AppState>) -> CmdResult<ToolStatus> {
    let s = state.settings();
    Ok(tools::status(&s).await)
}

// ---------- probing & downloading ----------

#[tauri::command]
pub async fn probe(app: AppHandle, request: ProbeRequest) -> CmdResult<ProbeResult> {
    ytdlp::probe(&app, request).await
}

#[tauri::command]
pub fn start_download(app: AppHandle, state: State<'_, AppState>, request: DownloadRequest) -> CmdResult<JobInfo> {
    let url = detect::clean_url(&request.url).ok_or("Only http:// and https:// addresses can be downloaded")?;
    let mut request = request;
    request.url = url.to_string();
    request.referer = request.referer.as_deref().and_then(detect::clean_url).map(|u| u.to_string());
    request.title = request.title.map(|t| t.chars().take(300).collect());
    request.thumbnail = request.thumbnail.as_deref().and_then(detect::clean_url).map(|u| u.to_string());

    let quality = request.quality.clone().unwrap_or_else(|| state.settings().default_quality);
    let id = uuid::Uuid::new_v4().to_string();
    let info = JobInfo::new(&id, &request, &quality);
    let (tx, rx) = oneshot::channel();
    state.jobs.lock().unwrap().insert(id.clone(), Job { info: info.clone(), cancel: Some(tx) });
    jobs::emit(&app, &info);
    tauri::async_runtime::spawn(jobs::run(app.clone(), id, request, rx));
    Ok(info)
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
pub fn clear_finished(state: State<'_, AppState>) {
    state.jobs.lock().unwrap().retain(|_, j| !j.info.is_finished());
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
