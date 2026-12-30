//! Talking to yt-dlp: probing a URL for its formats, and building the
//! arguments for a download.

use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::jobs::DownloadRequest;
use crate::settings::{valid_proxy, valid_rate, Settings};
use crate::state::AppState;
use crate::{cookies, detect, tools};

const PROBE_TIMEOUT: Duration = Duration::from_secs(120);
/// Extractors where yt-dlp supports `--live-from-start` (see its --help).
const LIVE_FROM_START: &[&str] = &["Youtube", "TwitchStream", "TVer"];

/// Playlists and channels list at most this many entries.
pub const MAX_PLAYLIST: usize = 500;

/// Machine-readable progress lines. Missing values come out as "NA".
const PROGRESS_TEMPLATE: &str = "download:TDLP|%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress.fragment_index)s|%(progress.fragment_count)s|%(info.format_id)s|%(info.ext)s";
const POSTPROCESS_TEMPLATE: &str = "postprocess:TDLPP|%(progress.status)s|%(progress.postprocessor)s";
/// The output file name for a pattern (Settings → Downloads). Fixed patterns,
/// no "/" in any of them, so a name can't leave the download folder. "video"
/// stands in for an empty title (see the --replace-in-metadata below).
pub fn output_template(pattern: &str) -> &'static str {
    match pattern {
        "title" => "%(title|video).180B.%(ext)s",
        "uploader-title" => "%(uploader,channel|Unknown).60B - %(title|video).150B [%(id)s].%(ext)s",
        "date-title" => "%(upload_date>%Y-%m-%d|)s %(title|video).160B [%(id)s].%(ext)s",
        _ => "%(title|video).180B [%(id)s].%(ext)s",
    }
}

/// "*90-150.5": the part of the video to keep, for --download-sections.
pub fn section(start: Option<f64>, end: Option<f64>) -> Option<String> {
    let fmt = |t: f64| {
        let s = format!("{t:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    match (start, end) {
        (None, None) => None,
        (s, e) => Some(format!("*{}-{}", s.map(fmt).unwrap_or_else(|| "0".into()), e.map(fmt).unwrap_or_else(|| "inf".into()))),
    }
}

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
    /// Audio language, when the site says (e.g. "en", "de-DE").
    pub language: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub url: String,
    pub title: String,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    /// How many entries the site says there are (can be more than listed).
    pub total: Option<u64>,
    pub entries: Vec<PlaylistEntry>,
    /// True when only the first MAX_PLAYLIST entries are listed.
    pub truncated: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleTrack {
    /// The code to ask for (`--sub-langs`), e.g. "en", "pt-BR", "en-orig".
    pub lang: String,
    /// The site's own name for it, when given.
    pub name: Option<String>,
    /// Automatic captions (speech recognition or machine translation).
    pub auto: bool,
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
    /// A live stream yt-dlp can record from its beginning (YouTube, Twitch, TVer).
    pub live_from_start: bool,
    /// Set when the URL is a playlist or channel. `formats` is then empty:
    /// entries are downloaded with a quality preset.
    pub playlist: Option<Playlist>,
    /// True when some formats were dropped because they are DRM-protected.
    pub drm_removed: bool,
    pub formats: Vec<FormatInfo>,
    /// Normal subtitles first, then automatic captions.
    pub subtitles: Vec<SubtitleTrack>,
    /// Languages of the audio tracks, the site's preferred one first. Empty
    /// or one entry when there is nothing to choose.
    pub audio_languages: Vec<String>,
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

/// Language codes that are safe to pass to yt-dlp: they end up in
/// `--sub-langs` (a comma-separated list of regexes) and in a format filter,
/// so only letters, digits, `-` and `_` are allowed, and no leading `-`
/// (which `--sub-langs` reads as "exclude").
pub fn valid_lang(code: &str) -> bool {
    (1..=32).contains(&code.len())
        && !code.starts_with('-')
        && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

const MAX_AUTO_CAPTIONS: usize = 250;

fn subtitle_tracks(info: &Value) -> Vec<SubtitleTrack> {
    let mut tracks = Vec::new();
    for (key, auto) in [("subtitles", false), ("automatic_captions", true)] {
        let Some(map) = info.get(key).and_then(|m| m.as_object()) else { continue };
        let mut found: Vec<SubtitleTrack> = map
            .iter()
            .filter(|(lang, _)| valid_lang(lang) && lang.as_str() != "live_chat")
            .filter_map(|(lang, entries)| {
                let entries = entries.as_array()?;
                // Chat replays come as JSON "subtitles": not text tracks.
                if entries.is_empty() || entries.iter().all(|e| s(e, "ext").as_deref() == Some("json")) {
                    return None;
                }
                let name = entries.iter().find_map(|e| s(e, "name"));
                Some(SubtitleTrack { lang: lang.clone(), name, auto })
            })
            .filter(|t| !auto || !tracks.iter().any(|m: &SubtitleTrack| m.lang == t.lang))
            .collect();
        found.sort_by(|a, b| a.lang.cmp(&b.lang));
        if auto {
            found.truncate(MAX_AUTO_CAPTIONS);
        }
        tracks.extend(found);
    }
    tracks
}

/// Distinct audio languages, the one the site prefers first.
fn audio_languages(formats: &[Value]) -> Vec<String> {
    let mut langs: Vec<(String, i64)> = Vec::new();
    for fmt in formats {
        if codec(fmt, "acodec").is_none() && fmt.get("acodec").and_then(|a| a.as_str()) == Some("none") {
            continue;
        }
        let Some(lang) = s(fmt, "language").filter(|l| valid_lang(l)) else { continue };
        let pref = fmt.get("language_preference").and_then(|p| p.as_i64()).unwrap_or(0);
        match langs.iter_mut().find(|(l, _)| *l == lang) {
            Some(entry) => entry.1 = entry.1.max(pref),
            None => langs.push((lang, pref)),
        }
    }
    langs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    langs.into_iter().map(|(l, _)| l).collect()
}

/// One entry of a flat playlist listing, if it is a video with a web address.
fn playlist_entry(e: &Value) -> Option<PlaylistEntry> {
    if matches!(e.get("_type").and_then(|t| t.as_str()), Some("playlist" | "multi_video")) {
        return None; // a nested playlist (e.g. a channel's tabs)
    }
    let url = [s(e, "webpage_url"), s(e, "original_url"), s(e, "url")]
        .into_iter()
        .flatten()
        .find_map(|u| detect::clean_url(&u))?;
    let thumbnail = s(e, "thumbnail").or_else(|| {
        e.get("thumbnails").and_then(|t| t.as_array()).and_then(|t| t.iter().rev().find_map(|x| s(x, "url")))
    });
    Some(PlaylistEntry {
        url: url.to_string(),
        title: s(e, "title").map(|t| t.chars().take(300).collect()).unwrap_or_else(|| url.to_string()),
        duration: f(e, "duration"),
        thumbnail: thumbnail.and_then(|t| detect::clean_url(&t)).map(|u| u.to_string()),
    })
}

fn parse_playlist(json: &Value, source_url: &str, referer: Option<String>) -> Result<ProbeResult, String> {
    let raw = json.get("entries").and_then(|e| e.as_array()).cloned().unwrap_or_default();
    let mut entries: Vec<PlaylistEntry> = raw.iter().filter_map(playlist_entry).collect();
    // The same video listed twice (mixes, generic pages) is kept once.
    let mut seen = std::collections::HashSet::new();
    entries.retain(|e| seen.insert(e.url.clone()));
    if entries.is_empty() {
        return Err("This playlist has no videos that can be downloaded.".into());
    }
    let total = u(json, "playlist_count");
    let truncated = entries.len() >= MAX_PLAYLIST || total.is_some_and(|t| t as usize > entries.len());
    Ok(ProbeResult {
        source_url: source_url.to_string(),
        referer,
        title: s(json, "title").unwrap_or_else(|| "Playlist".into()),
        thumbnail: s(json, "thumbnail").or_else(|| entries.iter().find_map(|e| e.thumbnail.clone())),
        duration: None,
        extractor: s(json, "extractor_key").or_else(|| s(json, "extractor")).unwrap_or_else(|| "generic".into()),
        webpage_url: s(json, "webpage_url"),
        uploader: s(json, "uploader").or_else(|| s(json, "channel")),
        is_live: false,
        live_from_start: false,
        playlist: Some(Playlist { total, entries, truncated }),
        drm_removed: false,
        formats: vec![],
        subtitles: vec![],
        audio_languages: vec![],
    })
}

pub fn parse_probe(json: &Value, source_url: &str, referer: Option<String>) -> Result<ProbeResult, String> {
    let info = if matches!(json.get("_type").and_then(|t| t.as_str()), Some("playlist" | "multi_video")) {
        let entries = json.get("entries").and_then(|e| e.as_array()).cloned().unwrap_or_default();
        // A "playlist" of one full video (some sites wrap single videos): show the video.
        match entries.as_slice() {
            [only] if only.get("formats").is_some() => only.clone(),
            _ => return parse_playlist(json, source_url, referer),
        }
    } else {
        json.clone()
    };

    let mut drm_removed = false;
    let raw_formats = info.get("formats").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let mut formats: Vec<FormatInfo> = raw_formats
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
                language: s(fmt, "language").filter(|l| valid_lang(l)),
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
                language: None,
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
        live_from_start: info.get("is_live").and_then(|x| x.as_bool()).unwrap_or(false)
            && LIVE_FROM_START.contains(&s(&info, "extractor_key").unwrap_or_default().as_str()),
        playlist: None,
        drm_removed,
        subtitles: subtitle_tracks(&info),
        audio_languages: audio_languages(
            &raw_formats.into_iter().filter(|f| !f.get("has_drm").and_then(|d| d.as_bool()).unwrap_or(false)).collect::<Vec<_>>(),
        ),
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

/// yt-dlp probes allowed to run at the same time; others wait their turn.
pub const MAX_PROBES: usize = 3;

fn base_args() -> Vec<String> {
    ["--ignore-config", "--no-update", "--no-color", "--no-playlist", "--encoding", "utf-8"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

async fn probe_once(app: &AppHandle, req: ProbeRequest) -> Result<ProbeResult, String> {
    let url = detect::clean_url(&req.url).ok_or("Enter a web address that starts with http:// or https://")?;
    let settings = app.state::<AppState>().settings();
    let bin = tools::ytdlp_usable(&settings).await?;
    let (cookie_args, _guard) = cookies::args(app, &settings, &[Some(url.as_str()), req.referer.as_deref()]).await;

    let mut args = base_args();
    // Playlists are listed, not resolved video by video (that takes minutes).
    args.extend([
        "-J".into(),
        "--no-warnings".into(),
        "--flat-playlist".into(),
        "--playlist-end".into(),
        MAX_PLAYLIST.to_string(),
    ]);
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
            .to_string();
        return Err(crate::errors::describe(&line));
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("Unexpected yt-dlp output: {e}"))?;
    parse_probe(&json, url.as_str(), req.referer)
}

/// Probes a URL; a "playlist" with a single entry (pages with one embedded
/// video often come back that way) is probed again as that video.
pub async fn probe(app: &AppHandle, req: ProbeRequest) -> Result<ProbeResult, String> {
    // At most a few yt-dlp probes at once, whatever asks for them (a page can
    // open the pick dialog, which probes several addresses).
    static PROBES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_PROBES);
    let _permit = PROBES.acquire().await.map_err(|e| e.to_string())?;
    let referer = req.referer.clone();
    let result = probe_once(app, req).await?;
    match result.playlist.as_ref().map(|p| p.entries.as_slice()) {
        Some([only]) if only.url != result.source_url => {
            probe_once(app, ProbeRequest { url: only.url.clone(), referer }).await
        }
        _ => Ok(result),
    }
}

/// yt-dlp format selector for a quality preset.
pub fn format_selector(quality: &str) -> String {
    match quality {
        "audio" => "ba/b".into(),
        "best" => "bv*+ba/b".into(),
        h if !h.is_empty() && h.chars().all(|c| c.is_ascii_digit()) => {
            format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
        }
        _ => "bv*+ba/b".into(),
    }
}

/// The same, preferring an audio track in `lang`, and falling back to the
/// plain selector when there is none.
pub fn format_selector_lang(quality: &str, lang: &str) -> String {
    let a = format!("ba[language={lang}]");
    let preferred = match quality {
        "audio" => a,
        h if !h.is_empty() && h.chars().all(|c| c.is_ascii_digit()) => format!("bv*[height<={h}]+{a}"),
        _ => format!("bv*+{a}"),
    };
    format!("{preferred}/{}", format_selector(quality))
}

fn valid_format_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// `download_args_marked` with the plain "TDL" marker (tests).
#[cfg(test)]
pub fn download_args(s: &Settings, req: &DownloadRequest, cookie_args: Vec<String>) -> Vec<String> {
    download_args_marked(s, req, cookie_args, "TDL")
}

/// The folder a download is saved in (`-P`).
pub fn output_dir(s: &Settings, req: &DownloadRequest) -> std::path::PathBuf {
    match req.subfolder.as_deref().and_then(crate::jobs::folder_name) {
        Some(sub) => std::path::Path::new(&s.download_dir).join(sub),
        None => std::path::PathBuf::from(&s.download_dir),
    }
}

/// `download_args` with the app's output lines starting with `marker`
/// instead of "TDL". Each run uses a random marker, and titles and paths are
/// printed as JSON: a title can't add lines of its own that look like ours.
pub fn download_args_marked(s: &Settings, req: &DownloadRequest, cookie_args: Vec<String>, marker: &str) -> Vec<String> {
    let quality = req.quality.clone().unwrap_or_else(|| s.default_quality.clone());
    let audio_only = quality == "audio";
    let lang = req.audio_language.as_deref().filter(|l| valid_lang(l));
    let selector = match (req.format_id.as_deref().filter(|id| valid_format_id(id)), lang) {
        (Some(id), Some(l)) if req.format_needs_audio.unwrap_or(false) => format!("{id}+ba[language={l}]/{id}+ba/{id}"),
        (Some(id), None) if req.format_needs_audio.unwrap_or(false) => format!("{id}+ba/{id}"),
        (Some(id), _) => id.to_string(),
        (None, Some(l)) => format_selector_lang(&quality, l),
        (None, None) => format_selector(&quality),
    };
    let subs: Vec<&str> = req.subtitles.iter().map(String::as_str).filter(|l| valid_lang(l)).take(20).collect();

    let mut args = base_args();
    args.extend([
        "-f".into(),
        selector,
        "-P".into(),
        output_dir(s, req).to_string_lossy().into_owned(),
        "-o".into(),
        output_template(&s.file_names).into(),
        "--newline".into(),
        "--progress".into(),
        "--progress-template".into(),
        PROGRESS_TEMPLATE.replacen("TDL", marker, 1),
        "--progress-template".into(),
        POSTPROCESS_TEMPLATE.replacen("TDL", marker, 1),
        "--print".into(),
        format!("video:{marker}TITLE:%(title)j"),
        "--print".into(),
        format!("after_move:{marker}FILE:%(filepath)j"),
        // Live streams are recorded until stopped; these say so, and where to.
        "--print".into(),
        format!("video:{marker}LIVE:%(is_live)s"),
        "--print".into(),
        format!("video:{marker}DEST:%(filename)j"),
        "--no-simulate".into(),
        "--no-mtime".into(),
        // A bare ".../x.m3u8" link is titled ".m3u8 <date>": a leading dot
        // would hide the file on macOS and Linux.
        "--replace-in-metadata".into(),
        "title".into(),
        r"^[.\s]+".into(),
        "".into(),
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
    if req.live_from_start {
        args.push("--live-from-start".into());
    }
    if let Some(sec) = section(req.trim_start, req.trim_end) {
        args.extend(["--download-sections".into(), sec]);
        if req.exact_cut {
            // Re-encodes around the cuts so the part starts and ends where asked.
            args.push("--force-keyframes-at-cuts".into());
        }
    }
    if !audio_only {
        match req.compat.as_deref() {
            // Prefer H.264 video and AAC audio (no re-encoding).
            Some("prefer-h264") => args.extend(["-S".into(), "vcodec:h264,res,acodec:aac".into()]),
            // Prefer them, and convert to H.264/AAC MP4 when the best is something else.
            Some("convert-h264") => args.extend([
                "-S".into(),
                "vcodec:h264,res,acodec:aac".into(),
                "--recode-video".into(),
                "mp4".into(),
                "--postprocessor-args".into(),
                "VideoConvertor:-c:v libx264 -preset veryfast -crf 22 -c:a aac -b:a 160k".into(),
            ]),
            _ => {}
        }
    }
    if valid_rate(&s.rate_limit) {
        args.extend(["--limit-rate".into(), s.rate_limit.trim().to_string()]);
    }
    if valid_proxy(&s.download_proxy) {
        args.extend(["--proxy".into(), s.download_proxy.trim().to_string()]);
    }
    if !subs.is_empty() {
        // Normal subtitles win over automatic captions for the same language.
        args.extend(["--write-subs".into(), "--write-auto-subs".into(), "--sub-langs".into(), subs.join(",")]);
        if s.embed_subtitles && !audio_only {
            args.push("--embed-subs".into());
        } else {
            args.extend(["--convert-subs".into(), "srt".into()]);
        }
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
        "FFmpegSubtitlesConvertor" => "Converting subtitles".into(),
        "FFmpegEmbedSubtitle" => "Adding subtitles".into(),
        "FFmpegMetadata" | "EmbedThumbnail" => "Adding details".into(),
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
    fn lists_subtitles_and_audio_languages() {
        let j = json!({
            "title": "Talk",
            "formats": [
                {"format_id": "v", "ext": "mp4", "height": 720, "vcodec": "avc1", "acodec": "none"},
                {"format_id": "a-de", "ext": "m4a", "vcodec": "none", "acodec": "mp4a", "language": "de", "language_preference": -1},
                {"format_id": "a-en", "ext": "m4a", "vcodec": "none", "acodec": "mp4a", "language": "en", "language_preference": 10},
                {"format_id": "a-en2", "ext": "webm", "vcodec": "none", "acodec": "opus", "language": "en"},
                {"format_id": "a-bad", "ext": "m4a", "vcodec": "none", "acodec": "mp4a", "language": "en];x"},
                {"format_id": "a-fr", "ext": "m4a", "vcodec": "none", "acodec": "mp4a", "language": "fr", "has_drm": true}
            ],
            "subtitles": {
                "fr": [{"ext": "vtt", "name": "French"}],
                "en": [{"ext": "vtt", "name": "English"}, {"ext": "srt"}],
                "live_chat": [{"ext": "json"}],
                "chat": [{"ext": "json"}],
                "a,b": [{"ext": "vtt"}]
            },
            "automatic_captions": {
                "en": [{"ext": "vtt"}],
                "es": [{"ext": "vtt", "name": "Spanish"}]
            }
        });
        let r = parse_probe(&j, "https://v.test/1", None).unwrap();
        assert_eq!(r.audio_languages, vec!["en", "de"], "preferred first; invalid and DRM-only left out");
        assert_eq!(r.formats.iter().find(|f| f.id == "a-de").unwrap().language.as_deref(), Some("de"));
        let subs: Vec<(&str, bool)> = r.subtitles.iter().map(|t| (t.lang.as_str(), t.auto)).collect();
        assert_eq!(subs, vec![("en", false), ("fr", false), ("es", true)]);
        assert_eq!(r.subtitles[0].name.as_deref(), Some("English"));
    }

    #[test]
    fn language_codes_are_checked() {
        assert!(valid_lang("en"));
        assert!(valid_lang("pt-BR"));
        assert!(valid_lang("en-nP7-2PuUl7o"));
        assert!(!valid_lang(""));
        assert!(!valid_lang("-live_chat"));
        assert!(!valid_lang("en,de"));
        assert!(!valid_lang("en.*"));
        assert!(!valid_lang("en]"));
    }

    #[test]
    fn audio_language_selectors() {
        assert_eq!(format_selector_lang("best", "de"), "bv*+ba[language=de]/bv*+ba/b");
        assert_eq!(format_selector_lang("audio", "de"), "ba[language=de]/ba/b");
        assert_eq!(
            format_selector_lang("720", "de"),
            "bv*[height<=720]+ba[language=de]/bv*[height<=720]+ba/b[height<=720]/bv*+ba/b"
        );
    }

    fn request(url: &str) -> DownloadRequest {
        DownloadRequest {
            url: url.into(),
            title: None,
            thumbnail: None,
            referer: None,
            format_id: None,
            format_needs_audio: None,
            quality: Some("best".into()),
            subtitles: vec![],
            audio_language: None,
            subfolder: None,
            live_from_start: false,
            engine: None,
            trim_start: None,
            trim_end: None,
            compat: None,
            exact_cut: false,
            start_at: None,
        }
    }

    fn after<'a>(a: &'a [String], flag: &str) -> Option<&'a str> {
        a.iter().position(|x| x == flag).map(|i| a[i + 1].as_str())
    }

    #[test]
    fn subtitle_and_language_args() {
        let s = Settings { download_dir: "/tmp/dl".into(), ..Settings::default() };
        let mut req = request("https://v.test/1");
        req.subtitles = vec!["en".into(), "pt-BR".into(), "all,-x".into()];
        req.audio_language = Some("de".into());
        let a = download_args(&s, &req, vec![]);
        assert_eq!(after(&a, "--sub-langs"), Some("en,pt-BR"), "invalid codes are dropped");
        assert!(a.contains(&"--write-auto-subs".to_string()));
        assert!(a.contains(&"--embed-subs".to_string()));
        assert_eq!(after(&a, "-f"), Some("bv*+ba[language=de]/bv*+ba/b"));

        // Audio only, or files chosen in Settings: .srt files instead.
        req.quality = Some("audio".into());
        let a = download_args(&s, &req, vec![]);
        assert!(!a.contains(&"--embed-subs".to_string()));
        assert_eq!(after(&a, "--convert-subs"), Some("srt"));
        let files = Settings { embed_subtitles: false, ..s.clone() };
        req.quality = Some("best".into());
        assert_eq!(after(&download_args(&files, &req, vec![]), "--convert-subs"), Some("srt"));

        // An exact video-only format gets audio in that language.
        req.format_id = Some("137".into());
        req.format_needs_audio = Some(true);
        assert_eq!(after(&download_args(&s, &req, vec![]), "-f"), Some("137+ba[language=de]/137+ba/137"));
        // A bad language is ignored, and no subtitles means no subtitle flags.
        req.audio_language = Some("de]".into());
        req.subtitles.clear();
        let a = download_args(&s, &req, vec![]);
        assert_eq!(after(&a, "-f"), Some("137+ba/137"));
        assert!(!a.iter().any(|x| x.contains("subs")));
    }

    #[test]
    fn lists_flat_playlists() {
        let j = json!({
            "_type": "playlist", "title": "Mix", "uploader": "Someone", "playlist_count": 900,
            "extractor_key": "YoutubeTab",
            "entries": [
                {"_type": "url", "url": "https://www.youtube.com/watch?v=a", "title": "A", "duration": 61.0,
                 "thumbnails": [{"url": "https://i.ytimg.com/a/small.jpg"}, {"url": "https://i.ytimg.com/a/big.jpg"}]},
                {"_type": "url", "url": "https://www.youtube.com/watch?v=a", "title": "A again"},
                {"_type": "url", "url": "abc123", "webpage_url": "https://vimeo.com/123", "title": "B"},
                {"_type": "url", "url": "not-a-url", "title": "no address"},
                {"_type": "playlist", "url": "https://www.youtube.com/@x/shorts", "title": "Shorts tab"},
                {"_type": "url", "url": "javascript:alert(1)", "title": "bad"}
            ]
        });
        let r = parse_probe(&j, "https://www.youtube.com/playlist?list=PL1", None).unwrap();
        let p = r.playlist.expect("a playlist");
        let urls: Vec<&str> = p.entries.iter().map(|e| e.url.as_str()).collect();
        assert_eq!(urls, vec!["https://www.youtube.com/watch?v=a", "https://vimeo.com/123"]);
        assert_eq!(p.entries[0].thumbnail.as_deref(), Some("https://i.ytimg.com/a/big.jpg"));
        assert_eq!(p.entries[0].duration, Some(61.0));
        assert_eq!(p.total, Some(900));
        assert!(p.truncated, "fewer listed than the site has");
        assert_eq!(r.title, "Mix");
        assert!(r.formats.is_empty());

        let empty = json!({"_type": "playlist", "entries": [{"_type": "playlist", "url": "https://x.test/tab"}]});
        assert!(parse_probe(&empty, "https://x.test/", None).is_err());
    }

    #[test]
    fn single_full_entry_is_a_video() {
        let j = json!({"_type": "playlist", "entries": [
            {"title": "Only", "formats": [{"format_id": "18", "ext": "mp4", "height": 360, "vcodec": "avc1", "acodec": "mp4a"}]}
        ]});
        let r = parse_probe(&j, "https://x.test/", None).unwrap();
        assert!(r.playlist.is_none());
        assert_eq!(r.title, "Only");
        assert_eq!(r.formats.len(), 1);
    }

    #[test]
    fn playlist_downloads_go_to_a_subfolder() {
        let s = Settings { download_dir: "/tmp/dl".into(), ..Settings::default() };
        let mut req = request("https://v.test/1");
        req.subfolder = Some("My: list".into());
        let p = std::path::Path::new("/tmp/dl").join("My_ list").to_string_lossy().into_owned();
        assert_eq!(after(&download_args(&s, &req, vec![]), "-P"), Some(p.as_str()));
        req.subfolder = Some("..".into());
        assert_eq!(after(&download_args(&s, &req, vec![]), "-P"), Some("/tmp/dl"));
    }

    #[test]
    fn live_from_start_where_supported() {
        let live = |key: &str| json!({"title": "L", "is_live": true, "extractor_key": key, "formats": [{"format_id": "1", "ext": "mp4", "height": 720}]});
        assert!(parse_probe(&live("Youtube"), "https://y.test/", None).unwrap().live_from_start);
        assert!(!parse_probe(&live("Generic"), "https://y.test/", None).unwrap().live_from_start);
        let vod = json!({"title": "V", "extractor_key": "Youtube", "formats": [{"format_id": "1", "ext": "mp4", "height": 720}]});
        assert!(!parse_probe(&vod, "https://y.test/", None).unwrap().live_from_start);

        let s = Settings { download_dir: "/tmp/dl".into(), ..Settings::default() };
        let mut req = request("https://y.test/live");
        assert!(!download_args(&s, &req, vec![]).contains(&"--live-from-start".to_string()));
        req.live_from_start = true;
        assert!(download_args(&s, &req, vec![]).contains(&"--live-from-start".to_string()));
    }

    #[test]
    fn download_options_become_arguments() {
        let mut s = Settings { download_dir: "/tmp/dl".into(), ..Settings::default() };
        let mut req = request("https://v.test/1");
        // Defaults: none of the options.
        let a = download_args(&s, &req, vec![]);
        for flag in ["--download-sections", "--limit-rate", "--proxy", "-S", "--recode-video"] {
            assert!(!a.contains(&flag.to_string()), "{flag} only when asked");
        }
        assert_eq!(after(&a, "-o"), Some("%(title|video).180B [%(id)s].%(ext)s"));

        req.trim_start = Some(90.0);
        req.trim_end = Some(150.5);
        req.compat = Some("convert-h264".into());
        s.rate_limit = "2M".into();
        s.download_proxy = "socks5://127.0.0.1:9050".into();
        s.file_names = "uploader-title".into();
        let a = download_args(&s, &req, vec![]);
        assert_eq!(after(&a, "--download-sections"), Some("*90-150.5"));
        assert_eq!(after(&a, "-S"), Some("vcodec:h264,res,acodec:aac"));
        assert_eq!(after(&a, "--recode-video"), Some("mp4"));
        assert_eq!(after(&a, "--limit-rate"), Some("2M"));
        assert_eq!(after(&a, "--proxy"), Some("socks5://127.0.0.1:9050"));
        assert!(after(&a, "-o").unwrap().starts_with("%(uploader,channel|Unknown)"));
        // Options stay before the "--" that ends them.
        let sep = a.iter().position(|x| x == "--").unwrap();
        assert!(a.iter().position(|x| x == "--proxy").unwrap() < sep);

        // Bad values are ignored, never passed.
        s.rate_limit = "2M; rm -rf".into();
        s.download_proxy = "file:///etc/passwd".into();
        let a = download_args(&s, &req, vec![]);
        assert!(!a.contains(&"--limit-rate".to_string()) && !a.contains(&"--proxy".to_string()));
    }

    #[test]
    fn sections_and_templates() {
        assert_eq!(section(None, None), None);
        assert_eq!(section(Some(5.0), None).as_deref(), Some("*5-inf"));
        assert_eq!(section(None, Some(60.25)).as_deref(), Some("*0-60.25"));
        for p in crate::settings::FILE_NAMES {
            assert!(!output_template(p).contains('/'), "{p}: no folders in names");
        }
    }

    #[test]
    fn drm_only_is_an_error() {
        let j = json!({"title": "X", "formats": [{"format_id": "a", "has_drm": true}]});
        assert!(parse_probe(&j, "https://x.com/", None).unwrap_err().contains("DRM"));
    }

    #[test]
    fn exact_cuts_only_with_a_part() {
        let s = Settings::default();
        let mut req = request("https://site.test/v");
        req.exact_cut = true;
        assert!(!download_args(&s, &req, vec![]).contains(&"--force-keyframes-at-cuts".to_string()), "nothing to cut");
        req.trim_start = Some(1.0);
        req.trim_end = Some(3.0);
        let a = download_args(&s, &req, vec![]);
        assert_eq!(after(&a, "--download-sections"), Some("*1-3"));
        assert!(a.contains(&"--force-keyframes-at-cuts".to_string()));
        req.exact_cut = false;
        assert!(!download_args(&s, &req, vec![]).contains(&"--force-keyframes-at-cuts".to_string()));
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
            subtitles: vec![],
            audio_language: None,
            subfolder: None,
            live_from_start: false,
            engine: None,
            trim_start: None,
            trim_end: None,
            compat: None,
            exact_cut: false,
            start_at: None,
        };
        let a = download_args(&s, &req, vec![]);
        let sep = a.iter().position(|x| x == "--").unwrap();
        assert_eq!(a[sep + 1], "https://x.com/v");
        // An invalid format id falls back to the preset.
        let f = a.iter().position(|x| x == "-f").unwrap();
        assert!(a[f + 1].starts_with("bv*[height<=720]"));
        assert!(a.contains(&"Origin:https://x.com".to_string()));
        let r = a.iter().position(|x| x == "--replace-in-metadata").unwrap();
        assert_eq!(&a[r + 1..r + 4], ["title", r"^[.\s]+", ""], "no hidden files from titles like '.m3u8'");
    }
}
