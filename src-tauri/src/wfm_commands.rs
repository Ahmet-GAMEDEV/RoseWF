//! Tauri commands for the trading screen: thin adapters over `state.wfm`.
//!
//! Trimmed from FrameForge. Its embedded login window is gone on purpose: it hid
//! that it was an app from the login pages, which warframe.market's rules for
//! third-party clients forbid. Login is the e-mail/password form only.

use tauri::State;

use crate::credentials;
use crate::wfm::{NewOrder, WfmItem, WfmRivenAttribute};
use crate::AppState;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RivenAuctionParams {
    weapon_url_name: String,
    riven_name: String,
    mastery_level: u32,
    mod_rank: u8,
    re_rolls: u32,
    polarity: String,
    attributes: Vec<WfmRivenAttribute>,
    starting_price: u32,
    buyout_price: Option<u32>,
    minimal_reputation: u32,
    note: String,
    visible: bool,
    is_direct_sell: bool,
}

/// Use the stored refresh token to silently get a new access token.
#[tauri::command]
pub(crate) fn wfm_refresh_token(state: State<AppState>) -> Result<(), String> {
    state.wfm.refresh()
}

/// Restore a session from saved token data (JSON string).
/// Returns (username, status) so the frontend can set both in one step.
#[tauri::command]
pub(crate) fn wfm_set_jwt(state: State<AppState>, jwt: String) -> Result<(String, String), String> {
    // `jwt` is the JSON bundle saved by wfm_save_credentials (or, for old saves,
    // a bare access token — restore_from_json handles both).
    state.wfm.restore_from_json(&jwt)
}

/// Log in via v1 signin (current recommended method per WFM Discord).
/// Token is returned in the set-cookie header: "JWT=eyJ...; Path=/; ..."
/// Use it as: Authorization: Bearer <token>
#[tauri::command]
pub(crate) fn wfm_login(state: State<AppState>, email: String, password: String) -> Result<String, String> {
    state.wfm.login(&email, &password)
}

/// Fetch current in-game buy and sell orders for an item, sorted by price.
/// When `mod_rank` is provided the results are filtered to that specific rank only.
#[tauri::command]
pub(crate) fn wfm_get_item_orders(state: State<AppState>, url_name: String, mod_rank: Option<u32>) -> Result<serde_json::Value, String> {
    state.wfm.item_orders(&url_name, mod_rank)
}

/// Fetch 90-day price statistics for an item (daily medians for the chart).
#[tauri::command]
pub(crate) fn wfm_get_item_statistics(state: State<AppState>, url_name: String) -> Result<serde_json::Value, String> {
    state.wfm.item_statistics(&url_name)
}

/// Clear the session, in memory and on disk: a saved token would otherwise log
/// the user back in on the next launch.
#[tauri::command]
pub(crate) fn wfm_logout(state: State<AppState>) -> Result<(), String> {
    state.wfm.clear_session();
    credentials::delete()
}

/// Return (username, status) for the current session, or None if not logged in.
#[tauri::command]
pub(crate) fn wfm_get_session(state: State<AppState>) -> Option<(String, String)> {
    state.wfm.identity()
}

/// Fetch the user's actual current status from WFM (`/v2/me`).
/// Returns one of: "online" | "ingame" | "invisible" | "offline".
/// Call this after session restore so the UI reflects what WFM actually has,
/// not just the hardcoded default.
#[tauri::command]
pub(crate) fn wfm_fetch_status(state: State<AppState>) -> Result<String, String> {
    state.wfm.fetch_status()
}

/// Return the current session token data as JSON for saving.
#[tauri::command]
pub(crate) fn wfm_get_jwt(state: State<AppState>) -> Option<String> {
    state.wfm.token_json()
}

/// Fetch the authenticated user's active buy + sell orders.
#[tauri::command]
pub(crate) fn wfm_get_orders(state: State<AppState>) -> Result<serde_json::Value, String> {
    state.wfm.my_orders()
}

/// Set WFM online status via WebSocket.
/// Connects, authenticates, sends status with 6-hour duration, then disconnects.
/// The duration means status persists even after the connection closes.
/// Values: "online" | "ingame" | "invisible"
#[tauri::command]
pub(crate) async fn wfm_set_status(state: State<'_, AppState>, status: String) -> Result<(), String> {
    // The WebSocket round-trip is blocking; run it off the async runtime.
    let wfm = state.wfm.clone();
    tauri::async_runtime::spawn_blocking(move || wfm.set_status(&status))
        .await
        .map_err(|e| format!("Task: {}", e))?
}

/// Item details for a slug, needed to create orders. `modMaxRank` is the field
/// name the popup expects.
#[tauri::command]
pub(crate) fn wfm_get_item_info(state: State<AppState>, url_name: String) -> Result<serde_json::Value, String> {
    let mut data = state.wfm.item_info(&url_name)?;
    if data["maxRank"].is_u64() {
        data["modMaxRank"] = data["maxRank"].clone();
    }
    Ok(data)
}

/// Create an order from the item popup.
#[tauri::command]
pub(crate) fn wfm_create_order(
    state: State<AppState>,
    item_id: String,
    order_type: String,
    platinum: u32,
    quantity: u32,
    visible: bool,
    mod_rank: Option<u32>,
) -> Result<serde_json::Value, String> {
    state.wfm.create_order(&NewOrder {
        item_id,
        order_type,
        platinum,
        quantity,
        visible,
        rank: mod_rank,
        subtype: None,
        per_trade: None,
    })
}

/// Update an existing order's price, quantity, or visibility.
#[tauri::command]
pub(crate) fn wfm_update_order(state: State<AppState>, order_id: String, platinum: u32, quantity: u32, visible: bool) -> Result<serde_json::Value, String> {
    state.wfm.update_order(&order_id, platinum, quantity, visible)
}

/// Delete an order.
#[tauri::command]
pub(crate) fn wfm_delete_order(state: State<AppState>, order_id: String) -> Result<(), String> {
    state.wfm.delete_order(&order_id)
}

/// Complete part or all of an order and record the transaction on WFM.
#[tauri::command]
pub(crate) fn wfm_close_order(state: State<AppState>, order_id: String, quantity: u32) -> Result<serde_json::Value, String> {
    state.wfm.close_order(&order_id, quantity)
}

/// Post a revealed riven as an auction on warframe.market.
#[tauri::command]
pub(crate) fn wfm_create_riven_auction(
    state: State<AppState>,
    params: RivenAuctionParams,
) -> Result<serde_json::Value, String> {
    let json = state.wfm.create_riven_auction(
        &params.weapon_url_name, &params.riven_name, params.mastery_level, params.mod_rank,
        params.re_rolls, &params.polarity, &params.attributes, params.starting_price,
        params.buyout_price, params.minimal_reputation, &params.note, params.visible,
        params.is_direct_sell,
    )?;
    record_new_auction_id(&state, &json);
    Ok(json)
}

/// Fetch the current user's active riven auctions from warframe.market.
/// Tries v2 /auctions/my first (returns all including hidden); falls back to the v1 profile
/// endpoint which only returns visible auctions.
#[tauri::command]
pub(crate) async fn wfm_get_my_riven_auctions(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let stored_ids = state.auction_ids.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let wfm = state.wfm.clone();
    tauri::async_runtime::spawn_blocking(move || wfm.my_riven_auctions(&stored_ids))
        .await
        .map_err(|e| e.to_string())?
}

fn save_auction_ids(state: &State<AppState>) {
    let ids = state.auction_ids.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Ok(json) = serde_json::to_string(&ids) {
        let _ = crate::paths::atomic_write(&crate::auction_ids_path(), json.as_bytes());
    }
}

/// Record a newly created auction's id so hidden auctions survive restarts.
/// FrameForge-created auctions can be hidden, and the WFM profile endpoint only
/// lists visible ones, so their ids are the only way to fetch them back.
fn record_new_auction_id(state: &State<AppState>, json: &serde_json::Value) {
    if let Some(id) = json["payload"]["auction"]["id"].as_str() {
        let mut ids = state.auction_ids.lock().unwrap_or_else(|e| e.into_inner());
        if !ids.contains(&id.to_string()) {
            ids.push(id.to_string());
            drop(ids);
            save_auction_ids(state);
        }
    }
}

/// Switch a riven auction between Auction and Direct Sale types.
/// The close-and-recreate lives in `Wfm`; here we reconcile the stored auction
/// ids — drop the closed one, record its replacement.
#[tauri::command]
pub(crate) fn wfm_switch_riven_type(
    state: State<AppState>,
    auction_id: String,
    new_is_direct_sell: bool,
    starting_price: u32,
    buyout_price: Option<u32>,
    visible: bool,
) -> Result<serde_json::Value, String> {
    let (json, rejected) = state.wfm.switch_riven_type(&auction_id, new_is_direct_sell, starting_price, buyout_price, visible)?;
    // The old listing is now closed (whether or not WFM accepted the new
    // type); drop its id and record the replacement that stands in for it.
    state.auction_ids.lock().unwrap_or_else(|e| e.into_inner()).retain(|id| id != &auction_id);
    save_auction_ids(&state);
    record_new_auction_id(&state, &json);
    rejected.map_or(Ok(json), Err)
}

/// Delete a riven auction via the /close endpoint.
#[tauri::command]
pub(crate) fn wfm_delete_auction(state: State<AppState>, auction_id: String) -> Result<(), String> {
    state.wfm.delete_auction(&auction_id)?;
    state.auction_ids.lock().unwrap_or_else(|e| e.into_inner()).retain(|id| id != &auction_id);
    save_auction_ids(&state);
    Ok(())
}

/// Update a riven auction's starting price, buyout price, and visibility.
/// Sends PUT /v1/auctions/entry/{id}. Pass buyout_price=None to clear the buyout.
#[tauri::command]
pub(crate) fn wfm_update_auction(state: State<AppState>, auction_id: String, starting_price: u32, buyout_price: Option<u32>, visible: bool) -> Result<(), String> {
    state.wfm.update_auction(&auction_id, starting_price, buyout_price, visible)
}

/// Toggle visibility of a riven auction (visible / hidden).
#[tauri::command]
pub(crate) fn wfm_set_auction_visible(state: State<AppState>, auction_id: String, visible: bool) -> Result<(), String> {
    state.wfm.set_auction_visible(&auction_id, visible)
}

/// The warframe.market item list, for names and slugs in the UI.
#[tauri::command]
pub(crate) async fn fetch_wfm_items(state: State<'_, AppState>) -> Result<Vec<WfmItem>, String> {
    let wfm = state.wfm.clone();
    let raw = tauri::async_runtime::spawn_blocking(move || wfm.items_raw()).await.map_err(|e| e.to_string())??;
    Ok(raw
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some(WfmItem {
                id: v["id"].as_str()?.to_string(),
                item_name: crate::wfm::sanitize_display_name(v["i18n"]["en"]["name"].as_str()?),
                url_name: v["slug"].as_str()?.to_string(),
                thumb: v["i18n"]["en"]["thumb"].as_str().map(|t| format!("https://warframe.market/static/assets/{t}")),
            })
        })
        .collect())
}
