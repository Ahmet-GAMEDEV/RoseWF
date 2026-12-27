//! RoseWF, a fork of FrameForge (GPL-3.0, WyrmStudios): its warframe.market
//! trading module on its own, with a seller on top that makes the decisions.
//!
//! It never touches the game: inventory comes from the files FrameForge writes,
//! trades and whispers from the game's own log. Handing items over in the trade
//! window stays with the player.

mod credentials;
mod game_log;
mod log_tail;
mod paths;
mod platform;
pub mod seller;
mod watchlist;
mod wfm;
mod wfm_commands;
mod world;

use std::sync::{Arc, Mutex};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State, UserAttentionType};
use tauri_plugin_notification::NotificationExt;

use seller::engine::{Engine, Mode, Notice, Offer, Sale, Snapshot};
use seller::intel::MarketIntelReport;
use seller::planner::{Config, Trend};
use watchlist::{NewWatch, WatchAlert, WatchEvent, WatchItem, WatchPatch, WatchSide, Watchlist};
use wfm::Wfm;

pub(crate) struct AppState {
    pub wfm: Arc<Wfm>,
    pub engine: Arc<Engine>,
    pub watchlist: Arc<Watchlist>,
    /// Hidden riven auctions are not in the profile listing; their ids are the
    /// only way to find them again.
    pub auction_ids: Mutex<Vec<String>>,
}

pub(crate) fn auction_ids_path() -> std::path::PathBuf {
    paths::data_dir().join("auction_ids.json")
}

// ─── Seller commands ──────────────────────────────────────────────────────────

#[tauri::command]
fn seller_state(state: State<AppState>) -> Snapshot {
    state.engine.snapshot()
}

/// The polling variant: `null` when version `since` is still current, so an idle
/// app serializes nothing. The plan is left out when the caller holds version
/// `since_plan` of it.
#[tauri::command]
fn seller_state_if_changed(
    state: State<AppState>,
    since: u64,
    since_plan: Option<u64>,
    known_username: Option<String>,
) -> Option<Snapshot> {
    state.engine.snapshot_if_changed(since, since_plan).or_else(|| {
        (state.engine.username() != known_username).then(|| state.engine.snapshot_since_plan(since_plan))
    })
}

#[tauri::command]
fn seller_set_mode(state: State<AppState>, mode: String) -> Result<(), String> {
    state.engine.set_mode(match mode.as_str() {
        "stopped" => Mode::Stopped,
        "trial" => Mode::Trial,
        "live" => Mode::Live,
        other => return Err(format!("unknown mode: {other}")),
    })
}

/// Called by the UI once the saved session is restored.
#[tauri::command]
fn seller_resume(state: State<AppState>) -> bool {
    state.engine.resume()
}

#[tauri::command]
fn seller_run_now(state: State<AppState>) {
    state.engine.run_now();
}

#[tauri::command]
fn seller_set_config(state: State<AppState>, config: Config) {
    state.engine.set_config(config);
}

#[tauri::command]
fn seller_clear_listings(state: State<AppState>) -> Result<(), String> {
    state.engine.clear_listings()
}

/// Market research, farm guide and riven prices over the last 7 or 30 days.
#[tauri::command]
async fn market_intel_load(
    state: State<'_, AppState>,
    window_days: u32,
    force_refresh: Option<bool>,
) -> Result<MarketIntelReport, String> {
    let wfm = state.wfm.clone();
    tauri::async_runtime::spawn_blocking(move || seller::intel::load(&wfm, window_days, force_refresh.unwrap_or(false)))
        .await
        .map_err(|e| format!("Task: {e}"))?
}

/// The open void fissures and the open-world cycles, at most two minutes old.
#[tauri::command]
async fn live_world_load(state: State<'_, AppState>, force_refresh: Option<bool>) -> Result<world::LiveWorldState, String> {
    let wfm = state.wfm.clone();
    tauri::async_runtime::spawn_blocking(move || world::load(&wfm, force_refresh.unwrap_or(false)))
        .await
        .map_err(|e| format!("Task: {e}"))?
}

/// The whole sales history, for the CSV export.
#[tauri::command]
fn seller_all_sales(state: State<AppState>) -> Vec<Sale> {
    state.engine.all_sales()
}

#[tauri::command]
fn seller_dismiss_offer(state: State<AppState>, id: u64) {
    state.engine.dismiss_offer(id);
}

#[tauri::command]
fn seller_set_offer_stage(state: State<AppState>, id: u64, stage: seller::engine::OfferStage) {
    state.engine.set_offer_stage(id, stage);
}

#[tauri::command]
fn seller_copy_next_invite(state: State<AppState>) -> Result<Option<Offer>, String> {
    state.engine.copy_next_invite()
}

#[tauri::command]
fn seller_block_buyer(state: State<AppState>, player: String) {
    state.engine.block_buyer(&player);
}

#[tauri::command]
fn seller_unblock_buyer(state: State<AppState>, player: String) {
    state.engine.unblock_buyer(&player);
}

// ─── Memory commands ──────────────────────────────────────────────────────────

/// Memory of this process alone; WebView2 draws the window in its own processes.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryInfo {
    rss_bytes: Option<u64>,
    mode: Mode,
    holding_game_data: bool,
    holding_catalog: bool,
}

fn memory_info(engine: &Engine) -> MemoryInfo {
    let (holding_game_data, holding_catalog) = engine.memory_flags();
    MemoryInfo { rss_bytes: platform::memory_usage_bytes(), mode: engine.mode(), holding_game_data, holding_catalog }
}

#[tauri::command]
fn app_memory_info(state: State<AppState>) -> MemoryInfo {
    memory_info(&state.engine)
}

#[tauri::command]
fn app_trim_memory(app: tauri::AppHandle, state: State<AppState>) -> MemoryInfo {
    state.engine.trim_memory();
    world::clear_memory_cache();
    if let Some(window) = app.get_webview_window("main") {
        if !window.is_visible().unwrap_or(true) {
            set_webview_low_memory(&window, true);
        }
    }
    platform::trim_process_memory();
    memory_info(&state.engine)
}

// ─── Price watch commands ─────────────────────────────────────────────────────

#[tauri::command]
fn watchlist_list(state: State<AppState>) -> Vec<WatchItem> {
    state.watchlist.list()
}

#[tauri::command]
fn watchlist_add(state: State<AppState>, watch: NewWatch) -> Result<WatchItem, String> {
    state.watchlist.add(watch)
}

#[tauri::command]
fn watchlist_update(state: State<AppState>, id: u64, patch: WatchPatch) -> Result<WatchItem, String> {
    state.watchlist.update(id, patch)
}

#[tauri::command]
fn watchlist_remove(state: State<AppState>, id: u64) -> Result<(), String> {
    state.watchlist.remove(id)
}

#[tauri::command]
fn watchlist_check_now(state: State<AppState>) -> Result<(), String> {
    state.watchlist.check_now()
}

/// A made-up offer, so the user can see and hear what a real one does. It is not
/// added to the offer list and nothing is sent to anyone.
fn sample_offer() -> Offer {
    Offer {
        id: 0,
        at: chrono::Utc::now(),
        from: "OrdisTest".into(),
        item: "Primed Flow (rank 0)".into(),
        price: 45,
        listed_price: Some(45),
        market_value: Some(42.0),
        diff_pct: Some(0),
        accept: true,
        verdict: "Exact listed price (45p) — accept.".into(),
        reply: "/w OrdisTest Hi! Sure, inviting you now.".into(),
        trend_pct: Some(18.5),
        trend: Some(Trend::Rising),
        auto_copied: None,
        stage: seller::engine::OfferStage::New,
        counter_reply: None,
        lowball_strikes: 0,
    }
}

/// Long enough to switch to another window after pressing the test button:
/// a focused window does not flash.
const TEST_FLASH_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

/// The frontend plays the sound and shows the card for the returned offer.
#[tauri::command]
fn seller_test_notification(app: tauri::AppHandle, state: State<AppState>) -> Result<Offer, String> {
    let offer = sample_offer();
    let (title, body) = format_offer_notification(&offer);
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| format!("Could not show desktop notification: {e}"))?;
    if state.engine.should_flash_taskbar() {
        std::thread::spawn(move || {
            std::thread::sleep(TEST_FLASH_DELAY);
            flash_taskbar(&app);
        });
    }
    Ok(offer)
}

// ─── Notifications ────────────────────────────────────────────────────────────

/// Title and body of the desktop notification for a buyer or incoming whisper.
fn format_offer_notification(o: &Offer) -> (String, String) {
    if o.item.is_empty() {
        return (format!("New whisper from {}", o.from), o.verdict.clone());
    }
    let title = format!("{} wants to buy: {} ({}p)", o.from, o.item, o.price);
    let trend = match (o.trend, o.trend_pct) {
        (Some(Trend::Rising), Some(pct)) => format!(" · 1-week trend: ↗ +{pct:.0}% (rising)"),
        (Some(Trend::Falling), Some(pct)) => format!(" · 1-week trend: ↘ {pct:.0}% (falling)"),
        _ => String::new(),
    };
    (title, format!("{}{trend}", o.verdict))
}

/// Title and body for a finished trade. The sign of the platinum already says
/// what kind of trade it was, so `_trade_type` is not consulted.
fn format_sale_notification(s: &Sale, _trade_type: &str) -> (String, String) {
    // The log does not always give the other player's name.
    let player = if s.player.trim().is_empty() { String::new() } else { format!(" · {}", s.player) };
    let title = match s.platinum {
        p if p > 0 => format!("Sold: +{p}p{player}"),
        p if p < 0 => format!("Bought: {p}p{player}"),
        _ => format!("Trade completed{player}"),
    };
    let body = if s.items.is_empty() { "Trade completed".to_string() } else { s.items.join(", ") };
    (title, body)
}

/// Title and body for a price watch that reached its target.
fn format_watch_notification(a: &WatchAlert) -> (String, String) {
    let title = format!("Price alert: {}", a.name);
    let (does, limit) = match a.side {
        WatchSide::Buy => ("is selling", '≤'),
        WatchSide::Sell => ("is buying", '≥'),
    };
    (title, format!("Target reached: {}p · {} {does} (target {limit} {}p)", a.matched_price, a.player, a.target_price))
}

fn watch_notifier(app: tauri::AppHandle) -> Box<dyn Fn(WatchEvent) + Send + Sync> {
    Box::new(move |event| {
        let alert = match event {
            WatchEvent::Updated => {
                let _ = app.emit("watchlist-updated", ());
                return;
            }
            WatchEvent::Alert(alert) => alert,
        };
        let _ = app.emit("watchlist-alert", &alert);
        let (title, body) = format_watch_notification(&alert);
        let _ = app.notification().builder().title(title).body(body).show();
        if app.try_state::<AppState>().is_some_and(|state| state.engine.should_flash_taskbar()) {
            flash_taskbar(&app);
        }
    })
}

/// Ask for attention unless the user is already looking at the window.
fn flash_taskbar(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    if !window.is_focused().unwrap_or(false) {
        let _ = window.request_user_attention(Some(UserAttentionType::Informational));
    }
}

// ─── WebView memory ───────────────────────────────────────────────────────────

/// Tell WebView2 the window went to the tray (`low`) or is coming back.
///
/// Hiding the window leaves the webview "visible" as far as it knows, so the
/// page is told as well: `document.hidden` is what slows the frontend's poll.
/// Runtimes too old for the memory target keep their normal level.
#[cfg(windows)]
fn set_webview_low_memory(window: &tauri::WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;

    let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    let result = window.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        let _ = controller.SetIsVisible(!low);
        if let Ok(core) = controller.CoreWebView2() {
            if let Ok(wv19) = core.cast::<ICoreWebView2_19>() {
                let _ = wv19.SetMemoryUsageTargetLevel(level);
            }
        }
    });
    if let Err(e) = result {
        tracing::warn!("could not set the WebView2 memory target: {e}");
    }
}

#[cfg(not(windows))]
fn set_webview_low_memory(_window: &tauri::WebviewWindow, _low: bool) {}

// ─── System tray ──────────────────────────────────────────────────────────────

const TRAY_ID: &str = "main";

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        set_webview_low_memory(&window, false);
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn toggle_live(app: &tauri::AppHandle) {
    let engine = &app.state::<AppState>().engine;
    let next = if engine.mode() == Mode::Live { Mode::Stopped } else { Mode::Live };
    if let Err(error) = engine.set_mode(next) {
        // Usually a missing login, which is fixed in the window.
        show_main_window(app);
        let _ = app.notification().builder().title("Could not start live selling").body(error).show();
    }
}

/// Without a tray the app still works; closing the window then quits as usual.
fn setup_tray(app: &tauri::App) {
    // On Linux the tray library is loaded at run time and panics when missing.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build_tray(app))) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::warn!("could not set up the system tray: {e}"),
        Err(_) => tracing::warn!("could not set up the system tray: the tray library failed to load"),
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let Some(icon) = app.default_window_icon().cloned() else {
        tracing::warn!("could not set up the system tray: no application icon");
        return Ok(());
    };
    let show = MenuItem::with_id(app, "show", "Show window", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle_live", "Start / Stop live selling", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &toggle, &quit])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("RoseWF")
        .menu(&menu)
        // The left button opens the window; the menu is on the right button.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main_window(app),
            "toggle_live" => toggle_live(app),
            "quit" => {
                let state = app.state::<AppState>();
                state.watchlist.shutdown();
                state.engine.shutdown();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                    | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
            ) {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

// ─── App entry point ──────────────────────────────────────────────────────────

#[derive(Clone, serde::Serialize)]
struct WhisperEvent {
    #[serde(flatten)]
    whisper: game_log::ParsedWfmWhisper,
    /// Local time, as shown on screen.
    timestamp: String,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TradeEvent {
    player: String,
    items: Vec<String>,
    platinum: i64,
    thank_you: Option<String>,
    auto_copy: bool,
    /// The message is already on the clipboard.
    copied: bool,
}

fn notifier(app: tauri::AppHandle) -> Box<dyn Fn(Notice) + Send + Sync> {
    Box::new(move |notice| {
        let (title, body) = match notice {
            Notice::Whisper(w) => {
                let _ = app.emit("wfm-whisper", WhisperEvent { whisper: w, timestamp: chrono::Local::now().format("%H:%M").to_string() });
                return;
            }
            Notice::ListingsChanged => {
                let _ = app.emit("listings-changed", ());
                return;
            }
            Notice::TradeCompleted { sale, auto_copy } => {
                // A sale (platinum received) was already announced by `Notice::Sale`.
                if sale.platinum <= 0 {
                    let (title, body) = format_sale_notification(&sale, "trade");
                    let _ = app.notification().builder().title(title).body(body).show();
                }
                let Sale { player, items, platinum, thank_you, .. } = sale;
                // Written here because the webview may be refused while the game has focus.
                let copied = auto_copy && thank_you.as_deref().is_some_and(|text| platform::copy_to_clipboard(text).is_ok());
                let _ = app.emit("trade-completed", TradeEvent { player, items, platinum, thank_you, auto_copy, copied });
                return;
            }
            Notice::Offer(o) => {
                let _ = app.emit("offer-received", &o);
                // `try_state`: the engine starts before the state is managed.
                if app.try_state::<AppState>().is_some_and(|state| state.engine.should_flash_taskbar()) {
                    flash_taskbar(&app);
                }
                format_offer_notification(&o)
            }
            Notice::Sale(s) => format_sale_notification(&s, "sale"),
            Notice::Trouble(text) => ("Seller stopped".to_string(), text),
        };
        let _ = app.notification().builder().title(title).body(body).show();
    })
}

pub fn run() {
    init_logging();
    let pruned = paths::prune_stale_temp_files(&paths::data_dir(), std::time::Duration::from_secs(3600));
    if pruned > 0 {
        tracing::info!("removed {pruned} stale temporary file(s)");
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let wfm = Arc::new(Wfm::new());
            let engine = Engine::new(wfm.clone(), paths::data_dir(), notifier(app.handle().clone()));
            engine.spawn();
            let auction_ids = std::fs::read(auction_ids_path())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            let watchlist = Watchlist::new(wfm.clone(), paths::data_dir(), watch_notifier(app.handle().clone()));
            app.manage(AppState { wfm, engine, watchlist: watchlist.clone(), auction_ids: Mutex::new(auction_ids) });
            // After `manage`: its notifier reads the state.
            watchlist.spawn();
            // Its menu reads the state managed above.
            setup_tray(app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            seller_state,
            seller_state_if_changed,
            seller_set_mode,
            seller_resume,
            seller_run_now,
            seller_set_config,
            seller_clear_listings,
            seller_dismiss_offer,
            seller_set_offer_stage,
            seller_copy_next_invite,
            seller_block_buyer,
            seller_unblock_buyer,
            seller_all_sales,
            seller_test_notification,
            app_memory_info,
            app_trim_memory,
            watchlist_list,
            watchlist_add,
            watchlist_update,
            watchlist_remove,
            watchlist_check_now,
            market_intel_load,
            live_world_load,
            credentials::wfm_save_credentials,
            credentials::wfm_load_credentials,
            wfm_commands::fetch_wfm_items,
            wfm_commands::wfm_login,
            wfm_commands::wfm_logout,
            wfm_commands::wfm_refresh_token,
            wfm_commands::wfm_set_jwt,
            wfm_commands::wfm_get_jwt,
            wfm_commands::wfm_get_session,
            wfm_commands::wfm_fetch_status,
            wfm_commands::wfm_set_status,
            wfm_commands::wfm_get_item_orders,
            wfm_commands::wfm_get_item_statistics,
            wfm_commands::wfm_get_item_info,
            wfm_commands::wfm_get_orders,
            wfm_commands::wfm_audit_my_orders,
            wfm_commands::wfm_create_order,
            wfm_commands::wfm_update_order,
            wfm_commands::wfm_delete_order,
            wfm_commands::wfm_close_order,
            wfm_commands::wfm_create_riven_auction,
            wfm_commands::wfm_switch_riven_type,
            wfm_commands::wfm_get_my_riven_auctions,
            wfm_commands::wfm_delete_auction,
            wfm_commands::wfm_update_auction,
            wfm_commands::wfm_set_auction_visible,
            wfm_commands::wfm_search_riven_auctions,
            wfm_commands::wfm_search_adversary_auctions,
        ])
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                // Never hide without a tray icon: nothing could bring the window back.
                if window.state::<AppState>().engine.should_minimize_to_tray()
                    && window.app_handle().tray_by_id(TRAY_ID).is_some()
                    && window.hide().is_ok()
                {
                    api.prevent_close();
                    if let Some(webview) = window.app_handle().get_webview_window(window.label()) {
                        set_webview_low_memory(&webview, true);
                    }
                    let _ = window.app_handle().emit("window-hidden", ());
                    window.state::<AppState>().engine.trim_memory();
                    world::clear_memory_cache();
                    platform::trim_process_memory();
                }
            }
            tauri::WindowEvent::Destroyed => {
                let state = window.state::<AppState>();
                state.watchlist.shutdown();
                state.engine.shutdown();
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn init_logging() {
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("trader")
        .filename_suffix("log")
        .max_log_files(5)
        .build(paths::data_dir().join("logs"));
    if let Ok(file) = file {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::INFO)
            .with_writer(Mutex::new(file))
            .try_init();
    }
}

/// Plan once from the real inventory and return it: no login, no writes to
/// warframe.market. Used by the `plan` command-line tool.
pub fn plan_once() -> Result<seller::planner::Plan, String> {
    use std::collections::HashMap;
    let dir = paths::frameforge_dir();
    let game = seller::source::GameData::load(&dir)?;
    let inventory = seller::source::load_inventory(&dir)?;
    let mut market = seller::market::LiveMarket::new(Arc::new(Wfm::new()));
    let catalog = market.load_catalog()?;
    market.refresh_mirror()?;
    let config = seller::engine::load_saved_config(&paths::data_dir());
    let (listed, sold) = (HashMap::new(), HashMap::new());
    let inputs = seller::planner::Inputs {
        inventory: &inventory,
        game: &game,
        catalog: &catalog,
        config: &config,
        listed: &listed,
        sold: &sold,
        trades_today: 0,
    };
    Ok(seller::planner::plan(&inputs, &mut market, chrono::Utc::now()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(trend: Option<Trend>, trend_pct: Option<f64>) -> Offer {
        Offer { trend, trend_pct, ..sample_offer() }
    }

    fn sale(player: &str, items: &[&str], platinum: i64) -> Sale {
        let items = items.iter().map(|i| i.to_string()).collect();
        Sale { at: chrono::Utc::now(), player: player.into(), items, platinum, thank_you: None }
    }

    fn pair(title: &str, body: &str) -> (String, String) {
        (title.into(), body.into())
    }

    #[test]
    fn an_offer_notification_names_the_buyer_and_the_moving_trend() {
        let (title, body) = format_offer_notification(&offer(Some(Trend::Rising), Some(18.4)));
        assert_eq!(title, "OrdisTest wants to buy: Primed Flow (rank 0) (45p)");
        assert_eq!(body, "Exact listed price (45p) — accept. · 1-week trend: ↗ +18% (rising)");
        let (_, body) = format_offer_notification(&offer(Some(Trend::Falling), Some(-14.0)));
        assert_eq!(body, "Exact listed price (45p) — accept. · 1-week trend: ↘ -14% (falling)");
    }

    #[test]
    fn a_stable_or_unknown_trend_is_left_out() {
        for (trend, pct) in [(Some(Trend::Stable), Some(3.0)), (None, None), (Some(Trend::Rising), None)] {
            assert_eq!(format_offer_notification(&offer(trend, pct)).1, "Exact listed price (45p) — accept.");
        }
    }

    #[test]
    fn a_trade_notification_says_whether_it_sold_bought_or_swapped() {
        let sold = format_sale_notification(&sale("Bob", &["Flow", "Forma ×2"], 50), "sale");
        assert_eq!(sold, pair("Sold: +50p · Bob", "Flow, Forma ×2"));
        let bought = format_sale_notification(&sale("Bob", &[], -20), "purchase");
        assert_eq!(bought, pair("Bought: -20p · Bob", "Trade completed"));
        let swapped = format_sale_notification(&sale("Bob", &["Flow"], 0), "trade");
        assert_eq!(swapped, pair("Trade completed · Bob", "Flow"));
        let nameless = format_sale_notification(&sale(" ", &["Flow"], 5), "sale");
        assert_eq!(nameless, pair("Sold: +5p", "Flow"));
    }

    #[test]
    fn an_incoming_whisper_without_item_text_formats_cleanly() {
        let mut o = sample_offer();
        o.from = "TennoBuyer".into();
        o.item.clear();
        o.price = 0;
        o.verdict = "New in-game whisper — check Warframe chat.".into();
        assert_eq!(
            format_offer_notification(&o),
            pair("New whisper from TennoBuyer", "New in-game whisper — check Warframe chat."),
        );
    }
}
