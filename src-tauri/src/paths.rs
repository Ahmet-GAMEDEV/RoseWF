//! Where this app keeps its files, and where it finds FrameForge's.

use std::path::{Path, PathBuf};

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
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
