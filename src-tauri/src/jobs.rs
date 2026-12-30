//! Download jobs: one yt-dlp process each, with progress parsed from a
//! machine-readable progress template.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{mpsc, oneshot};

use crate::state::{now_ms, AppState, Job, Stop};
use crate::{cookies, detect, errors, history, tools, ytdlp};
use crate::settings::Settings;
use crate::state::Recover;

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub url: String,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub referer: Option<String>,
    /// An exact yt-dlp format id from a probe. Overrides `quality`.
    pub format_id: Option<String>,
    /// True when `format_id` is video without sound, so the best audio is added.
    pub format_needs_audio: Option<bool>,
    /// "best", "1080", ..., or "audio". Defaults to the setting.
    pub quality: Option<String>,
    /// Subtitle languages to save (codes from the probe). Normal subtitles
    /// are preferred; automatic captions are used when a language has none.
    #[serde(default)]
    pub subtitles: Vec<String>,
    /// Audio track language (a code from the probe), when a video has several.
    #[serde(default)]
    pub audio_language: Option<String>,
    /// A folder inside the download folder (one name, no path), e.g. a playlist's title.
    #[serde(default)]
    pub subfolder: Option<String>,
    /// A live stream from its beginning (`--live-from-start`), where the site supports it.
    #[serde(default)]
    pub live_from_start: bool,
    /// "nre" to use the optional N_m3u8DL-RE engine; otherwise yt-dlp.
    #[serde(default)]
    pub engine: Option<String>,
    /// Keep only this part of the video, in seconds from the start.
    #[serde(default)]
    pub trim_start: Option<f64>,
    #[serde(default)]
    pub trim_end: Option<f64>,
    /// "prefer-h264" or "convert-h264": for players that need H.264/AAC.
    #[serde(default)]
    pub compat: Option<String>,
    /// Cut the part to keep exactly (re-encodes around the cuts) instead of
    /// at the nearest keyframes, which can leave a short part empty.
    #[serde(default)]
    pub exact_cut: bool,
    /// Wait until this time (ms since 1970) before starting.
    #[serde(default)]
    pub start_at: Option<u64>,
}

/// Turns a playlist title into a safe folder name: one path component, no
/// characters Windows refuses, no leading/trailing dots or spaces. None when
/// nothing usable is left.
pub fn folder_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .take(120)
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() || windows_device_name(trimmed) {
        return None;
    }
    Some(trimmed.to_string())
}

/// A name Windows treats as a device, also with an extension ("NUL.txt"):
/// files there would go to the device, not into a folder.
fn windows_device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    // COM0–COM9 and LPT0–LPT9, also with a superscript ¹, ² or ³.
    let rest = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT"));
    matches!(rest, Some(d) if d.chars().count() == 1 && d.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Downloading,
    Processing,
    Done,
    Error,
    Cancelled,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub id: String,
    /// Goes up with every change. Updates can reach the UI out of order (they
    /// are sent after the job list is unlocked), so it keeps the highest.
    /// Not read back from the history file: the counter restarts with the app.
    #[serde(default, skip_deserializing)]
    pub rev: u64,
    pub url: String,
    /// Kept so Retry repeats exactly the same download.
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub format_id: Option<String>,
    #[serde(default)]
    pub format_needs_audio: Option<bool>,
    #[serde(default)]
    pub subtitles: Vec<String>,
    #[serde(default)]
    pub audio_language: Option<String>,
    #[serde(default)]
    pub subfolder: Option<String>,
    #[serde(default)]
    pub live_from_start: bool,
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub trim_start: Option<f64>,
    #[serde(default)]
    pub trim_end: Option<f64>,
    #[serde(default)]
    pub compat: Option<String>,
    #[serde(default)]
    pub exact_cut: bool,
    #[serde(default)]
    pub start_at: Option<u64>,
    /// A live stream: recorded until stopped.
    #[serde(default)]
    pub live: bool,
    /// When recording started (live streams).
    #[serde(default)]
    pub recording_since: Option<u64>,
    /// Saved from a page's in-memory file (blobsave.rs): can't be retried.
    #[serde(default)]
    pub blob: bool,
    /// Recorded from the player (mserec.rs): can't be retried.
    #[serde(default)]
    pub player: bool,
    pub title: String,
    pub thumbnail: Option<String>,
    pub quality: String,
    pub status: JobStatus,
    pub progress: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed: Option<f64>,
    pub eta: Option<u64>,
    /// 1 while fetching the first stream, 2 for the second (e.g. audio).
    pub part: u32,
    pub stage: Option<String>,
    pub file_path: Option<String>,
    /// Advice when the error is a known one, otherwise yt-dlp's own text.
    pub error: Option<String>,
    /// yt-dlp's original error text, when `error` is advice.
    #[serde(default)]
    pub error_detail: Option<String>,
    pub created_at: u64,
    pub finished_at: Option<u64>,
}

impl JobInfo {
    pub fn new(id: &str, req: &DownloadRequest, quality: &str) -> Self {
        Self {
            id: id.to_string(),
            rev: next_rev(),
            url: req.url.clone(),
            referer: req.referer.clone(),
            format_id: req.format_id.clone(),
            format_needs_audio: req.format_needs_audio,
            subtitles: req.subtitles.clone(),
            audio_language: req.audio_language.clone(),
            subfolder: req.subfolder.clone(),
            live_from_start: req.live_from_start,
            engine: req.engine.clone(),
            trim_start: req.trim_start,
            trim_end: req.trim_end,
            compat: req.compat.clone(),
            exact_cut: req.exact_cut,
            start_at: req.start_at,
            live: false,
            recording_since: None,
            blob: false,
            player: false,
            title: req.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| req.url.clone()),
            thumbnail: req.thumbnail.clone(),
            quality: quality.to_string(),
            status: JobStatus::Queued,
            progress: 0.0,
            downloaded_bytes: None,
            total_bytes: None,
            speed: None,
            eta: None,
            part: 0,
            stage: None,
            file_path: None,
            error: None,
            error_detail: None,
            created_at: now_ms(),
            finished_at: None,
        }
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.status, JobStatus::Done | JobStatus::Error | JobStatus::Cancelled)
    }

    /// The request that repeats this download.
    pub fn request(&self) -> DownloadRequest {
        DownloadRequest {
            url: self.url.clone(),
            title: Some(self.title.clone()).filter(|t| t != &self.url),
            thumbnail: self.thumbnail.clone(),
            referer: self.referer.clone(),
            format_id: self.format_id.clone(),
            format_needs_audio: self.format_needs_audio,
            quality: Some(self.quality.clone()),
            subtitles: self.subtitles.clone(),
            audio_language: self.audio_language.clone(),
            subfolder: self.subfolder.clone(),
            live_from_start: self.live_from_start,
            engine: self.engine.clone(),
            trim_start: self.trim_start,
            trim_end: self.trim_end,
            compat: self.compat.clone(),
            exact_cut: self.exact_cut,
            // A retry starts now.
            start_at: None,
        }
    }

    pub(crate) fn fail(&mut self, raw: &str) {
        let raw = errors::clean(raw);
        match errors::explain(&raw) {
            Some(advice) => {
                self.error = Some(advice.to_string());
                self.error_detail = Some(raw);
            }
            None => {
                self.error = Some(raw);
                self.error_detail = None;
            }
        }
        self.status = JobStatus::Error;
        self.finished_at = Some(now_ms());
    }
}

fn host(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

/// Validates a request, adds the job and starts it. Shared by Download and Retry.
pub fn start(app: &AppHandle, request: DownloadRequest) -> Result<JobInfo, String> {
    let info = add(app, request)?;
    history::save(app);
    Ok(info)
}

/// Several at once (a playlist): the history is written once at the end.
/// Returns the jobs that were added; invalid requests are skipped.
pub fn start_many(app: &AppHandle, requests: Vec<DownloadRequest>) -> Vec<JobInfo> {
    let added: Vec<JobInfo> = requests.into_iter().filter_map(|r| add(app, r).ok()).collect();
    history::save(app);
    added
}

fn add(app: &AppHandle, request: DownloadRequest) -> Result<JobInfo, String> {
    let state = app.state::<AppState>();
    let url = detect::clean_url(&request.url).ok_or("Only http:// and https:// addresses can be downloaded")?;
    let mut request = request;
    request.url = url.to_string();
    request.referer = request.referer.as_deref().and_then(detect::clean_url).map(|u| u.to_string());
    request.title = request.title.map(|t| t.chars().take(300).collect());
    request.thumbnail = request.thumbnail.as_deref().and_then(detect::clean_url).map(|u| u.to_string());
    request.subfolder = request.subfolder.as_deref().and_then(folder_name);
    request.engine = request.engine.filter(|e| e == "nre");
    request.compat = request.compat.filter(|c| matches!(c.as_str(), "prefer-h264" | "convert-h264"));
    check_times(&request, now_ms())?;
    if let Some(q) = &request.quality {
        if !crate::settings::QUALITIES.contains(&q.as_str()) {
            request.quality = None;
        }
    }

    let quality = request.quality.clone().unwrap_or_else(|| state.settings().default_quality);
    let id = uuid::Uuid::new_v4().to_string();
    let info = JobInfo::new(&id, &request, &quality);
    let (tx, rx) = oneshot::channel();
    state.jobs.locked().insert(id.clone(), Job { info: info.clone(), cancel: Some(tx), pid: None });
    log::info!("job {id} queued ({}, {quality})", host(&request.url));
    emit(app, &info);
    spawn_run(app, id, request, rx);
    Ok(info)
}

pub const CRASHED: &str = "The download stopped because of an error in the app. Retry to start it again.";

/// Runs a job's task and makes sure the job ends in a final state even if
/// the task panics, so it can still be retried or removed.
fn spawn_run(app: &AppHandle, id: String, request: DownloadRequest, rx: oneshot::Receiver<Stop>) {
    let task = tauri::async_runtime::spawn(run(app.clone(), id.clone(), request, rx));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let crashed = task.await.is_err();
        let unfinished = {
            let state = app.state::<AppState>();
            let jobs = state.jobs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            jobs.get(&id).is_some_and(|j| !j.info.is_finished())
        };
        if crashed || unfinished {
            log::error!("job {id} ended without a result (task {})", if crashed { "panicked" } else { "returned early" });
            clear_pid(&app, &id);
            set(&app, &id, |j| j.fail(CRASHED));
        }
    });
}

/// Downloads can start at most this far ahead.
pub const MAX_SCHEDULE_MS: u64 = 30 * 24 * 3600 * 1000;

/// Refuses times the download can't honour, rather than ignoring them (which
/// would start a download scheduled for later right away).
fn check_times(r: &DownloadRequest, now: u64) -> Result<(), String> {
    let ok_time = |t: f64| t.is_finite() && (0.0..7.0 * 24.0 * 3600.0).contains(&t);
    if r.trim_start.is_some_and(|t| !ok_time(t)) || r.trim_end.is_some_and(|t| !ok_time(t)) {
        return Err("The part to keep must be within the video".into());
    }
    if let (Some(a), Some(b)) = (r.trim_start, r.trim_end) {
        if b <= a {
            return Err("The end of the part to keep must come after its start".into());
        }
    }
    match r.start_at {
        Some(t) if t <= now => Err("The start time has passed. Choose a later time, or start it now.".into()),
        Some(t) if t > now + MAX_SCHEDULE_MS => Err("Downloads can be scheduled at most 30 days ahead.".into()),
        _ => Ok(()),
    }
}

/// What a download keeps between yt-dlp's output lines.
#[derive(Default)]
struct Lines {
    /// yt-dlp fetches video and audio as separate streams, one after the other.
    parts_done: u32,
    in_part: bool,
    last_error: Option<String>,
    /// The last lines that weren't ours, for an error without "ERROR:".
    tail: Vec<String>,
    /// Where yt-dlp writes (live recordings are kept from its .part file).
    dest: Option<PathBuf>,
}

/// What a line changed, for sending the job to the UI.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Seen {
    Nothing,
    /// Progress: sent at most every 200 ms, unless `now` (a part began or ended).
    Progress { now: bool },
    /// Anything else about the job: sent right away.
    Changed,
    /// A saved-file path outside the download folder: ignored.
    Refused,
}

/// Applies one line of yt-dlp's output (already passed through `ours`) to
/// the job. Kept apart from the process plumbing so it can be tested with
/// scripted output.
fn read_line(st: &mut Lines, j: &mut JobInfo, line: &str, is_err: bool, out_dir: &Path, now: u64) -> Seen {
    if let Some(p) = parse_progress(line).filter(|p| !p.subtitle) {
        let finished = p.status == "finished";
        let mut force = false;
        if finished && st.in_part {
            st.parts_done += 1;
            st.in_part = false;
            force = true;
        } else if !finished && !st.in_part {
            st.in_part = true;
            force = true;
        }
        // A step yt-dlp ran before or between downloads (converting
        // subtitles, fixing a part) said "processing": downloading again.
        if j.status == JobStatus::Processing && !finished {
            j.status = JobStatus::Downloading;
            j.stage = None;
            force = true;
        }
        if j.status == JobStatus::Downloading {
            j.part = if finished { st.parts_done.max(1) } else { st.parts_done + 1 };
            j.progress = if finished { 100.0 } else { p.percent().unwrap_or(j.progress) };
            j.downloaded_bytes = p.downloaded;
            j.total_bytes = p.total;
            j.speed = p.speed;
            j.eta = p.eta;
        }
        return Seen::Progress { now: force };
    }
    if let Some(pp) = line.strip_prefix("TDLPP|") {
        j.status = JobStatus::Processing;
        j.stage = Some(ytdlp::describe_postprocessor(pp.split('|').nth(1).unwrap_or("")));
        j.speed = None;
        j.eta = None;
        return Seen::Changed;
    }
    if let Some(title) = line.strip_prefix("TDLTITLE:") {
        let title = json_text(title).map(|t| t.trim().to_string()).unwrap_or_default();
        if j.title == j.url && !title.is_empty() && title != "NA" {
            j.title = title.chars().take(300).collect();
            return Seen::Changed;
        }
        return Seen::Nothing;
    }
    if line.trim() == "TDLLIVE:True" {
        j.live = true;
        j.recording_since.get_or_insert(now);
        j.stage = Some("Recording".into());
        return Seen::Changed;
    }
    if let Some(path) = line.strip_prefix("TDLDEST:") {
        if let Some(p) = json_text(path).map(PathBuf::from).filter(|p| within(out_dir, p)) {
            st.dest = Some(p);
        }
        return Seen::Nothing;
    }
    if let Some(path) = line.strip_prefix("TDLFILE:") {
        return match json_text(path).filter(|p| within(out_dir, Path::new(p))) {
            Some(path) => {
                j.file_path = Some(path);
                Seen::Changed
            }
            None => Seen::Refused,
        };
    }
    if is_err && line.starts_with("ERROR:") {
        st.last_error = Some(line.trim_start_matches("ERROR:").trim().to_string());
    } else if !line.trim().is_empty() {
        st.tail.push(line.to_string());
        if st.tail.len() > 20 {
            st.tail.remove(0);
        }
    }
    Seen::Nothing
}

/// A line from yt-dlp, with this run's marker turned back into "TDL". A line
/// that starts with "TDL" without the marker is not ours and can never be
/// read as one.
fn ours(line: &str, marker: &str) -> String {
    match line.strip_prefix(marker) {
        Some(rest) => format!("TDL{rest}"),
        None if line.starts_with("TDL") => format!(" {line}"),
        None => line.to_string(),
    }
}

/// A value printed with yt-dlp's JSON conversion (`%(title)j`).
fn json_text(value: &str) -> Option<String> {
    serde_json::from_str::<String>(value.trim()).ok()
}

/// Whether `path` is inside `dir`, with no ".." steps out of it.
fn within(dir: &Path, path: &Path) -> bool {
    use std::path::Component;
    path.is_absolute() && path.starts_with(dir) && !path.components().any(|c| matches!(c, Component::ParentDir))
}

pub const EMPTY_PART: &str = "The part kept came out empty. This site may not let part of a file be downloaded on its own: download the whole video instead.";

/// A trimmed download whose file has (almost) nothing in it. Seen with
/// servers that can't send part of a file (no Range requests): yt-dlp still
/// ends without an error.
fn empty_part(j: &JobInfo) -> bool {
    let trimmed = j.trim_start.is_some() || j.trim_end.is_some();
    trimmed && j.file_path.as_deref().is_some_and(|p| std::fs::metadata(p).map_or(true, |m| m.len() < 4096))
}

/// Starts again a scheduled download saved before the app quit.
pub fn resume_scheduled(app: &AppHandle, id: &str) {
    let state = app.state::<AppState>();
    let (tx, rx) = oneshot::channel();
    let request = {
        let mut jobs = state.jobs.locked();
        let Some(job) = jobs.get_mut(id) else { return };
        job.cancel = Some(tx);
        let mut r = job.info.request();
        r.start_at = job.info.start_at;
        r
    };
    spawn_run(app, id.to_string(), request, rx);
}

/// The next job revision (see `JobInfo::rev`).
pub fn next_rev() -> u64 {
    static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn update(app: &AppHandle, id: &str, f: impl FnOnce(&mut JobInfo)) -> Option<JobInfo> {
    let state = app.state::<AppState>();
    let mut jobs = state.jobs.locked();
    let job = jobs.get_mut(id)?;
    f(&mut job.info);
    // Taken while the list is locked, so revisions follow the order of changes.
    job.info.rev = next_rev();
    if job.info.is_finished() {
        job.cancel = None;
    }
    Some(job.info.clone())
}

pub fn emit(app: &AppHandle, info: &JobInfo) {
    let _ = app.emit_to("main", "job-updated", info);
}

pub(crate) fn set(app: &AppHandle, id: &str, f: impl FnOnce(&mut JobInfo)) {
    if let Some(info) = update(app, id, f) {
        emit(app, &info);
        if info.is_finished() {
            match info.status {
                JobStatus::Done => log::info!("job {id} done"),
                JobStatus::Error => log::warn!("job {id} failed: {}", info.error_detail.as_ref().or(info.error.as_ref()).map(String::as_str).unwrap_or("")),
                _ => log::info!("job {id} cancelled"),
            }
            history::save(app);
        }
    }
}

/// Runs a download with N_m3u8DL-RE (nre.rs, ADR-0011): checks the manifest
/// for DRM first, then follows its console output for progress.
async fn run_nre(app: &AppHandle, id: &str, req: &DownloadRequest, cancel: &mut oneshot::Receiver<Stop>) {
    use tokio::io::AsyncReadExt;
    let state = app.state::<AppState>();
    let settings = state.settings();
    let Some(bin) = tools::nre() else {
        set(app, id, |j| j.fail("N_m3u8DL-RE is not installed. Install it from Settings → Tools."));
        return;
    };
    set(app, id, |j| {
        j.status = JobStatus::Downloading;
        j.stage = Some("Checking the stream".into());
    });
    // Up to a few fetches: Cancel must not wait for them.
    let checked = tokio::select! {
        r = crate::nre::check_manifest(&req.url, req.referer.as_deref()) => Some(r),
        _ = &mut *cancel => None,
    };
    match checked {
        None => {
            set(app, id, |j| {
                j.status = JobStatus::Cancelled;
                j.finished_at = Some(now_ms());
            });
            return;
        }
        Some(Err(e)) => {
            set(app, id, |j| j.fail(&e));
            return;
        }
        Some(Ok(())) => {}
    }
    let mut dir = PathBuf::from(&settings.download_dir);
    if let Some(sub) = req.subfolder.as_deref().and_then(folder_name) {
        dir.push(sub);
        let _ = std::fs::create_dir_all(&dir);
    }
    if !dir.is_dir() {
        let msg = format!("The download folder does not exist: {}. Choose another one in Settings.", dir.display());
        set(app, id, |j| j.fail(&msg));
        return;
    }
    let stem = crate::blobsave::file_stem(req.title.as_deref().unwrap_or("video"));
    let save_name = crate::nre::free_save_name(&dir, &stem);
    let Ok(tmp) = app.path().app_cache_dir().map(|d| d.join(format!("nre-{id}"))) else {
        set(app, id, |j| j.fail("No cache folder for temporary files"));
        return;
    };
    let _ = std::fs::create_dir_all(&tmp);
    let ffmpeg = tools::ffmpeg(&settings);
    let args = crate::nre::args(&req.url, req.referer.as_deref(), &dir, &save_name, &tmp, ffmpeg.as_deref());
    // Its console library crashes while drawing progress with TERM=dumb or a
    // COLUMNS value (seen with 0.6.0), and complains when TERM is missing.
    let child = tools::command(&bin)
        .args(&args)
        .env("TERM", "xterm-256color")
        .env_remove("COLUMNS")
        .env_remove("LINES")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Could not start N_m3u8DL-RE: {e}");
            set(app, id, |j| j.fail(&msg));
            let _ = std::fs::remove_dir_all(&tmp);
            return;
        }
    };
    if let Some(job) = state.jobs.locked().get_mut(id) {
        job.pid = child.id();
    }
    set(app, id, |j| {
        j.stage = None;
        j.part = 1;
    });

    // Its progress is a line redrawn in place, not new lines: read raw chunks.
    let (tx, mut rx) = mpsc::channel::<String>(256);
    for reader in [child.stdout.take().map(|r| Box::new(r) as Box<dyn tokio::io::AsyncRead + Unpin + Send>), child.stderr.take().map(|r| Box::new(r) as _)].into_iter().flatten() {
        let tx = tx.clone();
        tauri::async_runtime::spawn(async move {
            let mut reader = reader;
            let mut buf = vec![0u8; 8192];
            while let Ok(n) = reader.read(&mut buf).await {
                if n == 0 || tx.send(String::from_utf8_lossy(&buf[..n]).into_owned()).await.is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut window = String::new();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    loop {
        tokio::select! {
            text = rx.recv() => {
                let Some(text) = text else { break };
                window.push_str(&text);
                if window.len() > 16_000 {
                    let keep = crate::nre::tail(&window, 8_000).len();
                    window.drain(..window.len() - keep);
                }
                if last_emit.elapsed() > Duration::from_millis(250) {
                    // Its progress bar is made of multi-byte characters: cut only between characters.
                    if let Some(p) = crate::nre::parse_progress(crate::nre::tail(&window, 2_000)) {
                        set(app, id, |j| {
                            if j.status == JobStatus::Downloading {
                                j.progress = p.percent;
                                j.downloaded_bytes = p.downloaded;
                                j.total_bytes = p.total;
                            }
                        });
                        last_emit = Instant::now();
                    }
                }
            }
            _ = &mut *cancel => {
                tools::stop_tree(&mut child).await;
                clear_pid(app, id);
                let _ = std::fs::remove_dir_all(&tmp);
                set(app, id, |j| {
                    j.status = JobStatus::Cancelled;
                    j.finished_at = Some(now_ms());
                });
                return;
            }
        }
    }
    let ok = child.wait().await.map(|s| s.success()).unwrap_or(false);
    clear_pid(app, id);
    let _ = std::fs::remove_dir_all(&tmp);
    let output = crate::nre::output_file(&dir, &save_name);
    if let Some(path) = output.as_deref().filter(|p| crate::nre::output_encrypted(p)) {
        log::info!("job {id}: the result is encrypted; removed it");
        let _ = std::fs::remove_file(path);
        set(app, id, |j| j.fail(crate::nre::DRM_REASON));
        return;
    }
    match output {
        Some(path) if ok => set(app, id, |j| {
            j.status = JobStatus::Done;
            j.progress = 100.0;
            j.stage = None;
            j.file_path = Some(path.to_string_lossy().into_owned());
            j.finished_at = Some(now_ms());
        }),
        leftover => {
            let mut msg = crate::nre::error_text(&window).unwrap_or_else(|| "N_m3u8DL-RE could not download this stream.".into());
            if let Some(name) = leftover.as_ref().and_then(|p| p.file_name()) {
                msg.push_str(&format!(" What it saved is kept as \"{}\".", name.to_string_lossy()));
            }
            set(app, id, |j| j.fail(&msg));
        }
    }
}

fn clear_pid(app: &AppHandle, id: &str) {
    if let Some(job) = app.state::<AppState>().jobs.locked().get_mut(id) {
        job.pid = None;
    }
}

/// yt-dlp's file while it is still being written.
fn part_path(dest: &Path) -> PathBuf {
    let mut p = dest.as_os_str().to_owned();
    p.push(".part");
    PathBuf::from(p)
}

/// `dest`, or `name (2).ext`, `name (3).ext`... if it is taken.
fn free_path(dest: &Path) -> PathBuf {
    if !dest.exists() {
        return dest.to_path_buf();
    }
    let stem = dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = dest.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..1000)
        .map(|n| dest.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dest.to_path_buf())
}

/// The partial files a stopped live recording left, and yt-dlp's
/// temporary files to remove afterwards.
///
/// * Live HLS (yt-dlp runs ffmpeg): one MPEG-TS file, `<dest>.part`.
/// * `--live-from-start` (yt-dlp fetches DASH fragments itself): one file per
///   format, `<stem>.f<id>.<ext>.part`, with `.ytdl` state files and maybe
///   `-Frag<n>` pieces next to them.
fn recording_parts(dest: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let single = part_path(dest);
    if single.is_file() {
        return (vec![single], vec![]);
    }
    let (Some(dir), Some(stem)) = (dest.parent(), dest.file_stem().map(|s| s.to_string_lossy().into_owned())) else {
        return (vec![], vec![]);
    };
    let prefix = format!("{stem}.f");
    let mut parts = vec![];
    let mut temp = vec![];
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(&prefix) else { continue };
        // "<id>.<ext>.part", "<id>.<ext>.ytdl", "<id>.<ext>.part-Frag12"
        if !rest.split('.').next().is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            continue;
        }
        if name.ends_with(".part") {
            parts.push(entry.path());
        } else if name.ends_with(".ytdl") || name.contains(".part-Frag") {
            temp.push(entry.path());
        }
    }
    parts.sort();
    (parts, temp)
}

/// Turns a stopped live recording into a finished file. The parts stay
/// playable when cut off; ffmpeg copies them into the chosen container
/// without re-encoding (and joins video and audio when they were recorded
/// apart). Without ffmpeg, or if that fails, the parts are kept as files.
async fn save_recording(settings: &crate::settings::Settings, dest: Option<&Path>) -> Result<PathBuf, String> {
    let dest = dest.ok_or("The recording had not started yet, so there is nothing to keep.")?;
    let (parts, temp) = recording_parts(dest);
    if parts.is_empty() {
        return if dest.is_file() { Ok(dest.to_path_buf()) } else { Err("Nothing was recorded.".into()) };
    }
    let out = free_path(dest);
    if let Some(ffmpeg) = tools::ffmpeg(settings) {
        let mut cmd = tools::command(&ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-n"]);
        for p in &parts {
            cmd.arg("-i").arg(p);
        }
        for i in 0..parts.len() {
            cmd.args(["-map", &format!("{i}:v?"), "-map", &format!("{i}:a?")]);
        }
        cmd.args(["-c", "copy"]).arg(&out).stdout(Stdio::null()).stderr(Stdio::piped());
        let result = tokio::time::timeout(Duration::from_secs(30 * 60), cmd.output()).await;
        match result {
            Ok(Ok(o)) if o.status.success() && out.is_file() => {
                for p in parts.iter().chain(&temp) {
                    let _ = std::fs::remove_file(p);
                }
                return Ok(out);
            }
            Ok(Ok(o)) => log::warn!("remuxing a recording failed: {}", String::from_utf8_lossy(&o.stderr).trim()),
            Ok(Err(e)) => log::warn!("could not run ffmpeg for a recording: {e}"),
            Err(_) => log::warn!("remuxing a recording took too long"),
        }
        let _ = std::fs::remove_file(&out);
    }
    for p in &temp {
        let _ = std::fs::remove_file(p);
    }
    if parts.len() == 1 && parts[0] == part_path(dest) {
        let ts = free_path(&dest.with_extension("ts"));
        std::fs::rename(&parts[0], &ts).map_err(|e| format!("Could not save the recording: {e}"))?;
        return Ok(ts);
    }
    // Video and audio recorded apart: keep each as its own file.
    let mut kept = vec![];
    for p in &parts {
        let target = free_path(&p.with_extension(""));
        if std::fs::rename(p, &target).is_ok() {
            kept.push(target);
        }
    }
    match kept.first() {
        Some(first) if kept.len() == 1 => Ok(first.clone()),
        Some(_) => Err(format!(
            "The video and audio could not be joined (is ffmpeg installed?). They were kept as separate files: {}",
            kept.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join(", ")
        )),
        None => Err("Could not save the recording.".into()),
    }
}

fn num<T: std::str::FromStr>(s: &str) -> Option<T> {
    // yt-dlp prints "NA" for missing values and floats for some byte counts.
    if s == "NA" || s == "None" {
        return None;
    }
    s.parse::<T>().ok().or_else(|| s.parse::<f64>().ok().and_then(|f| format!("{}", f as u64).parse().ok()))
}

/// Parsed form of one `TDLP|...` progress line.
#[derive(Debug, PartialEq)]
pub struct Progress {
    pub status: String,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub speed: Option<f64>,
    pub eta: Option<u64>,
    pub fragment: Option<(u64, u64)>,
    /// A subtitle file, fetched before the video: not counted as a part.
    pub subtitle: bool,
}

const SUBTITLE_EXTS: &[&str] = &["vtt", "srt", "ttml", "srv1", "srv2", "srv3", "json3", "ass", "ssa", "lrc", "dfxp", "sbv"];

impl Progress {
    pub fn percent(&self) -> Option<f64> {
        if let (Some(d), Some(t)) = (self.downloaded, self.total) {
            if t > 0 {
                return Some((d as f64 / t as f64 * 100.0).min(100.0));
            }
        }
        self.fragment.filter(|(_, n)| *n > 0).map(|(i, n)| (i as f64 / n as f64 * 100.0).min(100.0))
    }
}

pub fn parse_progress(line: &str) -> Option<Progress> {
    let rest = line.trim_start_matches('\r').strip_prefix("TDLP|")?;
    let f: Vec<&str> = rest.split('|').collect();
    if f.len() < 8 {
        return None;
    }
    let total = num::<u64>(f[2]).or_else(|| num::<u64>(f[3]));
    let fragment = match (num::<u64>(f[6]), num::<u64>(f[7])) {
        (Some(i), Some(n)) => Some((i, n)),
        _ => None,
    };
    Some(Progress {
        status: f[0].to_string(),
        downloaded: num(f[1]),
        total,
        speed: num(f[4]),
        eta: num(f[5]),
        fragment,
        subtitle: f.get(9).is_some_and(|ext| SUBTITLE_EXTS.contains(&ext.trim())),
    })
}

/// Runs one job to the end. Waits for a free download slot first.
pub async fn run(app: AppHandle, id: String, req: DownloadRequest, mut cancel: oneshot::Receiver<Stop>) {
    let state = app.state::<AppState>();
    // Scheduled: wait for the time (cancel still works).
    if let Some(at) = req.start_at {
        let wait = Duration::from_millis(at.saturating_sub(now_ms()));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = &mut cancel => {
                set(&app, &id, |j| {
                    j.status = JobStatus::Cancelled;
                    j.finished_at = Some(now_ms());
                });
                history::save(&app);
                return;
            }
        }
        set(&app, &id, |j| j.start_at = None);
        history::save(&app);
    }
    let slots = state.slots.clone();
    let slot = tokio::select! {
        g = slots.acquire() => Some(g),
        _ = &mut cancel => None,
    };
    if slot.is_none() {
        set(&app, &id, |j| {
            j.status = JobStatus::Cancelled;
            j.finished_at = Some(now_ms());
        });
        return;
    }

    if req.engine.as_deref() == Some("nre") {
        run_nre(&app, &id, &req, &mut cancel).await;
        drop(slot);
        return;
    }

    let settings = state.settings();
    let bin = match tools::ytdlp_usable(&settings).await {
        Ok(bin) => bin,
        Err(e) => {
            set(&app, &id, |j| j.fail(&e));
            return;
        }
    };

    let (cookie_args, _cookie_guard) = cookies::args(&app, &settings, &[Some(req.url.as_str()), req.referer.as_deref()]).await;
    // The app's own lines from yt-dlp start with this; anything else that
    // looks like one (a title can contain anything) is ignored.
    let marker = format!("TDL{}", uuid::Uuid::new_v4().simple());
    let args = ytdlp::download_args_marked(&settings, &req, cookie_args, &marker);
    let out_dir = ytdlp::output_dir(&settings, &req);

    let child = tools::command(&bin)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let child = match child {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Could not start yt-dlp: {e}");
            set(&app, &id, |j| j.fail(&msg));
            return;
        }
    };
    drive(&AppJob { app: &app, id: &id }, child, &marker, &out_dir, &settings, &mut cancel).await;
    drop(slot);
}

/// Where a running download reports to: the app (its job list and the UI),
/// or a test.
trait JobHost {
    fn id(&self) -> &str;
    /// The job as it is now.
    fn info(&self) -> Option<JobInfo>;
    /// Changes the job, without telling the UI; returns it as it is now.
    fn update(&self, f: &mut dyn FnMut(&mut JobInfo)) -> Option<JobInfo>;
    /// Sends the job to the UI.
    fn emit(&self, info: &JobInfo);
    /// Changes the job and tells the UI (and, in the app, saves a finished one).
    fn set(&self, f: &mut dyn FnMut(&mut JobInfo));
    /// The running process (to stop it when the app quits), or None.
    fn set_pid(&self, pid: Option<u32>);
}

struct AppJob<'a> {
    app: &'a AppHandle,
    id: &'a str,
}

impl JobHost for AppJob<'_> {
    fn id(&self) -> &str {
        self.id
    }
    fn info(&self) -> Option<JobInfo> {
        self.app.state::<AppState>().jobs.locked().get(self.id).map(|j| j.info.clone())
    }
    fn update(&self, f: &mut dyn FnMut(&mut JobInfo)) -> Option<JobInfo> {
        update(self.app, self.id, f)
    }
    fn emit(&self, info: &JobInfo) {
        emit(self.app, info);
    }
    fn set(&self, f: &mut dyn FnMut(&mut JobInfo)) {
        set(self.app, self.id, f);
    }
    fn set_pid(&self, pid: Option<u32>) {
        if let Some(job) = self.app.state::<AppState>().jobs.locked().get_mut(self.id) {
            job.pid = pid;
        }
    }
}

/// Runs a started yt-dlp to its end: reads its output into the job, stops
/// its process tree on Cancel (or keeps a live recording on "Stop and
/// save"), and sets the final status from its exit code.
async fn drive(host: &impl JobHost, mut child: tokio::process::Child, marker: &str, out_dir: &Path, settings: &Settings, cancel: &mut oneshot::Receiver<Stop>) {
    let id = host.id().to_string();
    host.set_pid(child.id());
    host.set(&mut |j| {
        j.status = JobStatus::Downloading;
        j.part = 1;
    });
    let mut size_tick = tokio::time::interval(Duration::from_secs(1));

    let (tx, mut rx) = mpsc::channel::<(bool, String)>(512);
    if let Some(out) = child.stdout.take() {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if tx.send((false, l)).await.is_err() {
                    break;
                }
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if tx.send((true, l)).await.is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut lines = Lines::default();

    loop {
        tokio::select! {
            line = rx.recv() => {
                let Some((is_err, line)) = line else { break };
                let line = ours(line.trim_start_matches('\r'), marker);
                let mut seen = Seen::Nothing;
                let info = host.update(&mut |j| seen = read_line(&mut lines, j, &line, is_err, out_dir, now_ms()));
                match (seen, info) {
                    (Seen::Progress { now }, Some(info)) => {
                        if now || last_emit.elapsed() > Duration::from_millis(200) {
                            host.emit(&info);
                            last_emit = Instant::now();
                        }
                    }
                    (Seen::Changed, Some(info)) => host.emit(&info),
                    (Seen::Refused, _) => log::warn!("job {id}: ignored a saved-file path outside the download folder"),
                    _ => {}
                }
            }
            // Live recordings report no progress: show the size recorded so far.
            _ = size_tick.tick(), if lines.dest.is_some() => {
                let live = host.info().is_some_and(|j| j.live);
                if let (true, Some(d)) = (live, &lines.dest) {
                    if let Ok(meta) = std::fs::metadata(part_path(d)) {
                        host.set(&mut |j| j.downloaded_bytes = Some(meta.len()));
                    }
                }
            }
            stop = &mut *cancel => {
                // A dropped sender (the job was removed) also cancels.
                let stop = stop.unwrap_or(Stop::Cancel);
                tools::stop_tree(&mut child).await;
                host.set_pid(None);
                if stop == Stop::Keep {
                    host.set(&mut |j| {
                        j.status = JobStatus::Processing;
                        j.stage = Some("Saving the recording".into());
                    });
                    let saved = save_recording(settings, lines.dest.as_deref()).await;
                    host.set(&mut |j| {
                        j.speed = None;
                        j.eta = None;
                        j.stage = None;
                        match &saved {
                            Ok(path) => {
                                j.status = JobStatus::Done;
                                j.progress = 100.0;
                                j.file_path = Some(path.to_string_lossy().into_owned());
                                j.finished_at = Some(now_ms());
                            }
                            Err(e) => j.fail(e),
                        }
                    });
                    return;
                }
                host.set(&mut |j| {
                    j.status = JobStatus::Cancelled;
                    j.speed = None;
                    j.eta = None;
                    j.finished_at = Some(now_ms());
                });
                return;
            }
        }
    }

    let status = child.wait().await;
    host.set_pid(None);
    let ok = status.map(|s| s.success()).unwrap_or(false);
    let dir = PathBuf::from(&settings.download_dir);
    let raw_error = if !dir.is_dir() {
        // A wrong folder makes yt-dlp fail with a confusing message.
        format!("The download folder does not exist: {}. Choose another one in Settings.", dir.display())
    } else {
        lines.last_error.clone().or_else(|| lines.tail.last().cloned()).unwrap_or_else(|| "yt-dlp stopped with an error".into())
    };
    host.set(&mut |j| {
        j.speed = None;
        j.eta = None;
        j.stage = None;
        if ok && empty_part(j) {
            j.fail(EMPTY_PART);
        } else if ok {
            j.status = JobStatus::Done;
            j.progress = 100.0;
            j.finished_at = Some(now_ms());
        } else {
            j.fail(&raw_error);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for the app while `drive` runs: keeps the job and what was
    /// sent to the UI.
    #[cfg(unix)]
    struct TestHost {
        job: std::sync::Mutex<JobInfo>,
        sent: std::sync::Mutex<Vec<JobInfo>>,
        pid: std::sync::Mutex<Option<u32>>,
    }

    #[cfg(unix)]
    impl TestHost {
        fn new() -> Self {
            let req: DownloadRequest = serde_json::from_value(serde_json::json!({ "url": "https://site.test/v" })).unwrap();
            Self { job: std::sync::Mutex::new(JobInfo::new("t", &req, "best")), sent: Default::default(), pid: Default::default() }
        }
        fn job(&self) -> JobInfo {
            self.job.lock().unwrap().clone()
        }
    }

    #[cfg(unix)]
    impl JobHost for TestHost {
        fn id(&self) -> &str {
            "t"
        }
        fn info(&self) -> Option<JobInfo> {
            Some(self.job())
        }
        fn update(&self, f: &mut dyn FnMut(&mut JobInfo)) -> Option<JobInfo> {
            let mut j = self.job.lock().unwrap();
            f(&mut j);
            Some(j.clone())
        }
        fn emit(&self, info: &JobInfo) {
            self.sent.lock().unwrap().push(info.clone());
        }
        fn set(&self, f: &mut dyn FnMut(&mut JobInfo)) {
            if let Some(info) = self.update(f) {
                self.emit(&info);
            }
        }
        fn set_pid(&self, pid: Option<u32>) {
            *self.pid.lock().unwrap() = pid;
        }
    }

    /// A fake yt-dlp: a shell script in a fresh folder, started like the real one.
    #[cfg(unix)]
    fn fake_ytdlp(dir: &Path, script: &str) -> tokio::process::Child {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("yt-dlp");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        tools::command(&path).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    }

    #[cfg(unix)]
    fn settings_for(dir: &Path) -> Settings {
        Settings { download_dir: dir.to_string_lossy().into_owned(), ..Settings::default() }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_whole_download_with_a_fake_ytdlp() {
        let d = temp_dir();
        let m = "TDLnonce1";
        let file = d.join("Clip [x].mp4");
        std::fs::write(&file, vec![0u8; 10_000]).unwrap();
        let child = fake_ytdlp(&d, &format!(
            "echo '{m}TITLE:\"Clip\"'\necho '{m}P|downloading|500|1000|NA|100|5|NA|NA|137|mp4'\necho '{m}P|finished|1000|1000|NA|NA|NA|NA|NA|137|mp4'\n\
             echo '{m}PP|started|Merger'\necho '{m}FILE:\"{}\"'\n\
             echo 'TDLFILE:\"/etc/hosts\"'\nexit 0",
            file.display()
        ));
        let host = TestHost::new();
        let (_keep_open, mut cancel) = oneshot::channel();
        drive(&host, child, m, &d, &settings_for(&d), &mut cancel).await;
        let j = host.job();
        assert_eq!(j.status, JobStatus::Done);
        assert_eq!((j.progress, j.part), (100.0, 1));
        assert_eq!(j.file_path.as_deref(), Some(file.to_string_lossy().as_ref()), "its own line, not the made-up one");
        let sent = host.sent.lock().unwrap();
        assert!(sent.iter().any(|s| s.status == JobStatus::Processing && s.stage.as_deref() == Some("Joining video and audio")));
        assert_eq!(*host.pid.lock().unwrap(), None, "the process is forgotten when it ends");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_download_gets_advice_and_the_raw_text() {
        let d = temp_dir();
        let child = fake_ytdlp(&d, "echo 'ERROR: [generic] Unable to download webpage: HTTP Error 403: Forbidden' >&2\nexit 1");
        let host = TestHost::new();
        let (_keep_open, mut cancel) = oneshot::channel();
        drive(&host, child, "TDLx", &d, &settings_for(&d), &mut cancel).await;
        let j = host.job();
        assert_eq!(j.status, JobStatus::Error);
        assert!(j.error.as_deref().is_some_and(|e| e.contains("403")), "{:?}", j.error);
        assert!(j.error_detail.as_deref().is_some_and(|e| e.contains("HTTP Error 403")), "{:?}", j.error_detail);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancel_stops_the_whole_process_tree() {
        let d = temp_dir();
        let pid_file = d.join("child.pid");
        let child = fake_ytdlp(&d, &format!("echo 'TDLyP|downloading|1|100|NA|NA|NA|NA|NA|137|mp4'\nsleep 30 & echo $! > '{}'\nwait", pid_file.display()));
        let host = TestHost::new();
        let (stop, mut cancel) = oneshot::channel();
        let canceller = async {
            let mut grandchild = None;
            for _ in 0..100 {
                if let Some(pid) = std::fs::read_to_string(&pid_file).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
                    grandchild = Some(pid);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let _ = stop.send(Stop::Cancel);
            grandchild.expect("the script started its child")
        };
        let settings = settings_for(&d);
        let ((), grandchild) = tokio::join!(drive(&host, child, "TDLy", &d, &settings, &mut cancel), canceller);
        assert_eq!(host.job().status, JobStatus::Cancelled);
        // SAFETY: signal 0 only checks whether the process exists.
        let alive = || unsafe { libc::kill(grandchild, 0) } == 0;
        for _ in 0..40 {
            if !alive() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!alive(), "yt-dlp's own children are stopped too");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A job fed scripted yt-dlp output (as `read_line` sees it), with what
    /// each line asked to send to the UI.
    fn feed(lines: &[(&str, bool)]) -> (JobInfo, Lines, Vec<Seen>) {
        let req: DownloadRequest = serde_json::from_value(serde_json::json!({ "url": "https://site.test/v" })).unwrap();
        let mut j = JobInfo::new("a", &req, "best");
        j.status = JobStatus::Downloading;
        let mut st = Lines::default();
        let dir = std::env::temp_dir().join("dl");
        let seen = lines.iter().map(|(l, err)| read_line(&mut st, &mut j, &l.replace("{dir}", &dir.to_string_lossy().replace('\\', "\\\\")), *err, &dir, 42)).collect();
        (j, st, seen)
    }

    #[test]
    fn video_then_audio_counts_two_parts() {
        let (j, _, seen) = feed(&[
            ("TDLP|downloading|100|1000|NA|10|90|NA|NA|137|mp4", false),
            ("TDLP|downloading|500|1000|NA|10|50|NA|NA|137|mp4", false),
            ("TDLP|finished|1000|1000|NA|NA|NA|NA|NA|137|mp4", false),
            ("TDLP|downloading|10|100|NA|10|9|NA|NA|140|m4a", false),
        ]);
        assert_eq!(seen[0], Seen::Progress { now: true }, "a part begins");
        assert_eq!(seen[1], Seen::Progress { now: false });
        assert_eq!(seen[2], Seen::Progress { now: true }, "a part ends");
        assert_eq!((j.part, j.progress), (2, 10.0));
    }

    #[test]
    fn subtitles_are_not_parts() {
        let (j, _, _) = feed(&[
            ("TDLP|finished|5000|5000|NA|NA|NA|NA|NA|NA|vtt", false),
            ("TDLP|downloading|100|1000|NA|NA|NA|NA|NA|137|mp4", false),
        ]);
        assert_eq!((j.part, j.progress), (1, 10.0));
    }

    #[test]
    fn progress_resumes_after_a_step_before_the_download() {
        // Saving subtitles as .srt converts them before the video downloads.
        let (j, _, seen) = feed(&[
            ("TDLPP|started|FFmpegSubtitlesConvertor", false),
            ("TDLP|downloading|300|1000|NA|10|70|NA|NA|137|mp4", false),
        ]);
        assert_eq!(seen[0], Seen::Changed);
        assert_eq!(j.status, JobStatus::Downloading);
        assert_eq!((j.stage.clone(), j.progress), (None, 30.0));
        assert_eq!(seen[1], Seen::Progress { now: true });
    }

    #[test]
    fn joining_is_processing_with_a_plain_stage() {
        let (j, _, seen) = feed(&[("TDLP|finished|1000|1000|NA|NA|NA|NA|NA|137|mp4", false), ("TDLPP|started|Merger", false)]);
        assert_eq!(seen[1], Seen::Changed);
        assert_eq!((j.status, j.stage.as_deref()), (JobStatus::Processing, Some("Joining video and audio")));
        assert_eq!(ytdlp::describe_postprocessor("FFmpegEmbedSubtitle"), "Adding subtitles");
    }

    #[test]
    fn titles_live_paths_and_errors() {
        let (j, st, seen) = feed(&[
            ("TDLTITLE:\"Sunset\"", false),
            ("TDLLIVE:True", false),
            ("TDLDEST:\"{dir}/Sunset [a].mp4\"", false),
            ("TDLFILE:\"/etc/hosts\"", false),
            ("TDLFILE:\"{dir}/Sunset [a].mp4\"", false),
            ("ERROR: [generic] Unable to download webpage", true),
            ("WARNING: something", true),
        ]);
        assert_eq!(seen, vec![Seen::Changed, Seen::Changed, Seen::Nothing, Seen::Refused, Seen::Changed, Seen::Nothing, Seen::Nothing]);
        assert_eq!(j.title, "Sunset", "the address is replaced by the real title");
        assert!(j.live && j.recording_since == Some(42) && j.stage.as_deref() == Some("Recording"));
        assert!(st.dest.as_ref().is_some_and(|d| d.ends_with("Sunset [a].mp4")));
        assert!(j.file_path.as_deref().is_some_and(|p| p.ends_with("Sunset [a].mp4")), "the outside path was refused");
        assert_eq!(st.last_error.as_deref(), Some("[generic] Unable to download webpage"));
        assert_eq!(st.tail, vec!["WARNING: something"]);
        // A title the user gave is kept.
        let mut j2 = j.clone();
        j2.title = "My name".into();
        let mut st2 = Lines::default();
        assert_eq!(read_line(&mut st2, &mut j2, "TDLTITLE:\"Sunset\"", false, Path::new("/"), 0), Seen::Nothing);
        assert_eq!(j2.title, "My name");
    }

    #[test]
    fn the_tail_keeps_the_last_twenty_lines() {
        let lines: Vec<String> = (0..25).map(|i| format!("line {i}")).collect();
        let script: Vec<(&str, bool)> = lines.iter().map(|l| (l.as_str(), false)).collect();
        let (_, st, _) = feed(&script);
        assert_eq!(st.tail.len(), 20);
        assert_eq!(st.tail[0], "line 5");
    }

    #[test]
    fn an_empty_trimmed_file_is_not_done() {
        let dir = std::env::temp_dir().join(format!("tdl-trim-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let req: DownloadRequest = serde_json::from_value(serde_json::json!({ "url": "https://site.test/v", "trimStart": 1.0, "trimEnd": 3.0 })).unwrap();
        let mut j = JobInfo::new("a", &req, "best");
        let tiny = dir.join("tiny.mp4");
        std::fs::write(&tiny, vec![0u8; 262]).unwrap();
        j.file_path = Some(tiny.to_string_lossy().into_owned());
        assert!(empty_part(&j), "262 bytes: what yt-dlp leaves when the server can't send part of the file");
        let real = dir.join("real.mp4");
        std::fs::write(&real, vec![0u8; 50_000]).unwrap();
        j.file_path = Some(real.to_string_lossy().into_owned());
        assert!(!empty_part(&j));
        let untrimmed = JobInfo { file_path: Some(tiny.to_string_lossy().into_owned()), trim_start: None, trim_end: None, ..j.clone() };
        assert!(!empty_part(&untrimmed), "only trimmed downloads");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn retry_repeats_every_choice_but_starts_now() {
        let req: DownloadRequest = serde_json::from_value(serde_json::json!({
            "url": "https://site.test/watch/1", "title": "Sunset", "referer": "https://site.test/",
            "formatId": "137", "formatNeedsAudio": true, "quality": "720", "subtitles": ["en", "de"],
            "audioLanguage": "de", "subfolder": "Show", "liveFromStart": true, "engine": "nre",
            "trimStart": 1.5, "trimEnd": 9.0, "compat": "prefer-h264", "exactCut": true, "startAt": 1_900_000_000_000u64
        }))
        .unwrap();
        let again = JobInfo::new("a", &req, "720").request();
        assert_eq!(again.url, req.url);
        assert_eq!(again.title.as_deref(), Some("Sunset"));
        assert_eq!(again.referer, req.referer);
        assert_eq!((again.format_id.as_deref(), again.format_needs_audio), (Some("137"), Some(true)));
        assert_eq!(again.quality.as_deref(), Some("720"));
        assert_eq!(again.subtitles, req.subtitles);
        assert_eq!(again.audio_language.as_deref(), Some("de"));
        assert_eq!(again.subfolder.as_deref(), Some("Show"));
        assert_eq!((again.live_from_start, again.engine.as_deref()), (req.live_from_start, Some("nre")));
        assert_eq!((again.trim_start, again.trim_end, again.compat.as_deref()), (Some(1.5), Some(9.0), Some("prefer-h264")));
        assert!(again.exact_cut);
        assert_eq!(again.start_at, None, "a retry starts now");
        // No title: the job shows the address, and a retry asks yt-dlp again.
        let bare: DownloadRequest = serde_json::from_value(serde_json::json!({ "url": "https://site.test/v", "title": "  " })).unwrap();
        let job = JobInfo::new("b", &bare, "best");
        assert_eq!(job.title, "https://site.test/v");
        assert_eq!(job.request().title, None);
    }

    #[test]
    fn revisions_go_up_and_are_not_read_back() {
        let req: DownloadRequest = serde_json::from_value(serde_json::json!({ "url": "https://site.test/v" })).unwrap();
        let a = JobInfo::new("a", &req, "best");
        let b = JobInfo::new("b", &req, "best");
        assert!(b.rev > a.rev && a.rev > 0);
        let text = serde_json::to_string(&b).unwrap();
        assert!(text.contains("\"rev\":"), "sent to the UI");
        let back: JobInfo = serde_json::from_str(&text).unwrap();
        assert_eq!(back.rev, 0, "a loaded job starts below every new revision");
    }

    #[test]
    fn only_this_runs_marker_counts() {
        let m = "TDLabc123";
        assert_eq!(ours("TDLabc123FILE:\"/dl/a.mp4\"", m), "TDLFILE:\"/dl/a.mp4\"");
        // A title that put its own line in yt-dlp's output.
        assert_eq!(ours("TDLFILE:/etc/hosts", m), " TDLFILE:/etc/hosts");
        assert!(ours("TDLFILE:/etc/hosts", m).strip_prefix("TDLFILE:").is_none());
        assert_eq!(ours("[download] 5%", m), "[download] 5%");
        // JSON values keep a title's line breaks inside the value.
        assert_eq!(json_text("\"Nice\\nTDLFILE:/etc/hosts\"").as_deref(), Some("Nice\nTDLFILE:/etc/hosts"));
        assert_eq!(json_text("NA"), None);
        // Absolute on every OS (a Windows path needs a drive).
        let root = std::env::temp_dir();
        let dir = root.join("dl").join("videos");
        assert!(within(&dir, &dir.join("a.mp4")));
        assert!(within(&dir, &dir.join("Show").join("a.mp4")));
        assert!(!within(&dir, &dir.join("..").join("..").join("etc").join("hosts")));
        assert!(!within(&dir, &root.join("etc").join("hosts")));
        assert!(!within(&dir, Path::new("a.mp4")));
    }

    #[test]
    fn refuses_times_it_cannot_honour() {
        let req = |v: serde_json::Value| -> DownloadRequest {
            let mut o = serde_json::json!({ "url": "https://site.test/v" });
            o.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
            serde_json::from_value(o).unwrap()
        };
        let now = 1_800_000_000_000u64;
        assert!(check_times(&req(serde_json::json!({})), now).is_ok());
        assert!(check_times(&req(serde_json::json!({ "startAt": now + 60_000 })), now).is_ok());
        assert!(check_times(&req(serde_json::json!({ "startAt": now - 1 })), now).unwrap_err().contains("passed"));
        assert!(check_times(&req(serde_json::json!({ "startAt": now + MAX_SCHEDULE_MS + 1 })), now).unwrap_err().contains("30 days"));
        assert!(check_times(&req(serde_json::json!({ "trimStart": 10.0, "trimEnd": 5.0 })), now).is_err());
        assert!(check_times(&req(serde_json::json!({ "trimStart": -1.0 })), now).is_err());
        assert!(check_times(&req(serde_json::json!({ "trimEnd": 8.0 * 24.0 * 3600.0 })), now).is_err());
        assert!(check_times(&req(serde_json::json!({ "trimStart": 1.5, "trimEnd": 3.0 })), now).is_ok());
    }

    #[test]
    fn parses_byte_progress() {
        let p = parse_progress("TDLP|downloading|5242880|10485760|NA|1048576.5|5|NA|NA|137").unwrap();
        assert_eq!(p.downloaded, Some(5_242_880));
        assert_eq!(p.total, Some(10_485_760));
        assert_eq!(p.eta, Some(5));
        assert_eq!(p.percent(), Some(50.0));
    }

    #[test]
    fn uses_estimate_and_fragments() {
        let p = parse_progress("TDLP|downloading|100|NA|400|NA|NA|NA|NA|hls-720").unwrap();
        assert_eq!(p.percent(), Some(25.0));
        let p = parse_progress("TDLP|downloading|NA|NA|NA|NA|NA|3|12|hls-720").unwrap();
        assert_eq!(p.percent(), Some(25.0));
    }

    #[test]
    fn handles_float_byte_counts() {
        let p = parse_progress("TDLP|downloading|1024.0|2048.0|NA|NA|NA|NA|NA|x").unwrap();
        assert_eq!(p.downloaded, Some(1024));
        assert_eq!(p.percent(), Some(50.0));
    }

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("tdl-jobs-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn free_names_for_recordings() {
        let d = temp_dir();
        let dest = d.join("Live [x].mp4");
        assert_eq!(part_path(&dest), d.join("Live [x].mp4.part"));
        assert_eq!(free_path(&dest), dest);
        std::fs::write(&dest, b"taken").unwrap();
        assert_eq!(free_path(&dest), d.join("Live [x] (2).mp4"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A cut-off live recording (MPEG-TS in a .part file) becomes an MP4.
    /// Needs ffmpeg on PATH; skipped without it.
    #[tokio::test]
    async fn saves_a_stopped_recording() {
        let settings = crate::settings::Settings::default();
        let Some(ffmpeg) = tools::ffmpeg(&settings) else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let d = temp_dir();
        let dest = d.join("Live [x].mp4");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=2:size=160x120:rate=10"])
            .args(["-f", "lavfi", "-i", "sine=duration=2", "-c:v", "libx264", "-c:a", "aac", "-f", "mpegts"])
            .arg(part_path(&dest))
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("this ffmpeg can't make the test file; skipping");
            return;
        }
        let saved = save_recording(&settings, Some(&dest)).await.unwrap();
        assert_eq!(saved, dest);
        assert!(dest.is_file());
        assert!(!part_path(&dest).exists(), "the .part file is removed");
        assert!(save_recording(&settings, None).await.is_err());
        assert!(save_recording(&settings, Some(&d.join("never.mp4"))).await.is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A stopped --live-from-start recording: video and audio parts, with
    /// yt-dlp's state files, become one MP4. Needs ffmpeg; skipped without it.
    #[tokio::test]
    async fn saves_a_stopped_from_start_recording() {
        let settings = crate::settings::Settings::default();
        let Some(ffmpeg) = tools::ffmpeg(&settings) else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let d = temp_dir();
        let dest = d.join("Show [abc].mp4");
        let frag = ["-movflags", "frag_keyframe+empty_moov+default_base_moof", "-f", "mp4"];
        let video = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=2:size=160x90:rate=10", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .args(frag)
            .arg(d.join("Show [abc].f299.mp4.part"))
            .status();
        let audio = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=2", "-c:a", "aac"])
            .args(frag)
            .arg(d.join("Show [abc].f140.mp4.part"))
            .status();
        if !(video.is_ok_and(|s| s.success()) && audio.is_ok_and(|s| s.success())) {
            eprintln!("this ffmpeg can't make the test files; skipping");
            return;
        }
        std::fs::write(d.join("Show [abc].f299.mp4.ytdl"), b"{}").unwrap();
        std::fs::write(d.join("Show [abc].f140.mp4.part-Frag7"), b"x").unwrap();
        // Someone else's file with a similar name stays.
        std::fs::write(d.join("Show [abc].final notes.txt"), b"keep").unwrap();

        let saved = save_recording(&settings, Some(&dest)).await.unwrap();
        assert_eq!(saved, dest);
        let probe = std::process::Command::new(ffmpeg.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }))
            .args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"])
            .arg(&saved)
            .output();
        if let Ok(p) = probe {
            let kinds = String::from_utf8_lossy(&p.stdout).to_string();
            assert!(kinds.contains("video") && kinds.contains("audio"), "{kinds}");
        }
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, vec!["Show [abc].final notes.txt".to_string(), "Show [abc].mp4".into()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stopping a download also stops what it started (yt-dlp runs ffmpeg
    /// for live streams; before, ffmpeg kept recording after a cancel).
    #[cfg(unix)]
    #[tokio::test]
    async fn stopping_reaches_grandchildren() {
        let d = temp_dir();
        let marker = d.join("grandchild.pid");
        let mut child = tools::command(Path::new("/bin/sh"))
            .arg("-c")
            .arg(format!("sleep 30 & echo $! > '{}'; wait", marker.display()))
            .spawn()
            .unwrap();
        let mut grandchild = None;
        for _ in 0..50 {
            if let Some(pid) = std::fs::read_to_string(&marker).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
                grandchild = Some(pid);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let grandchild = grandchild.expect("the shell started sleep");
        tools::stop_tree(&mut child).await;
        // The orphaned grandchild exits on the signal and is reaped a moment
        // later (until then it still shows as a process): wait for that.
        // SAFETY: signal 0 only checks whether the process exists.
        let alive = || unsafe { libc::kill(grandchild, 0) } == 0;
        for _ in 0..40 {
            if !alive() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!alive(), "the grandchild was stopped too");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn playlist_folder_names_are_safe() {
        assert_eq!(folder_name("My Mix: 2026 / best?").as_deref(), Some("My Mix_ 2026 _ best_"));
        assert_eq!(folder_name("../../etc").as_deref(), Some("_.._etc"));
        assert_eq!(folder_name("..").as_deref(), None);
        assert_eq!(folder_name("  . ").as_deref(), None);
        assert_eq!(folder_name("con").as_deref(), None);
        for name in ["NUL.anything", "con.mp4", "COM5", "lpt9", "CONIN$", "conout$.x", "COM¹", "Aux "] {
            assert_eq!(folder_name(name), None, "{name}");
        }
        for name in ["Console", "COM10", "LPT", "Null island", "Comedy.Show"] {
            assert!(folder_name(name).is_some(), "{name}");
        }
        assert_eq!(folder_name("a\u{0}b").as_deref(), Some("a_b"));
        assert_eq!(folder_name(&"x".repeat(300)).map(|s| s.len()), Some(120));
    }

    #[test]
    fn spots_subtitle_files() {
        assert!(parse_progress("TDLP|finished|5000|5000|NA|NA|NA|NA|NA|NA|vtt").unwrap().subtitle);
        assert!(!parse_progress("TDLP|downloading|10|100|NA|NA|NA|NA|NA|137|mp4").unwrap().subtitle);
        // Lines from before the ext field was added still parse.
        assert!(!parse_progress("TDLP|downloading|10|100|NA|NA|NA|NA|NA|137").unwrap().subtitle);
    }

    #[test]
    fn ignores_other_lines() {
        assert!(parse_progress("[download] 50% of 10MiB").is_none());
    }
}
