//! The optional second engine, N_m3u8DL-RE (ADR-0011), for HLS and DASH
//! streams yt-dlp can't read.
//!
//! It is only used when the user picks "Try the other engine" for a stream
//! address. The app never passes any of its decryption options (`--key`,
//! `--key-text-file`, `--custom-hls-key`, `--custom-hls-method`,
//! `--decryption-*`). N_m3u8DL-RE does not say when a stream is DRM-protected
//! (it would download the encrypted data), so the app reads the manifest
//! itself first and refuses protected streams:
//!
//! * DASH and Smooth Streaming: any `ContentProtection` / `Protection` element;
//! * HLS: `#EXT-X-KEY`/`#EXT-X-SESSION-KEY` with a SAMPLE-AES method or a key
//!   format other than `identity` (FairPlay, Widevine, PlayReady...), in the
//!   master playlist and in the first media playlists. Plain AES-128 with an
//!   ordinary key file is standard HLS, not DRM, and is allowed (yt-dlp
//!   handles it the same way).

use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::Url;

/// The message for a protected stream.
pub const DRM_REASON: &str =
    "This stream is DRM-protected. The Downloader does not remove DRM, so it cannot be saved.";

const MAX_MANIFEST: usize = 4 * 1024 * 1024;
/// Variant and rendition playlists checked (all of them, up to this many).
const MAX_CHILD_PLAYLISTS: usize = 32;

/// When one of them can't be read: not checked, so not downloaded.
pub const UNCHECKED: &str = "Part of this stream could not be checked for DRM, so it was not downloaded.";

/// Why a manifest counts as DRM-protected, or None.
pub fn manifest_drm(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("<mpd") || lower.contains(":mpd") {
        // Also with a namespace prefix (<mpd:ContentProtection>, <cenc:pssh>).
        let protected = ["contentprotection", "pssh", "default_kid", "mspr:pro"].iter().any(|m| lower.contains(m));
        return protected.then_some("DASH ContentProtection");
    }
    if lower.contains("<smoothstreamingmedia") {
        return (lower.contains("<protection") || lower.contains("protectionheader")).then_some("Smooth Streaming protection");
    }
    for line in text.lines().map(str::trim) {
        let Some(attrs) = line.strip_prefix("#EXT-X-KEY:").or_else(|| line.strip_prefix("#EXT-X-SESSION-KEY:")) else {
            continue;
        };
        let method = attr(attrs, "METHOD").unwrap_or_default().to_ascii_uppercase();
        if method.starts_with("SAMPLE-AES") || method == "ISO-23001-7" {
            return Some("HLS SAMPLE-AES");
        }
        if let Some(format) = attr(attrs, "KEYFORMAT") {
            if !format.eq_ignore_ascii_case("identity") && method != "NONE" {
                return Some("HLS key system");
            }
        }
    }
    None
}

/// An attribute of an HLS tag: `METHOD=AES-128,URI="k.key"`.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    while !rest.is_empty() {
        let (key, after) = rest.split_once('=')?;
        let (value, next) = if let Some(quoted) = after.strip_prefix('"') {
            let end = quoted.find('"')?;
            (&quoted[..end], quoted[end + 1..].trim_start_matches(','))
        } else {
            match after.split_once(',') {
                Some((v, n)) => (v, n),
                None => (after, ""),
            }
        };
        if key.trim().eq_ignore_ascii_case(name) {
            return Some(value.to_string());
        }
        rest = next;
    }
    None
}

/// Media playlists a master playlist points to (variants and renditions).
pub fn hls_children(text: &str, base: &Url) -> Vec<Url> {
    let mut out = vec![];
    let mut next_is_variant = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("#EXT-X-STREAM-INF") {
            next_is_variant = true;
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-MEDIA:") {
            if let Some(u) = attr(attrs, "URI").and_then(|u| base.join(&u).ok()) {
                out.push(u);
            }
            continue;
        }
        if next_is_variant && !line.is_empty() && !line.starts_with('#') {
            if let Ok(u) = base.join(line) {
                out.push(u);
            }
            next_is_variant = false;
        }
    }
    out.retain(|u| matches!(u.scheme(), "http" | "https"));
    out.dedup();
    out
}

async fn fetch(client: &reqwest::Client, url: &Url, referer: Option<&str>) -> Result<String, String> {
    let mut req = client.get(url.clone());
    if let Some(r) = referer {
        req = req.header(reqwest::header::REFERER, r);
    }
    let mut resp = req.send().await.and_then(|r| r.error_for_status()).map_err(|e| format!("Could not read the stream address: {e}"))?;
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_MANIFEST {
            return Err("The stream address returned something too large to be a playlist.".into());
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Reads the manifest (and, for an HLS master playlist, its first media
/// playlists) and refuses protected streams.
pub async fn check_manifest(url: &str, referer: Option<&str>) -> Result<(), String> {
    let url = Url::parse(url).map_err(|e| e.to_string())?;
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; TheDownloader)")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let text = fetch(&client, &url, referer).await?;
    if let Some(why) = manifest_drm(&text) {
        log::info!("refused a protected stream ({why})");
        return Err(DRM_REASON.into());
    }
    if text.contains("#EXT-X-STREAM-INF") || text.contains("#EXT-X-MEDIA:") {
        // Every variant and rendition: N_m3u8DL-RE picks the best one itself.
        let mut fetches = tokio::task::JoinSet::new();
        for child in hls_children(&text, &url).into_iter().take(MAX_CHILD_PLAYLISTS) {
            let (client, referer) = (client.clone(), referer.map(str::to_string));
            fetches.spawn(async move { fetch(&client, &child, referer.as_deref()).await });
        }
        while let Some(done) = fetches.join_next().await {
            let Ok(Ok(t)) = done else {
                log::info!("refused a stream: one of its playlists could not be read");
                return Err(UNCHECKED.into());
            };
            if let Some(why) = manifest_drm(&t) {
                log::info!("refused a protected stream ({why})");
                return Err(DRM_REASON.into());
            }
        }
    }
    Ok(())
}

/// The command line. The URL is checked to be http(s) before this.
/// It always takes the best video and audio (`--auto-select`).
pub fn args(url: &str, referer: Option<&str>, save_dir: &Path, save_name: &str, tmp_dir: &Path, ffmpeg: Option<&Path>) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> = vec![url.into()];
    a.extend(["--save-dir".into(), save_dir.as_os_str().to_owned()]);
    a.extend(["--save-name".into(), save_name.into()]);
    a.extend(["--tmp-dir".into(), tmp_dir.as_os_str().to_owned()]);
    for flag in ["--auto-select", "--no-log", "--no-ansi-color", "--disable-update-check", "--write-meta-json", "false"] {
        a.push(flag.into());
    }
    if let Some(r) = referer {
        a.extend(["-H".into(), format!("Referer: {r}").into()]);
        if let Ok(origin) = Url::parse(r).map(|u| u.origin().ascii_serialization()) {
            if origin != "null" {
                a.extend(["-H".into(), format!("Origin: {origin}").into()]);
            }
        }
    }
    if let Some(ff) = ffmpeg {
        a.extend(["--ffmpeg-binary-path".into(), ff.as_os_str().to_owned()]);
        a.extend(["-M".into(), "format=mp4".into()]);
    }
    a
}

#[derive(Debug, PartialEq)]
pub struct Progress {
    pub percent: f64,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
}

fn size(s: &str) -> Option<u64> {
    let (num, unit) = s.split_at(s.find(|c: char| c.is_ascii_alphabetic())?);
    let n: f64 = num.parse().ok()?;
    let mult = match unit {
        "B" => 1.0,
        "KB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * mult) as u64)
}

/// The end of `text`, at most `max` bytes, starting on a character boundary.
pub fn tail(text: &str, max: usize) -> &str {
    let mut at = text.len().saturating_sub(max);
    while !text.is_char_boundary(at) {
        at += 1;
    }
    &text[at..]
}

/// The last progress reading in a piece of its console output, which redraws
/// one line instead of printing new ones: "… 2/3 66.67% 14.61MB/43.82MB9.54MBps00:00:00".
pub fn parse_progress(text: &str) -> Option<Progress> {
    let pct_at = text.rfind('%')?;
    // Just after the last character that isn't part of the number (it can be
    // a multi-byte character of the progress bar).
    let start = text[..pct_at]
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_ascii_digit() || *c == '.'))
        .map(|(i, c)| i + c.len_utf8())?;
    let percent: f64 = text[start..pct_at].parse().ok()?;
    // Sizes come right after: "14.61MB/43.82MB".
    let after = text[pct_at + 1..].trim_start();
    let token: String = after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '/').collect();
    let (downloaded, total) = match token.split_once('/') {
        Some((d, t)) => {
            let t_end = t.find("B").map(|i| i + 1).unwrap_or(t.len());
            (size(d), size(&t[..t_end]))
        }
        None => (None, None),
    };
    Some(Progress { percent: percent.clamp(0.0, 100.0), downloaded, total })
}

/// The finished file: `<save_name>.<ext>` in `dir`.
pub fn output_file(dir: &Path, save_name: &str) -> Option<PathBuf> {
    const EXTS: &[&str] = &["mp4", "mkv", "ts", "m4a", "aac", "mp3", "webm", "flac", "ogg", "mka"];
    EXTS.iter().map(|e| dir.join(format!("{save_name}.{e}"))).find(|p| p.is_file())
}

/// Whether a downloaded MP4 turned out encrypted (the manifest said nothing,
/// or the server answered the check differently). Such a file can't be
/// played, and is not kept. Reads the MP4's structure, not its media data,
/// so compressed video can never look like a marker by chance.
pub fn output_encrypted(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(), "mp4" | "m4a" | "m4v") {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    // Top-level boxes, to find the index ("moov"), wherever it is.
    let mut at = 0u64;
    while at + 8 <= len {
        let mut head = [0u8; 16];
        if f.seek(SeekFrom::Start(at)).is_err() || f.read_exact(&mut head[..8]).is_err() {
            return false;
        }
        let mut size = u32::from_be_bytes(head[..4].try_into().unwrap()) as u64;
        let mut header = 8;
        if size == 1 {
            if f.read_exact(&mut head[8..16]).is_err() {
                return false;
            }
            size = u64::from_be_bytes(head[8..16].try_into().unwrap());
            header = 16;
        } else if size == 0 {
            size = len - at;
        }
        if size < header {
            return false;
        }
        if &head[4..8] == b"moov" {
            let body = size - header;
            if body > 64 * 1024 * 1024 {
                return false;
            }
            let mut moov = vec![0u8; body as usize];
            return f.read_exact(&mut moov).is_ok() && boxes_declare_protection(&moov, 0);
        }
        at += size;
    }
    false
}

/// Walks MP4 boxes: protection is declared by a `pssh` box, or by a sample
/// entry of type `encv`/`enca` (which carries `sinf`) inside `stsd`.
fn boxes_declare_protection(data: &[u8], depth: usize) -> bool {
    const CONTAINERS: &[&[u8; 4]] = &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"mvex", b"edts", b"udta"];
    if depth > 8 {
        return false;
    }
    let mut at = 0usize;
    while at + 8 <= data.len() {
        let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let kind: &[u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        let end = if size == 0 { data.len() } else { at.saturating_add(size).min(data.len()) };
        if size != 0 && size < 8 {
            return false;
        }
        let body = &data[at + 8..end];
        match kind {
            b"pssh" | b"encv" | b"enca" | b"sinf" => return true,
            // stsd: version/flags and an entry count, then sample entries.
            b"stsd" if body.len() >= 8 && boxes_declare_protection(&body[8..], depth + 1) => return true,
            k if CONTAINERS.contains(&k) && boxes_declare_protection(body, depth + 1) => return true,
            _ => {}
        }
        at = end;
    }
    false
}

/// A save name whose results don't exist yet (" (2)", " (3)"...).
pub fn free_save_name(dir: &Path, stem: &str) -> String {
    (1..1000)
        .map(|n| if n == 1 { format!("{stem} [stream]") } else { format!("{stem} [stream] ({n})") })
        .find(|name| output_file(dir, name).is_none())
        .unwrap_or_else(|| format!("{stem} [stream]"))
}

/// The most useful error text in its output.
pub fn error_text(output: &str) -> Option<String> {
    let lines = output.split(['\n', '\r']);
    let crash = output
        .split("Unhandled exception: ")
        .nth(1)
        .map(|rest| format!("N_m3u8DL-RE crashed: {}", rest.split(['\n', '\r']).next().unwrap_or("").trim().chars().take(240).collect::<String>()));
    lines
        .flat_map(|l| l.split(" ERROR: ").skip(1).chain(l.split("ERROR :").skip(1)))
        .map(|e| e.trim().chars().take(300).collect::<String>())
        .filter(|e| !e.is_empty())
        .last()
        .or(crash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_drm_in_manifests() {
        let widevine = r#"<?xml version="1.0"?><MPD xmlns="urn:mpeg:dash:schema:mpd:2011"><Period><AdaptationSet>
            <ContentProtection value="cenc" schemeIdUri="urn:mpeg:dash:mp4protection:2011"/>
            <ContentProtection schemeIdUri="urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed"/></AdaptationSet></Period></MPD>"#;
        assert!(manifest_drm(widevine).is_some());
        assert!(manifest_drm(r#"<MPD><Period><AdaptationSet mimeType="video/mp4"/></Period></MPD>"#).is_none());
        assert!(manifest_drm("<SmoothStreamingMedia><Protection><ProtectionHeader/></Protection></SmoothStreamingMedia>").is_some());

        let clear = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nseg1.ts\n";
        assert!(manifest_drm(clear).is_none());
        let aes = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://k.test/key\",IV=0x1\n#EXTINF:6,\nseg1.ts\n";
        assert!(manifest_drm(aes).is_none(), "plain AES-128 is not DRM");
        let identity = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\",KEYFORMAT=\"identity\"\n";
        assert!(manifest_drm(identity).is_none());
        let fairplay = "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n";
        assert!(manifest_drm(fairplay).is_some());
        let widevine_hls = "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:text/plain;base64,AAA\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"\n";
        assert!(manifest_drm(widevine_hls).is_some());
        let session = "#EXTM3U\n#EXT-X-SESSION-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv.m3u8\n";
        assert!(manifest_drm(session).is_some());
        let other_format_aes = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\",KEYFORMAT=\"com.microsoft.playready\"\n";
        assert!(manifest_drm(other_format_aes).is_some());
    }

    /// An MP4 box.
    fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend_from_slice(body);
        b
    }

    #[test]
    fn spots_encrypted_results_by_structure() {
        let entry = |kind: &[u8; 4]| {
            let stsd = [&[0u8; 8][..], &mp4_box(kind, &[0u8; 20])].concat();
            mp4_box(b"moov", &mp4_box(b"trak", &mp4_box(b"mdia", &mp4_box(b"minf", &mp4_box(b"stbl", &mp4_box(b"stsd", &stsd))))))
        };
        let d = std::env::temp_dir().join(format!("tdl-enc-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        let file = |name: &str, parts: &[Vec<u8>]| {
            let p = d.join(name);
            std::fs::write(&p, parts.concat()).unwrap();
            p
        };
        // Media data full of the markers is not a declaration.
        let noisy = b"xxencvxxtencxxsinfxxpsshxx".repeat(1000);
        let clear = file("clear.mp4", &[mp4_box(b"ftyp", b"isom"), mp4_box(b"mdat", &noisy), entry(b"avc1")]);
        assert!(!output_encrypted(&clear), "markers in the media data don't count");
        let encrypted = file("enc.mp4", &[mp4_box(b"ftyp", b"isom"), entry(b"encv"), mp4_box(b"mdat", &noisy)]);
        assert!(output_encrypted(&encrypted));
        let pssh = file("pssh.mp4", &[mp4_box(b"ftyp", b"isom"), mp4_box(b"moov", &mp4_box(b"pssh", &[0u8; 30])), mp4_box(b"mdat", b"x")]);
        assert!(output_encrypted(&pssh));
        let other = file("enc.ts", &[entry(b"encv")]);
        assert!(!output_encrypted(&other), "only MP4 files are read");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_real_clear_mp4_is_kept() {
        let Some(ffmpeg) = crate::tools::ffmpeg(&crate::settings::Settings::default()) else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let d = std::env::temp_dir().join(format!("tdl-clear-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        for (name, extra) in [("plain.mp4", vec![]), ("faststart.mp4", vec!["-movflags", "+faststart"]), ("fragmented.mp4", vec!["-movflags", "frag_keyframe+empty_moov"])] {
            let out = d.join(name);
            let ok = std::process::Command::new(&ffmpeg)
                .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=25", "-f", "lavfi", "-i", "sine", "-t", "2", "-c:v", "libx264", "-c:a", "aac"])
                .args(&extra)
                .arg(&out)
                .status()
                .is_ok_and(|s| s.success());
            assert!(ok, "ffmpeg made {name}");
            assert!(!output_encrypted(&out), "{name} is clear");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn spots_namespaced_dash_protection() {
        let prefixed = r#"<?xml version="1.0"?><mpd:MPD xmlns:mpd="urn:mpeg:dash:schema:mpd:2011"><mpd:Period><mpd:AdaptationSet><mpd:ContentProtection schemeIdUri="urn:mpeg:dash:mp4protection:2011"/></mpd:AdaptationSet></mpd:Period></mpd:MPD>"#;
        assert!(manifest_drm(prefixed).is_some());
        let pssh_only = r#"<MPD><Period><AdaptationSet><cenc:pssh>AAAA</cenc:pssh></AdaptationSet></Period></MPD>"#;
        assert!(manifest_drm(pssh_only).is_some());
        assert!(manifest_drm(r#"<MPD><Period><AdaptationSet mimeType="video/mp4"/></Period></MPD>"#).is_none());
    }

    #[test]
    fn finds_media_playlists() {
        let base = Url::parse("https://cdn.test/show/master.m3u8").unwrap();
        let master = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",URI=\"audio/en.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\n360p.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2000000\nhttps://other.test/720p.m3u8\n";
        let kids: Vec<String> = hls_children(master, &base).into_iter().map(|u| u.to_string()).collect();
        assert_eq!(kids, vec!["https://cdn.test/show/audio/en.m3u8", "https://cdn.test/show/360p.m3u8", "https://other.test/720p.m3u8"]);
        assert!(hls_children("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nfile:///etc/passwd\n", &base).is_empty());
    }

    #[test]
    fn never_cuts_inside_a_character() {
        // The progress bar is made of "━" (3 bytes): every cut length must work.
        let out = "Vid 1920x1080 | 6221 Kbps ━━━━━━━━━━━━ 2/3 66.67% 14.61MB/43.82MB9.54MBps00:00:00".repeat(40);
        for max in 0..=out.len() + 3 {
            let t = tail(&out, max);
            assert!(t.len() <= max && out.ends_with(t));
            let _ = parse_progress(t);
        }
        // A bar glued to the number, with no space before it.
        let glued = parse_progress("━━━━━━100.00% 43.82MB/43.82MB").unwrap();
        assert_eq!(glued.percent, 100.0);
        assert_eq!(parse_progress("━━%"), None);
    }

    #[test]
    fn reads_progress_from_redraws() {
        let out = "Vid 1920x1080 | 6221 Kbps ━━━━ 1/3 33.33% -0.00Bps --:--:--Vid 1920x1080 | 6221 Kbps ━━━━ 2/3 66.67% 14.61MB/43.82MB9.54MBps00:00:00";
        let p = parse_progress(out).unwrap();
        assert_eq!(p.percent, 66.67);
        assert_eq!(p.downloaded, Some((14.61 * 1024.0 * 1024.0) as u64));
        assert_eq!(p.total, Some((43.82 * 1024.0 * 1024.0) as u64));
        let done = parse_progress("━━━━3/3 100.00%23.85MB - 00:00:00").unwrap();
        assert_eq!(done.percent, 100.0);
        assert!(parse_progress("09:28:28 INFO : Loading URL").is_none());
    }

    #[test]
    fn never_passes_decryption_options() {
        let a = args("https://cdn.test/m.m3u8", Some("https://site.test/watch"), Path::new("/dl"), "Show [stream]", Path::new("/tmp/x"), Some(Path::new("/bin/ffmpeg")));
        let s: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        assert_eq!(s[0], "https://cdn.test/m.m3u8");
        for forbidden in ["--key", "--key-text-file", "--custom-hls-key", "--custom-hls-method", "--decryption-engine", "--decryption-binary-path", "--mp4-real-time-decryption"] {
            assert!(!s.iter().any(|x| x == forbidden), "{forbidden}");
        }
        assert!(s.contains(&"--disable-update-check".to_string()));
        assert!(s.contains(&"Referer: https://site.test/watch".to_string()));
        assert!(s.contains(&"Origin: https://site.test".to_string()));
        assert!(s.windows(2).any(|w| w[0] == "-M" && w[1] == "format=mp4"));

        // A page title is never read as an option or a file of options.
        for title in ["--key=00112233:44556677", "-k x", "@/etc/passwd", " --decryption-engine FFMPEG", ".@-x"] {
            let stem = crate::blobsave::file_stem(title);
            assert!(!stem.starts_with('-') && !stem.starts_with('@'), "{title} -> {stem}");
            let a = args("https://cdn.test/m.m3u8", None, Path::new("/dl"), &stem, Path::new("/tmp/x"), None);
            let s: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
            let name = s.iter().position(|x| x == "--save-name").map(|i| &s[i + 1]).unwrap();
            assert_eq!(name, &stem);
        }
    }

    #[test]
    fn names_and_errors() {
        let d = std::env::temp_dir().join(format!("tdl-nre-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_save_name(&d, "Show"), "Show [stream]");
        std::fs::write(d.join("Show [stream].mp4"), b"x").unwrap();
        assert_eq!(free_save_name(&d, "Show"), "Show [stream] (2)");
        assert_eq!(output_file(&d, "Show [stream]"), Some(d.join("Show [stream].mp4")));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(
            error_text("10:00:00.000 INFO : Loading URL\n10:00:01.000 ERROR: The remote server returned an error: (403) Forbidden.").as_deref(),
            Some("The remote server returned an error: (403) Forbidden.")
        );
        assert_eq!(error_text("all fine"), None);
        assert_eq!(
            error_text("09:35:44 INFO : Binary merging...Unhandled exception: System.ArgumentException: Offset and length were out of bounds.\n   at Spectre.Console").as_deref(),
            Some("N_m3u8DL-RE crashed: System.ArgumentException: Offset and length were out of bounds.")
        );
    }
}
