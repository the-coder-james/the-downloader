//! Download history, saved as JSON so the Downloads list survives a restart.

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use crate::jobs::{JobInfo, JobStatus};
use crate::state::AppState;
use crate::state::Recover;

const MAX_ENTRIES: usize = 500;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("history.json"))
}

/// Loads saved jobs. Anything that was still running when the app stopped is
/// marked as interrupted, so it can be retried.
pub fn load(app: &AppHandle) -> Vec<JobInfo> {
    path(app).map(|p| load_from(&p, crate::state::now_ms())).unwrap_or_default()
}

/// `load` for a file, at time `now`.
fn load_from(file: &std::path::Path, now: u64) -> Vec<JobInfo> {
    let Some(text) = std::fs::read_to_string(file).ok() else { return vec![] };
    let mut jobs: Vec<JobInfo> = serde_json::from_str(&text).unwrap_or_else(|e| {
        log::warn!("history.json could not be read, starting empty: {e}");
        crate::files::keep_unreadable(file);
        vec![]
    });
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
        let map = state.jobs.locked();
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
    fn loading_marks_interrupted_downloads() {
        let path = std::env::temp_dir().join(format!("tdl-history-{}.json", uuid::Uuid::new_v4().simple()));
        let now = 1_900_000_000_000u64;
        let mut later = job(1, JobStatus::Queued);
        later.start_at = Some(now + 60_000);
        let mut missed = job(2, JobStatus::Queued);
        missed.start_at = Some(now - 60_000);
        let jobs = vec![later, missed, job(3, JobStatus::Downloading), job(4, JobStatus::Processing), job(5, JobStatus::Done), job(6, JobStatus::Cancelled)];
        write(&path, jobs).unwrap();
        let loaded = load_from(&path, now);
        let status = |id: &str| loaded.iter().find(|j| j.id == id).map(|j| (j.status.clone(), j.error.is_some())).unwrap();
        assert_eq!(status("job-1"), (JobStatus::Queued, false), "scheduled for later: keeps waiting");
        for id in ["job-2", "job-3", "job-4"] {
            assert_eq!(status(id), (JobStatus::Error, true), "{id} was interrupted");
        }
        let interrupted = loaded.iter().find(|j| j.id == "job-3").unwrap();
        assert_eq!(interrupted.finished_at, Some(interrupted.created_at));
        assert_eq!(status("job-5"), (JobStatus::Done, false));
        assert_eq!(status("job-6"), (JobStatus::Cancelled, false));
        // A missing file is an empty list; an unreadable one is kept aside.
        assert!(load_from(&path.with_extension("missing"), now).is_empty());
        std::fs::write(&path, "[{ broken").unwrap();
        assert!(load_from(&path, now).is_empty());
        let mut bad = path.clone().into_os_string();
        bad.push(".bad");
        assert!(std::path::Path::new(&bad).exists());
        let _ = std::fs::remove_file(bad);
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
