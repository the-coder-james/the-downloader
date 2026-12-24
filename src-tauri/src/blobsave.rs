//! Saving a "whole-file" blob: a video a page holds in memory as one `Blob`
//! and plays from a `blob:` URL (not a MediaSource stream, which comes from
//! a manifest yt-dlp can fetch).
//!
//! The page has the bytes, so the page must send them. This is the one place
//! where a remote page writes data into the app, so it is kept narrow:
//!
//! * a transfer starts only when the user asks in the app's own window
//!   (`blob_save`, main window only); it gets a random token and is tied to
//!   one tab;
//! * the tab sends chunks (`blob_chunk`, raw bytes, at most 8 MiB each) in
//!   order, then `blob_done`; anything from another tab, with a wrong token,
//!   out of order or past the size cap is refused and ends the transfer;
//! * the first bytes must be a known audio/video container; the file
//!   extension comes from those bytes, never from the page;
//! * the file is written under a temporary name in the download folder and
//!   gets its final name (cleaned-up title, never overwriting) when complete;
//! * a transfer that stops sending for a minute is dropped.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAX_CHUNK: usize = 8 * 1024 * 1024;
pub const MAX_TOTAL: u64 = 4 * 1024 * 1024 * 1024;
pub const IDLE_LIMIT: Duration = Duration::from_secs(60);

/// The container a file starts with, as a file extension.
pub fn sniff(head: &[u8]) -> Option<&'static str> {
    let at = |i: usize, sig: &[u8]| head.get(i..i + sig.len()) == Some(sig);
    if at(4, b"ftyp") {
        return Some(match head.get(8..12) {
            Some(b"qt  ") => "mov",
            Some(b"M4A ") | Some(b"M4B ") => "m4a",
            _ => "mp4",
        });
    }
    if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        let window = &head[..head.len().min(64)];
        let webm = window.windows(4).any(|w| w == b"webm");
        return Some(if webm { "webm" } else { "mkv" });
    }
    if at(0, b"OggS") {
        return Some("ogg");
    }
    if at(0, b"FLV\x01") {
        return Some("flv");
    }
    if at(0, b"fLaC") {
        return Some("flac");
    }
    if at(0, b"RIFF") && at(8, b"WAVE") {
        return Some("wav");
    }
    if at(0, b"RIFF") && at(8, b"AVI ") {
        return Some("avi");
    }
    // MPEG-TS: a sync byte every 188 bytes.
    if head.len() >= 377 && head[0] == 0x47 && head[188] == 0x47 && head[376] == 0x47 {
        return Some("ts");
    }
    if at(0, b"ID3") || (head.len() >= 2 && head[0] == 0xFF && matches!(head[1], 0xFB | 0xF3 | 0xF2)) {
        return Some("mp3");
    }
    None
}

/// One path component for the saved file, from the page's title.
pub fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .take(150)
        .collect();
    // Also no leading "-" or "@": the name is passed to N_m3u8DL-RE, which
    // would read "--key=…" as an option and "@file" as a file of options.
    let trimmed = cleaned
        .trim_start_matches(|c: char| c == '.' || c == '-' || c == '@' || c.is_whitespace())
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() { "video".to_string() } else { trimmed.to_string() }
}

/// `dir/stem [tag].ext`, or with " (2)", " (3)"... if that name is taken.
pub fn free_name(dir: &Path, stem: &str, tag: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem} [{tag}].{ext}"));
    if !first.exists() {
        return first;
    }
    (2..1000)
        .map(|n| dir.join(format!("{stem} [{tag}] ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

struct Transfer {
    job_id: String,
    tab: String,
    dir: PathBuf,
    stem: String,
    part: PathBuf,
    file: Option<File>,
    received: u64,
    total: Option<u64>,
    ext: Option<&'static str>,
    last: Instant,
}

/// What a chunk did, for the job's progress.
#[derive(Debug, PartialEq)]
pub struct Progress {
    pub job_id: String,
    pub received: u64,
    pub total: Option<u64>,
}

/// A transfer that ended badly: the job to fail and why.
#[derive(Debug, PartialEq)]
pub struct Failure {
    pub job_id: String,
    pub reason: String,
}

#[derive(Default)]
pub struct Transfers {
    map: Mutex<HashMap<String, Transfer>>,
}

impl Transfers {
    /// Starts a transfer for `job_id` from tab `tab`. Returns its token.
    pub fn begin(&self, job_id: &str, tab: &str, dir: &Path, title: &str) -> Result<String, String> {
        if !dir.is_dir() {
            return Err(format!("The download folder does not exist: {}", dir.display()));
        }
        let token = uuid::Uuid::new_v4().simple().to_string();
        let part = dir.join(format!(".tdl-{token}.part"));
        self.map.lock().unwrap().insert(
            token.clone(),
            Transfer {
                job_id: job_id.into(),
                tab: tab.into(),
                dir: dir.into(),
                stem: file_stem(title),
                part,
                file: None,
                received: 0,
                total: None,
                ext: None,
                last: Instant::now(),
            },
        );
        Ok(token)
    }

    /// Ends a transfer and deletes its partial file. Returns its job id.
    fn abort_token(map: &mut HashMap<String, Transfer>, token: &str) -> Option<String> {
        let t = map.remove(token)?;
        drop(t.file);
        let _ = std::fs::remove_file(&t.part);
        Some(t.job_id)
    }

    fn fail(&self, map: &mut HashMap<String, Transfer>, token: &str, reason: &str) -> Failure {
        let job_id = Self::abort_token(map, token).unwrap_or_default();
        Failure { job_id, reason: reason.into() }
    }

    /// Stops the transfer for a job (the user cancelled it).
    pub fn cancel_job(&self, job_id: &str) -> bool {
        let mut map = self.map.lock().unwrap();
        let token = map.iter().find(|(_, t)| t.job_id == job_id).map(|(k, _)| k.clone());
        token.and_then(|t| Self::abort_token(&mut map, &t)).is_some()
    }

    /// Writes one chunk. Any problem ends the transfer (Err carries the job to fail).
    pub fn chunk(&self, tab: &str, token: &str, offset: u64, total: Option<u64>, data: &[u8]) -> Result<Progress, Option<Failure>> {
        let mut map = self.map.lock().unwrap();
        let Some(t) = map.get_mut(token) else { return Err(None) };
        // Another tab can't add to (or end) this transfer.
        if t.tab != tab {
            return Err(None);
        }
        if data.is_empty() || data.len() > MAX_CHUNK {
            return Err(Some(self.fail(&mut map, token, "The page sent a chunk of the wrong size.")));
        }
        if offset != t.received {
            return Err(Some(self.fail(&mut map, token, "The page sent the video out of order.")));
        }
        if let Some(total) = total {
            if total > MAX_TOTAL || t.total.is_some_and(|known| known != total) {
                return Err(Some(self.fail(&mut map, token, "The video is too large to save this way (over 4 GB).")));
            }
            t.total = Some(total);
        }
        if t.received + data.len() as u64 > t.total.unwrap_or(MAX_TOTAL).min(MAX_TOTAL) {
            return Err(Some(self.fail(&mut map, token, "The page sent more data than it announced.")));
        }
        if t.received == 0 {
            match sniff(data) {
                Some(ext) => t.ext = Some(ext),
                None => return Err(Some(self.fail(&mut map, token, "This is not a video or audio file the app knows, so it was not saved."))),
            }
            match File::create(&t.part) {
                Ok(f) => t.file = Some(f),
                Err(e) => return Err(Some(self.fail(&mut map, token, &format!("Could not create the file: {e}")))),
            }
        }
        let written = t.file.as_mut().map(|f| f.write_all(data));
        if !matches!(written, Some(Ok(()))) {
            return Err(Some(self.fail(&mut map, token, "Could not write the file (is the disk full?).")));
        }
        t.received += data.len() as u64;
        t.last = Instant::now();
        Ok(Progress { job_id: t.job_id.clone(), received: t.received, total: t.total })
    }

    /// The page says it sent everything (`size` bytes), or failed (`error`).
    /// Returns the job id and the saved file.
    pub fn finish(&self, tab: &str, token: &str, size: u64, error: Option<&str>) -> Result<(String, PathBuf), Option<Failure>> {
        let mut map = self.map.lock().unwrap();
        match map.get(token) {
            Some(t) if t.tab == tab => {}
            _ => return Err(None),
        }
        if let Some(e) = error {
            let reason = format!("The page could not read the video: {}", e.chars().take(200).collect::<String>());
            return Err(Some(self.fail(&mut map, token, &reason)));
        }
        let t = map.get(token).expect("checked above");
        if size == 0 || t.received != size || t.ext.is_none() {
            return Err(Some(self.fail(&mut map, token, "The video arrived incomplete.")));
        }
        let mut t = map.remove(token).expect("checked above");
        if let Some(f) = t.file.take() {
            let _ = f.sync_all();
        }
        let target = free_name(&t.dir, &t.stem, "blob", t.ext.unwrap_or("mp4"));
        match std::fs::rename(&t.part, &target) {
            Ok(()) => Ok((t.job_id, target)),
            Err(e) => {
                let _ = std::fs::remove_file(&t.part);
                Err(Some(Failure { job_id: t.job_id, reason: format!("Could not save the file: {e}") }))
            }
        }
    }

    /// Drops transfers that stopped sending. Returns their jobs.
    pub fn sweep(&self, idle: Duration) -> Vec<Failure> {
        let mut map = self.map.lock().unwrap();
        let stale: Vec<String> = map.iter().filter(|(_, t)| t.last.elapsed() > idle).map(|(k, _)| k.clone()).collect();
        stale
            .iter()
            .map(|token| self.fail(&mut map, token, "The page stopped sending the video. Is its tab still open?"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_head() -> Vec<u8> {
        let mut v = vec![0, 0, 0, 0x18];
        v.extend_from_slice(b"ftypisom");
        v.extend_from_slice(&[0u8; 100]);
        v
    }

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("tdl-blob-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn sniffs_containers() {
        assert_eq!(sniff(&mp4_head()), Some("mp4"));
        let mut qt = mp4_head();
        qt[8..12].copy_from_slice(b"qt  ");
        assert_eq!(sniff(&qt), Some("mov"));
        let mut webm = vec![0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x84];
        webm.extend_from_slice(b"webm");
        assert_eq!(sniff(&webm), Some("webm"));
        assert_eq!(sniff(&[0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0, 0]), Some("mkv"));
        assert_eq!(sniff(b"OggS\0\x02"), Some("ogg"));
        assert_eq!(sniff(b"ID3\x04\0"), Some("mp3"));
        let mut ts = vec![0u8; 400];
        ts[0] = 0x47;
        ts[188] = 0x47;
        ts[376] = 0x47;
        assert_eq!(sniff(&ts), Some("ts"));
        assert_eq!(sniff(b"MZ\x90\0 a windows program"), None);
        assert_eq!(sniff(b"<html>"), None);
        assert_eq!(sniff(b"PK\x03\x04"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn names_are_safe_and_free() {
        assert_eq!(file_stem("My clip: part 1/2"), "My clip_ part 1_2");
        assert_eq!(file_stem("../.."), "_");
        assert_eq!(file_stem("  ...  "), "video");
        let d = temp_dir();
        assert_eq!(free_name(&d, "a", "blob", "mp4"), d.join("a [blob].mp4"));
        std::fs::write(d.join("a [blob].mp4"), b"x").unwrap();
        assert_eq!(free_name(&d, "a", "blob", "mp4"), d.join("a [blob] (2).mp4"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn saves_a_complete_transfer() {
        let d = temp_dir();
        let t = Transfers::default();
        let token = t.begin("job1", "tab-1", &d, "Clip").unwrap();
        let head = mp4_head();
        let p = t.chunk("tab-1", &token, 0, Some(head.len() as u64 + 3), &head).unwrap();
        assert_eq!(p.received, head.len() as u64);
        t.chunk("tab-1", &token, head.len() as u64, None, b"end").unwrap();
        let (job, path) = t.finish("tab-1", &token, head.len() as u64 + 3, None).unwrap();
        assert_eq!(job, "job1");
        assert_eq!(path, d.join("Clip [blob].mp4"));
        assert_eq!(std::fs::read(&path).unwrap().len(), head.len() + 3);
        assert!(std::fs::read_dir(&d).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_what_does_not_fit() {
        let d = temp_dir();
        let t = Transfers::default();
        let head = mp4_head();

        // Another tab, or a made-up token: refused, transfer untouched.
        let token = t.begin("j", "tab-1", &d, "x").unwrap();
        assert_eq!(t.chunk("tab-2", &token, 0, None, &head), Err(None));
        assert_eq!(t.chunk("tab-1", "nope", 0, None, &head), Err(None));
        assert_eq!(t.finish("tab-2", &token, 1, None), Err(None));
        // Not a media file: ends the transfer and fails the job.
        let f = t.chunk("tab-1", &token, 0, None, b"MZ\x90\0 program").unwrap_err().unwrap();
        assert_eq!(f.job_id, "j");
        assert_eq!(t.chunk("tab-1", &token, 0, None, &head), Err(None), "the transfer is gone");

        // Out of order.
        let token = t.begin("j", "tab-1", &d, "x").unwrap();
        t.chunk("tab-1", &token, 0, None, &head).unwrap();
        assert!(t.chunk("tab-1", &token, 5, None, b"zz").unwrap_err().is_some());

        // More than announced, or a changed total.
        let token = t.begin("j", "tab-1", &d, "x").unwrap();
        t.chunk("tab-1", &token, 0, Some(head.len() as u64), &head).unwrap();
        assert!(t.chunk("tab-1", &token, head.len() as u64, None, b"more").unwrap_err().is_some());
        let token = t.begin("j", "tab-1", &d, "x").unwrap();
        assert!(t.chunk("tab-1", &token, 0, Some(MAX_TOTAL + 1), &head).unwrap_err().is_some());

        // Too big a chunk.
        let token = t.begin("j", "tab-1", &d, "x").unwrap();
        assert!(t.chunk("tab-1", &token, 0, None, &vec![0u8; MAX_CHUNK + 1]).unwrap_err().is_some());

        // Finished early, or the page reports an error.
        let token = t.begin("j", "tab-1", &d, "x").unwrap();
        t.chunk("tab-1", &token, 0, None, &head).unwrap();
        assert!(t.finish("tab-1", &token, 9999, None).unwrap_err().is_some());
        let token = t.begin("j", "tab-1", &d, "x").unwrap();
        let f = t.finish("tab-1", &token, 0, Some("NotReadableError")).unwrap_err().unwrap();
        assert!(f.reason.contains("NotReadableError"));

        // Nothing is left behind in the folder.
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cancels_and_sweeps() {
        let d = temp_dir();
        let t = Transfers::default();
        let token = t.begin("j1", "tab-1", &d, "x").unwrap();
        t.chunk("tab-1", &token, 0, None, &mp4_head()).unwrap();
        assert!(t.cancel_job("j1"));
        assert!(!t.cancel_job("j1"));
        t.begin("j2", "tab-1", &d, "x").unwrap();
        assert!(t.sweep(Duration::from_secs(60)).is_empty());
        let gone = t.sweep(Duration::ZERO);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].job_id, "j2");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_folder_is_reported() {
        let t = Transfers::default();
        assert!(t.begin("j", "tab-1", Path::new("/no/such/folder/for/tdl"), "x").is_err());
    }
}
