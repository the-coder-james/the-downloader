//! Writing the app's own files (settings, history, bookmarks, the companion
//! token) so they are never half-written or readable by other users.

use std::io::Write;
use std::path::Path;

/// Writes `data` to `path` through a temporary file in the same folder, then
/// renames it into place: a reader sees the old file or the new one, never
/// part of one. The temporary name is unique, so two writers can't mix their
/// bytes. On Unix the file is created readable by its owner only (0600), with
/// no moment where it is readable by others.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options.open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Keeps a file that could not be read as `<name>.bad` (replacing an older
/// one), so the next save doesn't overwrite what might still be recovered.
pub fn keep_unreadable(path: &Path) {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    match std::fs::rename(path, &bad) {
        Ok(()) => log::warn!("kept the unreadable {} as {}", path.display(), Path::new(&bad).display()),
        Err(e) => log::warn!("could not keep the unreadable {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tdl-files-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn writes_whole_private_files() {
        let dir = temp_dir();
        let path = dir.join("state.json");
        std::fs::write(&path, "old").unwrap();
        write_private(&path, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Writers at the same time: the file is always one of the whole texts.
        let texts: Vec<String> = (0..8).map(|i| format!("{{\"writer\":{i},\"pad\":\"{}\"}}", "x".repeat(20_000))).collect();
        std::thread::scope(|s| {
            for t in &texts {
                let path = &path;
                s.spawn(move || {
                    for _ in 0..20 {
                        write_private(path, t.as_bytes()).unwrap();
                    }
                });
            }
        });
        let end = std::fs::read_to_string(&path).unwrap();
        assert!(texts.contains(&end));
        // No temporary files are left.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        keep_unreadable(&path);
        assert!(!path.exists() && dir.join("state.json.bad").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
