//! The decision rules. Given what is owned and what the market pays, decide what
//! is listed, at what price, what becomes ducats and what is kept, and say why.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::buyer::{BuyConfig, BuyLine};
use super::catalog::{Catalog, MarketItem};
use super::listing_key;
use super::market::{Book, MarketData, Sales};
use super::source::{Component, GameData, GameItem, Inventory};

/// The least platinum a prime part must fetch to be listed instead of being
/// handed to Baro for ducats, by how many ducats it is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DucatThresholds {
    /// Parts worth up to 25 ducats.
    pub low: u32,
    /// Parts worth up to 65 ducats.
    pub mid: u32,
    /// Everything above.
    pub high: u32,
}

impl Default for DucatThresholds {
    fn default() -> Self {
        Self { low: 6, mid: 8, high: 10 }
    }
}

impl DucatThresholds {
    fn for_part(self, ducats: Option<u32>) -> u32 {
        match ducats {
            Some(d) if d <= 25 => self.low,
            Some(d) if d <= 65 => self.mid,
            _ => self.high,
        }
    }
}

/// What the seller optimises for when it ranks and prices listings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Strategy {
    #[default]
    Balanced,
    /// Fast movers first, at the cheapest seller's price.
    FastCash,
    /// The dearest items first, to make the most of each daily trade.
    MaxPlatPerTrade,
}

/// What warframe.market shows while the player is on a mission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MissionStatusMode {
    /// Leave the status alone: "in game" for as long as Warframe runs.
    #[default]
    Off,
    Online,
    Invisible,
}

/// What goes on the clipboard by itself when an acceptable offer arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OfferAutoCopy {
    #[default]
    Off,
    Invite,
    Reply,
}

/// Daily quiet window (local clock, 0..=23) when sounds mute and/or WFM goes invisible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QuietHours {
    pub enabled: bool,
    pub start_hour: u8,
    pub end_hour: u8,
    pub mute_sounds: bool,
    pub go_invisible: bool,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self { enabled: false, start_hour: 2, end_hour: 9, mute_sounds: true, go_invisible: true }
    }
}

/// Whether `hour` (0..=23) falls inside `q`. End hour is exclusive; ranges may cross midnight.
pub fn is_quiet_hour(hour: u8, q: &QuietHours) -> bool {
    if !q.enabled || q.start_hour == q.end_hour || hour > 23 {
        return false;
    }
    if q.start_hour < q.end_hour {
        hour >= q.start_hour && hour < q.end_hour
    } else {
        hour >= q.start_hour || hour < q.end_hour
    }
}

/// Keeps the last trades of the day for items worth at least `min_price`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TradeReserve {
    pub enabled: bool,
    /// Active once this many trades, or fewer, are left today.
    pub reserve_trades: u32,
    pub min_price: u32,
}

impl Default for TradeReserve {
    fn default() -> Self {
        Self { enabled: false, reserve_trades: 5, min_price: 50 }
    }
}

/// The price floor that applies after `trades_today` trades, and whether the
/// trade reserve set it. Without a daily limit there is nothing to reserve, and
/// with no trades left there is nothing to protect.
pub fn effective_min_price(config: &Config, trades_today: u32) -> (u32, bool) {
    let reserve = config.trade_reserve;
    if reserve.enabled && config.daily_trades > 0 {
        let left = config.daily_trades.saturating_sub(trades_today);
        if left > 0 && left <= reserve.reserve_trades {
            return (config.min_price.max(reserve.min_price), true);
        }
    }
    (config.min_price, false)
}

/// No trade is left today. Never the case without a daily limit.
pub fn out_of_trades(config: &Config, trades_today: u32) -> bool {
    config.daily_trades > 0 && trades_today >= config.daily_trades
}

/// The buyer's settings after `trades_today` trades: switched off while the trade
/// reserve is active, so that a cheap purchase does not use up what it keeps, and
/// once no trade is left, when whoever answers an order could not be served.
pub fn effective_auto_buy(config: &Config, trades_today: u32) -> BuyConfig {
    let paused = effective_min_price(config, trades_today).1 || out_of_trades(config, trades_today);
    BuyConfig { enabled: config.auto_buy.enabled && !paused, ..config.auto_buy.clone() }
}

const MAX_BLOCKED_BUYERS: usize = 200;

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Listings kept open at once; the rest wait their turn.
    pub max_listings: usize,
    /// Below this an unranked mod, arcane or relic is not worth a trade.
    pub min_price: u32,
    /// Units per week an item must sell, so nothing sits unsold.
    pub min_weekly_sales: u32,
    /// Also sell the only copy of a mod or arcane.
    pub sell_singles: bool,
    /// Keep one set's worth of parts for primes that are at least half collected.
    pub keep_unbuilt_sets: bool,
    /// Trades per day the account may make (equals mastery rank). 0 = no limit.
    pub daily_trades: u32,
    /// Show "in game" on warframe.market while Warframe runs, invisible otherwise.
    pub auto_status: bool,
    /// Go live again by itself when the app starts.
    pub resume_on_start: bool,
    pub cycle_minutes: u64,
    /// Slugs the user locked: never listed, never sent to ducats.
    pub locked: Vec<String>,
    /// Extra margin a fresh listing of a rising item asks. 0 = off.
    pub rising_margin_pct: u32,
    /// Whisper offered for copying after a trade; `{player}` is replaced. Empty = off.
    pub thank_you_message: String,
    /// Put that whisper on the clipboard by itself. Never types into the game.
    pub auto_copy_thank_you: bool,
    pub ducat_thresholds: DucatThresholds,
    /// Closing the window hides it in the system tray and keeps selling.
    pub minimize_to_tray: bool,
    /// Play a sound for a new offer or a finished trade.
    pub sound_alerts: bool,
    /// Flash the taskbar button for a new offer while the window is not focused.
    pub flash_taskbar: bool,
    #[serde(default)]
    pub strategy: Strategy,
    #[serde(default)]
    pub mission_status_mode: MissionStatusMode,
    #[serde(default)]
    pub auto_copy_offer: OfferAutoCopy,
    /// Close the matching buy order on warframe.market after a purchase.
    #[serde(default = "yes")]
    pub auto_close_buy_orders: bool,
    /// Opening buy orders to resell at a profit.
    #[serde(default)]
    pub auto_buy: BuyConfig,
    /// Scheduled quiet hours (mute alerts / go invisible on WFM).
    #[serde(default)]
    pub quiet_hours: QuietHours,
    /// Players whose incoming whispers are silently suppressed.
    #[serde(default)]
    pub blocked_buyers: Vec<String>,
    /// Automatically block a player after this many lowball whispers (0 = badge only).
    #[serde(default)]
    pub auto_block_lowball_strikes: u8,
    #[serde(default)]
    pub trade_reserve: TradeReserve,
    /// Net platinum to reach per UTC day. 0 = no goal.
    #[serde(default)]
    pub daily_plat_goal: u32,
    /// Go invisible on warframe.market once the goal is reached.
    #[serde(default)]
    pub invisible_at_daily_goal: bool,
}

const THANK_YOU_MAX_CHARS: usize = 200;

/// A chat message is one line: line breaks and control characters become a space.
pub(crate) fn single_line(text: &str) -> String {
    text.split(|c: char| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_listings: 40,
            min_price: 5,
            min_weekly_sales: 20,
            sell_singles: false,
            keep_unbuilt_sets: true,
            daily_trades: 18,
            auto_status: true,
            resume_on_start: false,
            cycle_minutes: 10,
            locked: Vec::new(),
            rising_margin_pct: 15,
            thank_you_message: "Ty for the trade! Have a great day!".into(),
            auto_copy_thank_you: false,
            ducat_thresholds: DucatThresholds::default(),
            minimize_to_tray: false,
            sound_alerts: true,
            flash_taskbar: true,
            strategy: Strategy::Balanced,
            mission_status_mode: MissionStatusMode::Off,
            auto_copy_offer: OfferAutoCopy::Off,
            auto_close_buy_orders: true,
            auto_buy: BuyConfig::default(),
            quiet_hours: QuietHours::default(),
            blocked_buyers: Vec::new(),
            auto_block_lowball_strikes: 0,
            trade_reserve: TradeReserve::default(),
            daily_plat_goal: 0,
            invisible_at_daily_goal: false,
        }
    }
}

impl Config {
    /// Add `name` to the blocked players. A full list drops its oldest entry:
    /// `sanitized` cuts the end off, which would be the one just added.
    pub(super) fn block_buyer(&mut self, name: String) {
        let extra = (self.blocked_buyers.len() + 1).saturating_sub(MAX_BLOCKED_BUYERS);
        self.blocked_buyers.drain(..extra);
        self.blocked_buyers.push(name);
    }

    /// Bring values typed in the UI back into a range that is safe to run with.
    pub fn sanitized(mut self) -> Self {
        self.max_listings = self.max_listings.clamp(1, 100);
        self.min_price = self.min_price.clamp(1, 1000);
        self.min_weekly_sales = self.min_weekly_sales.min(10_000);
        // 0 means no limit, so there is no lower bound.
        self.daily_trades = self.daily_trades.min(100);
        self.cycle_minutes = self.cycle_minutes.clamp(5, 240);
        self.rising_margin_pct = self.rising_margin_pct.min(50);
        let t = &mut self.ducat_thresholds;
        for value in [&mut t.low, &mut t.mid, &mut t.high] {
            *value = (*value).clamp(1, 500);
        }
        let message: String = single_line(&self.thank_you_message).chars().take(THANK_YOU_MAX_CHARS).collect();
        self.thank_you_message = message.trim_end().to_string();
        let mut seen = HashSet::new();
        self.locked.retain_mut(|slug| {
            *slug = slug.trim().to_string();
            !slug.is_empty() && seen.insert(slug.clone())
        });
        self.locked.shrink_to_fit();
        self.auto_buy = self.auto_buy.sanitized();
        self.quiet_hours.start_hour = self.quiet_hours.start_hour.min(23);
        self.quiet_hours.end_hour = self.quiet_hours.end_hour.min(23);
        self.auto_block_lowball_strikes = self.auto_block_lowball_strikes.min(10);
        self.trade_reserve.reserve_trades = self.trade_reserve.reserve_trades.clamp(1, 20);
        self.trade_reserve.min_price = self.trade_reserve.min_price.clamp(10, 5000);
        self.daily_plat_goal = self.daily_plat_goal.min(50_000);
        let mut seen_buyers = HashSet::new();
        self.blocked_buyers.retain_mut(|name| {
            *name = single_line(name);
            let key = name.to_lowercase();
            !key.is_empty() && seen_buyers.insert(key)
        });
        self.blocked_buyers.truncate(MAX_BLOCKED_BUYERS);
        self.blocked_buyers.shrink_to_fit();
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Set,
    PrimePart,
    Mod,
    Arcane,
    Relic,
    Riven,
    Other,
}

/// A price that moved this many percent, up or down, is a trend.
const TREND_PCT: f64 = 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Trend {
    Falling,
    #[default]
    Stable,
    Rising,
}

impl Trend {
    pub fn of(trend_pct: f64) -> Self {
        if trend_pct >= TREND_PCT {
            Trend::Rising
        } else if trend_pct <= -TREND_PCT {
            Trend::Falling
        } else {
            Trend::Stable
        }
    }
}

/// One thing in the inventory that warframe.market can trade.
#[derive(Clone, Debug)]
pub struct Holding<'a> {
    /// Listing key, built once.
    pub key: String,
    pub item: &'a MarketItem,
    pub kind: Kind,
    pub rank: Option<u32>,
    pub subtype: Option<String>,
    /// Copies that could be sold: unranked, and not part of a built weapon.
    pub free: i64,
    pub keep: i64,
    pub keep_reason: String,
    pub ducats: Option<u32>,
}

impl Holding<'_> {
    fn spare(&self) -> i64 {
        (self.free - self.keep).max(0)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Buyer {
    pub user: String,
    pub price: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SellLine {
    pub key: String,
    pub item_id: String,
    pub slug: String,
    pub name: String,
    pub kind: Kind,
    pub rank: Option<u32>,
    pub subtype: Option<String>,
    pub bulk: bool,
    pub quantity: u32,
    pub price: u32,
    /// What it really sells for, from completed trades.
    pub value: f64,
    pub weekly: f64,
    pub trend_pct: f64,
    pub trend: Trend,
    /// What the trend did to this line, for the UI.
    pub margin_note: Option<String>,
    pub reason: String,
    /// Someone in game is already paying (almost) this price.
    pub buyer: Option<Buyer>,
    #[serde(skip)]
    pub score: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DucatLine {
    pub slug: String,
    pub name: String,
    pub quantity: u32,
    pub ducats: u32,
    /// What one copy fetches in platinum, if known.
    pub plat_value: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepLine {
    pub slug: String,
    pub name: String,
    pub quantity: u32,
    pub reason: String,
}

/// A prime set that is one kind of part short of being worth more than its pieces.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NearSetLine {
    pub set_slug: String,
    pub set_name: String,
    pub missing_slug: String,
    pub missing_name: String,
    pub missing_qty: u32,
    /// Copies, not kinds: 3 of 4.
    pub owned_parts: u32,
    pub total_parts: u32,
    pub set_value: f64,
    pub missing_cost: f64,
    /// What the parts already held would fetch one by one.
    pub owned_value: f64,
    pub net_profit: f64,
    /// Already built or mastered, so completing it is purely for selling.
    pub built: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub created_at: DateTime<Utc>,
    pub inventory_at: DateTime<Utc>,
    pub sell: Vec<SellLine>,
    /// Worth selling, but beyond `max_listings`.
    pub waiting: Vec<SellLine>,
    pub ducats: Vec<DucatLine>,
    pub kept: Vec<KeepLine>,
    /// Listings we could not price this time; existing ones are left alone.
    pub unknown: HashSet<String>,
    pub notes: Vec<String>,
    #[serde(default)]
    pub near_sets: Vec<NearSetLine>,
    /// Buy orders worth having. Filled in by the engine from `buyer::plan_buys`.
    #[serde(default)]
    pub buy: Vec<BuyLine>,
}

/// What the planner needs to know about the listings already open.
#[derive(Clone, Copy, Debug, Default)]
pub struct Listed {
    pub hours: f64,
    /// Hours since the price was last lowered; `None` if it never was.
    pub hours_since_reprice: Option<f64>,
    /// What the listing asks right now.
    pub current_price: Option<u32>,
}

pub struct SetRecipe {
    pub product: String,
    pub name: String,
    pub built: bool,
    /// (unique name, copies needed); each name once, copies above 0.
    pub parts: Vec<(String, i64)>,
}

const SET_CATEGORIES: [&str; 6] = ["Warframes", "Primary", "Secondary", "Melee", "Companions", "Archwing"];

fn is_built(product: &str, inv: &Inventory, game: &GameData) -> bool {
    game.mastered.contains(product)
        || inv.items.get(product).is_some_and(|o| o.amount > 0 || o.mastery_rank.unwrap_or(0) > 0)
}

/// Every prime that is sold as a set, with its tradable parts.
pub fn prime_sets(inv: &Inventory, game: &GameData, catalog: &Catalog) -> Vec<SetRecipe> {
    let mut sets = prime_recipes(&game.items, &game.recipes, catalog);
    for set in &mut sets {
        set.built = is_built(&set.product, inv, game);
    }
    sets
}

/// `prime_sets` without an account: nothing counts as built.
pub(super) fn prime_recipes(
    items: &HashMap<String, GameItem>,
    recipes: &HashMap<String, Vec<Component>>,
    catalog: &Catalog,
) -> Vec<SetRecipe> {
    fn walk(c: &Component, times: i64, catalog: &Catalog, out: &mut Vec<(String, i64)>) {
        if catalog.by_ref(&c.unique_name).is_some() {
            // A recipe may name one part twice: each part is listed once, with
            // the total it needs.
            let need = c.count * times;
            match out.iter_mut().find(|p| p.0.as_str() == &*c.unique_name) {
                Some(part) => part.1 += need,
                None if need > 0 => out.push((c.unique_name.to_string(), need)),
                None => {}
            }
            return;
        }
        for child in c.components.iter().filter(|d| d.name.contains("Prime")) {
            walk(child, times * c.count, catalog, out);
        }
    }
    let mut sets: Vec<SetRecipe> = recipes
        .iter()
        .filter_map(|(product, components)| {
            let item = items.get(product)?;
            if !item.name.contains("Prime") || !SET_CATEGORIES.contains(&item.category.as_str()) {
                return None;
            }
            let mut parts = Vec::new();
            for c in components.iter().filter(|c| c.name.contains("Prime")) {
                walk(c, 1, catalog, &mut parts);
            }
            (!parts.is_empty()).then(|| SetRecipe {
                product: product.clone(),
                name: item.name.clone(),
                built: false,
                parts,
            })
        })
        .collect();
    sets.sort_by(|a, b| a.name.cmp(&b.name));
    sets
}

/// Everything tradable in the inventory, with how much of it must stay.
/// Returns holdings by game unique name.
pub fn holdings<'a>(
    inv: &Inventory,
    game: &GameData,
    catalog: &'a Catalog,
    sets: &[SetRecipe],
    cfg: &Config,
) -> HashMap<String, Holding<'a>> {
    let owned = |u: &str| inv.items.get(u).map_or(0, |o| o.amount);

    // How many of each prime part the unbuilt sets still need.
    let mut part_keep: HashMap<&str, (i64, String)> = HashMap::new();
    for set in sets {
        let total: i64 = set.parts.iter().map(|p| p.1).sum();
        let have: i64 = set.parts.iter().map(|p| p.1.min(owned(&p.0))).sum();
        let saving = cfg.keep_unbuilt_sets && !set.built && have * 2 >= total;
        for (part, count) in &set.parts {
            let entry = part_keep.entry(part).or_insert((0, String::new()));
            if saving && *count > entry.0 {
                *entry = (*count, format!("{} için saklanıyor ({have}/{total} parça)", set.name));
            }
        }
    }
    // The same for ordinary weapon parts: keep them while the weapon is unbuilt.
    let mut other_keep: HashMap<&str, (i64, String)> = HashMap::new();
    for (product, components) in &game.recipes {
        let name = game.items.get(product).map(|i| i.name.as_str()).unwrap_or("?");
        let built = is_built(product, inv, game);
        for c in components {
            let entry = other_keep.entry(&c.unique_name).or_insert((0, String::new()));
            if !built && c.count > entry.0 {
                *entry = (c.count, format!("{name} henüz yapılmadı"));
            }
        }
    }

    let mut out = HashMap::new();
    for (unique, own) in &inv.items {
        if own.amount <= 0 {
            continue;
        }
        let known = game.items.get(unique);
        let name = known.map(|i| i.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&own.name);
        let Some((item, subtype)) = catalog.resolve(unique, name) else { continue };
        // Built frames and weapons resolve to their "Set" listing, leveled gear cannot
        // be traded, and the last three need details the inventory does not give.
        if item.has_tag("set")
            || own.mastery_rank.unwrap_or(0) > 0
            || item.has_tag("fish")
            || item.has_tag("imprint")
            || item.has_stars
            || (item.has_subtypes && subtype.is_none())
        {
            continue;
        }
        let is_mod = item.max_rank.is_some() || item.has_tag("mod") || item.has_tag("arcane_enhancement");
        let rank = item.max_rank.map(|_| 0);
        let mut h = Holding {
            key: listing_key(&item.slug, rank, subtype.as_deref()),
            item,
            kind: Kind::Other,
            rank,
            subtype,
            free: own.amount,
            keep: 0,
            keep_reason: String::new(),
            ducats: None,
        };
        if item.slug.contains("riven_mod") {
            h.kind = Kind::Riven;
            h.free = own.unranked();
        } else if item.ducats.is_some() && item.has_tag("prime") {
            h.kind = Kind::PrimePart;
            // The two sources disagree on a few parts; plan with the lower value.
            h.ducats = item.ducats.map(|d| known.and_then(|k| k.ducats).map_or(d, |k| k.min(d)));
            (h.keep, h.keep_reason) =
                part_keep.get(unique.as_str()).cloned().unwrap_or((1, "hangi sete ait olduğu bilinmiyor".into()));
        } else if item.has_tag("relic") {
            h.kind = Kind::Relic;
        } else if is_mod {
            h.kind = if item.has_tag("arcane_enhancement") { Kind::Arcane } else { Kind::Mod };
            h.free = own.unranked();
            if item.has_tag("requiem") || is_requiem(name) {
                (h.keep, h.keep_reason) = (h.free, "Requiem modu (Lich için lazım)".into());
            } else if h.free == own.amount {
                (h.keep, h.keep_reason) = (1, "kendi kullanımın için 1 kopya".into());
            }
        } else if known.is_some_and(|k| k.masterable) {
            if !game.mastered.contains(unique) {
                (h.keep, h.keep_reason) = (1, "henüz ustalaşmadın".into());
            }
        } else if let Some((keep, why)) = other_keep.get(unique.as_str()) {
            (h.keep, h.keep_reason) = (*keep, why.clone());
        }
        out.insert(unique.clone(), h);
    }
    out
}

fn is_requiem(name: &str) -> bool {
    ["Fass", "Jahu", "Khra", "Lohk", "Netra", "Oull", "Ris", "Vome", "Xata"].contains(&name)
}

/// Is a prime part worth listing at this price, or better as ducats?
pub fn beats_ducats_with(price: u32, ducats: Option<u32>, t: DucatThresholds) -> bool {
    price >= t.for_part(ducats)
}

/// `beats_ducats_with` at the default thresholds.
pub fn beats_ducats(price: u32, ducats: Option<u32>) -> bool {
    beats_ducats_with(price, ducats, DucatThresholds::default())
}

/// The middle of the three cheapest asks.
fn typical_ask(book: &Book) -> Option<f64> {
    let top = &book.asks[..book.asks.len().min(3)];
    top.get(top.len() / 2).copied()
}

/// A rising item that sells well first tries for more than `base`, the ordinary
/// price. `None` when that does not apply or would not raise it. From 48 hours
/// unsold on, the ordinary price and its discounts take over again.
pub fn rising_price(base: u32, sales: Sales, book: &Book, listed: Option<Listed>, margin_pct: u32) -> Option<u32> {
    let fresh = listed.is_none_or(|l| l.hours < 48.0);
    if margin_pct == 0 || !fresh || sales.weekly < 10.0 || Trend::of(sales.trend_pct) != Trend::Rising {
        return None;
    }
    let margin = f64::from(margin_pct) / 100.0;
    let target = sales.value * (1.0 + margin);
    let ceiling = sales.value * (1.2 + margin).min(1.8);
    let raised = typical_ask(book).map_or(target, |ask| ask.max(target)).min(ceiling);
    // Rounding must not step over the ceiling; the nudge absorbs float noise.
    let price = raised.round().min((ceiling + 1e-9).floor()) as u32;
    let out = (price > base).then_some(price);
    // ensures: a raise is above `base` and never above the ceiling.
    debug_assert!(out.is_none_or(|p| p > base && f64::from(p) <= ceiling + 1e-9), "rising_price: {out:?}");
    out
}

/// The price to list at: next to the cheapest serious sellers, never far above
/// what buyers really pay, never below 60 % of it. An old listing gets cheaper,
/// but undercuts the cheapest seller only if its price was not lowered in the
/// last 24 hours, so two bots cannot race each other to the floor. Until then a
/// lowered price is also not raised back to the cheapest seller's.
pub fn list_price(sales: Sales, book: &Book, listed: Option<Listed>) -> u32 {
    let value = sales.value;
    let liquid = sales.weekly >= 10.0;
    let (Some(&cheapest), Some(typical_ask)) = (book.asks.first(), typical_ask(book)) else {
        return if liquid { value.round().max(1.0) as u32 } else { 0 };
    };
    let mut price = if !liquid {
        typical_ask.min(value)
    } else if typical_ask >= 0.6 * value {
        typical_ask.min(1.2 * value)
    } else {
        typical_ask
    };
    let hours = listed.map_or(0.0, |l| l.hours);
    let may_undercut = listed.and_then(|l| l.hours_since_reprice).is_none_or(|h| h >= 24.0);
    if hours >= 96.0 && may_undercut {
        price = price.min(cheapest - 1.0);
    } else if hours >= 96.0 {
        price = price.min(cheapest);
        // Keep the cut: going back up to the rival would only flip-flop.
        if let Some(current) = listed.and_then(|l| l.current_price) {
            price = price.min(f64::from(current));
        }
    } else if hours >= 48.0 {
        price = price.min(cheapest);
    }
    price = price.max(0.6 * value);
    // Somebody already bids more than that: take their price.
    if let Some(bid) = book.bids.first().filter(|b| liquid && b.price <= 1.5 * value) {
        price = price.max(bid.price);
    }
    price.round().max(1.0) as u32
}

/// `list_price`, except that the discounts for age stop at `floor`, the least
/// this item is listed for. Otherwise a discount would remove the listing, and
/// the next round would open it afresh at the full price, again and again. A
/// market that is below the floor without any discount still drops the item.
pub(super) fn floored_list_price(sales: Sales, book: &Book, listed: Option<Listed>, floor: u32) -> u32 {
    let price = list_price(sales, book, listed);
    let out = if price < floor && list_price(sales, book, None) >= floor {
        floor
    } else {
        price
    };
    // ensures: an age discount alone never takes a listing under the floor.
    debug_assert!(list_price(sales, book, None) < floor || out >= floor, "floored_list_price: {out} < {floor}");
    out
}

/// The fast-cash price: down to the cheapest seller, or up to a buyer who bids
/// more, but never under `floor` or 60 % of the sale value and never above `base`.
pub(super) fn fast_cash_price(base: u32, sales: Sales, book: &Book, floor: u32) -> u32 {
    let Some(&cheapest) = book.asks.first() else { return base };
    // The nudge absorbs float noise, so that 0.6 * 20 stays 12.
    let least = floor.max((0.6 * sales.value - 1e-9).ceil() as u32);
    let bid = book
        .bids
        .first()
        .filter(|b| sales.weekly >= 10.0 && b.price <= 1.5 * sales.value)
        .map_or(0, |b| b.price.round() as u32);
    let out = base.min((cheapest.round() as u32).max(bid).max(least));
    // ensures: never above `base`; never under the floor or 60 % unless `base` is.
    debug_assert!(out <= base && out >= floor.min(base) && out >= least.min(base), "fast_cash_price: {out}");
    out
}

struct Candidate<'a> {
    key: String,
    item: &'a MarketItem,
    kind: Kind,
    rank: Option<u32>,
    subtype: Option<String>,
    quantity: i64,
    ducats: Option<u32>,
    sales: Sales,
    reason: String,
}

impl Candidate<'_> {
    /// Expected platinum in the near future: a big stack of a slow item is worth
    /// less than its size suggests.
    fn score(&self, price: f64, strategy: Strategy) -> f64 {
        let weekly = self.sales.weekly;
        let quantity = self.quantity as f64;
        match strategy {
            Strategy::Balanced => price * quantity.min((weekly / 20.0).max(1.0)),
            Strategy::FastCash => price * quantity.min((weekly / 10.0).max(1.0)) * (1.0 + (weekly / 100.0).min(1.5)),
            Strategy::MaxPlatPerTrade => price * price.sqrt(),
        }
    }
}

pub struct Inputs<'a> {
    pub inventory: &'a Inventory,
    pub game: &'a GameData,
    pub catalog: &'a Catalog,
    pub config: &'a Config,
    /// Listings this app already has open, by key.
    pub listed: &'a HashMap<String, Listed>,
    /// Copies sold since FrameForge last updated the inventory, by key.
    pub sold: &'a HashMap<String, i64>,
    /// Trades already made this UTC day.
    pub trades_today: u32,
}

pub fn plan(input: &Inputs, market: &mut dyn MarketData, now: DateTime<Utc>) -> Plan {
    let cfg = input.config;
    let (min_price, reserve_active) = effective_min_price(cfg, input.trades_today);
    let sets = prime_sets(input.inventory, input.game, input.catalog);
    let mut held = holdings(input.inventory, input.game, input.catalog, &sets, cfg);
    if !input.sold.is_empty() {
        // Several game items can be one market item, found by its name: a sold
        // copy comes off one of them, not off each.
        let mut left: HashMap<&str, i64> = input.sold.iter().map(|(k, n)| (k.as_str(), *n)).collect();
        let mut stock: Vec<(&String, &mut Holding)> = held.iter_mut().collect();
        stock.sort_by(|a, b| a.0.cmp(b.0));
        for (_, h) in stock {
            if let Some(n) = left.get_mut(h.key.as_str()) {
                let taken = (*n).min(h.free).max(0);
                h.free -= taken;
                *n -= taken;
            }
        }
    }
    let locked: HashSet<&str> = cfg.locked.iter().map(String::as_str).collect();
    let mut unknown = HashSet::new();
    let mut failures: Vec<String> = Vec::new();
    let mut candidates: Vec<Candidate> = Vec::new();
    // Parts already spoken for by a set listing.
    let mut used: HashMap<&str, i64> = HashMap::new();

    // 1. Sale values of the prime parts, needed for the set-or-parts decision.
    let mut part_sales: HashMap<&str, Sales> = HashMap::new();
    let mut parts: Vec<&String> =
        held.iter().filter(|(_, h)| h.kind == Kind::PrimePart && h.spare() > 0).map(|(u, _)| u).collect();
    parts.sort();
    for unique in parts {
        let h = &held[unique];
        // Clearly worth more as ducats: no need to ask warframe.market about it.
        // A lowered threshold lowers this cut-off too.
        let hopeless = (f64::from(cfg.ducat_thresholds.for_part(h.ducats)) * 2.0 / 3.0).min(4.0);
        if market.quick(h.item, None, None).is_some_and(|q| q.median < hopeless) {
            continue;
        }
        match market.sales(h.item, None, None) {
            Ok(Some(s)) => {
                part_sales.insert(unique, s);
            }
            Ok(None) => {}
            Err(e) => {
                unknown.insert(h.key.clone());
                failures.push(e);
            }
        }
    }

    // 2. Complete spare sets that beat selling the parts one by one.
    for set in &sets {
        let Some(item) = input.catalog.by_ref(&set.product).filter(|i| i.has_tag("set")) else { continue };
        if locked.contains(item.slug.as_str()) {
            continue;
        }
        let count = set
            .parts
            .iter()
            .map(|(p, n)| {
                let spare = held.get(p).filter(|h| !locked.contains(h.item.slug.as_str())).map_or(0, Holding::spare);
                (spare - used.get(p.as_str()).copied().unwrap_or(0)) / n
            })
            .min()
            .unwrap_or(0);
        if count < 1 {
            continue;
        }
        let key = listing_key(&item.slug, None, None);
        let open = input.listed.contains_key(&key);
        // A part that could not be priced keeps its open listing this round, so
        // its copies must not be promised to a new set as well.
        let promised = |p: &String| held.get(p).is_some_and(|h| unknown.contains(&h.key) && input.listed.contains_key(&h.key));
        if !open && set.parts.iter().any(|(p, _)| promised(p)) {
            continue;
        }
        let as_parts: f64 = set
            .parts
            .iter()
            .filter_map(|(p, n)| {
                let s = part_sales.get(p.as_str())?;
                beats_ducats_with(s.value.round() as u32, held[p].ducats, cfg.ducat_thresholds).then_some(s.value * *n as f64)
            })
            .sum();
        match market.sales(item, None, None) {
            // A set under the user's own minimum is never listed: its parts must
            // not be reserved for it, or neither would be sold.
            Ok(Some(s)) if s.value >= (f64::from(cfg.min_price) * 0.8).max(10.0) && s.value >= 0.85 * as_parts => {
                for (p, n) in &set.parts {
                    *used.entry(p.as_str()).or_insert(0) += n * count;
                }
                candidates.push(Candidate {
                    key,
                    item,
                    kind: Kind::Set,
                    rank: None,
                    subtype: None,
                    quantity: count,
                    ducats: None,
                    sales: s,
                    reason: if as_parts > 0.0 {
                        format!("set olarak {:.0}p, parça parça {as_parts:.0}p", s.value)
                    } else {
                        format!("set olarak {:.0}p, parçaları tek tek para etmiyor", s.value)
                    },
                });
            }
            Ok(_) => {}
            Err(e) => {
                // An open set listing stays as it is, and so do its parts.
                if open {
                    for (p, n) in &set.parts {
                        *used.entry(p.as_str()).or_insert(0) += n * count;
                    }
                }
                unknown.insert(key);
                failures.push(e);
            }
        }
    }

    // 3. Everything else that has spare copies and a real market.
    let mut ordered: Vec<&String> = held.keys().collect();
    ordered.sort();
    for unique in ordered {
        let h = &held[unique];
        let mut quantity = h.spare() - used.get(unique.as_str()).copied().unwrap_or(0);
        let mut reason = match h.kind {
            Kind::PrimePart => "seti tamam ya da toplanmıyor, fazlalık",
            Kind::Riven => "kapalı riven",
            Kind::Relic => "fazla relic",
            _ if h.keep == 0 => "sende yükseltilmiş kopyası ya da ustalığı var",
            _ => "fazla kopya",
        }
        .to_string();
        if quantity <= 0 && cfg.sell_singles && h.free == 1 && matches!(h.kind, Kind::Mod | Kind::Arcane) && !is_requiem(&h.item.name) && !h.item.has_tag("requiem") {
            quantity = 1;
            reason = "tek kopya (ayarlardan izin verdin)".into();
        }
        if quantity <= 0 || locked.contains(h.item.slug.as_str()) {
            continue;
        }
        let subtype = h.subtype.as_deref();
        let sales = if h.kind == Kind::PrimePart {
            part_sales.get(unique.as_str()).copied()
        } else {
            let floor = f64::from(min_price) * 0.7;
            if market.quick(h.item, h.rank, subtype).is_none_or(|q| q.median < floor) {
                continue;
            }
            match market.sales(h.item, h.rank, subtype) {
                Ok(s) => s.filter(|s| s.weekly >= f64::from(cfg.min_weekly_sales)),
                Err(e) => {
                    unknown.insert(h.key.clone());
                    failures.push(e);
                    None
                }
            }
        };
        let Some(sales) = sales else { continue };
        let worth = match h.kind {
            // Leave room for asks that sit above the sale value.
            Kind::PrimePart => beats_ducats_with((sales.value * 1.2).round() as u32, h.ducats, cfg.ducat_thresholds),
            _ => sales.value >= f64::from(min_price) * 0.8,
        };
        if worth {
            // The same market item under another game name: one listing for both.
            if let Some(same) = candidates.iter_mut().find(|c| c.key == h.key) {
                same.quantity += quantity;
                continue;
            }
            candidates.push(Candidate {
                key: h.key.clone(),
                item: h.item,
                kind: h.kind,
                rank: h.rank,
                subtype: h.subtype.clone(),
                quantity,
                ducats: h.ducats,
                sales,
                reason,
            });
        }
    }

    // 4. Price the most promising ones against the live order book. Open listings
    //    get a bonus so two similar items do not keep swapping places.
    let bonus = |key: &str| if input.listed.contains_key(key) { 1.25 } else { 1.0 };
    candidates.sort_by(|a, b| {
        let score = |c: &Candidate| c.score(c.sales.value, cfg.strategy) * bonus(&c.key);
        score(b).total_cmp(&score(a)).then_with(|| a.item.slug.cmp(&b.item.slug))
    });
    let mut lines: Vec<SellLine> = Vec::new();
    // Prime parts only the trade reserve keeps off the site today. They are worth
    // selling tomorrow, so they must not be suggested for ducats.
    let mut reserved: HashSet<&str> = HashSet::new();
    for c in &candidates {
        let key = &c.key;
        // Items far down the queue are shown with their sale value; asking for
        // their order book would only cost requests.
        let priced = lines.len() < cfg.max_listings + 15 || input.listed.contains_key(key);
        let book = if priced {
            match market.book(c.item, c.rank, c.subtype.as_deref()) {
                Ok(b) => Some(b),
                Err(e) => {
                    unknown.insert(key.clone());
                    failures.push(e);
                    continue;
                }
            }
        } else {
            None
        };
        let listed = input.listed.get(key).copied();
        // The least this item is listed for.
        let ducat_floor = cfg.ducat_thresholds.for_part(c.ducats);
        let floor = match c.kind {
            Kind::PrimePart if reserve_active => ducat_floor.max(min_price),
            Kind::PrimePart => ducat_floor,
            _ => min_price,
        };
        let base = match &book {
            Some(b) => floored_list_price(c.sales, b, listed, floor),
            None => c.sales.value.round() as u32,
        };
        // Judged without the margin: an item that only qualified thanks to it
        // would be removed after 48 hours and then listed afresh, again and again.
        if base < floor {
            let usual = |b| floored_list_price(c.sales, b, listed, ducat_floor);
            if reserve_active && c.kind == Kind::PrimePart && book.as_ref().map_or(base, usual) >= ducat_floor {
                reserved.insert(key);
            }
            continue;
        }
        let raised = book.as_ref().and_then(|b| rising_price(base, c.sales, b, listed, cfg.rising_margin_pct));
        let price = match (&book, raised) {
            (_, Some(raised)) => raised,
            (Some(b), None) if cfg.strategy == Strategy::FastCash => fast_cash_price(base, c.sales, b, floor),
            _ => base,
        };
        let trend = Trend::of(c.sales.trend_pct);
        let margin_note = match trend {
            Trend::Rising if raised.is_some() => Some(format!("Yükseliş (+{:.0}%) · yüksek marj", c.sales.trend_pct)),
            Trend::Falling => Some(format!("Düşüş ({:.0}%)", c.sales.trend_pct)),
            _ => None,
        };
        let buyer = book
            .as_ref()
            .and_then(|b| b.bids.iter().find(|b| b.in_game))
            .filter(|b| b.price >= 0.9 * f64::from(price))
            .map(|b| Buyer { user: b.user.clone(), price: b.price.round() as u32 });
        lines.push(SellLine {
            score: c.score(f64::from(price), cfg.strategy) * bonus(key),
            key: key.clone(),
            item_id: c.item.id.clone(),
            slug: c.item.slug.clone(),
            name: c.item.name.clone(),
            kind: c.kind,
            rank: c.rank,
            subtype: c.subtype.clone(),
            bulk: c.item.bulk,
            quantity: c.quantity.clamp(0, 9999) as u32,
            price,
            value: (c.sales.value * 10.0).round() / 10.0,
            weekly: c.sales.weekly,
            trend_pct: c.sales.trend_pct,
            trend,
            margin_note,
            reason: c.reason.clone(),
            buyer,
        });
    }
    lines.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
    let waiting = lines.split_off(lines.len().min(cfg.max_listings));

    // 5. Spare prime parts that nobody pays enough platinum for become ducats.
    let selling: HashSet<&str> = lines.iter().chain(&waiting).map(|l| l.key.as_str()).collect();
    let mut ducats: Vec<DucatLine> = held
        .iter()
        .filter(|(_, h)| h.kind == Kind::PrimePart && !locked.contains(h.item.slug.as_str()))
        .filter(|(_, h)| !selling.contains(h.key.as_str()) && !unknown.contains(&h.key))
        .filter(|(_, h)| !reserved.contains(h.key.as_str()))
        .filter_map(|(unique, h)| {
            let quantity = h.spare() - used.get(unique.as_str()).copied().unwrap_or(0);
            let plat = part_sales
                .get(unique.as_str())
                .map(|s| s.value)
                .or_else(|| market.quick(h.item, None, None).map(|q| q.median));
            (quantity > 0).then(|| DucatLine {
                slug: h.item.slug.clone(),
                name: h.item.name.clone(),
                quantity: quantity as u32,
                ducats: h.ducats.unwrap_or(0),
                plat_value: plat.map(|v| (v * 10.0).round() / 10.0),
            })
        })
        .collect();
    ducats.sort_by(|a, b| (b.ducats * b.quantity).cmp(&(a.ducats * a.quantity)).then_with(|| a.name.cmp(&b.name)));

    let mut kept: Vec<KeepLine> = held
        .values()
        .filter_map(|h| {
            let (quantity, reason) = if locked.contains(h.item.slug.as_str()) {
                (h.free, "sen kilitledin".to_string())
            } else if h.kind == Kind::PrimePart {
                (h.keep.min(h.free), h.keep_reason.clone())
            } else {
                return None;
            };
            (quantity > 0).then(|| KeepLine {
                slug: h.item.slug.clone(),
                name: h.item.name.clone(),
                quantity: quantity as u32,
                reason,
            })
        })
        .collect();
    kept.sort_by(|a, b| a.reason.cmp(&b.reason).then_with(|| a.name.cmp(&b.name)));

    let near_sets = near_sets(&sets, input.catalog, &held, &used, &locked, &part_sales, market);

    let mut notes = Vec::new();
    if reserve_active {
        let left = cfg.daily_trades.saturating_sub(input.trades_today);
        notes.push(format!("Son {left} takas hakkı kaldı: yalnızca ≥{min_price}p ilanlar açık tutuluyor."));
        // `effective_auto_buy` is what switches the buyer off.
        if cfg.auto_buy.enabled {
            notes.push("Son takas koruması aktif: otomatik alım emirleri duraklatıldı.".into());
        }
    } else if cfg.auto_buy.enabled && out_of_trades(cfg, input.trades_today) {
        notes.push("Bugünkü takas hakkın doldu: otomatik alım emirleri yenilenene kadar duraklatıldı.".into());
    }
    if let Some(first) = failures.first() {
        notes.push(format!("{} eşyanın fiyatı alınamadı, bu turda onlara dokunulmadı. İlk hata: {first}", failures.len()));
    }
    Plan { created_at: now, inventory_at: input.inventory.saved_at, sell: lines, waiting, ducats, kept, unknown, notes, near_sets, buy: Vec::new() }
}

const MAX_NEAR_SETS: usize = 15;

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// Sets short of one kind of part (one or two copies of it) that would pay to
/// complete. Judged from `part_sales` and the price mirror only, so it costs no
/// request. Copies promised to a set listing do not count as held.
fn near_sets(
    sets: &[SetRecipe],
    catalog: &Catalog,
    held: &HashMap<String, Holding>,
    used: &HashMap<&str, i64>,
    locked: &HashSet<&str>,
    part_sales: &HashMap<&str, Sales>,
    market: &dyn MarketData,
) -> Vec<NearSetLine> {
    let quick = |item: &MarketItem| market.quick(item, None, None).map(|q| q.median);
    let mut out: Vec<NearSetLine> = sets
        .iter()
        .filter_map(|set| {
            let item = catalog.by_ref(&set.product).filter(|i| i.has_tag("set"))?;
            if locked.contains(item.slug.as_str()) {
                return None;
            }
            let (mut owned_parts, mut total_parts, mut owned_value) = (0, 0, 0.0);
            let mut missing = None;
            for (part, need) in &set.parts {
                let (part, need) = (part.as_str(), *need);
                let holding = held.get(part);
                let free = holding.map_or(0, |h| h.free) - used.get(part).copied().unwrap_or(0);
                let have = free.clamp(0, need);
                owned_parts += have;
                total_parts += need;
                if have > 0 {
                    // `have > 0` means there is a holding. A locked part is not
                    // for selling, inside a set or out of it.
                    let h = holding?;
                    if locked.contains(h.item.slug.as_str()) {
                        return None;
                    }
                    let value = part_sales.get(part).map(|s| s.value).or_else(|| quick(h.item))?;
                    owned_value += value * have as f64;
                }
                if have < need && missing.replace((part, need - have)).is_some() {
                    return None;
                }
            }
            let (part, missing_qty) = missing?;
            if missing_qty > 2 || owned_parts < 2 {
                return None;
            }
            // A built weapon that another set consumes is not a part to buy.
            let part = catalog.by_ref(part).filter(|p| !p.has_tag("set"))?;
            let set_value = quick(item)?;
            let missing_cost = quick(part)? * missing_qty as f64;
            let net_profit = round1(set_value - owned_value - missing_cost);
            (set_value >= 15.0 && net_profit >= 5.0).then(|| NearSetLine {
                set_slug: item.slug.clone(),
                set_name: item.name.clone(),
                missing_slug: part.slug.clone(),
                missing_name: part.name.clone(),
                missing_qty: missing_qty as u32,
                owned_parts: owned_parts as u32,
                total_parts: total_parts as u32,
                set_value: round1(set_value),
                missing_cost: round1(missing_cost),
                owned_value: round1(owned_value),
                net_profit,
                built: set.built,
            })
        })
        .collect();
    out.sort_by(|a, b| b.net_profit.total_cmp(&a.net_profit).then_with(|| a.set_slug.cmp(&b.set_slug)));
    out.truncate(MAX_NEAR_SETS);
    out.shrink_to_fit();
    out
}

#[cfg(test)]
#[path = "planner_tests.rs"]
mod tests;
