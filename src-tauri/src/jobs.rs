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

#[derive(Deserialize, Debug, Clone)]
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
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "LPT1", "LPT2", "LPT3"];
    if trimmed.is_empty() || reserved.contains(&trimmed.to_ascii_uppercase().as_str()) {
        return None;
    }
    Some(trimmed.to_string())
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
            url: req.url.clone(),
            referer: req.referer.clone(),
            format_id: req.format_id.clone(),
            format_needs_audio: req.format_needs_audio,
            subtitles: req.subtitles.clone(),
            audio_language: req.audio_language.clone(),
            subfolder: req.subfolder.clone(),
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
    if let Some(q) = &request.quality {
        if !crate::settings::QUALITIES.contains(&q.as_str()) {
            request.quality = None;
        }
    }

    let quality = request.quality.clone().unwrap_or_else(|| state.settings().default_quality);
    let id = uuid::Uuid::new_v4().to_string();
    let info = JobInfo::new(&id, &request, &quality);
    let (tx, rx) = oneshot::channel();
    state.jobs.lock().unwrap().insert(id.clone(), Job { info: info.clone(), cancel: Some(tx), pid: None });
    log::info!("job {id} queued ({}, {quality})", host(&request.url));
    emit(app, &info);
    tauri::async_runtime::spawn(run(app.clone(), id, request, rx));
    Ok(info)
}

fn update(app: &AppHandle, id: &str, f: impl FnOnce(&mut JobInfo)) -> Option<JobInfo> {
    let state = app.state::<AppState>();
    let mut jobs = state.jobs.lock().unwrap();
    let job = jobs.get_mut(id)?;
    f(&mut job.info);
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

fn clear_pid(app: &AppHandle, id: &str) {
    if let Some(job) = app.state::<AppState>().jobs.lock().unwrap().get_mut(id) {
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

/// Turns a stopped live recording into a finished file. yt-dlp records live
/// streams as MPEG-TS in `<dest>.part`, which stays playable when cut off;
/// ffmpeg copies it into the chosen container without re-encoding. Without
/// ffmpeg, or if that fails, the recording is kept as a .ts file.
async fn save_recording(settings: &crate::settings::Settings, dest: Option<&Path>) -> Result<PathBuf, String> {
    let dest = dest.ok_or("The recording had not started yet, so there is nothing to keep.")?;
    let part = part_path(dest);
    if !part.is_file() {
        return if dest.is_file() { Ok(dest.to_path_buf()) } else { Err("Nothing was recorded.".into()) };
    }
    let out = free_path(dest);
    if let Some(ffmpeg) = tools::ffmpeg(settings) {
        let result = tokio::time::timeout(
            Duration::from_secs(30 * 60),
            tools::command(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-n", "-i"])
                .arg(&part)
                .args(["-map", "0:v?", "-map", "0:a?", "-c", "copy"])
                .arg(&out)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output(),
        )
        .await;
        match result {
            Ok(Ok(o)) if o.status.success() && out.is_file() => {
                let _ = std::fs::remove_file(&part);
                return Ok(out);
            }
            Ok(Ok(o)) => log::warn!("remuxing a recording failed: {}", String::from_utf8_lossy(&o.stderr).trim()),
            Ok(Err(e)) => log::warn!("could not run ffmpeg for a recording: {e}"),
            Err(_) => log::warn!("remuxing a recording took too long"),
        }
        let _ = std::fs::remove_file(&out);
    }
    let ts = free_path(&dest.with_extension("ts"));
    std::fs::rename(&part, &ts).map_err(|e| format!("Could not save the recording: {e}"))?;
    Ok(ts)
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

    let settings = state.settings();
    let Some(bin) = tools::ytdlp(&settings) else {
        set(&app, &id, |j| j.fail("yt-dlp was not found. Install it from Settings → Tools, or set its path there."));
        return;
    };

    let (cookie_args, _cookie_guard) = cookies::args(&app, &settings).await;
    let args = ytdlp::download_args(&settings, &req, cookie_args);

    let child = tools::command(&bin)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Could not start yt-dlp: {e}");
            set(&app, &id, |j| j.fail(&msg));
            return;
        }
    };
    if let Some(job) = state.jobs.lock().unwrap().get_mut(&id) {
        job.pid = child.id();
    }
    set(&app, &id, |j| {
        j.status = JobStatus::Downloading;
        j.part = 1;
    });
    // Where yt-dlp writes (live recordings are kept from its .part file).
    let mut dest: Option<PathBuf> = None;
    let mut size_tick = tokio::time::interval(Duration::from_secs(1));

    let (tx, mut rx) = mpsc::channel::<(bool, String)>(512);
    if let Some(out) = child.stdout.take() {
        let tx = tx.clone();
        tauri::async_runtime::spawn(async move {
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
        tauri::async_runtime::spawn(async move {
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
    let mut last_error: Option<String> = None;
    let mut tail: Vec<String> = Vec::new();
    // yt-dlp fetches video and audio as separate streams, one after the other.
    let mut parts_done: u32 = 0;
    let mut in_part = false;

    loop {
        tokio::select! {
            line = rx.recv() => {
                let Some((is_err, line)) = line else { break };
                let line = line.trim_start_matches('\r').to_string();
                if let Some(p) = parse_progress(&line).filter(|p| !p.subtitle) {
                    let finished = p.status == "finished";
                    let mut force = false;
                    if finished && in_part {
                        parts_done += 1;
                        in_part = false;
                        force = true;
                    } else if !finished && !in_part {
                        in_part = true;
                        force = true;
                    }
                    let part = if finished { parts_done.max(1) } else { parts_done + 1 };
                    let pct = p.percent();
                    let info = update(&app, &id, |j| {
                        if j.status == JobStatus::Downloading {
                            j.part = part;
                            j.progress = if finished { 100.0 } else { pct.unwrap_or(j.progress) };
                            j.downloaded_bytes = p.downloaded;
                            j.total_bytes = p.total;
                            j.speed = p.speed;
                            j.eta = p.eta;
                        }
                    });
                    if let Some(info) = info {
                        if force || last_emit.elapsed() > Duration::from_millis(200) {
                            emit(&app, &info);
                            last_emit = Instant::now();
                        }
                    }
                } else if let Some(pp) = line.strip_prefix("TDLPP|") {
                    let name = pp.split('|').nth(1).unwrap_or("").to_string();
                    set(&app, &id, |j| {
                        j.status = JobStatus::Processing;
                        j.stage = Some(ytdlp::describe_postprocessor(&name));
                        j.speed = None;
                        j.eta = None;
                    });
                } else if let Some(title) = line.strip_prefix("TDLTITLE:") {
                    let title = title.trim().to_string();
                    set(&app, &id, |j| {
                        if j.title == j.url && !title.is_empty() && title != "NA" { j.title = title; }
                    });
                } else if line.trim() == "TDLLIVE:True" {
                    set(&app, &id, |j| {
                        j.live = true;
                        j.recording_since.get_or_insert(now_ms());
                        j.stage = Some("Recording".into());
                    });
                } else if let Some(path) = line.strip_prefix("TDLDEST:") {
                    dest = Some(PathBuf::from(path.trim()));
                } else if let Some(path) = line.strip_prefix("TDLFILE:") {
                    let path = path.trim().to_string();
                    set(&app, &id, |j| j.file_path = Some(path));
                } else if is_err && line.starts_with("ERROR:") {
                    last_error = Some(line.trim_start_matches("ERROR:").trim().to_string());
                } else if !line.trim().is_empty() {
                    tail.push(line);
                    if tail.len() > 20 { tail.remove(0); }
                }
            }
            // Live recordings report no progress: show the size recorded so far.
            _ = size_tick.tick(), if dest.is_some() => {
                let live = state.jobs.lock().unwrap().get(&id).is_some_and(|j| j.info.live);
                if let (true, Some(d)) = (live, &dest) {
                    if let Ok(meta) = std::fs::metadata(part_path(d)) {
                        set(&app, &id, |j| j.downloaded_bytes = Some(meta.len()));
                    }
                }
            }
            stop = &mut cancel => {
                // A dropped sender (the job was removed) also cancels.
                let stop = stop.unwrap_or(Stop::Cancel);
                tools::stop_tree(&mut child).await;
                clear_pid(&app, &id);
                if stop == Stop::Keep {
                    set(&app, &id, |j| {
                        j.status = JobStatus::Processing;
                        j.stage = Some("Saving the recording".into());
                    });
                    let saved = save_recording(&settings, dest.as_deref()).await;
                    set(&app, &id, |j| {
                        j.speed = None;
                        j.eta = None;
                        j.stage = None;
                        match saved {
                            Ok(path) => {
                                j.status = JobStatus::Done;
                                j.progress = 100.0;
                                j.file_path = Some(path.to_string_lossy().into_owned());
                                j.finished_at = Some(now_ms());
                            }
                            Err(e) => j.fail(&e),
                        }
                    });
                    return;
                }
                set(&app, &id, |j| {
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
    clear_pid(&app, &id);
    let ok = status.map(|s| s.success()).unwrap_or(false);
    let dir = PathBuf::from(&settings.download_dir);
    let raw_error = if !dir.is_dir() {
        // A wrong folder makes yt-dlp fail with a confusing message.
        format!("The download folder does not exist: {}. Choose another one in Settings.", dir.display())
    } else {
        last_error.clone().or_else(|| tail.last().cloned()).unwrap_or_else(|| "yt-dlp stopped with an error".into())
    };
    set(&app, &id, |j| {
        j.speed = None;
        j.eta = None;
        j.stage = None;
        if ok {
            j.status = JobStatus::Done;
            j.progress = 100.0;
            j.finished_at = Some(now_ms());
        } else {
            j.fail(&raw_error);
        }
    });
    drop(slot);
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // SAFETY: signal 0 only checks whether the process exists.
        let alive = unsafe { libc::kill(grandchild, 0) } == 0;
        assert!(!alive, "the grandchild was stopped too");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn playlist_folder_names_are_safe() {
        assert_eq!(folder_name("My Mix: 2026 / best?").as_deref(), Some("My Mix_ 2026 _ best_"));
        assert_eq!(folder_name("../../etc").as_deref(), Some("_.._etc"));
        assert_eq!(folder_name("..").as_deref(), None);
        assert_eq!(folder_name("  . ").as_deref(), None);
        assert_eq!(folder_name("con").as_deref(), None);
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
