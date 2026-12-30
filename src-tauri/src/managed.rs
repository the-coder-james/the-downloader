//! Managed copies of yt-dlp, ffmpeg (+ ffprobe) and Deno.
//!
//! On request the app downloads each tool from its official release (or, for
//! ffmpeg on macOS, from Martin Riedl's builds, which publish checksums),
//! checks the SHA-256 against the published checksum, extracts the binary
//! and moves it into `<app data>/bin`. Nothing is installed if any check
//! fails. A small manifest remembers what was installed, so updates can be
//! detected by comparing published checksums, without downloading.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;

use crate::state::now_ms;
use crate::tools;

const YTDLP: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const FFMPEG_BUILDS: &str = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest";
const MACOS_FFMPEG: &str = "https://ffmpeg.martin-riedl.de/redirect/latest/macos";
const DENO: &str = "https://github.com/denoland/deno/releases/latest/download";
/// N_m3u8DL-RE's file names carry a version and a date, so its latest
/// release is looked up through the GitHub API, which also gives each
/// file's SHA-256 digest.
const NRE_LATEST: &str = "https://api.github.com/repos/nilaoda/N_m3u8DL-RE/releases/latest";
const NRE_DOWNLOADS: &str = "https://github.com/nilaoda/N_m3u8DL-RE/releases/download/";

/// How often the managed yt-dlp is checked for a new release.
pub const YTDLP_CHECK_EVERY: Duration = Duration::from_secs(7 * 24 * 3600);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Tool {
    #[serde(rename = "yt-dlp")]
    YtDlp,
    #[serde(rename = "ffmpeg")]
    Ffmpeg,
    #[serde(rename = "deno")]
    Deno,
    /// Optional second engine for HLS/DASH streams yt-dlp can't read.
    #[serde(rename = "N_m3u8DL-RE")]
    Nre,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::YtDlp, Tool::Ffmpeg, Tool::Deno, Tool::Nre];

    pub fn name(self) -> &'static str {
        match self {
            Tool::YtDlp => "yt-dlp",
            Tool::Ffmpeg => "ffmpeg",
            Tool::Deno => "deno",
            Tool::Nre => "N_m3u8DL-RE",
        }
    }

    pub fn from_name(s: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.name() == s)
    }

    /// Executables this tool installs (without `.exe`).
    pub fn binaries(self) -> &'static [&'static str] {
        match self {
            Tool::YtDlp => &["yt-dlp"],
            Tool::Ffmpeg => &["ffmpeg", "ffprobe"],
            Tool::Deno => &["deno"],
            Tool::Nre => &["N_m3u8DL-RE"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Archive {
    Raw,
    Zip,
    TarXz,
    TarGz,
}

#[derive(Debug, Clone)]
enum Checksum {
    /// A file of `<sha256>  <name>` lines in the same release folder as the
    /// asset; take the line for `name`.
    /// With `sig`, the list must carry a valid signature from the tool's
    /// signing key (a file next to it), checked before any line is read.
    List { file: &'static str, name: String, sig: Option<&'static str> },
    /// A file next to the asset, named like it plus this suffix.
    Sidecar(&'static str),
    /// Already known: the digest GitHub's API gives for the release file.
    Known(String),
}

impl Checksum {
    /// Where the checksum lives, given the asset's pinned (versioned) URL.
    fn url(&self, asset_url: &str) -> String {
        match self {
            Checksum::List { file, .. } => match asset_url.rsplit_once('/') {
                Some((folder, _)) => format!("{folder}/{file}"),
                None => file.to_string(),
            },
            Checksum::Sidecar(suffix) => format!("{asset_url}{suffix}"),
            Checksum::Known(_) => String::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct Asset {
    url: String,
    archive: Archive,
    checksum: Checksum,
    /// Executables to take from this asset (without `.exe`).
    files: Vec<&'static str>,
}

fn unsupported(tool: Tool) -> String {
    format!(
        "There is no ready-made {} download for this system ({} {}). Install it yourself and set its path in Settings.",
        tool.name(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// The official downloads for this OS and CPU.
fn assets(tool: Tool) -> Result<Vec<Asset>, String> {
    assets_for(tool, std::env::consts::OS, std::env::consts::ARCH)
}

fn assets_for(tool: Tool, os: &str, arch: &str) -> Result<Vec<Asset>, String> {
    let arm = arch == "aarch64";
    match tool {
        Tool::YtDlp => {
            let file = match (os, arch) {
                ("macos", _) => "yt-dlp_macos",
                ("windows", "aarch64") => "yt-dlp_arm64.exe",
                ("windows", "x86_64") => "yt-dlp.exe",
                ("linux", "aarch64") => "yt-dlp_linux_aarch64",
                ("linux", "x86_64") => "yt-dlp_linux",
                _ => return Err(unsupported(tool)),
            };
            Ok(vec![Asset {
                url: format!("{YTDLP}/{file}"),
                archive: Archive::Raw,
                checksum: Checksum::List { file: "SHA2-256SUMS", name: file.into(), sig: Some("SHA2-256SUMS.sig") },
                files: vec!["yt-dlp"],
            }])
        }
        Tool::Ffmpeg => match os {
            "macos" => {
                let a = if arm { "arm64" } else { "amd64" };
                Ok(["ffmpeg", "ffprobe"]
                    .into_iter()
                    .map(|b| Asset {
                        url: format!("{MACOS_FFMPEG}/{a}/release/{b}.zip"),
                        archive: Archive::Zip,
                        checksum: Checksum::Sidecar(".sha256"),
                        files: vec![b],
                    })
                    .collect())
            }
            "windows" | "linux" => {
                let (file, archive) = match (os, arm) {
                    ("windows", false) => ("ffmpeg-master-latest-win64-gpl.zip", Archive::Zip),
                    ("windows", true) => ("ffmpeg-master-latest-winarm64-gpl.zip", Archive::Zip),
                    ("linux", false) => ("ffmpeg-master-latest-linux64-gpl.tar.xz", Archive::TarXz),
                    _ => ("ffmpeg-master-latest-linuxarm64-gpl.tar.xz", Archive::TarXz),
                };
                if !matches!(arch, "x86_64" | "aarch64") {
                    return Err(unsupported(tool));
                }
                Ok(vec![Asset {
                    url: format!("{FFMPEG_BUILDS}/{file}"),
                    archive,
                    checksum: Checksum::List { file: "checksums.sha256", name: file.into(), sig: None },
                    files: vec!["ffmpeg", "ffprobe"],
                }])
            }
            _ => Err(unsupported(tool)),
        },
        // Looked up when installing (nre_asset); here only whether there is a build.
        Tool::Nre => nre_platform(os, arch).map(|_| vec![]).ok_or_else(|| unsupported(tool)),
        Tool::Deno => {
            let triple = match (os, arch) {
                ("macos", "aarch64") => "aarch64-apple-darwin",
                ("macos", "x86_64") => "x86_64-apple-darwin",
                // Windows on ARM runs the x64 build through emulation.
                ("windows", _) => "x86_64-pc-windows-msvc",
                ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
                ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
                _ => return Err(unsupported(tool)),
            };
            Ok(vec![Asset {
                url: format!("{DENO}/deno-{triple}.zip"),
                archive: Archive::Zip,
                checksum: Checksum::Sidecar(".sha256sum"),
                files: vec!["deno"],
            }])
        }
    }
}

pub fn supported(tool: Tool) -> bool {
    assets(tool).is_ok()
}

/// The name N_m3u8DL-RE's release files use for this OS and CPU.
fn nre_platform(os: &str, arch: &str) -> Option<&'static str> {
    Some(match (os, arch) {
        ("macos", "aarch64") => "osx-arm64",
        ("macos", "x86_64") => "osx-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("linux", "x86_64") => "linux-x64",
        ("windows", "aarch64") => "win-arm64",
        ("windows", "x86_64") => "win-x64",
        _ => return None,
    })
}

/// Picks this platform's file from a GitHub "latest release" answer. Only a
/// file from the project's own release downloads, with a SHA-256 digest, is
/// accepted.
fn pick_nre_asset(release: &serde_json::Value, platform: &str) -> Result<(Asset, String), String> {
    let tag = release.get("tag_name").and_then(|t| t.as_str()).unwrap_or("").to_string();
    let wanted = format!("_{platform}_");
    let assets = release.get("assets").and_then(|a| a.as_array()).ok_or("The release lists no files")?;
    for a in assets {
        let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
        if !name.contains(&wanted) {
            continue;
        }
        let archive = if name.ends_with(".tar.gz") {
            Archive::TarGz
        } else if name.ends_with(".zip") {
            Archive::Zip
        } else {
            continue;
        };
        let url = a.get("browser_download_url").and_then(|u| u.as_str()).unwrap_or("");
        if !url.starts_with(NRE_DOWNLOADS) {
            return Err("The release file is not on the project's own download page".into());
        }
        let sha = a
            .get("digest")
            .and_then(|d| d.as_str())
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
            .ok_or("The release file has no published checksum, so it was not installed")?;
        return Ok((
            Asset { url: url.to_string(), archive, checksum: Checksum::Known(sha.to_ascii_lowercase()), files: vec!["N_m3u8DL-RE"] },
            tag,
        ));
    }
    Err(format!("The latest N_m3u8DL-RE release has no {platform} build"))
}

async fn nre_asset(client: &reqwest::Client) -> Result<Asset, String> {
    let platform = nre_platform(std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| unsupported(Tool::Nre))?;
    let text = client
        .get(NRE_LATEST)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Could not look up the latest N_m3u8DL-RE: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    pick_nre_asset(&json, platform).map(|(a, _)| a)
}

/// The files to download for a tool, with "latest" links looked up where needed.
async fn resolved_assets(client: &reqwest::Client, tool: Tool) -> Result<Vec<Asset>, String> {
    match tool {
        Tool::Nre => Ok(vec![nre_asset(client).await?]),
        _ => assets(tool),
    }
}

// ---------------------------------------------------------------- manifest

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagedEntry {
    /// SHA-256 of each downloaded asset, in `assets()` order.
    pub shas: Vec<String>,
    pub version: Option<String>,
    pub installed_at: u64,
    pub checked_at: u64,
    pub update_available: bool,
}

type Manifest = HashMap<String, ManagedEntry>;

static MANIFEST_LOCK: Mutex<()> = Mutex::new(());
static INSTALLING: Mutex<Option<HashSet<Tool>>> = Mutex::new(None);

pub fn bin_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("bin"))
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join("manifest.json")
}

fn read_manifest(dir: &Path) -> Manifest {
    std::fs::read_to_string(manifest_path(dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn edit_manifest(dir: &Path, f: impl FnOnce(&mut Manifest)) {
    let _guard = MANIFEST_LOCK.lock().unwrap();
    let mut m = read_manifest(dir);
    f(&mut m);
    if let Ok(text) = serde_json::to_string_pretty(&m) {
        let tmp = dir.join("manifest.json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, manifest_path(dir));
        }
    }
}

/// What the app installed for this tool, if it is still there.
pub fn entry(app: &AppHandle, tool: Tool) -> Option<ManagedEntry> {
    let dir = bin_dir(app)?;
    let all_present = tool.binaries().iter().all(|b| dir.join(tools::exe_name(b)).is_file());
    if !all_present {
        return None;
    }
    read_manifest(&dir).get(tool.name()).cloned()
}

pub fn is_installing(tool: Tool) -> bool {
    INSTALLING.lock().unwrap().as_ref().is_some_and(|s| s.contains(&tool))
}

struct InstallGuard(Tool);
impl InstallGuard {
    fn take(tool: Tool) -> Option<Self> {
        let mut g = INSTALLING.lock().unwrap();
        let set = g.get_or_insert_with(HashSet::new);
        set.insert(tool).then_some(InstallGuard(tool))
    }
}
impl Drop for InstallGuard {
    fn drop(&mut self) {
        if let Some(s) = INSTALLING.lock().unwrap().as_mut() {
            s.remove(&self.0);
        }
    }
}

// ---------------------------------------------------------------- progress

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ToolProgress {
    pub tool: Tool,
    /// "downloading" | "verifying" | "extracting" | "done" | "error"
    pub stage: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    /// 1-based part (macOS ffmpeg has two downloads).
    pub part: usize,
    pub parts: usize,
    pub message: Option<String>,
}

fn emit(app: &AppHandle, p: ToolProgress) {
    let _ = app.emit_to("main", "tool-progress", p);
}

// ---------------------------------------------------------------- helpers

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(15 * 60))
        .build()
        .map_err(|e| e.to_string())
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Finds `name` in a `<sha256>  <name>` list (also accepts `*name`).
pub fn parse_checksum_list(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        let file = file.rsplit('/').next().unwrap_or(file);
        (file == name && is_sha256(hash)).then(|| hash.to_ascii_lowercase())
    })
}

/// The first token of a sidecar checksum file.
pub fn parse_checksum_sidecar(text: &str) -> Option<String> {
    let hash = text.split_whitespace().next()?;
    is_sha256(hash).then(|| hash.to_ascii_lowercase())
}

async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
    client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Could not reach {}: {e}", host(url)))?
        .text()
        .await
        .map_err(|e| e.to_string())
}

async fn fetch_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let bytes = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Could not reach {}: {e}", host(url)))?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    Ok(bytes.to_vec())
}

/// yt-dlp's release signing key, from its repository (public.key), and its
/// fingerprint as gpg shows it. Kept in the app, so a release changed by
/// someone without yt-dlp's private key is refused even if its checksum list
/// was changed to match.
const YTDLP_SIGNING_KEY: &str = include_str!("keys/yt-dlp-signing-key.asc");
const YTDLP_KEY_FINGERPRINT: &str = "AC0CBBE6848D6A873464AF4E57CF65933B5A7581";

/// Checks yt-dlp's checksum list against its detached signature.
fn verify_ytdlp_signature(list: &[u8], signature: &[u8]) -> Result<(), String> {
    use pgp::composed::{Deserializable, DetachedSignature, SignedPublicKey};
    use pgp::types::KeyDetails;
    const REFUSED: &str = "The yt-dlp release is not signed with yt-dlp's key, so it was not installed";
    let (key, _) = SignedPublicKey::from_string(YTDLP_SIGNING_KEY).map_err(|e| format!("yt-dlp's signing key can't be read: {e}"))?;
    let fingerprint: String = key.fingerprint().as_bytes().iter().map(|b| format!("{b:02X}")).collect();
    if fingerprint != YTDLP_KEY_FINGERPRINT {
        return Err("yt-dlp's signing key in the app is not the expected one".into());
    }
    let sig = DetachedSignature::from_bytes(signature).map_err(|_| REFUSED.to_string())?;
    sig.verify(&key, list).map_err(|_| REFUSED.to_string())
}

fn host(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

/// The published SHA-256 for an asset at its pinned URL.
async fn expected_sha(client: &reqwest::Client, checksum: &Checksum, asset_url: &str) -> Result<String, String> {
    if let Checksum::Known(sha) = checksum {
        return Ok(sha.clone());
    }
    let list_url = checksum.url(asset_url);
    let text = fetch_text(client, &list_url).await?;
    match checksum {
        Checksum::List { name, sig, .. } => {
            if let Some(sig) = sig {
                let sig_url = match list_url.rsplit_once('/') {
                    Some((folder, _)) => format!("{folder}/{sig}"),
                    None => sig.to_string(),
                };
                let signature = fetch_bytes(client, &sig_url).await?;
                verify_ytdlp_signature(text.as_bytes(), &signature)?;
            }
            parse_checksum_list(&text, name).ok_or_else(|| format!("No published checksum for {name}"))
        }
        Checksum::Sidecar(_) => {
            parse_checksum_sidecar(&text).ok_or_else(|| "The published checksum file is not valid".to_string())
        }
        Checksum::Known(_) => unreachable!("handled above"),
    }
}

/// The versioned URL a "latest" link points to, without downloading it.
/// Follows `Location` headers by hand with GET (some hosts answer HEAD with
/// 404), but only while they stay on the same host: GitHub's last hop goes to
/// a signed storage URL that has no checksum file next to it. The body is
/// never read.
async fn resolve(url: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("TheDownloader/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let mut current = url::Url::parse(url).map_err(|e| e.to_string())?;
    for _ in 0..10 {
        let resp = client
            .get(current.clone())
            .send()
            .await
            .map_err(|e| format!("Could not reach {}: {e}", host(current.as_str())))?;
        let status = resp.status();
        if status.is_redirection() {
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("Redirect without a location")?;
            let next = current.join(location).map_err(|e| e.to_string())?;
            if next.host_str() != current.host_str() {
                return Ok(current.to_string());
            }
            current = next;
            continue;
        }
        if !status.is_success() {
            return Err(format!("{} answered {status}", host(current.as_str())));
        }
        return Ok(current.to_string());
    }
    Err("Too many redirects".into())
}

/// Streams a download to `dest`, hashing as it goes. Returns (sha256, final URL).
async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    on_progress: impl Fn(u64, Option<u64>),
) -> Result<String, String> {
    let mut resp = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Download failed from {}: {e}", host(url)))?;
    let total = resp.content_length();
    let mut file = tokio::fs::File::create(dest).await.map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut done: u64 = 0;
    let mut last = Instant::now() - Duration::from_secs(1);
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Download interrupted: {e}"))? {
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        done += chunk.len() as u64;
        if last.elapsed() > Duration::from_millis(150) {
            last = Instant::now();
            on_progress(done, total);
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    Ok(to_hex(&hasher.finalize()))
}

/// Takes the wanted executables out of an archive into `dest_dir`. Only the
/// file name of each entry is used, so paths inside the archive can never
/// write outside `dest_dir`.
fn extract(archive: &Path, kind: Archive, wanted: &[&str], dest_dir: &Path) -> Result<(), String> {
    let names: Vec<String> = wanted.iter().map(|w| tools::exe_name(w)).collect();
    let mut found: HashSet<String> = HashSet::new();
    match kind {
        Archive::Raw => {
            std::fs::copy(archive, dest_dir.join(&names[0])).map_err(|e| e.to_string())?;
            found.insert(names[0].clone());
        }
        Archive::Zip => {
            let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
            let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Bad zip file: {e}"))?;
            for i in 0..zip.len() {
                let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
                if !entry.is_file() {
                    continue;
                }
                let name = entry.name().map_err(|e| e.to_string())?.to_string();
                let base = name.rsplit(['/', '\\']).next().unwrap_or(&name).to_string();
                if names.contains(&base) && !found.contains(&base) {
                    let mut out = std::fs::File::create(dest_dir.join(&base)).map_err(|e| e.to_string())?;
                    std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                    found.insert(base);
                }
            }
        }
        Archive::TarXz | Archive::TarGz => {
            let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
            let reader: Box<dyn std::io::Read> = if kind == Archive::TarXz {
                Box::new(xz2::read::XzDecoder::new(file))
            } else {
                Box::new(flate2::read::GzDecoder::new(file))
            };
            let mut tar = tar::Archive::new(reader);
            for entry in tar.entries().map_err(|e| e.to_string())? {
                let mut entry = entry.map_err(|e| e.to_string())?;
                if !entry.header().entry_type().is_file() {
                    continue;
                }
                let path = entry.path().map_err(|e| e.to_string())?.into_owned();
                let Some(base) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
                if names.contains(&base) && !found.contains(&base) {
                    let mut out = std::fs::File::create(dest_dir.join(&base)).map_err(|e| e.to_string())?;
                    std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                    found.insert(base);
                }
            }
        }
    }
    for n in &names {
        if !found.contains(n) {
            return Err(format!("{n} was not in the download"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dest_dir.join(n), std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Moves `src` over `dst`. A running executable cannot be overwritten on
/// Windows but can be renamed, so the old one is moved aside first.
fn replace(src: &Path, dst: &Path) -> std::io::Result<()> {
    let old = dst.with_extension("old");
    if dst.exists() {
        let _ = std::fs::remove_file(&old);
        std::fs::rename(dst, &old)?;
    }
    std::fs::rename(src, dst)?;
    let _ = std::fs::remove_file(&old);
    Ok(())
}

/// Removes leftovers from interrupted installs.
pub fn cleanup(app: &AppHandle) {
    let Some(dir) = bin_dir(app) else { return };
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        if name.starts_with(".staging-") {
            let _ = std::fs::remove_dir_all(&path);
        } else if name.ends_with(".old") {
            let _ = std::fs::remove_file(&path);
        }
    }
}

// ---------------------------------------------------------------- install / update

/// Downloads, verifies and installs a tool. Returns its version.
pub async fn install(app: &AppHandle, tool: Tool) -> Result<Option<String>, String> {
    let Some(_guard) = InstallGuard::take(tool) else {
        return Err(format!("{} is already being installed", tool.name()));
    };
    let result = install_inner(app, tool).await;
    match &result {
        Ok(version) => {
            log::info!("installed {} {}", tool.name(), version.as_deref().unwrap_or("?"));
            emit(app, ToolProgress {
                tool,
                stage: "done".into(),
                downloaded: 0,
                total: None,
                part: 0,
                parts: 0,
                message: version.clone(),
            });
        }
        Err(e) => {
            log::warn!("installing {} failed: {e}", tool.name());
            emit(app, ToolProgress {
                tool,
                stage: "error".into(),
                downloaded: 0,
                total: None,
                part: 0,
                parts: 0,
                message: Some(e.clone()),
            });
        }
    }
    result
}

async fn install_inner(app: &AppHandle, tool: Tool) -> Result<Option<String>, String> {
    let assets = resolved_assets(&client()?, tool).await?;
    let dir = bin_dir(app).ok_or("No app data folder")?;
    tokio::fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;
    let staging = dir.join(format!(".staging-{}", uuid::Uuid::new_v4().simple()));
    tokio::fs::create_dir_all(&staging).await.map_err(|e| e.to_string())?;

    let result = async {
        let client = client()?;
        let parts = assets.len();
        let mut shas = Vec::new();
        for (i, asset) in assets.iter().enumerate() {
            let download_path = staging.join(format!("download-{i}"));
            // Pin "latest" to a version first, so the file and its checksum
            // always belong to the same release.
            let url = resolve(&asset.url).await?;
            let sha = download(&client, &url, &download_path, |downloaded, total| {
                emit(app, ToolProgress {
                    tool,
                    stage: "downloading".into(),
                    downloaded,
                    total,
                    part: i + 1,
                    parts,
                    message: None,
                })
            })
            .await?;
            emit(app, ToolProgress {
                tool,
                stage: "verifying".into(),
                downloaded: 0,
                total: None,
                part: i + 1,
                parts,
                message: None,
            });
            let expected = expected_sha(&client, &asset.checksum, &url).await?;
            if !expected.eq_ignore_ascii_case(&sha) {
                return Err(format!(
                    "The {} download did not match its published checksum, so it was not installed. Try again later.",
                    tool.name()
                ));
            }
            shas.push(sha);
            emit(app, ToolProgress {
                tool,
                stage: "extracting".into(),
                downloaded: 0,
                total: None,
                part: i + 1,
                parts,
                message: None,
            });
            let (archive, files, out) = (asset.archive, asset.files.clone(), staging.clone());
            tokio::task::spawn_blocking(move || extract(&download_path, archive, &files, &out))
                .await
                .map_err(|e| e.to_string())??;
        }
        for bin in tool.binaries() {
            let name = tools::exe_name(bin);
            replace(&staging.join(&name), &dir.join(&name))
                .map_err(|e| format!("Could not replace {name} (is a download running?): {e}"))?;
        }
        Ok::<Vec<String>, String>(shas)
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let shas = result?;

    let main_bin = dir.join(tools::exe_name(tool.binaries()[0]));
    let version = tools::version_of(tool.name(), &main_bin).await;
    let now = now_ms();
    edit_manifest(&dir, |m| {
        m.insert(
            tool.name().into(),
            ManagedEntry { shas, version: version.clone(), installed_at: now, checked_at: now, update_available: false },
        );
    });
    Ok(version)
}

/// Compares the published checksums with what is installed. Only works for
/// tools the app installed.
pub async fn check_update(app: &AppHandle, tool: Tool) -> Result<bool, String> {
    let dir = bin_dir(app).ok_or("No app data folder")?;
    let current = entry(app, tool).ok_or_else(|| format!("{} was not installed by the app", tool.name()))?;
    let client = client()?;
    let mut available = false;
    for (i, asset) in resolved_assets(&client, tool).await?.iter().enumerate() {
        let pinned = resolve(&asset.url).await?;
        let latest = expected_sha(&client, &asset.checksum, &pinned).await?;
        if current.shas.get(i).map(|s| !s.eq_ignore_ascii_case(&latest)).unwrap_or(true) {
            available = true;
        }
    }
    let now = now_ms();
    edit_manifest(&dir, |m| {
        if let Some(e) = m.get_mut(tool.name()) {
            e.checked_at = now;
            e.update_available = available;
        }
    });
    Ok(available)
}

pub fn remove(app: &AppHandle, tool: Tool) -> Result<(), String> {
    if is_installing(tool) {
        return Err(format!("{} is being installed", tool.name()));
    }
    let dir = bin_dir(app).ok_or("No app data folder")?;
    for bin in tool.binaries() {
        let p = dir.join(tools::exe_name(bin));
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("Could not remove {}: {e}", p.display()))?;
        }
    }
    edit_manifest(&dir, |m| {
        m.remove(tool.name());
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "uses the network"]
    async fn real_ytdlp_release_is_signed() {
        let asset = &assets_for(Tool::YtDlp, "macos", "aarch64").unwrap()[0];
        let pinned = resolve(&asset.url).await.unwrap();
        let client = reqwest::Client::builder().user_agent("TheDownloader-test").build().unwrap();
        let sha = expected_sha(&client, &asset.checksum, &pinned).await.unwrap();
        assert_eq!(sha.len(), 64, "{pinned}");
    }

    #[test]
    fn checks_ytdlp_signatures() {
        // A real release's checksum list and signature (yt-dlp 2026.12.12).
        let list = include_bytes!("keys/testdata/SHA2-256SUMS");
        let sig = include_bytes!("keys/testdata/SHA2-256SUMS.sig");
        assert_eq!(verify_ytdlp_signature(list, sig), Ok(()));
        // One changed checksum, or no real signature, is refused.
        let mut changed = list.to_vec();
        let at = changed.iter().position(|b| b.is_ascii_hexdigit()).unwrap();
        changed[at] = if changed[at] == b'0' { b'1' } else { b'0' };
        assert!(verify_ytdlp_signature(&changed, sig).is_err());
        assert!(verify_ytdlp_signature(list, b"not a signature").is_err());
        assert!(verify_ytdlp_signature(list, &[]).is_err());
    }

    const H: &str = "1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1";

    #[test]
    fn parses_checksum_lists() {
        let text = format!("{H}  yt-dlp_macos\n{}  yt-dlp.exe\n", "a".repeat(64));
        assert_eq!(parse_checksum_list(&text, "yt-dlp_macos").as_deref(), Some(H));
        assert_eq!(parse_checksum_list(&text, "yt-dlp.exe"), Some("a".repeat(64)));
        assert_eq!(parse_checksum_list(&text, "yt-dlp"), None);
        assert_eq!(parse_checksum_list(&format!("{H} *x.zip"), "x.zip").as_deref(), Some(H));
        assert_eq!(parse_checksum_list("nothex  x.zip", "x.zip"), None);
    }

    #[test]
    fn checksum_lives_next_to_the_pinned_asset() {
        let list = Checksum::List { file: "SHA2-256SUMS", name: "yt-dlp_macos".into(), sig: None };
        assert_eq!(
            list.url("https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_macos"),
            "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/SHA2-256SUMS"
        );
        assert_eq!(Checksum::Sidecar(".sha256").url("https://h/x/ffmpeg.zip"), "https://h/x/ffmpeg.zip.sha256");
    }

    #[test]
    fn parses_sidecars() {
        assert_eq!(parse_checksum_sidecar(&format!("{H}  ffmpeg.zip\n")).as_deref(), Some(H));
        assert_eq!(parse_checksum_sidecar(&H.to_uppercase()).as_deref(), Some(H));
        assert_eq!(parse_checksum_sidecar("<html>404</html>"), None);
    }

    #[test]
    fn has_assets_for_every_desktop_target() {
        for os in ["macos", "windows", "linux"] {
            for arch in ["x86_64", "aarch64"] {
                assert!(nre_platform(os, arch).is_some(), "{os} {arch} N_m3u8DL-RE");
                for tool in Tool::ALL.into_iter().filter(|t| *t != Tool::Nre) {
                    let a = assets_for(tool, os, arch).unwrap_or_else(|e| panic!("{os} {arch}: {e}"));
                    let files: Vec<&str> = a.iter().flat_map(|x| x.files.clone()).collect();
                    assert_eq!(files, tool.binaries(), "{os} {arch} {tool:?}");
                }
            }
        }
        assert!(assets_for(Tool::YtDlp, "freebsd", "x86_64").is_err());
    }

    fn nre_release() -> serde_json::Value {
        let asset = |name: &str, digest: Option<&str>| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("{NRE_DOWNLOADS}v0.6.0-beta/{name}"),
                "digest": digest,
            })
        };
        serde_json::json!({
            "tag_name": "v0.6.0-beta",
            "assets": [
                asset("N_m3u8DL-RE_v0.6.0-beta_android-bionic-x64_20260629.tar.gz", Some(&format!("sha256:{H}"))),
                asset("N_m3u8DL-RE_v0.6.0-beta_linux-musl-x64_20260629.tar.gz", Some(&format!("sha256:{H}"))),
                asset("N_m3u8DL-RE_v0.6.0-beta_linux-x64_20260629.tar.gz", Some(&format!("sha256:{}", H.to_uppercase()))),
                asset("N_m3u8DL-RE_v0.6.0-beta_win-x64_20260629.zip", Some(&format!("sha256:{H}"))),
                asset("N_m3u8DL-RE_v0.6.0-beta_osx-arm64_20260629.tar.gz", None),
            ]
        })
    }

    #[test]
    fn picks_the_right_nre_file() {
        let r = nre_release();
        let (a, tag) = pick_nre_asset(&r, "linux-x64").unwrap();
        assert!(a.url.ends_with("_linux-x64_20260629.tar.gz"), "not the musl or android build: {}", a.url);
        assert_eq!(a.archive, Archive::TarGz);
        assert!(matches!(&a.checksum, Checksum::Known(h) if h == H));
        assert_eq!(tag, "v0.6.0-beta");
        assert_eq!(pick_nre_asset(&r, "win-x64").unwrap().0.archive, Archive::Zip);
        // No digest: refused. No build: refused.
        assert!(pick_nre_asset(&r, "osx-arm64").unwrap_err().contains("checksum"));
        assert!(pick_nre_asset(&r, "linux-arm64").is_err());
        // A file hosted anywhere else: refused.
        let mut elsewhere = nre_release();
        elsewhere["assets"][2]["browser_download_url"] = "https://example.com/N_m3u8DL-RE_linux-x64_.tar.gz".into();
        assert!(pick_nre_asset(&elsewhere, "linux-x64").is_err());
    }

    #[test]
    fn extracts_from_tar_gz() {
        let dir = std::env::temp_dir().join(format!("tdl-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.tar.gz");
        {
            let gz = flate2::write::GzEncoder::new(std::fs::File::create(&path).unwrap(), flate2::Compression::fast());
            let mut tar = tar::Builder::new(gz);
            let body = b"#!/bin/sh\necho 0.6.0+abc\n";
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            // Its release archives hold N_m3u8DL-RE.exe on Windows.
            tar.append_data(&mut h, tools::exe_name("N_m3u8DL-RE"), &body[..]).unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        extract(&path, Archive::TarGz, &["N_m3u8DL-RE"], &out).unwrap();
        assert!(out.join(tools::exe_name("N_m3u8DL-RE")).is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_only_takes_wanted_file_names() {
        let dir = std::env::temp_dir().join(format!("tdl-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("a.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut w = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let entry = format!("pkg/bin/../../../evil/{}", tools::exe_name("ffmpeg"));
            w.start_file(entry, opts).unwrap();
            std::io::Write::write_all(&mut w, b"bin").unwrap();
            w.start_file("pkg/readme.txt", opts).unwrap();
            std::io::Write::write_all(&mut w, b"txt").unwrap();
            w.finish().unwrap();
        }
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        extract(&zip_path, Archive::Zip, &["ffmpeg"], &out).unwrap();
        // A path-traversal entry lands inside `out` under its plain name.
        assert_eq!(std::fs::read(out.join(tools::exe_name("ffmpeg"))).unwrap(), b"bin");
        assert!(!dir.join("evil").exists());
        assert!(extract(&zip_path, Archive::Zip, &["deno"], &out).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_nested_binaries_from_tar_xz() {
        let dir = std::env::temp_dir().join(format!("tdl-tar-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("ffmpeg.tar.xz");
        {
            let xz = xz2::write::XzEncoder::new(std::fs::File::create(&archive).unwrap(), 6);
            let mut tar = tar::Builder::new(xz);
            for (name, body) in [("ffmpeg", b"ff".as_slice()), ("ffprobe", b"fp"), ("ffplay", b"no")] {
                let mut header = tar::Header::new_gnu();
                header.set_size(body.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                let path = format!("ffmpeg-master-latest-linux64-gpl/bin/{}", tools::exe_name(name));
                tar.append_data(&mut header, path, body).unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap();
        }
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        extract(&archive, Archive::TarXz, &["ffmpeg", "ffprobe"], &out).unwrap();
        assert_eq!(std::fs::read(out.join(tools::exe_name("ffmpeg"))).unwrap(), b"ff");
        assert_eq!(std::fs::read(out.join(tools::exe_name("ffprobe"))).unwrap(), b"fp");
        assert!(!out.join(tools::exe_name("ffplay")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Installs N_m3u8DL-RE as the app does: latest release from the GitHub
    /// API, download, digest check, unpack, run. Uses the network (~6 MB):
    /// `cargo test -- --ignored real_nre_install`.
    #[tokio::test]
    #[ignore = "downloads a real tool from the internet"]
    async fn real_nre_install() {
        let client = client().unwrap();
        let dir = std::env::temp_dir().join(format!("tdl-real-nre-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let asset = nre_asset(&client).await.unwrap();
        println!("N_m3u8DL-RE <- {}", asset.url);
        let file = dir.join("download");
        let url = resolve(&asset.url).await.unwrap();
        let sha = download(&client, &url, &file, |_, _| {}).await.unwrap();
        assert_eq!(sha, expected_sha(&client, &asset.checksum, &url).await.unwrap(), "digest");
        extract(&file, asset.archive, &asset.files, &dir).unwrap();
        let version = tools::version_of("N_m3u8DL-RE", &dir.join(tools::exe_name("N_m3u8DL-RE"))).await;
        println!("version {version:?}");
        assert!(version.is_some_and(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()) && !v.contains('+')));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Downloads the real tools for this machine, checks them against the
    /// published checksums, extracts them and runs them. Uses the network
    /// (~200 MB): run with `cargo test -- --ignored real_tool_downloads`.
    #[tokio::test]
    #[ignore]
    async fn real_tool_downloads() {
        let client = client().unwrap();
        let dir = std::env::temp_dir().join(format!("tdl-real-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        for tool in Tool::ALL {
            for (i, asset) in resolved_assets(&client, tool).await.unwrap().iter().enumerate() {
                let file = dir.join(format!("{}-{i}", tool.name()));
                let url = resolve(&asset.url).await.unwrap();
                println!("{} <- {url}", tool.name());
                let sha = download(&client, &url, &file, |_, _| {}).await.unwrap();
                let expected = expected_sha(&client, &asset.checksum, &url).await.unwrap();
                assert_eq!(sha, expected, "{} checksum", tool.name());
                extract(&file, asset.archive, &asset.files, &dir).unwrap();
            }
            let bin = dir.join(tools::exe_name(tool.binaries()[0]));
            let version = tools::version_of(tool.name(), &bin).await;
            println!("{}: {:?}", tool.name(), version);
            assert!(version.is_some(), "{} runs", tool.name());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
