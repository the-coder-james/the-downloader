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
    let Some(file) = path(app) else { return vec![] };
    let Some(text) = std::fs::read_to_string(&file).ok() else { return vec![] };
    let mut jobs: Vec<JobInfo> = serde_json::from_str(&text).unwrap_or_else(|e| {
        log::warn!("history.json could not be read, starting empty: {e}");
        crate::files::keep_unreadable(&file);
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

/// Writes the current job list (newest first, capped). The list is read while
/// holding the write lock, so two saves at once can't write an older list last.
pub fn save(app: &AppHandle) {
    let Some(path) = path(app) else { return };
    let _guard = WRITE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let jobs: Vec<JobInfo> = {
        let state = app.state::<AppState>();
        let map = state.jobs.lock().unwrap();
        map.values().map(|j| j.info.clone()).collect()
    };
    if write(&path, jobs).is_err() {
        log::warn!("could not save download history");
    }
}

/// Newest first, at most MAX_ENTRIES; unfinished jobs (a download scheduled
/// for later) are always kept.
fn write(path: &std::path::Path, mut jobs: Vec<JobInfo>) -> std::io::Result<()> {
    jobs.sort_by_key(|j| (j.is_finished(), std::cmp::Reverse(j.created_at)));
    let unfinished = jobs.iter().filter(|j| !j.is_finished()).count();
    jobs.truncate(MAX_ENTRIES.max(unfinished));
    jobs.sort_by_key(|j| std::cmp::Reverse(j.created_at));
    let text = serde_json::to_string(&jobs).map_err(std::io::Error::other)?;
    crate::files::write_private(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::DownloadRequest;

    fn job(i: u64, status: JobStatus) -> JobInfo {
        let req: DownloadRequest = serde_json::from_value(serde_json::json!({ "url": format!("https://site.test/{i}") })).unwrap();
        let mut j = JobInfo::new(&format!("job-{i}"), &req, "best");
        j.created_at = i;
        j.status = status;
        j
    }

    #[test]
    fn the_cap_never_drops_unfinished_downloads() {
        let path = std::env::temp_dir().join(format!("tdl-history-{}.json", uuid::Uuid::new_v4().simple()));
        // One download scheduled long ago, then more finished ones than the cap.
        let mut jobs = vec![job(0, JobStatus::Queued)];
        jobs.extend((1..=MAX_ENTRIES as u64 + 10).map(|i| job(i, JobStatus::Done)));
        write(&path, jobs).unwrap();
        let saved: Vec<JobInfo> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.len(), MAX_ENTRIES);
        assert!(saved.iter().any(|j| j.id == "job-0"), "the scheduled download is kept");
        assert_eq!(saved[0].id, format!("job-{}", MAX_ENTRIES + 10), "newest first");
        let _ = std::fs::remove_file(path);
    }
}
