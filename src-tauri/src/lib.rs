mod appupdate;
mod blobsave;
mod cblock;
mod blocker;
mod browser;
mod clipboard;
mod commands;
mod companion;
mod crashlog;
mod cookies;
mod detect;
mod doh;
mod errors;
mod files;
mod history;
mod jobs;
mod managed;
mod mserec;
mod nre;
mod pagescript;
mod places;
mod proxy;
mod safebrowsing;
mod scriptlets;
mod settings;
mod state;
mod thumbs;
mod tools;
mod ytdlp;

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use tauri::{Emitter, Manager};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind};

use crate::blocker::Blocker;
use crate::managed::Tool;
use crate::state::{now_ms, AppState, Job, Slots};
use crate::state::Recover;

pub fn run() {
    // Crashes are saved as local reports (never sent).
    crashlog::install();
    // Started by a browser as the extension's connector: no window, one
    // message, then exit (companion.rs).
    let args: Vec<String> = std::env::args().collect();
    if companion::is_host_invocation(&args) {
        companion::run_host();
        return;
    }
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .targets([Target::new(TargetKind::Stdout), Target::new(TargetKind::LogDir { file_name: None })])
                .level(log::LevelFilter::Info)
                .level_for("reqwest", log::LevelFilter::Warn)
                .level_for("hyper", log::LevelFilter::Warn)
                .max_file_size(2_000_000)
                .rotation_strategy(RotationStrategy::KeepSome(3))
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        // Its link-click script would run in web tabs too, where opening is
        // denied: target=_blank links would break. The app opens links itself.
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let handle = app.handle().clone();
            log::info!(
                "starting The Downloader {} on {} {}",
                app.package_info().version,
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            if let Some(dir) = managed::bin_dir(&handle) {
                tools::init(dir);
            }
            // Cookie files left by a crash or a forced quit.
            cookies::sweep(&handle);
            let settings = settings::load(&handle);
            let settings_language = settings.language.clone();
            let filters_dir = app.path().app_data_dir()?.join("filters");
            let blocker = Arc::new(Blocker::new(
                filters_dir,
                settings.block_ads,
                settings.block_malware,
                settings.ad_allowlist.clone(),
            ));
            blocker.set_extra_lists(&settings.extra_lists);
            let resolver = Arc::new(doh::Resolver::default());
            resolver.set_provider(&settings.dns_over_https);
            let local_access = Arc::new(proxy::LocalAccess::default());
            let proxy_port = tauri::async_runtime::block_on(proxy::start(blocker.clone(), resolver.clone(), local_access.clone()))?;

            let saved: HashMap<String, Job> = history::load(&handle)
                .into_iter()
                .map(|info| (info.id.clone(), Job { info, cancel: None, pid: None }))
                .collect();
            let settings_scriptlets = settings.scriptlets;
            app.manage(AppState {
                slots: Slots::new(settings.max_concurrent as usize),
                settings: RwLock::new(settings),
                jobs: Mutex::new(saved),
                detected: Mutex::new(Vec::new()),
                blocker: blocker.clone(),
                proxy_port,
                script_token: uuid::Uuid::new_v4().simple().to_string(),
                browser: Mutex::new(Default::default()),
                blob_saves: Default::default(),
                recorders: Default::default(),
                doh: resolver,
                safe_browsing: Default::default(),
                local_access,
                app_update: Default::default(),
                ui_language: RwLock::new(if settings_language == "ja" { "ja".into() } else { "en".into() }),
                places: places::Places::load(app.path().app_data_dir().ok().map(|d| d.join("places.json"))),
            });

            // The main window is a plain window holding the UI webview, so the
            // browser tabs can be added to it as child webviews.
            let window = tauri::window::WindowBuilder::new(app, "main")
                .title("The Downloader")
                .inner_size(1180.0, 760.0)
                .min_inner_size(900.0, 600.0)
                .build()?;
            let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
            // Debug builds only: TDL_DEV_OPEN=<url> starts on the Browser view with that page.
            // TDL_DEV_SCENARIO=tabs runs a scripted tab test (src/dev/scenario.ts).
            let start = match std::env::var("TDL_DEV_OPEN").ok().filter(|_| cfg!(debug_assertions)) {
                // TDL_DEV_DIR: where a scenario may save downloads.
                Some(url) => {
                    let enc = |s: String| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
                    format!(
                        "index.html?view=browser&open={}&scenario={}&dir={}&arg={}",
                        enc(url),
                        enc(std::env::var("TDL_DEV_SCENARIO").unwrap_or_default()),
                        enc(std::env::var("TDL_DEV_DIR").unwrap_or_default()),
                        enc(std::env::var("TDL_DEV_ARG").unwrap_or_default())
                    )
                }
                None => "index.html".into(),
            };
            window.add_child(
                tauri::webview::WebviewBuilder::new("main", tauri::WebviewUrl::App(start.into()))
                    .auto_resize()
                    .zoom_hotkeys_enabled(true),
                tauri::LogicalPosition::new(0.0, 0.0),
                size,
            )?;

            if settings_scriptlets {
                commands::set_up_scriptlets(&handle, true);
            }

            // Downloads scheduled for later, saved before the app quit.
            let scheduled: Vec<String> = app
                .state::<AppState>()
                .jobs
                .lock()
                .unwrap()
                .values()
                .filter(|j| !j.info.is_finished() && j.info.start_at.is_some())
                .map(|j| j.info.id.clone())
                .collect();
            for id in scheduled {
                jobs::resume_scheduled(&handle, &id);
            }

            // The browser extension's connector talks to this (companion.rs).
            if let Ok(dir) = app.path().app_data_dir() {
                let app_handle = handle.clone();
                let version = app.package_info().version.to_string();
                // Registrations that name another copy of the app (it moved,
                // or an AppImage mount changed): point them here. Release
                // builds only, so a development build never takes over the
                // installed app's registrations.
                if !cfg!(debug_assertions) {
                    let refresh_dir = dir.clone();
                    std::thread::spawn(move || companion::refresh(&refresh_dir));
                }
                let started = tauri::async_runtime::block_on(companion::serve(dir, version, move |req| {
                    commands::from_extension(&app_handle, req)
                }));
                if let Err(e) = started {
                    log::warn!("the browser extension connector could not start: {e}");
                }
            }

            // Build the filter engines from disk, then refresh stale lists.
            // The web engine's content blocker (full addresses, macOS) is
            // rebuilt from the same lists.
            let b = blocker.clone();
            let app_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let loader = b.clone();
                let _ = tokio::task::spawn_blocking(move || loader.load()).await;
                cblock::rebuild(&app_handle);
                if (b.needs_update() || b.missing_lists()) && b.update().await.is_ok() {
                    cblock::rebuild(&app_handle);
                }
            });

            // Tidy the tools folder, then keep the app's own yt-dlp current.
            let app_handle = handle.clone();
            let downloads = std::path::PathBuf::from(app.state::<AppState>().settings().download_dir);
            tauri::async_runtime::spawn(async move {
                managed::cleanup(&app_handle);
                // Leftovers of transfers or recordings from the last run.
                let n = mserec::cleanup_leftovers(&downloads);
                if n > 0 {
                    log::info!("removed {n} unfinished transfer(s) from the last run");
                }
                tokio::time::sleep(Duration::from_secs(15)).await;
                auto_update_ytdlp(&app_handle).await;
            });

            // Is a newer version of the app published? Only a notice (ADR-0018).
            appupdate::watch(handle.clone());

            // Write bookmark and history changes a moment after they happen.
            let app_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    let places = app_handle.clone();
                    let _ = tokio::task::spawn_blocking(move || places.state::<AppState>().places.save_if_dirty()).await;
                }
            });

            // Drop blob transfers whose page stopped sending.
            let app_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    for f in app_handle.state::<AppState>().blob_saves.sweep(blobsave::IDLE_LIMIT) {
                        // Finishing the job saves the history.
                        jobs::set(&app_handle, &f.job_id, |j| j.fail(&f.reason));
                    }
                    // A recording whose tab was closed: save what it has.
                    let state = app_handle.state::<AppState>();
                    for token in state.recorders.orphans(|tab| app_handle.get_webview(tab).is_some()) {
                        if let Some(rec) = state.recorders.take(None, &token) {
                            commands::save_player_recording(&app_handle, rec);
                        }
                    }
                }
            });

            // Tell the UI about blocker changes, at most once a second.
            let b = blocker;
            let app_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut seen = u64::MAX;
                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    let rev = b.revision.load(Ordering::Relaxed);
                    if rev != seen {
                        seen = rev;
                        let _ = app_handle.emit_to("main", "blocker-status", b.status());
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                // Closing the main window quits the app, browser included.
                tauri::WindowEvent::CloseRequested { .. } => window.app_handle().exit(0),
                // Coming back to the app: offer a copied video link (opt-in).
                // Off the main thread: on Linux a read waits on the app that owns the copy.
                tauri::WindowEvent::Focused(true) => {
                    let app = window.app_handle().clone();
                    tauri::async_runtime::spawn_blocking(move || clipboard::check(&app));
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::tool_status,
            commands::probe,
            commands::start_download,
            commands::start_downloads,
            commands::retry_download,
            commands::cancel_download,
            commands::stop_recording,
            commands::blob_save,
            commands::blob_chunk,
            commands::blob_done,
            commands::mse_record_start,
            commands::set_ui_language,
            commands::thumbnail,
            commands::crash_reports,
            commands::app_update_status,
            commands::check_app_update,
            commands::open_app_update,
            commands::report_ui_crash,
            commands::open_crash_folder,
            commands::companion_status,
            commands::companion_connect,
            commands::companion_disconnect,
            commands::companion_show_extension,
            commands::safe_browsing_set_key,
            commands::safe_browsing_clear_key,
            commands::safe_browsing_status,
            commands::mse_chunk,
            commands::mse_end,
            commands::remove_job,
            commands::list_jobs,
            commands::clear_finished,
            commands::open_file,
            commands::reveal_file,
            commands::install_tool,
            commands::check_tool_updates,
            commands::remove_tool,
            commands::diagnostics,
            commands::open_logs,
            commands::browser_state,
            commands::browser_open,
            commands::browser_navigate,
            commands::browser_new_tab,
            commands::browser_select_tab,
            commands::browser_close_tab,
            commands::browser_history,
            commands::browser_reload,
            commands::browser_close,
            commands::browser_set_layout,
            commands::browser_zoom,
            commands::browser_open_external,
            commands::places_list,
            commands::places_suggest,
            commands::bookmark_add,
            commands::bookmark_remove,
            commands::history_remove,
            commands::history_clear,
            commands::list_detected,
            commands::clear_detected,
            commands::blocker_status,
            commands::update_filter_lists,
            commands::report_media,
            commands::page_config,
        ])
        .build(tauri::generate_context!())
        .expect("error while building The Downloader")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    state.places.save_if_dirty();
                    if let Ok(dir) = app.path().app_data_dir() {
                        companion::stop(&dir);
                    }
                    // Don't leave yt-dlp or its ffmpeg running (live recordings never end).
                    for pid in state.jobs.locked().values().filter_map(|j| j.pid) {
                        tools::kill_tree(pid);
                    }
                    // Then the cookie files of those downloads (their guards never drop).
                    cookies::sweep(app);
                }
            }
        });
}

/// Weekly: if the app installed yt-dlp itself, check for a new release and
/// install it, unless downloads are running (they use the current binary).
async fn auto_update_ytdlp(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    if !state.settings().auto_update_tools {
        return;
    }
    let Some(entry) = managed::entry(app, Tool::YtDlp) else { return };
    let due = now_ms().saturating_sub(entry.checked_at) > managed::YTDLP_CHECK_EVERY.as_millis() as u64;
    if !due {
        return;
    }
    match managed::check_update(app, Tool::YtDlp).await {
        Ok(true) => {
            // Only when no download runs, and none starts until it is replaced.
            let Some(_hold) = state.slots.hold_if_idle() else { return };
            log::info!("a new yt-dlp is out; updating");
            if let Ok(version) = managed::install(app, Tool::YtDlp).await {
                let _ = app.emit_to(
                    "main",
                    "tool-updated",
                    serde_json::json!({ "name": "yt-dlp", "version": version }),
                );
            }
        }
        Ok(_) => {}
        Err(e) => log::warn!("yt-dlp update check failed: {e}"),
    }
}
