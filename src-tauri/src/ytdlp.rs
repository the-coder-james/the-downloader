//! Talking to yt-dlp: probing a URL for its formats, and building the
//! arguments for a download.

use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::jobs::DownloadRequest;
use crate::settings::Settings;
use crate::state::AppState;
use crate::{cookies, detect, tools};

const PROBE_TIMEOUT: Duration = Duration::from_secs(120);

/// Machine-readable progress lines. Missing values come out as "NA".
const PROGRESS_TEMPLATE: &str = "download:TDLP|%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress.fragment_index)s|%(progress.fragment_count)s|%(info.format_id)s";
const POSTPROCESS_TEMPLATE: &str = "postprocess:TDLPP|%(progress.status)s|%(progress.postprocessor)s";
const OUTPUT_TEMPLATE: &str = "%(title).180B [%(id)s].%(ext)s";

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRequest {
    pub url: String,
    pub referer: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FormatInfo {
    pub id: String,
    pub ext: String,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub fps: Option<f64>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub filesize: Option<u64>,
    pub tbr: Option<f64>,
    pub abr: Option<f64>,
    pub protocol: Option<String>,
    pub note: Option<String>,
    /// "av" (video with sound), "video" (no sound) or "audio".
    pub kind: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub source_url: String,
    pub referer: Option<String>,
    pub title: String,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub extractor: String,
    pub webpage_url: Option<String>,
    pub uploader: Option<String>,
    pub is_live: bool,
    /// Set when the URL is a playlist; only its first entry is shown.
    pub playlist_count: Option<usize>,
    /// True when some formats were dropped because they are DRM-protected.
    pub drm_removed: bool,
    pub formats: Vec<FormatInfo>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(|x| x.to_string()).filter(|x| !x.is_empty())
}
fn f(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}
fn u(v: &Value, k: &str) -> Option<u64> {
    v.get(k).and_then(|x| x.as_u64().or_else(|| x.as_f64().map(|f| f as u64)))
}

fn codec(v: &Value, k: &str) -> Option<String> {
    s(v, k).filter(|c| c != "none")
}

pub fn parse_probe(json: &Value, source_url: &str, referer: Option<String>) -> Result<ProbeResult, String> {
    let mut playlist_count = None;
    let info = if json.get("_type").and_then(|t| t.as_str()) == Some("playlist") {
        let entries = json.get("entries").and_then(|e| e.as_array()).cloned().unwrap_or_default();
        playlist_count = Some(entries.len());
        entries
            .into_iter()
            .find(|e| e.get("formats").is_some() || e.get("url").is_some())
            .ok_or("This link is a playlist with no playable entries")?
    } else {
        json.clone()
    };

    let mut drm_removed = false;
    let mut formats: Vec<FormatInfo> = info
        .get("formats")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|fmt| {
            if fmt.get("has_drm").and_then(|d| d.as_bool()).unwrap_or(false) {
                drm_removed = true;
                return None;
            }
            let vcodec = codec(fmt, "vcodec");
            let acodec = codec(fmt, "acodec");
            let ext = s(fmt, "ext").unwrap_or_default();
            if ext == "mhtml" {
                return None; // storyboards
            }
            let height = u(fmt, "height");
            let has_video = vcodec.is_some() || height.is_some_and(|h| h > 0);
            // Some sites report neither codec; treat those as complete files.
            let kind = match (has_video, acodec.is_some()) {
                (true, true) => "av",
                (true, false) if fmt.get("acodec").and_then(|a| a.as_str()) == Some("none") => "video",
                (true, false) => "av",
                (false, true) => "audio",
                (false, false) => {
                    if fmt.get("vcodec").and_then(|a| a.as_str()) == Some("none") { "audio" } else { "av" }
                }
            };
            Some(FormatInfo {
                id: s(fmt, "format_id")?,
                ext,
                width: u(fmt, "width"),
                height,
                fps: f(fmt, "fps"),
                vcodec,
                acodec,
                filesize: u(fmt, "filesize").or_else(|| u(fmt, "filesize_approx")),
                tbr: f(fmt, "tbr"),
                abr: f(fmt, "abr"),
                protocol: s(fmt, "protocol"),
                note: s(fmt, "format_note"),
                kind: kind.to_string(),
            })
        })
        .collect();

    // A direct file with no format list: offer it as one format.
    if formats.is_empty() && !drm_removed {
        if let Some(id) = s(&info, "format_id").or_else(|| s(&info, "ext")) {
            formats.push(FormatInfo {
                id,
                ext: s(&info, "ext").unwrap_or_default(),
                width: u(&info, "width"),
                height: u(&info, "height"),
                fps: f(&info, "fps"),
                vcodec: codec(&info, "vcodec"),
                acodec: codec(&info, "acodec"),
                filesize: u(&info, "filesize").or_else(|| u(&info, "filesize_approx")),
                tbr: f(&info, "tbr"),
                abr: None,
                protocol: s(&info, "protocol"),
                note: None,
                kind: "av".into(),
            });
        }
    }
    if formats.is_empty() && drm_removed {
        return Err("This video is DRM-protected. The Downloader does not remove DRM, so it cannot be saved.".into());
    }

    formats.sort_by(|a, b| {
        let rank = |k: &str| match k { "av" => 0, "video" => 1, _ => 2 };
        rank(&a.kind)
            .cmp(&rank(&b.kind))
            .then(b.height.unwrap_or(0).cmp(&a.height.unwrap_or(0)))
            .then(b.tbr.unwrap_or(0.0).total_cmp(&a.tbr.unwrap_or(0.0)))
    });

    Ok(ProbeResult {
        source_url: source_url.to_string(),
        referer,
        title: s(&info, "title").unwrap_or_else(|| "Untitled video".into()),
        thumbnail: s(&info, "thumbnail"),
        duration: f(&info, "duration"),
        extractor: s(&info, "extractor_key").or_else(|| s(&info, "extractor")).unwrap_or_else(|| "generic".into()),
        webpage_url: s(&info, "webpage_url"),
        uploader: s(&info, "uploader"),
        is_live: info.get("is_live").and_then(|x| x.as_bool()).unwrap_or(false),
        playlist_count,
        drm_removed,
        formats,
    })
}

/// --referer and Origin header for streams that check where a request comes from.
fn referer_args(referer: Option<&str>) -> Vec<String> {
    let Some(r) = referer.and_then(detect::clean_url) else { return vec![] };
    let mut args = vec!["--referer".to_string(), r.to_string()];
    let origin = r.origin().ascii_serialization();
    if origin != "null" {
        args.push("--add-headers".into());
        args.push(format!("Origin:{origin}"));
    }
    args
}

fn base_args() -> Vec<String> {
    ["--ignore-config", "--no-update", "--no-color", "--no-playlist", "--encoding", "utf-8"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

pub async fn probe(app: &AppHandle, req: ProbeRequest) -> Result<ProbeResult, String> {
    let url = detect::clean_url(&req.url).ok_or("Enter a web address that starts with http:// or https://")?;
    let settings = app.state::<AppState>().settings();
    let bin = tools::ytdlp(&settings).ok_or("yt-dlp was not found. Install it or set its path in Settings.")?;
    let (cookie_args, _guard) = cookies::args(app, &settings).await;

    let mut args = base_args();
    args.extend(["-J".into(), "--no-warnings".into()]);
    args.extend(referer_args(req.referer.as_deref()));
    args.extend(cookie_args);
    args.push("--".into());
    args.push(url.to_string());

    let out = tokio::time::timeout(
        PROBE_TIMEOUT,
        tools::command(&bin).args(&args).stdout(Stdio::piped()).stderr(Stdio::piped()).output(),
    )
    .await
    .map_err(|_| "yt-dlp took too long to answer".to_string())?
    .map_err(|e| format!("Could not start yt-dlp: {e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err
            .lines()
            .rev()
            .find(|l| l.starts_with("ERROR:"))
            .or_else(|| err.lines().rev().find(|l| !l.trim().is_empty()))
            .unwrap_or("yt-dlp could not read this address")
            .trim_start_matches("ERROR:")
            .trim()
            .to_string();
        return Err(line);
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("Unexpected yt-dlp output: {e}"))?;
    parse_probe(&json, url.as_str(), req.referer)
}

/// yt-dlp format selector for a quality preset.
pub fn format_selector(quality: &str) -> String {
    match quality {
        "audio" => "ba/b".into(),
        "best" => "bv*+ba/b".into(),
        h if h.chars().all(|c| c.is_ascii_digit()) => {
            format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
        }
        _ => "bv*+ba/b".into(),
    }
}

fn valid_format_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

pub fn download_args(s: &Settings, req: &DownloadRequest, cookie_args: Vec<String>) -> Vec<String> {
    let quality = req.quality.clone().unwrap_or_else(|| s.default_quality.clone());
    let audio_only = quality == "audio";
    let selector = match req.format_id.as_deref().filter(|id| valid_format_id(id)) {
        Some(id) if req.format_needs_audio.unwrap_or(false) => format!("{id}+ba/{id}"),
        Some(id) => id.to_string(),
        None => format_selector(&quality),
    };

    let mut args = base_args();
    args.extend([
        "-f".into(),
        selector,
        "-P".into(),
        s.download_dir.clone(),
        "-o".into(),
        OUTPUT_TEMPLATE.into(),
        "--newline".into(),
        "--progress".into(),
        "--progress-template".into(),
        PROGRESS_TEMPLATE.into(),
        "--progress-template".into(),
        POSTPROCESS_TEMPLATE.into(),
        "--print".into(),
        "video:TDLTITLE:%(title)s".into(),
        "--print".into(),
        "after_move:TDLFILE:%(filepath)s".into(),
        "--no-simulate".into(),
        "--no-mtime".into(),
        "--concurrent-fragments".into(),
        "4".into(),
    ]);
    if let Some(ff) = tools::ffmpeg(s) {
        args.push("--ffmpeg-location".into());
        args.push(ff.to_string_lossy().into_owned());
    }
    if audio_only {
        if s.audio_format != "best" {
            args.extend(["-x".into(), "--audio-format".into(), s.audio_format.clone()]);
        }
    } else {
        args.extend(["--merge-output-format".into(), s.container.clone()]);
    }
    args.extend(referer_args(req.referer.as_deref()));
    args.extend(cookie_args);
    args.push("--".into());
    args.push(req.url.clone());
    args
}

pub fn describe_postprocessor(name: &str) -> String {
    match name {
        "Merger" => "Joining video and audio".into(),
        "ExtractAudio" => "Converting audio".into(),
        "FixupM3u8" | "FixupM4a" | "FixupStretched" | "FixupDuplicateMoov" | "FixupTimestamp" => {
            "Fixing the file".into()
        }
        "VideoConvertor" | "VideoRemuxer" => "Converting video".into(),
        "MoveFiles" => "Saving".into(),
        "" | "NA" => "Processing".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selectors() {
        assert_eq!(format_selector("best"), "bv*+ba/b");
        assert_eq!(format_selector("720"), "bv*[height<=720]+ba/b[height<=720]/bv*+ba/b");
        assert_eq!(format_selector("audio"), "ba/b");
        assert_eq!(format_selector("weird"), "bv*+ba/b");
    }

    #[test]
    fn parses_formats_and_drops_drm() {
        let j = json!({
            "title": "Clip", "extractor_key": "Generic", "duration": 12.5,
            "formats": [
                {"format_id": "hls-360", "ext": "mp4", "height": 360, "vcodec": "avc1", "acodec": "mp4a", "tbr": 800.0},
                {"format_id": "hls-1080", "ext": "mp4", "height": 1080, "vcodec": "avc1", "acodec": "none", "tbr": 5000.0},
                {"format_id": "audio", "ext": "m4a", "vcodec": "none", "acodec": "mp4a"},
                {"format_id": "drm", "ext": "mp4", "height": 2160, "has_drm": true},
                {"format_id": "sb0", "ext": "mhtml"}
            ]
        });
        let r = parse_probe(&j, "https://x.com/a.m3u8", None).unwrap();
        let ids: Vec<&str> = r.formats.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["hls-360", "hls-1080", "audio"]);
        assert_eq!(r.formats[1].kind, "video");
        assert_eq!(r.formats[2].kind, "audio");
        assert!(r.drm_removed);
    }

    #[test]
    fn drm_only_is_an_error() {
        let j = json!({"title": "X", "formats": [{"format_id": "a", "has_drm": true}]});
        assert!(parse_probe(&j, "https://x.com/", None).unwrap_err().contains("DRM"));
    }

    #[test]
    fn download_args_put_url_after_separator() {
        let s = Settings { download_dir: "/tmp/dl".into(), ..Settings::default() };
        let req = DownloadRequest {
            url: "https://x.com/v".into(),
            title: None,
            thumbnail: None,
            referer: Some("https://x.com/page".into()),
            format_id: Some("--exec rm".into()),
            format_needs_audio: None,
            quality: Some("720".into()),
        };
        let a = download_args(&s, &req, vec![]);
        let sep = a.iter().position(|x| x == "--").unwrap();
        assert_eq!(a[sep + 1], "https://x.com/v");
        // An invalid format id falls back to the preset.
        let f = a.iter().position(|x| x == "-f").unwrap();
        assert!(a[f + 1].starts_with("bv*[height<=720]"));
        assert!(a.contains(&"Origin:https://x.com".to_string()));
    }
}
