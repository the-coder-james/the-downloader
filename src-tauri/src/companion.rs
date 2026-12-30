//! The browser extension companion (phase 5, ADR-0016).
//!
//! The extension (in `extension/`) finds media in the user's own browser and
//! sends "download this" to the app through native messaging:
//!
//! ```text
//! extension --(stdin/stdout, length-prefixed JSON)--> the app's binary in
//!   connector mode --(127.0.0.1, token)--> the running app --> pick dialog
//! ```
//!
//! * The browser starts the app's own binary as the connector (it recognises
//!   the arguments browsers pass). The connector handles one message, starts
//!   the app if it isn't running, forwards the message and exits.
//! * The running app listens on 127.0.0.1 only, on a random port, and only
//!   accepts requests carrying a random token. Both are written to
//!   `companion.json` in the app's data folder, readable by the user only.
//! * Only the registered extensions can start the connector: the browser
//!   checks `allowed_origins` / `allowed_extensions` in the registration.
//! * A request never downloads anything: it opens the pick dialog with what
//!   the extension found, and the user chooses.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const HOST_NAME: &str = "dev.thedownloader.companion";
/// From the public key in extension/manifest.json ("key").
pub const CHROME_EXTENSION_ID: &str = "ekgokdfonnanalalhlgnfoklljdfcmgk";
pub const FIREFOX_EXTENSION_ID: &str = "companion@thedownloader.dev";
const IDENTIFIER: &str = "dev.thedownloader.desktop";
/// Browsers limit host → extension messages to 1 MB; ours are tiny.
const MAX_MESSAGE: usize = 1024 * 1024;
const ENDPOINT_FILE: &str = "companion.json";

// ---------------------------------------------------------------- framing

/// Reads one native-messaging message: a 32-bit length in native byte
/// order, then that many bytes of JSON. None at end of input.
pub fn read_message(r: &mut impl Read) -> std::io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "message too large"));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(Some(buf))
}

pub fn write_message(w: &mut impl Write, bytes: &[u8]) -> std::io::Result<()> {
    w.write_all(&(bytes.len() as u32).to_ne_bytes())?;
    w.write_all(bytes)?;
    w.flush()
}

// ---------------------------------------------------------------- messages

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    pub url: String,
    #[serde(default)]
    pub mime: Option<String>,
}

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Request {
    /// Is the app there? (The popup shows "connected".)
    Ping,
    /// Open the pick dialog for a page, with the media the extension saw.
    #[serde(rename_all = "camelCase")]
    Send {
        page_url: String,
        #[serde(default)]
        page_title: String,
        /// A link or video address the user right-clicked, if any.
        #[serde(default)]
        target_url: Option<String>,
        #[serde(default)]
        streams: Vec<Stream>,
    },
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub ok: bool,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

impl Reply {
    pub fn error(e: impl Into<String>) -> Self {
        Self { ok: false, version: None, error: Some(e.into()) }
    }
}

/// What travels from the connector to the app: the request plus the token.
#[derive(Serialize, Deserialize)]
struct Envelope {
    token: String,
    request: Request,
}

#[derive(Serialize, Deserialize)]
struct Endpoint {
    port: u16,
    token: String,
}

// ---------------------------------------------------------------- paths

/// The app's data folder, the same one Tauri uses, without a Tauri app
/// (the connector runs without one).
pub fn data_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home?.join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| home.map(|h| h.join(".local/share")))?
    };
    Some(base.join(IDENTIFIER))
}

/// Was this process started by a browser as the native-messaging host?
/// Chromium passes the extension's origin; Firefox passes the registration's
/// path and the extension's id.
pub fn is_host_invocation(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| {
        a.starts_with(&format!("chrome-extension://{CHROME_EXTENSION_ID}"))
            || a == FIREFOX_EXTENSION_ID
            || a.ends_with(&format!("{HOST_NAME}.json"))
    })
}

// ---------------------------------------------------------------- app side

fn random_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    // Created 0600 from the start: the token is never readable by others.
    crate::files::write_private(path, text.as_bytes())
}

/// Starts the listener and writes companion.json. `handle` answers each
/// request (called on the async runtime).
pub async fn serve<F>(data_dir: PathBuf, version: String, handle: F) -> std::io::Result<u16>
where
    F: Fn(Request) -> Reply + Send + Sync + 'static,
{
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let token = random_token();
    let text = serde_json::to_string(&Endpoint { port, token: token.clone() }).map_err(std::io::Error::other)?;
    write_private(&data_dir.join(ENDPOINT_FILE), &text)?;
    let handle = std::sync::Arc::new(handle);
    tauri::async_runtime::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else { continue };
            let (token, version, handle) = (token.clone(), version.clone(), handle.clone());
            tauri::async_runtime::spawn(async move {
                let (read, mut write) = socket.into_split();
                let mut line = String::new();
                let mut reader = BufReader::new(read.take(MAX_MESSAGE as u64));
                let got = tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line)).await;
                let reply = match (got, serde_json::from_str::<Envelope>(line.trim())) {
                    (Ok(Ok(_)), Ok(env)) if constant_time_eq(env.token.as_bytes(), token.as_bytes()) => match env.request {
                        Request::Ping => Reply { ok: true, version: Some(version), error: None },
                        other => handle(other),
                    },
                    (Ok(Ok(_)), Ok(_)) => Reply::error("not allowed"),
                    _ => Reply::error("bad request"),
                };
                let mut out = serde_json::to_string(&reply).unwrap_or_default();
                out.push('\n');
                let _ = write.write_all(out.as_bytes()).await;
            });
        }
    });
    Ok(port)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Removes companion.json when the app quits.
pub fn stop(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(ENDPOINT_FILE));
}

// ---------------------------------------------------------------- connector

fn forward(data_dir: &Path, request: &Request) -> Result<Reply, String> {
    let text = std::fs::read_to_string(data_dir.join(ENDPOINT_FILE)).map_err(|_| "not running")?;
    let ep: Endpoint = serde_json::from_str(&text).map_err(|_| "not running")?;
    let mut s = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], ep.port).into(), Duration::from_secs(2)).map_err(|_| "not running")?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok();
    let mut line = serde_json::to_string(&Envelope { token: ep.token, request: request.clone() }).map_err(|e| e.to_string())?;
    line.push('\n');
    s.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    let mut answer = String::new();
    std::io::BufReader::new(s.take(MAX_MESSAGE as u64))
        .read_to_string(&mut answer)
        .map_err(|e| e.to_string())?;
    serde_json::from_str(answer.trim()).map_err(|e| format!("bad answer from the app: {e}"))
}

/// What browsers should start: this binary, or on Linux the AppImage file
/// itself (its binary lives in a temporary mount that changes every run).
pub fn app_path() -> Result<PathBuf, String> {
    if let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
        return Ok(image);
    }
    std::env::current_exe().map_err(|e| e.to_string())
}

/// Why the app can't be registered from `path`: a place that goes away or
/// that another user or a disk image could fill with a different program.
pub fn unsafe_location(path: &Path) -> Option<&'static str> {
    let p = path.to_string_lossy();
    let temporary = ["/tmp/", "/var/tmp/", "/private/tmp/", "/dev/shm/"].iter().any(|t| p.starts_with(t));
    if temporary || p.contains("/AppTranslocation/") {
        Some("The Downloader is running from a temporary place. Move it into your Applications folder (or a folder of your own), open it from there, then connect again.")
    } else if p.starts_with("/Volumes/") && !p.starts_with("/Volumes/Macintosh HD/") {
        Some("The Downloader is running from a disk image. Drag it into your Applications folder, open it from there, then connect again.")
    } else {
        None
    }
}

/// Starts the app (this same binary, without arguments), detached from the
/// browser so it keeps running when the connector exits.
fn launch_app() -> Result<(), String> {
    let exe = app_path()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("Could not start The Downloader: {e}"))
}

/// Answers one message from the extension. Starts the app when a "send"
/// finds it not running (a ping just reports that).
pub fn handle_message(data_dir: &Path, bytes: &[u8]) -> Reply {
    let Ok(request) = serde_json::from_slice::<Request>(bytes) else {
        return Reply::error("The extension sent something the app doesn't understand");
    };
    match forward(data_dir, &request) {
        Ok(reply) => reply,
        Err(_) if request == Request::Ping => Reply::error("The Downloader is not running"),
        Err(_) => {
            if let Err(e) = launch_app() {
                return Reply::error(e);
            }
            // Wait for it to start listening.
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(250));
                if let Ok(reply) = forward(data_dir, &request) {
                    return reply;
                }
            }
            Reply::error("The Downloader didn't start in time. Open it and try again.")
        }
    }
}

/// The connector: one message in, one answer out.
pub fn run_host() {
    let Some(dir) = data_dir() else { return };
    let mut stdin = std::io::stdin().lock();
    let reply = match read_message(&mut stdin) {
        Ok(Some(bytes)) => handle_message(&dir, &bytes),
        Ok(None) => return,
        Err(_) => Reply::error("bad message"),
    };
    let out = serde_json::to_vec(&reply).unwrap_or_default();
    let _ = write_message(&mut std::io::stdout().lock(), &out);
}

// ---------------------------------------------------------------- registration

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTarget {
    pub id: &'static str,
    pub name: &'static str,
    pub firefox: bool,
    /// The browser seems installed (its settings folder exists).
    pub present: bool,
    /// The app is registered with it.
    pub connected: bool,
    #[serde(skip)]
    location: Location,
}

#[derive(Clone, Debug)]
enum Location {
    /// macOS and Linux: a folder that holds `<host>.json`.
    Dir { parent: PathBuf, hosts: PathBuf },
    /// Windows: a registry key under HKCU whose default value is the manifest path.
    #[cfg_attr(not(windows), allow(dead_code))]
    Registry { key: &'static str, parent_key: &'static str },
}

/// The registration file's content.
pub fn manifest_json(firefox: bool, exe: &Path) -> String {
    let mut m = serde_json::json!({
        "name": HOST_NAME,
        "description": "The Downloader: receives videos from its browser extension",
        "path": exe.to_string_lossy(),
        "type": "stdio",
    });
    if firefox {
        m["allowed_extensions"] = serde_json::json!([FIREFOX_EXTENSION_ID]);
    } else {
        m["allowed_origins"] = serde_json::json!([format!("chrome-extension://{CHROME_EXTENSION_ID}/")]);
    }
    serde_json::to_string_pretty(&m).expect("json")
}

/// The browsers the app knows how to register with, on this system.
pub fn browsers() -> Vec<BrowserTarget> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let list: Vec<(&'static str, &'static str, bool, Location)> = if cfg!(target_os = "macos") {
        let s = home.join("Library/Application Support");
        let d = |p: &str| Location::Dir { parent: s.join(p), hosts: s.join(p).join("NativeMessagingHosts") };
        vec![
            ("chrome", "Google Chrome", false, d("Google/Chrome")),
            ("edge", "Microsoft Edge", false, d("Microsoft Edge")),
            ("brave", "Brave", false, d("BraveSoftware/Brave-Browser")),
            ("chromium", "Chromium", false, d("Chromium")),
            ("vivaldi", "Vivaldi", false, d("Vivaldi")),
            ("firefox", "Firefox", true, Location::Dir { parent: s.join("Firefox"), hosts: s.join("Mozilla/NativeMessagingHosts") }),
        ]
    } else if cfg!(windows) {
        vec![
            ("chrome", "Google Chrome", false, Location::Registry { key: "Software\\Google\\Chrome\\NativeMessagingHosts", parent_key: "Software\\Google\\Chrome" }),
            ("edge", "Microsoft Edge", false, Location::Registry { key: "Software\\Microsoft\\Edge\\NativeMessagingHosts", parent_key: "Software\\Microsoft\\Edge" }),
            ("brave", "Brave", false, Location::Registry { key: "Software\\BraveSoftware\\Brave-Browser\\NativeMessagingHosts", parent_key: "Software\\BraveSoftware\\Brave-Browser" }),
            ("firefox", "Firefox", true, Location::Registry { key: "Software\\Mozilla\\NativeMessagingHosts", parent_key: "Software\\Mozilla" }),
        ]
    } else {
        let c = home.join(".config");
        let d = |p: &str| Location::Dir { parent: c.join(p), hosts: c.join(p).join("NativeMessagingHosts") };
        vec![
            ("chrome", "Google Chrome", false, d("google-chrome")),
            ("edge", "Microsoft Edge", false, d("microsoft-edge")),
            ("brave", "Brave", false, d("BraveSoftware/Brave-Browser")),
            ("chromium", "Chromium", false, d("chromium")),
            ("firefox", "Firefox", true, Location::Dir { parent: home.join(".mozilla"), hosts: home.join(".mozilla/native-messaging-hosts") }),
        ]
    };
    list.into_iter()
        .map(|(id, name, firefox, location)| {
            let (present, connected) = match &location {
                Location::Dir { parent, hosts } => (parent.is_dir(), hosts.join(format!("{HOST_NAME}.json")).is_file()),
                Location::Registry { key, parent_key } => (reg_exists(parent_key, None), reg_exists(key, Some(HOST_NAME))),
            };
            BrowserTarget { id, name, firefox, present, connected, location }
        })
        .collect()
}

#[cfg(windows)]
fn reg(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(args)
        .creation_flags(0x0800_0000)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn reg_exists(_key: &str, _sub: Option<&str>) -> bool {
    #[cfg(windows)]
    {
        let full = match _sub {
            Some(s) => format!("HKCU\\{_key}\\{s}"),
            None => format!("HKCU\\{_key}"),
        };
        return reg(&["query", &full]);
    }
    #[allow(unreachable_code)]
    false
}

/// Registers the app with one browser. `manifest_dir` holds the manifest
/// files on Windows (the registry points at them).
pub fn connect(target: &BrowserTarget, exe: &Path, manifest_dir: &Path) -> Result<(), String> {
    let json = manifest_json(target.firefox, exe);
    match &target.location {
        Location::Dir { hosts, .. } => {
            std::fs::create_dir_all(hosts).map_err(|e| e.to_string())?;
            std::fs::write(hosts.join(format!("{HOST_NAME}.json")), json).map_err(|e| e.to_string())
        }
        Location::Registry { key, .. } => {
            let file = manifest_dir.join(format!("{HOST_NAME}.{}.json", target.id));
            std::fs::create_dir_all(manifest_dir).map_err(|e| e.to_string())?;
            std::fs::write(&file, json).map_err(|e| e.to_string())?;
            #[cfg(windows)]
            {
                let full = format!("HKCU\\{key}\\{HOST_NAME}");
                if !reg(&["add", &full, "/ve", "/t", "REG_SZ", "/d", &file.to_string_lossy(), "/f"]) {
                    return Err("Could not write the registry key".into());
                }
            }
            let _ = key;
            Ok(())
        }
    }
}

/// The program a browser's registration of the app names, if it has one.
fn registered_path(target: &BrowserTarget, manifest_dir: &Path) -> Option<PathBuf> {
    let file = match &target.location {
        Location::Dir { hosts, .. } => hosts.join(format!("{HOST_NAME}.json")),
        Location::Registry { .. } => manifest_dir.join(format!("{HOST_NAME}.{}.json", target.id)),
    };
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    json.get("path")?.as_str().map(PathBuf::from)
}

/// At start-up: registrations that name another copy of the app (it was
/// moved, or an AppImage mount changed) are pointed at this one, so the
/// extension keeps working and never starts a stale path. Only browsers the
/// app is already connected to; only the app's own registration.
pub fn refresh(manifest_dir: &Path) {
    let Ok(exe) = app_path() else { return };
    if unsafe_location(&exe).is_some() {
        return;
    }
    for t in browsers().iter().filter(|t| t.connected) {
        if registered_path(t, manifest_dir).is_some_and(|p| p != exe) {
            match connect(t, &exe, manifest_dir) {
                Ok(()) => log::info!("pointed the {} registration at this copy of the app", t.name),
                Err(e) => log::warn!("could not update the {} registration: {e}", t.name),
            }
        }
    }
}

/// Removes the app's registration from one browser (only its own file/key).
pub fn disconnect(target: &BrowserTarget, manifest_dir: &Path) -> Result<(), String> {
    match &target.location {
        Location::Dir { hosts, .. } => match std::fs::remove_file(hosts.join(format!("{HOST_NAME}.json"))) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
        Location::Registry { key, .. } => {
            #[cfg(windows)]
            reg(&["delete", &format!("HKCU\\{key}\\{HOST_NAME}"), "/f"]);
            let _ = key;
            let _ = std::fs::remove_file(manifest_dir.join(format!("{HOST_NAME}.{}.json", target.id)));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_places_that_go_away_or_others_can_fill() {
        for p in ["/tmp/.mount_TheDowXyz/usr/bin/the-downloader", "/private/var/folders/x/T/AppTranslocation/ABC/d/The Downloader.app/Contents/MacOS/the-downloader", "/Volumes/The Downloader/The Downloader.app/Contents/MacOS/the-downloader", "/var/tmp/a", "/dev/shm/a"] {
            assert!(unsafe_location(Path::new(p)).is_some(), "{p}");
        }
        for p in ["/Applications/The Downloader.app/Contents/MacOS/the-downloader", "/home/kim/Apps/The_Downloader.AppImage", "/usr/bin/the-downloader", "/Volumes/Macintosh HD/Applications/x"] {
            assert!(unsafe_location(Path::new(p)).is_none(), "{p}");
        }
    }

    #[test]
    fn reads_the_path_a_registration_names() {
        let d = std::env::temp_dir().join(format!("tdl-reg-{}", uuid::Uuid::new_v4().simple()));
        let t = BrowserTarget {
            id: "chrome", name: "Chrome", firefox: false, present: true, connected: false,
            location: Location::Dir { parent: d.clone(), hosts: d.join("NativeMessagingHosts") },
        };
        assert_eq!(registered_path(&t, &d), None);
        connect(&t, Path::new("/Applications/The Downloader.app/Contents/MacOS/the-downloader"), &d).unwrap();
        assert_eq!(registered_path(&t, &d).as_deref(), Some(Path::new("/Applications/The Downloader.app/Contents/MacOS/the-downloader")));
        std::fs::remove_dir_all(d).unwrap();
    }
    use crate::state::Recover;

    #[test]
    fn frames_messages() {
        let mut buf = Vec::new();
        write_message(&mut buf, br#"{"type":"ping"}"#).unwrap();
        assert_eq!(&buf[..4], &15u32.to_ne_bytes());
        let mut r = std::io::Cursor::new(buf);
        assert_eq!(read_message(&mut r).unwrap().unwrap(), br#"{"type":"ping"}"#);
        assert_eq!(read_message(&mut r).unwrap(), None, "end of input");
        let mut huge = std::io::Cursor::new(((MAX_MESSAGE + 1) as u32).to_ne_bytes().to_vec());
        assert!(read_message(&mut huge).is_err());
    }

    #[test]
    fn reads_requests() {
        let r: Request = serde_json::from_str(r#"{"type":"send","pageUrl":"https://v.test/w","pageTitle":"W","streams":[{"url":"https://cdn.test/a.m3u8"}]}"#).unwrap();
        assert!(matches!(r, Request::Send { ref streams, .. } if streams.len() == 1));
        assert_eq!(serde_json::from_str::<Request>(r#"{"type":"ping"}"#).unwrap(), Request::Ping);
        assert!(serde_json::from_str::<Request>(r#"{"type":"rm -rf"}"#).is_err());
    }

    #[test]
    fn spots_browser_launches() {
        let a = |v: &[&str]| is_host_invocation(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(a(&["app", &format!("chrome-extension://{CHROME_EXTENSION_ID}/")]));
        assert!(a(&["app", &format!("/Users/x/Library/Application Support/Mozilla/NativeMessagingHosts/{HOST_NAME}.json"), FIREFOX_EXTENSION_ID]));
        assert!(!a(&["app"]));
        assert!(!a(&["app", "chrome-extension://someotherextensionid/"]));
    }

    #[test]
    fn manifests_name_only_our_extension() {
        let exe = Path::new("/Applications/The Downloader.app/Contents/MacOS/the-downloader");
        let chrome: serde_json::Value = serde_json::from_str(&manifest_json(false, exe)).unwrap();
        assert_eq!(chrome["name"], HOST_NAME);
        assert_eq!(chrome["type"], "stdio");
        assert_eq!(chrome["allowed_origins"][0], format!("chrome-extension://{CHROME_EXTENSION_ID}/"));
        assert!(chrome.get("allowed_extensions").is_none());
        let ff: serde_json::Value = serde_json::from_str(&manifest_json(true, exe)).unwrap();
        assert_eq!(ff["allowed_extensions"][0], FIREFOX_EXTENSION_ID);
    }

    #[test]
    fn connects_and_disconnects_in_a_folder() {
        let tmp = std::env::temp_dir().join(format!("tdl-nm-{}", uuid::Uuid::new_v4().simple()));
        let target = BrowserTarget {
            id: "chrome",
            name: "Chrome",
            firefox: false,
            present: true,
            connected: false,
            location: Location::Dir { parent: tmp.clone(), hosts: tmp.join("NativeMessagingHosts") },
        };
        std::fs::create_dir_all(tmp.join("NativeMessagingHosts")).unwrap();
        std::fs::write(tmp.join("NativeMessagingHosts/other.host.json"), "{}").unwrap();
        connect(&target, Path::new("/bin/app"), &tmp).unwrap();
        assert!(tmp.join(format!("NativeMessagingHosts/{HOST_NAME}.json")).is_file());
        disconnect(&target, &tmp).unwrap();
        disconnect(&target, &tmp).unwrap();
        assert!(!tmp.join(format!("NativeMessagingHosts/{HOST_NAME}.json")).exists());
        assert!(tmp.join("NativeMessagingHosts/other.host.json").is_file(), "other hosts untouched");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// The listener and the connector together: a request with the token is
    /// handled, a forged one isn't, and a stale endpoint means "not running".
    #[tokio::test]
    async fn listener_and_connector() {
        let dir = std::env::temp_dir().join(format!("tdl-comp-{}", uuid::Uuid::new_v4().simple()));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let s = seen.clone();
        serve(dir.clone(), "9.9.9".into(), move |r| {
            s.locked().push(r);
            Reply { ok: true, version: None, error: None }
        })
        .await
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(ENDPOINT_FILE)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "only the user can read the token");
        }
        let d = dir.clone();
        let ping = tokio::task::spawn_blocking(move || handle_message(&d, br#"{"type":"ping"}"#)).await.unwrap();
        assert_eq!(ping.version.as_deref(), Some("9.9.9"));
        let d = dir.clone();
        let sent = tokio::task::spawn_blocking(move || {
            handle_message(&d, br#"{"type":"send","pageUrl":"https://v.test/w","streams":[{"url":"https://cdn.test/a.m3u8"}]}"#)
        })
        .await
        .unwrap();
        assert!(sent.ok);
        assert_eq!(seen.locked().len(), 1);

        // Without the token: refused.
        let ep: Endpoint = serde_json::from_str(&std::fs::read_to_string(dir.join(ENDPOINT_FILE)).unwrap()).unwrap();
        let forged = tokio::task::spawn_blocking(move || {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", ep.port)).unwrap();
            s.write_all(b"{\"token\":\"guess\",\"request\":{\"type\":\"ping\"}}\n").unwrap();
            let mut a = String::new();
            s.read_to_string(&mut a).unwrap();
            a
        })
        .await
        .unwrap();
        assert!(forged.contains("not allowed"));

        // Gone: a ping says so (and doesn't start anything).
        stop(&dir);
        let d = dir.clone();
        let gone = tokio::task::spawn_blocking(move || handle_message(&d, br#"{"type":"ping"}"#)).await.unwrap();
        assert!(!gone.ok);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
