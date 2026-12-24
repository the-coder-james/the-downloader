//! Download history, saved as JSON so the Downloads list survives a restart.

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use crate::jobs::{JobInfo, JobStatus};
use crate::state::AppState;

const MAX_ENTRIES: usize = 500;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("history.json"))
}

/// Loads saved jobs. Anything that was still running when the app stopped is
/// marked as interrupted, so it can be retried.
pub fn load(app: &AppHandle) -> Vec<JobInfo> {
    let Some(text) = path(app).and_then(|p| std::fs::read_to_string(p).ok()) else { return vec![] };
    let mut jobs: Vec<JobInfo> = serde_json::from_str(&text).unwrap_or_else(|e| {
        log::warn!("history.json could not be read, starting empty: {e}");
        vec![]
    });
    let now = crate::state::now_ms();
    for j in &mut jobs {
        // A download scheduled for later keeps waiting (lib.rs starts it again).
        let scheduled = j.status == JobStatus::Queued && j.start_at.is_some_and(|t| t > now);
        if !j.is_finished() && !scheduled {
            j.status = JobStatus::Error;
            j.error = Some("Stopped when the app closed. Retry to start it again.".into());
            j.speed = None;
            j.eta = None;
            j.finished_at = Some(j.created_at);
        }
    }
    jobs
}

/// Writes the current job list (newest first, capped).
pub fn save(app: &AppHandle) {
    let Some(path) = path(app) else { return };
    let mut jobs: Vec<JobInfo> = {
        let state = app.state::<AppState>();
        let map = state.jobs.lock().unwrap();
        map.values().map(|j| j.info.clone()).collect()
    };
    jobs.sort_by_key(|j| std::cmp::Reverse(j.created_at));
    jobs.truncate(MAX_ENTRIES);
    let Ok(text) = serde_json::to_string(&jobs) else { return };
    let _guard = WRITE_LOCK.lock().unwrap();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).is_err() {
        log::warn!("could not save download history");
    }
}
