//! Finds the external tools (yt-dlp, ffmpeg, deno) and reports their versions.
//!
//! Apps started from Finder or a desktop launcher do not inherit the shell's
//! PATH, so besides PATH we also look in the usual package-manager folders.

use serde::Serialize;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use crate::settings::Settings;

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

/// PATH for child processes: the inherited PATH plus the extra folders, so
/// yt-dlp can find ffmpeg, deno and aria2c even when launched from the GUI.
pub fn child_path_env() -> OsString {
    let mut paths: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    for d in extra_dirs() {
        if !paths.contains(&d) {
            paths.push(d);
        }
    }
    std::env::join_paths(paths).unwrap_or_default()
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Configured path first, then PATH, then the extra folders.
pub fn find(name: &str, configured: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        return p.is_file().then_some(p);
    }
    if let Ok(p) = which::which(name) {
        return Some(p);
    }
    let file = exe_name(name);
    extra_dirs().into_iter().map(|d| d.join(&file)).find(|p| p.is_file())
}

pub fn ytdlp(s: &Settings) -> Option<PathBuf> {
    find("yt-dlp", &s.ytdlp_path)
}

pub fn ffmpeg(s: &Settings) -> Option<PathBuf> {
    find("ffmpeg", &s.ffmpeg_path)
}

/// A tokio command with the settings every child process needs.
pub fn command(bin: &Path) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(bin);
    c.env("PATH", child_path_env())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

async fn version(bin: &Path, arg: &str) -> Option<String> {
    let out = tokio::time::timeout(
        Duration::from_secs(15),
        command(bin).arg(arg).stdout(Stdio::piped()).stderr(Stdio::null()).output(),
    )
    .await
    .ok()?
    .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().next().map(|l| l.trim().to_string())
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub name: String,
    pub path: Option<String>,
    pub version: Option<String>,
    pub required: bool,
    pub purpose: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub tools: Vec<ToolInfo>,
}

pub async fn status(s: &Settings) -> ToolStatus {
    let specs: [(&str, Option<PathBuf>, &str, bool, &str); 3] = [
        ("yt-dlp", ytdlp(s), "--version", true, "Finds and downloads the video"),
        ("ffmpeg", ffmpeg(s), "-version", true, "Joins video and audio, converts formats"),
        (
            "deno",
            find("deno", ""),
            "--version",
            false,
            "JavaScript runtime yt-dlp needs for YouTube",
        ),
    ];
    let mut tools = Vec::new();
    for (name, path, arg, required, purpose) in specs {
        let version = match &path {
            Some(p) => version(p, arg).await,
            None => None,
        };
        tools.push(ToolInfo {
            name: name.into(),
            path: path.map(|p| p.to_string_lossy().into_owned()),
            version,
            required,
            purpose: purpose.into(),
        });
    }
    ToolStatus { tools }
}
