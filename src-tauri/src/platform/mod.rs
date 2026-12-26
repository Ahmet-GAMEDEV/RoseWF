//! OS-specific helpers, trimmed from FrameForge to what trading needs:
//! the credential store, "is the game running", file identity for the log tailer,
//! and the size of this app's own memory. There is deliberately no access to the
//! memory of any other process in this app.

#[cfg(target_os = "windows")]
mod windows;
#[cfg(not(target_os = "windows"))]
mod unix;

#[cfg(target_os = "windows")]
pub use windows::{
    copy_to_clipboard, delete_credentials, file_identity, find_warframe_pid, load_credentials,
    memory_usage_bytes, save_credentials, trim_process_memory, FileId,
};
#[cfg(not(target_os = "windows"))]
pub use unix::{
    copy_to_clipboard, delete_credentials, file_identity, find_warframe_pid, load_credentials,
    memory_usage_bytes, save_credentials, trim_process_memory, FileId,
};

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
mod tests {
    #[test]
    fn this_process_reports_its_own_memory_and_survives_a_trim() {
        assert!(super::memory_usage_bytes().is_some_and(|bytes| bytes > 0));
        super::trim_process_memory();
        assert!(super::memory_usage_bytes().is_some_and(|bytes| bytes > 0));
    }
}
