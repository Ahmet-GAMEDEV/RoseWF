//! The running seller. One worker thread owns every decision and every write, so
//! a sale, a price change and a button press can never race each other.
//!
//! In trial mode it plans and shows, and writes nothing to warframe.market.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Days, Local, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};

use super::buyer::{self, BuyConfig, BuyLine};
use super::catalog::{Catalog, MarketItem};
use super::listing_key;
use super::market::LiveMarket;
use super::planner::{self, Config, Inputs, Listed, MissionStatusMode, OfferAutoCopy, Plan, SellLine, SetRecipe};
use super::reconcile::{self, Action, Limits, LiveOrder, Managed};
use super::source::{self, GameData, Inventory};
use crate::game_log::{
    collect_trade_completion, contains_ascii_ci, detect_game_activity, parse_chat_tab_added, parse_outgoing_irc_target,
    parse_wfm_whisper, GameActivity, ParsedTrade, ParsedWfmWhisper, WhisperTabTracker,
};
use crate::log_tail::LogTail;
use crate::wfm::{NewOrder, Wfm};
use crate::{paths, platform};

/// New listings per cycle.
const MAX_CREATES: usize = 10;
/// New buy orders per cycle.
const MAX_BUY_CREATES: usize = 5;
/// Older inventories may only shrink listings, never add to them.
const INVENTORY_MAX_AGE_HOURS: i64 = 24;
const STATUS_RENEW: Duration = Duration::from_secs(5 * 3600);
const STATE_FILE: &str = "trader_state.json";
const LOG_LINES: usize = 200;
/// How often the game process and the inventory file are looked at.
const WATCH_EVERY: Duration = Duration::from_secs(10);
/// Least time between two cycles started by a changed inventory.
const INVENTORY_DEBOUNCE: Duration = Duration::from_secs(30);
/// A mission or hub has to last this long before the status follows.
const MISSION_DEBOUNCE: Duration = Duration::from_secs(15);
const SALES_KEPT: usize = 1000;
/// Planning can take minutes. Orders read longer ago than this are read again
/// before anything is changed: the user may have edited one meanwhile.
const ORDERS_FRESH: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Stopped,
    /// Decide and show, write nothing.
    Trial,
    Live,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sale {
    pub at: DateTime<Utc>,
    pub player: String,
    pub items: Vec<String>,
    pub platinum: i64,
    /// The thank-you whisper for this trade, ready to paste.
    #[serde(default)]
    pub thank_you: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopSoldItem {
    /// One item, or all items of a bundle joined with " + ".
    pub name: String,
    /// Copies of a single item; for a bundle, how often it was sold.
    pub count: u32,
    pub platinum: i64,
}

/// Net platinum and number of trades of one UTC day.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStat {
    /// `YYYY-MM-DD`.
    pub date: String,
    pub platinum: i64,
    pub count: u32,
}

/// Totals over every stored trade. Platinum is net: purchases subtract.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesSummary {
    pub today_plat: i64,
    pub today_count: u32,
    pub week_plat: i64,
    pub week_count: u32,
    pub total_plat: i64,
    pub total_count: u32,
    /// Gross over every stored trade: what sales brought in and purchases cost.
    pub sold_plat: i64,
    pub sold_count: u32,
    pub bought_plat: i64,
    pub bought_count: u32,
    pub top_items: Vec<TopSoldItem>,
    /// The last [`SERIES_DAYS`] days, oldest first, days without a trade included.
    pub daily_series: Vec<DailyStat>,
}

const TOP_ITEMS: usize = 5;
const SERIES_DAYS: u64 = 14;

/// Days are UTC days, like the trade allowance; a week is today and the six before.
pub fn summarize_sales(sales: &[Sale], now: DateTime<Utc>) -> SalesSummary {
    let today = now.date_naive();
    let mut summary = SalesSummary {
        daily_series: (0..SERIES_DAYS)
            .rev()
            .filter_map(|back| today.checked_sub_days(Days::new(back)))
            .map(|day| DailyStat { date: day.format("%Y-%m-%d").to_string(), platinum: 0, count: 0 })
            .collect(),
        ..Default::default()
    };
    let mut earners: HashMap<String, (u32, i64)> = HashMap::new();
    for sale in sales {
        let day = sale.at.date_naive();
        summary.total_plat += sale.platinum;
        summary.total_count += 1;
        if sale.platinum > 0 {
            summary.sold_plat += sale.platinum;
            summary.sold_count += 1;
        } else if sale.platinum < 0 {
            summary.bought_plat -= sale.platinum;
            summary.bought_count += 1;
        }
        // Counted back from today, the last entry. Older and future days have none.
        let back = usize::try_from((today - day).num_days()).ok();
        let index = back.and_then(|back| summary.daily_series.len().checked_sub(back + 1));
        if let Some(stat) = index.map(|i| &mut summary.daily_series[i]) {
            stat.platinum += sale.platinum;
            stat.count += 1;
        }
        if (today - day).num_days() < 7 {
            summary.week_plat += sale.platinum;
            summary.week_count += 1;
        }
        if day == today {
            summary.today_plat += sale.platinum;
            summary.today_count += 1;
        }
        if sale.platinum <= 0 || sale.items.is_empty() {
            continue;
        }
        let (name, count) = match sale.items.as_slice() {
            [only] => split_quantity(only),
            many => {
                // The order in the trade window must not split a bundle in two.
                let mut names: Vec<&str> = many.iter().map(String::as_str).collect();
                names.sort_unstable();
                (names.join(" + "), 1)
            }
        };
        let entry = earners.entry(name).or_default();
        entry.0 += count;
        entry.1 += sale.platinum;
    }
    let mut top: Vec<TopSoldItem> =
        earners.into_iter().map(|(name, (count, platinum))| TopSoldItem { name, count, platinum }).collect();
    top.sort_by(|a, b| b.platinum.cmp(&a.platinum).then(b.count.cmp(&a.count)).then_with(|| a.name.cmp(&b.name)));
    top.truncate(TOP_ITEMS);
    summary.top_items = top;
    summary
}

/// "Flow ×3", as a sale stores it, is three of "Flow".
fn split_quantity(item: &str) -> (String, u32) {
    item.rsplit_once(" ×")
        .and_then(|(name, n)| Some((name.to_string(), n.parse().ok()?)))
        .unwrap_or_else(|| (item.to_string(), 1))
}

/// Copies sold in game that the inventory file does not show yet.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    /// What the inventory said when the sale happened.
    baseline: i64,
    sold: i64,
    at: DateTime<Utc>,
}

/// Everything that has to survive a restart.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    config: Config,
    managed: HashMap<String, Managed>,
    cooldown: HashMap<String, DateTime<Utc>>,
    pending: HashMap<String, Pending>,
    sales: Vec<Sale>,
    was_live: bool,
    /// Buy orders the automatic buyer opened, by order id.
    managed_buys: HashMap<String, Managed>,
    /// Buy orders the user deleted, by listing key.
    buy_cooldown: HashMap<String, DateTime<Utc>>,
    /// Lowball count per lowercase player name (capped at 500 entries).
    lowball_strikes: HashMap<String, u32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// Grows with every line and never changes; the list's key on screen.
    pub id: u64,
    pub at: DateTime<Utc>,
    pub level: &'static str,
    pub text: String,
}

/// Where a buyer's whisper stands in the trade queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OfferStage {
    #[default]
    New,
    Invited,
    Busy,
    Countered,
    Done,
}

/// Someone whispered an offer for one of our items.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    /// Unique while the app runs; the list shifts as new offers arrive.
    pub id: u64,
    pub at: DateTime<Utc>,
    pub from: String,
    pub item: String,
    pub price: u32,
    /// What we ask: the open listing's price, else the planned one.
    pub listed_price: Option<u32>,
    /// What it really sells for, if the plan knows.
    pub market_value: Option<f64>,
    /// The offer against `listed_price`, in percent.
    pub diff_pct: Option<i32>,
    pub accept: bool,
    pub verdict: String,
    /// Ready to paste into the game chat.
    pub reply: String,
    /// The item's one-week price change in percent, if the plan has the item.
    pub trend_pct: Option<f64>,
    pub trend: Option<planner::Trend>,
    /// What was put on the clipboard by itself: "invite", "reply" or "busy".
    #[serde(default)]
    pub auto_copied: Option<String>,
    /// Progress of this offer in the whisper queue.
    #[serde(default)]
    pub stage: OfferStage,
    /// One-click counter-offer whisper for lowball offers.
    #[serde(default)]
    pub counter_reply: Option<String>,
    /// How many lowball whispers this buyer has sent so far.
    #[serde(default)]
    pub lowball_strikes: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Grows with every visible change; an unchanged number means nothing to redraw.
    pub version: u64,
    pub mode: Mode,
    pub busy: bool,
    pub error: Option<String>,
    pub username: Option<String>,
    pub game_running: bool,
    /// On a mission, so no trade is possible; false while the game is closed.
    pub in_mission: bool,
    /// True while scheduled quiet hours are currently active.
    pub in_quiet_hours: bool,
    /// Only the last trades of the day are left, and they are kept for dear items.
    pub reserve_active: bool,
    /// Today's net platinum has reached the daily goal.
    pub daily_goal_reached: bool,
    pub last_cycle: Option<DateTime<Utc>>,
    #[serde(serialize_with = "shared_plan")]
    pub plan: Option<Arc<Plan>>,
    /// Grows with every new plan.
    pub plan_version: u64,
    /// `plan` is left out because the caller already holds `plan_version`.
    pub plan_unchanged: bool,
    pub managed: Vec<Managed>,
    /// Open buy orders of the automatic buyer.
    pub managed_buys: Vec<Managed>,
    pub offers: Vec<Offer>,
    pub sales: Vec<Sale>,
    pub trades_today: u32,
    pub sales_summary: SalesSummary,
    pub log: Vec<LogLine>,
    pub config: Config,
}

/// Serializes the shared plan in place, without serde's `rc` feature.
fn shared_plan<S: serde::Serializer>(plan: &Option<Arc<Plan>>, serializer: S) -> Result<S::Ok, S::Error> {
    plan.as_deref().serialize(serializer)
}

enum Event {
    Trade(ParsedTrade),
    Whisper(ParsedWfmWhisper),
    /// The player went on a mission or came back.
    Activity(GameActivity),
    /// Delete every listing this app opened.
    Clear,
    /// Give back what memory the current mode can do without.
    TrimMemory,
}

#[derive(Default)]
struct Inner {
    mode: Mode,
    store: Store,
    plan: Option<Arc<Plan>>,
    plan_version: u64,
    /// Numbers the state snapshots taken for saving.
    save_seq: u64,
    busy: bool,
    run_now: bool,
    /// The next cycle must not reuse cached order books.
    refresh_books: bool,
    error: Option<String>,
    last_cycle: Option<DateTime<Utc>>,
    next_cycle: Option<Instant>,
    game_running: bool,
    /// What the game log last said.
    in_mission: bool,
    /// When the status should follow a change of `in_mission`.
    status_due: Option<Instant>,
    events: VecDeque<Event>,
    offers: VecDeque<Offer>,
    next_offer_id: u64,
    log: VecDeque<LogLine>,
    next_log_id: u64,
    version: u64,
    /// As last reported.
    seen: Seen,
}

/// What a `Snapshot` shows that can change without the engine writing anything:
/// login, logout, midnight UTC, and quiet hours beginning or ending.
#[derive(Clone, Default, PartialEq)]
struct Seen {
    username: Option<String>,
    trades_today: u32,
    /// Matters on its own: the summary's week moves at midnight UTC.
    day: Option<NaiveDate>,
    in_quiet_hours: bool,
}

impl Inner {
    /// Call after changing anything a `Snapshot` shows.
    fn bump(&mut self) {
        self.version += 1;
    }

    fn set_game_running(&mut self, running: bool) {
        if self.game_running == running {
            return;
        }
        self.game_running = running;
        if !running {
            self.in_mission = false;
            self.status_due = None;
        }
        self.bump();
    }

    fn set_plan(&mut self, plan: Arc<Plan>) {
        self.plan = Some(plan);
        self.plan_version += 1;
        self.bump();
    }

    /// A snapshot without the plan, if the caller holds version `since_plan` of it.
    fn snapshot_for(&self, since_plan: Option<u64>) -> Snapshot {
        let mut snapshot = self.snapshot();
        if since_plan == Some(self.plan_version) {
            snapshot.plan = None;
            snapshot.plan_unchanged = true;
        }
        snapshot
    }

    fn observe(&mut self, username: Option<String>) {
        self.observe_at(username, Utc::now(), Local::now().hour() as u8);
    }

    fn observe_at(&mut self, username: Option<String>, at: DateTime<Utc>, local_hour: u8) {
        let now = Seen {
            username,
            trades_today: trades_on(&self.store.sales, at),
            day: Some(at.date_naive()),
            in_quiet_hours: planner::is_quiet_hour(local_hour, &self.store.config.quiet_hours),
        };
        if self.seen != now {
            self.seen = now;
            self.bump();
        }
    }

    fn snapshot(&self) -> Snapshot {
        let by_name = |orders: &HashMap<String, Managed>| {
            let mut all: Vec<Managed> = orders.values().cloned().collect();
            all.sort_by(|a, b| a.name.cmp(&b.name));
            all
        };
        let Seen { username, trades_today, in_quiet_hours, .. } = self.seen.clone();
        let sales_summary = summarize_sales(&self.store.sales, Utc::now());
        Snapshot {
            version: self.version,
            mode: self.mode,
            busy: self.busy,
            error: self.error.clone(),
            username,
            game_running: self.game_running,
            in_mission: self.game_running && self.in_mission,
            in_quiet_hours,
            reserve_active: planner::effective_min_price(&self.store.config, trades_today).1,
            daily_goal_reached: goal_reached(sales_summary.today_plat, &self.store.config),
            last_cycle: self.last_cycle,
            plan: self.plan.clone(),
            plan_version: self.plan_version,
            plan_unchanged: false,
            managed: by_name(&self.store.managed),
            managed_buys: by_name(&self.store.managed_buys),
            offers: self.offers.iter().cloned().collect(),
            sales: self.store.sales.iter().rev().take(50).cloned().collect(),
            trades_today,
            sales_summary,
            log: self.log.iter().cloned().collect(),
            config: self.store.config.clone(),
        }
    }
}

pub enum Notice {
    /// Any trade whisper, sent or received, for the messages screen.
    Whisper(ParsedWfmWhisper),
    /// Listings on the site changed; lists on screen are stale.
    ListingsChanged,
    Offer(Offer),
    /// Something was sold for platinum.
    Sale(Sale),
    /// Any finished trade: sale, purchase or item for item.
    TradeCompleted { sale: Sale, auto_copy: bool },
    Trouble(String),
}

type Clipboard = dyn Fn(&str) -> Result<(), String> + Send + Sync;

pub struct Engine {
    /// Where the state file lives.
    dir: PathBuf,
    inner: Mutex<Inner>,
    wake: Condvar,
    /// The number of the snapshot last written to the state file. Held while
    /// writing, and never together with `inner`.
    save_lock: Mutex<u64>,
    /// The last write failed, so the file is behind.
    unsaved: AtomicBool,
    wfm: Arc<Wfm>,
    notify: Box<dyn Fn(Notice) + Send + Sync>,
    /// The OS clipboard; tests stand in their own.
    clipboard: Box<Clipboard>,
    /// What the worker holds in memory, readable without waiting for it.
    holding_game_data: AtomicBool,
    holding_catalog: AtomicBool,
    /// Held open for as long as the app runs; a second copy cannot open it.
    _lock: Option<std::fs::File>,
}

/// What only the worker thread needs.
struct Worker {
    market: LiveMarket,
    catalog: Option<(Instant, Arc<Catalog>)>,
    game: GameData,
    status: Option<(String, Instant)>,
    watch: Watch,
}

impl Worker {
    fn holds_game_data(&self) -> bool {
        !self.game.items.is_empty() || !self.game.recipes.is_empty()
    }

    /// Whether there is anything [`Self::release_idle_memory`] would free.
    fn holds_idle_memory(&self) -> bool {
        self.market.holds_idle_memory() || self.catalog.is_some() || self.holds_game_data()
    }

    /// Drop everything only a running seller needs. The next cycle, or a trade
    /// made while stopped, loads it again.
    fn release_idle_memory(&mut self) {
        self.market.release_idle_memory();
        self.catalog = None;
        self.game = GameData::default();
        platform::trim_process_memory();
    }
}

/// What the light watcher saw last. Forgotten while stopped.
#[derive(Default)]
struct Watch {
    next: Option<Instant>,
    game_running: Option<bool>,
    /// Modification time of the inventory file a cycle was last started for.
    inventory: Option<SystemTime>,
    triggered: Option<Instant>,
    /// The UTC day; a new one brings back the trades and the daily goal.
    day: Option<NaiveDate>,
    /// Whether the quiet hours asked for invisibility.
    quiet: Option<bool>,
}

/// The game log, with what is left of an unfinished line and trade.
struct GameLogReader {
    tail: LogTail,
    carry: String,
    trade: String,
    /// Last reported, so only changes are passed on.
    activity: GameActivity,
    /// Tracks Warframe `ChatRedux::AddTab` DM tabs vs outgoing IRC lines.
    tabs: WhisperTabTracker,
}

/// Capacity a log buffer is cut back to once a burst has passed.
const IDLE_LOG_BUFFER_BYTES: usize = 4096;

/// Give back memory a burst left behind. A buffer that is still mostly in use is
/// left alone, so a long unfinished trade is not reallocated on every read.
fn release_excess(buffer: &mut String) {
    if buffer.capacity() > 2 * buffer.len().max(IDLE_LOG_BUFFER_BYTES) {
        buffer.shrink_to(IDLE_LOG_BUFFER_BYTES);
    }
}

/// How long to wait before looking at EE.log again. `game_running` is only
/// refreshed by a selling cycle, so a log that was just written to also counts
/// as a running game: whispers stay prompt while the seller is stopped.
fn log_poll_interval(game_running: bool, since_text: Option<Duration>) -> Duration {
    let active = game_running || since_text.is_some_and(|t| t < Duration::from_secs(60));
    Duration::from_secs(if active { 1 } else { 5 })
}

impl GameLogReader {
    fn new(tail: LogTail) -> Self {
        Self {
            tail,
            carry: String::new(),
            trade: String::new(),
            activity: GameActivity::InHub,
            tabs: WhisperTabTracker::default(),
        }
    }
}

impl Engine {
    pub fn new(wfm: Arc<Wfm>, dir: PathBuf, notify: Box<dyn Fn(Notice) + Send + Sync>) -> Arc<Self> {
        let store = load_store(&dir);
        let lock = open_lock(&dir);
        let engine = Self { dir, inner: Mutex::new(Inner { store, version: 1, ..Default::default() }), wake: Condvar::new(), save_lock: Mutex::new(0), unsaved: AtomicBool::new(false), wfm, notify, clipboard: Box::new(platform::copy_to_clipboard), holding_game_data: AtomicBool::new(false), holding_catalog: AtomicBool::new(false), _lock: lock };
        if engine._lock.is_none() {
            engine.lock().error = Some("RoseWF is already running. Close this window and use the other one.".into());
        }
        Arc::new(engine)
    }

    pub fn spawn(self: &Arc<Self>) {
        let engine = self.clone();
        std::thread::spawn(move || engine.work());
        let engine = self.clone();
        std::thread::spawn(move || engine.watch_game_log());
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn log(&self, level: &'static str, text: impl Into<String>) {
        let text = text.into();
        match level {
            "error" => tracing::error!("{text}"),
            _ => tracing::info!("{text}"),
        }
        let mut inner = self.lock();
        inner.next_log_id += 1;
        let id = inner.next_log_id;
        inner.log.push_front(LogLine { id, at: Utc::now(), level, text });
        inner.log.truncate(LOG_LINES);
        inner.bump();
    }

    /// First half of saving, under the `inner` lock: number and serialize the
    /// state. Pass the result to [`Self::flush_save`] after dropping the lock.
    #[must_use]
    fn prepare_save(&self, inner: &mut Inner) -> Option<(u64, Vec<u8>)> {
        self._lock.as_ref()?;
        inner.save_seq += 1;
        match serde_json::to_vec(&inner.store) {
            Ok(json) => Some((inner.save_seq, json)),
            Err(e) => {
                tracing::error!("could not save the state: {e}");
                None
            }
        }
    }

    /// Second half, without the `inner` lock. A snapshot older than the one
    /// already written is dropped, so threads may arrive here in any order.
    fn flush_save(&self, prepared: Option<(u64, Vec<u8>)>) {
        let Some((seq, json)) = prepared else { return };
        let mut last = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        if seq <= *last {
            return;
        }
        match paths::atomic_write(&self.dir.join(STATE_FILE), &json) {
            Ok(()) => {
                *last = seq;
                self.unsaved.store(false, Ordering::Relaxed);
            }
            Err(e) => {
                self.unsaved.store(true, Ordering::Relaxed);
                tracing::error!("could not save the state: {e}");
            }
        }
    }

    /// Save what `inner` holds, releasing it before touching the disk.
    fn save(&self, mut inner: MutexGuard<'_, Inner>) {
        let prepared = self.prepare_save(&mut inner);
        drop(inner);
        self.flush_save(prepared);
    }

    // ── Controls ─────────────────────────────────────────────────────────────

    pub fn username(&self) -> Option<String> {
        self.wfm.identity().map(|(name, _)| name)
    }

    pub fn snapshot(&self) -> Snapshot {
        let username = self.username();
        let mut inner = self.lock();
        inner.observe(username);
        inner.snapshot()
    }

    /// `None` when the caller, who holds version `since`, is up to date. Nothing
    /// of the state is copied then.
    pub fn snapshot_if_changed(&self, since: u64, since_plan: Option<u64>) -> Option<Snapshot> {
        let username = self.username();
        let mut inner = self.lock();
        inner.observe(username);
        (inner.version != since).then(|| inner.snapshot_for(since_plan))
    }

    /// Like [`Self::snapshot`], without a plan the caller already holds.
    pub fn snapshot_since_plan(&self, since_plan: Option<u64>) -> Snapshot {
        let username = self.username();
        let mut inner = self.lock();
        inner.observe(username);
        inner.snapshot_for(since_plan)
    }

    pub fn mode(&self) -> Mode {
        self.lock().mode
    }

    /// Whether closing the window should only hide it. A second copy of the app
    /// cannot sell, so it closes rather than linger unseen.
    pub fn should_minimize_to_tray(&self) -> bool {
        self._lock.is_some() && self.lock().store.config.minimize_to_tray
    }

    /// Whether a new offer should flash the taskbar button.
    pub fn should_flash_taskbar(&self) -> bool {
        self.lock().store.config.flash_taskbar
    }

    pub fn set_mode(&self, mode: Mode) -> Result<(), String> {
        if mode != Mode::Stopped && self._lock.is_none() {
            return Err("RoseWF is already running; a second copy cannot sell.".into());
        }
        if mode == Mode::Live && self.wfm.identity().is_none() {
            return Err("Log in to warframe.market first to use live mode (Listings & Messages tab).".into());
        }
        let (previous, prepared) = {
            let mut inner = self.lock();
            let previous = std::mem::replace(&mut inner.mode, mode);
            inner.error = None;
            inner.run_now = mode != Mode::Stopped;
            inner.store.was_live = mode == Mode::Live;
            inner.bump();
            (previous, self.prepare_save(&mut inner))
        };
        self.flush_save(prepared);
        if previous != mode {
            self.log("info", match mode {
                Mode::Stopped => "Stopped. Open listings stay as they are.",
                Mode::Trial => "Trial mode started: making decisions without posting any listings.",
                Mode::Live => "Live mode started: listings will be posted and updated.",
            });
        }
        self.wake.notify_all();
        Ok(())
    }

    /// Continue live selling after a restart, if the user asked for that.
    pub fn resume(&self) -> bool {
        let wanted = {
            let inner = self.lock();
            inner.store.was_live && inner.store.config.resume_on_start && inner.mode == Mode::Stopped
        };
        wanted && self.set_mode(Mode::Live).is_ok()
    }

    /// The user asked for a decision: decide now, on fresh order books.
    pub fn run_now(&self) {
        {
            let mut inner = self.lock();
            inner.run_now = true;
            inner.refresh_books = true;
        }
        self.wake.notify_all();
    }

    pub fn set_config(&self, config: Config) {
        let mut inner = self.lock();
        inner.store.config = config.sanitized();
        inner.bump();
        inner.run_now = inner.mode != Mode::Stopped;
        self.save(inner);
        self.wake.notify_all();
    }

    pub fn clear_listings(&self) -> Result<(), String> {
        if self.wfm.identity().is_none() {
            return Err("Log in to warframe.market first.".into());
        }
        // Otherwise a live cycle would put them straight back.
        self.set_mode(Mode::Stopped)?;
        self.lock().events.push_back(Event::Clear);
        self.wake.notify_all();
        Ok(())
    }

    /// Every stored trade, newest first. A snapshot carries only the latest 50.
    pub fn all_sales(&self) -> Vec<Sale> {
        self.lock().store.sales.iter().rev().cloned().collect()
    }

    pub fn dismiss_offer(&self, id: u64) {
        let mut inner = self.lock();
        let before = inner.offers.len();
        inner.offers.retain(|o| o.id != id);
        if inner.offers.len() != before {
            inner.bump();
        }
    }

    /// Update the queue stage of one offer (New, Invited, Busy, Countered, Done).
    pub fn set_offer_stage(&self, id: u64, stage: OfferStage) {
        let mut inner = self.lock();
        if let Some(offer) = inner.offers.iter_mut().find(|o| o.id == id) {
            if offer.stage != stage {
                offer.stage = stage;
                inner.bump();
            }
        }
    }

    /// Copy `/invite <player>` for the oldest untouched acceptable offer and mark
    /// every pending offer from that buyer as `Invited`. Never injects game input.
    pub fn copy_next_invite(&self) -> Result<Option<Offer>, String> {
        let next = {
            let inner = self.lock();
            inner
                .offers
                .iter()
                .filter(|o| o.stage == OfferStage::New && o.accept)
                .min_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)))
                .cloned()
        };
        let Some(mut offer) = next else {
            return Ok(None);
        };
        let buyer = planner::single_line(&offer.from);
        if buyer.is_empty() || buyer == "Unknown" {
            return Err("Invalid buyer name.".into());
        }
        let invite = format!("/invite {buyer}");
        (self.clipboard)(&invite)?;
        let buyer_key = buyer.to_lowercase();
        {
            let mut inner = self.lock();
            for o in &mut inner.offers {
                if o.stage != OfferStage::Done && o.from.trim().eq_ignore_ascii_case(&buyer_key) {
                    o.stage = OfferStage::Invited;
                }
            }
            inner.bump();
        }
        offer.stage = OfferStage::Invited;
        self.log("info", format!("Next invite copied to clipboard: {invite}"));
        Ok(Some(offer))
    }

    /// Add `player` to the silent lowball blocklist and remove their open offers.
    pub fn block_buyer(&self, player: &str) {
        let clean = planner::single_line(player);
        if clean.is_empty() {
            return;
        }
        let key = clean.to_lowercase();
        let mut inner = self.lock();
        let exists = inner.store.config.blocked_buyers.iter().any(|b| b.eq_ignore_ascii_case(&key));
        if !exists {
            inner.store.config.block_buyer(clean.clone());
            inner.store.config = inner.store.config.clone().sanitized();
        }
        let before = inner.offers.len();
        inner.offers.retain(|o| !o.from.trim().eq_ignore_ascii_case(&key));
        let changed = !exists || inner.offers.len() != before;
        if changed {
            inner.bump();
        }
        let prepared = if !exists { self.prepare_save(&mut inner) } else { None };
        drop(inner);
        self.flush_save(prepared);
        if !exists {
            self.log("info", format!("Buyer added to the blocklist: {clean}"));
        }
    }

    /// Remove `player` from the lowball blocklist (case-insensitive).
    pub fn unblock_buyer(&self, player: &str) {
        let key = planner::single_line(player).to_lowercase();
        if key.is_empty() {
            return;
        }
        let mut inner = self.lock();
        let before = inner.store.config.blocked_buyers.len();
        inner.store.config.blocked_buyers.retain(|b| !b.eq_ignore_ascii_case(&key));
        let removed = inner.store.config.blocked_buyers.len() != before;
        if removed {
            // A clean slate, or the next low offer would block the player again.
            inner.store.lowball_strikes.remove(&key);
            inner.bump();
        }
        let prepared = if removed { self.prepare_save(&mut inner) } else { None };
        drop(inner);
        self.flush_save(prepared);
    }

    /// Whether the game data and the item catalog are in memory right now.
    pub fn memory_flags(&self) -> (bool, bool) {
        (self.holding_game_data.load(Ordering::Relaxed), self.holding_catalog.load(Ordering::Relaxed))
    }

    /// Give back spare memory. What the worker owns is freed by the worker, as
    /// soon as it is done with what it is doing.
    pub fn trim_memory(&self) {
        {
            let mut inner = self.lock();
            inner.offers.shrink_to_fit();
            inner.log.shrink_to_fit();
            inner.events.shrink_to_fit();
            // One is enough, however often the window is closed during a long cycle.
            if !inner.events.iter().any(|e| matches!(e, Event::TrimMemory)) {
                inner.events.push_back(Event::TrimMemory);
            }
        }
        self.wake.notify_all();
    }

    /// Called when the window closes, so nobody whispers to an empty chair.
    pub fn shutdown(&self) {
        let (live, auto) = {
            let inner = self.lock();
            (inner.mode == Mode::Live, inner.store.config.auto_status)
        };
        if live && auto {
            let _ = self.wfm.set_status("invisible");
        }
        // Do not let the process exit in the middle of a write.
        drop(self.save_lock.lock());
    }

    // ── Worker ───────────────────────────────────────────────────────────────

    fn work(self: Arc<Self>) {
        self.work_with(Worker {
            market: LiveMarket::new(self.wfm.clone()),
            catalog: None,
            game: GameData::default(),
            status: None,
            watch: Watch::default(),
        });
    }

    fn work_with(&self, mut worker: Worker) {
        let mut was_live = false;
        loop {
            self.report_memory(&worker);
            let (event, mode, due, watch, mission) = {
                let mut inner = self.lock();
                loop {
                    let now = Instant::now();
                    let active = inner.mode != Mode::Stopped;
                    let timed = active && inner.next_cycle.is_none_or(|t| now >= t);
                    let due = active && (inner.run_now || timed);
                    let watch = active && worker.watch.next.is_none_or(|t| now >= t);
                    let mission = active && inner.status_due.is_some_and(|t| now >= t);
                    let idle = !active && worker.holds_idle_memory();
                    if !inner.events.is_empty() || due || watch || mission || idle || (was_live && inner.mode != Mode::Live) {
                        break (inner.events.pop_front(), inner.mode, due, watch, mission);
                    }
                    let wait = [worker.watch.next, inner.status_due]
                        .into_iter()
                        .flatten()
                        .filter(|_| active)
                        .map(|t| t.saturating_duration_since(now))
                        .fold(Duration::from_secs(5), Duration::min);
                    inner = self.wake.wait_timeout(inner, wait).unwrap_or_else(|e| e.into_inner()).0;
                }
            };
            if was_live && mode != Mode::Live {
                worker.status = None;
                if self.lock().store.config.auto_status {
                    let _ = self.wfm.set_status("invisible");
                }
            }
            was_live = mode == Mode::Live;
            if mode == Mode::Stopped {
                worker.watch = Watch::default();
                // Not between queued events: each trade would load it all again.
                if event.is_none() && worker.holds_idle_memory() {
                    worker.release_idle_memory();
                }
            }
            if let Some(event) = event {
                match event {
                    Event::Trade(trade) => self.on_trade(&mut worker, trade, mode),
                    Event::Whisper(w) => self.on_whisper(w),
                    Event::Activity(activity) => self.on_activity(activity),
                    Event::Clear => self.on_clear(),
                    Event::TrimMemory => self.on_trim_memory(&mut worker, mode),
                }
                continue;
            }
            if watch {
                worker.watch.next = Some(Instant::now() + WATCH_EVERY);
                let running = platform::find_warframe_pid().is_some();
                let inventory = inventory_modified(&paths::frameforge_dir());
                self.watch_game(&mut worker, mode, running, inventory);
                self.watch_day(&mut worker, mode, Utc::now().date_naive());
                self.watch_quiet(&mut worker, mode, Local::now().hour() as u8);
            }
            if mission {
                self.apply_mission_status(&mut worker, mode);
            }
            if due {
                self.run_cycle(&mut worker, mode);
            }
        }
    }

    fn report_memory(&self, worker: &Worker) {
        self.holding_game_data.store(worker.holds_game_data(), Ordering::Relaxed);
        self.holding_catalog.store(worker.catalog.is_some(), Ordering::Relaxed);
    }

    /// A running seller keeps its plan, game data and catalog, and only gives up
    /// the order books, which the next cycle fetches again.
    fn on_trim_memory(&self, worker: &mut Worker, mode: Mode) {
        if mode == Mode::Stopped {
            worker.release_idle_memory();
        } else {
            worker.market.forget_books();
            platform::trim_process_memory();
        }
        self.report_memory(worker);
    }

    fn run_cycle(&self, worker: &mut Worker, mode: Mode) {
        self.begin_cycle(&mut worker.market);
        let result = self.cycle(worker, mode);
        self.finish_cycle(result, mode);
    }

    fn begin_cycle(&self, market: &mut LiveMarket) {
        let refresh_books = {
            let mut inner = self.lock();
            inner.busy = true;
            inner.bump();
            inner.run_now = false;
            std::mem::take(&mut inner.refresh_books)
        };
        if refresh_books {
            market.forget_books();
        }
    }

    fn finish_cycle(&self, result: Result<(), String>, mode: Mode) {
        let mut inner = self.lock();
        inner.busy = false;
        inner.last_cycle = Some(Utc::now());
        // Also covers the error and mode changes below, made under the same lock.
        inner.bump();
        let minutes = inner.store.config.cycle_minutes;
        // After a failure try again sooner, but not in a tight loop.
        let wait = if result.is_ok() { minutes * 60 } else { 120 };
        inner.next_cycle = Some(Instant::now() + Duration::from_secs(wait));
        let Err(e) = result else {
            inner.error = None;
            return;
        };
        let expired = e.contains("HTTP 401") || e.contains("Not logged in");
        let text = if expired { "Your warframe.market session has expired. Log in again.".to_string() } else { e };
        let repeated = inner.error.as_deref() == Some(text.as_str());
        inner.error = Some(text.clone());
        if expired && inner.mode == Mode::Live {
            inner.mode = Mode::Stopped;
        }
        drop(inner);
        if !repeated {
            self.log("error", text.clone());
            if mode == Mode::Live {
                (self.notify)(Notice::Trouble(text));
            }
        }
    }

    fn catalog(&self, worker: &mut Worker) -> Result<Arc<Catalog>, String> {
        if let Some((at, catalog)) = &worker.catalog {
            if at.elapsed() < Duration::from_secs(24 * 3600) {
                return Ok(catalog.clone());
            }
        }
        let catalog = Arc::new(worker.market.load_catalog()?);
        worker.catalog = Some((Instant::now(), catalog.clone()));
        Ok(catalog)
    }

    fn load_account(&self, worker: &mut Worker) -> Result<(Arc<Catalog>, Inventory), String> {
        let dir = paths::frameforge_dir();
        if !worker.game.is_current(&dir) {
            worker.game = GameData::load(&dir)?;
        }
        let catalog = self.catalog(worker)?;
        // Now, not after the cycle: fetching the order books can take minutes.
        self.report_memory(worker);
        Ok((catalog, source::load_inventory(&dir)?))
    }

    fn cycle(&self, worker: &mut Worker, mode: Mode) -> Result<(), String> {
        let game_running = platform::find_warframe_pid().is_some();
        self.lock().set_game_running(game_running);
        // Read before the file is, so a write in between starts another cycle.
        worker.watch.inventory = inventory_modified(&paths::frameforge_dir());
        let (catalog, inventory) = self.load_account(worker)?;
        worker.market.refresh_mirror()?;
        worker.market.me = self.wfm.identity().map(|(name, _)| name);
        let now = Utc::now();

        // Listings first: if these cannot be read there is nothing safe to do live.
        let orders = match mode {
            Mode::Live => Some(self.live_orders(&catalog)?),
            _ => None,
        };
        let orders_at = Instant::now();

        let config = self.lock().store.config.clone();
        let amounts = stock_by_key(&inventory, &worker.game, &catalog, &config);
        let (listed, sold, trades_today) = {
            let mut inner = self.lock();
            let before = inner.store.pending.len();
            inner.store.pending.retain(|key, p| still_pending(p, amounts.get(key).copied(), now));
            let pruned = inner.store.pending.len() != before;
            let sold: HashMap<String, i64> = inner.store.pending.iter().map(|(k, p)| (k.clone(), p.sold)).collect();
            let listed: HashMap<String, Listed> = inner
                .store
                .managed
                .values()
                .map(|m| (m.key.clone(), listed_state(m, now)))
                .collect();
            let trades_today = trades_on(&inner.store.sales, now);
            let prepared = if pruned { self.prepare_save(&mut inner) } else { None };
            drop(inner);
            self.flush_save(prepared);
            (listed, sold, trades_today)
        };
        let mut plan = planner::plan(
            &Inputs {
                inventory: &inventory,
                game: &worker.game,
                catalog: &catalog,
                config: &config,
                listed: &listed,
                sold: &sold,
                trades_today,
            },
            &mut worker.market,
            now,
        );
        let mut buy_unknown = HashSet::new();
        // While the reserve is active this is switched off, which also takes
        // down the orders the buyer opened, and only those.
        let auto_buy = planner::effective_auto_buy(&config, trades_today);
        if auto_buy.enabled {
            let sets = set_parts_by_key(&planner::prime_sets(&inventory, &worker.game, &catalog), &catalog);
            let free = free_by_slug(&amounts, &sold, &sets);
            plan.buy = buyer::plan_buys(
                &catalog,
                &mut worker.market,
                &free,
                &config.locked,
                &auto_buy,
                &mut buy_unknown,
            );
            if !buy_unknown.is_empty() {
                plan.notes.push(format!("Could not price {} buy candidate(s); their buy orders were left untouched.", buy_unknown.len()));
            }
        }
        let plan = Arc::new(plan);
        let total: u64 = plan.sell.iter().map(|l| u64::from(l.price) * u64::from(l.quantity)).sum();
        for note in &plan.notes {
            self.log("warn", note.clone());
        }
        self.lock().set_plan(plan.clone());

        let Some((mut orders, mut buy_orders)) = orders else {
            self.log("info", format!("Trial: would post {} listing(s), {total}p in total.", plan.sell.len()));
            if !plan.buy.is_empty() {
                let bids: u32 = plan.buy.iter().map(|l| l.bid * l.quantity).sum();
                self.log("info", format!("Trial: would post {} buy order(s), {bids}p in total.", plan.buy.len()));
            }
            return Ok(());
        };
        if orders_at.elapsed() >= ORDERS_FRESH {
            (orders, buy_orders) = self.live_orders(&catalog)?;
        }
        self.apply(&plan, &orders, now)?;
        self.apply_buys(&plan, &buy_unknown, &buy_orders, &auto_buy, now)?;
        if config.auto_status {
            self.update_status(worker, game_running, &config)?;
        }
        Ok(())
    }

    /// Our sell and buy orders as the site has them now.
    fn live_orders(&self, catalog: &Catalog) -> Result<(Vec<LiveOrder>, Vec<LiveOrder>), String> {
        let raw = self.authed(|w| w.my_orders())?;
        Ok((reconcile::parse_my_orders(&raw, catalog), reconcile::parse_my_buy_orders(&raw, catalog)))
    }

    /// Carry out the difference between plan and site. Live mode only.
    fn apply(&self, plan: &Plan, orders: &[LiveOrder], now: DateTime<Utc>) -> Result<(), String> {
        let age = (now - plan.inventory_at).num_hours();
        let may_grow = age < INVENTORY_MAX_AGE_HOURS;
        if !may_grow {
            self.log("warn", format!("Inventory is {age} hours old. No new listings until you open FrameForge and let it scan."));
        }
        let (outcome, prepared) = {
            let mut inner = self.lock();
            let store = &mut inner.store;
            let cooling = store.cooldown.len();
            store.cooldown.retain(|_, t| (now - *t).num_hours() < 24);
            let outcome = reconcile::reconcile(
                &plan.sell,
                &plan.unknown,
                orders,
                &store.managed,
                &store.cooldown,
                now,
                Limits { max_creates: MAX_CREATES, may_grow },
            );
            let expired = store.cooldown.len() != cooling;
            for id in &outcome.vanished {
                if let Some(m) = store.managed.remove(id) {
                    store.cooldown.insert(m.key, now);
                }
            }
            for id in &outcome.released {
                store.managed.remove(id);
            }
            let dropped = !outcome.vanished.is_empty() || !outcome.released.is_empty();
            if dropped {
                inner.bump();
            }
            // Most cycles change nothing here; a failed write is retried.
            let changed = expired || dropped || self.unsaved.load(Ordering::Relaxed);
            let prepared = if changed { self.prepare_save(&mut inner) } else { None };
            (outcome, prepared)
        };
        self.flush_save(prepared);
        if !outcome.released.is_empty() {
            self.log("info", format!("You edited {} listing(s) by hand; leaving them alone from now on.", outcome.released.len()));
        }
        let lines: HashMap<&str, &SellLine> = plan.sell.iter().map(|l| (l.key.as_str(), l)).collect();
        let (mut created, mut updated, mut deleted) = (0, 0, 0);
        for action in outcome.actions {
            // The stop button takes effect between two writes, not after all of them.
            if self.lock().mode != Mode::Live {
                break;
            }
            match action {
                Action::Create { key } => {
                    let Some(line) = lines.get(key.as_str()) else { continue };
                    let order = new_order(line);
                    match self.authed(|w| w.create_order(&order)) {
                        Ok(answer) => {
                            let Some(id) = answer["id"].as_str() else {
                                return Err(format!("{}: listing posted, but no ID came back", line.name));
                            };
                            self.remember(id, line, now);
                            created += 1;
                        }
                        Err(e) if e.contains("HTTP 401") => return Err(e),
                        Err(e) if e.to_lowercase().contains("limit") => {
                            self.log("warn", format!("warframe.market listing limit reached, no new listings this cycle ({e})"));
                            break;
                        }
                        Err(e) => self.log("error", format!("Could not list {}: {e}", line.name)),
                    }
                }
                Action::Update { order_id, key, price, quantity } => {
                    match self.authed(|w| w.update_order(&order_id, price, quantity, true)) {
                        Ok(_) => {
                            let mut inner = self.lock();
                            if let Some(m) = inner.store.managed.get_mut(&order_id) {
                                if price < m.price {
                                    m.repriced_at = Some(now);
                                }
                                (m.price, m.quantity) = (price, quantity);
                            }
                            inner.bump();
                            self.save(inner);
                            updated += 1;
                        }
                        Err(e) if e.contains("HTTP 401") => return Err(e),
                        Err(e) => self.log("error", format!("Could not update {key}: {e}")),
                    }
                }
                Action::Delete { order_id, key } => match self.authed(|w| w.delete_order(&order_id)) {
                    Ok(()) => {
                        self.forget(&order_id);
                        deleted += 1;
                    }
                    Err(e) if e.contains("HTTP 401") => return Err(e),
                    Err(e) => self.log("error", format!("Could not remove {key}: {e}")),
                },
            }
        }
        if created + updated + deleted > 0 {
            self.log("info", format!("Listings: {created} posted, {updated} updated, {deleted} removed."));
            (self.notify)(Notice::ListingsChanged);
        }
        Ok(())
    }

    /// The same for the automatic buyer's orders. Live mode only. Switched off,
    /// it still takes down what it opened, and does nothing once that is gone.
    fn apply_buys(
        &self,
        plan: &Plan,
        unknown: &HashSet<String>,
        buy_orders: &[LiveOrder],
        config: &BuyConfig,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        // Whether enough copies are held is only known from a recent inventory.
        let may_grow = config.enabled && (now - plan.inventory_at).num_hours() < INVENTORY_MAX_AGE_HOURS;
        let (outcome, prepared) = {
            let mut inner = self.lock();
            let store = &mut inner.store;
            if !config.enabled && store.managed_buys.is_empty() {
                return Ok(());
            }
            let cooling = store.buy_cooldown.len();
            store.buy_cooldown.retain(|_, t| (now - *t).num_hours() < 24);
            let outcome = reconcile::reconcile_buys(
                &plan.buy,
                unknown,
                buy_orders,
                &store.managed_buys,
                &store.buy_cooldown,
                now,
                if may_grow { MAX_BUY_CREATES } else { 0 },
            );
            let expired = store.buy_cooldown.len() != cooling;
            for id in &outcome.vanished {
                if let Some(m) = store.managed_buys.remove(id) {
                    store.buy_cooldown.insert(m.key, now);
                }
            }
            for id in &outcome.released {
                store.managed_buys.remove(id);
            }
            let dropped = !outcome.vanished.is_empty() || !outcome.released.is_empty();
            if dropped {
                inner.bump();
            }
            let prepared = if expired || dropped { self.prepare_save(&mut inner) } else { None };
            (outcome, prepared)
        };
        self.flush_save(prepared);
        if !outcome.released.is_empty() {
            self.log("info", format!("You edited {} buy order(s) by hand; leaving them alone from now on.", outcome.released.len()));
        }
        let lines: HashMap<&str, &BuyLine> = plan.buy.iter().map(|l| (l.key.as_str(), l)).collect();
        let (mut created, mut updated, mut deleted) = (0, 0, 0);
        for action in outcome.actions {
            // Stopping, or switching the buyer off, takes effect between two writes.
            let (mode, enabled) = {
                let inner = self.lock();
                (inner.mode, inner.store.config.auto_buy.enabled)
            };
            if mode != Mode::Live {
                break;
            }
            match action {
                Action::Create { key } => {
                    let Some(line) = lines.get(key.as_str()) else { continue };
                    // The plan fits the budget, but what is really open may not:
                    // an order that could not be priced or removed still counts.
                    if !enabled || !self.can_commit(None, line.bid * line.quantity, config) {
                        continue;
                    }
                    match self.authed(|w| w.create_order(&new_buy_order(line))) {
                        Ok(answer) => {
                            let Some(id) = answer["id"].as_str() else {
                                return Err(format!("{}: buy order posted, but no ID came back", line.name));
                            };
                            self.remember_buy(id, line, now);
                            created += 1;
                        }
                        Err(e) if e.contains("HTTP 401") => return Err(e),
                        Err(e) if e.to_lowercase().contains("limit") => {
                            self.log("warn", format!("warframe.market order limit reached, no new buy orders this cycle ({e})"));
                            break;
                        }
                        Err(e) => self.log("error", format!("Could not post a buy order for {}: {e}", line.name)),
                    }
                }
                Action::Update { order_id, key, price, quantity } => {
                    let current = self.lock().store.managed_buys.get(&order_id).map_or(0, |m| m.price * m.quantity);
                    let total = price * quantity;
                    // Lowering a bid is always fine.
                    if total > current && (!enabled || !self.can_commit(Some(&order_id), total, config)) {
                        continue;
                    }
                    match self.authed(|w| w.update_order(&order_id, price, quantity, true)) {
                        Ok(_) => {
                            let mut inner = self.lock();
                            if let Some(m) = inner.store.managed_buys.get_mut(&order_id) {
                                if price < m.price {
                                    m.repriced_at = Some(now);
                                }
                                (m.price, m.quantity) = (price, quantity);
                            }
                            inner.bump();
                            self.save(inner);
                            updated += 1;
                        }
                        Err(e) if e.contains("HTTP 401") => return Err(e),
                        Err(e) => self.log("error", format!("Could not update buy order {key}: {e}")),
                    }
                }
                Action::Delete { order_id, key } => match self.authed(|w| w.delete_order(&order_id)) {
                    Ok(()) => {
                        self.forget(&order_id);
                        deleted += 1;
                    }
                    Err(e) if e.contains("HTTP 401") => return Err(e),
                    Err(e) => self.log("error", format!("Could not remove buy order {key}: {e}")),
                },
            }
        }
        if created + updated + deleted > 0 {
            self.log("info", format!("Buy orders: {created} posted, {updated} updated, {deleted} removed."));
            (self.notify)(Notice::ListingsChanged);
        }
        Ok(())
    }

    /// Whether `platinum` more fits next to the buy orders that are really open.
    /// `replacing` is the order the amount takes the place of.
    fn can_commit(&self, replacing: Option<&str>, platinum: u32, config: &BuyConfig) -> bool {
        let inner = self.lock();
        let others = || inner.store.managed_buys.iter().filter(|(id, _)| Some(id.as_str()) != replacing);
        let open: u32 = others().map(|(_, m)| m.price * m.quantity).sum();
        others().count() < config.max_orders as usize && open + platinum <= config.max_budget
    }

    fn remember_buy(&self, id: &str, line: &BuyLine, now: DateTime<Utc>) {
        let mut inner = self.lock();
        inner.store.managed_buys.insert(
            id.to_string(),
            Managed {
                key: line.key.clone(),
                name: line.name.clone(),
                slug: line.slug.clone(),
                price: line.bid,
                quantity: line.quantity,
                visible: true,
                listed_at: now,
                repriced_at: None,
            },
        );
        inner.bump();
        self.save(inner);
    }

    fn remember(&self, id: &str, line: &SellLine, now: DateTime<Utc>) {
        let mut inner = self.lock();
        inner.store.managed.insert(
            id.to_string(),
            Managed {
                key: line.key.clone(),
                name: line.name.clone(),
                slug: line.slug.clone(),
                price: line.price,
                quantity: line.quantity,
                visible: true,
                listed_at: now,
                repriced_at: None,
            },
        );
        inner.bump();
        self.save(inner);
    }

    /// Drop an order of ours, whichever side it is on: ids are unique.
    fn forget(&self, id: &str) {
        let mut inner = self.lock();
        inner.store.managed.remove(id);
        inner.store.managed_buys.remove(id);
        inner.bump();
        self.save(inner);
    }

    /// Run a logged-in call, renewing the token once if it has expired.
    fn authed<T>(&self, call: impl Fn(&Wfm) -> Result<T, String>) -> Result<T, String> {
        match call(&self.wfm) {
            Err(e) if e.contains("HTTP 401") => {
                self.wfm.refresh().map_err(|_| e)?;
                call(&self.wfm)
            }
            other => other,
        }
    }

    /// Be reachable exactly when a trade is possible.
    fn update_status(&self, worker: &mut Worker, game_running: bool, config: &Config) -> Result<(), String> {
        let (today, in_mission) = self.trade_situation();
        let want = wanted_status(game_running, today, in_mission, config);
        let current = self.authed(|w| w.fetch_status())?;
        let fresh = worker.status.as_ref().is_some_and(|(s, at)| s == want && at.elapsed() < STATUS_RENEW);
        if fresh && current == want {
            return Ok(());
        }
        self.send_status(worker, want, game_running, today, config)
    }

    /// Today's trades and whether the player is on a mission.
    fn trade_situation(&self) -> (Today, bool) {
        let inner = self.lock();
        (Today::of(&inner.store.sales, Utc::now()), inner.in_mission)
    }

    /// Set the status, and say so when it is not what was set last.
    fn send_status(
        &self,
        worker: &mut Worker,
        want: &str,
        game_running: bool,
        today: Today,
        config: &Config,
    ) -> Result<(), String> {
        self.wfm.set_status(want)?;
        if worker.status.as_ref().map(|s| s.0.as_str()) != Some(want) {
            let quiet = planner::is_quiet_hour(Local::now().hour() as u8, &config.quiet_hours) && config.quiet_hours.go_invisible;
            self.log("info", match want {
                _ if out_of_trades(today, config) => format!("All {} trades used today; you are now invisible.", today.trades),
                _ if quiet => "Quiet hours active; you are now invisible.".to_string(),
                _ if hides_at_goal(today, config) => format!("Daily goal of {}p reached; you are now invisible.", config.daily_plat_goal),
                _ if !game_running => "Warframe is closed; you are now invisible.".to_string(),
                "ingame" => "Status: in game. Buyers can message you.".to_string(),
                "online" => "In a mission; status: online.".to_string(),
                _ => "In a mission; you are now invisible.".to_string(),
            });
        }
        worker.status = Some((want.to_string(), Instant::now()));
        Ok(())
    }

    /// Follow a change between cycles: no request when the status already fits.
    /// Returns whether it does now.
    fn sync_status(&self, worker: &mut Worker, config: &Config) -> bool {
        let game_running = self.lock().game_running;
        let (today, in_mission) = self.trade_situation();
        let want = wanted_status(game_running, today, in_mission, config);
        if worker.status.as_ref().is_some_and(|(s, _)| s == want) {
            return true;
        }
        let sent = self.send_status(worker, want, game_running, today, config);
        if let Err(e) = &sent {
            self.log("error", format!("Could not update status: {e}"));
        }
        sent.is_ok()
    }

    /// The debounced change of status for a mission that began or ended.
    fn apply_mission_status(&self, worker: &mut Worker, mode: Mode) {
        let (config, game_running) = {
            let mut inner = self.lock();
            inner.status_due = None;
            (inner.store.config.clone(), inner.game_running)
        };
        let (today, _) = self.trade_situation();
        if mode == Mode::Live
            && config.auto_status
            && config.mission_status_mode != MissionStatusMode::Off
            && game_running
            && !out_of_trades(today, &config)
        {
            self.sync_status(worker, &config);
        }
    }

    /// The light look between cycles: did the game start or stop, and did
    /// FrameForge write a new inventory?
    fn watch_game(&self, worker: &mut Worker, mode: Mode, running: bool, inventory: Option<SystemTime>) {
        let (config, known) = {
            let mut inner = self.lock();
            let known = inner.game_running;
            inner.set_game_running(running);
            (inner.store.config.clone(), known)
        };
        // A cycle may have noticed first without reaching the status, so what
        // the watcher saw itself counts too. Its first look leaves the status
        // to the cycle that follows.
        let changed = worker.watch.game_running.replace(running).is_some_and(|seen| seen != running || known != running);
        if changed && mode == Mode::Live && config.auto_status {
            self.sync_status(worker, &config);
        }
        let Some(modified) = inventory else { return };
        let watch = &mut worker.watch;
        let Some(seen) = watch.inventory else {
            watch.inventory = Some(modified);
            return;
        };
        if modified > seen && watch.triggered.is_none_or(|t| t.elapsed() >= INVENTORY_DEBOUNCE) {
            watch.inventory = Some(modified);
            watch.triggered = Some(Instant::now());
            // Cached order books stay: only the inventory changed.
            self.lock().run_now = true;
        }
    }

    /// Midnight UTC renews the trade allowance and the daily goal: be reachable
    /// and decide again right away instead of at the next timed cycle.
    fn watch_day(&self, worker: &mut Worker, mode: Mode, today: NaiveDate) {
        // The first look only takes note.
        if mode == Mode::Stopped || worker.watch.day.replace(today).is_none_or(|seen| seen == today) {
            return;
        }
        let config = self.lock().store.config.clone();
        if !(config.trade_reserve.enabled || config.daily_plat_goal > 0 || config.daily_trades > 0) {
            return;
        }
        if mode == Mode::Live && config.auto_status {
            self.sync_status(worker, &config);
        }
        // This is the worker's own thread: it looks at the flag before it
        // sleeps again. Cached order books stay.
        self.lock().run_now = true;
    }

    /// Quiet hours begin and end on the hour, not at the next timed cycle, which
    /// can be hours away. `hour` is of the local clock.
    fn watch_quiet(&self, worker: &mut Worker, mode: Mode, hour: u8) {
        let quiet = self.lock().store.config.quiet_hours;
        let hides = quiet.go_invisible && planner::is_quiet_hour(hour, &quiet);
        // The first look only takes note: a cycle follows it.
        let changed = worker.watch.quiet.replace(hides).is_some_and(|seen| seen != hides);
        if !changed || mode != Mode::Live {
            return;
        }
        let config = self.lock().store.config.clone();
        if config.auto_status && !self.sync_status(worker, &config) {
            // A cycle sets the status too, and is repeated soon while it fails.
            self.lock().run_now = true;
        }
    }

    fn on_activity(&self, activity: GameActivity) {
        let mut inner = self.lock();
        let in_mission = activity == GameActivity::InMission;
        if inner.in_mission != in_mission {
            inner.in_mission = in_mission;
            inner.status_due = Some(Instant::now() + MISSION_DEBOUNCE);
            inner.bump();
        }
    }

    // ── Events from the game ─────────────────────────────────────────────────

    /// Follow EE.log from its current end: trades and whispers as they happen.
    fn watch_game_log(self: Arc<Self>) {
        let mut reader = GameLogReader::new(LogTail::from_end(paths::ee_log()));
        let mut last_text: Option<Instant> = None;
        loop {
            if self.read_game_log(&mut reader) {
                last_text = Some(Instant::now());
            }
            let wait = if reader.tabs.has_pending() {
                Duration::from_millis(250)
            } else {
                let game_running = self.lock().game_running;
                log_poll_interval(game_running, last_text.map(|t| t.elapsed()))
            };
            std::thread::sleep(wait);
        }
    }

    /// Returns whether the log had anything new.
    fn read_game_log(&self, reader: &mut GameLogReader) -> bool {
        self.read_game_log_at(reader, Instant::now())
    }

    fn read_game_log_at(&self, reader: &mut GameLogReader, now: Instant) -> bool {
        let mut grew = false;
        let mut events = Vec::new();
        while let Some(chunk) = reader.tail.read() {
            grew = true;
            if chunk.restarted {
                // A new log means a fresh game, which starts outside missions.
                if std::mem::replace(&mut reader.activity, GameActivity::InHub) != GameActivity::InHub {
                    self.lock().events.push_back(Event::Activity(GameActivity::InHub));
                    self.wake.notify_all();
                }
                reader.trade.clear();
                reader.carry.clear();
                reader.tabs.clear();
                reader.trade.shrink_to(IDLE_LOG_BUFFER_BYTES);
                reader.carry.shrink_to(IDLE_LOG_BUFFER_BYTES);
            }
            reader.carry.push_str(&chunk.text);
            let Some(end) = reader.carry.rfind('\n') else { continue };
            let lines: String = reader.carry.drain(..=end).collect();
            for line in lines.lines() {
                if let Some(target) = parse_outgoing_irc_target(line) {
                    reader.tabs.note_outgoing(&target, now);
                }
                if contains_ascii_ci(line, "(warframe.market)") {
                    let parsed = parse_wfm_whisper(line);
                    if parsed.incoming {
                        reader.tabs.note_incoming_full(&parsed.from, now);
                    }
                    events.push(Event::Whisper(parsed));
                } else if let Some(player) = parse_chat_tab_added(line) {
                    reader.tabs.note_tab_added(player, now);
                } else if !line.contains("PRIVMSG ") {
                    // Chat is other people's text and says nothing about us.
                    if let Some(activity) = detect_game_activity(line).filter(|a| *a != reader.activity) {
                        reader.activity = activity;
                        events.push(Event::Activity(activity));
                    }
                }
            }
            match collect_trade_completion(&lines, &mut reader.trade) {
                (true, Some(trade)) => events.push(Event::Trade(trade)),
                (true, None) => self.log("warn", "A trade finished, but its details could not be read."),
                _ => {}
            }
            release_excess(&mut reader.carry);
            release_excess(&mut reader.trade);
        }
        // Flush any incoming DM tabs whose self-initiation window elapsed,
        // even when EE.log wrote no further lines after `ChatRedux::AddTab`.
        for from in reader.tabs.flush_ready(now) {
            events.push(Event::Whisper(ParsedWfmWhisper {
                from,
                item: None,
                price: None,
                direction: "sell",
                incoming: true,
            }));
        }
        if !events.is_empty() {
            self.lock().events.extend(events);
            self.wake.notify_all();
        }
        grew
    }

    fn on_trade(&self, worker: &mut Worker, trade: ParsedTrade, mode: Mode) {
        let recorded_items = if trade.trade_type == "purchase" && trade.offered_items.is_empty() {
            &trade.received_items
        } else {
            &trade.offered_items
        };
        let mut sale = Sale {
            at: Utc::now(),
            player: trade.with_player.clone(),
            items: recorded_items.iter().map(|(n, q)| if *q > 1 { format!("{n} ×{q}") } else { n.clone() }).collect(),
            platinum: trade.received_plat - trade.offered_plat,
            thank_you: None,
        };
        if trade.trade_type == "sale" {
            self.log("sale", format!("Sold: {} → {} ({}p)", sale.items.join(", "), sale.player, sale.platinum));
        }
        let (auto_copy, prepared, config, before, today, next_buyer);
        {
            // Purchases use up a daily trade too, so every trade is counted.
            let mut inner = self.lock();
            sale.thank_you = build_thank_you_whisper(&sale.player, &inner.store.config.thank_you_message);
            auto_copy = inner.store.config.auto_copy_thank_you;
            before = Today::of(&inner.store.sales, sale.at);
            inner.store.sales.push(sale.clone());
            let extra = inner.store.sales.len().saturating_sub(SALES_KEPT);
            inner.store.sales.drain(..extra);
            config = inner.store.config.clone();
            today = Today::of(&inner.store.sales, sale.at);
            // Whoever was just served is no longer waiting.
            let partner = trade.with_player.trim();
            inner.offers.retain(|o| partner.is_empty() || !o.from.eq_ignore_ascii_case(partner));
            // The one who has waited longest is at the back.
            next_buyer = inner.offers.iter().rev().find(|o| o.accept).cloned();
            inner.bump();
            prepared = self.prepare_save(&mut inner);
        }
        self.flush_save(prepared);
        let reserving = |t: Today| planner::effective_min_price(&config, t.trades).1;
        let at_goal = |t: Today| goal_reached(t.platinum, &config);
        // Also after the last trade of the day: open buy orders have to go.
        let buying = |t: Today| planner::effective_auto_buy(&config, t.trades).enabled;
        let crossed = (reserving(today) && !reserving(before))
            || (at_goal(today) && !at_goal(before))
            || (buying(before) && !buying(today));
        // Do not wait for the next cycle: nobody should whisper any more.
        if mode == Mode::Live && config.auto_status {
            if out_of_trades(today, &config) {
                let game_running = self.lock().game_running;
                if let Err(e) = self.send_status(worker, "invisible", game_running, today, &config) {
                    self.log("error", format!("Could not update status: {e}"));
                }
            } else if crossed {
                self.sync_status(worker, &config);
            }
        }
        // Cheap listings come down now. Set before the early return below: a
        // purchase uses up a trade too. This is the worker's own thread, which
        // looks at the flag before it sleeps again.
        if crossed && mode != Mode::Stopped {
            self.lock().run_now = true;
        }
        // Only said, never copied: the clipboard may hold the thank-you.
        if let Some(o) = next_buyer {
            self.log("info", format!("Next buyer ready: {} ({}, {}p)", o.from, o.item, o.price));
        }
        if trade.trade_type == "sale" {
            (self.notify)(Notice::Sale(sale.clone()));
        }
        if !sale.player.trim().is_empty() {
            (self.notify)(Notice::TradeCompleted { sale, auto_copy });
        }
        if trade.trade_type == "purchase" && mode == Mode::Live && config.auto_close_buy_orders {
            if let Err(e) = self.close_bought(worker, &trade) {
                self.log("error", format!("Could not close the buy order: {e}"));
            }
        }
        if trade.offered_items.is_empty() {
            return;
        }
        if let Err(e) = self.settle_trade(worker, &trade, mode) {
            self.log("error", format!("Could not update the listing after the sale: {e}"));
        }
        if mode != Mode::Stopped {
            self.lock().run_now = true;
        }
    }

    /// Take what was just handed over out of the stock and off the site.
    fn settle_trade(&self, worker: &mut Worker, trade: &ParsedTrade, mode: Mode) -> Result<(), String> {
        let (catalog, inventory) = self.load_account(worker)?;
        let config = self.lock().store.config.clone();
        let offered = traded_keys(&trade.offered_items, &catalog);
        let amounts = stock_by_key(&inventory, &worker.game, &catalog, &config);
        {
            let now = Utc::now();
            let mut inner = self.lock();
            for (key, n) in &offered {
                let baseline = amounts.get(key).copied().unwrap_or(0);
                let p = inner.store.pending.entry(key.clone()).or_insert(Pending { baseline, sold: 0, at: now });
                if p.baseline != baseline {
                    *p = Pending { baseline, sold: 0, at: now };
                }
                p.sold += n;
                p.at = now;
            }
            self.save(inner);
        }
        if mode != Mode::Live || trade.trade_type != "sale" {
            return Ok(());
        }
        let orders = reconcile::parse_my_orders(&self.authed(|w| w.my_orders())?, &catalog);
        let sets = set_parts_by_key(&planner::prime_sets(&inventory, &worker.game, &catalog), &catalog);
        self.close_sold(&offered, &orders, &sets)
    }

    fn close_sold(
        &self,
        offered: &[(String, i64)],
        orders: &[LiveOrder],
        sets: &HashMap<String, Vec<(String, i64)>>,
    ) -> Result<(), String> {
        let mut result = Ok(());
        for (id, n) in reconcile::match_sale(offered, orders, sets) {
            // One that fails must not leave the others open.
            if let Err(e) = self.authed(|w| w.close_order(&id, n)) {
                result = Err(e);
                continue;
            }
            // The user may have closed copies on the site since we last wrote.
            let listed = orders.iter().find(|o| o.id == id).map_or(u32::MAX, |o| o.quantity);
            let mut inner = self.lock();
            let left = inner.store.managed.get_mut(&id).map(|m| {
                m.quantity = m.quantity.min(listed).saturating_sub(n);
                m.quantity
            });
            // Sold out: WFM removes the listing, and that is not a user deletion.
            if left == Some(0) {
                inner.store.managed.remove(&id);
            }
            inner.bump();
            self.save(inner);
        }
        (self.notify)(Notice::ListingsChanged);
        result
    }

    /// Fill the buy orders a purchase satisfied.
    fn close_bought(&self, worker: &mut Worker, trade: &ParsedTrade) -> Result<(), String> {
        if trade.received_items.is_empty() {
            return Ok(());
        }
        let (catalog, inventory) = self.load_account(worker)?;
        let sets = set_parts_by_key(&planner::prime_sets(&inventory, &worker.game, &catalog), &catalog);
        self.close_buy_orders(&traded_keys(&trade.received_items, &catalog), &catalog, &sets)
    }

    fn close_buy_orders(
        &self,
        received: &[(String, i64)],
        catalog: &Catalog,
        sets: &HashMap<String, Vec<(String, i64)>>,
    ) -> Result<(), String> {
        let orders = reconcile::parse_my_buy_orders(&self.authed(|w| w.my_orders())?, catalog);
        let mut closed = false;
        let mut result = Ok(());
        for (id, n) in reconcile::match_purchase(received, &orders, sets) {
            if let Err(e) = self.authed(|w| w.close_order(&id, n)) {
                result = Err(e);
                continue;
            }
            closed = true;
            {
                let mut inner = self.lock();
                let left = inner.store.managed_buys.get_mut(&id).map(|m| {
                    m.quantity = m.quantity.saturating_sub(n);
                    m.quantity
                });
                // Filled: its budget is free again, and that is no user deletion.
                if left == Some(0) {
                    inner.store.managed_buys.remove(&id);
                }
                if left.is_some() {
                    inner.bump();
                    self.save(inner);
                }
            }
            let name = orders.iter().find(|o| o.id == id).map_or("?", |o| o.name.as_str());
            self.log("info", format!("Buy order updated: bought {name} ×{n}."));
        }
        if closed {
            (self.notify)(Notice::ListingsChanged);
        }
        result
    }

    fn on_whisper(&self, w: ParsedWfmWhisper) {
        (self.notify)(Notice::Whisper(w.clone()));
        // Only people who want to buy from us (or opened a new DM tab); our own messages are not offers.
        if !w.incoming || w.direction != "sell" {
            return;
        }
        let buyer_clean = planner::single_line(&w.from);
        let buyer_key = buyer_clean.to_lowercase();
        if w.item.is_none() && (buyer_clean.is_empty() || buyer_clean == "Unknown") {
            return;
        }
        let price = u32::try_from(w.price.unwrap_or(0)).unwrap_or(u32::MAX);
        let (mut offer, blocked, auto_blocked_name, prepared) = {
            let mut inner = self.lock();
            if !buyer_key.is_empty()
                && inner.store.config.blocked_buyers.iter().any(|b| b.eq_ignore_ascii_case(&buyer_key))
            {
                (None, true, None, None)
            } else if let Some(item) = w.item.as_deref() {
                let (asking, line) = our_price(item, &inner.store.managed, inner.plan.as_deref());
                let offer = judge_offer(&w.from, item, price, asking, line.map(|l| l.value), Utc::now());
                let mut offer = Offer { trend_pct: line.map(|l| l.trend_pct), trend: line.map(|l| l.trend), ..offer };
                let mut auto_blocked = None;
                let mut prepared = None;
                if !offer.accept && offer.listed_price.is_some() && !buyer_key.is_empty() && buyer_key != "unknown" {
                    if inner.store.lowball_strikes.len() >= 500 && !inner.store.lowball_strikes.contains_key(&buyer_key) {
                        if let Some(min_key) = inner
                            .store
                            .lowball_strikes
                            .iter()
                            .min_by_key(|(_, count)| **count)
                            .map(|(k, _)| k.clone())
                        {
                            inner.store.lowball_strikes.remove(&min_key);
                        }
                    }
                    let strikes = inner.store.lowball_strikes.entry(buyer_key.clone()).or_insert(0);
                    *strikes = strikes.saturating_add(1);
                    offer.lowball_strikes = *strikes;
                    let limit = u32::from(inner.store.config.auto_block_lowball_strikes);
                    if limit > 0 && offer.lowball_strikes >= limit && !buyer_clean.is_empty() {
                        inner.store.config.block_buyer(buyer_clean.clone());
                        inner.store.config = inner.store.config.clone().sanitized();
                        auto_blocked = Some(buyer_clean.clone());
                    }
                    prepared = self.prepare_save(&mut inner);
                }
                (Some(offer), false, auto_blocked, prepared)
            } else {
                // Warframe's EE.log omits incoming whisper bodies; we know the player
                // opened a new direct-message tab, so alert the user immediately.
                let offer = Offer {
                    id: 0,
                    at: Utc::now(),
                    from: buyer_clean.clone(),
                    item: String::new(),
                    price: 0,
                    listed_price: None,
                    market_value: None,
                    diff_pct: None,
                    accept: true,
                    verdict: "New in-game whisper — check Warframe chat.".to_string(),
                    reply: format!("/w {buyer_clean} Hi! Sure, inviting you now."),
                    trend_pct: None,
                    trend: None,
                    auto_copied: None,
                    stage: OfferStage::New,
                    counter_reply: None,
                    lowball_strikes: 0,
                };
                (Some(offer), false, None, None)
            }
        };
        self.flush_save(prepared);
        if blocked {
            let detail = match w.item.as_deref() {
                Some(item) => format!("{item}, {price}p"),
                None => "in-game whisper".to_string(),
            };
            self.log("info", format!("Blocked buyer muted: {} ({detail})", w.from));
            return;
        }
        let Some(mut offer) = offer.take() else { return };
        if let Some(name) = auto_blocked_name {
            self.log(
                "warn",
                format!("{name} was blocklisted automatically after {} lowball offers.", offer.lowball_strikes),
            );
        }
        if offer.item.is_empty() {
            self.log("offer", format!("New in-game whisper from {}.", offer.from));
        } else {
            self.log("offer", format!("{} → {}: offered {}p. {}", offer.from, offer.item, offer.price, offer.verdict));
        }
        offer.auto_copied = self.copy_for_offer(&offer);
        match offer.auto_copied.as_deref() {
            Some("invite") => offer.stage = OfferStage::Invited,
            Some("busy") => offer.stage = OfferStage::Busy,
            _ => {}
        }
        {
            let mut inner = self.lock();
            inner.next_offer_id += 1;
            offer.id = inner.next_offer_id;
            inner.offers.push_front(offer.clone());
            inner.offers.truncate(30);
            inner.bump();
        }
        (self.notify)(Notice::Offer(offer));
    }

    /// Put the answer to an acceptable offer on the clipboard, if asked to.
    /// Returns what was copied. Nothing is ever typed into the game.
    fn copy_for_offer(&self, offer: &Offer) -> Option<String> {
        let (wanted, in_mission) = {
            let inner = self.lock();
            (inner.store.config.auto_copy_offer, inner.in_mission)
        };
        let buyer = planner::single_line(&offer.from);
        // A low offer is never answered by itself, nor is a nameless one.
        if wanted == OfferAutoCopy::Off || !offer.accept || buyer.is_empty() || buyer == "Unknown" {
            return None;
        }
        let (text, what) = match wanted {
            _ if in_mission => (format!("/w {buyer} Hi, in a mission right now — 2 min please!"), "busy"),
            OfferAutoCopy::Invite => (format!("/invite {buyer}"), "invite"),
            _ => (offer.reply.clone(), "reply"),
        };
        (self.clipboard)(&planner::single_line(&text)).ok().map(|()| what.to_string())
    }

    fn on_clear(&self) {
        let ids: Vec<String> = {
            let inner = self.lock();
            inner.store.managed.keys().chain(inner.store.managed_buys.keys()).cloned().collect()
        };
        let mut removed = 0;
        for id in ids {
            match self.authed(|w| w.delete_order(&id)) {
                Ok(()) => removed += 1,
                Err(e) if e.contains("HTTP 404") => {}
                Err(e) => {
                    self.log("error", format!("Could not remove the listing: {e}"));
                    continue;
                }
            }
            self.forget(&id);
        }
        self.log("info", format!("Removed {removed} listing(s) posted by the bot."));
        (self.notify)(Notice::ListingsChanged);
    }
}

/// The whisper to paste after trading with `player`, or `None` when there is
/// nobody to address or nothing to say. Only ever copied, never typed for the user.
pub fn build_thank_you_whisper(player: &str, template: &str) -> Option<String> {
    let player = planner::single_line(player);
    // Cleaned before the name goes in, so a placeholder alone still counts as text.
    let template = planner::single_line(template);
    if player.is_empty() || template.is_empty() {
        return None;
    }
    let text = template.replace("{player}", &player);
    let is_whisper = text.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("/w "));
    Some(if is_whisper { text } else { format!("/w {player} {text}") })
}

/// A missing or unreadable state file means a fresh start.
fn load_store(dir: &Path) -> Store {
    std::fs::read(dir.join(STATE_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// The settings saved by the app, for tools that run without an engine.
pub fn load_saved_config(dir: &Path) -> Config {
    load_store(dir).config.sanitized()
}

/// `None` when another copy of the app already runs.
fn open_lock(dir: &Path) -> Option<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let file = options.open(dir.join("running.lock")).ok()?;
    #[cfg(not(windows))]
    file.try_lock().ok()?;
    Some(file)
}

/// How old a listing and its last price cut are, for the planner.
fn listed_state(m: &Managed, now: DateTime<Utc>) -> Listed {
    let hours = |since: DateTime<Utc>| (now - since).num_minutes() as f64 / 60.0;
    Listed { hours: hours(m.listed_at), hours_since_reprice: m.repriced_at.map(hours), current_price: Some(m.price) }
}

/// What was traded on one UTC day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Today {
    trades: u32,
    /// Net: purchases subtract.
    platinum: i64,
}

impl Today {
    fn of(sales: &[Sale], now: DateTime<Utc>) -> Self {
        let day = now.date_naive();
        let platinum = sales.iter().filter(|s| s.at.date_naive() == day).map(|s| s.platinum).sum();
        Self { trades: trades_on(sales, now), platinum }
    }
}

fn out_of_trades(today: Today, config: &Config) -> bool {
    planner::out_of_trades(config, today.trades)
}

fn goal_reached(today_plat: i64, config: &Config) -> bool {
    config.daily_plat_goal > 0 && today_plat >= i64::from(config.daily_plat_goal)
}

fn hides_at_goal(today: Today, config: &Config) -> bool {
    config.invisible_at_daily_goal && goal_reached(today.platinum, config)
}

/// The warframe.market status that fits the moment.
fn wanted_status(game_running: bool, today: Today, in_mission: bool, config: &Config) -> &'static str {
    let quiet = planner::is_quiet_hour(Local::now().hour() as u8, &config.quiet_hours) && config.quiet_hours.go_invisible;
    if !game_running || out_of_trades(today, config) || quiet || hides_at_goal(today, config) {
        return "invisible";
    }
    match config.mission_status_mode {
        MissionStatusMode::Online if in_mission => "online",
        MissionStatusMode::Invisible if in_mission => "invisible",
        _ => "ingame",
    }
}

fn inventory_modified(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir.join("inventory_state_cache.json")).and_then(|m| m.modified()).ok()
}

fn traded_keys(items: &[(String, i64)], catalog: &Catalog) -> Vec<(String, i64)> {
    items.iter().filter_map(|(name, n)| Some((traded_key(name, catalog)?, *n))).collect()
}

/// Warframe's trade allowance resets at midnight UTC.
fn trades_on(sales: &[Sale], now: DateTime<Utc>) -> u32 {
    sales.iter().filter(|s| s.at.date_naive() == now.date_naive()).count() as u32
}

/// A sale stays subtracted until the inventory file itself shows a change.
fn still_pending(p: &Pending, current: Option<i64>, now: DateTime<Utc>) -> bool {
    current.unwrap_or(0) == p.baseline && (now - p.at).num_hours() < 24
}

fn stock_by_key(inv: &Inventory, game: &GameData, catalog: &Catalog, cfg: &Config) -> HashMap<String, i64> {
    let mut stock: HashMap<String, i64> = HashMap::new();
    // Several game items can be one market item, found by its name.
    for h in planner::holdings(inv, game, catalog, &[], cfg).into_values() {
        *stock.entry(h.key).or_default() += h.free;
    }
    stock
}

fn set_parts_by_key(sets: &[SetRecipe], catalog: &Catalog) -> HashMap<String, Vec<(String, i64)>> {
    let key = |item: &MarketItem| listing_key(&item.slug, None, None);
    sets.iter()
        .filter_map(|s| {
            let set = catalog.by_ref(&s.product)?;
            let parts: Option<Vec<_>> = s.parts.iter().map(|(p, n)| Some((key(catalog.by_ref(p)?), *n))).collect();
            Some((key(set), parts?))
        })
        .collect()
}

/// Copies in stock by slug, whatever their refinement, without those already
/// sold. A set counts as often as its parts make it whole.
fn free_by_slug(
    amounts: &HashMap<String, i64>,
    sold: &HashMap<String, i64>,
    sets: &HashMap<String, Vec<(String, i64)>>,
) -> HashMap<String, i64> {
    let free = |key: &str| {
        (amounts.get(key).copied().unwrap_or(0) - sold.get(key).copied().unwrap_or(0)).max(0)
    };
    let whole = |parts: &[(String, i64)]| parts.iter().map(|(key, n)| free(key) / n).min().unwrap_or(0);
    let mut out: HashMap<String, i64> = HashMap::new();
    let single = amounts.keys().map(|key| (key, free(key)));
    for (key, n) in single.chain(sets.iter().map(|(key, parts)| (key, whole(parts)))) {
        // The key is "slug|rank|subtype".
        let slug = key.split('|').next().unwrap_or_default();
        *out.entry(slug.to_string()).or_default() += n;
    }
    out
}

/// Listing key for an item name from the trade window, e.g. "Primed Flow (R3)".
fn traded_key(name: &str, catalog: &Catalog) -> Option<String> {
    let (base, rank) = match name.rsplit_once(" (R") {
        Some((base, r)) => (base, r.trim_end_matches(')').parse::<u32>().ok()),
        None => (name, None),
    };
    let (item, subtype) = catalog.resolve_trade_name(base)?;
    let rank = item.max_rank.map(|_| rank.unwrap_or(0));
    Some(listing_key(&item.slug, rank, subtype.as_deref()))
}

fn new_order(line: &SellLine) -> NewOrder {
    NewOrder {
        item_id: line.item_id.clone(),
        order_type: "sell".into(),
        platinum: line.price,
        quantity: line.quantity,
        visible: true,
        rank: line.rank,
        subtype: line.subtype.clone(),
        per_trade: line.bulk.then_some(1),
    }
}

fn new_buy_order(line: &BuyLine) -> NewOrder {
    NewOrder {
        item_id: line.item_id.clone(),
        order_type: "buy".into(),
        platinum: line.bid,
        quantity: line.quantity,
        visible: true,
        rank: line.rank,
        subtype: line.subtype.clone(),
        per_trade: line.bulk.then_some(1),
    }
}

/// What we ask for the whispered item, and its line in the plan. An open listing
/// is what the buyer saw, so it wins over the plan.
fn our_price<'a>(
    whispered: &str,
    managed: &HashMap<String, Managed>,
    plan: Option<&'a Plan>,
) -> (Option<u32>, Option<&'a SellLine>) {
    let mut lines = plan.into_iter().flat_map(|p| p.sell.iter().chain(&p.waiting));
    let open = managed
        .values()
        .filter(|m| {
            // The key is "slug|rank|subtype".
            let mut parts = m.key.split('|').skip(1);
            let rank = parts.next().and_then(|r| r.parse().ok());
            let subtype = parts.next().filter(|s| !s.is_empty());
            names_listing(whispered, &m.name, rank, subtype)
        })
        // A name without a detail may fit several; always pick the same one.
        .min_by(|a, b| a.key.cmp(&b.key));
    match open {
        Some(m) => (Some(m.price), lines.find(|l| l.key == m.key)),
        None => lines.find(|l| is_about(whispered, l)).map_or((None, None), |l| (Some(l.price), Some(l))),
    }
}

fn is_about(whispered: &str, line: &SellLine) -> bool {
    names_listing(whispered, &line.name, line.rank, line.subtype.as_deref())
}

/// Does a whisper's item name mean this listing? The site writes the rank or
/// subtype behind the name: "Flow (rank 0)", "Meso V20 Relic (intact)". Rank
/// symbols typed by the game arrive as "Flow (R3)".
fn names_listing(whispered: &str, name: &str, rank: Option<u32>, subtype: Option<&str>) -> bool {
    let (whispered, name) = (whispered.trim().to_lowercase(), name.to_lowercase());
    let Some(rest) = whispered.strip_prefix(&name) else { return false };
    let detail = rest.trim().trim_start_matches('(').trim_end_matches(')');
    let wanted_rank = detail.strip_prefix("rank ").or_else(|| detail.strip_prefix('r')).and_then(|r| r.parse::<u32>().ok());
    if wanted_rank.is_some() {
        return wanted_rank == rank;
    }
    // "Flow State" leaves "state" behind, which is no subtype of "Flow".
    detail.is_empty() || subtype == Some(detail)
}

/// Accept the asking price or more, or up to 10 % below it unless that is far
/// under what the item sells for; counter anything lower.
fn judge_offer(from: &str, item: &str, price: u32, asking: Option<u32>, value: Option<f64>, now: DateTime<Utc>) -> Offer {
    let asking = asking.filter(|a| *a > 0);
    let diff_pct = asking.map(|ask| ((f64::from(price) - f64::from(ask)) / f64::from(ask) * 100.0).round() as i32);
    let (accept, verdict, reply) = match asking.zip(diff_pct) {
        Some((ask, diff)) => {
            let near = f64::from(price) >= 0.9 * f64::from(ask) && value.is_none_or(|v| f64::from(price) >= 0.85 * v);
            let invite = format!("/w {from} Hi! Sure, inviting you now.");
            if price > ask {
                (true, format!("+{}p over listed price ({ask}p) — accept now!", price - ask), invite)
            } else if price == ask {
                (true, format!("Exact listed price ({ask}p) — accept."), invite)
            } else if near {
                let verdict = format!("Close to listed price ({diff}%, listed: {ask}p) — acceptable.");
                (true, verdict, format!("/w {from} Hi! OK for {price}p, inviting you now."))
            } else {
                let verdict = format!("WARNING: Below listed price! (listed: {ask}p, difference: {diff}%) — ask for {ask}p.");
                (false, verdict, format!("/w {from} Hi! My listing is {ask}p, I can do {ask}p."))
            }
        }
        None => (false, "Not in the current sell plan — your call.".to_string(), format!("/w {from} Hi! Sorry, not for sale right now.")),
    };
    let buyer = planner::single_line(from);
    let counter_reply = (!accept)
        .then_some(asking)
        .flatten()
        .filter(|_| !buyer.is_empty() && buyer != "Unknown")
        .map(|ask| format!("/w {buyer} Hi! My listing is {ask}p, I can do {ask}p."));
    // The id is given when the offer joins the list.
    Offer {
        id: 0, at: now, from: from.into(), item: item.into(), price,
        listed_price: asking, market_value: value, diff_pct, accept, verdict, reply,
        trend_pct: None, trend: None, auto_copied: None,
        stage: OfferStage::New, counter_reply, lowball_strikes: 0,
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
