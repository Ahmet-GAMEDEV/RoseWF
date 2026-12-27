//! Tauri commands for the trading screen: thin adapters over `state.wfm`.
//!
//! Trimmed from FrameForge. Its embedded login window is gone on purpose: it hid
//! that it was an app from the login pages, which warframe.market's rules for
//! third-party clients forbid. Login is the e-mail/password form only.
//!
//! Synchronous commands run on the UI thread, so every command that goes to the
//! network is `async` and does its `Wfm` call through [`blocking`].

use std::path::Path;
use std::sync::{Arc, Mutex};

use tauri::State;

use crate::credentials;
use crate::seller::catalog::{lenient, parse_item_list};
use crate::seller::market::{load_item_stats, load_market_items, StatBucket};
use crate::wfm::{NewOrder, OrderAuditItem, Wfm, WfmItem, WfmRivenAttribute};
use crate::AppState;

/// Run a blocking `Wfm` call (HTTP, WebSocket, rate-limit sleeps) on the
/// blocking pool.
async fn blocking<T: Send + 'static>(
    wfm: Arc<Wfm>,
    f: impl FnOnce(Arc<Wfm>) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(wfm))
        .await
        .map_err(|e| format!("Task: {}", e))?
}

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
pub(crate) async fn wfm_refresh_token(state: State<'_, AppState>) -> Result<(), String> {
    blocking(state.wfm.clone(), |wfm| wfm.refresh()).await
}

/// Restore a session from saved token data (JSON string).
/// Returns (username, status) so the frontend can set both in one step.
#[tauri::command]
pub(crate) async fn wfm_set_jwt(state: State<'_, AppState>, jwt: String) -> Result<(String, String), String> {
    // `jwt` is the JSON bundle saved by wfm_save_credentials (or, for old saves,
    // a bare access token — restore_from_json handles both).
    blocking(state.wfm.clone(), move |wfm| wfm.restore_from_json(&jwt)).await
}

/// Log in via v1 signin (current recommended method per WFM Discord).
/// Token is returned in the set-cookie header: "JWT=eyJ...; Path=/; ..."
/// Use it as: Authorization: Bearer <token>
#[tauri::command]
pub(crate) async fn wfm_login(state: State<'_, AppState>, email: String, password: String) -> Result<String, String> {
    blocking(state.wfm.clone(), move |wfm| wfm.login(&email, &password)).await
}

/// Fetch current in-game buy and sell orders for an item, sorted by price.
/// `mod_rank` and `subtype`, when provided, filter the results to that variant.
#[tauri::command]
pub(crate) async fn wfm_get_item_orders(
    state: State<'_, AppState>,
    url_name: String,
    mod_rank: Option<u32>,
    subtype: Option<String>,
) -> Result<serde_json::Value, String> {
    blocking(state.wfm.clone(), move |wfm| wfm.item_orders(&url_name, mod_rank, subtype.as_deref())).await
}

/// 90-day price statistics for an item (daily medians for the chart), from the
/// cache the seller uses.
#[tauri::command]
pub(crate) async fn wfm_get_item_statistics(state: State<'_, AppState>, url_name: String) -> Result<Vec<StatBucket>, String> {
    blocking(state.wfm.clone(), move |wfm| {
        Ok(load_item_stats(&wfm, &url_name)?.map_or_else(Vec::new, |stats| stats.days))
    })
    .await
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
pub(crate) async fn wfm_fetch_status(state: State<'_, AppState>) -> Result<String, String> {
    blocking(state.wfm.clone(), |wfm| wfm.fetch_status()).await
}

/// Return the current session token data as JSON for saving.
#[tauri::command]
pub(crate) fn wfm_get_jwt(state: State<AppState>) -> Option<String> {
    state.wfm.token_json()
}

/// Fetch the authenticated user's active buy + sell orders.
#[tauri::command]
pub(crate) async fn wfm_get_orders(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    blocking(state.wfm.clone(), |wfm| wfm.my_orders()).await
}

/// Compare the user's visible orders with their ingame rivals. Read-only: it
/// reports suggestions and never changes an order.
#[tauri::command]
pub(crate) async fn wfm_audit_my_orders(state: State<'_, AppState>) -> Result<Vec<OrderAuditItem>, String> {
    blocking(state.wfm.clone(), |wfm| {
        let slugs = load_wfm_items(&wfm)?.into_iter().map(|item| (item.id, item.url_name)).collect();
        wfm.audit_my_orders(&slugs)
    })
    .await
}

/// Set WFM online status via WebSocket.
/// Connects, authenticates, sends status with 6-hour duration, then disconnects.
/// The duration means status persists even after the connection closes.
/// Values: "online" | "ingame" | "invisible"
#[tauri::command]
pub(crate) async fn wfm_set_status(state: State<'_, AppState>, status: String) -> Result<(), String> {
    blocking(state.wfm.clone(), move |wfm| wfm.set_status(&status)).await
}

/// Item details for a slug, needed to create orders. `modMaxRank` is the field
/// name the popup expects.
#[tauri::command]
pub(crate) async fn wfm_get_item_info(state: State<'_, AppState>, url_name: String) -> Result<serde_json::Value, String> {
    let mut data = blocking(state.wfm.clone(), move |wfm| wfm.item_info(&url_name)).await?;
    if data["maxRank"].is_u64() {
        data["modMaxRank"] = data["maxRank"].clone();
    }
    Ok(data)
}

/// Create an order from the item popup.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Each one is a named field of the frontend call.
pub(crate) async fn wfm_create_order(
    state: State<'_, AppState>,
    item_id: String,
    order_type: String,
    platinum: u32,
    quantity: u32,
    visible: bool,
    mod_rank: Option<u32>,
    subtype: Option<String>,
    per_trade: Option<u32>,
) -> Result<serde_json::Value, String> {
    let order = NewOrder {
        item_id,
        order_type,
        platinum,
        quantity,
        visible,
        rank: mod_rank,
        subtype,
        per_trade,
    };
    blocking(state.wfm.clone(), move |wfm| wfm.create_order(&order)).await
}

/// Update an existing order's price, quantity, or visibility.
#[tauri::command]
pub(crate) async fn wfm_update_order(state: State<'_, AppState>, order_id: String, platinum: u32, quantity: u32, visible: bool) -> Result<serde_json::Value, String> {
    blocking(state.wfm.clone(), move |wfm| wfm.update_order(&order_id, platinum, quantity, visible)).await
}

/// Delete an order.
#[tauri::command]
pub(crate) async fn wfm_delete_order(state: State<'_, AppState>, order_id: String) -> Result<(), String> {
    blocking(state.wfm.clone(), move |wfm| wfm.delete_order(&order_id)).await
}

/// Complete part or all of an order and record the transaction on WFM.
#[tauri::command]
pub(crate) async fn wfm_close_order(state: State<'_, AppState>, order_id: String, quantity: u32) -> Result<serde_json::Value, String> {
    blocking(state.wfm.clone(), move |wfm| wfm.close_order(&order_id, quantity)).await
}

/// The cheapest live riven auctions for one weapon.
#[tauri::command]
pub(crate) async fn wfm_search_riven_auctions(
    state: State<'_, AppState>,
    weapon_url_name: String,
) -> Result<serde_json::Value, String> {
    blocking(state.wfm.clone(), move |wfm| wfm.search_riven_auctions(&weapon_url_name)).await
}

/// What Kuva Lich or Tenet Sister weapons go for among sellers who are online.
#[tauri::command]
pub(crate) async fn wfm_search_adversary_auctions(
    state: State<'_, AppState>,
    kind: String,
    weapon: Option<String>,
    element: Option<String>,
    has_ephemera: Option<bool>,
    min_damage: Option<u32>,
) -> Result<serde_json::Value, String> {
    blocking(state.wfm.clone(), move |wfm| {
        wfm.search_adversary_auctions(&kind, weapon.as_deref(), element.as_deref(), has_ephemera, min_damage)
    })
    .await
}

/// Post a revealed riven as an auction on warframe.market.
#[tauri::command]
pub(crate) async fn wfm_create_riven_auction(
    state: State<'_, AppState>,
    params: RivenAuctionParams,
) -> Result<serde_json::Value, String> {
    let json = blocking(state.wfm.clone(), move |wfm| {
        wfm.create_riven_auction(
            &params.weapon_url_name, &params.riven_name, params.mastery_level, params.mod_rank,
            params.re_rolls, &params.polarity, &params.attributes, params.starting_price,
            params.buyout_price, params.minimal_reputation, &params.note, params.visible,
            params.is_direct_sell,
        )
    })
    .await?;
    update_auction_ids(&state.auction_ids, &crate::auction_ids_path(), None, new_auction_id(&json));
    Ok(json)
}

/// Fetch the current user's active riven auctions from warframe.market.
/// Tries v2 /auctions/my first (returns all including hidden); falls back to the v1 profile
/// endpoint which only returns visible auctions.
#[tauri::command]
pub(crate) async fn wfm_get_my_riven_auctions(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let stored_ids = state.auction_ids.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let (json, gone) = blocking(state.wfm.clone(), move |wfm| wfm.my_riven_auctions(&stored_ids)).await?;
    remove_auction_ids(&state.auction_ids, &crate::auction_ids_path(), &gone);
    Ok(json)
}

fn new_auction_id(json: &serde_json::Value) -> Option<&str> {
    json["payload"]["auction"]["id"].as_str()
}

/// Change the stored auction ids, then save the list to `path` if it differs.
/// FrameForge-created auctions can be hidden, and the WFM profile endpoint only
/// lists visible ones, so their ids are the only way to fetch them back.
///
/// The lock is held across the write: commands run concurrently, and two writers
/// would share one temporary file and could save an older list over a newer one.
/// Never call this around a network request.
fn edit_auction_ids(ids: &Mutex<Vec<String>>, path: &Path, edit: impl FnOnce(&mut Vec<String>)) {
    let mut ids = ids.lock().unwrap_or_else(|e| e.into_inner());
    let before = ids.clone();
    edit(&mut ids);
    if *ids != before {
        if let Ok(json) = serde_json::to_string(&*ids) {
            let _ = crate::paths::atomic_write(path, json.as_bytes());
        }
    }
}

/// Drop and/or record one auction id.
fn update_auction_ids(ids: &Mutex<Vec<String>>, path: &Path, remove: Option<&str>, add: Option<&str>) {
    edit_auction_ids(ids, path, |ids| {
        ids.retain(|id| Some(id.as_str()) != remove);
        if let Some(add) = add {
            if !ids.iter().any(|id| id == add) {
                ids.push(add.to_string());
            }
        }
    });
}

/// Forget auctions that no longer exist. Ids recorded since they were looked up
/// stay.
fn remove_auction_ids(ids: &Mutex<Vec<String>>, path: &Path, gone: &[String]) {
    if !gone.is_empty() {
        edit_auction_ids(ids, path, |ids| ids.retain(|id| !gone.contains(id)));
    }
}

/// Switch a riven auction between Auction and Direct Sale types.
/// The close-and-recreate lives in `Wfm`; here we reconcile the stored auction
/// ids — drop the closed one, record its replacement.
#[tauri::command]
pub(crate) async fn wfm_switch_riven_type(
    state: State<'_, AppState>,
    auction_id: String,
    new_is_direct_sell: bool,
    starting_price: u32,
    buyout_price: Option<u32>,
    visible: bool,
) -> Result<serde_json::Value, String> {
    let old_id = auction_id.clone();
    let (json, rejected) = blocking(state.wfm.clone(), move |wfm| {
        wfm.switch_riven_type(&old_id, new_is_direct_sell, starting_price, buyout_price, visible)
    })
    .await?;
    // The old listing is now closed (whether or not WFM accepted the new
    // type); drop its id and record the replacement that stands in for it.
    update_auction_ids(&state.auction_ids, &crate::auction_ids_path(), Some(&auction_id), new_auction_id(&json));
    rejected.map_or(Ok(json), Err)
}

/// Delete a riven auction via the /close endpoint.
#[tauri::command]
pub(crate) async fn wfm_delete_auction(state: State<'_, AppState>, auction_id: String) -> Result<(), String> {
    let id = auction_id.clone();
    blocking(state.wfm.clone(), move |wfm| wfm.delete_auction(&id)).await?;
    update_auction_ids(&state.auction_ids, &crate::auction_ids_path(), Some(&auction_id), None);
    Ok(())
}

/// Update a riven auction's starting price, buyout price, and visibility.
/// Sends PUT /v1/auctions/entry/{id}. Pass buyout_price=None to clear the buyout.
#[tauri::command]
pub(crate) async fn wfm_update_auction(state: State<'_, AppState>, auction_id: String, starting_price: u32, buyout_price: Option<u32>, visible: bool) -> Result<(), String> {
    blocking(state.wfm.clone(), move |wfm| wfm.update_auction(&auction_id, starting_price, buyout_price, visible)).await
}

/// Toggle visibility of a riven auction (visible / hidden).
#[tauri::command]
pub(crate) async fn wfm_set_auction_visible(state: State<'_, AppState>, auction_id: String, visible: bool) -> Result<(), String> {
    blocking(state.wfm.clone(), move |wfm| wfm.set_auction_visible(&auction_id, visible)).await
}

/// The warframe.market item list, for names and slugs in the UI.
#[tauri::command]
pub(crate) async fn fetch_wfm_items(state: State<'_, AppState>) -> Result<Vec<WfmItem>, String> {
    blocking(state.wfm.clone(), |wfm| load_wfm_items(&wfm)).await
}

/// The item list, from the day-long cache when it is fresh.
fn load_wfm_items(wfm: &Wfm) -> Result<Vec<WfmItem>, String> {
    load_market_items(wfm, |bytes| {
        let items = parse_wfm_items(bytes)?;
        // An empty list must not be cached for a day.
        if items.is_empty() {
            return Err("warframe.market item list came back empty".into());
        }
        Ok(items)
    })
}

fn parse_wfm_items(bytes: &[u8]) -> Result<Vec<WfmItem>, String> {
    #[derive(serde::Deserialize)]
    struct Item {
        #[serde(default, deserialize_with = "lenient")]
        id: Option<String>,
        #[serde(default, deserialize_with = "lenient")]
        slug: Option<String>,
        #[serde(default, deserialize_with = "lenient")]
        i18n: Option<I18n>,
    }
    #[derive(serde::Deserialize)]
    struct I18n {
        en: Option<Texts>,
    }
    #[derive(serde::Deserialize)]
    struct Texts {
        #[serde(default, deserialize_with = "lenient")]
        name: Option<String>,
        #[serde(default, deserialize_with = "lenient")]
        thumb: Option<String>,
    }
    parse_item_list(bytes, |item: Item| {
        let en = item.i18n?.en?;
        let mut item = WfmItem {
            id: item.id?,
            item_name: crate::wfm::sanitize_display_name(&en.name?),
            url_name: item.slug?,
            thumb: en.thumb.map(|t| format!("https://warframe.market/static/assets/{t}")),
        };
        // Thousands of these are held at once; `parse_item_list` trims the list.
        for text in [&mut item.id, &mut item.item_name, &mut item.url_name].into_iter().chain(&mut item.thumb) {
            text.shrink_to_fit();
        }
        Some(item)
    })
    .map_err(|e| format!("Parse: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::async_runtime::block_on;

    #[test]
    fn blocking_runs_off_the_calling_thread_and_passes_results_through() {
        let caller = std::thread::current().id();
        let wfm = Arc::new(Wfm::new());
        let worker = block_on(blocking(wfm.clone(), |_| Ok(std::thread::current().id()))).unwrap();
        assert_ne!(worker, caller);
        let error = block_on(blocking(wfm, |_| Err::<(), _>("HTTP 401: expired".into())));
        // Unchanged: the frontend looks for "401" to refresh the session.
        assert_eq!(error, Err("HTTP 401: expired".into()));
    }

    #[test]
    fn the_item_list_for_the_ui_keeps_names_slugs_and_thumbs() {
        let body = br#"{"data":[
            {"id":"a","slug":"flow","i18n":{"en":{"name":"Flow ","thumb":"f.png","icon":"i.png"}}},
            {"id":"b","slug":"bare","i18n":{"en":{"name":"Bare","thumb":null}}},
            {"id":"c","i18n":{"en":{"name":"No slug"}}}
        ]}"#;
        let items = parse_wfm_items(body).unwrap();
        let seen: Vec<_> = items.iter().map(|i| (i.item_name.as_str(), i.url_name.as_str(), i.thumb.as_deref())).collect();
        assert_eq!(
            seen,
            [("Flow", "flow", Some("https://warframe.market/static/assets/f.png")), ("Bare", "bare", None)]
        );
        assert_eq!(items.capacity(), items.len());
        for text in items.iter().flat_map(|i| [&i.id, &i.item_name, &i.url_name].into_iter().chain(&i.thumb)) {
            assert_eq!(text.capacity(), text.len(), "{text}");
        }
        assert!(parse_wfm_items(b"<html>").is_err());
    }

    #[test]
    fn blocking_reports_a_panic_as_an_error() {
        let result = block_on(blocking(Arc::new(Wfm::new()), |_| -> Result<(), String> { panic!("boom") }));
        assert!(result.unwrap_err().starts_with("Task: "));
    }

    fn temp_file(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("fft-{}-{name}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    fn saved(path: &Path) -> Vec<String> {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn auction_ids_are_recorded_replaced_and_removed() {
        let path = temp_file("auction-ids");
        let ids = Mutex::new(Vec::new());
        // Nothing to change, nothing written.
        update_auction_ids(&ids, &path, Some("missing"), None);
        assert!(!path.exists());

        update_auction_ids(&ids, &path, None, Some("a"));
        update_auction_ids(&ids, &path, None, Some("b"));
        update_auction_ids(&ids, &path, None, Some("a"));
        assert_eq!(saved(&path), ["a", "b"]);
        update_auction_ids(&ids, &path, Some("a"), Some("c"));
        assert_eq!(saved(&path), ["b", "c"]);
        update_auction_ids(&ids, &path, Some("b"), None);
        assert_eq!(saved(&path), ["c"]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn concurrent_auction_id_updates_all_reach_the_file() {
        let path = temp_file("auction-ids-concurrent");
        let ids = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for i in 0..16 {
                let (ids, path) = (&ids, &path);
                scope.spawn(move || update_auction_ids(ids, path, None, Some(&i.to_string())));
            }
        });
        assert_eq!(saved(&path), *ids.lock().unwrap());
        assert_eq!(saved(&path).len(), 16);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_closed_or_unknown_hidden_auction_is_pruned_from_the_file() {
        let (base, server) = crate::wfm::tests::answer_in_order(vec![
            (200, r#"{"payload":{"auctions":[]}}"#),
            (200, r#"{"payload":{"auction":{"id":"closed","closed":true}}}"#),
            (404, "{}"),
            (200, r#"{"payload":{"auction":{"id":"hidden","closed":false}}}"#),
        ]);
        let path = temp_file("auction-ids-pruned");
        let ids = Mutex::new(["closed", "missing", "hidden"].map(String::from).to_vec());
        let stored = ids.lock().unwrap().clone();
        let (_, gone) = Wfm::for_test(base).my_riven_auctions(&stored).unwrap();
        server.join().unwrap();
        // Recorded while the lookup was running: must survive the pruning.
        ids.lock().unwrap().push("new".into());

        remove_auction_ids(&ids, &path, &gone);
        assert_eq!(*ids.lock().unwrap(), ["hidden", "new"]);
        assert_eq!(saved(&path), ["hidden", "new"]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn new_auction_id_is_read_from_the_create_response() {
        let json = serde_json::json!({ "payload": { "auction": { "id": "x1" } } });
        assert_eq!(new_auction_id(&json), Some("x1"));
        assert_eq!(new_auction_id(&serde_json::json!({})), None);
    }
}
