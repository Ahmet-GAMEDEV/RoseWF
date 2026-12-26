//! FrameForge Trader: FrameForge's warframe.market trading module on its own,
//! with a seller on top that makes the decisions.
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
mod wfm;
mod wfm_commands;

use std::sync::{Arc, Mutex};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use seller::engine::{Engine, Mode, Notice, Snapshot};
use seller::planner::Config;
use wfm::Wfm;

pub(crate) struct AppState {
    pub wfm: Arc<Wfm>,
    pub engine: Arc<Engine>,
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
/// app serializes nothing.
#[tauri::command]
fn seller_state_if_changed(state: State<AppState>, since: u64, known_username: Option<String>) -> Option<Snapshot> {
    state
        .engine
        .snapshot_if_changed(since)
        .or_else(|| (state.engine.username() != known_username).then(|| state.engine.snapshot()))
}

#[tauri::command]
fn seller_set_mode(state: State<AppState>, mode: String) -> Result<(), String> {
    state.engine.set_mode(match mode.as_str() {
        "stopped" => Mode::Stopped,
        "trial" => Mode::Trial,
        "live" => Mode::Live,
        other => return Err(format!("bilinmeyen mod: {other}")),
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

#[tauri::command]
fn seller_dismiss_offer(state: State<AppState>, id: u64) {
    state.engine.dismiss_offer(id);
}

// ─── System tray ──────────────────────────────────────────────────────────────

const TRAY_ID: &str = "main";

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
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
        let _ = app.notification().builder().title("Canlı satış başlatılamadı").body(error).show();
    }
}

/// Without a tray the app still works; closing the window then quits as usual.
fn setup_tray(app: &tauri::App) {
    // On Linux the tray library is loaded at run time and panics when missing.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build_tray(app))) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::warn!("sistem tepsisi kurulamadı: {e}"),
        Err(_) => tracing::warn!("sistem tepsisi kurulamadı: tepsi kitaplığı yüklenemedi"),
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let Some(icon) = app.default_window_icon().cloned() else {
        tracing::warn!("sistem tepsisi kurulamadı: uygulama simgesi yok");
        return Ok(());
    };
    let show = MenuItem::with_id(app, "show", "Pencereyi göster", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle_live", "Canlı satışı başlat / Durdur", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Çıkış", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &toggle, &quit])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("FrameForge Trader")
        .menu(&menu)
        // The left button opens the window; the menu is on the right button.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main_window(app),
            "toggle_live" => toggle_live(app),
            "quit" => {
                app.state::<AppState>().engine.shutdown();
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
                let seller::engine::Sale { player, items, platinum, thank_you, .. } = sale;
                // Written here because the webview may be refused while the game has focus.
                let copied = auto_copy && thank_you.as_deref().is_some_and(|text| platform::copy_to_clipboard(text).is_ok());
                let _ = app.emit("trade-completed", TradeEvent { player, items, platinum, thank_you, auto_copy, copied });
                return;
            }
            Notice::Offer(o) => (format!("{}: {} ({}p)", o.from, o.item, o.price), o.verdict),
            Notice::Sale(s) => (format!("Satıldı: +{}p", s.platinum), s.items.join(", ")),
            Notice::Trouble(text) => ("Satıcı durdu".to_string(), text),
        };
        let _ = app.notification().builder().title(title).body(body).show();
    })
}

pub fn run() {
    init_logging();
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
            app.manage(AppState { wfm, engine, auction_ids: Mutex::new(auction_ids) });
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
        ])
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                // Never hide without a tray icon: nothing could bring the window back.
                if window.state::<AppState>().engine.should_minimize_to_tray()
                    && window.app_handle().tray_by_id(TRAY_ID).is_some()
                    && window.hide().is_ok()
                {
                    api.prevent_close();
                }
            }
            tauri::WindowEvent::Destroyed => window.state::<AppState>().engine.shutdown(),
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
    };
    Ok(seller::planner::plan(&inputs, &mut market, chrono::Utc::now()))
}
