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
use crate::state::{Recover, RecoverRw};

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
    // Compare with what was in use before storing the new settings, so each
    // change is seen even when several change in one save.
    let changes = settings::Changes::between(&state.settings(), &settings);
    *state.settings.write_lock() = settings.clone();
    if changes.browser_mode {
        // Tabs and the browser window can't move between modes: close them.
        browser::close_all(&app);
    }
    if changes.clipboard_on {
        // Offer what is copied now, even if it was seen before.
        clipboard::reset();
    }
    state.blocker.configure(settings.block_ads, settings.block_malware, settings.ad_allowlist.clone());
    state.doh.set_provider(&settings.dns_over_https);
    // Ads switched on or off, or a site allowed: give each tab the right rules.
    crate::cblock::apply_all(&app);
    if changes.scriptlets {
        set_up_scriptlets(&app, settings.scriptlets);
    }
    if state.blocker.set_extra_lists(&settings.extra_lists) {
        // Lists chosen or dropped: download new ones, rebuild the engines and
        // the content blocker.
        let blocker = state.blocker.clone();
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            if blocker.missing_lists() {
                let _ = blocker.download_missing().await;
            } else {
                let b = blocker.clone();
                let _ = tokio::task::spawn_blocking(move || b.load()).await;
            }
            crate::cblock::rebuild(&app2);
        });
    }
    state.slots.set_limit(settings.max_concurrent as usize);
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
        let jobs = state.jobs.locked();
        let job = jobs.get(&id).ok_or("No such download")?;
        if !job.info.is_finished() {
            return Err("This download is still running".into());
        }
        if job.info.blob || job.info.player {
            return Err("This video came from the page itself. Open the page again and pick the video to save it.".into());
        }
        job.info.request()
    };
    let info = jobs::start(&app, request)?;
    state.jobs.locked().remove(&id);
    history::save(&app);
    Ok(info)
}

#[tauri::command]
pub fn remove_job(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    {
        let mut jobs = state.jobs.locked();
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
    let jobs = state.jobs.locked();
    let path = jobs.get(id).and_then(|j| j.info.file_path.clone()).ok_or("This download has no file")?;
    let path = std::path::PathBuf::from(path);
    // Never a network share: even checking one can send the user's Windows
    // credentials to its server.
    if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") {
        return Err("This download has no file".into());
    }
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
pub fn cancel_download(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let (running, blob, player, orphaned) = {
        let mut jobs = state.jobs.locked();
        let job = jobs.get_mut(&id).ok_or("No such download")?;
        // yt-dlp jobs stop through their channel. If nothing listens any
        // more (its task is gone), the job is marked cancelled here.
        let orphaned = match job.cancel.take() {
            Some(tx) => tx.send(Stop::Cancel).is_err(),
            None => true,
        };
        (!job.info.is_finished(), job.info.blob, job.info.player, orphaned)
    };
    // Transfers from a page: stop them here and throw away what arrived.
    let stopped = running
        && match (blob, player) {
            (_, true) if state.recorders.find_job(&id).is_some() => {
                stop_player_recording(&app, &id, false);
                true
            }
            (true, _) => state.blob_saves.cancel_job(&id),
            _ => orphaned,
        };
    if stopped {
        jobs::set(&app, &id, |j| {
            j.status = jobs::JobStatus::Cancelled;
            j.finished_at = Some(crate::state::now_ms());
        });
    }
    Ok(())
}

/// Ends a live recording and keeps what was recorded.
#[tauri::command]
pub fn stop_recording(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let player = {
        let mut jobs = state.jobs.locked();
        let job = jobs.get_mut(&id).ok_or("No such download")?;
        if !job.info.live && !job.info.player {
            return Err("Only recordings can be stopped and kept".into());
        }
        if let Some(tx) = job.cancel.take() {
            let _ = tx.send(Stop::Keep);
        }
        job.info.player
    };
    if player {
        stop_player_recording(&app, &id, true);
    }
    Ok(())
}

/// Asks the page to stop recording; it sends what it still holds, then
/// `mse_end`. If it doesn't answer (tab closed, page hung), the recording is
/// saved (`keep`) or discarded after a few seconds anyway.
fn stop_player_recording(app: &AppHandle, job_id: &str, keep: bool) {
    let state = app.state::<AppState>();
    let Some((token, tab)) = state.recorders.find_job(job_id) else { return };
    if let Some(w) = app.get_webview(&tab) {
        if let Ok(t) = serde_json::to_string(&token) {
            let _ = w.eval(format!("window.__tdlRecordStop && window.__tdlRecordStop({t})"));
        }
    }
    if !keep {
        state.recorders.discard(&token);
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        if let Some(rec) = app.state::<AppState>().recorders.take(None, &token) {
            save_player_recording(&app, rec);
        }
    });
}

/// Muxes a finished player recording into one file and finishes its job.
pub fn save_player_recording(app: &AppHandle, rec: crate::mserec::Recording) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let id = rec.job_id.clone();
        jobs::set(&app, &id, |j| {
            j.status = jobs::JobStatus::Processing;
            j.stage = Some("Saving the recording".into());
        });
        let ffmpeg = tools::ffmpeg(&app.state::<AppState>().settings());
        let saved = crate::mserec::save(rec, ffmpeg).await;
        jobs::set(&app, &id, |j| {
            j.stage = None;
            match &saved {
                Ok(path) => {
                    j.status = jobs::JobStatus::Done;
                    j.progress = 100.0;
                    j.file_path = Some(path.to_string_lossy().into_owned());
                    j.finished_at = Some(crate::state::now_ms());
                }
                Err(e) => j.fail(e),
            }
        });
        match &saved {
            Ok(_) => log::info!("job {id} done (recorded from the player)"),
            Err(e) => log::warn!("job {id}: saving a player recording failed: {e}"),
        }
    });
}

#[tauri::command]
pub fn list_jobs(state: State<'_, AppState>) -> Vec<JobInfo> {
    let mut list: Vec<JobInfo> = state.jobs.locked().values().map(|j| j.info.clone()).collect();
    list.sort_by_key(|j| std::cmp::Reverse(j.created_at));
    list
}

#[tauri::command]
pub fn clear_finished(app: AppHandle, state: State<'_, AppState>) {
    state.jobs.locked().retain(|_, j| !j.info.is_finished());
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
        let jobs = state.jobs.locked();
        let failed = jobs.values().filter(|j| j.info.status == jobs::JobStatus::Error).count();
        let running = jobs.values().filter(|j| !j.info.is_finished()).count();
        (jobs.len(), failed, running)
    };
    let recent_errors: Vec<String> = {
        let jobs = state.jobs.locked();
        let mut errs: Vec<&JobInfo> = jobs.values().map(|j| &j.info).filter(|j| j.status == jobs::JobStatus::Error).collect();
        errs.sort_by_key(|j| std::cmp::Reverse(j.created_at));
        errs.iter()
            .take(5)
            .map(|j| crate::crashlog::redact_lines(j.error_detail.as_deref().or(j.error.as_deref()).unwrap_or("")).replace('\n', " "))
            .collect()
    };

    let mut t = String::new();
    t.push_str(&format!("The Downloader {}\n", app.package_info().version));
    let crashes = crate::crashlog::reports();
    t.push_str(&format!("Crash reports saved: {}{}\n", crashes.len(), crashes.first().map(|(n, _)| format!(" (latest: {n})")).unwrap_or_default()));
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

/// A video thumbnail as a `data:` URL, fetched through the app's proxy (the
/// main window loads nothing from the internet itself).
#[tauri::command]
pub async fn thumbnail(state: State<'_, AppState>, url: String) -> CmdResult<String> {
    crate::thumbs::fetch(&url, state.proxy_port).await
}

/// The UI tells which language it is shown in ("en" or "ja").
#[tauri::command]
pub fn set_ui_language(state: State<'_, AppState>, language: String) {
    let lang = if language == "ja" { "ja" } else { "en" };
    if let Ok(mut l) = state.ui_language.write() {
        *l = lang.into();
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReports {
    pub count: usize,
    /// When the newest was written (ms).
    pub latest: Option<u64>,
}

/// The app's version and what the last check for a newer one found.
#[tauri::command]
pub fn app_update_status(app: AppHandle) -> crate::appupdate::Status {
    crate::appupdate::status(&app)
}

/// Asks GitHub now whether a newer version of the app is published.
#[tauri::command]
pub async fn check_app_update(app: AppHandle) -> crate::appupdate::Status {
    crate::appupdate::check(&app).await
}

/// Opens the newer version's release page in the system browser. The address
/// is the one the app built itself; the UI can't pass one.
#[tauri::command]
pub fn open_app_update(app: AppHandle) -> CmdResult<()> {
    let url = crate::appupdate::release_page(&app)?;
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// How many crash reports are saved (they never leave this computer).
#[tauri::command]
pub fn crash_reports() -> CrashReports {
    let list = crate::crashlog::reports();
    CrashReports { count: list.len(), latest: list.first().map(|(_, ms)| *ms) }
}

/// The UI's error screen saves what broke it.
#[tauri::command]
pub fn report_ui_crash(message: String, stack: String) -> CmdResult<()> {
    let message: String = message.chars().take(2000).collect();
    let stack: String = stack.chars().take(20_000).collect();
    crate::crashlog::write("ui", &message, &stack).map(|_| ()).ok_or_else(|| "Could not save the crash report".into())
}

#[tauri::command]
pub fn open_crash_folder(app: AppHandle) -> CmdResult<()> {
    let dir = crate::crashlog::crash_dir().ok_or("No log folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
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

/// The user opens this page themselves (address bar, bookmark, home page):
/// if it is on this computer or the local network, pages may reach it.
fn user_opens(app: &AppHandle, url: Option<&url::Url>) {
    let url = url.cloned().unwrap_or_else(|| browser::home(app));
    if let Some(host) = url.host_str() {
        app.state::<AppState>().local_access.allow(host);
    }
}

/// Opens a page in the active tab (or a new one / the browser window).
#[tauri::command]
pub async fn browser_open(app: AppHandle, url: Option<String>) -> CmdResult<String> {
    let target = match url.filter(|u| !u.trim().is_empty()) {
        Some(u) => Some(browser::normalize_input(&u)?),
        None => None,
    };
    user_opens(&app, target.as_ref());
    browser::open(&app, target).await
}

#[tauri::command]
pub async fn browser_navigate(app: AppHandle, url: String) -> CmdResult<String> {
    let target = browser::normalize_input(&url)?;
    user_opens(&app, Some(&target));
    browser::open(&app, Some(target)).await
}

#[tauri::command]
pub async fn browser_new_tab(app: AppHandle, url: Option<String>) -> CmdResult<String> {
    let target = match url.filter(|u| !u.trim().is_empty()) {
        Some(u) => Some(browser::normalize_input(&u)?),
        None => None,
    };
    user_opens(&app, target.as_ref());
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
    state.detected.locked().clone()
}

#[tauri::command]
pub fn clear_detected(state: State<'_, AppState>) {
    state.detected.locked().clear();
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
pub async fn update_filter_lists(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let blocker = state.blocker.clone();
    let failed = blocker.update().await?;
    crate::cblock::rebuild(&app);
    Ok(failed)
}

// ---------- saving a whole-file blob (blobsave.rs) ----------

/// The user asked to save the video file a page holds in memory. Starts a
/// transfer tied to that tab and asks the page to send it.
#[tauri::command]
pub fn blob_save(app: AppHandle, state: State<'_, AppState>, tab: String, blob_url: String, title: String, page_url: String) -> CmdResult<JobInfo> {
    if !browser::is_browser_label(&tab) {
        return Err("No such tab".into());
    }
    let webview = app.get_webview(&tab).ok_or("The page was closed. Open it again and pick the video.")?;
    let blob_url = detect::clean_blob_url(&blob_url).ok_or("This video can't be saved from the page")?;
    let title: String = title.trim().chars().take(300).collect();
    let page = detect::clean_url(&page_url).map(|u| u.to_string()).unwrap_or_default();

    let id = uuid::Uuid::new_v4().to_string();
    let request = DownloadRequest {
        url: page.clone(),
        title: Some(if title.is_empty() { "Video from the page".into() } else { title.clone() }),
        quality: Some("best".into()),
        ..Default::default()
    };
    let mut info = JobInfo::new(&id, &request, "best");
    info.blob = true;
    info.status = jobs::JobStatus::Downloading;
    info.stage = Some("Receiving the file from the page".into());

    let dir = std::path::PathBuf::from(state.settings().download_dir);
    let token = state.blob_saves.begin(&id, &tab, &dir, &title)?;
    state.jobs.locked().insert(id.clone(), crate::state::Job { info: info.clone(), cancel: None, pid: None });
    jobs::emit(&app, &info);
    history::save(&app);
    log::info!("job {id}: saving a blob from tab {tab}");

    // serde_json makes both values safe JavaScript string literals.
    let js = format!(
        "window.__tdlPull && window.__tdlPull({}, {})",
        serde_json::to_string(&token).map_err(|e| e.to_string())?,
        serde_json::to_string(&blob_url).map_err(|e| e.to_string())?
    );
    if let Err(e) = webview.eval(&js) {
        state.blob_saves.cancel_job(&id);
        let msg = format!("Could not reach the page: {e}");
        jobs::set(&app, &id, |j| j.fail(&msg));
        return Err(msg);
    }
    Ok(info)
}

fn header<'a>(request: &'a tauri::ipc::Request<'_>, name: &str) -> Option<&'a str> {
    request.headers().get(name).and_then(|v| v.to_str().ok())
}

/// A chunk's bytes: raw normally, or a JSON array of numbers when the page's
/// CSP made Tauri fall back to postMessage. Larger than `max` is refused.
fn body_bytes<'a>(request: &'a tauri::ipc::Request<'_>, max: usize) -> CmdResult<std::borrow::Cow<'a, [u8]>> {
    match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) if bytes.len() <= max => Ok(std::borrow::Cow::Borrowed(bytes)),
        tauri::ipc::InvokeBody::Json(serde_json::Value::Array(items)) if items.len() <= max => items
            .iter()
            .map(|v| v.as_u64().filter(|n| *n <= 255).map(|n| n as u8))
            .collect::<Option<Vec<u8>>>()
            .map(std::borrow::Cow::Owned)
            .ok_or_else(|| "bad chunk".to_string()),
        _ => Err("bad chunk".into()),
    }
}

/// One chunk of a blob, as raw bytes. Headers: `Tdl-Token`, `Tdl-Offset`,
/// and `Tdl-Total` (the whole size) on the first chunk.
// Off the main thread: it writes to disk (up to 8 MB per call).
#[tauri::command(async)]
pub fn blob_chunk(app: AppHandle, webview: Webview, state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> CmdResult<()> {
    from_browser(&webview)?;
    let token = header(&request, "tdl-token").ok_or("not allowed")?;
    let offset: u64 = header(&request, "tdl-offset").and_then(|v| v.parse().ok()).ok_or("bad offset")?;
    let total: Option<u64> = header(&request, "tdl-total").and_then(|v| v.parse().ok());
    let data = body_bytes(&request, crate::blobsave::MAX_CHUNK)?;
    match state.blob_saves.chunk(webview.label(), token, offset, total, &data) {
        Ok(p) => {
            jobs::set(&app, &p.job_id, |j| {
                j.downloaded_bytes = Some(p.received);
                j.total_bytes = p.total;
                if let Some(t) = p.total.filter(|t| *t > 0) {
                    j.progress = (p.received as f64 / t as f64 * 100.0).min(100.0);
                }
            });
            Ok(())
        }
        Err(Some(f)) => {
            log::warn!("job {}: blob refused: {}", f.job_id, f.reason);
            jobs::set(&app, &f.job_id, |j| j.fail(&f.reason));
            Err("refused".into())
        }
        Err(None) => Err("not allowed".into()),
    }
}

/// The page sent the whole blob (`size` bytes), or could not read it.
// Off the main thread: it writes to disk (up to 8 MB per call).
#[tauri::command(async)]
pub fn blob_done(app: AppHandle, webview: Webview, state: State<'_, AppState>, token: String, size: f64, error: Option<String>) -> CmdResult<()> {
    from_browser(&webview)?;
    let size = if size.is_finite() && size >= 0.0 { size as u64 } else { 0 };
    let result = state.blob_saves.finish(webview.label(), &token, size, error.as_deref());
    match result {
        Ok((job_id, path)) => {
            log::info!("job {job_id} done (saved from the page)");
            jobs::set(&app, &job_id, |j| {
                j.status = jobs::JobStatus::Done;
                j.progress = 100.0;
                j.stage = None;
                j.file_path = Some(path.to_string_lossy().into_owned());
                j.finished_at = Some(crate::state::now_ms());
            });
            Ok(())
        }
        Err(Some(f)) => {
            log::warn!("job {}: blob failed: {}", f.job_id, f.reason);
            jobs::set(&app, &f.job_id, |j| j.fail(&f.reason));
            Ok(())
        }
        Err(None) => Err("not allowed".into()),
    }
}

// ---------- browser extension (companion.rs, ADR-0016) ----------

/// A "send" from the extension: opens the pick dialog with what it found.
pub fn from_extension(app: &AppHandle, req: crate::companion::Request) -> crate::companion::Reply {
    use crate::companion::{Reply, Request};
    let Request::Send { page_url, page_title, target_url, streams } = req else {
        return Reply { ok: true, version: None, error: None };
    };
    let page = detect::clean_url(&page_url).map(|u| u.to_string()).unwrap_or_default();
    let title: String = page_title.chars().take(300).collect();
    let now = crate::state::now_ms();
    let mut candidates: Vec<DetectedMedia> = Vec::new();
    for s in streams.iter().take(50) {
        let Some(u) = detect::clean_url(&s.url) else { continue };
        let mime = s.mime.as_deref().filter(|m| m.len() <= 100);
        let Some(kind) = detect::classify(&u, mime) else { continue };
        if candidates.iter().any(|c| c.url == u.as_str()) {
            continue;
        }
        candidates.push(DetectedMedia {
            id: uuid::Uuid::new_v4().to_string(),
            url: u.to_string(),
            kind: kind.into(),
            mime: mime.map(str::to_string),
            page_url: page.clone(),
            page_title: title.clone(),
            frame_url: page.clone(),
            detected_at: now,
        });
    }
    let direct_url = target_url.as_deref().and_then(detect::clean_url).map(|u| u.to_string());
    if page.is_empty() && candidates.is_empty() && direct_url.is_none() {
        return Reply::error("Nothing to download on this page");
    }
    let picked = detect::PickedVideo {
        page_url: page,
        page_title: title,
        frame_url: String::new(),
        direct_url,
        is_blob: false,
        width: None,
        height: None,
        duration: None,
        candidates,
        blob_url: None,
        mse_url: None,
        tab: None,
    };
    log::info!("from the browser extension: {} stream(s)", picked.candidates.len());
    let _ = app.emit_to("main", "media-picked", picked);
    browser::focus_main(app);
    Reply { ok: true, version: None, error: None }
}

/// The browsers the app can register with, and whether it is.
#[tauri::command]
pub fn companion_status() -> Vec<crate::companion::BrowserTarget> {
    crate::companion::browsers()
}

/// Registers the app with every browser found (or one, by id).
#[tauri::command]
pub fn companion_connect(app: AppHandle, id: Option<String>) -> CmdResult<Vec<crate::companion::BrowserTarget>> {
    let exe = crate::companion::app_path()?;
    // Browsers would run whatever is at this path later.
    if let Some(why) = crate::companion::unsafe_location(&exe) {
        return Err(why.into());
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let mut errors = Vec::new();
    for t in crate::companion::browsers().iter().filter(|t| t.present && id.as_deref().is_none_or(|i| i == t.id)) {
        if let Err(e) = crate::companion::connect(t, &exe, &dir) {
            errors.push(format!("{}: {e}", t.name));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(crate::companion::browsers())
}

/// Shows the extension's folder (bundled with the app) for "Load unpacked".
#[tauri::command]
pub fn companion_show_extension(app: AppHandle) -> CmdResult<()> {
    let bundled = app.path().resource_dir().ok().map(|d| d.join("extension"));
    let dir = bundled
        .filter(|d| d.join("manifest.json").is_file())
        .or_else(|| {
            // Development builds: the source folder.
            let dev = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../extension");
            (cfg!(debug_assertions) && dev.join("manifest.json").is_file()).then_some(dev)
        })
        .ok_or("The extension folder is missing from this installation")?;
    app.opener().reveal_item_in_dir(dir.join("manifest.json")).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn companion_disconnect(app: AppHandle, id: Option<String>) -> CmdResult<Vec<crate::companion::BrowserTarget>> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    for t in crate::companion::browsers().iter().filter(|t| id.as_deref().is_none_or(|i| i == t.id)) {
        crate::companion::disconnect(t, &dir)?;
    }
    Ok(crate::companion::browsers())
}

// ---------- scriptlets (scriptlets.rs, ADR-0015) ----------

/// Switches scriptlets on (preparing them once, in the background) or off.
pub fn set_up_scriptlets(app: &AppHandle, on: bool) {
    let state = app.state::<AppState>();
    state.blocker.set_scriptlets_on(on);
    if !on {
        return;
    }
    state.blocker.set_scriptlets_state("setting up");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Ok(data), Ok(cache)) = (app.path().app_data_dir(), app.path().app_cache_dir()) else { return };
        let blocker = app.state::<AppState>().blocker.clone();
        match crate::scriptlets::prepare(&data, &cache).await {
            Ok(resources) => {
                let b = blocker.clone();
                let _ = tokio::task::spawn_blocking(move || b.set_scriptlet_resources(resources)).await;
                log::info!("scriptlets ready");
            }
            Err(e) => {
                log::warn!("scriptlets: {e}");
                blocker.set_scriptlets_state(&format!("error: {e}"));
            }
        }
    });
}

// ---------- Google Safe Browsing (safebrowsing.rs, ADR-0014) ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeBrowsingStatus {
    /// A key is saved in the system's credential store. The key itself is
    /// never sent to the UI.
    pub key_saved: bool,
    pub last_error: Option<String>,
}

/// Checks the key with Google, then saves it in the credential store.
#[tauri::command]
pub async fn safe_browsing_set_key(state: State<'_, AppState>, key: String) -> CmdResult<SafeBrowsingStatus> {
    let checker = state.safe_browsing.clone();
    checker.set_key(&key).await?;
    Ok(SafeBrowsingStatus { key_saved: true, last_error: None })
}

#[tauri::command]
pub async fn safe_browsing_clear_key(state: State<'_, AppState>) -> CmdResult<SafeBrowsingStatus> {
    let checker = state.safe_browsing.clone();
    tauri::async_runtime::spawn_blocking(move || checker.clear_key()).await.map_err(|e| e.to_string())??;
    Ok(SafeBrowsingStatus { key_saved: false, last_error: None })
}

#[tauri::command]
pub async fn safe_browsing_status(state: State<'_, AppState>) -> CmdResult<SafeBrowsingStatus> {
    let checker = state.safe_browsing.clone();
    // The credential store can be slow (or ask the user): off the main thread.
    let saved = tauri::async_runtime::spawn_blocking({
        let c = checker.clone();
        move || c.has_key()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(SafeBrowsingStatus { key_saved: saved, last_error: checker.last_error() })
}

// ---------- recording from the player (mserec.rs, ADR-0010) ----------

/// The user chose "Record from the player". Starts a recording tied to the
/// tab and asks the page to send what its player appends.
#[tauri::command]
pub fn mse_record_start(app: AppHandle, state: State<'_, AppState>, tab: String, mse_url: String, title: String, page_url: String) -> CmdResult<JobInfo> {
    if !browser::is_browser_label(&tab) {
        return Err("No such tab".into());
    }
    let webview = app.get_webview(&tab).ok_or("The page was closed. Open it again and pick the video.")?;
    let mse_url = detect::clean_blob_url(&mse_url).ok_or("This video can't be recorded")?;
    let title: String = title.trim().chars().take(300).collect();
    let page = detect::clean_url(&page_url).map(|u| u.to_string()).unwrap_or_default();

    let id = uuid::Uuid::new_v4().to_string();
    let request = DownloadRequest {
        url: page,
        title: Some(if title.is_empty() { "Recording from the player".into() } else { title.clone() }),
        quality: Some("best".into()),
        ..Default::default()
    };
    let mut info = JobInfo::new(&id, &request, "best");
    info.player = true;
    info.status = jobs::JobStatus::Downloading;
    info.stage = Some("Recording from the player".into());
    info.recording_since = Some(crate::state::now_ms());

    let dir = std::path::PathBuf::from(state.settings().download_dir);
    let token = state.recorders.begin(&id, &tab, &dir, &title)?;
    state.jobs.locked().insert(id.clone(), crate::state::Job { info: info.clone(), cancel: None, pid: None });
    jobs::emit(&app, &info);
    history::save(&app);
    log::info!("job {id}: recording from the player in tab {tab}");

    let js = format!(
        "window.__tdlRecord && window.__tdlRecord({}, {})",
        serde_json::to_string(&token).map_err(|e| e.to_string())?,
        serde_json::to_string(&mse_url).map_err(|e| e.to_string())?
    );
    if let Err(e) = webview.eval(&js) {
        state.recorders.discard(&token);
        let msg = format!("Could not reach the page: {e}");
        jobs::set(&app, &id, |j| j.fail(&msg));
        return Err(msg);
    }
    Ok(info)
}

/// One appended buffer, as raw bytes. Headers: `Tdl-Token`, `Tdl-Track`
/// (0, 1...), `Tdl-Kind` ("init" or "media"), `Tdl-Mime` with an init.
// Off the main thread: it writes to disk (up to 8 MB per call).
#[tauri::command(async)]
pub fn mse_chunk(app: AppHandle, webview: Webview, state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> CmdResult<()> {
    from_browser(&webview)?;
    let token = header(&request, "tdl-token").ok_or("not allowed")?;
    let track: usize = header(&request, "tdl-track").and_then(|v| v.parse().ok()).filter(|t| *t < 64).ok_or("bad track")?;
    let kind = match header(&request, "tdl-kind") {
        Some("init") => crate::mserec::ChunkKind::Init,
        Some("media") => crate::mserec::ChunkKind::Media,
        _ => return Err("bad kind".into()),
    };
    let data = body_bytes(&request, crate::mserec::MAX_CHUNK)?;
    match state.recorders.chunk(webview.label(), token, track, kind, header(&request, "tdl-mime"), &data) {
        Ok(p) => {
            jobs::set(&app, &p.job_id, |j| j.downloaded_bytes = Some(p.total));
            Ok(())
        }
        Err(Some(f)) => {
            log::warn!("job {}: recording refused: {}", f.job_id, f.reason);
            jobs::set(&app, &f.job_id, |j| j.fail(&f.reason));
            Err("refused".into())
        }
        Err(None) => Err("not allowed".into()),
    }
}

/// The page ended the recording: "ended" (the player reached the end of
/// the stream), "stopped" (the user stopped it), or "drm" (the video uses
/// EME, so nothing is kept).
// Off the main thread: it writes to disk (up to 8 MB per call).
#[tauri::command(async)]
pub fn mse_end(app: AppHandle, webview: Webview, state: State<'_, AppState>, token: String, reason: String) -> CmdResult<()> {
    from_browser(&webview)?;
    let rec = state.recorders.take(Some(webview.label()), &token).ok_or("not allowed")?;
    if reason == "drm" {
        let _ = std::fs::remove_dir_all(&rec.work);
        jobs::set(&app, &rec.job_id, |j| j.fail(crate::mserec::DRM_REASON));
        return Ok(());
    }
    save_player_recording(&app, rec);
    Ok(())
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
    // A page can call this in a loop: each tab gets a burst, then a rate.
    static REPORTS: std::sync::LazyLock<std::sync::Mutex<detect::ReportLimiter>> = std::sync::LazyLock::new(Default::default);
    if !REPORTS.locked().allow(webview.label(), std::time::Instant::now()) {
        return Ok(());
    }
    let (mut page_url, page_title) = browser::page_of(&app, webview.label());
    if page_url.is_empty() {
        page_url = webview.url().map(|u| u.to_string()).unwrap_or_default();
    }

    match report.kind.as_str() {
        "stream" | "element" => {
            let added = detect::record(&mut state.detected.locked(), &report, &page_url, &page_title);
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
            // A page can send this itself, with no click (the shortcut and the
            // button only react to real input, but a page can call the command
            // directly). So: only from the page on screen, at most one every
            // two seconds per tab, and the app comes forward only when the user
            // is in that page's window.
            if !browser::is_active(&app, webview.label()) {
                return Ok(());
            }
            static LIMITER: std::sync::LazyLock<std::sync::Mutex<detect::PickLimiter>> = std::sync::LazyLock::new(Default::default);
            if !LIMITER.lock().unwrap_or_else(std::sync::PoisonError::into_inner).allow(webview.label(), std::time::Instant::now()) {
                log::info!("ignored a repeated pick from {}", webview.label());
                return Ok(());
            }
            // Record the clicked element's own URL first, if it is a real file.
            let _ = detect::record(
                &mut state.detected.locked(),
                &MediaReport { kind: "element".into(), ..report_clone(&report) },
                &page_url,
                &page_title,
            );
            let mut picked = detect::picked(&state.detected.locked(), &report, &page_url, &page_title);
            picked.tab = Some(webview.label().to_string());
            let _ = app.emit_to("main", "media-picked", picked);
            if webview.window().is_focused().unwrap_or(false) {
                browser::focus_main(&app);
            }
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
    MediaReport { candidates: None, ..r.clone() }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageConfig {
    pub css: Option<String>,
    pub overlay: bool,
    /// "en" or "ja", for the overlay button.
    pub lang: &'static str,
}

#[tauri::command]
pub fn page_config(webview: Webview, state: State<'_, AppState>, frame_url: Option<String>) -> CmdResult<PageConfig> {
    from_browser(&webview)?;
    // An embedded frame asks (through the top frame) for its own address's
    // element-hiding rules; the filter lists are public, so any is fine.
    let url = frame_url
        .as_deref()
        .and_then(detect::clean_url)
        .map(|u| u.to_string())
        .unwrap_or_else(|| webview.url().map(|u| u.to_string()).unwrap_or_default());
    Ok(PageConfig {
        css: state.blocker.cosmetic_css(&url),
        overlay: state.settings().show_overlay,
        lang: if state.japanese() { "ja" } else { "en" },
    })
}
