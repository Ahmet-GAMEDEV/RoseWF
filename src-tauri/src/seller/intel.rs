//! Market research, a farm guide from DE's drop tables and riven prices.
//! Public data and FrameForge's cache files only; nothing here lists or sells.
//!
//! Loading ([`load`]) is separate from the pure analysis ([`build_report`]).
//! Price files are read one at a time, straight into per-item sums.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::de::{DeserializeOwned, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use super::catalog::{lenient, split_relic_name, Catalog, MarketItem};
use super::endo_vosfor_data::{
    calc_pack_ev, copies_needed, credit_cost, dissolve_endo, drop_chances, endo_cost, pack_rarity, vosfor_value, Drop, Rarity, PACKS,
};
use super::market::load_market_items;
use super::planner::prime_recipes;
use super::source::{load_inventory, load_owned_rivens, Component, GameData, GameItem, OwnedItem, OwnedRiven, RivenStatEntry};
use super::syndicate_data::{slug_key, SyndicateKind, SYNDICATE_OFFERS};
use crate::paths;
use crate::wfm::Wfm;

const HISTORY_KEEP_DAYS: i64 = 35;
const DROPS_TTL: Duration = Duration::from_secs(24 * 3600);
const WEEKLY_TTL: Duration = Duration::from_secs(24 * 3600);
const MIRROR_TTL: Duration = Duration::from_secs(6 * 3600);
const BARO_TTL: Duration = Duration::from_secs(15 * 60);
const VARZIA_TTL: Duration = Duration::from_secs(30 * 60);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// This many failures in a row (not counting missing days) and the host is
/// taken to be down, so that a dead one does not cost a timeout per day.
const MAX_FAILURES_IN_A_ROW: u32 = 2;

const TOP_MOVERS: usize = 30;
const TOP_FARMS: usize = 60;
const RELICS_PER_PART: usize = 4;
const SOURCES_PER_MOD: usize = 3;
const MIN_FARM_PRICE: f64 = 8.0;
const MIN_MOD_VOLUME: f64 = 5.0;
const MIN_PRICE_RANK_VOLUME: f64 = 5.0;

// Relic verdicts, see `relic_verdict`.
const SEALED_MIN_VOLUME: f64 = 2.0;
const SEALED_NEAR_RADSHARE: f64 = 0.90;
const SEALED_NEAR_PLAT: f64 = 3.0;
const RADSHARE_MIN_TRACE_GAIN: f64 = 10.0;
const DUCAT_MAX_RADSHARE: f64 = 8.0;
const DUCAT_MAX_SEALED: f64 = 6.0;
const DUCAT_MIN_DUCATS: f64 = 20.0;

// Set against parts, see `set_row`.
const SET_MIN_DIFF: f64 = 10.0;
const SET_MIN_MARGIN_PCT: f64 = 8.0;
const LIQUID_HIGH_PER_DAY: f64 = 5.0;
const LIQUID_MEDIUM_PER_DAY: f64 = 1.5;

// Dips to stock up on and peaks to sell into, see `stockpile_signals`.
const MIN_SIGNAL_DAYS: u32 = 5;
const MIN_SIGNAL_PRICE: f64 = 15.0;
const MIN_SIGNAL_DAILY_VOL: f64 = 2.0;
/// Below this many platinum of spread a price counts as constant.
const MIN_STDDEV: f64 = 0.5;
const TOP_STOCKPILE: usize = 60;
/// The dips' share of [`TOP_STOCKPILE`]; the rest is for peaks and rises.
const TOP_STOCKPILE_BUYS: usize = 35;
const STOCKPILE_CATEGORIES: [&str; 5] = ["primeSet", "primePart", "arcane", "mod", "relic"];

// What ducats are worth and whether Baro's items are, see `baro_report`.
const DUCAT_RATE_PARTS: usize = 10;
const FALLBACK_DUCATS_PER_PLAT: f64 = 10.0;
const BARO_MIN_PROFIT: f64 = 5.0;
/// Of the ducats' value: this much above is a profit, this much below still fair.
const BARO_MARGIN: f64 = 0.10;

// What is worth ranking up, see `build_mod_flips` and `build_arcane_arbitrage`.
const MIN_FLIP_RANK: u32 = 5;
const MIN_ARCANE_RANK: u32 = 3;
// Below these an arcane from a pack is dissolved. The view starts with the same.
const PACK_MIN_PRICE: f64 = 10.0;
const PACK_MIN_DAILY: f64 = 1.0;

// Varzia's rotation, see `build_varzia_report`.
const VARZIA_ENDING_DAYS: f64 = 7.0;
/// Days between the first and the last sale for a change to count as a month's.
/// The samples of the 30-day window are 27 days apart, those of the 7-day one 6.
const MONTH_MIN_SPAN_DAYS: i64 = 21;

// Platinum per hour of missions, see `mission_farm_planner`.
const TOP_MISSION_FARMS: usize = 60;
const DROPS_PER_MISSION: usize = 3;
/// Below either of these a reward that is not a relic counts as worthless.
const FARM_MIN_PRICE: f64 = 5.0;
const FARM_MIN_DAILY: f64 = 0.5;
const VAULT_MINUTES: f64 = 3.0;
/// The mods of the Orokin vaults on Deimos; a run gives one, each as likely.
const CORRUPTED_MODS: [&str; 23] = [
    "anemic_agility",
    "blind_rage",
    "burdened_magazine",
    "catalyzing_shields",
    "corrupt_charge",
    "creeping_bullseye",
    "critical_deceleration",
    "critical_delay",
    "depleted_reload",
    "fleeting_expertise",
    "frail_momentum",
    "heavy_caliber",
    "hollow_point",
    "magnum_force",
    "narrow_minded",
    "overextended",
    "spoiled_strike",
    "tainted_clip",
    "tainted_mag",
    "tainted_shell",
    "transient_fortitude",
    "vicious_spread",
    "vile_acceleration",
];

const CATEGORIES: [(&str, &str); 7] = [
    ("arcane", "Arcane"),
    ("primeSet", "Prime Set"),
    ("primePart", "Prime Part"),
    ("mod", "Mod"),
    ("relic", "Relic"),
    ("riven", "Riven"),
    ("other", "Other"),
];

// ─── Report ───────────────────────────────────────────────────────────────────

/// A fixed text of the report: borrowed when built, owned when read back from disk.
type Text = Cow<'static, str>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MarketIntelReport {
    pub window_days: u32,
    /// Daily price files the figures rest on.
    pub sampled_days: u32,
    pub generated_at: DateTime<Utc>,
    /// `"relics.run"`, `"mirror"` or `"none"`.
    pub price_source: Text,
    pub category_shares: Vec<CategoryShare>,
    pub top_by_volume: Vec<MarketMover>,
    pub top_by_turnover: Vec<MarketMover>,
    pub top_by_price: Vec<MarketMover>,
    pub prime_farms: Vec<PrimeFarmRow>,
    pub mod_farms: Vec<ModFarmRow>,
    pub riven_market: Vec<RivenMarketRow>,
    pub veiled_rivens: Vec<VeiledRivenRow>,
    pub my_rivens: Vec<OwnedRivenValuation>,
    /// Every relic in the drop tables, best radshare first.
    pub relic_advisor: Vec<RelicAdvisorRow>,
    /// Every priced prime set against its parts, widest gap first.
    pub set_arbitrage: Vec<SetArbitrageRow>,
    /// Items far from their usual price: dips first, then peaks and rises.
    pub stockpile_signals: Vec<StockpileRow>,
    /// `None` when his schedule could not be read.
    pub baro: Option<BaroReport>,
    /// Every priced prime part, most ducats per platinum first.
    pub ducanator: Vec<DucanatorRow>,
    /// Every priced item syndicates sell, most expensive first.
    pub syndicate_offers: Vec<SyndicateOfferRow>,
    /// Every mod priced at both ranks, most platinum per Endo first.
    pub mod_flips: Vec<ModFlipRow>,
    /// Every arcane with a price, the most profitable merge first.
    pub arcane_arbitrage: Vec<ArcaneArbitrageRow>,
    /// Loid's collections, most platinum per Vosfor first.
    pub arcane_packs: Vec<ArcanePackRow>,
    /// `None` when Varzia's rotation could not be read.
    pub varzia: Option<VarziaReport>,
    /// Missions and the Corrupted vault, most platinum per hour first.
    pub mission_farms: Vec<MissionFarmRow>,
    /// What is missing or out of date, for the user.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CategoryShare {
    pub category: Text,
    pub label: Text,
    pub volume: f64,
    pub volume_pct: f64,
    pub turnover: f64,
    pub turnover_pct: f64,
    pub item_count: u32,
    pub avg_price: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MarketMover {
    pub name: String,
    pub slug: String,
    pub category: Text,
    /// Price of the unranked (or intact) item where it has sold.
    pub median: f64,
    pub volume: f64,
    pub turnover: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropSource {
    pub location: String,
    /// Percent.
    pub chance: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelicSource {
    pub relic_name: String,
    pub rarity: String,
    pub intact_chance: f64,
    pub radiant_chance: f64,
    pub vaulted: bool,
    pub best_node: Option<DropSource>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PrimeFarmRow {
    pub name: String,
    pub slug: String,
    pub median: f64,
    pub volume: f64,
    pub turnover: f64,
    pub vaulted: bool,
    pub relics: Vec<RelicSource>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModFarmRow {
    pub name: String,
    pub slug: String,
    pub median: f64,
    pub volume: f64,
    pub turnover: f64,
    pub sources: Vec<DropSource>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RivenMarketRow {
    pub weapon: String,
    pub weapon_slug: String,
    pub item_type: String,
    pub unrolled_median: Option<f64>,
    pub unrolled_avg: Option<f64>,
    pub rolled_median: Option<f64>,
    pub rolled_avg: Option<f64>,
    pub min: f64,
    pub max: f64,
    pub stddev: f64,
    pub popularity: f64,
    /// The higher of the two medians.
    pub headline_price: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VeiledRivenRow {
    pub item_type: String,
    pub median: f64,
    pub avg: f64,
    pub min: f64,
    pub max: f64,
    pub popularity: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OwnedRivenValuation {
    pub item_id: String,
    pub mod_name: String,
    pub weapon: Option<String>,
    pub weapon_slug: Option<String>,
    pub item_type: String,
    pub veiled: bool,
    pub polarity: Option<String>,
    pub mod_rank: u8,
    pub lvl_req: Option<u32>,
    pub rerolls: u32,
    pub count: u32,
    pub buffs: Vec<RivenStatEntry>,
    pub curses: Vec<RivenStatEntry>,
    pub est_min: Option<f64>,
    pub est_typical: Option<f64>,
    pub est_high: Option<f64>,
    pub basis: String,
}

/// Copies of one relic in the inventory, by refinement.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnedRelicCounts {
    pub intact: u32,
    pub exceptional: u32,
    pub flawless: u32,
    pub radiant: u32,
    pub total: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelicRewardLine {
    pub name: String,
    /// `None` for what warframe.market does not list (Forma and the like).
    pub slug: Option<String>,
    pub rarity: String,
    pub intact_chance: f64,
    pub radiant_chance: f64,
    pub price: f64,
    pub ducats: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelicAdvisorRow {
    /// "Axi A1", without " Relic".
    pub name: String,
    pub slug: String,
    pub tier: String,
    pub vaulted: bool,
    pub best_node: Option<DropSource>,
    pub owned: OwnedRelicCounts,
    /// Expected platinum of one run, alone or as the best of four.
    pub solo_intact_ev: f64,
    pub solo_radiant_ev: f64,
    pub intshare_ev: f64,
    pub radshare_ev: f64,
    pub solo_intact_ducats: f64,
    pub solo_radiant_ducats: f64,
    /// What refining to radiant adds.
    pub trace_gain_solo: f64,
    pub trace_gain_radshare: f64,
    /// What the unopened relic sells for.
    pub sealed_intact_price: Option<f64>,
    pub sealed_radiant_price: Option<f64>,
    /// Intact relics sold in the window.
    pub sealed_volume: f64,
    pub top_reward: Option<String>,
    pub top_reward_price: f64,
    /// "radshare", "sellSealed", "openIntact", "ducatFodder" or "noData".
    pub verdict: Text,
    pub verdict_reason: String,
    /// Most valuable, then rarest, first.
    pub rewards: Vec<RelicRewardLine>,
}

/// One part a set needs.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetPartLine {
    pub name: String,
    pub slug: String,
    pub qty: u32,
    pub unit_price: f64,
    pub total_price: f64,
    /// Sold in the window.
    pub volume: f64,
    pub daily_volume: f64,
    /// Copies in the inventory, which may be more than `qty`.
    pub owned: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetArbitrageRow {
    pub name: String,
    pub slug: String,
    pub set_price: f64,
    pub parts_sum: f64,
    /// `set_price - parts_sum`: above 0 favours assembling, below 0 parting out.
    pub diff: f64,
    /// The gap over the price of the side bought: the parts, or the set.
    pub margin_pct: f64,
    /// The gap per trade: one for each part copy and one for the set.
    pub profit_per_trade: f64,
    pub set_volume: f64,
    pub set_daily_vol: f64,
    /// Daily sales of the slowest of the set and its parts.
    pub bottleneck_daily_vol: f64,
    pub bottleneck_part: String,
    /// "high", "medium" or "low".
    pub liquidity: Text,
    /// "assemble", "partOut" or "fair".
    pub verdict: Text,
    pub vaulted: bool,
    /// From FrameForge's recipes; otherwise guessed from names, one of each part.
    pub exact_recipe: bool,
    pub total_part_copies: u32,
    /// Copies in the inventory that count towards one set.
    pub owned_copies: u32,
    pub missing_cost: f64,
    pub parts: Vec<SetPartLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryPoint {
    /// "2026-12-25".
    pub date: String,
    pub price: f64,
    pub volume: f64,
}

/// An item whose price is far from its average in the window. All figures are of
/// the unranked, intact form.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StockpileRow {
    pub name: String,
    pub slug: String,
    pub category: Text,
    /// "strongBuy", "buyDip", "sellPeak" or "watchRise".
    pub signal: Text,
    pub signal_reason: String,
    /// Volume-weighted price of the last two days with sales.
    pub latest_price: f64,
    /// Mean of the daily prices.
    pub sma_price: f64,
    pub dev_pct: f64,
    pub z_score: f64,
    pub period_min: f64,
    pub period_max: f64,
    /// Where the latest price lies between the minimum (0) and the maximum (100).
    pub range_pos_pct: f64,
    /// 20th and 80th percentile of the daily prices.
    pub support_price: f64,
    pub resistance_price: f64,
    pub avg_daily_vol: f64,
    /// Volume of the later half of the days against the earlier half.
    pub vol_trend_pct: f64,
    pub vaulted: bool,
    /// Copies in the inventory; for a set, how many the owned parts make.
    pub owned: u32,
    /// Oldest first.
    pub history: Vec<HistoryPoint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BaroVerdict {
    BuyProfit,
    BuyFair,
    Skip,
    Untradable,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaroItemRow {
    pub name: String,
    /// `None` for what warframe.market does not list.
    pub slug: Option<String>,
    pub ducats: u32,
    pub credits: u64,
    pub tradable: bool,
    /// Of the unranked item, as is the volume.
    pub median_price: Option<f64>,
    pub daily_volume: f64,
    pub plat_per_100_ducats: Option<f64>,
    /// What the ducats of the item cost in platinum.
    pub implied_plat_cost: Option<f64>,
    pub net_profit: Option<f64>,
    /// Copies in the inventory, leveled ones too.
    pub owned: u32,
    pub verdict: BaroVerdict,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaroReport {
    pub active: bool,
    pub location: String,
    pub activation: Option<DateTime<Utc>>,
    pub expiry: Option<DateTime<Utc>>,
    pub implied_ducats_per_plat: Option<f64>,
    /// Most profitable first; empty while he is away.
    pub items: Vec<BaroItemRow>,
}

/// A prime part as a source of ducats.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DucanatorRow {
    pub name: String,
    pub slug: String,
    pub ducats: u32,
    pub median: f64,
    pub daily_volume: f64,
    pub ducats_per_plat: f64,
    pub plat_per_100_ducats: f64,
    pub owned: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyndicateOfferRow {
    pub name: String,
    pub slug: String,
    pub kind: SyndicateKind,
    /// The warframe an augment is for.
    pub warframe: Option<Text>,
    /// Everyone who sells it.
    pub syndicates: Vec<Text>,
    /// Kahl's prices are in Stock.
    pub standing_cost: u32,
    pub median: f64,
    pub daily_volume: f64,
    /// 0 for what is not paid in standing.
    pub plat_per_25k: f64,
    /// "high", "medium" or "low".
    pub liquidity: Text,
}

/// A mod bought unranked, raised to its highest rank with Endo and sold. The
/// `r10` fields are of `max_rank`, which is 10 for most.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModFlipRow {
    pub name: String,
    pub slug: String,
    pub rarity: Rarity,
    pub max_rank: u32,
    /// Trading it costs a million credits.
    pub high_credit_tax: bool,
    pub r0_price: f64,
    pub r10_price: f64,
    pub r0_volume: f64,
    pub r10_volume: f64,
    pub r10_daily_vol: f64,
    pub endo_cost: u32,
    pub credit_cost: u64,
    /// Endo from dissolving the ranked copy.
    pub dissolve_endo: f64,
    pub flip_profit: f64,
    /// The profit over the price of the unranked mod.
    pub roi_pct: f64,
    pub plat_per_1k_endo: f64,
    /// For the ranked copy, bought to be dissolved.
    pub endo_per_plat: f64,
    /// "high", "medium" or "low", of the ranked copy.
    pub liquidity: Text,
    pub value_score: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArcaneVerdict {
    MergeSell,
    SellR0,
    Fair,
    /// Only one of the two ranks has a price.
    Partial,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArcaneArbitrageRow {
    pub name: String,
    pub slug: String,
    pub max_rank: u32,
    pub copies_to_max: u32,
    pub r0_price: Option<f64>,
    pub max_price: Option<f64>,
    pub r0_volume: f64,
    pub max_volume: f64,
    pub r0_daily_vol: f64,
    pub max_daily_vol: f64,
    pub r0_total_cost: Option<f64>,
    pub max_unit_equiv: Option<f64>,
    /// `max_price - r0_total_cost`: above 0 favours merging, below 0 selling the copies.
    pub diff: Option<f64>,
    /// The gap over the price of the cheaper side.
    pub margin_pct: Option<f64>,
    pub verdict: ArcaneVerdict,
    /// `None` when the rarity is not known.
    pub base_vosfor: Option<u32>,
    pub max_vosfor: Option<u32>,
    /// For unranked copies, bought to be dissolved.
    pub vosfor_per_plat: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArcanePackItem {
    pub name: String,
    pub slug: String,
    pub tier: Rarity,
    /// Percent, for each of the three draws of a pack.
    pub drop_chance_pct: f64,
    /// Unranked; 0 when it never sold.
    pub unit_price: f64,
    pub daily_volume: f64,
    pub base_vosfor: u32,
    pub copies_to_max: u32,
}

/// One of Loid's collections: 200 Vosfor for three arcanes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArcanePackRow {
    pub key: Text,
    pub name: Text,
    pub arcane_count: usize,
    pub priced_count: usize,
    pub legendary_chance_pct: f64,
    /// These four are for `PACK_MIN_PRICE` and `PACK_MIN_DAILY`.
    pub direct_ev: f64,
    pub recycle_fraction: f64,
    pub total_ev: f64,
    pub plat_per_1k_vosfor: f64,
    /// Most valuable first.
    pub items: Vec<ArcanePackItem>,
}

/// One of Varzia's relics against its price in Aya.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VarziaRelicRow {
    /// "Lith G9", without " Relic".
    pub name: String,
    pub slug: String,
    pub aya_cost: u32,
    pub solo_intact_ev: f64,
    pub radshare_ev: f64,
    pub sealed_intact_price: Option<f64>,
    pub plat_per_aya_radshare: f64,
    pub plat_per_aya_sealed: Option<f64>,
    pub top_reward: Option<String>,
    pub top_reward_slug: Option<String>,
    pub top_reward_price: Option<f64>,
    pub owned_total: u32,
}

/// A prime set that Varzia's relics hold parts of.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VarziaSetRow {
    pub name: String,
    pub slug: String,
    pub median: f64,
    pub daily_volume: f64,
    /// `None` when the window is too short to tell.
    pub change_30d_pct: Option<f64>,
    pub ending_soon: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VarziaReport {
    pub active: bool,
    pub expiry: Option<DateTime<Utc>>,
    /// Below 0 once the rotation is over.
    pub days_left: Option<f64>,
    pub ending_soon: bool,
    /// Most platinum per Aya in a radshare first; empty while nothing is on sale.
    pub relics: Vec<VarziaRelicRow>,
    /// Most expensive first; empty while nothing is on sale.
    pub featured_sets: Vec<VarziaSetRow>,
}

/// One valuable reward of a mission.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MissionDropSummary {
    pub name: String,
    pub slug: Option<String>,
    /// Percent.
    pub chance: f64,
    /// Platinum; a relic counts as sold sealed.
    pub value: f64,
    /// `None` for missions without rotations.
    pub rotation: Option<String>,
}

/// What one cycle of a mission brings in on average, see `mission_farm_planner`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MissionFarmRow {
    /// "Lua / Apollo".
    pub node: String,
    pub game_mode: String,
    pub cycle_label: String,
    /// Typical length of the cycle.
    pub est_minutes: f64,
    /// Relics sold unopened, or opened in a radiant squad of four.
    pub ev_sealed: f64,
    pub ev_radshare: f64,
    pub plat_per_hour_sealed: f64,
    pub plat_per_hour_radshare: f64,
    /// The largest `chance * value` first.
    pub top_drops: Vec<MissionDropSummary>,
}

// ─── Price aggregation ────────────────────────────────────────────────────────

/// Sums over the closed sales of one item. The `base` pair counts only the
/// unranked, intact form, which is what a farmed drop sells as; the `top` pair
/// only the highest rank that sold.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemAgg {
    pub volume: f64,
    pub turnover: f64,
    base_volume: f64,
    base_turnover: f64,
    /// Sealed radiant relics.
    radiant_volume: f64,
    radiant_turnover: f64,
    /// Above 0; `None` while no ranked copy sold.
    top_rank: Option<u32>,
    top_volume: f64,
    top_turnover: f64,
}

impl ItemAgg {
    fn add(&mut self, other: ItemAgg) {
        if other.top_rank > self.top_rank {
            (self.top_rank, self.top_volume, self.top_turnover) = (other.top_rank, other.top_volume, other.top_turnover);
        } else if other.top_rank == self.top_rank {
            self.top_volume += other.top_volume;
            self.top_turnover += other.top_turnover;
        }
        self.volume += other.volume;
        self.turnover += other.turnover;
        self.base_volume += other.base_volume;
        self.base_turnover += other.base_turnover;
        self.radiant_volume += other.radiant_volume;
        self.radiant_turnover += other.radiant_turnover;
    }

    /// Price of the unranked, intact form, if it sold.
    pub fn base_price(&self) -> Option<f64> {
        (self.base_volume > 0.0).then_some(self.base_turnover / self.base_volume)
    }

    /// Price of a radiant relic, if one sold.
    pub fn radiant_price(&self) -> Option<f64> {
        (self.radiant_volume > 0.0).then_some(self.radiant_turnover / self.radiant_volume)
    }

    /// Price and volume at `rank`, if that is the highest rank and it sold.
    fn at_top_rank(&self, rank: u32) -> Option<(f64, f64)> {
        (self.top_rank == Some(rank) && self.top_volume > 0.0)
            .then_some((self.top_turnover / self.top_volume, self.top_volume))
    }

    /// Volume-weighted median price, of the base form if it sold at all.
    pub fn price(&self) -> f64 {
        if self.base_volume > 0.0 {
            self.base_turnover / self.base_volume
        } else if self.volume > 0.0 {
            self.turnover / self.volume
        } else {
            0.0
        }
    }
}

pub type Aggregates = HashMap<String, ItemAgg>;

/// One day's sales of the unranked, intact form of an item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DaySample {
    pub date: NaiveDate,
    pub price: f64,
    pub volume: f64,
}

/// Item name → its days with sales, oldest first.
pub type DailyPrices = HashMap<String, Vec<DaySample>>;

/// Zero-allocation parser for `order_type` (works with both slice and reader).
#[derive(Clone, Copy, PartialEq, Eq)]
enum OrderKind {
    Closed,
    Other,
}

impl<'de> Deserialize<'de> for OrderKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = OrderKind;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an order type")
            }
            fn visit_str<E>(self, v: &str) -> Result<OrderKind, E> {
                Ok(if v == "closed" { OrderKind::Closed } else { OrderKind::Other })
            }
            fn visit_unit<E>(self) -> Result<OrderKind, E> {
                Ok(OrderKind::Other)
            }
        }
        d.deserialize_any(V)
    }
}

/// Zero-allocation parser for `subtype` (only "intact" and "radiant" matter here).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SubtypeKind {
    Intact,
    Radiant,
    Other,
}

impl<'de> Deserialize<'de> for SubtypeKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = SubtypeKind;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a subtype")
            }
            fn visit_str<E>(self, v: &str) -> Result<SubtypeKind, E> {
                Ok(match v {
                    "intact" => SubtypeKind::Intact,
                    "radiant" => SubtypeKind::Radiant,
                    _ => SubtypeKind::Other,
                })
            }
            fn visit_unit<E>(self) -> Result<SubtypeKind, E> {
                Ok(SubtypeKind::Other)
            }
        }
        d.deserialize_any(V)
    }
}

#[derive(Deserialize)]
struct PriceRecord {
    #[serde(default, deserialize_with = "lenient")]
    order_type: Option<OrderKind>,
    #[serde(default, deserialize_with = "lenient")]
    median: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    volume: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    mod_rank: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    subtype: Option<SubtypeKind>,
}

/// The records of one item, summed while they are read.
struct Summed(ItemAgg);

impl<'de> Deserialize<'de> for Summed {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Records;
        impl<'de> Visitor<'de> for Records {
            type Value = Summed;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of price records")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Summed, A::Error> {
                let mut sum = ItemAgg::default();
                while let Some(r) = seq.next_element::<Option<PriceRecord>>()? {
                    let Some(r) = r.filter(|r| r.order_type == Some(OrderKind::Closed)) else { continue };
                    let (Some(median), Some(volume)) = (r.median, r.volume) else { continue };
                    if median <= 0.0 || volume <= 0.0 {
                        continue;
                    }
                    let base = r.mod_rank.unwrap_or(0) == 0 && r.subtype.is_none_or(|s| s == SubtypeKind::Intact);
                    let radiant = r.subtype == Some(SubtypeKind::Radiant);
                    let top_rank = r.mod_rank.and_then(|rank| u32::try_from(rank).ok()).filter(|rank| *rank > 0);
                    sum.add(ItemAgg {
                        volume,
                        turnover: volume * median,
                        base_volume: if base { volume } else { 0.0 },
                        base_turnover: if base { volume * median } else { 0.0 },
                        radiant_volume: if radiant { volume } else { 0.0 },
                        radiant_turnover: if radiant { volume * median } else { 0.0 },
                        top_rank,
                        top_volume: if top_rank.is_some() { volume } else { 0.0 },
                        top_turnover: if top_rank.is_some() { volume * median } else { 0.0 },
                    });
                }
                Ok(Summed(sum))
            }
        }
        d.deserialize_seq(Records)
    }
}

/// Stream one day's price file straight into `total` (and optionally `daily`),
/// reusing existing map keys on subsequent days and avoiding a temporary map.
fn parse_day_into_reader<R: std::io::Read>(
    reader: R,
    total: &mut Aggregates,
    daily: Option<(&mut DailyPrices, NaiveDate)>,
) -> Result<(), String> {
    use serde::de::DeserializeSeed;
    use std::borrow::Cow;

    struct DaySeed<'a> {
        total: &'a mut Aggregates,
        daily: Option<(&'a mut DailyPrices, NaiveDate)>,
    }

    impl<'de> DeserializeSeed<'de> for DaySeed<'_> {
        type Value = usize;
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<usize, D::Error> {
            struct Names<'a> {
                total: &'a mut Aggregates,
                daily: Option<(&'a mut DailyPrices, NaiveDate)>,
            }
            impl<'de> Visitor<'de> for Names<'_> {
                type Value = usize;
                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a map from item names to price records")
                }
                fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<usize, A::Error> {
                    let mut count = 0usize;
                    while let Some(name) = map.next_key::<Cow<'de, str>>()? {
                        let Some(Summed(sum)) = map.next_value::<Option<Summed>>()? else { continue };
                        if sum.volume <= 0.0 {
                            continue;
                        }
                        count += 1;
                        if let Some((ref mut daily, date)) = self.daily {
                            if let Some(price) = sum.base_price() {
                                let sample = DaySample { date, price, volume: sum.base_volume };
                                if let Some(days) = daily.get_mut(name.as_ref()) {
                                    days.push(sample);
                                } else {
                                    daily.insert(name.as_ref().to_string(), vec![sample]);
                                }
                            }
                        }
                        if let Some(entry) = self.total.get_mut(name.as_ref()) {
                            entry.add(sum);
                        } else {
                            self.total.insert(name.into_owned(), sum);
                        }
                    }
                    Ok(count)
                }
            }
            d.deserialize_map(Names { total: self.total, daily: self.daily })
        }
    }

    let mut de = serde_json::Deserializer::from_reader(reader);
    let count = DaySeed { total, daily }
        .deserialize(&mut de)
        .map_err(|e| format!("could not read the price file: {e}"))?;
    de.end().map_err(|e| format!("could not read the price file: {e}"))?;
    if count == 0 {
        return Err("no sales in the price file".into());
    }
    Ok(())
}

fn parse_day(bytes: &[u8]) -> Result<Aggregates, String> {
    let mut day = Aggregates::new();
    parse_day_into_reader(bytes, &mut day, None)?;
    Ok(day)
}

// ─── Market research ──────────────────────────────────────────────────────────

fn category(name: &str, item: Option<&MarketItem>) -> &'static str {
    let tag = |t| item.is_some_and(|i| i.has_tag(t));
    if name.contains("Riven") {
        "riven"
    } else if tag("arcane_enhancement") || name.starts_with("Arcane ") {
        "arcane"
    } else if tag("relic") || name.ends_with(" Relic") {
        "relic"
    } else if name.ends_with("Prime Set") || (tag("set") && tag("prime")) {
        "primeSet"
    } else if tag("mod") {
        "mod"
    } else if tag("prime") || name.contains(" Prime ") {
        "primePart"
    } else {
        "other"
    }
}

/// Lower-case, `_` for spaces: the form of warframe.market's url names.
fn slugify(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .replace('&', "and")
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('_'),
            '_' | '-' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

/// `aggregates` as priced items, with volume and turnover scaled to the window.
fn movers(aggregates: &Aggregates, scale: f64, catalog: &Catalog) -> Vec<MarketMover> {
    let mut list: Vec<MarketMover> = aggregates
        .iter()
        .map(|(name, sum)| {
            let item = catalog.by_name(name);
            MarketMover {
                name: name.clone(),
                slug: item.map_or_else(|| slugify(name), |i| i.slug.clone()),
                category: category(name, item).into(),
                median: sum.price(),
                volume: sum.volume * scale,
                turnover: sum.turnover * scale,
            }
        })
        .collect();
    // A fixed order, so that ties come out the same every time.
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

fn percent(part: f64, whole: f64) -> f64 {
    if whole > 0.0 {
        part / whole * 100.0
    } else {
        0.0
    }
}

fn category_shares(all: &[MarketMover]) -> Vec<CategoryShare> {
    let volume: f64 = all.iter().map(|m| m.volume).sum();
    let turnover: f64 = all.iter().map(|m| m.turnover).sum();
    CATEGORIES
        .iter()
        .map(|&(category, label)| {
            let (v, t, n) = all
                .iter()
                .filter(|m| m.category == category)
                .fold((0.0, 0.0, 0), |(v, t, n), m| (v + m.volume, t + m.turnover, n + 1));
            CategoryShare {
                category: category.into(),
                label: label.into(),
                volume: v,
                volume_pct: percent(v, volume),
                turnover: t,
                turnover_pct: percent(t, turnover),
                item_count: n,
                avg_price: if v > 0.0 { t / v } else { 0.0 },
            }
        })
        .collect()
}

fn top(all: &[MarketMover], keep: impl Fn(&MarketMover) -> bool, key: impl Fn(&MarketMover) -> f64) -> Vec<MarketMover> {
    let mut list: Vec<&MarketMover> = all.iter().filter(|m| keep(m)).collect();
    list.sort_by(|a, b| key(b).total_cmp(&key(a)));
    list.into_iter().take(TOP_MOVERS).cloned().collect()
}

// ─── Drop tables ──────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct Reward {
    #[serde(rename = "itemName", default, deserialize_with = "lenient")]
    item_name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    rarity: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    chance: Option<f64>,
}

#[derive(Deserialize)]
pub struct Relic {
    tier: String,
    #[serde(rename = "relicName")]
    name: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    rewards: Vec<Reward>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Rewards {
    Rotations(BTreeMap<String, Vec<Reward>>),
    Flat(Vec<Reward>),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
pub struct Mission {
    #[serde(rename = "gameMode", default, deserialize_with = "lenient")]
    game_mode: Option<String>,
    #[serde(rename = "isEvent", default, deserialize_with = "lenient")]
    is_event: Option<bool>,
    rewards: Rewards,
}

/// Planet → node → mission.
pub type Missions = BTreeMap<String, BTreeMap<String, Mission>>;

#[derive(Deserialize)]
struct Enemy {
    #[serde(rename = "enemyName", default, deserialize_with = "lenient")]
    name: Option<String>,
    #[serde(rename = "enemyModDropChance", default, deserialize_with = "lenient")]
    mod_drop_chance: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    chance: Option<f64>,
}

#[derive(Deserialize)]
pub struct ModLocation {
    #[serde(rename = "modName")]
    name: String,
    #[serde(default)]
    enemies: Vec<Enemy>,
}

#[derive(Default)]
pub struct Drops {
    pub relics: Vec<Relic>,
    pub missions: Missions,
    pub mods: Vec<ModLocation>,
}

fn non_empty<T>(list: T, len: impl Fn(&T) -> usize) -> Result<T, String> {
    if len(&list) == 0 {
        Err("the file is empty".into())
    } else {
        Ok(list)
    }
}

fn parse_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("could not be read: {e}"))
}

fn parse_relics(bytes: &[u8]) -> Result<Vec<Relic>, String> {
    #[derive(Deserialize)]
    struct File {
        relics: Vec<Relic>,
    }
    non_empty(parse_json::<File>(bytes)?.relics, Vec::len)
}

fn parse_missions(bytes: &[u8]) -> Result<Missions, String> {
    #[derive(Deserialize)]
    struct File {
        #[serde(rename = "missionRewards")]
        missions: Missions,
    }
    non_empty(parse_json::<File>(bytes)?.missions, BTreeMap::len)
}

fn parse_mod_locations(bytes: &[u8]) -> Result<Vec<ModLocation>, String> {
    #[derive(Deserialize)]
    struct File {
        #[serde(rename = "modLocations")]
        mods: Vec<ModLocation>,
    }
    non_empty(parse_json::<File>(bytes)?.mods, Vec::len)
}

/// Every reward of every regular (non-event) mission, with where it drops.
fn for_each_mission_reward(missions: &Missions, mut f: impl FnMut(&str, f64, &dyn Fn() -> String)) {
    for (planet, nodes) in missions {
        for (node, mission) in nodes {
            if mission.is_event == Some(true) {
                continue;
            }
            let mode = mission.game_mode.as_deref().unwrap_or("?");
            let mut visit = |rotation: Option<&str>, rewards: &[Reward]| {
                for r in rewards {
                    let (Some(name), Some(chance)) = (r.item_name.as_deref(), r.chance) else { continue };
                    f(name, chance, &|| match rotation {
                        Some(rot) => format!("{planet} / {node} ({mode} · Rot {rot})"),
                        None => format!("{planet} / {node} ({mode})"),
                    });
                }
            };
            match &mission.rewards {
                Rewards::Rotations(map) => map.iter().for_each(|(rot, list)| visit(Some(rot), list)),
                Rewards::Flat(list) => visit(None, list),
                Rewards::Other(_) => {}
            }
        }
    }
}

/// "Axi G14 Relic (Radiant)" → "Axi G14".
fn relic_reward_name(item: &str) -> Option<&str> {
    let item = item.split(" (").next().unwrap_or(item);
    item.strip_suffix(" Relic")
}

/// The best node for each relic that some mission still drops.
fn relic_nodes(missions: &Missions) -> HashMap<String, DropSource> {
    let mut best: HashMap<String, DropSource> = HashMap::new();
    for_each_mission_reward(missions, |item, chance, location| {
        let Some(relic) = relic_reward_name(item) else { return };
        if best.get(relic).is_none_or(|b| chance > b.chance) {
            best.insert(relic.to_string(), DropSource { location: location(), chance });
        }
    });
    best
}

/// Relic name → (rarity, intact chance, radiant chance) of one part.
type PartRelics = BTreeMap<String, (String, f64, f64)>;

fn prime_farms(drops: &Drops, all: &[MarketMover], catalog: &Catalog) -> Vec<PrimeFarmRow> {
    // Without the mission table every relic would look vaulted.
    if drops.relics.is_empty() || drops.missions.is_empty() {
        return Vec::new();
    }
    let by_slug: HashMap<&str, &MarketMover> = all.iter().map(|m| (m.slug.as_str(), m)).collect();
    let mut parts: HashMap<String, PartRelics> = HashMap::new();
    for relic in &drops.relics {
        let intact = relic.state == "Intact";
        if !intact && relic.state != "Radiant" {
            continue;
        }
        let relic_name = format!("{} {}", relic.tier, relic.name);
        for reward in &relic.rewards {
            let Some(name) = reward.item_name.as_deref().filter(|n| n.contains(" Prime ")) else { continue };
            let slug = catalog.resolve_trade_name(name).map_or_else(|| slugify(name), |(i, _)| i.slug.clone());
            if !by_slug.contains_key(slug.as_str()) {
                continue;
            }
            let entry = parts.entry(slug).or_default().entry(relic_name.clone()).or_default();
            let chance = reward.chance.unwrap_or(0.0);
            if intact {
                entry.0 = reward.rarity.clone().unwrap_or_default();
                entry.1 = chance;
            } else {
                entry.2 = chance;
            }
        }
    }

    let nodes = relic_nodes(&drops.missions);
    let mut wanted: Vec<(&MarketMover, PartRelics)> = parts
        .into_iter()
        .filter_map(|(slug, relics)| by_slug.get(slug.as_str()).map(|m| (*m, relics)))
        .filter(|(m, _)| m.median >= MIN_FARM_PRICE)
        .collect();
    wanted.sort_by(|a, b| farm_score(b.0).total_cmp(&farm_score(a.0)).then_with(|| a.0.name.cmp(&b.0.name)));
    wanted.truncate(TOP_FARMS);

    wanted
        .into_iter()
        .map(|(m, relics)| {
            let mut relics: Vec<RelicSource> = relics
                .into_iter()
                .map(|(relic_name, (rarity, intact_chance, radiant_chance))| {
                    let best_node = nodes.get(&relic_name).cloned();
                    RelicSource { vaulted: best_node.is_none(), relic_name, rarity, intact_chance, radiant_chance, best_node }
                })
                .collect();
            // Open relics first, then the likelier drop.
            relics.sort_by(|a, b| a.vaulted.cmp(&b.vaulted).then_with(|| b.intact_chance.total_cmp(&a.intact_chance)));
            let vaulted = relics.iter().all(|r| r.vaulted);
            relics.truncate(RELICS_PER_PART);
            PrimeFarmRow {
                name: m.name.clone(),
                slug: m.slug.clone(),
                median: m.median,
                volume: m.volume,
                turnover: m.turnover,
                vaulted,
                relics,
            }
        })
        .collect()
}

fn farm_score(m: &MarketMover) -> f64 {
    m.median * m.volume.sqrt()
}

fn mod_farms(drops: &Drops, all: &[MarketMover]) -> Vec<ModFarmRow> {
    let mut wanted: Vec<&MarketMover> = all
        .iter()
        .filter(|m| m.category == "mod" && m.median >= MIN_FARM_PRICE && m.volume >= MIN_MOD_VOLUME)
        .collect();
    wanted.sort_by(|a, b| farm_score(b).total_cmp(&farm_score(a)));
    wanted.truncate(TOP_FARMS);

    // Lower-case mod name → location → best chance.
    let mut sources: HashMap<String, BTreeMap<String, f64>> =
        wanted.iter().map(|m| (m.name.to_lowercase(), BTreeMap::new())).collect();
    let mut add = |name: &str, chance: f64, location: &dyn Fn() -> String| {
        if chance <= 0.0 {
            return;
        }
        if let Some(found) = sources.get_mut(&name.to_lowercase()) {
            let best = found.entry(location()).or_insert(0.0);
            *best = best.max(chance);
        }
    };
    for_each_mission_reward(&drops.missions, &mut add);
    for location in &drops.mods {
        for enemy in &location.enemies {
            let (Some(name), Some(drop), Some(chance)) = (enemy.name.as_deref(), enemy.mod_drop_chance, enemy.chance) else {
                continue;
            };
            add(&location.name, drop * chance / 100.0, &|| name.to_string());
        }
    }

    wanted
        .into_iter()
        .map(|m| {
            let mut list: Vec<DropSource> = sources
                .remove(&m.name.to_lowercase())
                .unwrap_or_default()
                .into_iter()
                .map(|(location, chance)| DropSource { location, chance })
                .collect();
            list.sort_by(|a, b| b.chance.total_cmp(&a.chance));
            list.truncate(SOURCES_PER_MOD);
            ModFarmRow {
                name: m.name.clone(),
                slug: m.slug.clone(),
                median: m.median,
                volume: m.volume,
                turnover: m.turnover,
                sources: list,
            }
        })
        .collect()
}

// ─── Relic advisor ────────────────────────────────────────────────────────────

/// Expected value of the best pick when `squad_size` players each roll the same
/// relic. `entries` are `(chance, value)`; worthless rewards belong in it with
/// value 0, or the others would look likelier than they are.
fn squad_ev(entries: &[(f64, f64)], squad_size: u32) -> f64 {
    let mut list: Vec<(f64, f64)> = entries.iter().copied().filter(|(chance, _)| *chance > 0.0).collect();
    let sum: f64 = list.iter().map(|(chance, _)| chance).sum();
    if sum <= 0.0 {
        return 0.0;
    }
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    let n = i32::try_from(squad_size).unwrap_or(i32::MAX);
    let last = list.len() - 1;
    // P(best of n ≤ value i) = F_i^n.
    let (mut cumulative, mut below, mut ev, mut single) = (0.0_f64, 0.0_f64, 0.0, 0.0);
    for (i, (chance, value)) in list.iter().enumerate() {
        cumulative = if i == last { 1.0 } else { (cumulative + chance / sum).min(1.0) };
        let reached = cumulative.powi(n);
        ev += value * (reached - below);
        single += value * chance / sum;
        below = reached;
    }
    debug_assert!(
        ev.is_finite() && ev >= 0.0 && ev <= list[last].1 + 1e-6 && (n < 1 || ev >= single - 1e-6),
        "squad_ev: {ev} (n = {n}, {list:?})"
    );
    ev
}

/// Relic name ("Axi A1") → copies in the inventory, by refinement.
fn owned_relics(
    inventory: &HashMap<String, OwnedItem>,
    game: &HashMap<String, GameItem>,
    catalog: &Catalog,
) -> HashMap<String, OwnedRelicCounts> {
    let mut owned: HashMap<String, OwnedRelicCounts> = HashMap::new();
    for (unique_name, item) in inventory.iter().filter(|(_, i)| i.amount > 0) {
        let name = match game.get(unique_name) {
            Some(g) if item.name.is_empty() => &g.name,
            _ => &item.name,
        };
        let Some((market, subtype)) = catalog.resolve(unique_name, name) else { continue };
        let Some(relic) = market.name.strip_suffix(" Relic").filter(|_| market.has_tag("relic")) else { continue };
        let amount = u32::try_from(item.amount).unwrap_or(u32::MAX);
        let counts = owned.entry(relic.to_string()).or_default();
        let slot = match subtype.as_deref() {
            Some("exceptional") => &mut counts.exceptional,
            Some("flawless") => &mut counts.flawless,
            Some("radiant") => &mut counts.radiant,
            _ => &mut counts.intact,
        };
        *slot = slot.saturating_add(amount);
        counts.total = counts.total.saturating_add(amount);
    }
    owned
}

/// DE's rarity words do not match the in-game colours (a 25% reward is labelled
/// "Uncommon"), so the intact chance decides.
fn reward_rarity(intact_chance: f64, label: &str) -> String {
    match intact_chance {
        c if c >= 20.0 => "Common",
        c if c >= 5.0 => "Uncommon",
        c if c > 0.0 => "Rare",
        _ => label,
    }
    .to_string()
}

/// The figures a verdict rests on.
struct Verdict {
    has_rewards: bool,
    any_priced: bool,
    sealed: Option<f64>,
    sealed_volume: f64,
    solo_intact_ev: f64,
    radshare_ev: f64,
    trace_gain_radshare: f64,
    solo_intact_ducats: f64,
}

fn relic_verdict(v: &Verdict) -> (&'static str, String) {
    if !v.has_rewards {
        return ("noData", "The drop table has no Intact/Radiant rewards for this relic.".into());
    }
    if !v.any_priced && v.sealed.is_none() {
        return ("noData", "No sales data for the rewards or the sealed relic.".into());
    }
    if let Some(sealed) = v.sealed {
        if v.sealed_volume >= SEALED_MIN_VOLUME
            && sealed > v.solo_intact_ev
            && (sealed >= v.radshare_ev * SEALED_NEAR_RADSHARE || v.radshare_ev - sealed < SEALED_NEAR_PLAT)
        {
            return (
                "sellSealed",
                format!(
                    "Sealed {sealed:.1}p; solo Intact {:.1}p, 4-player Radshare {:.1}p. Not worth opening.",
                    v.solo_intact_ev, v.radshare_ev
                ),
            );
        }
    }
    let sealed = v.sealed.unwrap_or(0.0);
    let sealed_text = v.sealed.map_or_else(|| "no sales".to_string(), |p| format!("{p:.1}p"));
    if v.radshare_ev > sealed && v.trace_gain_radshare >= RADSHARE_MIN_TRACE_GAIN {
        return (
            "radshare",
            format!(
                "4-player Radshare {:.1}p (sealed: {sealed_text}); refining gains +{:.1}p.",
                v.radshare_ev, v.trace_gain_radshare
            ),
        );
    }
    if v.radshare_ev < DUCAT_MAX_RADSHARE && sealed < DUCAT_MAX_SEALED && v.solo_intact_ducats >= DUCAT_MIN_DUCATS {
        return (
            "ducatFodder",
            format!(
                "Low platinum value (Radshare {:.1}p, sealed: {sealed_text}); averages {:.0} ducats per opening.",
                v.radshare_ev, v.solo_intact_ducats
            ),
        );
    }
    (
        "openIntact",
        format!(
            "Open Intact: solo {:.1}p; refining changes a 4-player share by only {:+.1}p.",
            v.solo_intact_ev, v.trace_gain_radshare
        ),
    )
}

fn relic_advisor(
    drops: &Drops,
    all: &[MarketMover],
    aggregates: &Aggregates,
    scale: f64,
    catalog: &Catalog,
    owned: &HashMap<String, OwnedRelicCounts>,
) -> Vec<RelicAdvisorRow> {
    // Without the mission table every relic would look vaulted.
    if drops.relics.is_empty() || drops.missions.is_empty() {
        return Vec::new();
    }
    // Reward name → (DE rarity, intact chance, radiant chance).
    type Rewards<'a> = BTreeMap<&'a str, (&'a str, f64, f64)>;
    let mut relics: BTreeMap<(&str, &str), Rewards> = BTreeMap::new();
    for relic in &drops.relics {
        let intact = relic.state == "Intact";
        if !intact && relic.state != "Radiant" {
            continue;
        }
        let rewards = relics.entry((&relic.tier, &relic.name)).or_default();
        for reward in &relic.rewards {
            let Some(name) = reward.item_name.as_deref() else { continue };
            let entry = rewards.entry(name).or_default();
            let chance = reward.chance.filter(|c| c.is_finite() && *c > 0.0).unwrap_or(0.0);
            if entry.0.is_empty() {
                entry.0 = reward.rarity.as_deref().unwrap_or_default();
            }
            if intact {
                entry.1 += chance;
            } else {
                entry.2 += chance;
            }
        }
    }

    let by_slug: HashMap<&str, &MarketMover> = all.iter().map(|m| (m.slug.as_str(), m)).collect();
    let nodes = relic_nodes(&drops.missions);
    let mut rows: Vec<RelicAdvisorRow> = relics
        .into_iter()
        .map(|((tier, short), rewards)| {
            let name = format!("{tier} {short}");
            let requiem = tier == "Requiem";
            let mut lines: Vec<RelicRewardLine> = rewards
                .into_iter()
                .map(|(reward, (label, intact_chance, radiant_chance))| {
                    let item = catalog.resolve_trade_name(reward).map(|(item, _)| item);
                    let slug = item.map(|i| i.slug.clone()).or_else(|| {
                        let slug = slugify(reward);
                        by_slug.contains_key(slug.as_str()).then_some(slug)
                    });
                    let price = slug.as_deref().and_then(|s| by_slug.get(s)).map_or(0.0, |m| m.median);
                    let ducats = if requiem { 0 } else { item.and_then(|i| i.ducats).unwrap_or(0) };
                    RelicRewardLine {
                        name: reward.to_string(),
                        slug,
                        rarity: reward_rarity(intact_chance, label),
                        intact_chance,
                        radiant_chance,
                        price,
                        ducats,
                    }
                })
                .collect();
            lines.sort_by(|a, b| {
                b.price
                    .total_cmp(&a.price)
                    .then_with(|| a.intact_chance.total_cmp(&b.intact_chance))
                    .then_with(|| a.name.cmp(&b.name))
            });

            let ev = |squad: u32, chance: fn(&RelicRewardLine) -> f64, value: fn(&RelicRewardLine) -> f64| {
                let entries: Vec<(f64, f64)> = lines.iter().map(|l| (chance(l), value(l))).collect();
                squad_ev(&entries, squad)
            };
            let solo_intact_ev = ev(1, |l| l.intact_chance, |l| l.price);
            let solo_radiant_ev = ev(1, |l| l.radiant_chance, |l| l.price);
            let intshare_ev = ev(4, |l| l.intact_chance, |l| l.price);
            let radshare_ev = ev(4, |l| l.radiant_chance, |l| l.price);
            let solo_intact_ducats = ev(1, |l| l.intact_chance, |l| f64::from(l.ducats));
            let solo_radiant_ducats = ev(1, |l| l.radiant_chance, |l| f64::from(l.ducats));

            let full = format!("{name} Relic");
            let market = catalog.by_name(&full);
            let sum = aggregates.get(market.map_or(full.as_str(), |m| m.name.as_str()));
            let sealed_intact_price = sum.and_then(ItemAgg::base_price);
            let sealed_volume = sum.map_or(0.0, |s| s.base_volume * scale);
            let trace_gain_radshare = radshare_ev - intshare_ev;
            let (verdict, verdict_reason) = relic_verdict(&Verdict {
                has_rewards: lines.iter().any(|l| l.intact_chance > 0.0) && lines.iter().any(|l| l.radiant_chance > 0.0),
                any_priced: lines.iter().any(|l| l.price > 0.0),
                sealed: sealed_intact_price,
                sealed_volume,
                solo_intact_ev,
                radshare_ev,
                trace_gain_radshare,
                solo_intact_ducats,
            });
            let best_node = nodes.get(&name).cloned();
            let top = lines.first().filter(|l| l.price > 0.0);
            RelicAdvisorRow {
                slug: market.map_or_else(|| slugify(&full), |m| m.slug.clone()),
                tier: tier.to_string(),
                // Requiem relics come from outside the mission table and are never vaulted.
                vaulted: !requiem && best_node.is_none(),
                best_node,
                owned: owned.get(&name).cloned().unwrap_or_default(),
                solo_intact_ev,
                solo_radiant_ev,
                intshare_ev,
                radshare_ev,
                solo_intact_ducats,
                solo_radiant_ducats,
                trace_gain_solo: solo_radiant_ev - solo_intact_ev,
                trace_gain_radshare,
                sealed_intact_price,
                sealed_radiant_price: sum.and_then(ItemAgg::radiant_price),
                sealed_volume,
                top_reward: top.map(|l| l.name.clone()),
                top_reward_price: top.map_or(0.0, |l| l.price),
                verdict: verdict.into(),
                verdict_reason,
                rewards: lines,
                name,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.radshare_ev.total_cmp(&a.radshare_ev).then_with(|| a.name.cmp(&b.name)));
    rows
}

// ─── Set against parts ────────────────────────────────────────────────────────

/// A set and what it is made of: (part, copies needed), each part once.
struct SetParts<'a> {
    set: &'a MarketItem,
    parts: Vec<(&'a MarketItem, u32)>,
}

/// The sets as FrameForge's recipes have them.
fn recipe_sets<'a>(
    items: &HashMap<String, GameItem>,
    recipes: &HashMap<String, Vec<Component>>,
    catalog: &'a Catalog,
) -> Vec<SetParts<'a>> {
    prime_recipes(items, recipes, catalog)
        .into_iter()
        .filter_map(|recipe| {
            let set = catalog
                .by_ref(&recipe.product)
                .filter(|i| i.has_tag("set"))
                .or_else(|| catalog.by_name(&format!("{} Set", recipe.name)))?;
            let mut parts: Vec<(&MarketItem, u32)> = Vec::new();
            for (unique, count) in &recipe.parts {
                let item = catalog.by_ref(unique)?;
                let count = u32::try_from(*count).ok()?;
                match parts.iter_mut().find(|p| p.0.slug == item.slug) {
                    Some(part) => part.1 = part.1.saturating_add(count),
                    None => parts.push((item, count)),
                }
            }
            Some(SetParts { set, parts })
        })
        .collect()
}

/// Without recipes: the prime items that carry the set's name, one of each.
fn catalog_sets(catalog: &Catalog) -> Vec<SetParts<'_>> {
    let (sets, loose): (Vec<&MarketItem>, Vec<&MarketItem>) =
        catalog.items().iter().filter(|i| i.has_tag("prime")).partition(|i| i.has_tag("set"));
    sets.into_iter()
        .filter_map(|set| {
            let prefix = format!("{} ", set.name.strip_suffix(" Set")?);
            let parts = loose.iter().filter(|p| p.name.starts_with(&prefix)).map(|p| (*p, 1)).collect();
            Some(SetParts { set, parts })
        })
        .collect()
}

/// Slugs that some relic a mission still drops can give. `None` without both
/// tables: nothing can be called vaulted then.
fn open_drops(drops: &Drops, catalog: &Catalog) -> Option<HashSet<String>> {
    if drops.relics.is_empty() || drops.missions.is_empty() {
        return None;
    }
    let nodes = relic_nodes(&drops.missions);
    Some(
        drops
            .relics
            .iter()
            .filter(|r| nodes.contains_key(&format!("{} {}", r.tier, r.name)))
            .flat_map(|r| &r.rewards)
            .filter_map(|reward| reward.item_name.as_deref())
            .map(|name| catalog.resolve_trade_name(name).map_or_else(|| slugify(name), |(i, _)| i.slug.clone()))
            .collect(),
    )
}

fn liquidity(daily: f64) -> &'static str {
    if daily >= LIQUID_HIGH_PER_DAY {
        "high"
    } else if daily >= LIQUID_MEDIUM_PER_DAY {
        "medium"
    } else {
        "low"
    }
}

/// The gap between a whole and its parts over the price of the cheaper side,
/// which is the one bought.
fn gap_margin_pct(whole: f64, parts: f64) -> f64 {
    percent((whole - parts).abs(), whole.min(parts))
}

/// Prices one set. `None` when it has fewer than two parts or anything in it has
/// no price: a missing price would show up as profit.
fn set_row(
    recipe: &SetParts,
    by_slug: &HashMap<&str, &MarketMover>,
    window_days: u32,
    open: Option<&HashSet<String>>,
    owned: &HashMap<String, u32>,
    exact_recipe: bool,
) -> Option<SetArbitrageRow> {
    if recipe.parts.len() < 2 {
        return None;
    }
    let priced = |slug: &str| by_slug.get(slug).filter(|m| m.median.is_finite() && m.median > 0.0);
    let daily = |volume: f64| if window_days == 0 { 0.0 } else { volume / f64::from(window_days) };
    let set = priced(&recipe.set.slug)?;
    let parts = recipe
        .parts
        .iter()
        .map(|&(item, qty)| {
            let sold = priced(&item.slug)?;
            Some(SetPartLine {
                name: item.name.clone(),
                slug: item.slug.clone(),
                qty,
                unit_price: sold.median,
                total_price: sold.median * f64::from(qty),
                volume: sold.volume,
                daily_volume: daily(sold.volume),
                owned: owned.get(&item.slug).copied().unwrap_or(0),
            })
        })
        .collect::<Option<Vec<_>>>()?;

    let set_price = set.median;
    let parts_sum: f64 = parts.iter().map(|p| p.total_price).sum();
    let diff = set_price - parts_sum;
    let margin_pct = gap_margin_pct(set_price, parts_sum);
    let total_part_copies: u32 = parts.iter().map(|p| p.qty).sum();
    let owned_copies: u32 = parts.iter().map(|p| p.owned.min(p.qty)).sum();
    let missing_cost: f64 = parts.iter().map(|p| f64::from(p.qty - p.owned.min(p.qty)) * p.unit_price).sum();
    let set_daily_vol = daily(set.volume);
    let slowest = parts.iter().min_by(|a, b| a.daily_volume.total_cmp(&b.daily_volume))?;
    let (bottleneck_daily_vol, bottleneck_part) = if set_daily_vol < slowest.daily_volume {
        (set_daily_vol, recipe.set.name.clone())
    } else {
        (slowest.daily_volume, slowest.name.clone())
    };
    let clear = margin_pct >= SET_MIN_MARGIN_PCT;
    let verdict = if clear && diff >= SET_MIN_DIFF {
        "assemble"
    } else if clear && diff <= -SET_MIN_DIFF {
        "partOut"
    } else {
        "fair"
    };

    debug_assert!(parts.len() >= 2 && total_part_copies as usize >= parts.len(), "set_row: {parts:?}");
    debug_assert!(set_price > 0.0 && parts.iter().all(|p| p.unit_price > 0.0), "set_row: {set_price} {parts:?}");
    debug_assert!((parts_sum - parts.iter().map(|p| p.unit_price * f64::from(p.qty)).sum::<f64>()).abs() < 1e-6);
    debug_assert!((set_price - parts_sum - diff).abs() < 1e-6);
    debug_assert!(owned_copies <= total_part_copies);

    Some(SetArbitrageRow {
        name: recipe.set.name.clone(),
        slug: recipe.set.slug.clone(),
        set_price,
        parts_sum,
        diff,
        margin_pct,
        profit_per_trade: diff.abs() / (f64::from(total_part_copies) + 1.0),
        set_volume: set.volume,
        set_daily_vol,
        bottleneck_daily_vol,
        bottleneck_part,
        liquidity: liquidity(bottleneck_daily_vol).into(),
        verdict: verdict.into(),
        vaulted: open.is_some_and(|open| !parts.iter().any(|p| open.contains(&p.slug))),
        exact_recipe,
        total_part_copies,
        owned_copies,
        missing_cost,
        parts,
    })
}

/// Every prime set, and whether the parts come from the real recipes.
fn prime_sets(input: &Inputs) -> (Vec<SetParts<'_>>, bool) {
    if input.game_recipes.is_empty() {
        (catalog_sets(&input.catalog), false)
    } else {
        (recipe_sets(&input.game_items, &input.game_recipes, &input.catalog), true)
    }
}

/// What each prime set sells for against its parts sold one by one.
fn set_arbitrage(input: &Inputs, all: &[MarketMover]) -> Vec<SetArbitrageRow> {
    let (sets, exact) = prime_sets(input);
    let by_slug: HashMap<&str, &MarketMover> = all.iter().map(|m| (m.slug.as_str(), m)).collect();
    let open = open_drops(&input.drops, &input.catalog);
    let mut seen = HashSet::new();
    let mut rows: Vec<SetArbitrageRow> = sets
        .iter()
        .filter(|s| seen.insert(s.set.slug.as_str()))
        .filter_map(|s| set_row(s, &by_slug, input.window_days, open.as_ref(), &input.owned_parts, exact))
        .collect();
    rows.sort_by(|a, b| b.diff.abs().total_cmp(&a.diff.abs()).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// Market slug → tradable prime items in the inventory. A leveled weapon or
/// frame cannot be traded, so it does not count.
fn owned_parts(
    inventory: &HashMap<String, OwnedItem>,
    game: &HashMap<String, GameItem>,
    catalog: &Catalog,
) -> HashMap<String, u32> {
    let mut owned: HashMap<String, u32> = HashMap::new();
    for (unique_name, item) in inventory {
        if item.amount <= 0 || item.mastery_rank.unwrap_or(0) > 0 {
            continue;
        }
        let name = match game.get(unique_name) {
            Some(g) if item.name.is_empty() => &g.name,
            _ => &item.name,
        };
        let Some((market, _)) = catalog.resolve(unique_name, name) else { continue };
        if market.has_tag("prime") {
            let count = owned.entry(market.slug.clone()).or_default();
            *count = count.saturating_add(u32::try_from(item.amount).unwrap_or(u32::MAX));
        }
    }
    owned
}

/// Market slug → unranked mods and arcanes in the inventory: a ranked copy sells
/// at another price.
fn owned_mods(
    inventory: &HashMap<String, OwnedItem>,
    game: &HashMap<String, GameItem>,
    catalog: &Catalog,
) -> HashMap<String, u32> {
    let mut owned: HashMap<String, u32> = HashMap::new();
    for (unique_name, item) in inventory {
        let count = u32::try_from(item.unranked()).unwrap_or(0);
        if count == 0 {
            continue;
        }
        let name = match game.get(unique_name) {
            Some(g) if item.name.is_empty() => &g.name,
            _ => &item.name,
        };
        let Some((market, _)) = catalog.resolve(unique_name, name) else { continue };
        if market.has_tag("mod") || market.has_tag("arcane_enhancement") {
            let total = owned.entry(market.slug.clone()).or_default();
            *total = total.saturating_add(count);
        }
    }
    owned
}

// ─── Dips and peaks ───────────────────────────────────────────────────────────

/// Linear interpolation between the two nearest ranks; `p` from 0 to 1.
pub(crate) fn percentile(sorted: &[f64], p: f64) -> f64 {
    let Some(last) = sorted.len().checked_sub(1) else { return 0.0 };
    let rank = p.clamp(0.0, 1.0) * last as f64;
    let low = rank.floor() as usize;
    sorted[low] + (sorted[(low + 1).min(last)] - sorted[low]) * (rank - low as f64)
}

/// The figures a signal rests on.
struct PriceStats {
    latest: f64,
    mean: f64,
    dev_pct: f64,
    z_score: f64,
    min: f64,
    max: f64,
    range_pos_pct: f64,
    support: f64,
    resistance: f64,
    vol_trend_pct: f64,
}

/// `None` with fewer than two days. Every price and volume is above 0.
fn price_stats(days: &[DaySample]) -> Option<PriceStats> {
    let [.., before, last] = days else { return None };
    let latest = (before.price * before.volume + last.price * last.volume) / (before.volume + last.volume);
    let count = days.len() as f64;
    let mean = days.iter().map(|d| d.price).sum::<f64>() / count;
    let stddev = (days.iter().map(|d| (d.price - mean).powi(2)).sum::<f64>() / count).sqrt();
    let mut sorted: Vec<f64> = days.iter().map(|d| d.price).collect();
    sorted.sort_by(f64::total_cmp);
    let (min, max) = (sorted[0], sorted[sorted.len() - 1]);
    // With an odd number of days the middle one belongs to neither half.
    let half = days.len() / 2;
    let volume = |days: &[DaySample]| days.iter().map(|d| d.volume).sum::<f64>();
    let (earlier, later) = (volume(&days[..half]), volume(&days[days.len() - half..]));
    Some(PriceStats {
        latest,
        mean,
        dev_pct: percent(latest - mean, mean),
        z_score: if stddev < MIN_STDDEV { 0.0 } else { (latest - mean) / stddev },
        min,
        max,
        range_pos_pct: percent(latest - min, max - min).clamp(0.0, 100.0),
        support: percentile(&sorted, 0.2),
        resistance: percentile(&sorted, 0.8),
        vol_trend_pct: percent(later - earlier, earlier),
    })
}

/// The signal and, for the user, why.
fn price_signal(s: &PriceStats) -> Option<(&'static str, String)> {
    let level = |side: &str| {
        format!("Now {:.1}p, {:.0}% {side} the period average ({:.1}p)", s.latest, s.dev_pct.abs(), s.mean)
    };
    if s.z_score <= -1.2 && s.dev_pct <= -12.0 && s.range_pos_pct <= 25.0 {
        let level = level("below");
        Some(("strongBuy", format!("{level} and near the period low (z {:.1}). Support ~{:.1}p.", s.z_score, s.support)))
    } else if s.z_score <= -0.75 && s.dev_pct <= -7.0 && s.range_pos_pct <= 35.0 {
        let level = level("below");
        Some(("buyDip", format!("{level} (z {:.1}). Support ~{:.1}p; consider buying in stages.", s.z_score, s.support)))
    } else if s.z_score >= 1.2 && s.dev_pct >= 12.0 && s.range_pos_pct >= 80.0 {
        let level = level("above");
        Some((
            "sellPeak",
            format!("{level} and near the peak (z {:+.1}). Resistance ~{:.1}p; a good time to sell off stock.", s.z_score, s.resistance),
        ))
    } else if s.z_score >= 0.75 && s.dev_pct >= 8.0 && s.vol_trend_pct > 10.0 {
        let level = level("above");
        Some(("watchRise", format!("{level} and volume is up {:.0}%: demand is rising.", s.vol_trend_pct)))
    } else {
        None
    }
}

/// Liquid items that trade well below or above their average in the window.
fn stockpile_signals(input: &Inputs, all: &[MarketMover]) -> Vec<StockpileRow> {
    if input.sampled_days < MIN_SIGNAL_DAYS {
        return Vec::new();
    }
    // Without both drop tables nothing can be called vaulted.
    let open = open_drops(&input.drops, &input.catalog);
    let nodes = open.is_some().then(|| relic_nodes(&input.drops.missions));
    let is_open = |slug: &str| open.as_ref().is_none_or(|o| o.contains(slug));
    let (sets, _) = prime_sets(input);
    let set_parts: HashMap<&str, &[(&MarketItem, u32)]> =
        sets.iter().filter(|s| !s.parts.is_empty()).map(|s| (s.set.slug.as_str(), s.parts.as_slice())).collect();
    let count = |owned: &HashMap<String, u32>, slug: &str| owned.get(slug).copied().unwrap_or(0);

    let mut buys: Vec<StockpileRow> = Vec::new();
    let mut sells: Vec<StockpileRow> = Vec::new();
    for item in all.iter().filter(|m| STOCKPILE_CATEGORIES.contains(&m.category.as_ref())) {
        let Some(days) = input.daily.get(&item.name).filter(|d| d.len() >= MIN_SIGNAL_DAYS as usize) else { continue };
        let Some(stats) = price_stats(days) else { continue };
        // A sampled day without a sale counts as one of volume 0.
        let avg_daily_vol = days.iter().map(|d| d.volume).sum::<f64>() / f64::from(input.sampled_days);
        if stats.latest < MIN_SIGNAL_PRICE || avg_daily_vol < MIN_SIGNAL_DAILY_VOL {
            continue;
        }
        let Some((signal, signal_reason)) = price_signal(&stats) else { continue };

        let slug = item.slug.as_str();
        let (vaulted, owned) = match item.category.as_ref() {
            "primeSet" => set_parts.get(slug).map_or((false, 0), |parts| {
                let complete = parts.iter().map(|(p, qty)| count(&input.owned_parts, &p.slug) / (*qty).max(1)).min();
                (!parts.iter().any(|(p, _)| is_open(&p.slug)), complete.unwrap_or(0))
            }),
            "primePart" => (!is_open(slug), count(&input.owned_parts, slug)),
            "relic" => {
                let relic = item.name.strip_suffix(" Relic").unwrap_or(&item.name);
                // Requiem relics come from outside the mission table and are never vaulted.
                let vaulted = !relic.starts_with("Requiem ") && nodes.as_ref().is_some_and(|n| !n.contains_key(relic));
                (vaulted, input.owned_relics.get(relic).map_or(0, |o| o.total))
            }
            _ => (false, count(&input.owned_mods, slug)),
        };

        debug_assert!(
            stats.min <= stats.latest + 1e-6 && stats.latest <= stats.max + 1e-6,
            "{}: {} is not within {}..{}",
            item.name,
            stats.latest,
            stats.min,
            stats.max
        );
        debug_assert!((0.0..=100.0).contains(&stats.range_pos_pct), "{}: {}", item.name, stats.range_pos_pct);
        debug_assert!(stats.support <= stats.resistance + 1e-6, "{}: {} > {}", item.name, stats.support, stats.resistance);
        debug_assert!(days.windows(2).all(|d| d[0].date < d[1].date), "{}: {days:?}", item.name);

        let row = StockpileRow {
            name: item.name.clone(),
            slug: item.slug.clone(),
            category: item.category.clone(),
            signal: signal.into(),
            signal_reason,
            latest_price: stats.latest,
            sma_price: stats.mean,
            dev_pct: stats.dev_pct,
            z_score: stats.z_score,
            period_min: stats.min,
            period_max: stats.max,
            range_pos_pct: stats.range_pos_pct,
            support_price: stats.support,
            resistance_price: stats.resistance,
            avg_daily_vol,
            vol_trend_pct: stats.vol_trend_pct,
            vaulted,
            owned,
            history: days
                .iter()
                .map(|d| HistoryPoint { date: d.date.format("%Y-%m-%d").to_string(), price: d.price, volume: d.volume })
                .collect(),
        };
        if matches!(signal, "strongBuy" | "buyDip") {
            buys.push(row);
        } else {
            sells.push(row);
        }
    }

    // The clear signal first, then the wider deviation. `all` is sorted by name
    // and the sort is stable, so ties come out the same every time.
    for (list, clear, cap) in
        [(&mut buys, "strongBuy", TOP_STOCKPILE_BUYS), (&mut sells, "sellPeak", TOP_STOCKPILE - TOP_STOCKPILE_BUYS)]
    {
        list.sort_by(|a, b| {
            (b.signal == clear).cmp(&(a.signal == clear)).then_with(|| b.z_score.abs().total_cmp(&a.z_score.abs()))
        });
        list.truncate(cap);
    }
    buys.append(&mut sells);
    buys
}

// ─── Standing and ducats ──────────────────────────────────────────────────────

/// Price and daily sales of an item in the form it is bought in.
#[derive(Clone, Copy)]
struct Sales {
    price: f64,
    daily: f64,
}

/// Market slug → sales. A mod of which only ranked copies sold is left out: their
/// price says nothing about the unranked one.
fn sales_by_slug(input: &Inputs) -> HashMap<&str, Sales> {
    let days = f64::from(input.sampled_days.max(1));
    input
        .aggregates
        .iter()
        .filter_map(|(name, sum)| {
            let item = input.catalog.by_name(name)?;
            let ranked = (item.has_tag("mod") || item.has_tag("arcane_enhancement")) && !item.has_subtypes;
            let (price, volume) = match sum.base_price() {
                Some(price) => (price, sum.base_volume),
                None if ranked => return None,
                None => (sum.price(), sum.volume),
            };
            (price.is_finite() && price > 0.0).then_some((item.slug.as_str(), Sales { price, daily: volume / days }))
        })
        .collect()
}

/// What each syndicate item sells for, most expensive first.
fn syndicate_offers(catalog: &Catalog, sales: &HashMap<&str, Sales>) -> Vec<SyndicateOfferRow> {
    let by_key: HashMap<String, &MarketItem> = catalog.items().iter().map(|i| (slug_key(&i.slug), i)).collect();
    let mut rows: Vec<SyndicateOfferRow> = SYNDICATE_OFFERS
        .iter()
        .filter_map(|offer| {
            let item = by_key.get(&slug_key(offer.slug))?;
            let sold = sales.get(item.slug.as_str())?;
            Some(SyndicateOfferRow {
                name: item.name.clone(),
                slug: item.slug.clone(),
                kind: offer.kind,
                warframe: offer.warframe.map(Cow::Borrowed),
                syndicates: offer.syndicates.iter().copied().map(Cow::Borrowed).collect(),
                standing_cost: offer.standing_cost,
                median: sold.price,
                daily_volume: sold.daily,
                plat_per_25k: if offer.is_stock_currency {
                    0.0
                } else {
                    sold.price * 25_000.0 / f64::from(offer.standing_cost)
                },
                liquidity: liquidity(sold.daily).into(),
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        b.median
            .total_cmp(&a.median)
            .then_with(|| b.daily_volume.total_cmp(&a.daily_volume))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

/// The prime parts Baro's kiosk takes, most ducats per platinum first.
fn ducanator(catalog: &Catalog, sales: &HashMap<&str, Sales>, owned: &HashMap<String, u32>) -> Vec<DucanatorRow> {
    let mut rows: Vec<DucanatorRow> = catalog
        .items()
        .iter()
        // A set trades as its parts; the kiosk does not know it.
        .filter(|i| i.has_tag("prime") && !i.has_tag("set"))
        .filter_map(|item| {
            let ducats = item.ducats.filter(|d| *d > 0)?;
            let sold = sales.get(item.slug.as_str())?;
            Some(DucanatorRow {
                name: item.name.clone(),
                slug: item.slug.clone(),
                ducats,
                median: sold.price,
                daily_volume: sold.daily,
                ducats_per_plat: f64::from(ducats) / sold.price,
                plat_per_100_ducats: sold.price * 100.0 / f64::from(ducats),
                owned: owned.get(&item.slug).copied().unwrap_or(0),
            })
        })
        .collect();
    rows.sort_by(|a, b| b.ducats_per_plat.total_cmp(&a.ducats_per_plat).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// Baro Ki'Teer's schedule and stock.
#[derive(Clone, Debug, Default)]
pub struct VoidTrader {
    /// As of the download, which the dates outlast.
    active: Option<bool>,
    location: String,
    activation: Option<DateTime<Utc>>,
    expiry: Option<DateTime<Utc>>,
    items: Vec<TraderItem>,
}

#[derive(Clone, Debug, Default)]
struct TraderItem {
    /// The game's path, as in the inventory; may be empty.
    unique_name: String,
    name: String,
    ducats: u32,
    credits: u64,
    owned: u32,
}

/// A field or an item of an unexpected form is skipped, but an answer that says
/// nothing about his visit is an error.
fn parse_void_trader(bytes: &[u8]) -> Result<VoidTrader, String> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default, deserialize_with = "lenient")]
        active: Option<bool>,
        #[serde(default, deserialize_with = "lenient")]
        location: Option<String>,
        #[serde(default, deserialize_with = "lenient")]
        activation: Option<DateTime<Utc>>,
        #[serde(default, deserialize_with = "lenient")]
        expiry: Option<DateTime<Utc>>,
        #[serde(default, deserialize_with = "lenient")]
        inventory: Option<Vec<serde_json::Value>>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RawItem {
        #[serde(default, deserialize_with = "lenient")]
        unique_name: Option<String>,
        item: String,
        #[serde(default, deserialize_with = "lenient")]
        ducats: Option<u32>,
        #[serde(default, deserialize_with = "lenient")]
        credits: Option<u64>,
    }
    let raw: Raw = parse_json(bytes)?;
    if raw.active.is_none() && (raw.activation.is_none() || raw.expiry.is_none()) {
        return Err("no visit information".into());
    }
    let mut seen = HashSet::new();
    let items = raw
        .inventory
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| serde_json::from_value::<RawItem>(v).ok())
        .filter(|i| !i.item.trim().is_empty() && seen.insert(i.item.clone()))
        .map(|i| TraderItem {
            // Shops name an item by its path under /StoreItems/.
            unique_name: i.unique_name.unwrap_or_default().replacen("/StoreItems/", "/", 1),
            name: i.item.trim().to_string(),
            ducats: i.ducats.unwrap_or(0),
            credits: i.credits.unwrap_or(0),
            owned: 0,
        })
        .collect();
    Ok(VoidTrader {
        active: raw.active,
        location: raw.location.unwrap_or_default(),
        activation: raw.activation,
        expiry: raw.expiry,
        items,
    })
}

/// Notes how many copies of Baro's items the inventory holds, by path or by name.
/// Leveled weapons and ranked mods count: the question is whether to buy one.
fn count_owned(trader: &mut VoidTrader, inventory: &HashMap<String, OwnedItem>, game: &HashMap<String, GameItem>) {
    if trader.items.is_empty() {
        return;
    }
    let mut by_name: HashMap<String, u32> = HashMap::new();
    let amount = |item: &OwnedItem| u32::try_from(item.amount.max(0)).unwrap_or(u32::MAX);
    for (unique_name, item) in inventory.iter().filter(|(_, i)| i.amount > 0) {
        let name = match game.get(unique_name) {
            Some(g) if item.name.is_empty() => &g.name,
            _ => &item.name,
        };
        if !name.is_empty() {
            let count = by_name.entry(name.trim().to_lowercase()).or_default();
            *count = count.saturating_add(amount(item));
        }
    }
    for item in &mut trader.items {
        let by_path = inventory.get(&item.unique_name).map_or(0, amount);
        item.owned = by_path.max(by_name.get(&item.name.to_lowercase()).copied().unwrap_or(0));
    }
}

/// How many ducats a platinum buys: the median of the best parts that sell daily.
fn ducats_per_plat(ducanator: &[DucanatorRow]) -> f64 {
    let mut best: Vec<f64> = ducanator
        .iter()
        .filter(|r| r.daily_volume >= LIQUID_MEDIUM_PER_DAY)
        .map(|r| r.ducats_per_plat)
        .take(DUCAT_RATE_PARTS)
        .collect();
    if best.is_empty() {
        return FALLBACK_DUCATS_PER_PLAT;
    }
    best.sort_by(f64::total_cmp);
    percentile(&best, 0.5)
}

fn baro_verdict(net_profit: f64, cost: f64) -> BaroVerdict {
    if net_profit >= BARO_MIN_PROFIT && net_profit >= cost * BARO_MARGIN {
        BaroVerdict::BuyProfit
    } else if net_profit >= -cost * BARO_MARGIN {
        BaroVerdict::BuyFair
    } else {
        BaroVerdict::Skip
    }
}

/// Whether Baro is here at `now` and what his items are worth against their ducats.
fn baro_report(
    trader: &VoidTrader,
    now: DateTime<Utc>,
    catalog: &Catalog,
    sales: &HashMap<&str, Sales>,
    ducanator: &[DucanatorRow],
) -> BaroReport {
    // The dates decide: the flag may be from before he came or left.
    let active = match (trader.activation, trader.expiry) {
        (Some(from), Some(to)) => from <= now && now < to,
        _ => trader.active.unwrap_or(false),
    };
    let rate = ducats_per_plat(ducanator);
    let row = |item: &TraderItem| {
        let market = catalog.by_ref(&item.unique_name).or_else(|| catalog.resolve_trade_name(&item.name).map(|(m, _)| m));
        let sold = market.and_then(|m| sales.get(m.slug.as_str()));
        let cost = f64::from(item.ducats) / rate;
        let net_profit = sold.map(|s| s.price - cost);
        BaroItemRow {
            name: item.name.clone(),
            slug: market.map(|m| m.slug.clone()),
            ducats: item.ducats,
            credits: item.credits,
            tradable: market.is_some(),
            median_price: sold.map(|s| s.price),
            daily_volume: sold.map_or(0.0, |s| s.daily),
            plat_per_100_ducats: sold.filter(|_| item.ducats > 0).map(|s| s.price * 100.0 / f64::from(item.ducats)),
            implied_plat_cost: market.map(|_| cost),
            net_profit,
            owned: item.owned,
            verdict: match net_profit {
                _ if market.is_none() => BaroVerdict::Untradable,
                Some(profit) => baro_verdict(profit, cost),
                None => BaroVerdict::Skip,
            },
        }
    };
    let mut items: Vec<BaroItemRow> = if active { trader.items.iter().map(row).collect() } else { Vec::new() };
    // Unpriced ones after all others, untradable ones last.
    let rank = |r: &BaroItemRow| (r.tradable, r.net_profit.unwrap_or(f64::NEG_INFINITY));
    items.sort_by(|a, b| {
        let ((a_trades, a_profit), (b_trades, b_profit)) = (rank(a), rank(b));
        b_trades.cmp(&a_trades).then_with(|| b_profit.total_cmp(&a_profit)).then_with(|| a.name.cmp(&b.name))
    });
    BaroReport {
        active,
        location: trader.location.clone(),
        activation: trader.activation,
        expiry: trader.expiry,
        implied_ducats_per_plat: Some(rate),
        items,
    }
}

// ─── Prime Resurgence ─────────────────────────────────────────────────────────

/// Varzia's rotation and the relics in it.
#[derive(Clone, Debug, Default)]
pub struct VaultTrader {
    /// As of the download, which the dates outlast.
    active: Option<bool>,
    activation: Option<DateTime<Utc>>,
    expiry: Option<DateTime<Utc>>,
    /// Name without " Relic" → price in Aya, each relic once.
    relics: Vec<(String, u32)>,
}

/// "Lith G9 Relic" or "Lith G9 Intact" → "Lith G9"; `None` for anything else.
fn vault_relic_name(item: &str) -> Option<String> {
    let full = split_relic_name(item).map_or_else(|| item.trim().to_string(), |(relic, _)| relic);
    full.strip_suffix(" Relic").map(str::to_string)
}

/// As lenient as [`parse_void_trader`]. Bundles and cosmetics, which cost Regal
/// Aya, are left out.
fn parse_vault_trader(bytes: &[u8]) -> Result<VaultTrader, String> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default, deserialize_with = "lenient")]
        active: Option<bool>,
        #[serde(default, deserialize_with = "lenient")]
        activation: Option<DateTime<Utc>>,
        #[serde(default, deserialize_with = "lenient")]
        expiry: Option<DateTime<Utc>>,
        #[serde(default, deserialize_with = "lenient")]
        inventory: Option<Vec<serde_json::Value>>,
    }
    #[derive(Deserialize)]
    struct RawItem {
        item: String,
        #[serde(default, deserialize_with = "lenient")]
        aya: Option<u32>,
        #[serde(default, deserialize_with = "lenient")]
        cost: Option<u32>,
        #[serde(default, deserialize_with = "lenient")]
        ducats: Option<u32>,
    }
    let raw: Raw = parse_json(bytes)?;
    if raw.active.is_none() && (raw.activation.is_none() || raw.expiry.is_none()) {
        return Err("no rotation information".into());
    }
    let mut seen = HashSet::new();
    let relics = raw
        .inventory
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| serde_json::from_value::<RawItem>(v).ok())
        .filter_map(|i| {
            let name = vault_relic_name(&i.item)?;
            // A relic without a price costs the usual single Aya.
            let aya = [i.aya, i.cost, i.ducats].into_iter().flatten().find(|c| *c > 0).unwrap_or(1);
            seen.insert(name.clone()).then_some((name, aya))
        })
        .collect();
    Ok(VaultTrader { active: raw.active, activation: raw.activation, expiry: raw.expiry, relics })
}

/// "Mesa Prime Systems Blueprint" → "Mesa Prime Set".
fn set_of_part(part: &str) -> Option<String> {
    part.split_once(" Prime ").map(|(product, _)| format!("{product} Prime Set"))
}

/// From the first two days with sales to the last two, by volume. `None` when
/// they are too close together to call it a month.
fn month_change_pct(days: &[DaySample]) -> Option<f64> {
    let [first, second, .., before, last] = days else { return None };
    if (last.date - first.date).num_days() < MONTH_MIN_SPAN_DAYS {
        return None;
    }
    let mean = |a: &DaySample, b: &DaySample| (a.price * a.volume + b.price * b.volume) / (a.volume + b.volume);
    let (then, now) = (mean(first, second), mean(before, last));
    Some(percent(now - then, then))
}

/// What Varzia's relics return per Aya at `now`, and the sets they hold.
fn build_varzia_report(
    vault: &VaultTrader,
    now: DateTime<Utc>,
    advisor: &[RelicAdvisorRow],
    catalog: &Catalog,
    sales: &HashMap<&str, Sales>,
    daily: &DailyPrices,
) -> VarziaReport {
    // The dates decide: the flag may be from before the rotation changed.
    let active = match (vault.activation, vault.expiry) {
        (Some(from), Some(to)) => from <= now && now < to,
        (_, to) => vault.active.unwrap_or(false) && to.is_none_or(|to| now < to),
    };
    let days_left = vault.expiry.map(|to| (to - now).num_seconds() as f64 / 86_400.0);
    let ending_soon = active && days_left.is_some_and(|d| d > 0.0 && d <= VARZIA_ENDING_DAYS);

    let by_name: HashMap<&str, &RelicAdvisorRow> = advisor.iter().map(|r| (r.name.as_str(), r)).collect();
    let on_sale: Vec<(&RelicAdvisorRow, u32)> = if active {
        vault.relics.iter().filter_map(|(name, aya)| Some((*by_name.get(name.as_str())?, *aya))).collect()
    } else {
        Vec::new()
    };

    let mut relics: Vec<VarziaRelicRow> = on_sale
        .iter()
        .map(|&(relic, aya_cost)| {
            debug_assert!(aya_cost > 0, "{} is free", relic.name);
            let aya = f64::from(aya_cost);
            // The rewards come most valuable first.
            let top = relic.rewards.first().filter(|r| r.price > 0.0);
            VarziaRelicRow {
                name: relic.name.clone(),
                slug: relic.slug.clone(),
                aya_cost,
                solo_intact_ev: relic.solo_intact_ev,
                radshare_ev: relic.radshare_ev,
                sealed_intact_price: relic.sealed_intact_price,
                plat_per_aya_radshare: relic.radshare_ev / aya,
                plat_per_aya_sealed: relic.sealed_intact_price.map(|p| p / aya),
                top_reward: top.map(|r| r.name.clone()),
                top_reward_slug: top.and_then(|r| r.slug.clone()),
                top_reward_price: top.map(|r| r.price),
                owned_total: relic.owned.total,
            }
        })
        .collect();
    relics.sort_by(|a, b| b.plat_per_aya_radshare.total_cmp(&a.plat_per_aya_radshare).then_with(|| a.name.cmp(&b.name)));

    let names: HashSet<String> =
        on_sale.iter().flat_map(|(relic, _)| &relic.rewards).filter_map(|r| set_of_part(&r.name)).collect();
    let mut featured_sets: Vec<VarziaSetRow> = names
        .iter()
        .filter_map(|name| {
            let set = catalog.by_name(name)?;
            let sold = sales.get(set.slug.as_str())?;
            Some(VarziaSetRow {
                name: set.name.clone(),
                slug: set.slug.clone(),
                median: sold.price,
                daily_volume: sold.daily,
                change_30d_pct: daily.get(&set.name).and_then(|days| month_change_pct(days)),
                ending_soon,
            })
        })
        .collect();
    featured_sets.sort_by(|a, b| b.median.total_cmp(&a.median).then_with(|| a.name.cmp(&b.name)));

    VarziaReport { active, expiry: vault.expiry, days_left, ending_soon, relics, featured_sets }
}

// ─── Endo and Vosfor ──────────────────────────────────────────────────────────

/// The rarity FrameForge's item list has for a mod or an arcane.
fn game_rarity(input: &Inputs, item: &MarketItem) -> Option<Rarity> {
    input.game_items.get(&item.game_ref)?.rarity.as_deref().and_then(Rarity::parse)
}

fn arcane_rarity(input: &Inputs, item: &MarketItem) -> Option<Rarity> {
    game_rarity(input, item).or_else(|| pack_rarity(&item.slug))
}

/// What buying each mod unranked and selling it at its highest rank brings in.
fn build_mod_flips(input: &Inputs, scale: f64) -> Vec<ModFlipRow> {
    let days = f64::from(input.sampled_days.max(1));
    let mut rows: Vec<ModFlipRow> = input
        .aggregates
        .iter()
        .filter_map(|(name, sum)| {
            let item = input.catalog.by_name(name)?;
            // What has subtypes is a riven.
            if !item.has_tag("mod") || item.has_tag("arcane_enhancement") || item.has_subtypes {
                return None;
            }
            let max_rank = item.max_rank.filter(|r| *r >= MIN_FLIP_RANK)?;
            let r0_price = sum.base_price()?;
            let (r10_price, r10_sold) = sum.at_top_rank(max_rank)?;
            let rarity = game_rarity(input, item).unwrap_or_else(|| Rarity::of_unknown_mod(&item.slug));
            let endo = endo_cost(rarity, max_rank);
            let dissolve_endo = dissolve_endo(rarity, max_rank);
            let flip_profit = r10_price - r0_price;
            let plat_per_1k_endo = flip_profit * 1000.0 / f64::from(endo);
            let r10_daily_vol = r10_sold / days;
            Some(ModFlipRow {
                name: item.name.clone(),
                slug: item.slug.clone(),
                rarity,
                max_rank,
                high_credit_tax: rarity == Rarity::Legendary,
                r0_price,
                r10_price,
                r0_volume: sum.base_volume * scale,
                r10_volume: r10_sold * scale,
                r10_daily_vol,
                endo_cost: endo,
                credit_cost: credit_cost(endo),
                dissolve_endo,
                flip_profit,
                roi_pct: percent(flip_profit, r0_price),
                plat_per_1k_endo,
                endo_per_plat: dissolve_endo / r10_price,
                liquidity: liquidity(r10_daily_vol).into(),
                value_score: plat_per_1k_endo * r10_daily_vol.sqrt(),
            })
        })
        .collect();
    rows.sort_by(|a, b| b.plat_per_1k_endo.total_cmp(&a.plat_per_1k_endo).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// Each arcane at its highest rank against the unranked copies that make one.
fn build_arcane_arbitrage(input: &Inputs, scale: f64) -> Vec<ArcaneArbitrageRow> {
    let days = f64::from(input.sampled_days.max(1));
    let mut rows: Vec<ArcaneArbitrageRow> = input
        .aggregates
        .iter()
        .filter_map(|(name, sum)| {
            let item = input.catalog.by_name(name).filter(|i| i.has_tag("arcane_enhancement"))?;
            let max_rank = item.max_rank.filter(|r| *r >= MIN_ARCANE_RANK)?;
            let r0_price = sum.base_price();
            let (max_price, max_sold) = sum.at_top_rank(max_rank).unzip();
            if r0_price.is_none() && max_price.is_none() {
                return None;
            }
            let max_sold = max_sold.unwrap_or(0.0);
            let copies = copies_needed(max_rank);
            let r0_total_cost = r0_price.map(|p| p * f64::from(copies));
            let both = max_price.zip(r0_total_cost);
            let diff = both.map(|(max, parts)| max - parts);
            let margin_pct = both.map(|(max, parts)| gap_margin_pct(max, parts));
            let verdict = match diff.zip(margin_pct) {
                None => ArcaneVerdict::Partial,
                Some((_, margin)) if margin < SET_MIN_MARGIN_PCT => ArcaneVerdict::Fair,
                Some((diff, _)) if diff >= SET_MIN_DIFF => ArcaneVerdict::MergeSell,
                Some((diff, _)) if diff <= -SET_MIN_DIFF => ArcaneVerdict::SellR0,
                Some(_) => ArcaneVerdict::Fair,
            };
            let base_vosfor = arcane_rarity(input, item).map(vosfor_value);
            Some(ArcaneArbitrageRow {
                name: item.name.clone(),
                slug: item.slug.clone(),
                max_rank,
                copies_to_max: copies,
                r0_price,
                max_price,
                r0_volume: sum.base_volume * scale,
                max_volume: max_sold * scale,
                r0_daily_vol: sum.base_volume / days,
                max_daily_vol: max_sold / days,
                r0_total_cost,
                max_unit_equiv: max_price.map(|p| p / f64::from(copies)),
                diff,
                margin_pct,
                verdict,
                base_vosfor,
                max_vosfor: base_vosfor.map(|v| v * copies),
                vosfor_per_plat: base_vosfor.zip(r0_price).map(|(v, price)| f64::from(v) / price),
            })
        })
        .collect();
    // Those without both prices last.
    let key = |r: &ArcaneArbitrageRow| r.diff.unwrap_or(f64::NEG_INFINITY);
    rows.sort_by(|a, b| key(b).total_cmp(&key(a)).then_with(|| a.name.cmp(&b.name)));
    rows
}

/// What 200 Vosfor bring in from each of Loid's collections.
fn build_arcane_packs(input: &Inputs, sales: &HashMap<&str, Sales>) -> Vec<ArcanePackRow> {
    let by_slug: HashMap<&str, &MarketItem> = input.catalog.items().iter().map(|i| (i.slug.as_str(), i)).collect();
    let mut rows: Vec<ArcanePackRow> = PACKS
        .iter()
        .map(|pack| {
            let rarities: Vec<Rarity> = pack
                .arcanes
                .iter()
                .map(|(slug, listed)| by_slug.get(slug).and_then(|i| game_rarity(input, i)).unwrap_or(*listed))
                .collect();
            let mut items: Vec<ArcanePackItem> = pack
                .arcanes
                .iter()
                .zip(rarities.iter().zip(drop_chances(&rarities)))
                .map(|((slug, _), (rarity, chance))| {
                    let item = by_slug.get(slug);
                    let sold = sales.get(slug);
                    ArcanePackItem {
                        name: item.map_or_else(|| title_case(&slug.replace('_', " ")), |i| i.name.clone()),
                        slug: slug.to_string(),
                        tier: *rarity,
                        drop_chance_pct: chance * 100.0,
                        unit_price: sold.map_or(0.0, |s| s.price),
                        daily_volume: sold.map_or(0.0, |s| s.daily),
                        base_vosfor: vosfor_value(*rarity),
                        copies_to_max: copies_needed(item.and_then(|i| i.max_rank).unwrap_or(5)),
                    }
                })
                .collect();
            items.sort_by(|a, b| b.unit_price.total_cmp(&a.unit_price).then_with(|| a.name.cmp(&b.name)));
            let drops: Vec<Drop> = items
                .iter()
                .map(|i| Drop {
                    chance: i.drop_chance_pct / 100.0,
                    price: i.unit_price,
                    daily_volume: i.daily_volume,
                    vosfor: f64::from(i.base_vosfor),
                })
                .collect();
            let ev = calc_pack_ev(&drops, PACK_MIN_PRICE, PACK_MIN_DAILY);
            ArcanePackRow {
                key: pack.key.into(),
                name: pack.name.into(),
                arcane_count: items.len(),
                priced_count: items.iter().filter(|i| i.unit_price > 0.0).count(),
                // From 0.0: an empty float sum is -0.0.
                legendary_chance_pct: items
                    .iter()
                    .filter(|i| i.tier == Rarity::Legendary)
                    .fold(0.0, |sum, i| sum + i.drop_chance_pct),
                direct_ev: ev.direct_ev,
                recycle_fraction: ev.recycle_fraction,
                total_ev: ev.total_ev,
                plat_per_1k_vosfor: ev.plat_per_1k_vosfor,
                items,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.plat_per_1k_vosfor.total_cmp(&a.plat_per_1k_vosfor).then_with(|| a.name.cmp(&b.name)));
    rows
}

// ─── Platinum per hour ────────────────────────────────────────────────────────

/// Typical minutes of a mission that ends after its objective.
fn single_run_minutes(mode: &str) -> f64 {
    match mode {
        "Capture" => 1.5,
        "Rescue" | "Exterminate" | "Sabotage" => 3.0,
        "Mobile Defense" | "Hive" => 4.5,
        _ => 3.5,
    }
}

/// Label, typical minutes and how often each rotation is rewarded in one cycle of
/// a mission with rotations.
fn rotation_cycle(mode: &str) -> (&'static str, f64, &'static [(&'static str, f64)]) {
    const AABC: &[(&str, f64)] = &[("A", 2.0), ("B", 1.0), ("C", 1.0)];
    const FOUR_ROUNDS: &str = "AABC (4 rounds)";
    match mode {
        // From the fourth round on every round can be a C.
        "Disruption" => ("Rotation C", 2.5, &[("C", 1.0)]),
        // One rotation per vault, all in one run.
        "Spy" => ("3 Vaults (A+B+C)", 4.0, &[("A", 1.0), ("B", 1.0), ("C", 1.0)]),
        "Excavation" => (FOUR_ROUNDS, 12.0, AABC),
        "Sanctuary Onslaught" | "Elite Sanctuary Onslaught" => (FOUR_ROUNDS, 10.0, AABC),
        "Void Cascade" | "Void Flood" => (FOUR_ROUNDS, 14.0, AABC),
        _ => (FOUR_ROUNDS, 20.0, AABC),
    }
}

/// What rewards are worth in platinum.
struct RewardValues<'a> {
    catalog: &'a Catalog,
    sales: &'a HashMap<&'a str, Sales>,
    /// By name without " Relic".
    relics: HashMap<&'a str, &'a RelicAdvisorRow>,
}

impl RewardValues<'_> {
    /// Price of an item that really sells.
    fn liquid_price(&self, slug: &str) -> Option<f64> {
        self.sales.get(slug).filter(|s| s.price >= FARM_MIN_PRICE && s.daily >= FARM_MIN_DAILY).map(|s| s.price)
    }

    /// Slug and value, sealed and in a radshare; `None` for what is worthless.
    fn of(&self, name: &str) -> Option<(&str, f64, f64)> {
        if let Some(relic) = relic_reward_name(name) {
            let row = self.relics.get(relic)?;
            return Some((&row.slug, row.sealed_intact_price.unwrap_or(row.solo_intact_ev), row.radshare_ev));
        }
        let (item, _) = self.catalog.resolve_trade_name(name)?;
        let price = self.liquid_price(&item.slug)?;
        Some((&item.slug, price, price))
    }
}

/// The rewards of one mission cycle, summed up as they are added.
#[derive(Default)]
struct CycleRewards {
    ev_sealed: f64,
    ev_radshare: f64,
    drops: Vec<MissionDropSummary>,
}

impl CycleRewards {
    /// A reward table that is rolled `times` per cycle.
    fn add_table(&mut self, rewards: &[Reward], rotation: Option<&str>, times: f64, values: &RewardValues) {
        for reward in rewards {
            let Some(name) = reward.item_name.as_deref() else { continue };
            let Some(chance) = reward.chance.filter(|c| c.is_finite() && *c > 0.0) else { continue };
            let Some((slug, sealed, radshare)) = values.of(name) else { continue };
            self.ev_sealed += times * chance / 100.0 * sealed;
            self.ev_radshare += times * chance / 100.0 * radshare;
            if sealed > 0.0 {
                self.drops.push(MissionDropSummary {
                    name: name.to_string(),
                    slug: Some(slug.to_string()),
                    chance,
                    value: sealed,
                    rotation: rotation.map(str::to_string),
                });
            }
        }
    }

    /// `None` when nothing in the cycle is worth anything.
    fn into_row(mut self, node: String, game_mode: &str, cycle_label: &str, est_minutes: f64) -> Option<MissionFarmRow> {
        if self.ev_sealed <= 0.0 && self.ev_radshare <= 0.0 {
            return None;
        }
        self.drops.sort_by(|a, b| {
            (b.chance * b.value)
                .total_cmp(&(a.chance * a.value))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.rotation.cmp(&b.rotation))
        });
        self.drops.truncate(DROPS_PER_MISSION);
        let row = MissionFarmRow {
            node,
            game_mode: game_mode.to_string(),
            cycle_label: cycle_label.to_string(),
            est_minutes,
            ev_sealed: self.ev_sealed,
            ev_radshare: self.ev_radshare,
            plat_per_hour_sealed: self.ev_sealed / est_minutes * 60.0,
            plat_per_hour_radshare: self.ev_radshare / est_minutes * 60.0,
            top_drops: self.drops,
        };
        debug_assert!(row.est_minutes > 0.0, "{row:?}");
        debug_assert!(row.ev_sealed >= 0.0 && row.ev_radshare >= 0.0, "{row:?}");
        debug_assert!((row.plat_per_hour_sealed - row.ev_sealed / row.est_minutes * 60.0).abs() < 1e-6, "{row:?}");
        Some(row)
    }
}

/// The Orokin vault run, which DE's mission table does not have.
fn corrupted_vault(values: &RewardValues) -> Option<MissionFarmRow> {
    let chance = 100.0 / CORRUPTED_MODS.len() as f64;
    let mut cycle = CycleRewards::default();
    for item in values.catalog.items().iter().filter(|i| CORRUPTED_MODS.contains(&i.slug.as_str())) {
        let Some(value) = values.liquid_price(&item.slug) else { continue };
        cycle.ev_sealed += chance / 100.0 * value;
        cycle.drops.push(MissionDropSummary {
            name: item.name.clone(),
            slug: Some(item.slug.clone()),
            chance,
            value,
            rotation: None,
        });
    }
    cycle.ev_radshare = cycle.ev_sealed;
    cycle.into_row("Deimos / Orokin Vault (Corrupted)".into(), "Corrupted Vault", "Orokin Vault (4 Dragon Keys)", VAULT_MINUTES)
}

/// Expected platinum per hour of every regular mission, best first. The vault is
/// kept, as the last row if need be, for comparison.
fn mission_farm_planner(
    missions: &Missions,
    relics: &[RelicAdvisorRow],
    catalog: &Catalog,
    sales: &HashMap<&str, Sales>,
) -> Vec<MissionFarmRow> {
    let values = RewardValues { catalog, sales, relics: relics.iter().map(|r| (r.name.as_str(), r)).collect() };
    let mut rows: Vec<MissionFarmRow> = Vec::new();
    for (planet, nodes) in missions {
        for (node, mission) in nodes {
            if mission.is_event == Some(true) {
                continue;
            }
            let mode = mission.game_mode.as_deref().unwrap_or("?");
            let mut cycle = CycleRewards::default();
            let (label, minutes) = match &mission.rewards {
                Rewards::Flat(list) => {
                    cycle.add_table(list, None, 1.0, &values);
                    ("Single run", single_run_minutes(mode))
                }
                Rewards::Rotations(map) => {
                    let (label, minutes, rotations) = rotation_cycle(mode);
                    for (rotation, times) in rotations {
                        if let Some(list) = map.get(*rotation) {
                            cycle.add_table(list, Some(rotation), *times, &values);
                        }
                    }
                    (label, minutes)
                }
                Rewards::Other(_) => continue,
            };
            rows.extend(cycle.into_row(format!("{planet} / {node}"), mode, label, minutes));
        }
    }
    let by_rate = |a: &MissionFarmRow, b: &MissionFarmRow| {
        b.plat_per_hour_sealed.total_cmp(&a.plat_per_hour_sealed).then_with(|| a.node.cmp(&b.node))
    };
    rows.sort_by(by_rate);
    let vault = corrupted_vault(&values);
    rows.truncate(TOP_MISSION_FARMS - usize::from(vault.is_some()));
    rows.extend(vault);
    rows.sort_by(by_rate);
    rows
}

// ─── Rivens ───────────────────────────────────────────────────────────────────

/// One line of DE's weekly riven trade statistics.
#[derive(Deserialize)]
pub struct WeeklyRiven {
    #[serde(rename = "itemType", default, deserialize_with = "lenient")]
    item_type: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    compatibility: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    rerolled: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    avg: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    stddev: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    min: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    max: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pop: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    median: Option<f64>,
}

fn parse_weekly(bytes: &[u8]) -> Result<Vec<WeeklyRiven>, String> {
    non_empty(parse_json::<Vec<WeeklyRiven>>(bytes)?, Vec::len)
}

/// "DUAL TOXOCYST" → "Dual Toxocyst".
pub(crate) fn title_case(text: &str) -> String {
    let mut start = true;
    text.chars()
        .flat_map(|c| {
            let upper = start;
            start = c == ' ' || c == '-';
            if upper {
                c.to_uppercase().collect::<Vec<_>>()
            } else {
                c.to_lowercase().collect()
            }
        })
        .collect()
}

fn riven_market(weekly: &[WeeklyRiven]) -> Vec<RivenMarketRow> {
    let mut rows: BTreeMap<(String, String), RivenMarketRow> = BTreeMap::new();
    for w in weekly {
        let Some(weapon) = w.compatibility.as_deref().map(str::trim).filter(|c| !c.is_empty()) else { continue };
        let item_type = w.item_type.clone().unwrap_or_default();
        let row = rows.entry((slugify(weapon), item_type.clone())).or_insert_with(|| RivenMarketRow {
            weapon: title_case(weapon),
            weapon_slug: slugify(weapon),
            item_type,
            min: f64::INFINITY,
            ..Default::default()
        });
        if w.rerolled == Some(true) {
            (row.rolled_median, row.rolled_avg) = (w.median, w.avg);
            row.stddev = w.stddev.unwrap_or(row.stddev);
        } else {
            (row.unrolled_median, row.unrolled_avg) = (w.median, w.avg);
            if row.rolled_median.is_none() {
                row.stddev = w.stddev.unwrap_or(0.0);
            }
        }
        row.min = w.min.map_or(row.min, |m| row.min.min(m));
        row.max = w.max.map_or(row.max, |m| row.max.max(m));
        row.popularity += w.pop.unwrap_or(0.0);
        row.headline_price = row.headline_price.max(w.median.unwrap_or(0.0));
    }
    let mut list: Vec<RivenMarketRow> = rows.into_values().collect();
    for row in &mut list {
        if !row.min.is_finite() {
            row.min = 0.0;
        }
    }
    list.sort_by(|a, b| b.headline_price.total_cmp(&a.headline_price));
    list
}

fn veiled_rivens(weekly: &[WeeklyRiven]) -> Vec<VeiledRivenRow> {
    let mut rows: BTreeMap<&str, VeiledRivenRow> = BTreeMap::new();
    for w in weekly.iter().filter(|w| w.compatibility.is_none()) {
        let Some(item_type) = w.item_type.as_deref() else { continue };
        // A veiled riven cannot have been rerolled; prefer that line.
        if w.rerolled == Some(true) && rows.contains_key(item_type) {
            continue;
        }
        rows.insert(
            item_type,
            VeiledRivenRow {
                item_type: item_type.to_string(),
                median: w.median.unwrap_or(0.0),
                avg: w.avg.unwrap_or(0.0),
                min: w.min.unwrap_or(0.0),
                max: w.max.unwrap_or(0.0),
                popularity: w.pop.unwrap_or(0.0),
            },
        );
    }
    let mut list: Vec<VeiledRivenRow> = rows.into_values().collect();
    list.sort_by(|a, b| b.median.total_cmp(&a.median));
    list
}

/// DE's name for the kind of riven a game path stands for.
fn riven_type(path: &str) -> &'static str {
    let leaf = path.rsplit('/').next().unwrap_or("");
    // Zaws and kitguns first: their paths also say "Melee" and "Pistol".
    let kinds = [
        ("ModularMelee", "Zaw Riven Mod"),
        ("ModularPistol", "Kitgun Riven Mod"),
        ("Archgun", "Archgun Riven Mod"),
        ("Shotgun", "Shotgun Riven Mod"),
        ("Rifle", "Rifle Riven Mod"),
        ("Pistol", "Pistol Riven Mod"),
        ("Melee", "Melee Riven Mod"),
    ];
    kinds.iter().find(|(part, _)| leaf.contains(part)).map_or("Riven Mod", |(_, name)| name)
}

/// The statistics row of a weapon, falling back from a variant to its base.
fn find_weapon<'a>(market: &'a [RivenMarketRow], weapon: &str) -> Option<&'a RivenMarketRow> {
    let find = |name: &str| {
        let slug = slugify(name);
        market.iter().find(|r| r.weapon_slug == slug)
    };
    find(weapon).or_else(|| {
        let mut base = weapon;
        for prefix in ["Kuva ", "Tenet ", "Coda ", "Prisma ", "Mk1-", "Dex ", "Sancti ", "Vaykor ", "Synoid ", "Telos ", "Secura ", "Rakta "] {
            base = base.strip_prefix(prefix).unwrap_or(base);
        }
        for suffix in [" Prime", " Wraith", " Vandal"] {
            base = base.strip_suffix(suffix).unwrap_or(base);
        }
        find(base)
    })
}

/// How much the number of stats moves the price. Which stats rolled and how
/// high is not judged.
fn stat_factor(buffs: usize, curses: usize) -> f64 {
    match (buffs, curses) {
        (3.., 1..) => 1.25,
        (3.., 0) => 1.1,
        (2, 1..) => 1.1,
        (2, 0) => 0.9,
        _ => 1.0,
    }
}

/// `[low, typical, high]`.
type Band = [f64; 3];

fn weapon_band(row: &RivenMarketRow, rolled: bool, factor: f64) -> Option<(Band, bool)> {
    let unrolled = row.unrolled_median.map(|m| (m, row.unrolled_avg, false));
    let reroll = row.rolled_median.map(|m| (m, row.rolled_avg, true));
    let (median, avg, from_rolled) = if rolled { reroll.or(unrolled) } else { unrolled.or(reroll) }?;
    let typical = median * factor;
    let low = (median * 0.6 * factor).max(row.min).min(typical);
    let mut high = (avg.unwrap_or(median).max(median) + row.stddev) * factor;
    if row.max > 0.0 {
        high = high.min(row.max);
    }
    Some(([low, typical, high.max(typical)], from_rolled))
}

fn value_rivens(
    owned: Vec<OwnedRiven>,
    items: &HashMap<String, GameItem>,
    market: &[RivenMarketRow],
    veiled: &[VeiledRivenRow],
) -> Vec<OwnedRivenValuation> {
    let mut list: Vec<OwnedRivenValuation> = owned
        .into_iter()
        .map(|r| {
            let compat = r.compat.as_deref().filter(|c| !c.is_empty());
            let is_veiled = compat.is_none() || r.item_type.rsplit('/').next().is_some_and(|l| l.starts_with("Raw"));
            let item_type = riven_type(&r.item_type);
            // A unique name is looked up; anything else already is the name.
            let weapon = compat.filter(|_| !is_veiled).and_then(|c| match items.get(c) {
                Some(item) if !item.name.is_empty() => Some(item.name.clone()),
                _ => (!c.starts_with('/')).then(|| title_case(c)),
            });
            let row = weapon.as_deref().and_then(|w| find_weapon(market, w));
            let (band, basis) = if is_veiled {
                match veiled.iter().find(|v| v.item_type == item_type && v.median > 0.0) {
                    Some(v) => (
                        Some([v.median * 0.8, v.median, (v.median * 1.2).max(v.avg)]),
                        "DE weekly data · veiled riven median".to_string(),
                    ),
                    None => (None, "No data for this riven type".to_string()),
                }
            } else {
                let factor = stat_factor(r.buffs.len(), r.curses.len());
                match row.and_then(|row| weapon_band(row, r.rerolls > 0, factor)) {
                    Some((band, rolled)) => (
                        Some(band),
                        format!(
                            "DE weekly data · {} median · {}+/{}- multiplier ×{factor} (stat quality not considered)",
                            if rolled { "rolled" } else { "unrolled" },
                            r.buffs.len(),
                            r.curses.len(),
                        ),
                    ),
                    None => (None, "No DE weekly data for this weapon".to_string()),
                }
            };
            OwnedRivenValuation {
                item_id: r.item_id,
                mod_name: r.mod_name,
                weapon_slug: row.map(|row| row.weapon_slug.clone()).or_else(|| weapon.as_deref().map(slugify)),
                weapon,
                item_type: item_type.to_string(),
                veiled: is_veiled,
                polarity: r.polarity,
                mod_rank: r.mod_rank,
                lvl_req: r.lvl_req,
                rerolls: r.rerolls,
                count: r.count.max(1),
                buffs: r.buffs,
                curses: r.curses,
                est_min: band.map(|b| b[0].round()),
                est_typical: band.map(|b| b[1].round()),
                est_high: band.map(|b| b[2].round()),
                basis,
            }
        })
        .collect();
    list.sort_by(|a, b| b.est_typical.unwrap_or(0.0).total_cmp(&a.est_typical.unwrap_or(0.0)));
    list
}

// ─── Analysis ─────────────────────────────────────────────────────────────────

/// Everything [`build_report`] works from.
#[derive(Default)]
pub struct Inputs {
    pub window_days: u32,
    pub sampled_days: u32,
    pub price_source: &'static str,
    pub aggregates: Aggregates,
    /// Dropped with the rest of the inputs once the report is built.
    pub daily: DailyPrices,
    pub catalog: Catalog,
    pub drops: Drops,
    pub weekly: Vec<WeeklyRiven>,
    pub owned_rivens: Vec<OwnedRiven>,
    pub game_items: HashMap<String, GameItem>,
    pub owned_relics: HashMap<String, OwnedRelicCounts>,
    /// Empty without FrameForge's recipe cache.
    pub game_recipes: HashMap<String, Vec<Component>>,
    pub owned_parts: HashMap<String, u32>,
    pub owned_mods: HashMap<String, u32>,
    pub baro: Option<VoidTrader>,
    pub varzia: Option<VaultTrader>,
    pub notes: Vec<String>,
}

pub fn build_report(mut input: Inputs) -> MarketIntelReport {
    let scale = if input.sampled_days == 0 { 0.0 } else { f64::from(input.window_days) / f64::from(input.sampled_days) };
    let all = movers(&input.aggregates, scale, &input.catalog);
    let riven_market = riven_market(&input.weekly);
    let veiled_rivens = veiled_rivens(&input.weekly);
    let set_arbitrage = set_arbitrage(&input, &all);
    let stockpile_signals = stockpile_signals(&input, &all);
    let sales = sales_by_slug(&input);
    let ducanator = ducanator(&input.catalog, &sales, &input.owned_parts);
    let syndicate_offers = syndicate_offers(&input.catalog, &sales);
    let baro = input.baro.as_ref().map(|t| baro_report(t, Utc::now(), &input.catalog, &sales, &ducanator));
    let mod_flips = build_mod_flips(&input, scale);
    let arcane_arbitrage = build_arcane_arbitrage(&input, scale);
    let arcane_packs = build_arcane_packs(&input, &sales);
    let relic_advisor = relic_advisor(&input.drops, &all, &input.aggregates, scale, &input.catalog, &input.owned_relics);
    let varzia = input
        .varzia
        .as_ref()
        .map(|v| build_varzia_report(v, Utc::now(), &relic_advisor, &input.catalog, &sales, &input.daily));
    let mission_farms = mission_farm_planner(&input.drops.missions, &relic_advisor, &input.catalog, &sales);
    let my_rivens = value_rivens(std::mem::take(&mut input.owned_rivens), &input.game_items, &riven_market, &veiled_rivens);
    MarketIntelReport {
        window_days: input.window_days,
        sampled_days: input.sampled_days,
        generated_at: Utc::now(),
        price_source: input.price_source.into(),
        category_shares: category_shares(&all),
        top_by_volume: top(&all, |_| true, |m| m.volume),
        top_by_turnover: top(&all, |_| true, |m| m.turnover),
        top_by_price: top(&all, |m| m.volume >= MIN_PRICE_RANK_VOLUME, |m| m.median),
        prime_farms: prime_farms(&input.drops, &all, &input.catalog),
        mod_farms: mod_farms(&input.drops, &all),
        riven_market,
        veiled_rivens,
        my_rivens,
        relic_advisor,
        set_arbitrage,
        stockpile_signals,
        baro,
        ducanator,
        syndicate_offers,
        mod_flips,
        arcane_arbitrage,
        arcane_packs,
        varzia,
        mission_farms,
        notes: input.notes,
    }
}

// ─── Loading ──────────────────────────────────────────────────────────────────

struct Urls {
    history: String,
    mirror: String,
    drops: String,
    weekly: String,
    baro: String,
    varzia: String,
}

impl Default for Urls {
    fn default() -> Self {
        Self {
            history: "https://relics.run/history".into(),
            mirror: "https://raw.githubusercontent.com/WyrmStudios/FrameForgePricing/main/price_history_latest.json".into(),
            drops: "https://drops.warframestat.us/data".into(),
            weekly: "https://www-static.warframe.com/repos/weeklyRivensPC.json".into(),
            baro: "https://api.warframestat.us/pc/voidTrader".into(),
            varzia: "https://api.warframestat.us/pc/vaultTrader".into(),
        }
    }
}

/// A cached file no older than `ttl`, else a download; when that fails, the old
/// copy however old. Only what `parse` accepts is stored. `true` marks an old
/// copy used because of a failure.
fn cached<T>(
    wfm: &Wfm,
    path: &Path,
    url: &str,
    ttl: Duration,
    force: bool,
    parse: impl Fn(&[u8]) -> Result<T, String>,
) -> Result<(T, bool), String> {
    let read = || std::fs::read(path).ok().and_then(|b| parse(&b).ok());
    let age = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok());
    if !force && age.is_some_and(|a| a < ttl) {
        if let Some(value) = read() {
            return Ok((value, false));
        }
    }
    let fetched = wfm.get_bytes(url, HTTP_TIMEOUT).and_then(|bytes| {
        let value = parse(&bytes)?;
        store(path, &bytes);
        Ok(value)
    });
    match fetched {
        Ok(value) => Ok((value, false)),
        Err(e) => read().map(|value| (value, true)).ok_or(e),
    }
}

fn store(path: &Path, bytes: &[u8]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = paths::atomic_write(path, bytes) {
        tracing::warn!("could not write the cache: {e}");
    }
}

/// How many days before today each sampled price file is.
fn sample_offsets(window_days: u32) -> Vec<i64> {
    if window_days >= 30 {
        (0..10).map(|i| 1 + 3 * i).collect()
    } else {
        (1..=7).collect()
    }
}

fn history_file(date: NaiveDate) -> String {
    format!("price_history_{}.json", date.format("%Y-%m-%d"))
}

/// Delete daily price files from more than [`HISTORY_KEEP_DAYS`] ago.
fn prune_history(dir: &Path, today: NaiveDate) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let date = name
            .to_str()
            .and_then(|n| n.strip_prefix("price_history_")?.strip_suffix(".json"))
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        if date.is_some_and(|d| (today - d).num_days() > HISTORY_KEEP_DAYS) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Adds one day to the sums and to the per-day prices. Only the base form counts
/// for the latter: on a day when nothing but ranked copies sold, their price
/// would look like a jump.
fn add_day(total: &mut Aggregates, daily: &mut DailyPrices, date: NaiveDate, day: Aggregates) {
    for (name, sum) in &day {
        let Some(price) = sum.base_price() else { continue };
        let sample = DaySample { date, price, volume: sum.base_volume };
        match daily.get_mut(name) {
            Some(days) => days.push(sample),
            None => {
                daily.insert(name.clone(), vec![sample]);
            }
        }
    }
    merge(total, day);
}

fn merge(into: &mut Aggregates, day: Aggregates) {
    for (name, sum) in day {
        into.entry(name).or_default().add(sum);
    }
}

/// The summed sales of the window's days, the same day by day, and how many days
/// there were. A day's file never changes, so a stored one is not downloaded again.
fn load_history(wfm: &Wfm, dir: &Path, base: &str, window_days: u32, today: NaiveDate) -> (Aggregates, DailyPrices, u32) {
    prune_history(dir, today);
    // A damaged file fails only after part of it has been added up. It is deleted
    // and the sums started afresh; one that cannot be deleted is passed over.
    let mut damaged = Vec::new();
    loop {
        match sum_history(wfm, dir, base, window_days, today, &damaged) {
            Ok(history) => return history,
            Err(date) => {
                if std::fs::remove_file(dir.join(history_file(date))).is_err() {
                    damaged.push(date);
                }
            }
        }
    }
}

/// One pass of [`load_history`] that does not read the stored files of the days
/// in `skip`. `Err` is a day whose file turned out to be damaged.
fn sum_history(
    wfm: &Wfm,
    dir: &Path,
    base: &str,
    window_days: u32,
    today: NaiveDate,
    skip: &[NaiveDate],
) -> Result<(Aggregates, DailyPrices, u32), NaiveDate> {
    let (mut total, mut daily, mut days, mut failures) = (Aggregates::new(), DailyPrices::new(), 0, 0);
    for offset in sample_offsets(window_days) {
        let date = today - chrono::Duration::days(offset);
        let file = history_file(date);
        let path = dir.join(&file);
        let stored = if skip.contains(&date) { None } else { std::fs::File::open(&path).ok() };
        if let Some(fh) = stored {
            // Cached files were validated before atomic_write: stream straight in with zero temp map.
            if let Err(e) = parse_day_into_reader(BufReader::new(fh), &mut total, Some((&mut daily, date))) {
                tracing::warn!("{file} is damaged and will be downloaded again: {e}");
                return Err(date);
            }
            days += 1;
            continue;
        }
        if failures >= MAX_FAILURES_IN_A_ROW {
            continue; // Stored days are still read.
        }
        let fetched = wfm.get_bytes(&format!("{base}/{file}"), HTTP_TIMEOUT).and_then(|bytes| {
            let day = parse_day(&bytes)?;
            store(&path, &bytes);
            Ok(day)
        });
        match fetched {
            Ok(day) => {
                add_day(&mut total, &mut daily, date, day);
                days += 1;
                failures = 0;
            }
            // Not published (yet).
            Err(e) if e.starts_with("HTTP 404") => failures = 0,
            Err(e) => {
                tracing::warn!("could not download {file}: {e}");
                failures += 1;
            }
        }
    }
    // The days were read newest first.
    daily.values_mut().for_each(|list| list.reverse());
    Ok((total, daily, days))
}

/// Everything public: price history, drop tables and riven statistics.
fn load_public(wfm: &Wfm, cache: &Path, urls: &Urls, window_days: u32, force: bool, today: NaiveDate) -> Inputs {
    let mut input = Inputs { window_days, price_source: "relics.run", ..Default::default() };
    (input.aggregates, input.daily, input.sampled_days) =
        load_history(wfm, &cache.join("history"), &urls.history, window_days, today);
    let expected = sample_offsets(window_days).len() as u32;
    if input.sampled_days == 0 {
        let mirror = cached(wfm, &cache.join("price_mirror.json"), &urls.mirror, MIRROR_TTL, false, parse_day);
        match mirror {
            Ok((day, stale)) => {
                if stale {
                    input.notes.push("Price mirror could not be updated; using an older copy.".into());
                }
                (input.aggregates, input.sampled_days, input.price_source) = (day, 1, "mirror");
                input.notes.push("Could not reach relics.run: volumes are estimated from a single day of the price mirror.".into());
            }
            Err(e) => {
                input.price_source = "none";
                input.notes.push(format!("Market data unavailable: {e}"));
            }
        }
    } else if input.sampled_days < expected {
        input.notes.push(format!("Only {} of {expected} daily samples could be loaded.", input.sampled_days));
    }

    let drops = cache.join("drops");
    let mut table = |name: &str, result: Result<bool, String>| match result {
        Ok(true) => input.notes.push(format!("{name} could not be updated; using an older copy.")),
        Ok(false) => {}
        Err(e) => input.notes.push(format!("{name} unavailable: {e}")),
    };
    macro_rules! load {
        ($path:expr, $url:expr, $ttl:expr, $parse:expr, $into:expr, $name:expr) => {
            table(
                $name,
                cached(wfm, &$path, &$url, $ttl, force, $parse).map(|(value, stale)| {
                    $into = value;
                    stale
                }),
            )
        };
    }
    let url = |file: &str| format!("{}/{file}", urls.drops);
    load!(drops.join("relics.json"), url("relics.json"), DROPS_TTL, parse_relics, input.drops.relics, "Relic table");
    load!(
        drops.join("missionRewards.json"),
        url("missionRewards.json"),
        DROPS_TTL,
        parse_missions,
        input.drops.missions,
        "Mission reward table"
    );
    load!(drops.join("modLocations.json"), url("modLocations.json"), DROPS_TTL, parse_mod_locations, input.drops.mods, "Mod table");
    load!(cache.join("weekly_rivens_pc.json"), urls.weekly, WEEKLY_TTL, parse_weekly, input.weekly, "Weekly riven data");
    load!(
        cache.join("void_trader.json"),
        urls.baro,
        BARO_TTL,
        |bytes: &[u8]| parse_void_trader(bytes).map(Some),
        input.baro,
        "Baro Ki'Teer data"
    );
    load!(
        cache.join("vault_trader.json"),
        urls.varzia,
        VARZIA_TTL,
        |bytes: &[u8]| parse_vault_trader(bytes).map(Some),
        input.varzia,
        "Prime Resurgence (Varzia) data"
    );
    input
}

// ─── Report cache ─────────────────────────────────────────────────────────────

/// Raise it when a field of the report or the way one is calculated changes:
/// reports stored by an older version are then built anew.
const REPORT_SCHEMA_VERSION: u32 = 2;
const CATALOG_TTL: Duration = Duration::from_secs(24 * 3600);
/// How long a report made without all of its price files is used: a day may have
/// been published since, or relics.run be back.
const INCOMPLETE_REPORT_TTL: Duration = Duration::from_secs(3600);

/// The downloads every report needs, each with the age it is fetched again at.
const PUBLIC_FILES: [(&str, Duration); 7] = [
    ("drops/relics.json", DROPS_TTL),
    ("drops/missionRewards.json", DROPS_TTL),
    ("drops/modLocations.json", DROPS_TTL),
    ("weekly_rivens_pc.json", WEEKLY_TTL),
    ("void_trader.json", BARO_TTL),
    ("vault_trader.json", VARZIA_TTL),
    ("market_items.json", CATALOG_TTL),
];
const FRAMEFORGE_FILES: [&str; 4] =
    ["inventory_state_cache.json", "items_cache.json", "recipes_cache.json", "riven_cache.json"];

/// `cache/intel_report_{window_days}.json`. `R` is a reference when writing, so
/// that the report is not copied for it.
#[derive(Serialize, Deserialize)]
struct CachedIntelReport<R = MarketIntelReport> {
    schema_version: u32,
    fingerprint: u64,
    report: R,
}

/// 64-bit FNV-1a: unlike std's hasher, the same in every build.
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    /// Whether the file is there, its size and when it was written; not its contents.
    fn write_file(&mut self, dir: &Path, name: &str) {
        self.write(name.as_bytes());
        let Ok(meta) = std::fs::metadata(dir.join(name)) else { return self.write(&[0]) };
        let modified = meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
        self.write(&[1]);
        self.write(&meta.len().to_le_bytes());
        self.write(&modified.map_or(0, |d| d.as_nanos()).to_le_bytes());
    }
}

/// Changes whenever a file the report is made from does, and with the day.
fn compute_intel_fingerprint(cache: &Path, frameforge: &Path, window_days: u32, today: NaiveDate) -> u64 {
    let mut hash = Fnv::new();
    hash.write(&REPORT_SCHEMA_VERSION.to_le_bytes());
    hash.write(&window_days.to_le_bytes());
    hash.write(&today.num_days_from_ce().to_le_bytes());
    for (name, _) in PUBLIC_FILES {
        hash.write_file(cache, name);
    }
    hash.write_file(cache, "price_mirror.json");
    let history = cache.join("history");
    for offset in sample_offsets(window_days) {
        hash.write_file(&history, &history_file(today - chrono::Duration::days(offset)));
    }
    hash.write(&frameforge_fingerprint(frameforge).to_le_bytes());
    hash.0
}

/// The part of the fingerprint that FrameForge can change at any moment.
fn frameforge_fingerprint(frameforge: &Path) -> u64 {
    let mut hash = Fnv::new();
    for name in FRAMEFORGE_FILES {
        hash.write_file(frameforge, name);
    }
    hash.0
}

/// Whether the file exists and is younger than `ttl` at `now`.
fn is_fresh(path: &Path, ttl: Duration, now: SystemTime) -> bool {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    modified.and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age < ttl)
}

/// Whether a full load would download nothing but missing price files.
fn all_public_fresh(cache: &Path, now: SystemTime) -> bool {
    PUBLIC_FILES.iter().all(|(name, ttl)| is_fresh(&cache.join(name), *ttl, now))
}

fn report_path(cache: &Path, window_days: u32) -> PathBuf {
    cache.join(format!("intel_report_{window_days}.json"))
}

/// The stored report, if building it again would give the same one. Anything
/// wrong with the file only means that it is not used.
fn try_load_cached_report(
    cache: &Path,
    frameforge: &Path,
    window_days: u32,
    today: NaiveDate,
    now: SystemTime,
) -> Option<MarketIntelReport> {
    if !all_public_fresh(cache, now) {
        return None;
    }
    let path = report_path(cache, window_days);
    let file = std::fs::File::open(&path).ok()?;
    let cached: CachedIntelReport = serde_json::from_reader(BufReader::new(file)).ok()?;
    if cached.schema_version != REPORT_SCHEMA_VERSION
        || cached.fingerprint != compute_intel_fingerprint(cache, frameforge, window_days, today)
    {
        return None;
    }
    let report = cached.report;
    let complete = report.price_source == "relics.run" && report.sampled_days >= sample_offsets(window_days).len() as u32;
    if !complete && !is_fresh(&path, INCOMPLETE_REPORT_TTL, now) {
        return None;
    }
    // Who is here was decided when the report was built: it is of no use once
    // Baro or Varzia's rotation has come or gone since.
    let baro = report.baro.iter().flat_map(|b| [b.activation, b.expiry]);
    let mut turns = baro.chain(report.varzia.iter().map(|v| v.expiry)).flatten();
    let now = DateTime::<Utc>::from(now);
    if turns.any(|turn| report.generated_at < turn && turn <= now) {
        return None;
    }
    Some(report)
}

/// Store `report` for [`try_load_cached_report`], with the files as they are now.
fn save_cached_report(cache: &Path, frameforge: &Path, window_days: u32, today: NaiveDate, report: &MarketIntelReport) {
    let fingerprint = compute_intel_fingerprint(cache, frameforge, window_days, today);
    match serde_json::to_vec(&CachedIntelReport { schema_version: REPORT_SCHEMA_VERSION, fingerprint, report }) {
        Ok(bytes) => store(&report_path(cache, window_days), &bytes),
        Err(e) => tracing::warn!("could not cache the market report: {e}"),
    }
}

/// The stored report while nothing it was made from has changed, else a new one.
/// Blocks on the network and disk: call it off the UI thread.
pub(crate) fn load(wfm: &Wfm, window_days: u32, force_refresh: bool) -> Result<MarketIntelReport, String> {
    // A second caller waits and then finds the files cached.
    static LOADING: Mutex<()> = Mutex::new(());
    let _loading = LOADING.lock().unwrap_or_else(|e| e.into_inner());
    let window_days = if window_days >= 30 { 30 } else { 7 };
    let cache = paths::data_dir().join("cache");
    let frameforge = paths::frameforge_dir();
    let today = Utc::now().date_naive();
    if !force_refresh {
        if let Some(report) = try_load_cached_report(&cache, &frameforge, window_days, today, SystemTime::now()) {
            return Ok(report);
        }
    }
    let mut input = load_public(wfm, &cache, &Urls::default(), window_days, force_refresh, today);

    match load_market_items(wfm, Catalog::from_bytes) {
        Ok(catalog) => input.catalog = catalog,
        Err(e) => input.notes.push(format!("warframe.market item list unavailable, categories are approximate: {e}")),
    }

    let frameforge_before = frameforge_fingerprint(&frameforge);
    input.owned_rivens = load_owned_rivens(&frameforge);
    let inventory = match load_inventory(&frameforge) {
        Ok(inventory) => inventory.items,
        Err(e) => {
            input.notes.push(format!("Could not read relic counts: {e}"));
            HashMap::new()
        }
    };
    // Relic paths lie under "…/Projections/"; a nameless one needs the item list.
    let nameless_relic = inventory.iter().any(|(unique, i)| {
        i.amount > 0 && i.name.is_empty() && unique.contains("/Projections/") && input.catalog.by_ref(unique).is_none()
    });
    // The item list is large: read it only when there is something to name or
    // there are recipes to price sets with.
    if frameforge.join("recipes_cache.json").exists() || !input.owned_rivens.is_empty() || nameless_relic {
        match GameData::load(&frameforge) {
            Ok(game) => (input.game_items, input.game_recipes) = (game.items, game.recipes),
            Err(e) => input.notes.push(e),
        }
    }
    input.owned_parts = owned_parts(&inventory, &input.game_items, &input.catalog);
    input.owned_mods = owned_mods(&inventory, &input.game_items, &input.catalog);
    input.owned_relics = owned_relics(&inventory, &input.game_items, &input.catalog);
    if let Some(trader) = &mut input.baro {
        count_owned(trader, &inventory, &input.game_items);
    }
    let report = build_report(input);
    // A scan saved while its files were being read may not be in this report;
    // stored under the new fingerprint, the report would hide it.
    if frameforge_fingerprint(&frameforge) == frameforge_before {
        save_cached_report(&cache, &frameforge, window_days, today, &report);
    }
    Ok(report)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn item(slug: &str, name: &str, tags: &[&str]) -> MarketItem {
        MarketItem { id: slug.into(), slug: slug.into(), name: name.into(), tags: tags.iter().collect(), ..Default::default() }
    }

    fn catalog() -> Catalog {
        Catalog::from_items(vec![
            item("arcane_energize", "Arcane Energize", &["arcane_enhancement", "mod"]),
            item("ash_prime_set", "Ash Prime Set", &["set", "prime"]),
            item("ash_prime_systems_blueprint", "Ash Prime Systems Blueprint", &["prime"]),
            item("soma_prime_barrel", "Soma Prime Barrel", &["prime"]),
            item("condition_overload", "Condition Overload", &["mod"]),
            item("axi_a1_relic", "Axi A1 Relic", &["relic"]),
        ])
    }

    fn closed(median: f64, volume: f64) -> serde_json::Value {
        json!({ "order_type": "closed", "median": median, "volume": volume })
    }

    fn day(value: serde_json::Value) -> Aggregates {
        parse_day(value.to_string().as_bytes()).unwrap()
    }

    fn sample_prices() -> Aggregates {
        let mut total = day(json!({
            "Arcane Energize": [
                { "order_type": "closed", "median": 10.0, "volume": 4, "mod_rank": 0 },
                { "order_type": "closed", "median": 200.0, "volume": 1, "mod_rank": 5 },
                { "order_type": "sell", "median": 999.0, "volume": 100 },
                { "order_type": "closed", "median": "x", "volume": 5 },
                null,
            ],
            "Ash Prime Set": [closed(100.0, 3.0)],
            "Ash Prime Systems Blueprint": [closed(30.0, 4.0)],
            "Soma Prime Barrel": [closed(12.0, 9.0)],
            "Condition Overload": [closed(40.0, 6.0)],
            "Axi A1 Relic": [{ "order_type": "closed", "median": 5.0, "volume": 2, "subtype": "intact" }],
            "Rifle Riven Mod (Veiled)": [closed(50.0, 1.0)],
            "Ayatan Amber Star": [closed(2.0, 10.0)],
            "Only Orders": [{ "order_type": "buy", "median": 1.0, "volume": 1 }],
            "Nothing": null,
        }));
        merge(&mut total, day(json!({ "Ash Prime Set": [closed(120.0, 1.0)] })));
        total
    }

    #[test]
    fn daily_prices_are_summed_and_shares_add_up_to_100() {
        let prices = sample_prices();
        assert_eq!(prices.len(), 8);
        let arcane = prices["Arcane Energize"];
        assert_eq!((arcane.volume, arcane.turnover, arcane.price()), (5.0, 240.0, 10.0));
        assert_eq!((prices["Ash Prime Set"].volume, prices["Ash Prime Set"].price()), (4.0, 105.0));

        let report = build_report(Inputs {
            window_days: 30,
            sampled_days: 10,
            aggregates: prices,
            catalog: catalog(),
            ..Default::default()
        });
        let shares = &report.category_shares;
        assert_eq!(shares.len(), 7);
        for total in [shares.iter().map(|s| s.volume_pct).sum::<f64>(), shares.iter().map(|s| s.turnover_pct).sum()] {
            assert!((total - 100.0).abs() < 1e-9, "{total}");
        }
        let counts: Vec<(&str, u32)> = shares.iter().map(|s| (s.category.as_ref(), s.item_count)).collect();
        assert_eq!(
            counts,
            [("arcane", 1), ("primeSet", 1), ("primePart", 2), ("mod", 1), ("relic", 1), ("riven", 1), ("other", 1)]
        );
        // Scaled by 30 days over 10 samples; the price is not.
        let set = &report.top_by_price[0];
        assert_eq!((set.slug.as_str(), set.volume, set.turnover, set.median), ("ash_prime_set", 12.0, 1260.0, 105.0));
        assert_eq!(report.top_by_volume[0].name, "Ayatan Amber Star");
        assert_eq!(report.top_by_turnover[0].name, "Ash Prime Set");
        assert!(report.top_by_price.iter().all(|m| m.volume >= 5.0));
    }

    #[test]
    fn no_data_gives_an_empty_report() {
        let report = build_report(Inputs { window_days: 7, ..Default::default() });
        assert!(report.top_by_volume.is_empty() && report.prime_farms.is_empty() && report.riven_market.is_empty());
        assert!(report.category_shares.iter().all(|s| s.volume_pct == 0.0 && s.avg_price == 0.0));
    }

    fn reward(name: &str, chance: f64) -> serde_json::Value {
        json!({ "_id": "x", "itemName": name, "rarity": "Rare", "chance": chance })
    }

    fn sample_drops() -> Drops {
        let relic = |name: &str, state: &str, rewards: Vec<serde_json::Value>| {
            json!({ "tier": "Axi", "relicName": name, "state": state, "rewards": rewards })
        };
        let relics = json!({ "relics": [
            relic("A1", "Intact", vec![reward("Ash Prime Systems Blueprint", 2.0), reward("Forma Blueprint", 25.0)]),
            relic("A1", "Radiant", vec![reward("Ash Prime Systems Blueprint", 10.0)]),
            relic("A1", "Flawless", vec![reward("Ash Prime Systems Blueprint", 6.0)]),
            relic("V1", "Intact", vec![reward("Ash Prime Systems Blueprint", 11.0), reward("Soma Prime Barrel", 25.33)]),
        ]});
        let missions = json!({ "missionRewards": {
            "Lua": { "Apollo": { "gameMode": "Disruption", "isEvent": false, "rewards": {
                "B": [reward("Axi A1 Relic", 7.0)],
                "C": [reward("Axi A1 Relic", 14.0), reward("Condition Overload", 0.5)],
            }}},
            "Void": {
                "Hepit": { "gameMode": "Capture", "rewards": [reward("Axi A1 Relic", 9.0)] },
                "Party": { "gameMode": "Defense", "isEvent": true, "rewards": [reward("Axi V1 Relic", 100.0)] },
            },
        }});
        let mods = json!({ "modLocations": [{ "modName": "Condition Overload", "enemies": [
            { "enemyName": "Drekar", "enemyModDropChance": 3.0, "chance": 50.0 },
            { "enemyName": "Lancer", "enemyModDropChance": 100.0, "chance": 0.1 },
            { "enemyName": "Rare One", "enemyModDropChance": 1.0, "chance": 1.0 },
            { "enemyName": "Unknown", "enemyModDropChance": null, "chance": 90.0 },
        ]}]});
        let bytes = |v: serde_json::Value| v.to_string().into_bytes();
        Drops {
            relics: parse_relics(&bytes(relics)).unwrap(),
            missions: parse_missions(&bytes(missions)).unwrap(),
            mods: parse_mod_locations(&bytes(mods)).unwrap(),
        }
    }

    fn farm_report() -> MarketIntelReport {
        build_report(Inputs {
            window_days: 7,
            sampled_days: 7,
            aggregates: sample_prices(),
            catalog: catalog(),
            drops: sample_drops(),
            ..Default::default()
        })
    }

    #[test]
    fn prime_parts_tell_open_from_vaulted_relics_and_name_the_best_node() {
        let farms = farm_report().prime_farms;
        let names: Vec<&str> = farms.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Ash Prime Systems Blueprint", "Soma Prime Barrel"]);

        let ash = &farms[0];
        assert!(!ash.vaulted);
        let open = &ash.relics[0];
        assert_eq!((open.relic_name.as_str(), open.intact_chance, open.radiant_chance), ("Axi A1", 2.0, 10.0));
        assert_eq!(open.best_node, Some(DropSource { location: "Lua / Apollo (Disruption · Rot C)".into(), chance: 14.0 }));
        // Only an event drops V1, so it counts as vaulted.
        assert_eq!((ash.relics[1].relic_name.as_str(), ash.relics[1].vaulted), ("Axi V1", true));
        assert!(ash.relics[1].best_node.is_none());
        assert!(farms[1].vaulted);
    }

    #[test]
    fn mod_sources_combine_missions_and_enemies_by_effective_chance() {
        let mods = farm_report().mod_farms;
        assert_eq!(mods.len(), 1);
        let sources: Vec<(&str, f64)> = mods[0].sources.iter().map(|s| (s.location.as_str(), s.chance)).collect();
        assert_eq!(sources, [("Drekar", 1.5), ("Lua / Apollo (Disruption · Rot C)", 0.5), ("Lancer", 0.1)]);
    }

    fn weekly_row(kind: &str, weapon: Option<&str>, rerolled: bool, median: f64) -> serde_json::Value {
        json!({ "itemType": kind, "compatibility": weapon, "rerolled": rerolled, "avg": median + 10.0,
                "stddev": 20.0, "min": 5.0, "max": 5000.0, "pop": 3.0, "median": median })
    }

    fn sample_weekly() -> Vec<WeeklyRiven> {
        let rows = json!([
            weekly_row("Rifle Riven Mod", Some("SOMA"), false, 40.0),
            weekly_row("Rifle Riven Mod", Some("SOMA"), true, 100.0),
            weekly_row("Pistol Riven Mod", Some("DUAL TOXOCYST"), false, 300.0),
            weekly_row("Rifle Riven Mod", None, false, 25.0),
        ]);
        parse_weekly(rows.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn weekly_rivens_are_merged_per_weapon_and_slugged() {
        let market = riven_market(&sample_weekly());
        let slugs: Vec<&str> = market.iter().map(|r| r.weapon_slug.as_str()).collect();
        assert_eq!(slugs, ["dual_toxocyst", "soma"]);
        let soma = &market[1];
        assert_eq!((soma.weapon.as_str(), soma.unrolled_median, soma.rolled_median), ("Soma", Some(40.0), Some(100.0)));
        assert_eq!((soma.headline_price, soma.popularity, soma.min, soma.max), (100.0, 6.0, 5.0, 5000.0));
        let veiled = veiled_rivens(&sample_weekly());
        assert_eq!((veiled.len(), veiled[0].item_type.as_str(), veiled[0].median), (1, "Rifle Riven Mod", 25.0));
        assert_eq!(slugify("Sporothrix & Co's"), "sporothrix_and_cos");
    }

    #[test]
    fn owned_rivens_are_priced_by_weapon_rerolls_and_stat_count() {
        let riven = |id: &str, compat: Option<&str>, rerolls, buffs: usize, curses: usize| OwnedRiven {
            item_id: id.into(),
            item_type: "/L/Mods/Randomized/LotusRifleRandomModRare".into(),
            compat: compat.map(String::from),
            rerolls,
            buffs: vec![RivenStatEntry::default(); buffs],
            curses: vec![RivenStatEntry::default(); curses],
            ..Default::default()
        };
        let items = HashMap::from([("/L/SomaPrime".to_string(), GameItem { name: "Soma Prime".into(), ..Default::default() })]);
        let market = riven_market(&sample_weekly());
        let owned = vec![
            riven("fresh", Some("/L/SomaPrime"), 0, 2, 0),
            riven("god", Some("/L/SomaPrime"), 7, 3, 1),
            riven("veiled", None, 0, 0, 0),
            riven("unknown", Some("/L/Nope"), 0, 2, 0),
        ];
        let valued = value_rivens(owned, &items, &market, &veiled_rivens(&sample_weekly()));
        let by_id = |id: &str| valued.iter().find(|v| v.item_id == id).unwrap();

        // Unrolled median 40, two buffs: ×0.9.
        let fresh = by_id("fresh");
        assert_eq!((fresh.weapon.as_deref(), fresh.weapon_slug.as_deref()), (Some("Soma Prime"), Some("soma")));
        assert_eq!((fresh.est_min, fresh.est_typical, fresh.est_high), (Some(22.0), Some(36.0), Some(63.0)));
        assert!(fresh.basis.contains("unrolled"));
        // Rolled median 100, 3+/1-: ×1.25.
        let god = by_id("god");
        assert_eq!((god.est_min, god.est_typical, god.est_high), (Some(75.0), Some(125.0), Some(163.0)));
        assert!(god.basis.contains("rolled") && god.basis.contains("3+/1-"));
        let veiled = by_id("veiled");
        assert!(veiled.veiled && veiled.weapon.is_none());
        assert_eq!((veiled.est_min, veiled.est_typical, veiled.est_high), (Some(20.0), Some(25.0), Some(35.0)));
        let unknown = by_id("unknown");
        assert_eq!((unknown.est_typical, unknown.weapon.as_deref()), (None, None));
        assert_eq!(riven_type("/L/Randomized/LotusModularPistolRandomModRare"), "Kitgun Riven Mod");
        assert_eq!(riven_type("/L/Randomized/PlayerMeleeWeaponRandomModRare"), "Melee Riven Mod");
    }

    #[test]
    fn squad_ev_takes_the_best_of_n_and_keeps_worthless_rewards() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
        // Half the time nothing, half the time 10p.
        let coin = [(50.0, 0.0), (50.0, 10.0)];
        near(squad_ev(&coin, 1), 5.0);
        near(squad_ev(&coin, 4), 10.0 * (1.0 - 0.5_f64.powi(4)));
        // Dropping the worthless reward would promise 10p for certain.
        assert!(squad_ev(&coin, 1) < squad_ev(&coin[1..], 1));
        // Chances are normalized.
        near(squad_ev(&[(1.0, 10.0), (1.0, 0.0)], 4), squad_ev(&coin, 4));
        let relic = [(25.33, 0.0), (25.33, 3.0), (25.34, 5.0), (11.0, 8.0), (11.0, 15.0), (2.0, 120.0)];
        let mut reversed = relic;
        reversed.reverse();
        for n in 1..=4 {
            near(squad_ev(&relic, n), squad_ev(&reversed, n));
            assert!(squad_ev(&relic, n) >= squad_ev(&relic, 1) - 1e-9);
            assert!(squad_ev(&relic, n) <= 120.0);
        }
        // No chance at all, nothing listed, and zero-chance entries.
        assert_eq!((squad_ev(&[], 4), squad_ev(&[(0.0, 50.0), (-1.0, 9.0)], 4)), (0.0, 0.0));
        near(squad_ev(&[(0.0, 500.0), (100.0, 7.0)], 4), 7.0);
    }

    #[test]
    fn intact_and_radiant_relics_are_priced_apart() {
        let sold = |median: f64, volume: f64, subtype: &str| {
            json!({ "order_type": "closed", "median": median, "volume": volume, "subtype": subtype })
        };
        let prices = day(json!({
            "Axi A1 Relic": [sold(5.0, 3.0, "intact"), sold(9.0, 1.0, "intact"), sold(20.0, 2.0, "radiant"), sold(11.0, 4.0, "flawless")],
            "Axi B1 Relic": [sold(30.0, 1.0, "radiant")],
        }));
        let a = prices["Axi A1 Relic"];
        assert_eq!((a.base_price(), a.radiant_price(), a.volume), (Some(6.0), Some(20.0), 10.0));
        let b = prices["Axi B1 Relic"];
        assert_eq!((b.base_price(), b.radiant_price(), b.price()), (None, Some(30.0), 30.0));
    }

    const RARE: &str = "Ash Prime Systems Blueprint";
    const PART: &str = "Soma Prime Barrel";
    const CHEAP: &str = "Braton Prime Stock";
    const FORMA: &str = "Forma Blueprint";

    fn advisor_report() -> MarketIntelReport {
        let relic = |tier: &str, name: &str, state: &str, rewards: &[(&str, f64)]| {
            let rewards: Vec<_> = rewards.iter().map(|(n, c)| reward(n, *c)).collect();
            json!({ "tier": tier, "relicName": name, "state": state, "rewards": rewards })
        };
        let both = |tier: &str, name: &str, intact: &[(&str, f64)], radiant: &[(&str, f64)]| {
            [relic(tier, name, "Intact", intact), relic(tier, name, "Radiant", radiant)]
        };
        let relics: Vec<serde_json::Value> = [
            // A rare 100p part: refining pays.
            both("Axi", "A1", &[(RARE, 2.0), (FORMA, 98.0)], &[(RARE, 10.0), (FORMA, 90.0)]),
            // Sells sealed for more than it holds.
            both("Axi", "S1", &[(PART, 2.0), (FORMA, 98.0)], &[(PART, 10.0), (FORMA, 90.0)]),
            // The same reward at any refinement.
            both("Axi", "O1", &[(PART, 100.0)], &[(PART, 100.0)]),
            // Cheap parts worth ducats.
            both("Axi", "D1", &[(CHEAP, 100.0)], &[(CHEAP, 100.0)]),
            // Nothing sells.
            both("Axi", "N1", &[(FORMA, 100.0)], &[(FORMA, 100.0)]),
            both("Requiem", "I", &[(CHEAP, 100.0)], &[(CHEAP, 100.0)]),
        ]
        .concat();
        let relics = parse_relics(json!({ "relics": relics }).to_string().as_bytes()).unwrap();
        let mut items = vec![
            item("ash_prime_systems_blueprint", RARE, &["prime"]),
            item("soma_prime_barrel", PART, &["prime"]),
            item("braton_prime_stock", CHEAP, &["prime"]),
        ];
        items[2].ducats = Some(45);
        items.extend(["A1", "S1", "O1", "D1", "N1"].map(|n| {
            item(&format!("axi_{}_relic", n.to_lowercase()), &format!("Axi {n} Relic"), &["relic"])
        }));
        let catalog = Catalog::from_items(items);
        let inventory: HashMap<String, OwnedItem> = [
            ("/L/Projections/a", "Axi A1 Intact", 3),
            ("/L/Projections/b", "Axi A1 Relic", 1),
            ("/L/Projections/c", "Axi A1 Radiant", 2),
            ("/L/Projections/d", "Axi A1 Flawless", 1),
            ("/L/Projections/e", "Axi A1 Exceptional", 0),
            ("/L/Projections/f", "", 5),
            ("/L/other", PART, 9),
        ]
        .into_iter()
        .map(|(unique, name, amount)| (unique.to_string(), OwnedItem { name: name.into(), amount, ..Default::default() }))
        .collect();
        let game = HashMap::from([(
            "/L/Projections/f".to_string(),
            GameItem { name: "Axi O1 Exceptional".into(), ..Default::default() },
        )]);
        let owned_relics = owned_relics(&inventory, &game, &catalog);
        assert_eq!(owned_relics.len(), 2);
        let aggregates = day(json!({
            (RARE): [closed(100.0, 10.0)],
            (PART): [closed(20.0, 10.0)],
            (CHEAP): [closed(3.0, 10.0)],
            "Axi S1 Relic": [
                { "order_type": "closed", "median": 15.0, "volume": 4, "subtype": "intact" },
                { "order_type": "closed", "median": 25.0, "volume": 1, "subtype": "radiant" },
            ],
        }));
        build_report(Inputs {
            window_days: 7,
            sampled_days: 7,
            aggregates,
            catalog,
            drops: Drops { relics, missions: sample_drops().missions, ..Default::default() },
            owned_relics,
            ..Default::default()
        })
    }

    #[test]
    fn relic_advisor_reaches_every_verdict_and_tells_vaulted_relics() {
        let rows = advisor_report().relic_advisor;
        let by = |name: &str| rows.iter().find(|r| r.name == name).unwrap();
        for (name, verdict) in [
            ("Axi A1", "radshare"),
            ("Axi S1", "sellSealed"),
            ("Axi O1", "openIntact"),
            ("Axi D1", "ducatFodder"),
            ("Axi N1", "noData"),
        ] {
            assert_eq!(by(name).verdict, verdict, "{name}: {}", by(name).verdict_reason);
            assert!(!by(name).verdict_reason.is_empty());
        }
        assert!(rows.windows(2).all(|w| w[0].radshare_ev >= w[1].radshare_ev));

        // Only A1 is dropped by a mission; requiem relics are never vaulted.
        let a = by("Axi A1");
        assert!(!a.vaulted && a.best_node.as_ref().is_some_and(|n| n.chance == 14.0));
        assert!(by("Axi S1").vaulted);
        let requiem = by("Requiem I");
        assert!(!requiem.vaulted);
        assert_eq!((requiem.slug.as_str(), requiem.solo_intact_ducats), ("requiem_i_relic", 0.0));

        assert_eq!((a.slug.as_str(), a.tier.as_str()), ("axi_a1_relic", "Axi"));
        assert!((a.solo_intact_ev - 2.0).abs() < 1e-9 && (a.solo_radiant_ev - 10.0).abs() < 1e-9);
        assert!((a.radshare_ev - 100.0 * (1.0 - 0.9_f64.powi(4))).abs() < 1e-9);
        assert!((a.trace_gain_radshare - (a.radshare_ev - a.intshare_ev)).abs() < 1e-9);
        assert_eq!((a.top_reward.as_deref(), a.top_reward_price), (Some(RARE), 100.0));
        let (rare, forma) = (&a.rewards[0], &a.rewards[1]);
        assert_eq!((rare.intact_chance, rare.radiant_chance, rare.rarity.as_str()), (2.0, 10.0, "Rare"));
        assert_eq!((forma.slug.as_deref(), forma.price, forma.ducats, forma.rarity.as_str()), (None, 0.0, 0, "Common"));
        assert_eq!(by("Axi D1").solo_intact_ducats, 45.0);
        let s = by("Axi S1");
        assert_eq!((s.sealed_intact_price, s.sealed_radiant_price, s.sealed_volume), (Some(15.0), Some(25.0), 4.0));
    }

    #[test]
    fn owned_relics_are_counted_per_refinement() {
        let rows = advisor_report().relic_advisor;
        let owned = |name: &str| rows.iter().find(|r| r.name == name).unwrap().owned.clone();
        assert_eq!(owned("Axi A1"), OwnedRelicCounts { intact: 4, exceptional: 0, flawless: 1, radiant: 2, total: 7 });
        // Named through the item list.
        assert_eq!(owned("Axi O1"), OwnedRelicCounts { exceptional: 5, total: 5, ..Default::default() });
        assert_eq!(owned("Axi S1"), OwnedRelicCounts::default());
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("fft-intel-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 26).unwrap()
    }

    #[test]
    fn history_files_older_than_35_days_are_pruned() {
        let dir = scratch("prune");
        let keep = ["notes.txt", "price_history_2026-11-21.json", "price_history_2026-12-25.json"];
        for name in keep.iter().chain(&["price_history_2026-11-20.json", "price_history_2025-01-01.json"]) {
            std::fs::write(dir.join(name), "{}").unwrap();
        }
        prune_history(&dir, today());
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, keep);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stored_days_are_not_downloaded_again_and_a_missing_day_is_skipped() {
        assert_eq!(sample_offsets(7), [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(sample_offsets(30), [1, 4, 7, 10, 13, 16, 19, 22, 25, 28]);

        let body = r#"{"X":[{"order_type":"closed","median":10,"volume":1}]}"#;
        let mut answers = vec![(404, "{}")];
        answers.extend([(200, body); 6]);
        let (base, server) = crate::wfm::tests::answer_in_order(answers);
        let (dir, wfm) = (scratch("days"), Wfm::for_test(base.clone()));
        let (first, daily, days) = load_history(&wfm, &dir, &base, 7, today());
        assert_eq!((days, first["X"].volume), (6, 6.0));
        // Yesterday is missing; the rest comes oldest first.
        let dates: Vec<String> = daily["X"].iter().map(|d| d.date.to_string()).collect();
        assert_eq!(dates, ["2026-12-19", "2026-12-20", "2026-12-21", "2026-12-22", "2026-12-23", "2026-12-24"]);
        assert!(daily["X"].iter().all(|d| (d.price, d.volume) == (10.0, 1.0)));
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("GET /price_history_2026-12-25.json "), "{}", requests[0]);
        // The server is gone: the stored days still count.
        let (_, stored, days) = load_history(&wfm, &dir, &base, 7, today());
        assert_eq!((days, stored), (6, daily));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_stored_day_is_not_counted_twice_or_by_half() {
        const DAY: &str = r#"{"X":[{"order_type":"closed","median":10,"volume":1}]}"#;
        let dir = scratch("damaged");
        // The second and the fifth day break off after a complete item.
        let write_days = || {
            for offset in 1..=7 {
                let file = dir.join(history_file(today() - chrono::Duration::days(offset)));
                let text = if offset == 2 || offset == 5 { &DAY[..DAY.len() - 1] } else { DAY };
                std::fs::write(file, text).unwrap();
            }
        };
        // Without a network those two days are missing as a whole.
        write_days();
        let down = "http://127.0.0.1:9";
        let (total, daily, days) = load_history(&Wfm::for_test(down.into()), &dir, down, 7, today());
        assert_eq!((days, total["X"].volume, daily["X"].len()), (5, 5.0, 5));

        // With one they are downloaded, once, and every day counts once.
        write_days();
        let (base, server) = crate::wfm::tests::answer_in_order(vec![(200, DAY); 2]);
        let (total, daily, days) = load_history(&Wfm::for_test(base.clone()), &dir, &base, 7, today());
        assert_eq!((days, total["X"].volume, daily["X"].len()), (7, 7.0, 7));
        assert!(daily["X"].windows(2).all(|d| d[0].date < d[1].date));
        assert_eq!(server.join().unwrap().len(), 2);
        let (_, stored, days) = load_history(&Wfm::for_test(down.into()), &dir, down, 7, today());
        assert_eq!((days, stored), (7, daily));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_history_the_stored_mirror_is_used_and_missing_tables_are_noted() {
        // Nothing listens on port 9.
        let down = "http://127.0.0.1:9".to_string();
        let urls = Urls {
            history: down.clone(),
            mirror: down.clone(),
            drops: down.clone(),
            weekly: down.clone(),
            baro: down.clone(),
            varzia: down.clone(),
        };
        let (cache, wfm) = (scratch("fallback"), Wfm::for_test(down));
        let nothing = load_public(&wfm, &cache, &urls, 7, false, today());
        assert_eq!((nothing.price_source, nothing.sampled_days, nothing.notes.len()), ("none", 0, 7));
        assert!(nothing.varzia.is_none() && nothing.notes[6].starts_with("Prime Resurgence (Varzia) data unavailable"));
        assert!(nothing.baro.is_none() && nothing.notes[5].starts_with("Baro Ki'Teer data unavailable"), "{:?}", nothing.notes);

        std::fs::write(cache.join("price_mirror.json"), r#"{"X":[{"order_type":"closed","median":10,"volume":2}]}"#).unwrap();
        std::fs::write(cache.join("weekly_rivens_pc.json"), r#"[{"itemType":"Rifle Riven Mod","median":9}]"#).unwrap();
        let fallback = load_public(&wfm, &cache, &urls, 30, true, today());
        assert_eq!((fallback.price_source, fallback.sampled_days, fallback.weekly.len()), ("mirror", 1, 1));
        assert!(fallback.notes.iter().any(|n| n.contains("older copy")), "{:?}", fallback.notes);
        let report = build_report(fallback);
        assert_eq!(report.top_by_volume[0].volume, 60.0);
        assert!(report.stockpile_signals.is_empty());
        std::fs::remove_dir_all(cache).unwrap();
    }

    fn set_catalog() -> Catalog {
        let with_ref = |slug: &str, name: &str, tags: &[&str]| MarketItem {
            game_ref: format!("/L/{slug}"),
            ..item(slug, name, tags)
        };
        let mut items = Vec::new();
        for (frame, parts) in [
            ("Fang", &["Blade", "Handle"][..]),
            ("Bo", &["Blueprint", "Ornament"]),
            ("Lex", &["Barrel", "Receiver"]),
            ("Nami", &["Blade", "Handle"]),
            ("Solo", &["Blade"]),
        ] {
            let low = frame.to_lowercase();
            items.push(with_ref(&format!("{low}_prime_set"), &format!("{frame} Prime Set"), &["set", "prime"]));
            for part in parts {
                let slug = format!("{low}_prime_{}", part.to_lowercase());
                items.push(with_ref(&slug, &format!("{frame} Prime {part}"), &["prime"]));
            }
        }
        Catalog::from_items(items)
    }

    fn set_recipes() -> (HashMap<String, GameItem>, HashMap<String, Vec<Component>>) {
        let part = |slug: &str, count| Component {
            unique_name: format!("/L/{slug}").into(),
            name: "Prime part".into(),
            count,
            components: Box::default(),
        };
        let (mut items, mut recipes) = (HashMap::new(), HashMap::new());
        for (frame, parts) in [
            // The blade is named twice: two copies in all.
            ("Fang", vec![part("fang_prime_blade", 1), part("fang_prime_handle", 1), part("fang_prime_blade", 1)]),
            ("Bo", vec![part("bo_prime_blueprint", 1), part("bo_prime_ornament", 1)]),
            ("Lex", vec![part("lex_prime_barrel", 1), part("lex_prime_receiver", 1)]),
            ("Nami", vec![part("nami_prime_blade", 1), part("nami_prime_handle", 1)]),
            ("Solo", vec![part("solo_prime_blade", 2)]),
        ] {
            let unique = format!("/L/{}_prime_set", frame.to_lowercase());
            let game = GameItem { name: format!("{frame} Prime"), category: "Melee".into(), ..Default::default() };
            items.insert(unique.clone(), game);
            recipes.insert(unique, parts);
        }
        (items, recipes)
    }

    /// Seven days of sales; Nami's handle never sold.
    fn set_prices() -> Aggregates {
        day(json!({
            "Fang Prime Set": [closed(100.0, 70.0)],
            "Fang Prime Blade": [closed(20.0, 14.0)],
            "Fang Prime Handle": [closed(10.0, 700.0)],
            "Bo Prime Set": [closed(40.0, 7.0)],
            "Bo Prime Blueprint": [closed(50.0, 70.0)],
            "Bo Prime Ornament": [closed(30.0, 70.0)],
            "Lex Prime Set": [closed(52.0, 700.0)],
            "Lex Prime Barrel": [closed(25.0, 700.0)],
            "Lex Prime Receiver": [closed(25.0, 700.0)],
            "Nami Prime Set": [closed(500.0, 70.0)],
            "Nami Prime Blade": [closed(5.0, 70.0)],
            "Solo Prime Set": [closed(500.0, 70.0)],
            "Solo Prime Blade": [closed(5.0, 70.0)],
        }))
    }

    fn set_inputs() -> Inputs {
        Inputs { window_days: 7, sampled_days: 7, aggregates: set_prices(), catalog: set_catalog(), ..Default::default() }
    }

    #[test]
    fn sets_are_weighed_against_their_parts_by_the_exact_recipe() {
        let (game_items, game_recipes) = set_recipes();
        let inventory: HashMap<String, OwnedItem> = [
            ("/L/fang_prime_blade", 5, None),
            // Leveled, so not tradable.
            ("/L/bo_prime_ornament", 1, Some(30)),
            ("/L/lex_prime_barrel", 0, None),
        ]
        .into_iter()
        .map(|(unique, amount, mastery_rank)| (unique.to_string(), OwnedItem { amount, mastery_rank, ..Default::default() }))
        .collect();
        let owned = owned_parts(&inventory, &HashMap::new(), &set_catalog());
        assert_eq!(owned, HashMap::from([("fang_prime_blade".to_string(), 5)]));

        let rows = build_report(Inputs { game_items, game_recipes, owned_parts: owned, ..set_inputs() }).set_arbitrage;
        // Nami has an unpriced part and Solo only one kind of part. Widest gap first.
        let got: Vec<(&str, &str, f64)> = rows.iter().map(|r| (r.name.as_str(), r.verdict.as_ref(), r.diff)).collect();
        assert_eq!(
            got,
            [("Fang Prime Set", "assemble", 50.0), ("Bo Prime Set", "partOut", -40.0), ("Lex Prime Set", "fair", 2.0)]
        );
        assert!(rows.iter().all(|r| r.exact_recipe && !r.vaulted));

        let fang = &rows[0];
        assert_eq!((fang.parts_sum, fang.margin_pct, fang.total_part_copies, fang.profit_per_trade), (50.0, 100.0, 3, 12.5));
        let blade = fang.parts.iter().find(|p| p.slug == "fang_prime_blade").unwrap();
        assert_eq!((blade.qty, blade.unit_price, blade.total_price, blade.daily_volume, blade.owned), (2, 20.0, 40.0, 2.0, 5));
        // Only the copies the set needs count.
        assert_eq!((fang.owned_copies, fang.missing_cost), (2, 10.0));
        assert_eq!((fang.liquidity.as_ref(), fang.bottleneck_daily_vol, fang.bottleneck_part.as_str()), ("medium", 2.0, "Fang Prime Blade"));

        let bo = &rows[1];
        assert_eq!((bo.margin_pct, bo.owned_copies, bo.missing_cost), (100.0, 0, 80.0));
        // Here the set itself is the slowest.
        assert_eq!((bo.liquidity.as_ref(), bo.set_daily_vol, bo.bottleneck_part.as_str()), ("low", 1.0, "Bo Prime Set"));
        assert_eq!(rows[2].liquidity, "high");
    }

    #[test]
    fn a_set_is_vaulted_when_no_open_relic_gives_any_of_its_parts() {
        let (game_items, game_recipes) = set_recipes();
        let relics = json!({ "relics": [
            { "tier": "Axi", "relicName": "A1", "state": "Intact", "rewards": [reward("Fang Prime Handle", 11.0)] },
            { "tier": "Axi", "relicName": "V1", "state": "Intact", "rewards": [reward("Bo Prime Blueprint", 11.0)] },
        ]});
        let relics = parse_relics(relics.to_string().as_bytes()).unwrap();
        // Only A1 is dropped by a mission.
        let drops = Drops { relics, missions: sample_drops().missions, ..Default::default() };
        let rows = build_report(Inputs { game_items, game_recipes, drops, ..set_inputs() }).set_arbitrage;
        let vaulted: Vec<(&str, bool)> = rows.iter().map(|r| (r.name.as_str(), r.vaulted)).collect();
        assert_eq!(vaulted, [("Fang Prime Set", false), ("Bo Prime Set", true), ("Lex Prime Set", true)]);
    }

    #[test]
    fn without_recipes_sets_are_put_together_from_item_names() {
        let rows = build_report(set_inputs()).set_arbitrage;
        assert!(rows.iter().all(|r| !r.exact_recipe && r.parts.iter().all(|p| p.qty == 1)));
        let got: Vec<(&str, f64)> = rows.iter().map(|r| (r.name.as_str(), r.diff)).collect();
        // One blade only, so Fang looks better than it is.
        assert_eq!(got, [("Fang Prime Set", 70.0), ("Bo Prime Set", -40.0), ("Lex Prime Set", 2.0)]);
    }

    #[test]
    fn a_day_with_only_ranked_sales_is_not_a_daily_price() {
        let (mut total, mut daily) = (Aggregates::new(), DailyPrices::new());
        let ranked = json!({ "order_type": "closed", "median": 200.0, "volume": 3, "mod_rank": 5 });
        add_day(&mut total, &mut daily, today(), day(json!({ "A": [closed(10.0, 4.0), ranked], "B": [ranked] })));
        assert_eq!(daily, HashMap::from([("A".to_string(), vec![DaySample { date: today(), price: 10.0, volume: 4.0 }])]));
        assert_eq!((total["A"].volume, total["B"].volume), (7.0, 3.0));
    }

    /// Inputs in which each item sold at these prices, `volume` a day, up to yesterday.
    fn signal_inputs(catalog: Catalog, items: &[(&str, &[f64], f64)]) -> Inputs {
        let mut input = Inputs { window_days: 7, catalog, ..Default::default() };
        for &(name, prices, volume) in items {
            input.sampled_days = input.sampled_days.max(prices.len() as u32);
            let mut list = Vec::new();
            for (i, &price) in prices.iter().enumerate() {
                let date = today() - chrono::Duration::days((prices.len() - i) as i64);
                list.push(DaySample { date, price, volume });
                merge(&mut input.aggregates, day(json!({ (name): [closed(price, volume)] })));
            }
            input.daily.insert(name.to_string(), list);
        }
        input
    }

    fn signals(items: &[(&str, &[f64], f64)]) -> Vec<StockpileRow> {
        build_report(signal_inputs(catalog(), items)).stockpile_signals
    }

    const DIP: &[f64] = &[100.0, 100.0, 100.0, 100.0, 100.0, 60.0, 60.0];
    const PEAK: &[f64] = &[100.0, 100.0, 100.0, 100.0, 100.0, 140.0, 140.0];
    const FLAT: &[f64] = &[100.0; 7];

    #[test]
    fn percentiles_interpolate_between_ranks() {
        let sorted = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0];
        assert_eq!([0.0, 0.2, 0.5, 0.8, 1.0].map(|p| percentile(&sorted, p)), [10.0, 20.0, 35.0, 50.0, 60.0]);
        assert_eq!((percentile(&[7.0], 0.2), percentile(&[], 0.5)), (7.0, 0.0));
    }

    #[test]
    fn deep_dips_and_high_peaks_are_strong_signals() {
        let rows = signals(&[("Arcane Energize", DIP, 5.0), ("Ash Prime Set", PEAK, 5.0), ("Soma Prime Barrel", FLAT, 5.0)]);
        let got: Vec<(&str, &str)> = rows.iter().map(|r| (r.name.as_str(), r.signal.as_ref())).collect();
        assert_eq!(got, [("Arcane Energize", "strongBuy"), ("Ash Prime Set", "sellPeak")]);

        let dip = &rows[0];
        assert_eq!((dip.slug.as_str(), dip.category.as_ref()), ("arcane_energize", "arcane"));
        assert_eq!((dip.latest_price, dip.period_min, dip.period_max, dip.range_pos_pct), (60.0, 60.0, 100.0, 0.0));
        assert!((dip.sma_price - 620.0 / 7.0).abs() < 1e-9 && (dip.z_score + 1.5811).abs() < 1e-3, "{dip:?}");
        assert!((dip.dev_pct + 32.258).abs() < 1e-3 && dip.signal_reason.contains("32% below"), "{dip:?}");
        assert_eq!((dip.avg_daily_vol, dip.vol_trend_pct, dip.history.len()), (5.0, 0.0, 7));
        assert_eq!(dip.history[6], HistoryPoint { date: "2026-12-25".into(), price: 60.0, volume: 5.0 });
        assert_eq!(rows[1].range_pos_pct, 100.0);
    }

    #[test]
    fn a_milder_dip_is_a_buy_dip() {
        // Mean 93.25, latest 86: 7.8% below, 30% up the range.
        let rows = signals(&[("Ash Prime Set", &[100.0, 100.0, 100.0, 100.0, 94.0, 80.0, 86.0, 86.0], 5.0)]);
        assert_eq!(rows.iter().map(|r| r.signal.as_ref()).collect::<Vec<_>>(), ["buyDip"]);
        assert!((rows[0].range_pos_pct - 30.0).abs() < 1e-9 && rows[0].dev_pct > -12.0, "{:?}", rows[0]);
    }

    #[test]
    fn a_rise_needs_growing_volume() {
        // Up by 9%, too little for a peak.
        let mut input = signal_inputs(catalog(), &[("Ash Prime Set", &[100.0, 100.0, 100.0, 100.0, 100.0, 113.0, 113.0], 5.0)]);
        let all = movers(&input.aggregates, 1.0, &input.catalog);
        assert!(stockpile_signals(&input, &all).is_empty());
        for sample in &mut input.daily.get_mut("Ash Prime Set").unwrap()[4..] {
            sample.volume = 10.0;
        }
        let rows = stockpile_signals(&input, &all);
        assert_eq!((rows[0].signal.as_ref(), rows[0].vol_trend_pct), ("watchRise", 100.0));
        assert!(rows[0].signal_reason.contains("volume is up 100%"), "{}", rows[0].signal_reason);
    }

    #[test]
    fn the_latest_price_is_weighted_by_volume() {
        let mut input = signal_inputs(catalog(), &[("Ash Prime Set", &[100.0, 100.0, 100.0, 100.0, 100.0, 70.0, 50.0], 5.0)]);
        input.daily.get_mut("Ash Prime Set").unwrap()[5].volume = 15.0;
        assert_eq!(build_report(input).stockpile_signals[0].latest_price, 65.0);
    }

    #[test]
    fn steady_cheap_thin_and_foreign_items_give_no_signal() {
        // 11% down, but with less than half a platinum of spread.
        let steady = [2.0, 2.0, 2.0, 1.6, 1.6].map(|price| DaySample { date: today(), price, volume: 1.0 });
        assert_eq!(price_stats(&steady).unwrap().z_score, 0.0);
        assert!(signals(&[("Ash Prime Set", FLAT, 5.0)]).is_empty());

        let cheap: Vec<f64> = DIP.iter().map(|p| p / 5.0).collect();
        assert!(signals(&[("Ash Prime Set", &cheap, 5.0)]).is_empty());
        assert!(signals(&[("Ash Prime Set", DIP, 1.9)]).is_empty());
        assert_eq!(signals(&[("Ash Prime Set", DIP, 2.0)]).len(), 1);
        assert!(signals(&[("Rifle Riven Mod (Veiled)", DIP, 5.0), ("Ayatan Amber Star", DIP, 5.0)]).is_empty());
    }

    #[test]
    fn fewer_than_five_days_give_no_signal() {
        let four: &[f64] = &[100.0, 100.0, 100.0, 50.0];
        assert!(signals(&[("Ash Prime Set", four, 9.0)]).is_empty());
        // Enough days in all, but this item sold on four of them.
        let names = |rows: Vec<StockpileRow>| rows.into_iter().map(|r| r.name).collect::<Vec<_>>();
        assert_eq!(names(signals(&[("Ash Prime Set", four, 9.0), ("Arcane Energize", DIP, 5.0)])), ["Arcane Energize"]);
        // Days without a sale count towards the average volume: 5 × 2.5 over 7.
        let five: &[f64] = &[100.0, 100.0, 100.0, 60.0, 60.0];
        assert_eq!(names(signals(&[("Ash Prime Set", five, 2.5)])), ["Ash Prime Set"]);
        assert_eq!(names(signals(&[("Ash Prime Set", five, 2.5), ("Arcane Energize", DIP, 5.0)])), ["Arcane Energize"]);
    }

    #[test]
    fn signals_know_what_is_vaulted_and_what_is_owned() {
        let signal_catalog = || {
            let mut items = catalog().items().to_vec();
            items.push(item("axi_v1_relic", "Axi V1 Relic", &["relic"]));
            items.push(item("requiem_i_relic", "Requiem I Relic", &["relic"]));
            items.push(item("soma_prime_set", "Soma Prime Set", &["set", "prime"]));
            items.push(item("soma_prime_stock", "Soma Prime Stock", &["prime"]));
            Catalog::from_items(items)
        };
        let inventory: HashMap<String, OwnedItem> = [
            ("Ash Prime Systems Blueprint", 3, None),
            ("Soma Prime Barrel", 2, None),
            ("Soma Prime Stock", 5, None),
            // Two of the six are ranked, and the only Condition Overload is.
            ("Arcane Energize", 6, Some(4)),
            ("Condition Overload", 1, Some(0)),
        ]
        .into_iter()
        .map(|(name, amount, unranked)| {
            let mod_ranks = unranked.map(|n| BTreeMap::from([("0".to_string(), n)]));
            (format!("/L/{name}"), OwnedItem { name: name.into(), amount, mod_ranks, ..Default::default() })
        })
        .collect();
        let names = [
            "Arcane Energize",
            "Ash Prime Set",
            "Ash Prime Systems Blueprint",
            "Axi A1 Relic",
            "Axi V1 Relic",
            "Condition Overload",
            "Requiem I Relic",
            "Soma Prime Barrel",
            "Soma Prime Set",
        ];
        let rows = |drops| {
            let mut input = signal_inputs(signal_catalog(), &names.map(|n| (n, DIP, 5.0)));
            input.owned_parts = owned_parts(&inventory, &HashMap::new(), &input.catalog);
            input.owned_mods = owned_mods(&inventory, &HashMap::new(), &input.catalog);
            let relics = OwnedRelicCounts { intact: 2, radiant: 1, total: 3, ..Default::default() };
            input.owned_relics = HashMap::from([("Axi A1".to_string(), relics)]);
            input.drops = drops;
            build_report(input).stockpile_signals
        };
        let known = rows(sample_drops());
        let got: Vec<(&str, bool, u32)> = known.iter().map(|r| (r.name.as_str(), r.vaulted, r.owned)).collect();
        assert_eq!(
            got,
            [
                ("Arcane Energize", false, 4),
                ("Ash Prime Set", false, 3),
                ("Ash Prime Systems Blueprint", false, 3),
                ("Axi A1 Relic", false, 3),
                ("Axi V1 Relic", true, 0),
                ("Condition Overload", false, 0),
                ("Requiem I Relic", false, 0),
                // Only the vaulted V1 gives the barrel.
                ("Soma Prime Barrel", true, 2),
                // Two barrels and five stocks make two sets.
                ("Soma Prime Set", true, 2),
            ]
        );
        // Without the drop tables nothing is known to be vaulted.
        assert!(rows(Drops::default()).iter().all(|r| !r.vaulted));
    }

    #[test]
    fn dips_and_peaks_are_capped_apart_and_keep_the_invariants() {
        let sold: Vec<(String, Vec<f64>)> = (0..160)
            .map(|i| {
                let end = f64::from(i) / 8.0 + if i % 2 == 0 { 40.0 } else { 160.0 };
                (format!("Test {i:03} Prime Blade"), vec![97.0, 104.0, 100.0, 99.0, 101.0, end + 3.0, end])
            })
            .collect();
        let items: Vec<(&str, &[f64], f64)> = sold.iter().map(|(n, p)| (n.as_str(), p.as_slice(), 5.0)).collect();
        let rows = signals(&items);
        assert_eq!(rows.len(), 60);
        assert!(rows[..35].iter().all(|r| r.signal == "strongBuy") && rows[35..].iter().all(|r| r.signal == "sellPeak"));
        for r in &rows {
            assert!(r.period_min <= r.latest_price + 1e-6 && r.latest_price <= r.period_max + 1e-6, "{r:?}");
            assert!((0.0..=100.0).contains(&r.range_pos_pct) && r.support_price <= r.resistance_price, "{r:?}");
            assert!(r.history.windows(2).all(|d| d[0].date < d[1].date), "{r:?}");
        }
        for list in [&rows[..35], &rows[35..]] {
            assert!(list.windows(2).all(|r| r[0].z_score.abs() >= r[1].z_score.abs()));
        }
    }

    /// Seven days of sales of what syndicates and Baro sell, and of prime parts.
    fn trade_inputs() -> Inputs {
        let part = |slug: &str, name: &str, ducats| MarketItem { ducats: Some(ducats), ..item(slug, name, &["prime"]) };
        let ranked = |median: f64, volume: f64| json!({ "order_type": "closed", "median": median, "volume": volume, "mod_rank": 3 });
        Inputs {
            window_days: 7,
            sampled_days: 7,
            catalog: Catalog::from_items(vec![
                // An apostrophe left out, where the table has an underscore.
                item("mesas_waltz", "Mesa's Waltz", &["mod"]),
                item("despoil", "Despoil", &["mod"]),
                item("infiltrate", "Infiltrate", &["mod"]),
                item("gilded_truth", "Gilded Truth", &["mod"]),
                item("vaykor_hek", "Vaykor Hek", &[]),
                item("archon_vitality", "Archon Vitality", &["mod"]),
                part("ash_prime_systems_blueprint", "Ash Prime Systems Blueprint", 100),
                part("soma_prime_barrel", "Soma Prime Barrel", 45),
                part("lex_prime_barrel", "Lex Prime Barrel", 15),
                part("fang_prime_blade", "Fang Prime Blade", 45),
                part("bo_prime_ornament", "Bo Prime Ornament", 0),
                MarketItem { ducats: Some(300), ..item("ash_prime_set", "Ash Prime Set", &["prime", "set"]) },
                MarketItem { game_ref: "/Lotus/Mods/PrimedFlow".into(), ..item("primed_flow", "Primed Flow", &["mod"]) },
                item("prisma_grinlok", "Prisma Grinlok", &[]),
                item("primed_chamber", "Primed Chamber", &["mod"]),
                item("primed_ravage", "Primed Ravage", &["mod"]),
            ]),
            aggregates: day(json!({
                "Mesa's Waltz": [closed(20.0, 70.0), ranked(60.0, 700.0)],
                "Despoil": [closed(20.0, 7.0)],
                // Never sold unranked.
                "Infiltrate": [ranked(90.0, 7.0)],
                "Vaykor Hek": [closed(50.0, 14.0)],
                "Archon Vitality": [closed(40.0, 7.0)],
                "Ash Prime Systems Blueprint": [closed(20.0, 14.0)],
                "Soma Prime Barrel": [closed(3.0, 70.0)],
                // The best deal, but hardly sold.
                "Lex Prime Barrel": [closed(0.5, 7.0)],
                "Bo Prime Ornament": [closed(5.0, 70.0)],
                "Ash Prime Set": [closed(10.0, 70.0)],
                "Primed Flow": [closed(60.0, 70.0), ranked(200.0, 7.0)],
                "Prisma Grinlok": [closed(19.0, 7.0)],
                "Primed Ravage": [closed(10.0, 7.0)],
            })),
            owned_parts: HashMap::from([("soma_prime_barrel".to_string(), 4)]),
            ..Default::default()
        }
    }

    #[test]
    fn syndicate_offers_are_most_expensive_first() {
        let rows = build_report(trade_inputs()).syndicate_offers;
        // Gilded Truth never sold; of the two at 20p Mesa's sells more.
        let got: Vec<(&str, f64, f64)> = rows.iter().map(|r| (r.slug.as_str(), r.median, r.plat_per_25k)).collect();
        assert_eq!(
            got,
            [("vaykor_hek", 50.0, 10.0), ("archon_vitality", 40.0, 0.0), ("mesas_waltz", 20.0, 20.0), ("despoil", 20.0, 20.0)]
        );
        let (hek, archon, waltz) = (&rows[0], &rows[1], &rows[2]);
        assert_eq!((hek.standing_cost, hek.liquidity.as_ref(), hek.warframe.as_deref()), (125_000, "medium", None));
        assert_eq!((archon.standing_cost, &archon.syndicates[..]), (40, &["kahl".into()][..]));
        // Ranked copies count neither for the price nor for the volume.
        assert_eq!((waltz.daily_volume, waltz.liquidity.as_ref(), waltz.warframe.as_deref()), (10.0, "high", Some("Mesa")));
        assert_eq!(waltz.syndicates.len(), 2);
    }

    #[test]
    fn the_ducanator_weighs_ducats_against_the_price() {
        let rows = build_report(trade_inputs()).ducanator;
        // Neither the set, nor a part without ducats or without a price.
        let got: Vec<(&str, f64)> = rows.iter().map(|r| (r.name.as_str(), r.ducats_per_plat)).collect();
        assert_eq!(got, [("Lex Prime Barrel", 30.0), ("Soma Prime Barrel", 15.0), ("Ash Prime Systems Blueprint", 5.0)]);
        assert_eq!((rows[2].plat_per_100_ducats, rows[2].daily_volume, rows[2].owned), (20.0, 2.0, 0));
        assert_eq!(rows[1].owned, 4);
        // The median of the two that sell daily.
        assert_eq!(ducats_per_plat(&rows), 10.0);
        assert_eq!(ducats_per_plat(&rows[..1]), FALLBACK_DUCATS_PER_PLAT);
    }

    fn trader() -> VoidTrader {
        let answer = json!({
            "activation": "2026-12-25T14:00:00.000Z", "expiry": "2026-12-27T14:00:00.000Z", "active": false,
            "location": "Strata Relay (Earth)", "character": "Baro Ki'Teer",
            "inventory": [
                { "uniqueName": "/Lotus/StoreItems/Mods/PrimedFlow", "item": "Primed Flow (x)", "ducats": 350, "credits": 110_000 },
                { "item": "Prisma Grinlok", "ducats": 200, "credits": 5 },
                { "item": "Primed Ravage", "ducats": 300, "credits": "?" },
                { "item": "Primed Chamber", "ducats": 100 },
                { "item": "Sands of Inaros", "ducats": 100, "credits": 25_000 },
                { "item": 5 }, null, "junk",
            ],
        });
        parse_void_trader(answer.to_string().as_bytes()).unwrap()
    }

    fn baro_at(trader: &VoidTrader, now: &str) -> BaroReport {
        let input = trade_inputs();
        let sales = sales_by_slug(&input);
        let parts = ducanator(&input.catalog, &sales, &input.owned_parts);
        baro_report(trader, now.parse().unwrap(), &input.catalog, &sales, &parts)
    }

    #[test]
    fn baros_items_are_weighed_against_their_ducats() {
        let mut trader = trader();
        let owned = |name: &str, amount| OwnedItem { name: name.into(), amount, ..Default::default() };
        let inventory = HashMap::from([
            ("/Lotus/Mods/PrimedFlow".to_string(), owned("Primed Flow", 2)),
            ("/Lotus/Grinlok".to_string(), OwnedItem { mastery_rank: Some(30), ..owned("PRISMA Grinlok", 1) }),
            ("/Lotus/Sands".to_string(), owned("Sands of Inaros", 0)),
        ]);
        count_owned(&mut trader, &inventory, &HashMap::new());

        // The flag is out of date; the dates say that he is here.
        let baro = baro_at(&trader, "2026-12-26T12:00:00Z");
        assert!(baro.active && baro.location == "Strata Relay (Earth)");
        assert_eq!(baro.implied_ducats_per_plat, Some(10.0));
        let got: Vec<(&str, BaroVerdict, Option<f64>, u32)> =
            baro.items.iter().map(|r| (r.name.as_str(), r.verdict, r.net_profit, r.owned)).collect();
        assert_eq!(
            got,
            [
                ("Primed Flow (x)", BaroVerdict::BuyProfit, Some(25.0), 2),
                ("Prisma Grinlok", BaroVerdict::BuyFair, Some(-1.0), 1),
                ("Primed Ravage", BaroVerdict::Skip, Some(-20.0), 0),
                // Listed, but never sold.
                ("Primed Chamber", BaroVerdict::Skip, None, 0),
                ("Sands of Inaros", BaroVerdict::Untradable, None, 0),
            ]
        );
        let flow = &baro.items[0];
        assert_eq!((flow.slug.as_deref(), flow.median_price, flow.daily_volume), (Some("primed_flow"), Some(60.0), 10.0));
        assert_eq!((flow.implied_plat_cost, flow.credits), (Some(35.0), 110_000));
        assert!((flow.plat_per_100_ducats.unwrap() - 6000.0 / 350.0).abs() < 1e-9);
        let sands = &baro.items[4];
        assert!(!sands.tradable && sands.slug.is_none() && sands.implied_plat_cost.is_none());
    }

    #[test]
    fn a_verdict_needs_a_clear_profit() {
        let verdicts = [(5.0, 10.0), (4.9, 10.0), (9.0, 100.0), (10.0, 100.0), (-10.0, 100.0), (-10.1, 100.0)];
        use BaroVerdict::{BuyFair, BuyProfit, Skip};
        assert_eq!(verdicts.map(|(net, cost)| baro_verdict(net, cost)), [BuyProfit, BuyFair, BuyFair, BuyProfit, BuyFair, Skip]);
    }

    #[test]
    fn an_absent_baro_has_a_schedule_but_no_items() {
        for now in ["2026-12-25T13:59:59Z", "2026-12-27T14:00:00Z"] {
            let baro = baro_at(&trader(), now);
            assert!(!baro.active && baro.items.is_empty(), "{now}");
            assert_eq!(baro.activation, Some("2026-12-25T14:00:00Z".parse().unwrap()));
        }
        // Without dates the flag decides.
        let flagged = parse_void_trader(br#"{"active":true,"inventory":[{"item":"Primed Flow"}]}"#).unwrap();
        assert_eq!(baro_at(&flagged, "2026-12-26T12:00:00Z").items.len(), 1);
    }

    #[test]
    fn an_unusable_baro_answer_is_an_error_and_is_not_stored() {
        for text in ["", "<html>", "[", "[]", "null", "{}", r#"{"error":"x"}"#, r#"{"activation":"soon","expiry":5}"#] {
            assert!(parse_void_trader(text.as_bytes()).is_err(), "{text:?}");
        }
        let (base, server) = crate::wfm::tests::answer_in_order(vec![(200, r#"{"error":"x"}"#)]);
        let (dir, wfm) = (scratch("baro"), Wfm::for_test(base.clone()));
        let path = dir.join("void_trader.json");
        assert!(cached(&wfm, &path, &base, BARO_TTL, false, parse_void_trader).is_err());
        assert!(!path.exists());
        server.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn at_rank(median: f64, volume: f64, rank: u32) -> serde_json::Value {
        json!({ "order_type": "closed", "median": median, "volume": volume, "mod_rank": rank })
    }

    /// Seven sampled days, for a window of fourteen.
    fn endo_inputs() -> Inputs {
        let ranked = |slug: &str, name: &str, tag: &str, rank| MarketItem {
            max_rank: Some(rank),
            game_ref: format!("/L/{slug}"),
            ..item(slug, name, &["mod", tag])
        };
        let arcane = "arcane_enhancement";
        let rarity = |slug: &str, rarity: &str| {
            (format!("/L/{slug}"), GameItem { rarity: Some(rarity.into()), ..Default::default() })
        };
        Inputs {
            window_days: 14,
            sampled_days: 7,
            catalog: Catalog::from_items(vec![
                ranked("primed_flow", "Primed Flow", "", 10),
                ranked("serration", "Serration", "", 10),
                ranked("ice_storm", "Ice Storm", "", 5),
                ranked("small_mod", "Small Mod", "", 3),
                ranked("half_sold", "Half Sold", "", 10),
                ranked("arcane_energize", "Arcane Energize", arcane, 5),
                ranked("arcane_ice", "Arcane Ice", arcane, 5),
                ranked("magus_lockdown", "Magus Lockdown", arcane, 3),
                ranked("arcane_unheard", "Arcane Unheard", arcane, 5),
            ]),
            game_items: HashMap::from([rarity("serration", "UNCOMMON"), rarity("arcane_ice", "Rare")]),
            aggregates: day(json!({
                "Primed Flow": [at_rank(50.0, 14.0, 0), at_rank(150.0, 70.0, 10)],
                "Serration": [at_rank(5.0, 7.0, 0), at_rank(25.46, 7.0, 10)],
                "Ice Storm": [at_rank(10.0, 7.0, 0), at_rank(19.3, 7.0, 5)],
                "Small Mod": [at_rank(1.0, 7.0, 0), at_rank(90.0, 7.0, 3)],
                // Sold at rank 8, but never at 10.
                "Half Sold": [at_rank(1.0, 7.0, 0), at_rank(90.0, 7.0, 8)],
                "Arcane Energize": [at_rank(20.0, 70.0, 0), at_rank(500.0, 14.0, 5)],
                "Arcane Ice": [at_rank(4.0, 7.0, 0), at_rank(42.0, 7.0, 5)],
                "Magus Lockdown": [at_rank(5.0, 7.0, 0), at_rank(52.0, 7.0, 3)],
                "Arcane Unheard": [at_rank(80.0, 7.0, 5)],
            })),
            ..Default::default()
        }
    }

    #[test]
    fn only_the_highest_rank_that_sold_is_summed_as_top() {
        let mut total = day(json!({ "A": [at_rank(30.0, 1.0, 5), at_rank(100.0, 1.0, 10), at_rank(4.0, 2.0, 0)] }));
        merge(&mut total, day(json!({ "A": [at_rank(200.0, 3.0, 10)] })));
        merge(&mut total, day(json!({ "A": [at_rank(50.0, 9.0, 5)] })));
        assert_eq!((total["A"].at_top_rank(10), total["A"].at_top_rank(5)), (Some((175.0, 4.0)), None));
        assert_eq!((total["A"].base_price(), total["A"].volume), (Some(4.0), 16.0));
        assert_eq!(day(json!({ "B": [closed(1.0, 1.0)] }))["B"].at_top_rank(0), None);
    }

    #[test]
    fn mod_flips_weigh_the_profit_against_the_endo() {
        let rows = build_report(endo_inputs()).mod_flips;
        // Neither a mod of rank 3, nor one without a price at its highest rank, nor arcanes.
        let got: Vec<(&str, u32, Rarity, u32)> = rows.iter().map(|r| (r.slug.as_str(), r.max_rank, r.rarity, r.endo_cost)).collect();
        assert_eq!(
            got,
            [
                ("ice_storm", 5, Rarity::Rare, 930),
                ("primed_flow", 10, Rarity::Legendary, 40_920),
                ("serration", 10, Rarity::Uncommon, 20_460),
            ]
        );
        assert!((rows[0].plat_per_1k_endo - 10.0).abs() < 1e-9 && (rows[2].plat_per_1k_endo - 1.0).abs() < 1e-9);
        let flow = &rows[1];
        assert_eq!((flow.r0_price, flow.r10_price, flow.flip_profit, flow.roi_pct), (50.0, 150.0, 100.0, 200.0));
        assert_eq!((flow.r0_volume, flow.r10_volume, flow.r10_daily_vol, flow.liquidity.as_ref()), (28.0, 140.0, 10.0, "high"));
        assert_eq!((flow.credit_cost, flow.dissolve_endo), (1_976_436, 30_710.0));
        assert!((flow.endo_per_plat - 30_710.0 / 150.0).abs() < 1e-9);
        assert!(flow.high_credit_tax && !rows[2].high_credit_tax);
    }

    #[test]
    fn arcanes_are_weighed_against_the_copies_that_make_them() {
        let rows = build_report(endo_inputs()).arcane_arbitrage;
        let got: Vec<(&str, u32, Option<f64>, ArcaneVerdict)> =
            rows.iter().map(|r| (r.slug.as_str(), r.copies_to_max, r.diff, r.verdict)).collect();
        assert_eq!(
            got,
            [
                ("arcane_energize", 21, Some(80.0), ArcaneVerdict::MergeSell),
                ("magus_lockdown", 10, Some(2.0), ArcaneVerdict::Fair),
                ("arcane_ice", 21, Some(-42.0), ArcaneVerdict::SellR0),
                ("arcane_unheard", 21, None, ArcaneVerdict::Partial),
            ]
        );
        let energize = &rows[0];
        assert_eq!((energize.r0_total_cost, energize.max_daily_vol, energize.r0_volume), (Some(420.0), 2.0, 140.0));
        assert_eq!((energize.base_vosfor, energize.max_vosfor, energize.vosfor_per_plat), (Some(84), Some(1764), Some(4.2)));
        assert!((energize.margin_pct.unwrap() - 8000.0 / 420.0).abs() < 1e-9);
        // FrameForge's rarity goes before the table's.
        assert_eq!((rows[2].margin_pct, rows[2].base_vosfor), (Some(100.0), Some(24)));
        assert_eq!((rows[3].r0_price, rows[3].base_vosfor, rows[3].vosfor_per_plat), (None, None, None));
    }

    #[test]
    fn packs_are_priced_by_their_arcanes() {
        let rows = build_report(endo_inputs()).arcane_packs;
        assert_eq!(rows.len(), 10);
        assert!(rows.windows(2).all(|w| w[0].plat_per_1k_vosfor >= w[1].plat_per_1k_vosfor));
        for row in &rows {
            assert!((row.items.iter().map(|i| i.drop_chance_pct).sum::<f64>() - 100.0).abs() < 1e-9, "{}", row.key);
        }
        // Energize is the only arcane above both limits; Ice is priced, but dissolved.
        let eidolon = &rows[0];
        assert_eq!((eidolon.key.as_ref(), eidolon.priced_count, eidolon.items[0].slug.as_str()), ("eidolon", 2, "arcane_energize"));
        assert!((eidolon.legendary_chance_pct - 5.0).abs() < 1e-9);
        assert!((eidolon.direct_ev - 3.0 * 0.05 / 3.0 * 20.0).abs() < 1e-9);
        assert!((eidolon.total_ev - eidolon.direct_ev / (1.0 - eidolon.recycle_fraction)).abs() < 1e-9);
        let ice = eidolon.items.iter().find(|i| i.slug == "arcane_ice").unwrap();
        assert_eq!((ice.tier, ice.unit_price, ice.base_vosfor), (Rarity::Rare, 4.0, 24));
        assert_eq!(eidolon.items.iter().find(|i| i.slug == "arcane_grace").unwrap().name, "Arcane Grace");
        assert!(rows[1..].iter().all(|r| r.total_ev == 0.0 && r.recycle_fraction > 0.0));
    }

    fn vault(value: serde_json::Value) -> VaultTrader {
        parse_vault_trader(value.to_string().as_bytes()).unwrap()
    }

    /// A rotation of four weeks with relics of `advisor_report`.
    fn sample_vault() -> VaultTrader {
        vault(json!({
            "activation": "2026-12-01T18:00:00.000Z", "expiry": "2026-12-29T18:00:00.000Z", "active": false,
            "inventory": [
                { "item": "Axi S1 Relic", "ducats": 3, "credits": 0 },
                { "item": "Axi A1 Intact", "aya": null, "cost": 2, "ducats": 9 },
                { "item": "Axi O1 Relic", "ducats": 0 },
                { "item": "Axi N1 Relic", "ducats": "?" },
                // Listed again, not in the drop tables, and not relics.
                { "item": "Axi S1 Relic", "ducats": 8 },
                { "item": "Lith Z99 Relic", "ducats": 1 },
                { "item": "Mesa Prime Dual Pack", "ducats": 10 },
                { "item": 5 }, null, "junk",
            ],
        }))
    }

    fn varzia_at(vault: &VaultTrader, now: &str, daily: &DailyPrices) -> VarziaReport {
        let items = vec![
            item("ash_prime_set", "Ash Prime Set", &["prime", "set"]),
            item("soma_prime_set", "Soma Prime Set", &["prime", "set"]),
            item("braton_prime_set", "Braton Prime Set", &["prime", "set"]),
            item("mesa_prime_set", "Mesa Prime Set", &["prime", "set"]),
        ];
        let input = Inputs {
            sampled_days: 7,
            catalog: Catalog::from_items(items),
            aggregates: day(json!({
                "Ash Prime Set": [closed(70.0, 14.0)],
                "Soma Prime Set": [closed(90.0, 7.0)],
                "Braton Prime Set": [closed(20.0, 7.0)],
                "Mesa Prime Set": [closed(200.0, 7.0)],
            })),
            ..Default::default()
        };
        let advisor = advisor_report().relic_advisor;
        build_varzia_report(vault, now.parse().unwrap(), &advisor, &input.catalog, &sales_by_slug(&input), daily)
    }

    #[test]
    fn the_vault_trader_keeps_each_relic_once_with_its_aya_price() {
        let got = sample_vault();
        let relics: Vec<(&str, u32)> = got.relics.iter().map(|(n, c)| (n.as_str(), *c)).collect();
        assert_eq!(relics, [("Axi S1", 3), ("Axi A1", 2), ("Axi O1", 1), ("Axi N1", 1), ("Lith Z99", 1)]);
        assert_eq!((got.active, got.expiry), (Some(false), Some("2026-12-29T18:00:00Z".parse().unwrap())));
    }

    #[test]
    fn varzias_relics_are_ranked_by_platinum_per_aya() {
        let varzia = varzia_at(&sample_vault(), "2026-12-20T18:00:00Z", &DailyPrices::new());
        // The flag is out of date; the dates say that the rotation runs.
        assert!(varzia.active && !varzia.ending_soon);
        assert_eq!(varzia.days_left, Some(9.0));

        let names: Vec<&str> = varzia.relics.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Axi O1", "Axi A1", "Axi S1", "Axi N1"]);
        let (o, a, s, n) = (&varzia.relics[0], &varzia.relics[1], &varzia.relics[2], &varzia.relics[3]);
        assert!((o.plat_per_aya_radshare - 20.0).abs() < 1e-9);
        assert_eq!((a.slug.as_str(), a.aya_cost, a.owned_total), ("axi_a1_relic", 2, 7));
        assert!((a.plat_per_aya_radshare - 100.0 * (1.0 - 0.9_f64.powi(4)) / 2.0).abs() < 1e-9);
        assert_eq!((a.sealed_intact_price, a.plat_per_aya_sealed), (None, None));
        assert_eq!(
            (a.top_reward.as_deref(), a.top_reward_slug.as_deref(), a.top_reward_price),
            (Some(RARE), Some("ash_prime_systems_blueprint"), Some(100.0))
        );
        assert_eq!((s.sealed_intact_price, s.plat_per_aya_sealed), (Some(15.0), Some(5.0)));
        // Nothing in it sells.
        assert_eq!((n.plat_per_aya_radshare, n.top_reward.as_ref(), n.top_reward_price), (0.0, None, None));
    }

    #[test]
    fn featured_sets_come_from_the_rewards_of_the_relics_on_sale() {
        let sample = |date: &str, price: f64| DaySample { date: date.parse().unwrap(), price, volume: 1.0 };
        let daily = DailyPrices::from([
            (
                "Ash Prime Set".to_string(),
                vec![sample("2026-11-22", 90.0), sample("2026-11-25", 110.0), sample("2026-12-16", 70.0), sample("2026-12-19", 80.0)],
            ),
            // A week says nothing about a month.
            (
                "Soma Prime Set".to_string(),
                vec![sample("2026-12-13", 50.0), sample("2026-12-14", 50.0), sample("2026-12-18", 90.0), sample("2026-12-19", 90.0)],
            ),
        ]);
        let varzia = varzia_at(&sample_vault(), "2026-12-22T18:00:00Z", &daily);
        let sets: Vec<(&str, f64, f64, Option<f64>, bool)> = varzia
            .featured_sets
            .iter()
            .map(|s| (s.slug.as_str(), s.median, s.daily_volume, s.change_30d_pct, s.ending_soon))
            .collect();
        // Soma is in two of the relics; Braton and Mesa are in none.
        assert_eq!(sets, [("soma_prime_set", 90.0, 1.0, None, true), ("ash_prime_set", 70.0, 2.0, Some(-25.0), true)]);
        assert_eq!((set_of_part("Mesa Prime Systems").as_deref(), set_of_part(FORMA)), (Some("Mesa Prime Set"), None));
    }

    #[test]
    fn a_rotation_ends_soon_in_its_last_seven_days_only() {
        let at = |now: &str| {
            let v = varzia_at(&sample_vault(), now, &DailyPrices::new());
            (v.active, v.ending_soon, v.relics.is_empty(), v.featured_sets.is_empty())
        };
        assert_eq!(at("2026-12-22T17:59:59Z"), (true, false, false, false));
        assert_eq!(at("2026-12-22T18:00:00Z"), (true, true, false, false));
        assert_eq!(at("2026-12-29T17:59:59Z"), (true, true, false, false));
        for outside in ["2026-11-30T00:00:00Z", "2026-12-29T18:00:00Z"] {
            assert_eq!(at(outside), (false, false, true, true), "{outside}");
        }
        // Without both dates the flag decides, until the end that is known.
        let now = "2026-12-22T18:00:00Z";
        let flagged = |value| varzia_at(&vault(value), now, &DailyPrices::new());
        let open = flagged(json!({ "active": true }));
        assert_eq!((open.active, open.days_left, open.ending_soon), (true, None, false));
        assert!(!flagged(json!({ "active": true, "expiry": "2026-12-01T00:00:00Z" })).active);
        assert!(!flagged(json!({ "active": false, "expiry": "2026-12-25T00:00:00Z" })).ending_soon);
    }

    #[test]
    fn an_unusable_vault_answer_is_an_error_and_is_not_stored() {
        for text in ["", "<html>", "[", "[]", "null", "{}", r#"{"error":"x"}"#, r#"{"activation":"soon","expiry":5}"#] {
            assert!(parse_vault_trader(text.as_bytes()).is_err(), "{text:?}");
        }
        assert!(vault(json!({ "active": true, "inventory": "none" })).relics.is_empty());
        let (base, server) = crate::wfm::tests::answer_in_order(vec![(200, r#"{"error":"x"}"#)]);
        let (dir, wfm) = (scratch("varzia"), Wfm::for_test(base.clone()));
        let path = dir.join("vault_trader.json");
        assert!(cached(&wfm, &path, &base, VARZIA_TTL, false, parse_vault_trader).is_err());
        assert!(!path.exists());
        server.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Ten sampled days, so that a volume of 5 is 0.5 a day. Relics as in `sample_drops`.
    fn plan(missions: serde_json::Value, prices: serde_json::Value) -> MarketIntelReport {
        let mut items = vec![
            item("condition_overload", "Condition Overload", &["mod"]),
            item("flow", "Flow", &["mod"]),
            item("axi_a1_relic", "Axi A1 Relic", &["relic"]),
            item("axi_v1_relic", "Axi V1 Relic", &["relic"]),
            item("ash_prime_systems_blueprint", RARE, &["prime"]),
        ];
        items.extend(CORRUPTED_MODS.map(|slug| item(slug, &title_case(&slug.replace('_', " ")), &["mod"])));
        let missions = json!({ "missionRewards": missions }).to_string();
        build_report(Inputs {
            window_days: 7,
            sampled_days: 10,
            aggregates: day(prices),
            catalog: Catalog::from_items(items),
            drops: Drops { missions: parse_missions(missions.as_bytes()).unwrap(), ..sample_drops() },
            ..Default::default()
        })
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn missions_are_valued_by_their_cycle_and_its_typical_length() {
        const MOD: &str = "Condition Overload";
        // Worth 4p, 8p and 12p.
        let rotations = json!({ "A": [reward(MOD, 10.0)], "B": [reward(MOD, 20.0)], "C": [reward(MOD, 30.0), reward("Endo", 70.0)] });
        let flat = json!([reward(MOD, 30.0), reward("1,000 Credits", 70.0)]);
        let rotating = [
            ("Disruption", "Rotation C", 12.0, 2.5),
            ("Spy", "3 Vaults (A+B+C)", 24.0, 4.0),
            ("Survival", "AABC (4 rounds)", 28.0, 20.0),
            ("Defense", "AABC (4 rounds)", 28.0, 20.0),
            ("Excavation", "AABC (4 rounds)", 28.0, 12.0),
            ("Sanctuary Onslaught", "AABC (4 rounds)", 28.0, 10.0),
            ("Void Cascade", "AABC (4 rounds)", 28.0, 14.0),
        ];
        let single = [
            ("Capture", "Single run", 12.0, 1.5),
            ("Rescue", "Single run", 12.0, 3.0),
            ("Exterminate", "Single run", 12.0, 3.0),
            ("Mobile Defense", "Single run", 12.0, 4.5),
            ("Assassination", "Single run", 12.0, 3.5),
            ("Skirmish", "Single run", 12.0, 3.5),
        ];
        let mut nodes = serde_json::Map::new();
        for (list, rewards) in [(&rotating[..], &rotations), (&single[..], &flat)] {
            for (mode, ..) in list {
                nodes.insert(format!("N {mode}"), json!({ "gameMode": mode, "isEvent": false, "rewards": rewards }));
            }
        }
        nodes.insert("Event".into(), json!({ "gameMode": "Capture", "isEvent": true, "rewards": flat }));
        nodes.insert("Broken".into(), json!({ "gameMode": "Capture", "rewards": 5 }));
        let rows = plan(json!({ "Lua": nodes }), json!({ (MOD): [closed(40.0, 5.0)] })).mission_farms;

        assert_eq!(rows.len(), rotating.len() + single.len(), "{rows:?}");
        for (mode, label, ev, minutes) in rotating.into_iter().chain(single) {
            let row = rows.iter().find(|r| r.game_mode == mode).unwrap();
            assert_eq!((row.node.as_str(), row.cycle_label.as_str(), row.est_minutes), (format!("Lua / N {mode}").as_str(), label, minutes));
            assert!(close(row.ev_sealed, ev) && close(row.ev_radshare, ev), "{row:?}");
            assert!(close(row.plat_per_hour_sealed, ev / minutes * 60.0) && close(row.plat_per_hour_radshare, ev / minutes * 60.0));
        }
        assert!(rows.windows(2).all(|w| w[0].plat_per_hour_sealed >= w[1].plat_per_hour_sealed));
        let drops = |mode: &str| -> Vec<(Option<String>, f64)> {
            let row = rows.iter().find(|r| r.game_mode == mode).unwrap();
            row.top_drops.iter().map(|d| (d.rotation.clone(), d.chance)).collect()
        };
        assert_eq!(drops("Survival"), [(Some("C".into()), 30.0), (Some("B".into()), 20.0), (Some("A".into()), 10.0)]);
        assert_eq!(drops("Disruption"), [(Some("C".into()), 30.0)]);
        assert_eq!(drops("Capture"), [(None, 30.0)]);
    }

    #[test]
    fn relics_count_sealed_or_opened_and_unsellable_rewards_count_nothing() {
        let capture = |rewards: Vec<serde_json::Value>| json!({ "gameMode": "Capture", "rewards": rewards });
        let missions = || {
            json!({ "Void": {
                "Sealed": capture(vec![reward("Axi A1 Relic", 50.0), reward("Flow", 50.0)]),
                "Unsold": capture(vec![reward("Axi V1 Relic", 100.0)]),
                "Unknown": capture(vec![reward("Axi Z9 Relic", 100.0)]),
                "Mod": capture(vec![reward("Flow", 100.0)]),
            }})
        };
        let with_flow = |median: f64, volume: f64| {
            plan(missions(), json!({
                "Axi A1 Relic": [{ "order_type": "closed", "median": 4.0, "volume": 2, "subtype": "intact" }],
                (RARE): [closed(100.0, 10.0)],
                "Flow": [closed(median, volume)],
            }))
        };
        for (median, volume) in [(4.9, 100.0), (50.0, 4.0)] {
            let report = with_flow(median, volume);
            let mut nodes: Vec<&str> = report.mission_farms.iter().map(|r| r.node.as_str()).collect();
            nodes.sort_unstable();
            assert_eq!(nodes, ["Void / Sealed", "Void / Unsold"], "{median}p, {volume}");
            let farm = |node: &str| report.mission_farms.iter().find(|r| r.node == node).unwrap();
            let relic = |name: &str| report.relic_advisor.iter().find(|r| r.name == name).unwrap();

            let sealed = farm("Void / Sealed");
            assert!(relic("Axi A1").radshare_ev > 0.0);
            assert!(close(sealed.ev_sealed, 2.0) && close(sealed.ev_radshare, relic("Axi A1").radshare_ev / 2.0), "{sealed:?}");
            assert_eq!(sealed.top_drops.len(), 1);
            let drop = &sealed.top_drops[0];
            assert_eq!((drop.name.as_str(), drop.slug.as_deref(), drop.value), ("Axi A1 Relic", Some("axi_a1_relic"), 4.0));

            // Never sold unopened: worth what an intact one holds.
            let intact = relic("Axi V1").solo_intact_ev;
            assert!(intact > 0.0 && close(farm("Void / Unsold").ev_sealed, intact));
        }
        // At both limits it counts.
        let report = with_flow(5.0, 5.0);
        let row = report.mission_farms.iter().find(|r| r.node == "Void / Mod").unwrap();
        assert!(close(row.ev_sealed, 5.0) && close(row.ev_radshare, 5.0));
    }

    #[test]
    fn the_corrupted_vault_gives_each_of_23_mods_alike() {
        assert_eq!(CORRUPTED_MODS.iter().collect::<HashSet<_>>().len(), 23);
        let none = json!({ "Void": {} });
        let rows = plan(none.clone(), json!({
            "Blind Rage": [closed(46.0, 10.0)],
            "Narrow Minded": [closed(23.0, 10.0)],
            "Corrupt Charge": [closed(5.0, 5.0)],
            "Overextended": [closed(12.0, 10.0)],
            "Hollow Point": [closed(4.0, 90.0)],
            "Tainted Mag": [closed(500.0, 4.0)],
            "Condition Overload": [closed(40.0, 90.0)],
        }))
        .mission_farms;
        assert_eq!(rows.len(), 1);
        let vault = &rows[0];
        assert_eq!(
            (vault.node.as_str(), vault.game_mode.as_str(), vault.cycle_label.as_str(), vault.est_minutes),
            ("Deimos / Orokin Vault (Corrupted)", "Corrupted Vault", "Orokin Vault (4 Dragon Keys)", 3.0)
        );
        let ev = (46.0 + 23.0 + 5.0 + 12.0) / 23.0;
        assert!(close(vault.ev_sealed, ev) && close(vault.ev_radshare, ev) && close(vault.plat_per_hour_sealed, ev * 20.0));
        let top: Vec<(&str, f64)> = vault.top_drops.iter().map(|d| (d.name.as_str(), d.value)).collect();
        assert_eq!(top, [("Blind Rage", 46.0), ("Narrow Minded", 23.0), ("Overextended", 12.0)]);
        assert!(vault.top_drops.iter().all(|d| close(d.chance, 100.0 / 23.0) && d.rotation.is_none()));

        assert!(plan(none, json!({ "Hollow Point": [closed(4.0, 90.0)] })).mission_farms.is_empty());
    }

    #[test]
    fn the_best_60_farms_are_kept_and_always_the_vault() {
        let nodes: serde_json::Map<_, _> = (1..=70)
            .map(|n| {
                let rewards = [reward("Condition Overload", f64::from(n))];
                (format!("N{n}"), json!({ "gameMode": "Capture", "rewards": rewards }))
            })
            .collect();
        let missions = json!({ "Void": nodes });
        let overload = [closed(100.0, 10.0)];
        let rows = plan(missions.clone(), json!({ "Condition Overload": overload, "Blind Rage": [closed(5.0, 10.0)] })).mission_farms;
        assert_eq!(rows.len(), TOP_MISSION_FARMS);
        assert_eq!((rows[0].node.as_str(), rows[58].node.as_str()), ("Void / N70", "Void / N12"));
        assert_eq!(rows[59].game_mode, "Corrupted Vault");
        let keys: HashSet<_> = rows.iter().map(|r| (&r.node, &r.game_mode, &r.cycle_label)).collect();
        assert_eq!(keys.len(), rows.len());

        // A good vault takes its place in the order, and without one missions fill the list.
        let rows = plan(missions.clone(), json!({ "Condition Overload": overload, "Blind Rage": [closed(9000.0, 10.0)] })).mission_farms;
        assert_eq!((rows.len(), rows[0].game_mode.as_str()), (TOP_MISSION_FARMS, "Corrupted Vault"));
        let rows = plan(missions, json!({ "Condition Overload": overload })).mission_farms;
        assert_eq!((rows.len(), rows[59].node.as_str()), (TOP_MISSION_FARMS, "Void / N11"));
    }

    pub(crate) fn json_fields(value: &serde_json::Value) -> Vec<String> {
        let mut fields: Vec<String> = value.as_object().unwrap_or_else(|| panic!("{value}")).keys().cloned().collect();
        fields.sort();
        fields
    }

    /// The field names of `type name = { … }` in the frontend's types.ts, or of
    /// `interface name { … }` in the helper files below.
    pub(crate) fn ts_fields(name: &str) -> Vec<String> {
        let types = concat!(
            include_str!("../../../src/intel/types.ts"),
            include_str!("../../../src/intel/resurgenceHelpers.ts"),
            include_str!("../../../src/intel/farmPlannerHelpers.ts"),
            include_str!("../../../src/market/orderAudit.ts")
        )
        .replace("\r\n", "\n");
        let start = types
            .find(&format!("export type {name} = {{\n"))
            .or_else(|| types.find(&format!("export interface {name} {{\n")))
            .unwrap_or_else(|| panic!("{name} is missing"));
        let body = types[start..].split("\n}").next().unwrap();
        let mut fields: Vec<String> = body
            .lines()
            .skip(1)
            .filter(|l| !l.trim_start().starts_with(['/', '*']))
            .filter_map(|l| l.trim().split_once(':').map(|(field, _)| field.to_string()))
            .collect();
        fields.sort();
        fields
    }

    #[test]
    fn the_new_rows_have_the_fields_the_frontend_expects() {
        let mut input = trade_inputs();
        input.baro = Some(VoidTrader { active: Some(true), activation: None, ..trader() });
        let report = serde_json::to_value(build_report(input)).unwrap();
        let baro = &report["baro"];
        let endo = serde_json::to_value(build_report(endo_inputs())).unwrap();
        let varzia = serde_json::to_value(varzia_at(&sample_vault(), "2026-12-20T18:00:00Z", &DailyPrices::new())).unwrap();
        assert_eq!(varzia["expiry"], "2026-12-29T18:00:00Z");
        let farm = serde_json::to_value(&farm_report().mission_farms[0]).unwrap();
        for (name, value) in [
            ("MissionFarmRow", &farm),
            ("MissionDropSummary", &farm["top_drops"][0]),
            ("VarziaReport", &varzia),
            ("VarziaRelicRow", &varzia["relics"][0]),
            ("VarziaSetRow", &varzia["featured_sets"][0]),
            ("ModFlipRow", &endo["mod_flips"][0]),
            ("ArcaneArbitrageRow", &endo["arcane_arbitrage"][0]),
            ("ArcanePackRow", &endo["arcane_packs"][0]),
            ("ArcanePackItem", &endo["arcane_packs"][0]["items"][0]),
            ("MarketIntelReport", &report),
            ("BaroReport", baro),
            ("BaroItemRow", &baro["items"][0]),
            ("DucanatorRow", &report["ducanator"][0]),
            ("SyndicateOfferRow", &report["syndicate_offers"][0]),
        ] {
            assert_eq!(json_fields(value), ts_fields(name), "{name}");
        }
        assert_eq!(baro["items"][0]["verdict"], "buyProfit");
        assert_eq!(baro["expiry"], "2026-12-27T14:00:00Z");
        use ArcaneVerdict::{Fair, MergeSell, Partial, SellR0};
        assert_eq!(json!([MergeSell, SellR0, Fair, Partial]), json!(["mergeSell", "sellR0", "fair", "partial"]));
        assert_eq!((&endo["mod_flips"][1]["rarity"], &endo["arcane_packs"][0]["items"][0]["tier"]), (&json!("Legendary"), &json!("Legendary")));
        use SyndicateKind::{ArchwingPart, Augment, Special, Weapon, WeaponAugment};
        let kinds = json!([Augment, WeaponAugment, Weapon, ArchwingPart, Special]);
        assert_eq!(kinds, json!(["augment", "weaponAugment", "weapon", "archwingPart", "special"]));
    }

    /// A report with at least one row in every section.
    fn full_report() -> MarketIntelReport {
        let mut input = trade_inputs();
        input.baro = Some(VoidTrader { active: Some(true), ..trader() });
        let (trade, endo) = (build_report(input), build_report(endo_inputs()));
        let stat = |tag: &str, value| RivenStatEntry { tag: tag.into(), value };
        let riven = OwnedRivenValuation {
            item_id: "id".into(),
            mod_name: "Acri-critacan".into(),
            weapon: Some("Soma".into()),
            weapon_slug: Some("soma".into()),
            item_type: "Rifle Riven Mod".into(),
            veiled: false,
            polarity: None,
            mod_rank: 8,
            lvl_req: Some(12),
            rerolls: 3,
            count: 1,
            buffs: vec![stat("crit", 120.5)],
            curses: vec![stat("zoom", -30.1)],
            est_min: Some(0.1 + 0.2),
            est_typical: Some(200.0 / 3.0),
            est_high: None,
            basis: "\"base\" price: naïve".into(),
        };
        MarketIntelReport {
            window_days: 7,
            sampled_days: 7,
            price_source: "relics.run".into(),
            riven_market: riven_market(&sample_weekly()),
            veiled_rivens: veiled_rivens(&sample_weekly()),
            my_rivens: vec![riven],
            relic_advisor: advisor_report().relic_advisor,
            set_arbitrage: build_report(set_inputs()).set_arbitrage,
            stockpile_signals: signals(&[("Arcane Energize", &[100.0, 100.0, 100.0, 100.0, 100.0, 60.0, 60.0], 50.0)]),
            baro: trade.baro,
            ducanator: trade.ducanator,
            syndicate_offers: trade.syndicate_offers,
            mod_flips: endo.mod_flips,
            arcane_arbitrage: endo.arcane_arbitrage,
            arcane_packs: endo.arcane_packs,
            varzia: Some(varzia_at(&sample_vault(), "2026-12-20T18:00:00Z", &DailyPrices::new())),
            notes: vec!["not".into()],
            ..farm_report()
        }
    }

    #[test]
    fn a_stored_report_reads_back_exactly() {
        let report = full_report();
        for (field, value) in serde_json::to_value(&report).unwrap().as_object().unwrap() {
            assert!(!value.is_null() && value.as_array().is_none_or(|rows| !rows.is_empty()), "{field} is empty");
        }
        let bytes = serde_json::to_vec(&CachedIntelReport { schema_version: 3, fingerprint: u64::MAX, report: &report }).unwrap();
        let read: CachedIntelReport = serde_json::from_reader(&bytes[..]).unwrap();
        assert_eq!((read.schema_version, read.fingerprint), (3, u64::MAX));
        // Debug output shows every field, and floats to the last bit.
        let (before, after) = (format!("{report:#?}"), format!("{:#?}", read.report));
        for (a, b) in before.lines().zip(after.lines()) {
            assert_eq!(a, b);
        }
        assert_eq!(before.len(), after.len());
        assert_eq!(serde_json::to_string(&read.report).unwrap(), serde_json::to_string(&report).unwrap());
    }

    const MINUTE: Duration = Duration::from_secs(60);

    fn set_modified(path: &Path, to: SystemTime) {
        std::fs::File::options().write(true).open(path).unwrap().set_modified(to).unwrap();
    }

    /// Every file a 7-day report is made from.
    fn source_files(cache: &Path, frameforge: &Path) -> Vec<PathBuf> {
        let days = sample_offsets(7).into_iter().map(|o| history_file(today() - chrono::Duration::days(o)));
        let mut files: Vec<PathBuf> = PUBLIC_FILES.iter().map(|(name, _)| cache.join(name)).collect();
        files.push(cache.join("price_mirror.json"));
        files.extend(days.map(|name| cache.join("history").join(name)));
        files.extend(FRAMEFORGE_FILES.iter().map(|name| frameforge.join(name)));
        files
    }

    /// A cache and a FrameForge directory with all of [`source_files`], written at `now`.
    fn source_dirs(name: &str, now: SystemTime) -> (PathBuf, PathBuf, PathBuf) {
        let root = scratch(name);
        let (cache, frameforge) = (root.join("cache"), root.join("frameforge"));
        for path in source_files(&cache, &frameforge) {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "{}").unwrap();
            set_modified(&path, now);
        }
        (root, cache, frameforge)
    }

    /// [`full_report`] made at `now`, with no trader coming or going.
    fn report_at(now: SystemTime) -> MarketIntelReport {
        let mut report = MarketIntelReport { generated_at: now.into(), ..full_report() };
        let baro = report.baro.as_mut().unwrap();
        (baro.activation, baro.expiry) = (None, None);
        report.varzia.as_mut().unwrap().expiry = None;
        report
    }

    fn save(cache: &Path, frameforge: &Path, report: &MarketIntelReport, at: SystemTime) {
        save_cached_report(cache, frameforge, 7, today(), report);
        set_modified(&report_path(cache, 7), at);
    }

    #[test]
    fn the_fingerprint_changes_with_every_source_the_window_and_the_day() {
        let now = SystemTime::now();
        let (root, cache, frameforge) = source_dirs("fingerprint", now);
        let print = || compute_intel_fingerprint(&cache, &frameforge, 7, today());
        let first = print();
        assert_eq!(print(), first);
        assert_ne!(compute_intel_fingerprint(&cache, &frameforge, 30, today()), first);
        assert_ne!(compute_intel_fingerprint(&cache, &frameforge, 7, today().succ_opt().unwrap()), first);

        for path in source_files(&cache, &frameforge) {
            let shown = path.display();
            set_modified(&path, now + Duration::from_millis(5));
            assert_ne!(print(), first, "{shown}: time");
            std::fs::write(&path, "{ }").unwrap();
            set_modified(&path, now);
            assert_ne!(print(), first, "{shown}: size");
            std::fs::remove_file(&path).unwrap();
            assert_ne!(print(), first, "{shown}: missing");
            std::fs::write(&path, "{}").unwrap();
            set_modified(&path, now);
            assert_eq!(print(), first, "{shown}: as before");
        }
        // The report itself is no source.
        save(&cache, &frameforge, &report_at(now), now);
        assert_eq!(print(), first);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_stored_report_is_used_until_something_changes() {
        let now = SystemTime::now();
        let (root, cache, frameforge) = source_dirs("report-cache", now);
        let load_for = |window, day| try_load_cached_report(&cache, &frameforge, window, day, now + MINUTE);
        let load = || load_for(7, today());
        assert!(load().is_none(), "nothing stored");
        let report = report_at(now);
        save(&cache, &frameforge, &report, now);
        let json = |r: &MarketIntelReport| serde_json::to_string(r).unwrap();
        assert_eq!(json(&load().expect("nothing changed")), json(&report));
        assert!(load_for(30, today()).is_none());
        assert!(load_for(7, today().succ_opt().unwrap()).is_none());

        // A new scan.
        std::fs::write(frameforge.join("inventory_state_cache.json"), r#"{"items":{}}"#).unwrap();
        assert!(load().is_none());
        save(&cache, &frameforge, &report, now);
        assert!(load().is_some());

        // Another version's file and half a file.
        let path = report_path(&cache, 7);
        let good = std::fs::read(&path).unwrap();
        let mut other: serde_json::Value = serde_json::from_slice(&good).unwrap();
        other["schema_version"] = json!(REPORT_SCHEMA_VERSION + 1);
        std::fs::write(&path, other.to_string()).unwrap();
        assert!(load().is_none());
        std::fs::write(&path, &good[..good.len() / 2]).unwrap();
        assert!(load().is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_stored_report_is_not_used_once_a_download_is_due() {
        let now = SystemTime::now();
        let (root, cache, frameforge) = source_dirs("report-ttl", now);
        let report = report_at(now);
        // Stored again each time, so that only the age can be what is wrong.
        let used = || {
            save(&cache, &frameforge, &report, now);
            try_load_cached_report(&cache, &frameforge, 7, today(), now).is_some()
        };
        for (name, ttl) in PUBLIC_FILES {
            set_modified(&cache.join(name), now - ttl);
            assert!(!used(), "{name}: due");
            set_modified(&cache.join(name), now - ttl + MINUTE);
            assert!(used(), "{name}: fresh");
        }
        std::fs::remove_file(cache.join("weekly_rivens_pc.json")).unwrap();
        assert!(!used(), "missing");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_incomplete_report_is_used_for_an_hour_only() {
        let now = SystemTime::now();
        let (root, cache, frameforge) = source_dirs("report-incomplete", now);
        let used = |report: &MarketIntelReport, age: Duration| {
            save(&cache, &frameforge, report, now - age);
            try_load_cached_report(&cache, &frameforge, 7, today(), now).is_some()
        };
        let whole = report_at(now);
        assert!(used(&whole, MINUTE * 120));
        let missing_day = MarketIntelReport { sampled_days: 6, ..whole.clone() };
        let mirror = MarketIntelReport { price_source: "mirror".into(), ..whole };
        for report in [missing_day, mirror] {
            assert!(used(&report, MINUTE * 59));
            assert!(!used(&report, MINUTE * 120));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_report_from_before_a_trader_came_or_left_is_not_used() {
        type Turn = fn(&mut MarketIntelReport) -> &mut Option<DateTime<Utc>>;
        let now = SystemTime::now();
        let (root, cache, frameforge) = source_dirs("report-traders", now);
        let used = |field: Turn, turn: SystemTime| {
            let mut report = report_at(now);
            *field(&mut report) = Some(turn.into());
            save(&cache, &frameforge, &report, now);
            try_load_cached_report(&cache, &frameforge, 7, today(), now + MINUTE * 5).is_some()
        };
        let fields: [Turn; 3] = [
            |r| &mut r.baro.as_mut().unwrap().activation,
            |r| &mut r.baro.as_mut().unwrap().expiry,
            |r| &mut r.varzia.as_mut().unwrap().expiry,
        ];
        for field in fields {
            assert!(used(field, now - MINUTE), "known when it was built");
            assert!(!used(field, now + MINUTE), "since then");
            assert!(used(field, now + MINUTE * 10), "still to come");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn streaming_day_reader_reuses_keys_and_respects_memory_budgets() {
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let raw1 = br#"{"Flow":[{"order_type":"closed","median":10.0,"volume":4.0,"mod_rank":0},{"order_type":"buy","median":99.0,"volume":5.0}]}"#;
        let raw2 = br#"{"Flow":[{"order_type":"closed","median":14.0,"volume":6.0,"mod_rank":0},{"order_type":"closed","median":80.0,"volume":2.0,"mod_rank":5}]}"#;

        let mut total = Aggregates::new();
        let mut daily = DailyPrices::new();
        parse_day_into_reader(&raw1[..], &mut total, Some((&mut daily, d1))).unwrap();
        parse_day_into_reader(&raw2[..], &mut total, Some((&mut daily, d2))).unwrap();

        let flow = total["Flow"];
        assert_eq!(flow.volume, 12.0);
        assert_eq!(flow.base_price(), Some((10.0 * 4.0 + 14.0 * 6.0) / 10.0));
        assert_eq!(flow.at_top_rank(5), Some((80.0, 2.0)));
        assert_eq!(daily["Flow"].len(), 2);
        assert_eq!(daily["Flow"][0], DaySample { date: d1, price: 10.0, volume: 4.0 });
        assert_eq!(daily["Flow"][1], DaySample { date: d2, price: 14.0, volume: 6.0 });

        assert!(std::mem::size_of::<ItemAgg>() <= 80, "ItemAgg = {}", std::mem::size_of::<ItemAgg>());
        assert!(std::mem::size_of::<DaySample>() <= 24, "DaySample = {}", std::mem::size_of::<DaySample>());
    }
}
