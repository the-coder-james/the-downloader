//! Crash reports, kept on this computer only (never sent anywhere).
//!
//! A panic in the app (or the extension connector) writes a report to
//! `crashes/` in the app's log folder; so does an error that breaks the UI
//! (the UI's error screen reports it). Reports hold the app version, the OS,
//! what failed and where, with web addresses and file paths blanked out. The
//! newest 20 are kept. Settings → Help shows how many there are and opens
//! the folder; "Copy diagnostics" mentions the latest.

use std::path::PathBuf;

const MAX_REPORTS: usize = 20;
const IDENTIFIER: &str = "dev.thedownloader.desktop";

/// The app's log folder (the same one Tauri's log plugin uses), without a
/// Tauri app: a crash can happen before or without one.
pub fn log_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        Some(home?.join("Library/Logs").join(IDENTIFIER))
    } else if cfg!(windows) {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(IDENTIFIER).join("logs"))
    } else {
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| home.map(|h| h.join(".local/share")))?;
        Some(data.join(IDENTIFIER).join("logs"))
    }
}

pub fn crash_dir() -> Option<PathBuf> {
    log_dir().map(|d| d.join("crashes"))
}

/// Blanks web addresses and file paths, line by line. Also used for
/// "Copy diagnostics".
pub fn redact_lines(text: &str) -> String {
    text.lines().map(redact_line).collect::<Vec<_>>().join("\n")
}

/// The closing mark for an opening quote or bracket.
fn closer(c: char) -> Option<char> {
    match c {
        '\'' => Some('\''),
        '"' => Some('"'),
        '`' => Some('`'),
        '(' => Some(')'),
        '[' => Some(']'),
        '<' => Some('>'),
        _ => None,
    }
}

fn looks_like_path(w: &str) -> bool {
    w.starts_with('/') || w.contains(":\\") || w.starts_with("~/") || w.starts_with("\\\\") || w.contains("/Users/") || w.contains("/home/")
}

/// One line. A quoted path can contain spaces ("'/Users/x/My clip.mp4'", as
/// yt-dlp writes them): everything up to its closing quote is blanked.
fn redact_line(line: &str) -> String {
    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    let mut out: Vec<String> = Vec::new();
    // Inside a quoted path that goes on after a space: its closing mark.
    let mut inside: Option<char> = None;
    for w in line.split_whitespace() {
        if let Some(close) = inside {
            if let Some(i) = w.find(close) {
                // The rest of the path is dropped; what follows its quote stays.
                if let Some(last) = out.last_mut() {
                    last.push_str(&w[i..]);
                }
                inside = None;
            }
            continue;
        }
        let quoted = w.chars().next().and_then(|c| closer(c).map(|close| (c, close)));
        let rest = quoted.map_or(w, |(c, _)| &w[c.len_utf8()..]);
        if let Some((opener, close)) = quoted.filter(|_| looks_like_path(rest) && !rest.contains("://")) {
            match rest.find(close) {
                Some(i) => out.push(format!("{opener}{}{}", redact_word(&rest[..i]), &rest[i..])),
                None => {
                    out.push(format!("{opener}{}", redact_word(rest)));
                    inside = Some(close);
                }
            }
        } else {
            out.push(redact_word(w));
        }
    }
    format!("{indent}{}", out.join(" "))
}

/// The app's own pages: kept in stack traces, so "Crash@tauri://localhost/assets/index.js:3:8" still says where.
const APP_ORIGINS: &[&str] = &["tauri://localhost/", "http://tauri.localhost/", "https://tauri.localhost/", "http://localhost:1420/"];

fn redact_word(w: &str) -> String {
    if let Some(at) = w.find("://") {
        // The scheme starts after the last character that can't be in one ("Crash@tauri://…").
        let start = w[..at].rfind(|c: char| !(c.is_ascii_alphanumeric() || "+.-".contains(c))).map_or(0, |i| i + 1);
        let (prefix, url) = w.split_at(start);
        if APP_ORIGINS.iter().any(|o| url.starts_with(o)) {
            // Drop the query (Vite's "?v=…") and keep the rest.
            let end = url.find(['?', '#']).unwrap_or(url.len());
            let tail = url[end..].find(':').map(|i| &url[end + i..]).filter(|t| t.chars().all(|c| c == ':' || c.is_ascii_digit())).unwrap_or("");
            return format!("{prefix}{}{tail}", &url[..end]);
        }
        // Closing quotes and punctuation after the address stay.
        let trail_len = url.len() - url.trim_end_matches(['\'', '"', ')', ']', '>', ',', ';', '`']).len();
        return format!("{prefix}<address>{}", &url[url.len() - trail_len..]);
    }
    if !looks_like_path(w) {
        return w.to_string();
    }
    // Rust source files in backtraces say where the crash was and hold nothing private.
    let file = w.trim_end_matches(|c: char| c == ':' || c.is_ascii_digit());
    if file.ends_with(".rs") {
        let unix = w.replace('\\', "/");
        if let Some(i) = unix.rfind("/src/") {
            return format!("<path>{}", &unix[i..]);
        }
    }
    "<path>".into()
}

/// Writes a report to `dir` and keeps only the newest MAX_REPORTS. Returns its path.
pub fn write_to(dir: &std::path::Path, kind: &str, what: &str, detail: &str) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("crash-{now}-{kind}.txt"));
    let text = format!(
        "The Downloader {} crash report ({kind})\nOS: {} {}\nTime (ms since 1970): {now}\n\nWhat failed:\n{}\n\nDetails:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        redact_lines(what),
        redact_lines(detail),
    );
    std::fs::write(&path, text).ok()?;
    prune(dir);
    Some(path)
}

fn prune(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut reports: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt")))
        .collect();
    // Names start with the time, so name order is age order.
    reports.sort();
    let extra = reports.len().saturating_sub(MAX_REPORTS);
    for old in reports.into_iter().take(extra) {
        let _ = std::fs::remove_file(old);
    }
}

pub fn write(kind: &str, what: &str, detail: &str) -> Option<PathBuf> {
    write_to(&crash_dir()?, kind, what, detail)
}

/// The saved reports, newest first: (file name, time in ms).
pub fn reports() -> Vec<(String, u64)> {
    let Some(dir) = crash_dir() else { return vec![] };
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    let mut list: Vec<(String, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ms = name.strip_prefix("crash-")?.split('-').next()?.parse::<u64>().ok()?;
            Some((name, ms))
        })
        .collect();
    list.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
    list
}

/// Saves a report for every panic, then lets the default handling continue.
pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let what = match (info.payload().downcast_ref::<&str>(), info.payload().downcast_ref::<String>()) {
            (Some(s), _) => s.to_string(),
            (_, Some(s)) => s.clone(),
            _ => "panic".to_string(),
        };
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let detail = format!("thread: {thread}\nat: {place}\n\n{backtrace}");
        let _ = write("panic", &what, &detail);
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blanks_addresses_and_paths() {
        let r = redact_lines("failed to open https://site.test/v?id=1 at /Users/me/Movies/x.mp4\n  C:\\Users\\me\\a.txt done");
        assert_eq!(r, "failed to open <address> at <path>\n  <path> done");
        assert!(!r.contains("me/"));
    }

    #[test]
    fn blanks_quoted_paths_with_spaces() {
        // How yt-dlp reports file errors.
        let line = "ERROR: unable to open for writing: [Errno 13] Permission denied: '/Users/sam/Downloads/My summer clip.mp4.part' (retrying)";
        let r = redact_lines(line);
        assert_eq!(r, "ERROR: unable to open for writing: [Errno 13] Permission denied: '<path>' (retrying)");
        assert!(!r.contains("sam") && !r.contains("summer"));
        assert_eq!(redact_lines("saved to \"/home/kim/Videos/a b c.mkv\", done"), "saved to \"<path>\", done");
        assert_eq!(redact_lines("in (/Users/kim/x.mp4) now"), "in (<path>) now");
        assert_eq!(redact_lines(r"copy 'C:\Users\Kim\Videos\clip one.mp4' failed"), "copy '<path>' failed");
        assert_eq!(redact_lines(r"open \\server\share\clip.mp4"), "open <path>");
        // Quotes around other things are left alone.
        assert_eq!(redact_lines("format 'best' is not available"), "format 'best' is not available");
        assert_eq!(redact_lines("fetch 'https://site.test/v?id=1' failed"), "fetch '<address>' failed");
    }

    #[test]
    fn keeps_where_the_app_crashed() {
        let r = redact_lines(
            "Crash@tauri://localhost/assets/index-abc.js:78:8\nrender@http://localhost:1420/node_modules/.vite/deps/react.js?v=8d8e:14:2\n\
             fetch@https://site.test/watch?v=1:2:3\n  at /Users/me/Develop/app/src-tauri/src/jobs.rs:42:5\n  at /Users/me/Movies/clip.mp4",
        );
        assert_eq!(
            r,
            "Crash@tauri://localhost/assets/index-abc.js:78:8\nrender@http://localhost:1420/node_modules/.vite/deps/react.js:14:2\n\
             fetch@<address>\n  at <path>/src/jobs.rs:42:5\n  at <path>"
        );
    }

    #[test]
    fn writes_and_keeps_the_newest() {
        let dir = std::env::temp_dir().join(format!("tdl-crash-{}", uuid::Uuid::new_v4().simple()));
        let p = write_to(&dir, "test", "boom at https://a.test/x", "/Users/me/secret.txt").unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("What failed:\nboom at <address>"));
        assert!(text.contains("<path>") && !text.contains("secret"));
        for i in 0..MAX_REPORTS + 5 {
            std::fs::write(dir.join(format!("crash-{:013}-old.txt", i)), "x").unwrap();
        }
        prune(&dir);
        let left = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(left, MAX_REPORTS);
        assert!(p.exists(), "the newest report is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
