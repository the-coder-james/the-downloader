mod blocker;
mod browser;
mod commands;
mod cookies;
mod detect;
mod jobs;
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
use tokio::sync::Semaphore;

use crate::blocker::Blocker;
use crate::state::AppState;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = settings::load(&handle);
            let filters_dir = app.path().app_data_dir()?.join("filters");
            let blocker = Arc::new(Blocker::new(
                filters_dir,
                settings.block_ads,
                settings.block_malware,
                settings.ad_allowlist.clone(),
            ));
            let proxy_port = tauri::async_runtime::block_on(proxy::start(blocker.clone()))?;

            app.manage(AppState {
                download_slots: Arc::new(Semaphore::new(settings.max_concurrent as usize)),
                settings: RwLock::new(settings),
                jobs: Mutex::new(HashMap::new()),
                detected: Mutex::new(Vec::new()),
                blocker: blocker.clone(),
                proxy_port,
                script_token: uuid::Uuid::new_v4().simple().to_string(),
                page: RwLock::new(Default::default()),
            });

            // Build the filter engines from disk, then refresh stale lists.
            let b = blocker.clone();
            tauri::async_runtime::spawn(async move {
                let loader = b.clone();
                let _ = tokio::task::spawn_blocking(move || loader.load()).await;
                if b.needs_update() {
                    let _ = b.update().await;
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
            commands::cancel_download,
            commands::list_jobs,
            commands::clear_finished,
            commands::browser_open,
            commands::browser_navigate,
            commands::browser_history,
            commands::browser_reload,
            commands::browser_close,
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
