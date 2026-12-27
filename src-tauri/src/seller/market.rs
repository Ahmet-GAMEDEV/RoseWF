//! Market data for the planner, cheapest source first: one bulk file to discard
//! the hopeless items, per-item sale statistics for the rest, and the live order
//! book only for what might actually be listed. Everything is cached, because
//! warframe.market asks clients not to fetch what they already have.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Utc};
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use super::catalog::{lenient, Catalog, MarketItem};
use super::listing_key;
use crate::paths;
use crate::wfm::Wfm;

/// FrameForge's twice-daily price mirror (public, relics.run data).
const MIRROR_URL: &str = "https://raw.githubusercontent.com/WyrmStudios/FrameForgePricing/main/price_history_latest.json";
const CATALOG_TTL: Duration = Duration::from_secs(24 * 3600);
const MIRROR_TTL: Duration = Duration::from_secs(6 * 3600);
const STATS_TTL: Duration = Duration::from_secs(12 * 3600);
/// Statistics files not rewritten for this long are deleted.
const STATS_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const BOOK_TTL: Duration = Duration::from_secs(30 * 60);
/// Well above what one plan asks for (`max_listings` + 15 and the open ones).
const MAX_CACHED_BOOKS: usize = 256;

/// What an item really sells for, from completed trades.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sales {
    pub value: f64,
    /// Units sold in the last seven days.
    pub weekly: f64,
    /// Last week's price against the weeks 15 to 90 days back, in percent.
    /// 0 when either period sold too little to tell.
    pub trend_pct: f64,
}

/// Yesterday's closed sales from the bulk mirror.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quick {
    pub median: f64,
    pub volume: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bid {
    pub price: f64,
    pub user: String,
    pub in_game: bool,
}

/// Live orders of online users, best first, per single unit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub asks: Vec<f64>,
    pub bids: Vec<Bid>,
}

pub trait MarketData {
    fn quick(&self, item: &MarketItem, rank: Option<u32>, subtype: Option<&str>) -> Option<Quick>;
    /// `Ok(None)` means "never sells"; `Err` means "could not find out".
    fn sales(&mut self, item: &MarketItem, rank: Option<u32>, subtype: Option<&str>) -> Result<Option<Sales>, String>;
    fn book(&mut self, item: &MarketItem, rank: Option<u32>, subtype: Option<&str>) -> Result<Book, String>;
}

struct MirrorRecord {
    quick: Quick,
    rank: Option<u32>,
    subtype: Option<Box<str>>,
}

pub struct LiveMarket {
    wfm: Arc<Wfm>,
    /// Our own name, so we never undercut ourselves.
    pub me: Option<String>,
    mirror: HashMap<Box<str>, Box<[MirrorRecord]>>,
    mirror_at: Option<Instant>,
    books: HashMap<String, (Instant, Book)>,
}

impl LiveMarket {
    pub fn new(wfm: Arc<Wfm>) -> Self {
        Self { wfm, me: None, mirror: HashMap::new(), mirror_at: None, books: HashMap::new() }
    }

    pub fn load_catalog(&self) -> Result<Catalog, String> {
        load_market_items(&self.wfm, |bytes| {
            let catalog = Catalog::from_bytes(bytes).map_err(|e| format!("Could not read the warframe.market item list: {e}"))?;
            if catalog.is_empty() {
                return Err("warframe.market item list came back empty".into());
            }
            Ok(catalog)
        })
    }

    pub fn refresh_mirror(&mut self) -> Result<(), String> {
        if self.mirror_at.is_some_and(|t| t.elapsed() < MIRROR_TTL) {
            return Ok(());
        }
        prune_old_stats(&cache_dir().join("stats"), STATS_MAX_AGE);
        let wfm = self.wfm.clone();
        let fetch = move || {
            wfm.get_bytes(MIRROR_URL, Duration::from_secs(30))
                .map_err(|e| format!("Could not download the price mirror: {e}"))
        };
        // Free the old copy first, so two are never held at once. A failed
        // reload ends the cycle before anything reads the empty map.
        self.mirror = HashMap::new();
        self.mirror_at = None;
        self.mirror = cached_bytes("price_mirror.json", MIRROR_TTL, fetch, parse_mirror_bytes)?;
        self.mirror_at = Some(Instant::now());
        Ok(())
    }

    /// Whether there is anything [`Self::release_idle_memory`] would free.
    pub fn holds_idle_memory(&self) -> bool {
        self.books.capacity() > 0 || self.mirror.capacity() > 0
    }

    /// Drop the order books and bulk price mirror when the seller is stopped.
    pub fn release_idle_memory(&mut self) {
        self.books.clear();
        self.books.shrink_to_fit();
        self.mirror.clear();
        self.mirror.shrink_to_fit();
        self.mirror_at = None;
    }

    /// Forget the order books, so the next cycle sees fresh competition.
    pub fn forget_books(&mut self) {
        self.books = HashMap::new();
    }

    /// Cache a book, dropping expired ones and, if still full, the oldest.
    fn store_book(&mut self, key: String, book: Book, now: Instant) {
        self.books.retain(|_, (at, _)| now.saturating_duration_since(*at) < BOOK_TTL);
        if self.books.len() >= MAX_CACHED_BOOKS && !self.books.contains_key(&key) {
            if let Some(oldest) = self.books.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) {
                self.books.remove(&oldest);
            }
        }
        self.books.insert(key, (now, book));
    }

    #[cfg(test)]
    pub(crate) fn cache_book(&mut self, key: &str, book: Book) {
        self.store_book(key.into(), book, Instant::now());
    }

    #[cfg(test)]
    pub(crate) fn cached_books(&self) -> usize {
        self.books.len()
    }
}

impl MarketData for LiveMarket {
    fn quick(&self, item: &MarketItem, rank: Option<u32>, subtype: Option<&str>) -> Option<Quick> {
        self.mirror
            .get(item.name.to_lowercase().as_str())?
            .iter()
            .find(|r| (rank.is_none() || r.rank == rank) && (subtype.is_none() || r.subtype.as_deref() == subtype))
            .map(|r| r.quick)
    }

    fn sales(&mut self, item: &MarketItem, rank: Option<u32>, subtype: Option<&str>) -> Result<Option<Sales>, String> {
        let stats = load_item_stats(&self.wfm, &item.slug)?;
        Ok(stats.and_then(|stats| parse_sales(&stats, rank, subtype, Utc::now())))
    }

    fn book(&mut self, item: &MarketItem, rank: Option<u32>, subtype: Option<&str>) -> Result<Book, String> {
        let key = listing_key(&item.slug, rank, subtype);
        if let Some((at, book)) = self.books.get(&key) {
            if at.elapsed() < BOOK_TTL {
                return Ok(book.clone());
            }
        }
        let raw = self.wfm.top_orders(&item.slug, rank, subtype)?;
        let book = parse_book(&raw, rank, subtype, self.me.as_deref());
        self.store_book(key, book.clone(), Instant::now());
        Ok(book)
    }
}

/// Read a cached file, or fetch and store it when missing or too old. Only what
/// `parse` accepts is used or stored. An expired copy is still better than
/// nothing when the network fails.
fn cached_bytes<T>(
    name: &str,
    ttl: Duration,
    fetch: impl FnOnce() -> Result<Vec<u8>, String>,
    parse: impl Fn(&[u8]) -> Result<T, String>,
) -> Result<T, String> {
    cached_at(cache_dir().join(name), ttl, fetch, parse)
}

fn cache_dir() -> PathBuf {
    paths::data_dir().join("cache")
}

/// The warframe.market item list, shared by the seller and the UI so it is
/// downloaded once. `parse` picks what the caller keeps.
pub(crate) fn load_market_items<T>(wfm: &Wfm, parse: impl Fn(&[u8]) -> Result<T, String>) -> Result<T, String> {
    load_market_items_in(&cache_dir(), wfm, parse)
}

fn load_market_items_in<T>(cache: &Path, wfm: &Wfm, parse: impl Fn(&[u8]) -> Result<T, String>) -> Result<T, String> {
    // Both ask at startup: the second waits and reads what the first stored.
    static LOADING: Mutex<()> = Mutex::new(());
    let _loading = LOADING.lock().unwrap_or_else(|e| e.into_inner());
    cached_at(cache.join("market_items.json"), CATALOG_TTL, || wfm.items_raw_bytes(), parse)
}

/// One bucket of the sales statistics, with only what is used.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct StatBucket {
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub datetime: Option<String>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub median: Option<f64>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub mod_rank: Option<u64>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ItemStats {
    #[serde(rename = "90days", default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<StatBucket>,
    #[serde(rename = "48hours", default, skip_serializing_if = "Vec::is_empty")]
    pub hours: Vec<StatBucket>,
    /// warframe.market has no statistics for this item.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_found: bool,
}

/// The statistics of one item, shared by the seller and the item popup.
/// `Ok(None)` when the site has none, which is remembered as well.
pub(crate) fn load_item_stats(wfm: &Wfm, slug: &str) -> Result<Option<ItemStats>, String> {
    load_item_stats_in(&cache_dir(), wfm, slug)
}

fn load_item_stats_in(cache: &Path, wfm: &Wfm, slug: &str) -> Result<Option<ItemStats>, String> {
    // The slug may come from the UI and becomes part of a file name and a URL.
    if slug.is_empty() || slug.contains(['/', '\\', ':', '?', '#', '\0']) || slug.contains("..") {
        return Err(format!("Invalid item name: {slug}"));
    }
    let stats = cached_at(
        cache.join("stats").join(format!("{slug}.json")),
        STATS_TTL,
        || fetch_item_stats(wfm, slug),
        |bytes| serde_json::from_slice::<ItemStats>(bytes).map_err(|e| e.to_string()),
    )?;
    Ok((!stats.not_found).then_some(stats))
}

/// The bytes to cache for one item: the answer cut down to [`ItemStats`].
fn fetch_item_stats(wfm: &Wfm, slug: &str) -> Result<Vec<u8>, String> {
    #[derive(Deserialize)]
    struct Answer {
        payload: Payload,
    }
    #[derive(Deserialize)]
    struct Payload {
        statistics_closed: ItemStats,
    }
    let stats = match wfm.sales_statistics_bytes(slug) {
        Ok(bytes) => {
            let answer: Answer = serde_json::from_slice(&bytes).map_err(|e| format!("Parse: {e}"))?;
            answer.payload.statistics_closed
        }
        Err(e) if e.starts_with("HTTP 404") => ItemStats { not_found: true, ..Default::default() },
        Err(e) => return Err(e),
    };
    serde_json::to_vec(&stats).map_err(|e| e.to_string())
}

/// Delete statistics files older than `max_age`, so items no longer held do not
/// pile up.
fn prune_old_stats(stats_dir: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(stats_dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let modified = entry.metadata().and_then(|m| m.modified()).ok();
        if modified.and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age > max_age) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn cached_at<T>(
    path: PathBuf,
    ttl: Duration,
    fetch: impl FnOnce() -> Result<Vec<u8>, String>,
    parse: impl Fn(&[u8]) -> Result<T, String>,
) -> Result<T, String> {
    let read = |path: &Path| std::fs::read(path).ok().and_then(|b| parse(&b).ok());
    let age = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok());
    if age.is_some_and(|a| a < ttl) {
        if let Some(v) = read(&path) {
            return Ok(v);
        }
    }
    let fetched = fetch().and_then(|bytes| {
        let value = parse(&bytes)?;
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = paths::atomic_write(&path, &bytes);
        Ok(value)
    });
    match fetched {
        Err(e) if age.is_some_and(|a| a < ttl * 4) => read(&path).ok_or(e),
        other => other,
    }
}

/// One bucket of the price mirror; every other field is skipped unread.
#[derive(Deserialize)]
struct RawRecord<'a> {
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

/// The closed sales of one item, filtered while reading.
struct Records(Vec<MirrorRecord>);

impl<'de> Deserialize<'de> for Records {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct List;
        impl<'de> Visitor<'de> for List {
            type Value = Records;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of price records")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Records, A::Error> {
                let mut list = Vec::new();
                while let Some(r) = seq.next_element::<Option<RawRecord>>()? {
                    let Some(r) = r.filter(|r| r.order_type == Some("closed")) else { continue };
                    let Some(median) = r.median else { continue };
                    list.push(MirrorRecord {
                        quick: Quick { median, volume: r.volume.unwrap_or(0.0) },
                        rank: r.mod_rank.map(|n| n as u32),
                        subtype: r.subtype.map(String::into_boxed_str),
                    });
                }
                list.shrink_to_fit();
                Ok(Records(list))
            }
        }
        d.deserialize_seq(List)
    }
}

fn parse_mirror_bytes(bytes: &[u8]) -> Result<HashMap<Box<str>, Box<[MirrorRecord]>>, String> {
    struct Mirror(HashMap<Box<str>, Box<[MirrorRecord]>>);

    impl<'de> Deserialize<'de> for Mirror {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct Names;
            impl<'de> Visitor<'de> for Names {
                type Value = Mirror;

                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a map from item names to price records")
                }

                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Mirror, A::Error> {
                    let mut out = HashMap::new();
                    while let Some(name) = map.next_key::<String>()? {
                        match map.next_value::<Option<Records>>()? {
                            Some(Records(list)) if !list.is_empty() => {
                                out.insert(name.to_lowercase().into_boxed_str(), list.into_boxed_slice());
                            }
                            _ => {}
                        }
                    }
                    out.shrink_to_fit();
                    Ok(Mirror(out))
                }
            }
            d.deserialize_map(Names)
        }
    }

    serde_json::from_slice::<Mirror>(bytes).map(|m| m.0).map_err(|e| format!("Could not read the price mirror: {e}"))
}

/// Volume-weighted median price and total volume of a set of buckets.
fn weighted<'a>(rows: impl Iterator<Item = &'a StatBucket>) -> (Option<f64>, f64) {
    let (mut sum, mut volume) = (0.0, 0.0);
    for r in rows {
        if let (Some(m), Some(v)) = (r.median, r.volume) {
            sum += m * v;
            volume += v;
        }
    }
    ((volume > 0.0).then_some(sum / volume), volume)
}

/// The realistic price at exactly this rank and refinement. Recent sales win when
/// there are enough of them, but never lift the price above the weekly level.
fn parse_sales(stats: &ItemStats, rank: Option<u32>, subtype: Option<&str>, now: DateTime<Utc>) -> Option<Sales> {
    let matches = |r: &&StatBucket| {
        let rank_ok = match (rank, r.mod_rank) {
            (Some(want), Some(got)) => u64::from(want) == got,
            _ => true,
        };
        let sub_ok = match (subtype, r.subtype.as_deref()) {
            (Some(want), Some(got)) => want == got,
            _ => true,
        };
        rank_ok && sub_ok
    };
    let within = |r: &&StatBucket, days: i64| {
        r.datetime
            .as_deref()
            .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
            .is_some_and(|d| (now - d.with_timezone(&Utc)).num_days() <= days)
    };
    let (days, hours) = (&stats.days, &stats.hours);
    let (week, weekly) = weighted(days.iter().filter(matches).filter(|r| within(r, 7)));
    let (month, _) = weighted(days.iter().filter(matches).filter(|r| within(r, 30)));
    let (recent, recent_volume) = weighted(hours.iter().filter(matches));
    let (older, older_volume) = weighted(days.iter().filter(matches).filter(|r| within(r, 90) && !within(r, 14)));
    let trend_pct = match (week, older) {
        (Some(w), Some(o)) if weekly >= 5.0 && older_volume >= 5.0 && o > 0.0 => {
            (((w - o) / o * 100.0).clamp(-100.0, 500.0) * 10.0).round() / 10.0
        }
        _ => 0.0,
    };
    let value = match (recent.filter(|_| recent_volume >= 5.0), week) {
        (Some(r), Some(w)) if weekly >= 5.0 => r.min(w),
        (Some(r), _) => r,
        (None, w) => w.or(month)?,
    };
    Some(Sales { value, weekly, trend_pct })
}

fn parse_book(raw: &serde_json::Value, rank: Option<u32>, subtype: Option<&str>, me: Option<&str>) -> Book {
    let orders = |side: &str| -> Vec<Bid> {
        raw[side]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|o| rank.is_none() || o["rank"].as_u64().unwrap_or(0) == u64::from(rank.unwrap_or(0)))
            .filter(|o| match (subtype, o["subtype"].as_str()) {
                (Some(want), Some(got)) => want == got,
                _ => true,
            })
            .filter_map(|o| {
                let user = o["user"]["ingameName"].as_str().unwrap_or("").to_string();
                if me.is_some_and(|m| m.eq_ignore_ascii_case(&user)) {
                    return None;
                }
                // `platinum` is the price of a whole bundle of `perTrade` units.
                let bundle = o["perTrade"].as_f64().filter(|n| *n >= 1.0).unwrap_or(1.0);
                Some(Bid { price: o["platinum"].as_f64()? / bundle, user, in_game: o["user"]["status"] == "ingame" })
            })
            .collect()
    };
    let mut asks: Vec<f64> = orders("sell").into_iter().map(|o| o.price).collect();
    asks.sort_by(f64::total_cmp);
    let mut bids = orders("buy");
    bids.sort_by(|a, b| b.price.total_cmp(&a.price));
    Book { asks, bids }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        "2026-12-25T12:00:00Z".parse().unwrap()
    }

    fn parsed(raw: &serde_json::Value) -> ItemStats {
        serde_json::from_value(raw.clone()).unwrap()
    }

    /// An empty cache directory of this test's own.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fft-market-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn age_file(path: &Path, age: Duration) {
        let then = SystemTime::now() - age;
        std::fs::File::options().write(true).open(path).unwrap().set_modified(then).unwrap();
    }

    #[test]
    fn statistics_are_stored_with_only_the_used_fields() {
        let (base, server) = crate::wfm::tests::answer_in_order(vec![(
            200,
            r#"{"payload":{"statistics_closed":{
                "90days":[{"datetime":"2026-12-24T00:00:00.000+00:00","median":12.5,"volume":4,"mod_rank":0,
                           "min_price":1,"max_price":99,"avg_price":13,"id":"x","moving_avg":12}],
                "48hours":[{"datetime":"2026-12-25T00:00:00.000+00:00","median":13,"volume":2,"subtype":"intact","id":"y"}]
            },"statistics_live":{"90days":[]}}}"#,
        )]);
        let (cache, wfm) = (scratch("trimmed"), Wfm::for_test(base));
        let stats = load_item_stats_in(&cache, &wfm, "flow").unwrap().unwrap();
        assert!(server.join().unwrap()[0].starts_with("GET /v1/items/flow/statistics "));
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(cache.join("stats/flow.json")).unwrap()).unwrap();
        assert_eq!(
            stored,
            json!({
                "90days": [{ "datetime": "2026-12-24T00:00:00.000+00:00", "median": 12.5, "volume": 4.0, "mod_rank": 0 }],
                "48hours": [{ "datetime": "2026-12-25T00:00:00.000+00:00", "median": 13.0, "volume": 2.0, "subtype": "intact" }],
            })
        );
        // The server is gone: this comes from the cache.
        assert_eq!(load_item_stats_in(&cache, &wfm, "flow"), Ok(Some(stats)));
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn a_missing_item_is_remembered_and_not_asked_for_again() {
        let (base, server) = crate::wfm::tests::answer_in_order(vec![(404, "{}")]);
        let (cache, wfm) = (scratch("not-found"), Wfm::for_test(base));
        assert_eq!(load_item_stats_in(&cache, &wfm, "gone"), Ok(None));
        assert_eq!(server.join().unwrap().len(), 1);
        assert_eq!(std::fs::read(cache.join("stats/gone.json")).unwrap(), br#"{"not_found":true}"#);
        // A second request would fail: nothing listens any more.
        assert_eq!(load_item_stats_in(&cache, &wfm, "gone"), Ok(None));
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn errors_and_unusable_answers_are_not_cached() {
        let (base, server) = crate::wfm::tests::answer_in_order(vec![(500, "{}"), (200, r#"{"payload":{}}"#)]);
        let (cache, wfm) = (scratch("errors"), Wfm::for_test(base));
        assert!(load_item_stats_in(&cache, &wfm, "flow").unwrap_err().starts_with("HTTP 500"));
        assert!(load_item_stats_in(&cache, &wfm, "flow").unwrap_err().starts_with("Parse"));
        server.join().unwrap();
        assert!(!cache.join("stats/flow.json").exists());
        for slug in ["", "..", "../x", "a/b", r"a\b", "c:x", "a?b"] {
            assert!(load_item_stats_in(&cache, &wfm, slug).unwrap_err().starts_with("Invalid item name"), "{slug:?}");
        }
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn a_full_statistics_file_from_before_still_reads() {
        let cache = scratch("old-format");
        std::fs::create_dir(cache.join("stats")).unwrap();
        let old = json!({ "90days": [{ "datetime": "2026-12-24T00:00:00.000+00:00", "median": 9, "volume": 3,
            "open_price": 8, "donch_top": 12, "id": "x" }], "48hours": [] });
        std::fs::write(cache.join("stats/flow.json"), old.to_string()).unwrap();
        let wfm = Wfm::for_test("http://127.0.0.1:9".into());
        let stats = load_item_stats_in(&cache, &wfm, "flow").unwrap().unwrap();
        assert_eq!((stats.days[0].median, stats.days[0].volume, stats.not_found), (Some(9.0), Some(3.0), false));
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn the_item_list_is_downloaded_once_for_both_readers() {
        let (base, server) =
            crate::wfm::tests::answer_in_order(vec![(200, r#"{"data":[{"id":"a","slug":"flow","i18n":{"en":{"name":"Flow"}}}]}"#)]);
        let (cache, wfm) = (scratch("items"), Wfm::for_test(base));
        std::thread::scope(|scope| {
            let seller = scope.spawn(|| load_market_items_in(&cache, &wfm, |b| Catalog::from_bytes(b).map_err(|e| e.to_string())));
            let ui = scope.spawn(|| load_market_items_in(&cache, &wfm, |b| Ok(b.to_vec())));
            assert!(!seller.join().unwrap().unwrap().is_empty());
            assert!(ui.join().unwrap().unwrap().starts_with(b"{\"data\""));
        });
        assert_eq!(server.join().unwrap().len(), 1);
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn statistics_older_than_a_week_are_deleted() {
        let dir = scratch("prune");
        let day = Duration::from_secs(24 * 3600);
        for (name, days) in [("old.json", 8), ("recent.json", 6), ("fresh.json", 0), ("old.txt", 8)] {
            std::fs::write(dir.join(name), "{}").unwrap();
            age_file(&dir.join(name), day * days);
        }
        prune_old_stats(&dir, STATS_MAX_AGE);
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["fresh.json", "old.txt", "recent.json"]);
        // A missing directory is fine.
        prune_old_stats(&dir.join("absent"), STATS_MAX_AGE);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_forgotten_book_is_fetched_again() {
        // Nothing listens here, so any request fails.
        let mut market = LiveMarket::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())));
        let item = MarketItem { slug: "flow".into(), ..Default::default() };
        let cached = Book { asks: vec![10.0], bids: vec![] };
        market.cache_book(&listing_key("flow", None, None), cached.clone());
        assert_eq!(market.book(&item, None, None), Ok(cached));
        market.forget_books();
        assert_eq!(market.books.capacity(), 0, "the table is given back too");
        assert!(market.book(&item, None, None).is_err());
    }

    #[test]
    fn the_book_cache_drops_expired_entries_and_stays_bounded() {
        let mut market = LiveMarket::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())));
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        for i in 0..MAX_CACHED_BOOKS as u64 {
            market.store_book(format!("k{i}"), Book::default(), at(i));
        }
        assert_eq!(market.books.len(), MAX_CACHED_BOOKS);

        // Refreshing a cached key evicts nothing.
        market.store_book("k0".into(), Book::default(), at(300));
        assert_eq!(market.books.len(), MAX_CACHED_BOOKS);
        assert!(market.books.contains_key("k1"));

        // A new key pushes out the oldest, which is now k1.
        market.store_book("new".into(), Book::default(), at(301));
        assert_eq!(market.books.len(), MAX_CACHED_BOOKS);
        assert!(!market.books.contains_key("k1") && market.books.contains_key("k0"));

        // By now everything up to second 299 has expired.
        market.store_book("later".into(), Book::default(), at(299) + BOOK_TTL);
        let mut left: Vec<&str> = market.books.keys().map(String::as_str).collect();
        left.sort();
        assert_eq!(left, ["k0", "later", "new"]);
    }

    #[test]
    fn sales_are_read_at_the_requested_rank_only() {
        let raw = json!({ "48hours": [], "90days": [
            { "datetime": "2026-12-24T00:00:00.000+00:00", "volume": 27, "median": 312.5, "mod_rank": 5 },
            { "datetime": "2026-12-24T00:00:00.000+00:00", "volume": 130, "median": 12.0, "mod_rank": 0 },
        ]});
        assert_eq!(parse_sales(&parsed(&raw), Some(0), None, now()), Some(Sales { value: 12.0, weekly: 130.0, trend_pct: 0.0 }));
        assert_eq!(parse_sales(&parsed(&raw), Some(5), None, now()).unwrap().value, 312.5);
    }

    #[test]
    fn a_short_spike_does_not_raise_the_price_above_the_week() {
        let raw = json!({
            "48hours": [{ "datetime": "2026-12-25T01:00:00.000+00:00", "volume": 6, "median": 40.0 }],
            "90days": [{ "datetime": "2026-12-22T00:00:00.000+00:00", "volume": 50, "median": 10.0 }],
        });
        assert_eq!(parse_sales(&parsed(&raw), None, None, now()).unwrap().value, 10.0);
    }

    #[test]
    fn old_sales_give_a_price_but_no_volume() {
        let raw = json!({ "48hours": [], "90days": [
            { "datetime": "2026-12-05T00:00:00.000+00:00", "volume": 3, "median": 20.0 },
        ]});
        assert_eq!(parse_sales(&parsed(&raw), None, None, now()), Some(Sales { value: 20.0, weekly: 0.0, trend_pct: 0.0 }));
        assert_eq!(parse_sales(&ItemStats::default(), None, None, now()), None);
    }

    /// The trend of a week at `week` against a month-old price of `older`.
    fn trend(week: (f64, u32), older: (f64, u32)) -> f64 {
        let raw = json!({ "48hours": [], "90days": [
            { "datetime": "2026-12-22T00:00:00.000+00:00", "median": week.0, "volume": week.1 },
            { "datetime": "2026-11-20T00:00:00.000+00:00", "median": older.0, "volume": older.1 },
        ]});
        parse_sales(&parsed(&raw), None, None, now()).unwrap().trend_pct
    }

    #[test]
    fn the_trend_compares_last_week_with_older_sales() {
        assert_eq!(trend((13.0, 20), (10.0, 40)), 30.0);
        assert_eq!(trend((8.0, 20), (10.0, 40)), -20.0);
        // One decimal, and a runaway price is capped.
        assert_eq!(trend((10.0, 20), (9.0, 40)), 11.1);
        assert_eq!(trend((100.0, 20), (1.0, 40)), 500.0);
    }

    #[test]
    fn too_few_sales_give_no_trend() {
        assert_eq!(trend((13.0, 4), (10.0, 40)), 0.0);
        assert_eq!(trend((13.0, 20), (10.0, 4)), 0.0);
        assert_eq!(trend((13.0, 20), (0.0, 40)), 0.0);
        assert_eq!(trend((13.0, 5), (10.0, 5)), 30.0);
    }

    #[test]
    fn the_second_week_back_and_very_old_sales_do_not_count_as_older() {
        let raw = json!({ "48hours": [], "90days": [
            { "datetime": "2026-12-22T00:00:00.000+00:00", "median": 20.0, "volume": 20 },
            { "datetime": "2026-12-14T00:00:00.000+00:00", "median": 10.0, "volume": 20 },
            { "datetime": "2026-09-01T00:00:00.000+00:00", "median": 10.0, "volume": 20 },
        ]});
        assert_eq!(parse_sales(&parsed(&raw), None, None, now()).unwrap().trend_pct, 0.0);
    }

    #[test]
    fn book_prices_are_per_unit_and_skip_our_own_order() {
        let raw = json!({
            "sell": [
                { "platinum": 30, "perTrade": 6, "user": { "ingameName": "A", "status": "ingame" } },
                { "platinum": 4, "user": { "ingameName": "Me", "status": "ingame" } },
                { "platinum": 7, "user": { "ingameName": "B", "status": "online" } },
            ],
            "buy": [{ "platinum": 3, "user": { "ingameName": "C", "status": "ingame" } }],
        });
        let book = parse_book(&raw, None, None, Some("me"));
        assert_eq!(book.asks, vec![5.0, 7.0]);
        assert_eq!(book.bids, vec![Bid { price: 3.0, user: "C".into(), in_game: true }]);
    }

    #[test]
    fn the_mirror_keeps_closed_sales_only() {
        let raw = json!({ "Arcane Reaper": [
            { "order_type": "closed", "median": 12.0, "volume": 130, "mod_rank": 0, "datetime": "x", "id": "y" },
            { "order_type": "sell", "median": 340.0, "volume": 157, "mod_rank": 5 },
        ], "Only Orders": [{ "order_type": "buy", "median": 1.0 }] });
        let mirror = parse_mirror_bytes(raw.to_string().as_bytes()).unwrap();
        assert_eq!(mirror.len(), 1);
        assert_eq!(mirror["arcane reaper"].len(), 1);
        assert_eq!(mirror["arcane reaper"].len(), 1);
    }

    #[test]
    fn unusable_mirror_fields_are_skipped_or_defaulted() {
        let raw = json!({
            "A": [
                { "order_type": "closed", "volume": 1 },
                { "order_type": "closed", "median": "12" },
                { "order_type": 5, "median": 1.0 },
                { "median": 1.0 },
                null,
                { "order_type": "closed", "median": 7, "volume": null, "mod_rank": -1, "subtype": 3 },
                { "order_type": "closed", "median": 8.5, "volume": 2, "subtype": "radiant" },
            ],
            "B": null,
        });
        let mirror = parse_mirror_bytes(raw.to_string().as_bytes()).unwrap();
        assert_eq!(mirror.len(), 1);
        let kept: Vec<_> = mirror["a"].iter().map(|r| (r.quick, r.rank, r.subtype.as_deref())).collect();
        assert_eq!(
            kept,
            [
                (Quick { median: 7.0, volume: 0.0 }, None, None),
                (Quick { median: 8.5, volume: 2.0 }, None, Some("radiant")),
            ]
        );
        for broken in ["", "<html>", "[]", r#"{"a":["#] {
            assert!(parse_mirror_bytes(broken.as_bytes()).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn the_cache_stores_the_fetched_bytes_and_only_good_ones() {
        let path = std::env::temp_dir().join(format!("trader-test-{}-cache.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let parse = |b: &[u8]| serde_json::from_slice::<Vec<u8>>(b).map_err(|e| e.to_string());
        let hour = Duration::from_secs(3600);
        let get = |ttl, fetch: Result<&str, &str>| {
            cached_at(path.clone(), ttl, || fetch.map(|s| s.as_bytes().to_vec()).map_err(String::from), parse)
        };
        assert!(get(hour, Ok("<html>")).is_err());
        assert!(!path.exists());
        assert_eq!(get(hour, Ok("[1, 2]")), Ok(vec![1, 2]));
        assert_eq!(std::fs::read(&path).unwrap(), b"[1, 2]");
        // Fresh: not fetched again.
        assert_eq!(get(hour, Err("unused")), Ok(vec![1, 2]));
        // Expired, and the download is unusable: the old copy stays and is used.
        let old = SystemTime::now() - hour * 2;
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert_eq!(get(hour, Ok("<html>")), Ok(vec![1, 2]));
        assert_eq!(get(hour, Err("down")), Ok(vec![1, 2]));
        // Too old to fall back on.
        assert_eq!(get(Duration::from_secs(60), Err("down")), Err("down".into()));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn releasing_idle_memory_frees_books_and_mirror() {
        assert!(
            std::mem::size_of::<MirrorRecord>() <= 40,
            "MirrorRecord grew to {} bytes",
            std::mem::size_of::<MirrorRecord>()
        );
        let mut market = LiveMarket::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())));
        assert!(!market.holds_idle_memory());
        market.cache_book("k", Book::default());
        market.mirror = parse_mirror_bytes(br#"{"A":[{"order_type":"closed","median":10.0,"volume":2.0}]}"#).unwrap();
        market.mirror_at = Some(Instant::now());
        assert!(market.holds_idle_memory());
        market.release_idle_memory();
        assert_eq!(market.cached_books(), 0);
        assert!(market.mirror.is_empty() && market.mirror_at.is_none());
        assert!(!market.holds_idle_memory());
    }
}
