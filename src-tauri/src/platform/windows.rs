//! Windows platform implementation.

// ─── Credential Store ─────────────────────────────────────────────────────────

pub fn save_credentials(target: &str, email: &str, token: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_TYPE_GENERIC, CRED_PERSIST_LOCAL_MACHINE,
    };
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    let target_wide: Vec<u16> = OsStr::new(target).encode_wide().chain(Some(0)).collect();
    let user_wide: Vec<u16> = OsStr::new(email).encode_wide().chain(Some(0)).collect();
    let token_bytes = token.as_bytes();

    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: target_wide.as_ptr() as *mut _,
        Comment: std::ptr::null_mut(),
        LastWritten: unsafe { std::mem::zeroed() },
        CredentialBlobSize: token_bytes.len() as u32,
        CredentialBlob: token_bytes.as_ptr() as *mut _,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: user_wide.as_ptr() as *mut _,
    };
    let ok = unsafe { CredWriteW(&cred, 0) };
    if ok == 0 { Err("Failed to save to Windows Credential Manager".into()) } else { Ok(()) }
}

pub fn load_credentials(target: &str) -> Result<Option<(String, String)>, String> {
    use windows_sys::Win32::Security::Credentials::{
        CredReadW, CredFree, CREDENTIALW, CRED_TYPE_GENERIC,
    };
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::slice;

    let target_wide: Vec<u16> = OsStr::new(target).encode_wide().chain(Some(0)).collect();
    let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(target_wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
    if ok == 0 || cred_ptr.is_null() { return Ok(None); }

    let cred = unsafe { &*cred_ptr };
    let email = unsafe {
        let ptr = cred.UserName;
        if ptr.is_null() { String::new() } else {
            let len = (0..).take_while(|&i| *ptr.offset(i) != 0).count();
            String::from_utf16_lossy(slice::from_raw_parts(ptr, len))
        }
    };
    let token = unsafe {
        if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 { String::new() } else {
            String::from_utf8_lossy(slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)).to_string()
        }
    };
    unsafe { CredFree(cred_ptr as *mut _); }
    Ok(Some((email, token)))
}

pub fn delete_credentials(target: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let target_wide: Vec<u16> = OsStr::new(target).encode_wide().chain(Some(0)).collect();
    unsafe { CredDeleteW(target_wide.as_ptr(), CRED_TYPE_GENERIC, 0); }
    Ok(())
}

// ─── Process Access ───────────────────────────────────────────────────────────

pub fn find_warframe_pid() -> Option<u32> {
    use std::mem;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32First, Process32Next,
            PROCESSENTRY32, TH32CS_SNAPPROCESS,
        },
    };
    // CreateToolhelp32Snapshot can fail sporadically while processes are
    // spawning/exiting (e.g. during Warframe startup via the launcher). Only a
    // failed snapshot is worth retrying; a successful enumeration without a
    // match genuinely means "not found".
    for _ in 0..3 {
        let found = unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                None::<Option<u32>>
            } else {
                let mut entry: PROCESSENTRY32 = mem::zeroed();
                entry.dwSize = mem::size_of::<PROCESSENTRY32>() as u32;

                let mut found = None;
                if Process32First(snapshot, &mut entry) != 0 {
                    loop {
                        let name_len = entry.szExeFile.iter().position(|&b| b == 0).unwrap_or(260);
                        let raw_name = &entry.szExeFile[..name_len];
                        // Fast zero-alloc check: skip 99%+ of unrelated Windows processes.
                        if raw_name.get(..8).is_some_and(|p| p.eq_ignore_ascii_case(b"warframe")) {
                            let name = String::from_utf8_lossy(raw_name).to_lowercase();
                            if is_game_process(&name) {
                                found = Some(entry.th32ProcessID);
                                break;
                            }
                        }
                        if Process32Next(snapshot, &mut entry) == 0 { break; }
                    }
                }
                CloseHandle(snapshot);
                Some(found)
            }
        };
        match found {
            // Snapshot succeeded (with or without a match): definitive result.
            Some(pid) => return pid,
            // Snapshot failed: wait briefly and retry.
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    None
}

/// True for the actual game process; launcher/helper processes excluded.
fn is_game_process(name: &str) -> bool {
    name.starts_with("warframe")
        && !name.contains("launcher")
        && !name.contains("companion")
        && !name.contains("crash")
        && !name.contains("downloader")
        && !name.contains("installer")
        && !name.contains("updater")
}

// ── Clipboard ──────────────────────────────────────────────────────────────────

/// Puts `text` on the clipboard. It only writes the clipboard: nothing is typed
/// or pasted into any window.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
        },
    };
    // The standard format number; its constant sits behind the whole OLE feature.
    const CF_UNICODETEXT: u32 = 13;

    let wide: Vec<u16> = OsStr::new(text).encode_wide().chain(Some(0)).collect();

    // Filled before the clipboard is opened, so a failure leaves its contents alone.
    // SAFETY: the block holds `wide.len()` u16 values and is written while locked.
    let memory = unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(wide.as_slice()));
        if memory.is_null() {
            return Err("Could not allocate clipboard memory".into());
        }
        let target = GlobalLock(memory).cast::<u16>();
        if target.is_null() {
            GlobalFree(memory);
            return Err("Could not lock clipboard memory".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
        GlobalUnlock(memory);
        memory
    };

    // Another program may be holding the clipboard for a moment.
    let opened = (0..5).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // SAFETY: no window is needed to hold the clipboard open.
        unsafe { OpenClipboard(0) != 0 }
    });

    // SAFETY: the clipboard is used only while open. The system owns `memory`
    // once SetClipboardData succeeds; until then it is ours to free.
    unsafe {
        let copied = opened && EmptyClipboard() != 0 && SetClipboardData(CF_UNICODETEXT, memory as _) != 0;
        if opened {
            CloseClipboard();
        }
        if copied {
            Ok(())
        } else {
            GlobalFree(memory);
            Err("Could not write to the clipboard".into())
        }
    }
}

// ── Own Memory ─────────────────────────────────────────────────────────────────

/// Hand this process's resident pages back to Windows; those still needed fault
/// back in when touched. Only ever the current process, never another one.
pub fn trim_process_memory() -> bool {
    use windows_sys::Win32::System::{
        Memory::SetProcessWorkingSetSizeEx, ProcessStatus::K32EmptyWorkingSet, Threading::GetCurrentProcess,
    };
    // SAFETY: the pseudo handle of the current process is always valid and needs
    // no closing. Both limits at the maximum mean "trim now, set no limit".
    unsafe {
        let process = GetCurrentProcess();
        let resized = SetProcessWorkingSetSizeEx(process, usize::MAX, usize::MAX, 0) != 0;
        let emptied = K32EmptyWorkingSet(process) != 0;
        resized || emptied
    }
}

/// Working set of this process.
pub fn memory_usage_bytes() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: the struct is plain numbers, so zeroes are valid, and the API writes
    // at most `size` bytes of it. The pseudo handle is always valid.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = size;
        let ok = K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) != 0;
        ok.then_some(counters.WorkingSetSize as u64)
    }
}

// ── File Identity ──────────────────────────────────────────────────────────────

/// Identity of an open file: volume serial plus file index. Two launches write
/// two files at the same path, and the pair is what tells them apart.
pub type FileId = (u32, u32, u32);

/// Reads the identity of `file` through the handle already open on it.
///
/// `MetadataExt::file_index` and `volume_serial_number` report the same two
/// numbers without `unsafe`, but both are still unstable (`windows_by_handle`),
/// so this call is the stable way to get them.
pub fn file_identity(file: &std::fs::File) -> std::io::Result<FileId> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // The handle stays open for this call; the API initializes info on success.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, info.as_mut_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}
