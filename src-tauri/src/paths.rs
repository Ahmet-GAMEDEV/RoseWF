//! Where this app keeps its files, and where it finds FrameForge's.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// `%LOCALAPPDATA%\FrameForgeTrader`, or `FRAMEFORGE_TRADER_ROOT` when set.
pub fn data_dir() -> PathBuf {
    let dir = std::env::var_os("FRAMEFORGE_TRADER_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| local_app_data().join("FrameForgeTrader"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// FrameForge's cache directory. This app only ever reads from it.
pub fn frameforge_dir() -> PathBuf {
    std::env::var_os("FRAMEFORGE_CACHE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| local_app_data().join("FrameForge"))
}

/// The game's own log file.
pub fn ee_log() -> PathBuf {
    local_app_data().join("Warframe").join("EE.log")
}

fn local_app_data() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir)
}

/// Write through a temporary file, so a crash cannot leave half a file behind.
/// The data is on disk before the rename, so a power cut cannot leave an empty one.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = temp_path(path)?;
    let result = write_synced(&tmp, bytes).and_then(|()| rename_with_retry(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The file is closed on return; Windows cannot rename an open one.
fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    // Only this user may read the state files; the rename keeps the mode.
    // Windows has no mode bits: the profile folder's own ACL applies there.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// A sibling of `path` no other write is using: `.{name}.{pid}.{counter}.tmp`.
fn temp_path(path: &Path) -> std::io::Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut tmp = std::ffi::OsString::from(".");
    tmp.push(name);
    tmp.push(format!(".{}.{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    Ok(path.with_file_name(tmp))
}

/// On Windows an antivirus or indexer holding the file makes the rename fail
/// with `PermissionDenied` for a moment, so that one error is tried again.
fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 1..4 {
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(15));
            }
            other => return other,
        }
    }
    std::fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty directory of this test's own.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fft-paths-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entries(dir: &Path) -> Vec<String> {
        let names = std::fs::read_dir(dir).unwrap();
        names.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn atomic_write_creates_and_overwrites_without_leftovers() {
        let dir = scratch("overwrite");
        let path = dir.join("state.json");
        atomic_write(&path, b"first, and longer").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first, and longer");
        atomic_write(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(entries(&dir), ["state.json"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_files_are_readable_by_the_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("mode");
        let path = dir.join("state.json");
        let mode = || std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        atomic_write(&path, b"new").unwrap();
        assert_eq!(mode(), 0o600);
        // A world-readable file from an older version is tightened by the next save.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        atomic_write(&path, b"again").unwrap();
        assert_eq!(mode(), 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn atomic_write_removes_the_temporary_file_when_the_rename_fails() {
        let dir = scratch("rename-fails");
        // A file cannot be renamed over a directory.
        std::fs::create_dir(dir.join("taken")).unwrap();
        assert!(atomic_write(&dir.join("taken"), b"x").is_err());
        assert_eq!(entries(&dir), ["taken"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn concurrent_atomic_writes_to_one_file_do_not_collide() {
        let dir = scratch("concurrent");
        let path = dir.join("state.json");
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for n in 0..8u8 {
                let (path, start) = (&path, &start);
                scope.spawn(move || {
                    start.wait();
                    for _ in 0..25 {
                        atomic_write(path, &[b'0' + n; 4096]).unwrap();
                    }
                });
            }
        });
        let written = std::fs::read(&path).unwrap();
        assert_eq!(written.len(), 4096);
        assert!(written.iter().all(|b| *b == written[0]), "mixed contents");
        assert_eq!(entries(&dir), ["state.json"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
