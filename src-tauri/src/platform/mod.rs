//! OS-specific helpers, trimmed from FrameForge to what trading needs:
//! the credential store, "is the game running", and file identity for the log
//! tailer. There is deliberately no process-memory access in this app.

#[cfg(target_os = "windows")]
mod windows;
#[cfg(not(target_os = "windows"))]
mod unix;

#[cfg(target_os = "windows")]
pub use windows::{
    copy_to_clipboard, delete_credentials, file_identity, find_warframe_pid, load_credentials,
    save_credentials, FileId,
};
#[cfg(not(target_os = "windows"))]
pub use unix::{
    copy_to_clipboard, delete_credentials, file_identity, find_warframe_pid, load_credentials,
    save_credentials, FileId,
};
