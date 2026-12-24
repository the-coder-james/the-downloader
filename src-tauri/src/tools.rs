//! Finds the external tools (yt-dlp, ffmpeg, deno) and reports their versions.
//!
//! Search order: the path set in Settings, then the app's own managed copy
//! (see managed.rs), then PATH, then the usual package-manager folders.
//! Apps started from Finder or a desktop launcher do not inherit the shell's
//! PATH, which is why those folders are searched too.

use serde::Serialize;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use tauri::AppHandle;

use crate::managed::{self, Tool};
use crate::settings::Settings;

static MANAGED_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Called once at start-up with `<app data>/bin`.
pub fn init(managed_dir: PathBuf) {
    let _ = MANAGED_DIR.set(managed_dir);
}

fn extra_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
        dirs.push("/opt/local/bin".into());
    }
    if cfg!(target_os = "linux") {
        dirs.push("/usr/local/bin".into());
        dirs.push("/usr/bin".into());
        dirs.push("/snap/bin".into());
    }
    if let Some(h) = &home {
        dirs.push(h.join(".local/bin"));
        dirs.push(h.join(".deno/bin"));
        if cfg!(windows) {
            dirs.push(h.join("scoop/shims"));
            dirs.push(h.join("AppData/Local/Microsoft/WinGet/Links"));
        }
    }
    dirs
}

/// PATH for child processes: the managed folder first (so yt-dlp finds the
/// app's deno and ffprobe), then the inherited PATH, then the extra folders.
pub fn child_path_env() -> OsString {
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(m) = MANAGED_DIR.get() {
        paths.push(m.clone());
    }
    if let Some(p) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&p) {
            if !paths.contains(&d) {
                paths.push(d);
            }
        }
    }
    for d in extra_dirs() {
        if !paths.contains(&d) {
            paths.push(d);
        }
    }
    std::env::join_paths(paths).unwrap_or_default()
}

pub fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Custom,
    Managed,
    System,
}

/// Where a tool is and where that copy came from. A custom path that does
/// not exist counts as not found, so a typo is visible in Settings.
pub fn locate(name: &str, configured: &str) -> Option<(PathBuf, Source)> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        return p.is_file().then_some((p, Source::Custom));
    }
    let file = exe_name(name);
    if let Some(p) = MANAGED_DIR.get().map(|d| d.join(&file)).filter(|p| p.is_file()) {
        return Some((p, Source::Managed));
    }
    if let Ok(p) = which::which(name) {
        return Some((p, Source::System));
    }
    extra_dirs().into_iter().map(|d| d.join(&file)).find(|p| p.is_file()).map(|p| (p, Source::System))
}

pub fn find(name: &str, configured: &str) -> Option<PathBuf> {
    locate(name, configured).map(|(p, _)| p)
}

pub fn ytdlp(s: &Settings) -> Option<PathBuf> {
    find("yt-dlp", &s.ytdlp_path)
}

/// The oldest yt-dlp the app runs. Earlier versions have known security
/// problems in options the app uses: CVE-2026-50023 (subtitles, fixed in
/// 2026.06.09). Raise this when a new advisory affects the app's options.
pub const YTDLP_MIN: &str = "2026.06.09";

/// "2026.03.17" or a nightly "2026.03.17.123456" as comparable numbers.
fn ytdlp_date(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.trim().split('.').map(|p| p.parse::<u32>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// Whether a yt-dlp version is older than `YTDLP_MIN`. Unknown formats are not.
pub fn ytdlp_too_old(version: &str) -> bool {
    matches!((ytdlp_date(version), ytdlp_date(YTDLP_MIN)), (Some(v), Some(min)) if v < min)
}

/// The yt-dlp to run, refused when it is too old. Versions are remembered per
/// file (path, size and change time), so this runs `--version` once per copy.
pub async fn ytdlp_usable(s: &Settings) -> Result<PathBuf, String> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    type Key = (PathBuf, u64, Option<std::time::SystemTime>);
    static SEEN: OnceLock<Mutex<HashMap<Key, Option<String>>>> = OnceLock::new();

    let bin = ytdlp(s).ok_or("yt-dlp was not found. Install it from Settings → Tools, or set its path there.")?;
    let meta = std::fs::metadata(&bin).ok();
    let key = (bin.clone(), meta.as_ref().map_or(0, |m| m.len()), meta.and_then(|m| m.modified().ok()));
    let seen = SEEN.get_or_init(Default::default);
    let cached = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key).cloned();
    let version = match cached {
        Some(v) => v,
        None => {
            let v = version_of("yt-dlp", &bin).await;
            seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key, v.clone());
            v
        }
    };
    match version {
        Some(v) if ytdlp_too_old(&v) => Err(format!(
            "This yt-dlp ({v}) is too old: versions before {YTDLP_MIN} have a known security problem. Update it in Settings → Tools."
        )),
        _ => Ok(bin),
    }
}

pub fn ffmpeg(s: &Settings) -> Option<PathBuf> {
    find("ffmpeg", &s.ffmpeg_path)
}

/// The optional N_m3u8DL-RE engine.
pub fn nre() -> Option<PathBuf> {
    find("N_m3u8DL-RE", "")
}

/// A tokio command with the settings every child process needs.
pub fn command(bin: &Path) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(bin);
    c.env("PATH", child_path_env())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    // Its own process group, so stop_tree() also reaches what it starts
    // (yt-dlp runs ffmpeg for live streams; the standalone yt-dlp is itself
    // two processes).
    #[cfg(unix)]
    c.process_group(0);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Stops a process and everything it started, at once. For app exit.
pub fn kill_tree(pid: u32) {
    #[cfg(unix)]
    // SAFETY: plain syscall; the group id is the child's pid (process_group(0)).
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Stops a child and everything it started. On Unix it is asked first
/// (SIGTERM: ffmpeg then closes its output file properly), and killed if it
/// is still running after a few seconds.
pub async fn stop_tree(child: &mut tokio::process::Child) {
    let Some(pid) = child.id() else { return };
    #[cfg(unix)]
    {
        // SAFETY: as in kill_tree.
        unsafe {
            libc::killpg(pid as libc::pid_t, libc::SIGTERM);
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        // Reap the leader first: a zombie still counts as a group member.
        let _ = tokio::time::timeout_at(deadline, child.wait()).await;
        // Then give the rest of the group (ffmpeg) the same time to finish.
        // SAFETY: signal 0 only checks that the group still exists.
        while unsafe { libc::killpg(pid as libc::pid_t, 0) } == 0 {
            if tokio::time::Instant::now() >= deadline {
                kill_tree(pid);
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    #[cfg(windows)]
    kill_tree(pid);
    let _ = child.kill().await;
}

async fn version(bin: &Path, arg: &str) -> Option<String> {
    let out = tokio::time::timeout(
        // The standalone yt-dlp unpacks itself on first run, which can be slow.
        Duration::from_secs(30),
        command(bin).arg(arg).stdout(Stdio::piped()).stderr(Stdio::null()).output(),
    )
    .await
    .ok()?
    .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    short_version(text.lines().next()?)
}

/// The version from a tool's first `--version` line.
fn short_version(line: &str) -> Option<String> {
    let line = line.trim().to_string();
    if line.is_empty() {
        return None;
    }
    // "ffmpeg version 9.1 Copyright ..." -> "9.1"; "deno 2.6.1 (stable, ...)" -> "2.6.1"
    let short = match line.split_whitespace().collect::<Vec<_>>().as_slice() {
        // Some builds append a vendor: "9.1-https://www.martin-riedl.de".
        ["ffmpeg", "version", v, ..] => v.split("-http").next().unwrap_or(v).to_string(),
        ["deno", v, ..] => v.to_string(),
        // N_m3u8DL-RE: "0.6.0+df70f0b3..."
        [v] if v.contains('+') && v.chars().next().is_some_and(|c| c.is_ascii_digit()) => v.split('+').next().unwrap_or(v).to_string(),
        _ => line,
    };
    Some(short)
}

pub async fn version_of(name: &str, bin: &Path) -> Option<String> {
    let arg = if name == "ffmpeg" { "-version" } else { "--version" };
    version(bin, arg).await
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub name: String,
    pub path: Option<String>,
    pub version: Option<String>,
    pub required: bool,
    pub purpose: String,
    /// "custom", "managed" or "system"; None when not found.
    pub source: Option<Source>,
    /// The app can download this tool on this OS.
    pub can_manage: bool,
    /// The app has its own copy (even if a custom path is used instead).
    pub managed: bool,
    pub update_available: bool,
    pub checked_at: Option<u64>,
    pub installing: bool,
    /// Too old to be used (yt-dlp below `YTDLP_MIN`).
    pub too_old: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub tools: Vec<ToolInfo>,
}

pub async fn status(app: &AppHandle, s: &Settings) -> ToolStatus {
    let specs: [(Tool, &str, bool, &str); 4] = [
        (Tool::YtDlp, &s.ytdlp_path, true, "Finds and downloads the video"),
        (Tool::Ffmpeg, &s.ffmpeg_path, true, "Joins video and audio, converts formats"),
        (Tool::Deno, "", false, "JavaScript runtime yt-dlp needs for YouTube"),
        (Tool::Nre, "", false, "Optional second engine for HLS and DASH streams yt-dlp can't read"),
    ];
    let mut tools = Vec::new();
    for (tool, configured, required, purpose) in specs {
        let found = locate(tool.name(), configured);
        let entry = managed::entry(app, tool);
        let version = match &found {
            Some((p, _)) => version_of(tool.name(), p).await,
            None => None,
        };
        tools.push(ToolInfo {
            name: tool.name().into(),
            path: found.as_ref().map(|(p, _)| p.to_string_lossy().into_owned()),
            version: version.clone(),
            required,
            purpose: purpose.into(),
            source: found.map(|(_, s)| s),
            can_manage: managed::supported(tool),
            managed: entry.is_some(),
            update_available: entry.as_ref().is_some_and(|e| e.update_available),
            checked_at: entry.as_ref().map(|e| e.checked_at),
            installing: managed::is_installing(tool),
            too_old: tool == Tool::YtDlp && version.as_deref().is_some_and(ytdlp_too_old),
        });
    }
    ToolStatus { tools }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tool_versions() {
        assert_eq!(short_version("ffmpeg version 9.1-https://www.martin-riedl.de Copyright (c) 2000-2026").as_deref(), Some("9.1"));
        assert_eq!(short_version("ffmpeg version 8.1.1 Copyright (c) 2000-2026 the FFmpeg developers").as_deref(), Some("8.1.1"));
        assert_eq!(short_version("deno 2.6.1 (stable, release, aarch64-apple-darwin)").as_deref(), Some("2.6.1"));
        assert_eq!(short_version("0.6.0+df70f0b3a1").as_deref(), Some("0.6.0"));
        assert_eq!(short_version("2026.12.12\n").as_deref(), Some("2026.12.12"));
        assert_eq!(short_version("   "), None);
    }

    #[test]
    fn knows_too_old_ytdlp() {
        assert!(ytdlp_too_old("2026.03.17"), "affected by CVE-2026-50023");
        assert!(ytdlp_too_old("2025.12.31"));
        assert!(ytdlp_too_old("2026.06.08.235959"), "a nightly before the fix");
        assert!(!ytdlp_too_old(YTDLP_MIN));
        assert!(!ytdlp_too_old("2026.06.09.120000"));
        assert!(!ytdlp_too_old("2027.01.02"));
        assert!(!ytdlp_too_old("unknown"), "unknown versions are not refused");
        assert!(!ytdlp_too_old(""));
    }
}
