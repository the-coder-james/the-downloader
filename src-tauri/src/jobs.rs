//! Download jobs: one yt-dlp process each, with progress parsed from a
//! machine-readable progress template.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{mpsc, oneshot};

use crate::state::{now_ms, AppState, Job};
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
        }
    }

    fn fail(&mut self, raw: &str) {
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
    let state = app.state::<AppState>();
    let url = detect::clean_url(&request.url).ok_or("Only http:// and https:// addresses can be downloaded")?;
    let mut request = request;
    request.url = url.to_string();
    request.referer = request.referer.as_deref().and_then(detect::clean_url).map(|u| u.to_string());
    request.title = request.title.map(|t| t.chars().take(300).collect());
    request.thumbnail = request.thumbnail.as_deref().and_then(detect::clean_url).map(|u| u.to_string());
    if let Some(q) = &request.quality {
        if !crate::settings::QUALITIES.contains(&q.as_str()) {
            request.quality = None;
        }
    }

    let quality = request.quality.clone().unwrap_or_else(|| state.settings().default_quality);
    let id = uuid::Uuid::new_v4().to_string();
    let info = JobInfo::new(&id, &request, &quality);
    let (tx, rx) = oneshot::channel();
    state.jobs.lock().unwrap().insert(id.clone(), Job { info: info.clone(), cancel: Some(tx) });
    log::info!("job {id} queued ({}, {quality})", host(&request.url));
    emit(app, &info);
    history::save(app);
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

fn set(app: &AppHandle, id: &str, f: impl FnOnce(&mut JobInfo)) {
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
}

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
    })
}

/// Runs one job to the end. Waits for a free download slot first.
pub async fn run(app: AppHandle, id: String, req: DownloadRequest, mut cancel: oneshot::Receiver<()>) {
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
    set(&app, &id, |j| {
        j.status = JobStatus::Downloading;
        j.part = 1;
    });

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
                if let Some(p) = parse_progress(&line) {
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
            _ = &mut cancel => {
                let _ = child.kill().await;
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

    #[test]
    fn ignores_other_lines() {
        assert!(parse_progress("[download] 50% of 10MiB").is_none());
    }
}
