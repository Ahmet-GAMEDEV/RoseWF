//! The warframe.market token, kept in Windows Credential Manager. The password
//! itself is never stored.

use crate::platform;

/// Separate from FrameForge's own entry: sharing one would let each app's token
/// refresh invalidate the other's session.
const WFM_TARGET: &str = "FrameForgeTrader_WFM";

#[tauri::command]
pub(crate) fn wfm_save_credentials(email: String, token: String) -> Result<(), String> {
    platform::save_credentials(WFM_TARGET, &email, &token)
}

#[tauri::command]
pub(crate) fn wfm_load_credentials() -> Result<Option<(String, String)>, String> {
    platform::load_credentials(WFM_TARGET)
}

pub(crate) fn delete() -> Result<(), String> {
    platform::delete_credentials(WFM_TARGET)
}
