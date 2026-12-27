//! The automatic buyer's decision rules: which items are worth a buy order
//! (WTB), and how much to bid so that reselling still pays. Like `planner` it
//! only decides; `reconcile` and `engine` carry it out.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::catalog::{Catalog, MarketItem};
use super::listing_key;
use super::market::MarketData;

/// Items the user may name; also bounds the requests they cost.
const MAX_TARGETS: usize = 20;
/// Items looked at when the user names none.
const MAX_CANDIDATES: usize = 18;
/// A price that fell this many percent is still falling: never bid on it.
const FALLING_KNIFE_PCT: f64 = -15.0;
/// Below this an order is not worth one of the daily trades.
const MIN_BID: u32 = 5;
/// Enough spare copies to stop buying more.
const ENOUGH_COPIES: i64 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct BuyConfig {
    /// Off unless the user switches it on: it commits platinum.
    pub enabled: bool,
    /// Buy orders kept open at once.
    pub max_orders: u32,
    /// Platinum all open buy orders may add up to.
    pub max_budget: u32,
    /// Least platinum a resale must bring in on top of the bid.
    pub min_profit: u32,
    /// The same as a percentage of the bid.
    pub min_margin_pct: u32,
    pub min_weekly_sales: u32,
    pub max_item_price: u32,
    /// Slugs to buy. Empty: pick from the whole market.
    pub targets: Vec<String>,
}

impl Default for BuyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_orders: 4,
            max_budget: 300,
            min_profit: 20,
            min_margin_pct: 25,
            min_weekly_sales: 25,
            max_item_price: 150,
            targets: Vec::new(),
        }
    }
}

impl BuyConfig {
    /// Bring values typed in the UI back into a range that is safe to run with.
    pub fn sanitized(mut self) -> Self {
        self.max_orders = self.max_orders.clamp(1, 10);
        self.max_budget = self.max_budget.clamp(10, 100_000);
        self.min_profit = self.min_profit.clamp(5, 500);
        self.min_margin_pct = self.min_margin_pct.clamp(10, 80);
        self.min_weekly_sales = self.min_weekly_sales.clamp(5, 500);
        self.max_item_price = self.max_item_price.clamp(10, 5000);
        let mut seen = HashSet::new();
        self.targets.retain_mut(|slug| {
            *slug = slug.trim().to_lowercase();
            !slug.is_empty() && seen.insert(slug.clone())
        });
        self.targets.truncate(MAX_TARGETS);
        self.targets.shrink_to_fit();
        self
    }
}

/// One buy order worth opening.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuyLine {
    pub key: String,
    pub slug: String,
    pub name: String,
    pub item_id: String,
    pub rank: Option<u32>,
    pub subtype: Option<String>,
    pub bulk: bool,
    pub bid: u32,
    /// The most that still leaves the wanted profit and margin.
    pub max_bid: u32,
    pub quantity: u32,
    pub top_competitor_bid: Option<u32>,
    pub lowest_ask: u32,
    pub expected_sell: f64,
    pub expected_profit: u32,
    /// Profit as a percentage of the bid.
    pub margin_pct: f64,
    pub weekly: f64,
    pub trend_pct: f64,
    pub reason: String,
}

/// The variant of an item to buy: unranked, and relics intact, which is how the
/// game's trade window reports them. `None` for what cannot be ordered safely.
fn variant(item: &MarketItem) -> Option<(Option<u32>, Option<&'static str>)> {
    if item.has_tag("relic") {
        return Some((None, Some("intact")));
    }
    let unclear = item.has_subtypes || item.has_stars || item.has_tag("imprint") || item.slug.contains("riven_mod");
    (!unclear).then(|| (item.max_rank.map(|_| 0), None))
}

/// Prime sets, prime parts, mods and arcanes: what sells often enough to flip.
fn is_flippable(item: &MarketItem) -> bool {
    let prime = item.has_tag("prime") && (item.has_tag("set") || item.ducats.is_some());
    !item.has_tag("relic") && (prime || item.has_tag("mod") || item.has_tag("arcane_enhancement"))
}

/// The user's targets in their order, or else the most promising items by the
/// price mirror. Costs no request.
fn candidates<'a>(
    catalog: &'a Catalog,
    market: &dyn MarketData,
    allowed: impl Fn(&MarketItem) -> bool,
    cfg: &BuyConfig,
) -> Vec<&'a MarketItem> {
    let items = catalog.items().iter().filter(|i| allowed(i));
    if !cfg.targets.is_empty() {
        let wanted = |i: &&MarketItem| cfg.targets.contains(&i.slug);
        let by_slug: HashMap<&str, &MarketItem> = items.filter(wanted).map(|i| (i.slug.as_str(), i)).collect();
        return cfg.targets.iter().filter_map(|t| by_slug.get(t.as_str()).copied()).collect();
    }
    let mut scored: Vec<(f64, &MarketItem)> = items
        .filter(|i| is_flippable(i))
        .filter_map(|item| {
            let (rank, subtype) = variant(item)?;
            let q = market.quick(item, rank, subtype)?;
            let fits = q.median >= f64::from(cfg.min_profit) * 2.0
                && q.median <= f64::from(cfg.max_item_price) * 2.0
                && q.volume * 7.0 >= f64::from(cfg.min_weekly_sales) * 0.7;
            fits.then(|| (q.median * q.volume.sqrt(), item))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.slug.cmp(&b.1.slug)));
    scored.truncate(MAX_CANDIDATES);
    scored.into_iter().map(|(_, item)| item).collect()
}

/// The buy order for one item, or `None` if flipping it does not pay.
fn price_line(
    item: &MarketItem,
    rank: Option<u32>,
    subtype: Option<&str>,
    market: &mut dyn MarketData,
    cfg: &BuyConfig,
) -> Result<Option<BuyLine>, String> {
    let Some(sales) = market.sales(item, rank, subtype)? else { return Ok(None) };
    // Checked before the order book, which would cost another request.
    if sales.weekly < f64::from(cfg.min_weekly_sales) || sales.trend_pct <= FALLING_KNIFE_PCT {
        return Ok(None);
    }
    let book = market.book(item, rank, subtype)?;
    let Some(&lowest_ask) = book.asks.first() else { return Ok(None) };
    let expected_sell = sales.value.min(lowest_ask);
    let min_profit = f64::from(cfg.min_profit);
    let by_margin = expected_sell / (1.0 + f64::from(cfg.min_margin_pct) / 100.0);
    let max_bid = (expected_sell - min_profit).min(by_margin).floor().min(f64::from(cfg.max_item_price)).max(0.0) as u32;
    let top_competitor_bid = book.bids.first().map(|b| b.price.floor() as u32);
    let bid = top_competitor_bid.map_or(max_bid, |c| c.saturating_add(1).min(max_bid));
    let profit = expected_sell - f64::from(bid);
    if bid < MIN_BID || f64::from(bid) >= lowest_ask || profit < min_profit {
        return Ok(None);
    }
    let reason = match top_competitor_bid {
        Some(c) if bid > c => format!("top competitor bids {c}p, outbidding by 1p"),
        Some(c) => format!("top competitor bids {c}p; not going above the profit limit of {max_bid}p"),
        None => "no competing buyer, bidding at the profit limit".into(),
    };
    Ok(Some(BuyLine {
        key: listing_key(&item.slug, rank, subtype),
        slug: item.slug.clone(),
        name: item.name.clone(),
        item_id: item.id.clone(),
        rank,
        subtype: subtype.map(String::from),
        bulk: item.bulk,
        bid,
        max_bid,
        quantity: 1,
        top_competitor_bid,
        lowest_ask: lowest_ask.floor() as u32,
        expected_sell,
        // Rounded down, never promising more than there is.
        expected_profit: profit.floor() as u32,
        margin_pct: (profit / f64::from(bid) * 1000.0).round() / 10.0,
        weekly: sales.weekly,
        trend_pct: sales.trend_pct,
        reason,
    }))
}

/// The buy orders to hold open, best first, within the budget and the slots.
/// Asks the market nothing at all while switched off.
///
/// `free_by_slug` is how many spare copies the inventory already has. Items that
/// could not be priced go into `unknown`: their open orders are to be left alone.
pub fn plan_buys(
    catalog: &Catalog,
    market: &mut dyn MarketData,
    free_by_slug: &HashMap<String, i64>,
    locked: &[String],
    cfg: &BuyConfig,
    unknown: &mut HashSet<String>,
) -> Vec<BuyLine> {
    if !cfg.enabled {
        return Vec::new();
    }
    // The state file could hold anything, and this spends platinum.
    let cfg = &cfg.clone().sanitized();
    let locked: HashSet<&str> = locked.iter().map(String::as_str).collect();
    let allowed = |item: &MarketItem| {
        !locked.contains(item.slug.as_str()) && free_by_slug.get(&item.slug).copied().unwrap_or(0) < ENOUGH_COPIES
    };
    let mut found: Vec<BuyLine> = Vec::new();
    for item in candidates(catalog, market, allowed, cfg) {
        let Some((rank, subtype)) = variant(item) else { continue };
        match price_line(item, rank, subtype, market, cfg) {
            Ok(line) => found.extend(line),
            Err(e) => {
                tracing::warn!("could not price {} for buying: {e}", item.slug);
                unknown.insert(listing_key(&item.slug, rank, subtype));
            }
        }
    }
    let score = |l: &BuyLine| f64::from(l.expected_profit) * l.weekly.sqrt();
    found.sort_by(|a, b| score(b).total_cmp(&score(a)).then_with(|| a.key.cmp(&b.key)));

    let mut lines: Vec<BuyLine> = Vec::new();
    let mut used_budget = 0;
    for line in found {
        // One that is too dear leaves room for a cheaper one further down.
        if lines.len() < cfg.max_orders as usize && used_budget + line.bid <= cfg.max_budget {
            used_budget += line.bid;
            lines.push(line);
        }
    }
    // ensures: the plan fits budget and slots, and every line leaves its profit.
    debug_assert!(lines.iter().map(|l| l.bid * l.quantity).sum::<u32>() <= cfg.max_budget, "plan_buys: over budget");
    debug_assert!(lines.len() <= cfg.max_orders as usize, "plan_buys: too many orders");
    debug_assert!(
        lines.iter().all(|l| l.bid <= l.max_bid
            && l.bid < l.lowest_ask
            && l.expected_sell - f64::from(l.bid) >= f64::from(cfg.min_profit)
            && l.trend_pct > FALLING_KNIFE_PCT),
        "plan_buys: an order that does not pay: {lines:?}"
    );
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seller::market::{Bid, Book, Quick, Sales};

    #[derive(Default)]
    struct Fake {
        items: Vec<MarketItem>,
        sales: HashMap<String, Sales>,
        books: HashMap<String, Book>,
        offline: HashSet<String>,
        /// Items whose statistics or book were asked for.
        asked: Vec<String>,
    }

    impl MarketData for Fake {
        fn quick(&self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Option<Quick> {
            self.sales.get(&item.slug).map(|s| Quick { median: s.value, volume: s.weekly / 7.0 })
        }
        fn sales(&mut self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Result<Option<Sales>, String> {
            self.asked.push(item.slug.clone());
            if self.offline.contains(&item.slug) {
                return Err("HTTP 503".into());
            }
            Ok(self.sales.get(&item.slug).copied())
        }
        fn book(&mut self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Result<Book, String> {
            self.asked.push(item.slug.clone());
            Ok(self.books.get(&item.slug).cloned().unwrap_or_default())
        }
    }

    impl Fake {
        /// A mod that sells at `value`, is offered at `ask` and wanted at `bid`.
        fn add(&mut self, slug: &str, value: f64, weekly: f64, ask: f64, bid: Option<f64>) -> &mut MarketItem {
            self.sales.insert(slug.into(), Sales { value, weekly, trend_pct: 0.0 });
            let bids = bid.map(|price| Bid { price, user: "rival".into(), in_game: true }).into_iter().collect();
            self.books.insert(slug.into(), Book { asks: vec![ask], bids });
            self.items.push(MarketItem {
                id: format!("id-{slug}"), slug: slug.into(), name: slug.into(), max_rank: Some(5),
                tags: ["mod"].iter().collect(), ..Default::default()
            });
            self.items.last_mut().unwrap()
        }
        fn trend(&mut self, slug: &str, pct: f64) {
            self.sales.get_mut(slug).unwrap().trend_pct = pct;
        }
        fn plan_with(&mut self, held: &[(&str, i64)], locked: &[&str], cfg: &BuyConfig) -> (Vec<BuyLine>, HashSet<String>) {
            let catalog = Catalog::from_items(self.items.clone());
            let held = held.iter().map(|(s, n)| (s.to_string(), *n)).collect();
            let locked: Vec<String> = locked.iter().map(|s| s.to_string()).collect();
            let mut unknown = HashSet::new();
            let lines = plan_buys(&catalog, self, &held, &locked, cfg, &mut unknown);
            (lines, unknown)
        }
        fn plan(&mut self, cfg: &BuyConfig) -> Vec<BuyLine> {
            self.plan_with(&[], &[], cfg).0
        }
    }

    fn on() -> BuyConfig {
        BuyConfig { enabled: true, ..Default::default() }
    }
    fn slugs(lines: &[BuyLine]) -> Vec<&str> {
        lines.iter().map(|l| l.slug.as_str()).collect()
    }

    #[test]
    fn switched_off_it_plans_nothing_and_asks_nothing() {
        assert!(!BuyConfig::default().enabled);
        let mut m = Fake::default();
        m.add("a", 100.0, 100.0, 100.0, None);
        assert!(m.plan(&BuyConfig::default()).is_empty());
        assert!(m.asked.is_empty());
    }

    #[test]
    fn it_bids_one_over_the_rival_but_never_over_the_limit() {
        let mut m = Fake::default();
        m.add("a", 100.0, 100.0, 110.0, Some(50.0));
        let line = m.plan(&on()).remove(0);
        // 100 / 1.25 = 80, which also leaves the 20p profit.
        assert_eq!((line.bid, line.max_bid, line.top_competitor_bid), (51, 80, Some(50)));
        assert_eq!((line.expected_sell, line.expected_profit, line.lowest_ask), (100.0, 49, 110));
        assert_eq!((line.key.as_str(), line.rank, line.quantity), ("a|0|", Some(0), 1));

        for (rival, bid) in [(Some(79.0), 80), (Some(80.0), 80), (Some(95.0), 80), (None, 80)] {
            let mut m = Fake::default();
            m.add("a", 100.0, 100.0, 110.0, rival);
            assert_eq!(m.plan(&on())[0].bid, bid, "{rival:?}");
        }
    }

    #[test]
    fn the_limit_follows_the_tightest_of_profit_margin_price_cap_and_ask() {
        let bid = |value: f64, ask: f64, cfg: &BuyConfig| {
            let mut m = Fake::default();
            m.add("a", value, 100.0, ask, None);
            m.plan(cfg).first().map(|l| l.bid)
        };
        assert_eq!(bid(50.0, 60.0, &on()), Some(30), "profit: 50 - 20");
        assert_eq!(bid(150.0, 200.0, &on()), Some(120), "margin: 150 / 1.25");
        assert_eq!(bid(290.0, 300.0, &on()), Some(150), "price cap");
        assert_eq!(bid(100.0, 60.0, &on()), Some(40), "resale at the cheapest ask");
        assert_eq!(bid(100.0, 24.0, &on()), None, "a bid of 4p is not worth a trade");
    }

    #[test]
    fn a_falling_knife_a_slow_item_and_an_empty_book_are_left_out() {
        let mut m = Fake::default();
        for slug in ["crash", "edge", "dip", "slow", "noask"] {
            m.add(slug, 100.0, if slug == "slow" { 24.0 } else { 100.0 }, 100.0, None);
        }
        m.trend("crash", -40.0);
        m.trend("edge", -15.0);
        m.trend("dip", -14.9);
        m.books.insert("noask".into(), Book::default());
        assert_eq!(slugs(&m.plan(&on())), ["dip"]);
        assert_eq!(m.asked.iter().filter(|s| *s == "crash").count(), 1, "no order book for it");
    }

    #[test]
    fn budget_and_slots_are_filled_best_first() {
        let mut m = Fake::default();
        // Bids 120, 80, 80 and 40; the best score comes first.
        m.add("a", 150.0, 400.0, 150.0, None);
        m.add("b", 100.0, 300.0, 100.0, None);
        m.add("c", 100.0, 200.0, 100.0, None);
        m.add("d", 60.0, 100.0, 60.0, None);
        let cfg = |max_budget, max_orders| BuyConfig { max_budget, max_orders, ..on() };
        assert_eq!(slugs(&m.plan(&cfg(1000, 4))), ["a", "b", "c", "d"]);
        assert_eq!(slugs(&m.plan(&cfg(1000, 2))), ["a", "b"]);
        // "b" and "c" no longer fit behind "a", the cheaper "d" does.
        assert_eq!(slugs(&m.plan(&cfg(160, 4))), ["a", "d"]);
        assert!(m.plan(&cfg(39, 4)).is_empty());
    }

    #[test]
    fn locked_items_and_those_held_twice_are_skipped_without_a_request() {
        let mut m = Fake::default();
        for slug in ["locked", "two", "one"] {
            m.add(slug, 100.0, 100.0, 100.0, None);
        }
        for targets in [vec![], vec!["locked".to_string(), "two".into(), "one".into()]] {
            m.asked.clear();
            let (lines, _) = m.plan_with(&[("two", 2), ("one", 1)], &["locked"], &BuyConfig { targets, ..on() });
            assert_eq!(slugs(&lines), ["one"]);
            assert_eq!(m.asked, ["one", "one"]);
        }
    }

    #[test]
    fn targets_replace_the_automatic_pool() {
        let mut m = Fake::default();
        m.add("popular", 100.0, 500.0, 100.0, None);
        // Too few quick sales for the pool, and no flippable kind either.
        m.add("wanted", 100.0, 30.0, 100.0, None).tags = Default::default();
        m.add("meso", 100.0, 30.0, 100.0, None).tags = ["relic"].iter().collect();
        assert_eq!(slugs(&m.plan(&on())), ["popular"]);
        let targets = vec!["wanted".into(), "no_such_item".into(), "meso".into()];
        let lines = m.plan(&BuyConfig { targets, ..on() });
        assert_eq!(lines.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["meso||intact", "wanted|0|"]);
    }

    #[test]
    fn the_pool_is_limited_to_the_best_items_of_the_right_kind_and_price() {
        let mut m = Fake::default();
        for i in 0..30 {
            m.add(&format!("m{i:02}"), 100.0, 50.0 + f64::from(i), 100.0, None);
        }
        m.add("cheap", 39.0, 500.0, 39.0, None);
        m.add("dear", 301.0, 500.0, 301.0, None);
        m.add("riven_mod_x", 100.0, 500.0, 100.0, None);
        m.add("sized", 100.0, 500.0, 100.0, None).has_subtypes = true;
        m.add("weapon", 100.0, 500.0, 100.0, None).tags = Default::default();
        m.plan(&on());
        let asked: HashSet<&str> = m.asked.iter().map(String::as_str).collect();
        assert_eq!(asked.len(), MAX_CANDIDATES);
        assert!((12..30).all(|i| asked.contains(format!("m{i:02}").as_str())), "{asked:?}");
    }

    #[test]
    fn what_could_not_be_priced_is_reported_as_unknown() {
        let mut m = Fake::default();
        m.add("a", 100.0, 100.0, 100.0, None);
        m.add("b", 100.0, 100.0, 100.0, None);
        m.offline.insert("a".into());
        let (lines, unknown) = m.plan_with(&[], &[], &on());
        assert_eq!(slugs(&lines), ["b"]);
        assert_eq!(unknown, HashSet::from(["a|0|".to_string()]));
    }

    #[test]
    fn settings_are_brought_into_range() {
        let of = |n: u32, targets| {
            BuyConfig {
                enabled: true, max_orders: n, max_budget: n, min_profit: n, min_margin_pct: n, min_weekly_sales: n,
                max_item_price: n, targets,
            }
            .sanitized()
        };
        let numbers =
            |c: &BuyConfig| [c.max_orders, c.max_budget, c.min_profit, c.min_margin_pct, c.min_weekly_sales, c.max_item_price];
        assert_eq!(numbers(&of(0, vec![])), [1, 10, 5, 10, 5, 10]);
        assert_eq!(numbers(&of(u32::MAX, vec![])), [10, 100_000, 500, 80, 500, 5000]);
        let messy = [" Flow ", "", "flow", "  ", "part"].map(String::from).to_vec();
        assert_eq!(of(1, messy).targets, ["flow", "part"]);
        assert_eq!(of(1, (0..50).map(|i| format!("s{i}")).collect()).targets.len(), 20);
        assert_eq!(BuyConfig::default().sanitized(), BuyConfig::default());
    }
}
