//! Market research, a farm guide from DE's drop tables and riven prices.
//! Public data and FrameForge's cache files only; nothing here lists or sells.
//!
//! Loading ([`load`]) is separate from the pure analysis ([`build_report`]).
//! Price files are read one at a time, straight into per-item sums.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, NaiveDate, Utc};
use serde::de::{DeserializeOwned, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use super::catalog::{lenient, Catalog, MarketItem};
use super::market::load_market_items;
use super::source::{load_owned_rivens, GameData, GameItem, OwnedRiven, RivenStatEntry};
use crate::paths;
use crate::wfm::Wfm;

const HISTORY_KEEP_DAYS: i64 = 35;
const DROPS_TTL: Duration = Duration::from_secs(24 * 3600);
const WEEKLY_TTL: Duration = Duration::from_secs(24 * 3600);
const MIRROR_TTL: Duration = Duration::from_secs(6 * 3600);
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

const CATEGORIES: [(&str, &str); 7] = [
    ("arcane", "Arcane"),
    ("primeSet", "Prime Set"),
    ("primePart", "Prime Parça"),
    ("mod", "Mod"),
    ("relic", "Relic"),
    ("riven", "Riven"),
    ("other", "Diğer"),
];

// ─── Report ───────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, Serialize)]
pub struct MarketIntelReport {
    pub window_days: u32,
    /// Daily price files the figures rest on.
    pub sampled_days: u32,
    pub generated_at: DateTime<Utc>,
    /// `"relics.run"`, `"mirror"` or `"none"`.
    pub price_source: &'static str,
    pub category_shares: Vec<CategoryShare>,
    pub top_by_volume: Vec<MarketMover>,
    pub top_by_turnover: Vec<MarketMover>,
    pub top_by_price: Vec<MarketMover>,
    pub prime_farms: Vec<PrimeFarmRow>,
    pub mod_farms: Vec<ModFarmRow>,
    pub riven_market: Vec<RivenMarketRow>,
    pub veiled_rivens: Vec<VeiledRivenRow>,
    pub my_rivens: Vec<OwnedRivenValuation>,
    /// What is missing or out of date, for the user.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CategoryShare {
    pub category: &'static str,
    pub label: &'static str,
    pub volume: f64,
    pub volume_pct: f64,
    pub turnover: f64,
    pub turnover_pct: f64,
    pub item_count: u32,
    pub avg_price: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MarketMover {
    pub name: String,
    pub slug: String,
    pub category: &'static str,
    /// Price of the unranked (or intact) item where it has sold.
    pub median: f64,
    pub volume: f64,
    pub turnover: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DropSource {
    pub location: String,
    /// Percent.
    pub chance: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RelicSource {
    pub relic_name: String,
    pub rarity: String,
    pub intact_chance: f64,
    pub radiant_chance: f64,
    pub vaulted: bool,
    pub best_node: Option<DropSource>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PrimeFarmRow {
    pub name: String,
    pub slug: String,
    pub median: f64,
    pub volume: f64,
    pub turnover: f64,
    pub vaulted: bool,
    pub relics: Vec<RelicSource>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ModFarmRow {
    pub name: String,
    pub slug: String,
    pub median: f64,
    pub volume: f64,
    pub turnover: f64,
    pub sources: Vec<DropSource>,
}

#[derive(Clone, Debug, Default, Serialize)]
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

#[derive(Clone, Debug, Serialize)]
pub struct VeiledRivenRow {
    pub item_type: String,
    pub median: f64,
    pub avg: f64,
    pub min: f64,
    pub max: f64,
    pub popularity: f64,
}

#[derive(Clone, Debug, Serialize)]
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

// ─── Price aggregation ────────────────────────────────────────────────────────

/// Sums over the closed sales of one item. The `base` pair counts only the
/// unranked, intact form, which is what a farmed drop sells as.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemAgg {
    pub volume: f64,
    pub turnover: f64,
    base_volume: f64,
    base_turnover: f64,
}

impl ItemAgg {
    fn add(&mut self, other: ItemAgg) {
        self.volume += other.volume;
        self.turnover += other.turnover;
        self.base_volume += other.base_volume;
        self.base_turnover += other.base_turnover;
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

#[derive(Deserialize)]
struct PriceRecord<'a> {
    #[serde(borrow, default, deserialize_with = "lenient")]
    order_type: Option<&'a str>,
    #[serde(default, deserialize_with = "lenient")]
    median: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    volume: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    mod_rank: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    subtype: Option<String>,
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
                    let Some(r) = r.filter(|r| r.order_type == Some("closed")) else { continue };
                    let (Some(median), Some(volume)) = (r.median, r.volume) else { continue };
                    if median <= 0.0 || volume <= 0.0 {
                        continue;
                    }
                    let base = r.mod_rank.unwrap_or(0) == 0 && r.subtype.as_deref().is_none_or(|s| s == "intact");
                    sum.add(ItemAgg {
                        volume,
                        turnover: volume * median,
                        base_volume: if base { volume } else { 0.0 },
                        base_turnover: if base { volume * median } else { 0.0 },
                    });
                }
                Ok(Summed(sum))
            }
        }
        d.deserialize_seq(Records)
    }
}

/// One day's price file: a map from item name to its records.
struct Day(Aggregates);

impl<'de> Deserialize<'de> for Day {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Names;
        impl<'de> Visitor<'de> for Names {
            type Value = Day;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a map from item names to price records")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Day, A::Error> {
                let mut out = Aggregates::new();
                while let Some(name) = map.next_key::<String>()? {
                    if let Some(Summed(sum)) = map.next_value::<Option<Summed>>()? {
                        if sum.volume > 0.0 {
                            out.entry(name).or_default().add(sum);
                        }
                    }
                }
                Ok(Day(out))
            }
        }
        d.deserialize_map(Names)
    }
}

fn parse_day(bytes: &[u8]) -> Result<Aggregates, String> {
    let Day(day) = serde_json::from_slice(bytes).map_err(|e| format!("fiyat dosyası okunamadı: {e}"))?;
    if day.is_empty() {
        return Err("fiyat dosyasında satış yok".into());
    }
    Ok(day)
}

fn merge(into: &mut Aggregates, day: Aggregates) {
    for (name, sum) in day {
        into.entry(name).or_default().add(sum);
    }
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
                category: category(name, item),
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
                category,
                label,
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
        Err("dosya boş".into())
    } else {
        Ok(list)
    }
}

fn parse_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("okunamadı: {e}"))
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
fn title_case(text: &str) -> String {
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
                        "DE haftalık veri · kapalı riven medyanı".to_string(),
                    ),
                    None => (None, "Bu riven türü için veri yok".to_string()),
                }
            } else {
                let factor = stat_factor(r.buffs.len(), r.curses.len());
                match row.and_then(|row| weapon_band(row, r.rerolls > 0, factor)) {
                    Some((band, rolled)) => (
                        Some(band),
                        format!(
                            "DE haftalık veri · {} medyanı · {}+/{}- çarpanı ×{factor} (stat kalitesi hesaba katılmaz)",
                            if rolled { "rolled" } else { "unrolled" },
                            r.buffs.len(),
                            r.curses.len(),
                        ),
                    ),
                    None => (None, "Bu silah için DE haftalık verisi yok".to_string()),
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
    pub catalog: Catalog,
    pub drops: Drops,
    pub weekly: Vec<WeeklyRiven>,
    pub owned_rivens: Vec<OwnedRiven>,
    pub game_items: HashMap<String, GameItem>,
    pub notes: Vec<String>,
}

pub fn build_report(input: Inputs) -> MarketIntelReport {
    let scale = if input.sampled_days == 0 { 0.0 } else { f64::from(input.window_days) / f64::from(input.sampled_days) };
    let all = movers(&input.aggregates, scale, &input.catalog);
    let riven_market = riven_market(&input.weekly);
    let veiled_rivens = veiled_rivens(&input.weekly);
    let my_rivens = value_rivens(input.owned_rivens, &input.game_items, &riven_market, &veiled_rivens);
    MarketIntelReport {
        window_days: input.window_days,
        sampled_days: input.sampled_days,
        generated_at: Utc::now(),
        price_source: input.price_source,
        category_shares: category_shares(&all),
        top_by_volume: top(&all, |_| true, |m| m.volume),
        top_by_turnover: top(&all, |_| true, |m| m.turnover),
        top_by_price: top(&all, |m| m.volume >= MIN_PRICE_RANK_VOLUME, |m| m.median),
        prime_farms: prime_farms(&input.drops, &all, &input.catalog),
        mod_farms: mod_farms(&input.drops, &all),
        riven_market,
        veiled_rivens,
        my_rivens,
        notes: input.notes,
    }
}

// ─── Loading ──────────────────────────────────────────────────────────────────

struct Urls {
    history: String,
    mirror: String,
    drops: String,
    weekly: String,
}

impl Default for Urls {
    fn default() -> Self {
        Self {
            history: "https://relics.run/history".into(),
            mirror: "https://raw.githubusercontent.com/WyrmStudios/FrameForgePricing/main/price_history_latest.json".into(),
            drops: "https://drops.warframestat.us/data".into(),
            weekly: "https://www-static.warframe.com/repos/weeklyRivensPC.json".into(),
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
        tracing::warn!("önbellek yazılamadı: {e}");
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

/// The summed sales of the window's days, and how many days there were. A day's
/// file never changes, so a stored one is not downloaded again.
fn load_history(wfm: &Wfm, dir: &Path, base: &str, window_days: u32, today: NaiveDate) -> (Aggregates, u32) {
    prune_history(dir, today);
    let (mut total, mut days, mut failures) = (Aggregates::new(), 0, 0);
    for offset in sample_offsets(window_days) {
        let file = format!("price_history_{}.json", (today - chrono::Duration::days(offset)).format("%Y-%m-%d"));
        let path = dir.join(&file);
        if let Some(day) = std::fs::read(&path).ok().and_then(|b| parse_day(&b).ok()) {
            merge(&mut total, day);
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
                merge(&mut total, day);
                days += 1;
                failures = 0;
            }
            // Not published (yet).
            Err(e) if e.starts_with("HTTP 404") => failures = 0,
            Err(e) => {
                tracing::warn!("{file} indirilemedi: {e}");
                failures += 1;
            }
        }
    }
    (total, days)
}

/// Everything public: price history, drop tables and riven statistics.
fn load_public(wfm: &Wfm, cache: &Path, urls: &Urls, window_days: u32, force: bool, today: NaiveDate) -> Inputs {
    let mut input = Inputs { window_days, price_source: "relics.run", ..Default::default() };
    (input.aggregates, input.sampled_days) =
        load_history(wfm, &cache.join("history"), &urls.history, window_days, today);
    let expected = sample_offsets(window_days).len() as u32;
    if input.sampled_days == 0 {
        let mirror = cached(wfm, &cache.join("price_mirror.json"), &urls.mirror, MIRROR_TTL, false, parse_day);
        match mirror {
            Ok((day, stale)) => {
                if stale {
                    input.notes.push("Fiyat aynası güncellenemedi, eski kopya kullanıldı.".into());
                }
                (input.aggregates, input.sampled_days, input.price_source) = (day, 1, "mirror");
                input.notes.push("relics.run verisine ulaşılamadı: hacimler tek günlük fiyat aynasından tahmin edildi.".into());
            }
            Err(e) => {
                input.price_source = "none";
                input.notes.push(format!("Piyasa verisi alınamadı: {e}"));
            }
        }
    } else if input.sampled_days < expected {
        input.notes.push(format!("{expected} günlük örneğin {} tanesi alınabildi.", input.sampled_days));
    }

    let drops = cache.join("drops");
    let mut table = |name: &str, result: Result<bool, String>| match result {
        Ok(true) => input.notes.push(format!("{name} güncellenemedi, eski kopya kullanıldı.")),
        Ok(false) => {}
        Err(e) => input.notes.push(format!("{name} alınamadı: {e}")),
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
    load!(drops.join("relics.json"), url("relics.json"), DROPS_TTL, parse_relics, input.drops.relics, "Relic tablosu");
    load!(
        drops.join("missionRewards.json"),
        url("missionRewards.json"),
        DROPS_TTL,
        parse_missions,
        input.drops.missions,
        "Görev ödül tablosu"
    );
    load!(drops.join("modLocations.json"), url("modLocations.json"), DROPS_TTL, parse_mod_locations, input.drops.mods, "Mod tablosu");
    load!(cache.join("weekly_rivens_pc.json"), urls.weekly, WEEKLY_TTL, parse_weekly, input.weekly, "Haftalık riven verisi");
    input
}

/// Build the report. Blocks on the network and disk: call it off the UI thread.
pub(crate) fn load(wfm: &Wfm, window_days: u32, force_refresh: bool) -> Result<MarketIntelReport, String> {
    // A second caller waits and then finds the files cached.
    static LOADING: Mutex<()> = Mutex::new(());
    let _loading = LOADING.lock().unwrap_or_else(|e| e.into_inner());
    let window_days = if window_days >= 30 { 30 } else { 7 };
    let cache = paths::data_dir().join("cache");
    let mut input = load_public(wfm, &cache, &Urls::default(), window_days, force_refresh, Utc::now().date_naive());

    match load_market_items(wfm, Catalog::from_bytes) {
        Ok(catalog) => input.catalog = catalog,
        Err(e) => input.notes.push(format!("warframe.market eşya listesi alınamadı, kategoriler yaklaşık: {e}")),
    }

    let frameforge = paths::frameforge_dir();
    input.owned_rivens = load_owned_rivens(&frameforge);
    // The item list is large: read it only when there is a riven to name.
    if !input.owned_rivens.is_empty() {
        match GameData::load(&frameforge) {
            Ok(game) => input.game_items = game.items,
            Err(e) => input.notes.push(e),
        }
    }
    Ok(build_report(input))
}

#[cfg(test)]
mod tests {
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
        let counts: Vec<(&str, u32)> = shares.iter().map(|s| (s.category, s.item_count)).collect();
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
        let (first, days) = load_history(&wfm, &dir, &base, 7, today());
        assert_eq!((days, first["X"].volume), (6, 6.0));
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("GET /price_history_2026-12-25.json "), "{}", requests[0]);
        // The server is gone: the stored days still count.
        assert_eq!(load_history(&wfm, &dir, &base, 7, today()).1, 6);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_history_the_stored_mirror_is_used_and_missing_tables_are_noted() {
        // Nothing listens on port 9.
        let down = "http://127.0.0.1:9".to_string();
        let urls = Urls { history: down.clone(), mirror: down.clone(), drops: down.clone(), weekly: down.clone() };
        let (cache, wfm) = (scratch("fallback"), Wfm::for_test(down));
        let nothing = load_public(&wfm, &cache, &urls, 7, false, today());
        assert_eq!((nothing.price_source, nothing.sampled_days, nothing.notes.len()), ("none", 0, 5));

        std::fs::write(cache.join("price_mirror.json"), r#"{"X":[{"order_type":"closed","median":10,"volume":2}]}"#).unwrap();
        std::fs::write(cache.join("weekly_rivens_pc.json"), r#"[{"itemType":"Rifle Riven Mod","median":9}]"#).unwrap();
        let fallback = load_public(&wfm, &cache, &urls, 30, true, today());
        assert_eq!((fallback.price_source, fallback.sampled_days, fallback.weekly.len()), ("mirror", 1, 1));
        assert!(fallback.notes.iter().any(|n| n.contains("eski kopya")), "{:?}", fallback.notes);
        let report = build_report(fallback);
        assert_eq!(report.top_by_volume[0].volume, 60.0);
        std::fs::remove_dir_all(cache).unwrap();
    }
}
