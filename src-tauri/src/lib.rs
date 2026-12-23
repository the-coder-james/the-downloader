mod blocker;
mod browser;
mod commands;
mod cookies;
mod detect;
mod errors;
mod history;
mod jobs;
mod managed;
mod proxy;
mod settings;
mod state;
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

pub fn run() {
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
        .plugin(tauri_plugin_opener::init())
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
            let settings = settings::load(&handle);
            let filters_dir = app.path().app_data_dir()?.join("filters");
            let blocker = Arc::new(Blocker::new(
                filters_dir,
                settings.block_ads,
                settings.block_malware,
                settings.ad_allowlist.clone(),
            ));
            let proxy_port = tauri::async_runtime::block_on(proxy::start(blocker.clone()))?;

            let saved: HashMap<String, Job> = history::load(&handle)
                .into_iter()
                .map(|info| (info.id.clone(), Job { info, cancel: None }))
                .collect();
            app.manage(AppState {
                slots: Slots::new(settings.max_concurrent as usize),
                settings: RwLock::new(settings),
                jobs: Mutex::new(saved),
                detected: Mutex::new(Vec::new()),
                blocker: blocker.clone(),
                proxy_port,
                script_token: uuid::Uuid::new_v4().simple().to_string(),
                browser: Mutex::new(Default::default()),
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
                Some(url) => format!(
                    "index.html?view=browser&open={}&scenario={}",
                    url::form_urlencoded::byte_serialize(url.as_bytes()).collect::<String>(),
                    std::env::var("TDL_DEV_SCENARIO").unwrap_or_default()
                ),
                None => "index.html".into(),
            };
            window.add_child(
                tauri::webview::WebviewBuilder::new("main", tauri::WebviewUrl::App(start.into()))
                    .auto_resize()
                    .zoom_hotkeys_enabled(true),
                tauri::LogicalPosition::new(0.0, 0.0),
                size,
            )?;

            // Build the filter engines from disk, then refresh stale lists.
            let b = blocker.clone();
            tauri::async_runtime::spawn(async move {
                let loader = b.clone();
                let _ = tokio::task::spawn_blocking(move || loader.load()).await;
                if b.needs_update() {
                    let _ = b.update().await;
                }
            });

            // Tidy the tools folder, then keep the app's own yt-dlp current.
            let app_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                managed::cleanup(&app_handle);
                tokio::time::sleep(Duration::from_secs(15)).await;
                auto_update_ytdlp(&app_handle).await;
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
            // Closing the main window quits the app, browser included.
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::tool_status,
            commands::probe,
            commands::start_download,
            commands::retry_download,
            commands::cancel_download,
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
            commands::list_detected,
            commands::clear_detected,
            commands::blocker_status,
            commands::update_filter_lists,
            commands::report_media,
            commands::page_config,
        ])
        .run(tauri::generate_context!())
        .expect("error while running The Downloader");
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
        Ok(true) if state.slots.active() == 0 => {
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
