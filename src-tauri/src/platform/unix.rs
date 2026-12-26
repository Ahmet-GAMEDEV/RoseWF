//! Non-Windows platform fallback so unit tests and checks run cleanly on Linux/macOS
//! (e.g., CI and cloud sandboxes). The desktop release targets Windows.

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

pub fn save_credentials(_target: &str, _email: &str, _token: &str) -> Result<(), String> {
    Err("Credential store is only supported on Windows".into())
}

pub fn load_credentials(_target: &str) -> Result<Option<(String, String)>, String> {
    Ok(None)
}

pub fn delete_credentials(_target: &str) -> Result<(), String> {
    Ok(())
}

pub fn copy_to_clipboard(_text: &str) -> Result<(), String> {
    Err("Native clipboard is only used on Windows".into())
}

pub fn find_warframe_pid() -> Option<u32> {
    None
}

/// Identity of an open file: device ID plus inode number on Unix.
pub type FileId = (u64, u64);

#[cfg(unix)]
pub fn file_identity(file: &std::fs::File) -> std::io::Result<FileId> {
    let meta = file.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
pub fn file_identity(_file: &std::fs::File) -> std::io::Result<FileId> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "file_identity is unsupported on this target",
    ))
}
