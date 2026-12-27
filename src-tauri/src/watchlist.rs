//! Target price watches: poll the public order book and say when a price is
//! reached. Nothing is bought, sold, listed or sent to the game; the player
//! copies the whisper and does the rest.
//!
//! One thread sleeps on a condition variable. With no enabled watch it waits
//! without a timeout, so an unused watchlist costs no requests and no CPU.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::wfm::{sanitize_display_name, validate_path_segment, Wfm};

const FILE_NAME: &str = "watchlist.json";
pub const MAX_WATCH_ITEMS: usize = 20;
const POLL_INTERVAL: Duration = Duration::from_secs(90);
const ALERT_COOLDOWN: chrono::TimeDelta = chrono::TimeDelta::minutes(30);
const MANUAL_CHECK_COOLDOWN: Duration = Duration::from_secs(15);
/// Pause between two requests of one round, on top of the client's rate limit,
/// so that a long list leaves room for everything else.
const REQUEST_GAP: Duration = Duration::from_millis(350);
const MAX_NAME_CHARS: usize = 120;

// ─── Types ────────────────────────────────────────────────────────────────────

/// What the player wants to do: `Buy` watches the sellers, `Sell` the buyers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchSide {
    Buy,
    Sell,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchItem {
    pub id: u64,
    pub slug: String,
    pub name: String,
    pub side: WatchSide,
    pub target_price: u32,
    #[serde(default)]
    pub rank: Option<u32>,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default = "yes")]
    pub ingame_only: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Best price per unit at the last check, whether or not it met the target.
    #[serde(default)]
    pub last_best_price: Option<u32>,
    #[serde(default)]
    pub last_best_user: Option<String>,
    /// Ready to paste to `last_best_user`.
    #[serde(default)]
    pub last_whisper: Option<String>,
    #[serde(default)]
    pub last_checked_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_alerted_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_alerted_price: Option<u32>,
}

impl WatchItem {
    fn key(&self) -> WatchKey {
        WatchKey { slug: self.slug.clone(), rank: self.rank, subtype: self.subtype.clone() }
    }

    /// Whether an answer fetched for `other` still applies to this watch.
    fn same_question(&self, other: &WatchItem) -> bool {
        self.key() == other.key()
            && self.side == other.side
            && self.target_price == other.target_price
            && self.ingame_only == other.ingame_only
    }

    fn forget_alert(&mut self) {
        self.last_alerted_at = None;
        self.last_alerted_price = None;
    }
}

/// What the UI sends to create a watch.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewWatch {
    pub slug: String,
    pub name: String,
    pub side: WatchSide,
    pub target_price: u32,
    #[serde(default)]
    pub rank: Option<u32>,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default = "yes")]
    pub ingame_only: bool,
}

/// The fields of a watch that can be changed; absent ones stay.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchPatch {
    pub target_price: Option<u32>,
    pub enabled: Option<bool>,
    pub ingame_only: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchAlert {
    pub watch_id: u64,
    pub slug: String,
    pub name: String,
    pub side: WatchSide,
    pub target_price: u32,
    pub matched_price: u32,
    pub player: String,
    pub status: String,
    pub rank: Option<u32>,
    pub subtype: Option<String>,
    pub whisper: String,
    pub at: DateTime<Utc>,
}

pub enum WatchEvent {
    Alert(WatchAlert),
    /// Prices on the list changed.
    Updated,
}

type Notifier = Box<dyn Fn(WatchEvent) + Send + Sync>;

/// One order book to fetch; a buy and a sell watch of an item share it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct WatchKey {
    slug: String,
    rank: Option<u32>,
    subtype: Option<String>,
}

// ─── Pure rules ───────────────────────────────────────────────────────────────

/// Each order book once, in list order.
fn unique_keys<'a>(items: impl IntoIterator<Item = &'a WatchItem>) -> Vec<WatchKey> {
    let mut seen = HashSet::new();
    items.into_iter().map(WatchItem::key).filter(|key| seen.insert(key.clone())).collect()
}

/// The best order a watch could act on.
#[derive(Clone, Debug, PartialEq)]
struct BestOrder {
    /// Whole platinum per unit, rounded against the player: up when buying,
    /// down when selling. So it meets a target exactly when the true price does.
    unit_price: u32,
    /// Price of the whole order line (`perTrade` units), as whispered.
    platinum: u32,
    player: String,
    status: String,
    rank: Option<u32>,
    subtype: Option<String>,
}

/// The cheapest seller (for `Buy`) or richest buyer (for `Sell`) who is there
/// to trade, out of an `item_orders` book. Offline users never count, and
/// neither do the player's own orders.
fn match_best_order(book: &Value, side: WatchSide, ingame_only: bool, own_name: Option<&str>) -> Option<BestOrder> {
    let orders = book[match side {
        WatchSide::Buy => "sell",
        WatchSide::Sell => "buy",
    }]
    .as_array()?;
    let candidates = orders.iter().filter_map(|order| {
        let status = order["user"]["status"].as_str()?;
        if !(status == "ingame" || (!ingame_only && status == "online")) || order["visible"] == false {
            return None;
        }
        let player = clean_line(order["user"]["ingameName"].as_str()?);
        if player.is_empty() || own_name.is_some_and(|own| own.eq_ignore_ascii_case(&player)) {
            return None;
        }
        let platinum = u32::try_from(order["platinum"].as_u64()?).ok().filter(|p| *p > 0)?;
        let bundle = u32::try_from(order["perTrade"].as_u64().unwrap_or(1).max(1)).ok()?;
        let unit_price = match side {
            WatchSide::Buy => platinum.div_ceil(bundle),
            WatchSide::Sell => platinum / bundle,
        };
        Some(BestOrder {
            unit_price,
            platinum,
            player,
            status: status.to_string(),
            rank: order["rank"].as_u64().and_then(|r| u32::try_from(r).ok()),
            subtype: order["subtype"].as_str().map(clean_line),
        })
    });
    // At the same price someone in the game answers sooner.
    let away = |o: &BestOrder| o.status != "ingame";
    match side {
        WatchSide::Buy => candidates.min_by_key(|o| (o.unit_price, away(o))),
        WatchSide::Sell => candidates.min_by_key(|o| (std::cmp::Reverse(o.unit_price), away(o))),
    }
}

fn meets_target(side: WatchSide, price: u32, target: u32) -> bool {
    match side {
        WatchSide::Buy => price <= target,
        WatchSide::Sell => price >= target,
    }
}

/// Whether a price is worth an alert: it meets the target, and it is the first
/// one, the cooldown is over, or it beats the price last alerted.
fn should_trigger(item: &WatchItem, price: u32, now: DateTime<Utc>) -> bool {
    if !meets_target(item.side, price, item.target_price) {
        return false;
    }
    let (Some(at), Some(last)) = (item.last_alerted_at, item.last_alerted_price) else { return true };
    let improved = match item.side {
        WatchSide::Buy => price < last,
        WatchSide::Sell => price > last,
    };
    // A time in the future means the clock was set back; do not stay silent for it.
    let elapsed = now - at;
    improved || elapsed >= ALERT_COOLDOWN || elapsed < chrono::TimeDelta::zero()
}

/// One printable line: no line breaks, control characters or game glyphs.
fn clean_line(text: &str) -> String {
    let spaced: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    sanitize_display_name(&spaced).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The same message as `orderWhisper` in `popupLogic.ts`. English: the other
/// player reads it.
fn build_watch_whisper(item: &WatchItem, player: &str, price: u32) -> String {
    let action = match item.side {
        WatchSide::Buy => "buy",
        WatchSide::Sell => "sell",
    };
    let variant: Vec<String> = [item.rank.map(|r| format!("rank {r}")), item.subtype.clone()]
        .into_iter()
        .flatten()
        .filter(|v| !v.is_empty())
        .collect();
    let mut name = item.name.clone();
    if !variant.is_empty() {
        name = format!("{name} ({})", variant.join(", "));
    }
    clean_line(&format!("/w {player} Hi! I want to {action}: \"{name}\" for {price} platinum. (warframe.market)"))
}

/// A watch from user input or from disk, checked before it can reach a URL.
fn validated(mut item: WatchItem) -> Result<WatchItem, String> {
    validate_path_segment(&item.slug, "item name").map_err(|_| "Invalid item ID.".to_string())?;
    if let Some(subtype) = &item.subtype {
        // `&` would start another field if the value ever went into a query.
        if subtype.contains('&') || validate_path_segment(subtype, "subtype").is_err() {
            return Err("Invalid subtype.".into());
        }
    }
    item.name = clean_line(&item.name).chars().take(MAX_NAME_CHARS).collect();
    if item.name.is_empty() {
        return Err("Item name cannot be empty.".into());
    }
    if item.target_price == 0 {
        return Err("Target price must be at least 1 platinum.".into());
    }
    Ok(item)
}

// ─── Storage ──────────────────────────────────────────────────────────────────

fn load(path: &Path) -> Vec<WatchItem> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("could not read the price alerts: {e}");
            }
            return Vec::new();
        }
    };
    let saved: Vec<WatchItem> = match serde_json::from_slice(&bytes) {
        Ok(saved) => saved,
        Err(e) => {
            // Kept aside: the next save would otherwise destroy it.
            tracing::warn!("the price alert file is damaged and was set aside: {e}");
            let _ = std::fs::rename(path, path.with_extension("json.bad"));
            return Vec::new();
        }
    };
    let mut ids = HashSet::new();
    saved
        .into_iter()
        .filter_map(|item| validated(item).ok())
        .filter(|item| ids.insert(item.id))
        .take(MAX_WATCH_ITEMS)
        .collect()
}

fn save(path: &Path, items: &[WatchItem]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(items).map_err(|e| e.to_string())?;
    crate::paths::atomic_write(path, &bytes).map_err(|e| format!("Could not save price alerts: {e}"))
}

// ─── The watcher ──────────────────────────────────────────────────────────────

#[derive(Default)]
struct Inner {
    items: Vec<WatchItem>,
    /// New or changed watches, to be checked without waiting for the next round.
    fresh: HashSet<u64>,
    check_all: bool,
    last_manual: Option<Instant>,
    stop: bool,
}

impl Inner {
    fn has_enabled(&self) -> bool {
        self.items.iter().any(|i| i.enabled)
    }
}

pub struct Watchlist {
    wfm: Arc<Wfm>,
    path: PathBuf,
    inner: Mutex<Inner>,
    wake: Condvar,
    notify: Notifier,
}

impl Watchlist {
    pub fn new(wfm: Arc<Wfm>, dir: PathBuf, notify: Notifier) -> Arc<Self> {
        let path = dir.join(FILE_NAME);
        let inner = Inner { items: load(&path), ..Default::default() };
        Arc::new(Self { wfm, path, inner: Mutex::new(inner), wake: Condvar::new(), notify })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list(&self) -> Vec<WatchItem> {
        self.lock().items.clone()
    }

    /// Apply a change and save it; a change that cannot be saved is undone.
    fn change<T>(&self, apply: impl FnOnce(&mut Inner) -> Result<T, String>) -> Result<T, String> {
        let mut inner = self.lock();
        let before = inner.items.clone();
        let result = apply(&mut inner)?;
        if let Err(e) = save(&self.path, &inner.items) {
            inner.items = before;
            return Err(e);
        }
        drop(inner);
        self.wake.notify_all();
        Ok(result)
    }

    pub fn add(&self, new: NewWatch) -> Result<WatchItem, String> {
        self.change(|inner| {
            if inner.items.len() >= MAX_WATCH_ITEMS {
                return Err(format!("Watchlist is full (max {MAX_WATCH_ITEMS}). Remove an alert first."));
            }
            let item = validated(WatchItem {
                id: inner.items.iter().map(|i| i.id).max().unwrap_or(0) + 1,
                slug: new.slug,
                name: new.name,
                side: new.side,
                target_price: new.target_price,
                rank: new.rank,
                subtype: new.subtype,
                ingame_only: new.ingame_only,
                enabled: true,
                last_best_price: None,
                last_best_user: None,
                last_whisper: None,
                last_checked_at: None,
                last_alerted_at: None,
                last_alerted_price: None,
            })?;
            if inner.items.iter().any(|i| i.side == item.side && i.key() == item.key()) {
                return Err("An alert for this item and side already exists. You can edit its target in the list.".into());
            }
            inner.fresh.insert(item.id);
            inner.items.push(item.clone());
            Ok(item)
        })
    }

    pub fn update(&self, id: u64, patch: WatchPatch) -> Result<WatchItem, String> {
        self.change(|inner| {
            let item = inner.items.iter_mut().find(|i| i.id == id).ok_or("Alert not found.")?;
            if let Some(target) = patch.target_price {
                if target == 0 {
                    return Err("Target price must be at least 1 platinum.".into());
                }
                if target != item.target_price {
                    item.target_price = target;
                    item.forget_alert();
                }
            }
            if let Some(ingame_only) = patch.ingame_only {
                item.ingame_only = ingame_only;
            }
            if let Some(enabled) = patch.enabled {
                if enabled && !item.enabled {
                    item.forget_alert();
                }
                item.enabled = enabled;
            }
            let item = item.clone();
            if item.enabled {
                inner.fresh.insert(id);
            }
            Ok(item)
        })
    }

    pub fn remove(&self, id: u64) -> Result<(), String> {
        self.change(|inner| {
            inner.items.retain(|i| i.id != id);
            inner.fresh.remove(&id);
            Ok(())
        })
    }

    /// Ask the thread for a round now; returns at once.
    pub fn check_now(&self) -> Result<(), String> {
        let mut inner = self.lock();
        if !inner.has_enabled() {
            return Err("No active alerts to check.".into());
        }
        if let Some(left) = inner.last_manual.and_then(|at| MANUAL_CHECK_COOLDOWN.checked_sub(at.elapsed())) {
            return Err(format!("Checking too often: try again in {}s.", left.as_secs() + 1));
        }
        inner.last_manual = Some(Instant::now());
        inner.check_all = true;
        drop(inner);
        self.wake.notify_all();
        Ok(())
    }

    pub fn shutdown(&self) {
        self.lock().stop = true;
        self.wake.notify_all();
    }

    pub fn spawn(self: &Arc<Self>) -> std::thread::JoinHandle<()> {
        let watchlist = self.clone();
        std::thread::spawn(move || watchlist.work())
    }

    fn work(&self) {
        let mut next_round: Option<Instant> = None;
        while let Some(keys) = self.next_keys(&mut next_round) {
            self.check(keys);
        }
    }

    /// Sleep until there is something to fetch; `None` once shut down.
    fn next_keys(&self, next_round: &mut Option<Instant>) -> Option<Vec<WatchKey>> {
        let mut inner = self.lock();
        loop {
            if inner.stop {
                return None;
            }
            if !inner.has_enabled() {
                *next_round = None;
                inner.fresh.clear();
                inner.check_all = false;
                inner = self.wake.wait(inner).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let now = Instant::now();
            // A list loaded from disk is checked right away.
            let due = *next_round.get_or_insert(now);
            if inner.check_all || now >= due {
                inner.check_all = false;
                inner.fresh.clear();
                *next_round = Some(now + POLL_INTERVAL);
                return Some(unique_keys(inner.items.iter().filter(|i| i.enabled)));
            }
            if !inner.fresh.is_empty() {
                let fresh = std::mem::take(&mut inner.fresh);
                return Some(unique_keys(inner.items.iter().filter(|i| i.enabled && fresh.contains(&i.id))));
            }
            inner = self.wake.wait_timeout(inner, due - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// Fetch each order book once and apply it to every watch that asks for it.
    fn check(&self, keys: Vec<WatchKey>) {
        for (n, key) in keys.iter().enumerate() {
            if n > 0 {
                let inner = self.lock();
                let _ = self.wake.wait_timeout_while(inner, REQUEST_GAP, |i| !i.stop);
            }
            // As they are before the request: an answer to an edited watch is dropped.
            let asked: Vec<WatchItem> = {
                let inner = self.lock();
                if inner.stop {
                    return;
                }
                inner.items.iter().filter(|i| i.enabled && i.key() == *key).cloned().collect()
            };
            if asked.is_empty() {
                continue;
            }
            match self.wfm.item_orders_uncapped(&key.slug, key.rank, key.subtype.as_deref()) {
                Ok(book) => self.apply(&asked, &book, Utc::now()),
                Err(e) => tracing::warn!("price alert: could not fetch the orders for {}: {e}", key.slug),
            }
        }
    }

    fn apply(&self, asked: &[WatchItem], book: &Value, now: DateTime<Utc>) {
        let own_name = self.wfm.identity().map(|(name, _)| name);
        let mut alerts = Vec::new();
        {
            let mut inner = self.lock();
            if inner.stop {
                return;
            }
            for item in inner.items.iter_mut() {
                if !item.enabled || !asked.iter().any(|a| a.id == item.id && a.same_question(item)) {
                    continue;
                }
                let best = match_best_order(book, item.side, item.ingame_only, own_name.as_deref());
                item.last_checked_at = Some(now);
                item.last_best_price = best.as_ref().map(|b| b.unit_price);
                item.last_best_user = best.as_ref().map(|b| b.player.clone());
                item.last_whisper = None;
                let Some(best) = best else { continue };
                let offered = WatchItem {
                    rank: best.rank.or(item.rank),
                    subtype: best.subtype.clone().or_else(|| item.subtype.clone()),
                    ..item.clone()
                };
                let whisper = build_watch_whisper(&offered, &best.player, best.platinum);
                item.last_whisper = Some(whisper.clone());
                if !should_trigger(item, best.unit_price, now) {
                    continue;
                }
                item.last_alerted_at = Some(now);
                item.last_alerted_price = Some(best.unit_price);
                alerts.push(WatchAlert {
                    watch_id: item.id,
                    slug: item.slug.clone(),
                    name: item.name.clone(),
                    side: item.side,
                    target_price: item.target_price,
                    matched_price: best.unit_price,
                    player: best.player,
                    status: best.status,
                    rank: offered.rank,
                    subtype: offered.subtype,
                    whisper,
                    at: now,
                });
            }
            if let Err(e) = save(&self.path, &inner.items) {
                tracing::warn!("{e}");
            }
        }
        // Outside the lock: the notifier talks to the window and the OS.
        for alert in alerts {
            (self.notify)(WatchEvent::Alert(alert));
        }
        (self.notify)(WatchEvent::Updated);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc;

    /// An empty directory of this test's own.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fft-watch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A list that never reaches the network: port 9 answers nothing.
    fn watchlist(dir: &Path) -> Arc<Watchlist> {
        Watchlist::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())), dir.into(), Box::new(|_| {}))
    }

    fn new_watch(slug: &str, side: WatchSide) -> NewWatch {
        NewWatch {
            slug: slug.into(),
            name: "Primed Flow".into(),
            side,
            target_price: 40,
            rank: None,
            subtype: None,
            ingame_only: true,
        }
    }

    fn item(side: WatchSide) -> WatchItem {
        let dir = scratch(&format!("item-{:?}-{:?}", side, std::thread::current().id()));
        let item = watchlist(&dir).add(new_watch("primed_flow", side)).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        item
    }

    fn order(platinum: u32, per_trade: u32, name: &str, status: &str) -> Value {
        json!({"platinum": platinum, "perTrade": per_trade, "user": {"ingameName": name, "status": status}})
    }

    fn best(book: &Value, side: WatchSide, ingame_only: bool) -> Option<(u32, String)> {
        match_best_order(book, side, ingame_only, Some("Me")).map(|b| (b.unit_price, b.player))
    }

    #[test]
    fn the_first_price_that_meets_the_target_alerts_and_others_do_not() {
        let (buy, sell) = (item(WatchSide::Buy), item(WatchSide::Sell));
        let now = Utc::now();
        assert!(should_trigger(&buy, 40, now) && should_trigger(&buy, 1, now));
        assert!(!should_trigger(&buy, 41, now));
        assert!(should_trigger(&sell, 40, now) && should_trigger(&sell, 90, now));
        assert!(!should_trigger(&sell, 39, now));
    }

    #[test]
    fn the_cooldown_silences_repeats_until_it_ends_or_the_price_improves() {
        let now = Utc::now();
        let minutes = chrono::TimeDelta::minutes;
        for (side, same, better, worse) in [(WatchSide::Buy, 30, 29, 35), (WatchSide::Sell, 50, 51, 45)] {
            let mut alerted = item(side);
            alerted.last_alerted_at = Some(now - minutes(5));
            alerted.last_alerted_price = Some(same);
            assert!(!should_trigger(&alerted, same, now), "{side:?} same price");
            assert!(!should_trigger(&alerted, worse, now), "{side:?} worse price");
            assert!(should_trigger(&alerted, better, now), "{side:?} better price");
            assert!(should_trigger(&alerted, same, now + minutes(25)), "{side:?} after the cooldown");
            assert!(should_trigger(&alerted, same, now - minutes(60)), "{side:?} clock set back");
        }
    }

    #[test]
    fn offline_users_never_match_and_online_ones_only_when_allowed() {
        let book = json!({"sell": [
            order(1, 1, "Sleeper", "offline"),
            order(2, 1, "Ghost", "invisible"),
            order(3, 1, "me", "ingame"),
            order(10, 1, "Web", "online"),
            order(20, 1, "Tenno", "ingame"),
        ]});
        assert_eq!(best(&book, WatchSide::Buy, true), Some((20, "Tenno".into())));
        assert_eq!(best(&book, WatchSide::Buy, false), Some((10, "Web".into())));
        let offline = json!({"sell": [order(1, 1, "Sleeper", "offline")]});
        assert_eq!(best(&offline, WatchSide::Buy, false), None);
    }

    #[test]
    fn buying_takes_the_cheapest_seller_and_selling_the_richest_buyer() {
        let book = json!({
            "sell": [order(50, 1, "Dear", "ingame"), order(30, 1, "Cheap", "ingame")],
            "buy": [order(10, 1, "Low", "ingame"), order(25, 1, "High", "ingame")],
        });
        assert_eq!(best(&book, WatchSide::Buy, true), Some((30, "Cheap".into())));
        assert_eq!(best(&book, WatchSide::Sell, true), Some((25, "High".into())));
        assert_eq!(best(&json!({"sell": [], "buy": []}), WatchSide::Sell, true), None);
    }

    #[test]
    fn a_bundle_is_compared_by_its_unit_price() {
        // 100p for 6 is 16.67p each: not a 100p order, and not a 16p one either.
        let book = json!({
            "sell": [order(100, 6, "Bulk", "ingame"), order(18, 1, "Single", "ingame")],
            "buy": [order(100, 6, "Bulk", "ingame"), order(15, 1, "Single", "ingame")],
        });
        let buying = match_best_order(&book, WatchSide::Buy, true, None).unwrap();
        assert_eq!((buying.unit_price, buying.platinum), (17, 100));
        assert!(!meets_target(WatchSide::Buy, buying.unit_price, 16));
        let selling = match_best_order(&book, WatchSide::Sell, true, None).unwrap();
        assert_eq!((selling.unit_price, selling.player.as_str()), (16, "Bulk"));
        assert!(!meets_target(WatchSide::Sell, selling.unit_price, 17));
    }

    #[test]
    fn a_whisper_matches_the_popup_and_stays_on_one_line() {
        let mut watch = item(WatchSide::Buy);
        assert_eq!(
            build_watch_whisper(&watch, "Seller", 12),
            "/w Seller Hi! I want to buy: \"Primed Flow\" for 12 platinum. (warframe.market)"
        );
        watch.side = WatchSide::Sell;
        watch.rank = Some(0);
        watch.subtype = Some("radiant".into());
        watch.name = "Primed\r\nFlow".into();
        let whisper = build_watch_whisper(&watch, "Bad\nName\u{2028}/quit", 7);
        assert_eq!(
            whisper,
            "/w Bad Name /quit Hi! I want to sell: \"Primed Flow (rank 0, radiant)\" for 7 platinum. (warframe.market)"
        );
        assert!(!whisper.contains(['\r', '\n', '\u{2028}']));
    }

    #[test]
    fn unsafe_or_empty_input_is_refused() {
        let dir = scratch("unsafe");
        let list = watchlist(&dir);
        for slug in ["", "..", "a/b", "a?x=1", "a b", "a%2F"] {
            assert!(list.add(new_watch(slug, WatchSide::Buy)).is_err(), "{slug:?}");
        }
        for subtype in ["", "a&b=1", "a/b"] {
            let new = NewWatch { subtype: Some(subtype.into()), ..new_watch("x", WatchSide::Buy) };
            assert!(list.add(new).is_err(), "{subtype:?}");
        }
        assert!(list.add(NewWatch { name: " \r\n ".into(), ..new_watch("x", WatchSide::Buy) }).is_err());
        assert!(list.add(NewWatch { target_price: 0, ..new_watch("x", WatchSide::Buy) }).is_err());
        assert!(list.list().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_list_is_capped_and_refuses_duplicates() {
        let dir = scratch("cap");
        let list = watchlist(&dir);
        list.add(new_watch("item_0", WatchSide::Buy)).unwrap();
        assert!(list.add(new_watch("item_0", WatchSide::Buy)).unwrap_err().contains("already exists"));
        list.add(new_watch("item_0", WatchSide::Sell)).unwrap();
        for n in 1..MAX_WATCH_ITEMS - 1 {
            list.add(new_watch(&format!("item_{n}"), WatchSide::Buy)).unwrap();
        }
        let error = list.add(new_watch("one_more", WatchSide::Buy)).unwrap_err();
        assert!(error.contains("max 20"), "{error}");
        assert_eq!(list.list().len(), MAX_WATCH_ITEMS);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changes_survive_a_restart_and_a_broken_file_is_kept_aside() {
        let dir = scratch("roundtrip");
        let list = watchlist(&dir);
        let first = list.add(new_watch("a", WatchSide::Buy)).unwrap();
        let second = list.add(NewWatch { rank: Some(3), ..new_watch("b", WatchSide::Sell) }).unwrap();
        let patch = WatchPatch { target_price: Some(99), enabled: Some(false), ingame_only: Some(false) };
        list.update(second.id, patch).unwrap();
        list.remove(first.id).unwrap();

        let reloaded = watchlist(&dir).list();
        assert_eq!(reloaded.len(), 1);
        let got = &reloaded[0];
        assert_eq!((got.id, got.slug.as_str(), got.side, got.rank), (second.id, "b", WatchSide::Sell, Some(3)));
        assert_eq!((got.target_price, got.enabled, got.ingame_only), (99, false, false));

        std::fs::write(dir.join(FILE_NAME), b"{not json").unwrap();
        assert!(watchlist(&dir).list().is_empty());
        assert_eq!(std::fs::read(dir.join("watchlist.json.bad")).unwrap(), b"{not json");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn watches_of_one_variant_share_a_key() {
        let buy = item(WatchSide::Buy);
        let sell = WatchItem { side: WatchSide::Sell, ..buy.clone() };
        let ranked = WatchItem { rank: Some(10), ..buy.clone() };
        let refined = WatchItem { subtype: Some("radiant".into()), ..buy.clone() };
        let keys = unique_keys([&buy, &sell, &ranked, &refined]);
        assert_eq!(keys, [buy.key(), ranked.key(), refined.key()]);
    }

    #[test]
    fn one_request_serves_both_sides_and_alerts_once() {
        let body = r#"{"data":[
            {"type":"sell","platinum":35,"user":{"ingameName":"Seller","status":"ingame"}},
            {"type":"buy","platinum":45,"user":{"ingameName":"Buyer","status":"ingame"}}
        ]}"#;
        let (base, server) = crate::wfm::tests::answer_once(200, body);
        let dir = scratch("cycle");
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let notify = Box::new(move |event| {
            if let WatchEvent::Alert(alert) = event {
                tx.lock().unwrap().send(alert).unwrap();
            }
        });
        let list = Watchlist::new(Arc::new(Wfm::for_test(base)), dir.clone(), notify);
        list.add(new_watch("primed_flow", WatchSide::Buy)).unwrap();
        list.add(new_watch("primed_flow", WatchSide::Sell)).unwrap();

        let keys = list.next_keys(&mut None).unwrap();
        assert_eq!(keys.len(), 1);
        list.check(keys);
        assert!(server.join().unwrap().starts_with("GET /v2/orders/item/primed_flow "));

        let alerts: Vec<WatchAlert> = rx.try_iter().collect();
        assert_eq!(alerts.iter().map(|a| (a.player.as_str(), a.matched_price)).collect::<Vec<_>>(), [("Seller", 35), ("Buyer", 45)]);
        let saved = watchlist(&dir).list();
        assert_eq!(saved[0].last_best_price, Some(35));
        assert_eq!(saved[1].last_alerted_price, Some(45));
        assert!(saved[1].last_whisper.as_deref().unwrap().starts_with("/w Buyer Hi! I want to sell:"));

        // The same book again: inside the cooldown, so no second alert.
        list.apply(&list.list(), &json!({"sell": [order(35, 1, "Seller", "ingame")], "buy": []}), Utc::now());
        assert!(rx.try_recv().is_err());
        // An answer to a question that has since changed is dropped.
        let asked = list.list();
        list.update(asked[0].id, WatchPatch { target_price: Some(50), ..Default::default() }).unwrap();
        list.apply(&asked[..1], &json!({"sell": [order(2, 1, "Seller", "ingame")]}), Utc::now());
        assert!(rx.try_recv().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_manual_check_has_a_cooldown_and_needs_an_enabled_watch() {
        let dir = scratch("manual");
        let list = watchlist(&dir);
        assert!(list.check_now().is_err());
        list.add(new_watch("a", WatchSide::Buy)).unwrap();
        list.check_now().unwrap();
        assert!(list.check_now().unwrap_err().contains("try again in"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn watches_and_alerts_stay_small() {
        let (item, alert) = (std::mem::size_of::<WatchItem>(), std::mem::size_of::<WatchAlert>());
        assert!(item <= 184 && alert <= 184, "WatchItem = {item}, WatchAlert = {alert}");
    }

    #[test]
    fn hidden_orders_never_match_after_the_streamed_parse() {
        let body = r#"{"data":[
            {"type":"sell","platinum":1,"visible":false,"user":{"ingameName":"Hidden","status":"ingame"}},
            {"type":"sell","platinum":9,"visible":true,"user":{"ingameName":"Shown","status":"ingame"}}
        ]}"#;
        let (base, server) = crate::wfm::tests::answer_once(200, body);
        let book = Wfm::for_test(base).item_orders_uncapped("x", None, None).unwrap();
        server.join().unwrap();
        assert_eq!(best(&book, WatchSide::Buy, true), Some((9, "Shown".into())));
    }

    #[test]
    fn shutdown_wakes_an_idle_watcher() {
        let dir = scratch("shutdown");
        let list = watchlist(&dir);
        let thread = list.spawn();
        std::thread::sleep(Duration::from_millis(20));
        assert!(!thread.is_finished());
        list.shutdown();
        thread.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
