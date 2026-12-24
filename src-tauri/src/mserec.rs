//! Recording from the player (MSE recording, ADR-0010).
//!
//! Most streaming players feed a `MediaSource` from a manifest yt-dlp can
//! fetch. When it can't (segments come over a WebSocket, through custom
//! fetch code, or with addresses that only work inside the page), the app can
//! record what the player appends to its `SourceBuffer`s while it plays.
//!
//! Like blob saving (blobsave.rs), this lets a remote page send data, so:
//!
//! * it starts only when the user asks in the app's own window, with a
//!   one-time token tied to one tab;
//! * each track must start with an initialization segment of a known
//!   container (fragmented MP4 or WebM), and **encrypted streams are refused**:
//!   an init segment with protection boxes (`encv`, `enca`, `sinf`, `tenc`,
//!   `pssh`) or WebM content encryption ends the recording. The page also
//!   refuses to start when the video uses EME (`mediaKeys`). Nothing
//!   encrypted is ever written, so DRM is never circumvented;
//! * chunks are size-capped, tracks and parts are capped, and the total is
//!   capped;
//! * everything is written to a hidden temporary folder in the download
//!   folder and only becomes a file (muxed by ffmpeg) at the end.
//!
//! A player that switches quality appends a new init segment; that starts a
//! new part of the track, and the parts are joined at the end.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use crate::blobsave::{file_stem, free_name};
use crate::tools;

pub const MAX_CHUNK: usize = 16 * 1024 * 1024;
pub const MAX_TOTAL: u64 = 16 * 1024 * 1024 * 1024;
pub const MAX_TRACKS: usize = 4;
pub const MAX_PARTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Container {
    Mp4,
    Webm,
}

impl Container {
    fn ext(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Webm => "webm",
        }
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The container of an initialization segment, if it is one.
pub fn init_container(head: &[u8]) -> Option<Container> {
    if head.len() >= 8 && matches!(&head[4..8], b"ftyp" | b"moov") && contains(head, b"moov") {
        return Some(Container::Mp4);
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some(Container::Webm);
    }
    None
}

/// True when an init segment describes encrypted (DRM-protected) tracks.
pub fn is_encrypted(init: &[u8], container: Container) -> bool {
    match container {
        // Protected sample entries, protection scheme info, track encryption, key system data.
        Container::Mp4 => [b"encv", b"enca", b"sinf", b"tenc", b"pssh"].iter().any(|b| contains(init, *b)),
        // ContentEncodings (6D80) with a ContentEncryption (5035) element inside.
        Container::Webm => init
            .windows(2)
            .enumerate()
            .filter(|(_, w)| *w == [0x6D, 0x80])
            .any(|(i, _)| contains(&init[i..init.len().min(i + 48)], &[0x50, 0x35])),
    }
}

/// A MIME type as the page gave it, kept only if it is plain and short.
fn clean_mime(mime: Option<&str>) -> String {
    mime.filter(|m| m.len() <= 120 && m.chars().all(|c| c.is_ascii_graphic() || c == ' '))
        .unwrap_or("")
        .to_string()
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum ChunkKind {
    Init,
    Media,
}

struct Track {
    mime: String,
    container: Container,
    parts: Vec<PathBuf>,
    file: Option<File>,
    init: Vec<u8>,
    bytes: u64,
}

pub struct Recording {
    pub job_id: String,
    pub tab: String,
    /// Hidden temporary folder inside the download folder.
    pub work: PathBuf,
    out_dir: PathBuf,
    stem: String,
    tracks: Vec<Track>,
    total: u64,
}

#[derive(Debug, PartialEq)]
pub struct Progress {
    pub job_id: String,
    pub total: u64,
}

#[derive(Debug, PartialEq)]
pub struct Failure {
    pub job_id: String,
    pub reason: String,
}

pub const DRM_REASON: &str =
    "This video is DRM-protected (its stream is encrypted). The Downloader does not record protected video.";

#[derive(Default)]
pub struct Recorders {
    map: Mutex<HashMap<String, Recording>>,
}

impl Recorders {
    /// Starts a recording for `job_id` from tab `tab`. Returns its token.
    pub fn begin(&self, job_id: &str, tab: &str, out_dir: &Path, title: &str) -> Result<String, String> {
        if !out_dir.is_dir() {
            return Err(format!("The download folder does not exist: {}", out_dir.display()));
        }
        let token = uuid::Uuid::new_v4().simple().to_string();
        let work = out_dir.join(format!(".tdl-rec-{token}"));
        std::fs::create_dir(&work).map_err(|e| format!("Could not create a folder for the recording: {e}"))?;
        self.map.lock().unwrap().insert(
            token.clone(),
            Recording {
                job_id: job_id.into(),
                tab: tab.into(),
                work,
                out_dir: out_dir.into(),
                stem: file_stem(title),
                tracks: vec![],
                total: 0,
            },
        );
        Ok(token)
    }

    fn fail(map: &mut HashMap<String, Recording>, token: &str, reason: &str) -> Failure {
        let job_id = map.remove(token).map(|r| {
            let _ = std::fs::remove_dir_all(&r.work);
            r.job_id
        });
        Failure { job_id: job_id.unwrap_or_default(), reason: reason.into() }
    }

    /// Writes one chunk of track `track`. Any problem ends the recording.
    pub fn chunk(
        &self,
        tab: &str,
        token: &str,
        track: usize,
        kind: ChunkKind,
        mime: Option<&str>,
        data: &[u8],
    ) -> Result<Progress, Option<Failure>> {
        let mut map = self.map.lock().unwrap();
        match map.get(token) {
            Some(r) if r.tab == tab => {}
            _ => return Err(None),
        }
        if data.is_empty() || data.len() > MAX_CHUNK {
            return Err(Some(Self::fail(&mut map, token, "The page sent a chunk of the wrong size.")));
        }
        let rec = map.get_mut(token).expect("checked above");
        if rec.total + data.len() as u64 > MAX_TOTAL {
            return Err(Some(Self::fail(&mut map, token, "The recording reached the 16 GB limit.")));
        }

        match kind {
            ChunkKind::Init => {
                let Some(container) = init_container(data) else {
                    return Err(Some(Self::fail(&mut map, token, "The player's stream is not in a format the app can record.")));
                };
                if is_encrypted(data, container) {
                    return Err(Some(Self::fail(&mut map, token, DRM_REASON)));
                }
                if track > rec.tracks.len() || (track == rec.tracks.len() && rec.tracks.len() >= MAX_TRACKS) {
                    return Err(Some(Self::fail(&mut map, token, "The player sent more tracks than expected.")));
                }
                if track == rec.tracks.len() {
                    rec.tracks.push(Track {
                        mime: clean_mime(mime),
                        container,
                        parts: vec![],
                        file: None,
                        init: vec![],
                        bytes: 0,
                    });
                }
                let t = &mut rec.tracks[track];
                if t.init == data && t.file.is_some() {
                    // The same init again (players re-append it after a seek): nothing new.
                    return Ok(Progress { job_id: rec.job_id.clone(), total: rec.total });
                }
                if t.parts.len() >= MAX_PARTS {
                    return Err(Some(Self::fail(&mut map, token, "The player switched quality too often to record.")));
                }
                // A new init (a quality switch) starts a new part.
                let path = rec.work.join(format!("track{track}-part{}.{}", t.parts.len(), container.ext()));
                let file = match File::create(&path) {
                    Ok(f) => f,
                    Err(e) => return Err(Some(Self::fail(&mut map, token, &format!("Could not write the recording: {e}")))),
                };
                t.file = Some(file);
                t.parts.push(path);
                t.container = container;
                t.init = data.to_vec();
            }
            ChunkKind::Media => {
                if rec.tracks.get(track).is_none_or(|t| t.file.is_none()) {
                    return Err(Some(Self::fail(&mut map, token, "The player's stream started before the recording and can't be joined. Reload the page and record again.")));
                }
            }
        }
        let rec = map.get_mut(token).expect("checked above");
        let t = &mut rec.tracks[track];
        if t.file.as_mut().map(|f| f.write_all(data)).is_none_or(|r| r.is_err()) {
            return Err(Some(Self::fail(&mut map, token, "Could not write the recording (is the disk full?).")));
        }
        t.bytes += data.len() as u64;
        rec.total += data.len() as u64;
        Ok(Progress { job_id: rec.job_id.clone(), total: rec.total })
    }

    /// Takes a recording out to save it. Only the first caller gets it.
    pub fn take(&self, tab: Option<&str>, token: &str) -> Option<Recording> {
        let mut map = self.map.lock().unwrap();
        match map.get(token) {
            Some(r) if tab.is_none_or(|t| t == r.tab) => map.remove(token),
            _ => None,
        }
    }

    /// The token and tab of a job's recording.
    pub fn find_job(&self, job_id: &str) -> Option<(String, String)> {
        let map = self.map.lock().unwrap();
        map.iter().find(|(_, r)| r.job_id == job_id).map(|(k, r)| (k.clone(), r.tab.clone()))
    }

    /// Ends a recording and throws it away (the user cancelled, or DRM).
    pub fn discard(&self, token: &str) -> Option<String> {
        let mut map = self.map.lock().unwrap();
        map.contains_key(token).then(|| Self::fail(&mut map, token, "").job_id)
    }

    /// Recordings whose tab was closed: (token, job).
    pub fn orphans(&self, tab_open: impl Fn(&str) -> bool) -> Vec<String> {
        let map = self.map.lock().unwrap();
        map.iter().filter(|(_, r)| !tab_open(&r.tab)).map(|(k, _)| k.clone()).collect()
    }
}

/// Removes temporary files a transfer or recording left behind when the app
/// stopped (`.tdl-rec-<token>` folders, `.tdl-<token>.part` files). Only
/// names that match exactly, with a 32-digit hex token, are touched.
pub fn cleanup_leftovers(dir: &Path) -> usize {
    let is_token = |s: &str| s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit());
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut removed = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let ok = if let Some(t) = name.strip_prefix(".tdl-rec-") {
            is_dir && is_token(t) && std::fs::remove_dir_all(&path).is_ok()
        } else if let Some(t) = name.strip_prefix(".tdl-").and_then(|r| r.strip_suffix(".part")) {
            !is_dir && is_token(t) && std::fs::remove_file(&path).is_ok()
        } else {
            false
        };
        removed += usize::from(ok);
    }
    removed
}

async fn ffmpeg_ok(ffmpeg: &Path, args: &[std::ffi::OsString]) -> Result<(), String> {
    let out = tokio::time::timeout(
        Duration::from_secs(60 * 60),
        tools::command(ffmpeg).args(args).stdout(Stdio::null()).stderr(Stdio::piped()).output(),
    )
    .await
    .map_err(|_| "ffmpeg took too long".to_string())?
    .map_err(|e| format!("Could not run ffmpeg: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("ffmpeg failed").to_string())
    }
}

fn os(args: &[&str]) -> Vec<std::ffi::OsString> {
    args.iter().map(|a| a.into()).collect()
}

/// Joins a track's parts (quality switches) into one file. Falls back to
/// the biggest part when they can't be joined.
async fn join_parts(ffmpeg: &Path, work: &Path, index: usize, t: &Track) -> PathBuf {
    if t.parts.len() == 1 {
        return t.parts[0].clone();
    }
    let list = work.join(format!("track{index}.txt"));
    let lines: String = t
        .parts
        .iter()
        .map(|p| format!("file '{}'\n", p.file_name().unwrap_or_default().to_string_lossy().replace('\'', "'\\''")))
        .collect();
    let joined = work.join(format!("track{index}-joined.{}", t.container.ext()));
    if std::fs::write(&list, lines).is_ok() {
        let mut args = os(&["-hide_banner", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i"]);
        args.push(list.into_os_string());
        args.extend(os(&["-c", "copy"]));
        args.push(joined.clone().into_os_string());
        match ffmpeg_ok(ffmpeg, &args).await {
            Ok(()) => return joined,
            Err(e) => log::warn!("joining the parts of a recorded track failed: {e}"),
        }
    }
    t.parts
        .iter()
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .cloned()
        .unwrap_or_else(|| t.parts[0].clone())
}

/// Turns a finished recording into one file in the download folder.
/// On failure the parts are kept in a visible folder, so nothing is lost.
pub async fn save(mut rec: Recording, ffmpeg: Option<PathBuf>) -> Result<PathBuf, String> {
    for t in &mut rec.tracks {
        if let Some(f) = t.file.take() {
            let _ = f.sync_all();
        }
    }
    let tracks: Vec<&Track> = rec.tracks.iter().filter(|t| t.bytes > t.init.len() as u64).collect();
    if tracks.is_empty() {
        let _ = std::fs::remove_dir_all(&rec.work);
        return Err("Nothing was recorded. Play the video while the recording runs.".into());
    }
    let all_webm = tracks.iter().all(|t| t.container == Container::Webm);
    let all_mp4 = tracks.iter().all(|t| t.container == Container::Mp4);
    let ext = if all_webm { "webm" } else if all_mp4 { "mp4" } else { "mkv" };
    let out = free_name(&rec.out_dir, &rec.stem, "recorded", ext);

    let keep_parts = |why: String| -> Result<PathBuf, String> {
        let folder = (1..1000)
            .map(|n| match n {
                1 => rec.out_dir.join(format!("{} [recording parts]", rec.stem)),
                n => rec.out_dir.join(format!("{} [recording parts] ({n})", rec.stem)),
            })
            .find(|p| !p.exists())
            .unwrap_or_else(|| rec.out_dir.join(format!("{} [recording parts]", rec.stem)));
        match std::fs::rename(&rec.work, &folder) {
            Ok(()) => Err(format!("{why} The recorded tracks are kept in \"{}\".", folder.display())),
            Err(_) => Err(why),
        }
    };

    let Some(ffmpeg) = ffmpeg else {
        if tracks.len() == 1 && tracks[0].parts.len() == 1 {
            std::fs::rename(&tracks[0].parts[0], &out).map_err(|e| format!("Could not save the recording: {e}"))?;
            let _ = std::fs::remove_dir_all(&rec.work);
            return Ok(out);
        }
        return keep_parts("ffmpeg is needed to join the recording's video and audio. Install it from Settings → Tools.".into());
    };

    let mut inputs = Vec::new();
    for (i, t) in rec.tracks.iter().enumerate().filter(|(_, t)| t.bytes > t.init.len() as u64) {
        inputs.push(join_parts(&ffmpeg, &rec.work, i, t).await);
    }
    let mut args = os(&["-hide_banner", "-loglevel", "error", "-n"]);
    for input in &inputs {
        args.push("-i".into());
        args.push(input.clone().into_os_string());
    }
    for i in 0..inputs.len() {
        args.push("-map".into());
        args.push(i.to_string().into());
    }
    args.extend(os(&["-c", "copy"]));
    if ext == "mp4" {
        args.extend(os(&["-movflags", "+faststart"]));
    }
    args.push(out.clone().into_os_string());
    match ffmpeg_ok(&ffmpeg, &args).await {
        Ok(()) if out.is_file() => {
            let _ = std::fs::remove_dir_all(&rec.work);
            Ok(out)
        }
        Ok(()) => keep_parts("ffmpeg did not write the recording.".into()),
        Err(e) => {
            let _ = std::fs::remove_file(&out);
            log::warn!("muxing a recording failed: {e}; tracks: {:?}", rec.tracks.iter().map(|t| &t.mime).collect::<Vec<_>>());
            keep_parts("The recorded tracks could not be joined into one file.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("tdl-rec-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn mp4_init(extra: &[u8]) -> Vec<u8> {
        let mut v = vec![0, 0, 0, 0x18];
        v.extend_from_slice(b"ftypiso6\0\0\0\0iso6mp41");
        v.extend_from_slice(&[0, 0, 0, 0x10]);
        v.extend_from_slice(b"moov");
        v.extend_from_slice(extra);
        v
    }

    #[test]
    fn recognises_init_segments() {
        assert_eq!(init_container(&mp4_init(b"avc1")), Some(Container::Mp4));
        assert_eq!(init_container(&[0x1A, 0x45, 0xDF, 0xA3, 1, 2]), Some(Container::Webm));
        // A media segment (moof/mdat) is not an init segment.
        let mut moof = vec![0, 0, 0, 0x10];
        moof.extend_from_slice(b"moofmfhd");
        assert_eq!(init_container(&moof), None);
        // ftyp without a moov is not enough.
        assert_eq!(init_container(b"\0\0\0\x18ftypisom\0\0\0\0"), None);
        assert_eq!(init_container(b"MZ\x90\0"), None);
    }

    #[test]
    fn spots_encrypted_streams() {
        assert!(!is_encrypted(&mp4_init(b"avc1avcC"), Container::Mp4));
        for marker in [&b"encv"[..], b"enca", b"sinf", b"tenc", b"pssh"] {
            assert!(is_encrypted(&mp4_init(marker), Container::Mp4), "{}", String::from_utf8_lossy(marker));
        }
        let mut webm = vec![0x1A, 0x45, 0xDF, 0xA3, 0x42, 0x86, 0x81, 0x01];
        assert!(!is_encrypted(&webm, Container::Webm));
        webm.extend_from_slice(&[0x6D, 0x80, 0x8C, 0x62, 0x40, 0x89, 0x50, 0x35, 0x86, 0x47, 0xE1, 0x81, 0x05]);
        assert!(is_encrypted(&webm, Container::Webm));
    }

    #[test]
    fn records_tracks_and_parts() {
        let d = temp_dir();
        let r = Recorders::default();
        let token = r.begin("job", "tab-1", &d, "Show").unwrap();
        let v_init = mp4_init(b"avc1");
        let a_init = mp4_init(b"mp4a");
        r.chunk("tab-1", &token, 0, ChunkKind::Init, Some("video/mp4; codecs=\"avc1.64001f\""), &v_init).unwrap();
        r.chunk("tab-1", &token, 1, ChunkKind::Init, Some("audio/mp4"), &a_init).unwrap();
        r.chunk("tab-1", &token, 0, ChunkKind::Media, None, b"moof-v1").unwrap();
        r.chunk("tab-1", &token, 1, ChunkKind::Media, None, b"moof-a1").unwrap();
        // The same init again (after a seek) does not start a new part...
        r.chunk("tab-1", &token, 0, ChunkKind::Init, None, &v_init).unwrap();
        // ...a different one (quality switch) does.
        let p = r.chunk("tab-1", &token, 0, ChunkKind::Init, None, &mp4_init(b"avc1-1080")).unwrap();
        assert_eq!(p.job_id, "job");
        let rec = r.take(Some("tab-1"), &token).unwrap();
        assert_eq!(rec.tracks.len(), 2);
        assert_eq!(rec.tracks[0].parts.len(), 2);
        assert_eq!(rec.tracks[0].mime, "video/mp4; codecs=\"avc1.64001f\"");
        assert!(r.take(None, &token).is_none(), "only the first caller gets it");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_what_does_not_fit() {
        let d = temp_dir();
        let r = Recorders::default();
        let init = mp4_init(b"avc1");

        let token = r.begin("j", "tab-1", &d, "x").unwrap();
        // Another tab or token: refused, recording untouched.
        assert_eq!(r.chunk("tab-2", &token, 0, ChunkKind::Init, None, &init), Err(None));
        assert_eq!(r.chunk("tab-1", "nope", 0, ChunkKind::Init, None, &init), Err(None));
        assert!(r.take(Some("tab-2"), &token).is_none());
        // Media before any init.
        let f = r.chunk("tab-1", &token, 0, ChunkKind::Media, None, b"moof").unwrap_err().unwrap();
        assert_eq!(f.job_id, "j");

        // Encrypted: ends the recording with the DRM message, and nothing stays on disk.
        let token = r.begin("j", "tab-1", &d, "x").unwrap();
        let f = r.chunk("tab-1", &token, 0, ChunkKind::Init, None, &mp4_init(b"encv....tenc")).unwrap_err().unwrap();
        assert_eq!(f.reason, DRM_REASON);
        assert_eq!(r.chunk("tab-1", &token, 0, ChunkKind::Init, None, &init), Err(None), "the recording is gone");

        // Not a stream; a track number that skips ahead; too many tracks.
        let token = r.begin("j", "tab-1", &d, "x").unwrap();
        assert!(r.chunk("tab-1", &token, 0, ChunkKind::Init, None, b"<html>").unwrap_err().is_some());
        let token = r.begin("j", "tab-1", &d, "x").unwrap();
        assert!(r.chunk("tab-1", &token, 2, ChunkKind::Init, None, &init).unwrap_err().is_some());
        let token = r.begin("j", "tab-1", &d, "x").unwrap();
        for i in 0..MAX_TRACKS {
            r.chunk("tab-1", &token, i, ChunkKind::Init, None, &init).unwrap();
        }
        assert!(r.chunk("tab-1", &token, MAX_TRACKS, ChunkKind::Init, None, &init).unwrap_err().is_some());

        // An oversize chunk.
        let token = r.begin("j", "tab-1", &d, "x").unwrap();
        r.chunk("tab-1", &token, 0, ChunkKind::Init, None, &init).unwrap();
        assert!(r.chunk("tab-1", &token, 0, ChunkKind::Media, None, &vec![0u8; MAX_CHUNK + 1]).unwrap_err().is_some());

        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "every refused recording was cleaned up");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn discards_and_finds_orphans() {
        let d = temp_dir();
        let r = Recorders::default();
        let token = r.begin("j1", "tab-1", &d, "x").unwrap();
        assert_eq!(r.find_job("j1"), Some((token.clone(), "tab-1".into())));
        assert_eq!(r.orphans(|tab| tab == "tab-1"), Vec::<String>::new());
        assert_eq!(r.orphans(|_| false), vec![token.clone()]);
        assert_eq!(r.discard(&token).as_deref(), Some("j1"));
        assert_eq!(r.discard(&token), None);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cleans_up_only_its_own_leftovers() {
        let d = temp_dir();
        let token = "0123456789abcdef0123456789abcdef";
        std::fs::create_dir(d.join(format!(".tdl-rec-{token}"))).unwrap();
        std::fs::write(d.join(format!(".tdl-rec-{token}")).join("track0-part0.mp4"), b"x").unwrap();
        std::fs::write(d.join(format!(".tdl-{token}.part")), b"x").unwrap();
        // Look-alikes and the user's own files stay.
        std::fs::write(d.join(".tdl-notatoken.part"), b"x").unwrap();
        std::fs::create_dir(d.join(".tdl-rec-mine")).unwrap();
        std::fs::write(d.join(format!(".tdl-rec-{token}.txt")), b"x").unwrap();
        std::fs::write(d.join("holiday.mp4"), b"x").unwrap();
        assert_eq!(cleanup_leftovers(&d), 2);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, vec![".tdl-notatoken.part".to_string(), format!(".tdl-rec-{token}.txt"), ".tdl-rec-mine".into(), "holiday.mp4".into()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn nothing_recorded_is_an_error() {
        let d = temp_dir();
        let r = Recorders::default();
        let token = r.begin("j", "tab-1", &d, "x").unwrap();
        r.chunk("tab-1", &token, 0, ChunkKind::Init, None, &mp4_init(b"avc1")).unwrap();
        let rec = r.take(None, &token).unwrap();
        assert!(save(rec, None).await.unwrap_err().contains("Nothing was recorded"));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Splits a fragmented MP4 into its init segment and the rest, like a
    /// player's appends.
    fn split_fmp4(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let at = bytes.windows(4).position(|w| w == b"moof").expect("a fragmented mp4") - 4;
        (bytes[..at].to_vec(), bytes[at..].to_vec())
    }

    /// Real streams: an H.264 video track and an AAC audio track recorded as
    /// a player would append them, with a quality switch in the video, are
    /// saved as one MP4 with both streams. Needs ffmpeg; skipped without it.
    #[tokio::test]
    async fn saves_real_tracks_with_ffmpeg() {
        let settings = crate::settings::Settings::default();
        let Some(ffmpeg) = tools::ffmpeg(&settings) else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let d = temp_dir();
        let make = |args: &[&str], name: &str| -> Option<Vec<u8>> {
            let path = d.join(name);
            let ok = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(args)
                .args(["-movflags", "frag_keyframe+empty_moov+default_base_moof", "-f", "mp4"])
                .arg(&path)
                .status()
                .is_ok_and(|s| s.success());
            ok.then(|| std::fs::read(&path).ok()).flatten()
        };
        let lo = make(&["-f", "lavfi", "-i", "testsrc=duration=2:size=160x90:rate=10", "-c:v", "libx264", "-pix_fmt", "yuv420p"], "lo.mp4");
        let hi = make(&["-f", "lavfi", "-i", "testsrc=duration=2:size=320x180:rate=10", "-c:v", "libx264", "-pix_fmt", "yuv420p"], "hi.mp4");
        let audio = make(&["-f", "lavfi", "-i", "sine=duration=4", "-c:a", "aac"], "a.mp4");
        let (Some(lo), Some(hi), Some(audio)) = (lo, hi, audio) else {
            eprintln!("this ffmpeg can't make the test streams; skipping");
            return;
        };
        let out_dir = d.join("out");
        std::fs::create_dir(&out_dir).unwrap();

        let r = Recorders::default();
        let token = r.begin("j", "tab-1", &out_dir, "Recorded show").unwrap();
        let (lo_init, lo_media) = split_fmp4(&lo);
        let (hi_init, hi_media) = split_fmp4(&hi);
        let (a_init, a_media) = split_fmp4(&audio);
        r.chunk("tab-1", &token, 0, ChunkKind::Init, Some("video/mp4"), &lo_init).unwrap();
        r.chunk("tab-1", &token, 1, ChunkKind::Init, Some("audio/mp4"), &a_init).unwrap();
        r.chunk("tab-1", &token, 0, ChunkKind::Media, None, &lo_media).unwrap();
        r.chunk("tab-1", &token, 1, ChunkKind::Media, None, &a_media).unwrap();
        r.chunk("tab-1", &token, 0, ChunkKind::Init, None, &hi_init).unwrap();
        r.chunk("tab-1", &token, 0, ChunkKind::Media, None, &hi_media).unwrap();

        let rec = r.take(Some("tab-1"), &token).unwrap();
        let saved = save(rec, Some(ffmpeg.clone())).await.unwrap();
        assert_eq!(saved, out_dir.join("Recorded show [recorded].mp4"));
        let probe = std::process::Command::new(ffmpeg.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }))
            .args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"])
            .arg(&saved)
            .output();
        if let Ok(p) = probe {
            let kinds = String::from_utf8_lossy(&p.stdout).to_string();
            assert!(kinds.contains("video") && kinds.contains("audio"), "both tracks in the file: {kinds}");
            // Both video parts (before and after the quality switch) are in it: ~4 s, not 2.
            let v = std::process::Command::new(ffmpeg.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }))
                .args(["-v", "error", "-select_streams", "v", "-count_packets", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"])
                .arg(&saved)
                .output()
                .unwrap();
            let frames: u32 = String::from_utf8_lossy(&v.stdout).trim().parse().unwrap_or(0);
            assert!(frames >= 38, "video frames from both parts (2 × 20): {frames}");
        }
        // Only the saved file is left: the temporary folder is gone.
        let left: Vec<_> = std::fs::read_dir(&out_dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
