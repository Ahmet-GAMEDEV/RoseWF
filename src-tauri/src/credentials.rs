//! The warframe.market token, kept in Windows Credential Manager. The password
//! itself is never stored.

use crate::platform;

/// Separate from FrameForge's own entry: sharing one would let each app's token
/// refresh invalidate the other's session.
const WFM_TARGET: &str = "RoseWF_WFM";
const LEGACY_WFM_TARGET: &str = "FrameForgeTrader_WFM";

#[tauri::command]
pub(crate) fn wfm_save_credentials(email: String, token: String) -> Result<(), String> {
    platform::save_credentials(WFM_TARGET, &email, &token)
}

#[tauri::command]
pub(crate) fn wfm_load_credentials() -> Result<Option<(String, String)>, String> {
    match platform::load_credentials(WFM_TARGET)? {
        Some(creds) => Ok(Some(creds)),
        None => platform::load_credentials(LEGACY_WFM_TARGET),
    }
}

pub(crate) fn delete() -> Result<(), String> {
    let _ = platform::delete_credentials(LEGACY_WFM_TARGET);
    platform::delete_credentials(WFM_TARGET)
}
