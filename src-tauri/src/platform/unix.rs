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

/// Ask the allocator to hand freed heap pages back to the system. Returns
/// whether it gave anything back.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn trim_process_memory() -> bool {
    extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    // SAFETY: glibc's malloc_trim is thread-safe and releases only free heap memory.
    unsafe { malloc_trim(0) != 0 }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn trim_process_memory() -> bool {
    false
}

/// Resident bytes from the text of `/proc/self/statm`, whose second field counts
/// resident pages.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_statm_rss_bytes(text: &str, page_size: u64) -> Option<u64> {
    text.split_whitespace().nth(1)?.parse::<u64>().ok()?.checked_mul(page_size)
}

/// Resident memory of this process.
#[cfg(target_os = "linux")]
pub fn memory_usage_bytes() -> Option<u64> {
    // Assumes the usual page size: Linux is only a development target.
    parse_statm_rss_bytes(&std::fs::read_to_string("/proc/self/statm").ok()?, 4096)
}

#[cfg(not(target_os = "linux"))]
pub fn memory_usage_bytes() -> Option<u64> {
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

#[cfg(test)]
mod tests {
    use super::parse_statm_rss_bytes;

    #[test]
    fn statm_gives_the_resident_pages_in_bytes() {
        assert_eq!(parse_statm_rss_bytes("51234 3750 2100 12 0 9000 0\n", 4096), Some(3750 * 4096));
        assert_eq!(parse_statm_rss_bytes("10 0 0", 4096), Some(0));
    }

    #[test]
    fn broken_or_empty_statm_gives_nothing() {
        for text in ["", " \n", "51234", "51234 abc 1", "51234 -5 1", "1 18446744073709551615"] {
            assert_eq!(parse_statm_rss_bytes(text, 4096), None, "{text:?}");
        }
    }
}
