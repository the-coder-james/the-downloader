// Every app command is listed here. Because an app ACL manifest exists, Tauri
// refuses any command that a capability does not grant explicitly. That keeps
// the built-in browser (which loads untrusted remote pages) limited to the
// two commands granted in capabilities/browser.json.
const COMMANDS: &[&str] = &[
    // main window
    "get_settings",
    "save_settings",
    "tool_status",
    "probe",
    "start_download",
    "start_downloads",
    "retry_download",
    "cancel_download",
    "stop_recording",
    "blob_save",
    "mse_record_start",
    "set_ui_language",
    "thumbnail",
    "crash_reports",
    "report_ui_crash",
    "open_crash_folder",
    "companion_status",
    "companion_connect",
    "companion_disconnect",
    "companion_show_extension",
    "safe_browsing_set_key",
    "safe_browsing_clear_key",
    "safe_browsing_status",
    "remove_job",
    "list_jobs",
    "clear_finished",
    "open_file",
    "reveal_file",
    "install_tool",
    "check_tool_updates",
    "remove_tool",
    "diagnostics",
    "open_logs",
    "browser_state",
    "browser_open",
    "browser_navigate",
    "browser_new_tab",
    "browser_select_tab",
    "browser_close_tab",
    "browser_history",
    "browser_reload",
    "browser_close",
    "browser_set_layout",
    "browser_zoom",
    "browser_open_external",
    "places_list",
    "places_suggest",
    "bookmark_add",
    "bookmark_remove",
    "history_remove",
    "history_clear",
    "list_detected",
    "clear_detected",
    "blocker_status",
    "update_filter_lists",
    // browser window (remote pages)
    "report_media",
    "blob_chunk",
    "blob_done",
    "mse_chunk",
    "mse_end",
    "page_config",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
