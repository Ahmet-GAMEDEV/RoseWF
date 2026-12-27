//! Contracts checked over thousands of generated scenarios. The generator is
//! seeded, so a failure repeats; every assertion names the case that broke.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use super::buyer::{plan_buys, BuyConfig};
use super::catalog::{Catalog, MarketItem};
use super::market::{Bid, Book, MarketData, Quick, Sales};
use super::planner::*;
use super::reconcile::*;
use super::source::{Component, GameData, GameItem, Inventory, OwnedItem};
use crate::wfm::RateLimiter;

const STRATEGIES: [Strategy; 3] = [Strategy::Balanced, Strategy::FastCash, Strategy::MaxPlatPerTrade];

/// xorshift64.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// 0 up to, not including, `n`.
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, low: i64, high: i64) -> i64 {
        low + self.below((high - low + 1) as u64) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    /// A price with one decimal, small ones as likely as large ones.
    fn price(&mut self) -> f64 {
        let top = [200, 2_000, 20_000][self.below(3) as usize];
        self.range(1, top) as f64 / 10.0
    }
    fn sales(&mut self) -> Sales {
        Sales { value: self.price(), weekly: self.below(400) as f64, trend_pct: self.range(-60, 90) as f64 }
    }
    fn book(&mut self) -> Book {
        let mut asks: Vec<f64> = (0..self.below(5)).map(|_| self.range(1, 2_500) as f64).collect();
        asks.sort_by(f64::total_cmp);
        let mut bids: Vec<Bid> = (0..self.below(3))
            .map(|i| Bid { user: format!("u{i}"), price: self.range(1, 2_500) as f64, in_game: self.chance(50) })
            .collect();
        bids.sort_by(|a, b| b.price.total_cmp(&a.price));
        Book { asks, bids }
    }
    fn listed(&mut self) -> Option<Listed> {
        self.chance(60).then(|| Listed {
            hours: self.below(200) as f64,
            hours_since_reprice: self.chance(50).then(|| self.below(80) as f64),
            current_price: self.chance(70).then(|| self.range(1, 2_500) as u32),
        })
    }
}

fn now() -> DateTime<Utc> {
    "2026-12-25T12:00:00Z".parse().unwrap()
}

// ── 1. Pricing ───────────────────────────────────────────────────────────────

#[test]
fn prices_keep_their_floor_value_limit_high_bid_and_ceiling() {
    let (mut floored, mut bids, mut raises) = (0, 0, 0);
    for case in 0..20_000 {
        let r = &mut Rng::new(case);
        let (sales, book, listed) = (r.sales(), r.book(), r.listed());
        let floor = r.range(1, 60) as u32;
        let margin = r.below(51) as u32;
        let liquid = sales.weekly >= 10.0;
        let fair_bid = book.bids.first().filter(|b| liquid && b.price <= 1.5 * sales.value).map(|b| b.price.round() as u32);

        let plain = list_price(sales, &book, listed);
        let base = floored_list_price(sales, &book, listed, floor);
        assert!(base >= plain, "case {case}: the floor lowered a price");
        floored += u32::from(base > plain);
        if list_price(sales, &book, None) >= floor {
            assert!(base >= floor, "case {case}: {base} under floor {floor}");
        }
        if !book.asks.is_empty() {
            assert!(base >= (0.6 * sales.value).round() as u32, "case {case}: {base} under 60 % of {}", sales.value);
            assert!(fair_bid.is_none_or(|bid| base >= bid), "case {case}: {base} under the bid {fair_bid:?}");
            bids += u32::from(fair_bid.is_some());
        }

        let fast = fast_cash_price(base, sales, &book, floor);
        assert!(fast <= base, "case {case}: fast cash {fast} above {base}");
        if !book.asks.is_empty() {
            let least = floor.max((0.6 * sales.value - 1e-9).ceil() as u32);
            assert!(fast >= floor.min(base) && fast >= least.min(base), "case {case}: fast cash {fast} too low");
            assert!(fair_bid.is_none_or(|bid| fast >= bid.min(base)), "case {case}: fast cash {fast} under the bid");
        }

        if let Some(raised) = rising_price(base, sales, &book, listed, margin) {
            raises += 1;
            let ceiling = sales.value * (1.2 + f64::from(margin) / 100.0).min(1.8);
            assert!(raised > base, "case {case}");
            assert!(f64::from(raised) <= ceiling + 1e-9, "case {case}: {raised} over ceiling {ceiling}");
        }
    }
    // The generator must actually reach what is being checked.
    assert!(floored > 10 && bids > 100 && raises > 100, "{floored} floored, {bids} bids, {raises} raises");
}

// ── 1 and 4. Whole plans: every strategy, and the near sets ──────────────────

#[derive(Default)]
struct RandomMarket {
    sales: HashMap<String, Sales>,
    books: HashMap<String, Book>,
    offline: HashSet<String>,
}

impl MarketData for RandomMarket {
    fn quick(&self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Option<Quick> {
        self.sales.get(&item.slug).map(|s| Quick { median: s.value, volume: s.weekly / 7.0 })
    }
    fn sales(&mut self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Result<Option<Sales>, String> {
        if self.offline.contains(&item.slug) {
            return Err("HTTP 503".into());
        }
        Ok(self.sales.get(&item.slug).copied())
    }
    fn book(&mut self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Result<Book, String> {
        Ok(self.books.get(&item.slug).cloned().unwrap_or_default())
    }
}

struct World {
    inventory: Inventory,
    game: GameData,
    items: Vec<MarketItem>,
    market: RandomMarket,
}

impl World {
    fn empty() -> Self {
        World {
            inventory: Inventory { items: HashMap::new(), saved_at: now() },
            game: GameData::default(),
            items: Vec::new(),
            market: RandomMarket::default(),
        }
    }

    fn add(&mut self, slug: &str, tags: &[&str], owned: i64) -> &mut MarketItem {
        let unique = format!("/L/{slug}");
        if owned > 0 {
            let name = slug.to_string();
            self.inventory.items.insert(unique.clone(), OwnedItem { name, amount: owned, mod_ranks: None, mastery_rank: None });
        }
        self.items.push(MarketItem {
            id: slug.into(), slug: slug.into(), game_ref: unique, name: slug.into(),
            tags: tags.iter().collect(), ..Default::default()
        });
        self.items.last_mut().unwrap()
    }

    /// Sales, a book and sometimes an outage for `slug`.
    fn quote(&mut self, r: &mut Rng, slug: &str, value_times: f64) {
        if r.chance(92) {
            let mut sales = r.sales();
            sales.value *= value_times;
            self.market.sales.insert(slug.into(), sales);
        }
        if r.chance(3) {
            self.market.offline.insert(slug.into());
        }
        self.market.books.insert(slug.into(), r.book());
    }

    fn prime_weapon(&mut self, set: &str, recipe: Vec<Component>) {
        let item = GameItem { name: format!("{set} Prime"), category: "Primary".into(), ..Default::default() };
        self.game.items.insert(format!("/L/{set}"), item);
        self.game.recipes.insert(format!("/L/{set}"), recipe);
    }

    /// Up to 30 prime sets of 2 to 4 parts each, some naming a part twice in
    /// their recipe, and a few mods.
    fn random(r: &mut Rng) -> Self {
        let mut w = World::empty();
        for s in 0..r.below(31) {
            let set = format!("s{s:02}");
            w.add(&set, &["set", "prime"], 0);
            // Sets are usually worth more than a part, so that near sets happen.
            w.quote(r, &set, 3.0);
            let mut recipe = Vec::new();
            for p in 0..r.range(2, 4) {
                let part = format!("{set}_{p}");
                let owned = r.range(0, 3);
                w.add(&part, &["prime"], owned).ducats = Some([15, 45, 100][r.below(3) as usize]);
                w.quote(r, &part, 1.0);
                let component = part_of(&part, r.range(1, 2));
                if r.chance(10) {
                    recipe.push(component.clone());
                }
                recipe.push(component);
            }
            w.prime_weapon(&set, recipe);
        }
        for m in 0..r.below(8) {
            let slug = format!("mod{m}");
            let owned = r.range(1, 9);
            w.add(&slug, &["mod"], owned).max_rank = Some(5);
            w.quote(r, &slug, 1.0);
        }
        w
    }

    fn plan(&mut self, catalog: &Catalog, config: &Config) -> Plan {
        let inputs = Inputs {
            inventory: &self.inventory, game: &self.game, catalog, config,
            listed: &HashMap::new(), sold: &HashMap::new(), trades_today: 0,
        };
        plan(&inputs, &mut self.market, now())
    }
}

fn part_of(slug: &str, count: i64) -> Component {
    Component { unique_name: format!("/L/{slug}").into(), name: "Prime Part".into(), count, components: Box::default() }
}

#[test]
fn every_strategy_plans_finite_prices_and_sound_near_sets() {
    let (mut lines, mut near) = (0, 0);
    for case in 0..600 {
        let r = &mut Rng::new(case);
        let mut world = World::random(r);
        let catalog = Catalog::from_items(world.items.clone());
        for strategy in STRATEGIES {
            let config = Config {
                strategy,
                max_listings: r.range(1, 40) as usize,
                min_weekly_sales: r.below(40) as u32,
                keep_unbuilt_sets: r.chance(50),
                ..Config::default()
            };
            let plan = world.plan(&catalog, &config);

            assert!(plan.sell.len() <= config.max_listings, "case {case} {strategy:?}");
            for line in plan.sell.iter().chain(&plan.waiting) {
                lines += 1;
                assert!(line.price >= 1 && line.quantity >= 1, "case {case} {strategy:?}: {line:?}");
                assert!(line.value.is_finite() && line.score.is_finite(), "case {case} {strategy:?}: {line:?}");
            }

            assert!(plan.near_sets.len() <= 15, "case {case}");
            assert!(plan.near_sets.windows(2).all(|w| w[0].net_profit >= w[1].net_profit), "case {case}: order");
            for n in &plan.near_sets {
                near += 1;
                assert!(n.set_value >= 15.0 && n.net_profit >= 5.0, "case {case}: {n:?}");
                assert!((1..=2).contains(&n.missing_qty) && n.owned_parts >= 2, "case {case}: {n:?}");
                assert_eq!(n.owned_parts + n.missing_qty, n.total_parts, "case {case}: {n:?}");
            }
        }
    }
    assert!(lines > 1_000 && near > 100, "only {lines} lines and {near} near sets");
}

#[test]
fn a_part_named_twice_in_a_recipe_is_needed_twice() {
    let mut w = World::empty();
    w.add("twin", &["set", "prime"], 0);
    w.add("twin_part", &["prime"], 1);
    w.prime_weapon("twin", vec![part_of("twin_part", 1), part_of("twin_part", 1)]);
    w.market.sales.insert("twin".into(), Sales { value: 100.0, weekly: 100.0, trend_pct: 0.0 });
    let catalog = Catalog::from_items(w.items.clone());

    let sets = prime_sets(&w.inventory, &w.game, &catalog);
    assert_eq!(sets[0].parts, vec![("/L/twin_part".to_string(), 2)]);
    // One copy must not be offered as a whole set.
    let plan = w.plan(&catalog, &Config::default());
    assert!(plan.sell.iter().all(|l| l.slug != "twin"), "{:?}", plan.sell);
}

// ── 2. The user's own listings ───────────────────────────────────────────────

fn sell_line(key: &str, price: u32, quantity: u32) -> SellLine {
    SellLine {
        key: key.into(), item_id: key.into(), slug: key.into(), name: key.into(), kind: Kind::Mod, rank: None,
        subtype: None, bulk: false, quantity, price, value: 0.0, weekly: 0.0, trend_pct: 0.0,
        trend: Trend::Stable, margin_note: None, reason: String::new(), buyer: None, score: 0.0,
    }
}

#[test]
fn reconcile_leaves_the_users_listings_alone_and_respects_the_limits() {
    let (mut changes, mut creates) = (0, 0);
    for case in 0..10_000 {
        let r = &mut Rng::new(case);
        let key = |r: &mut Rng| format!("k{}", r.below(12));
        // The plan has one line per key.
        let sell: Vec<SellLine> = (0..12)
            .filter_map(|k| {
                if r.chance(55) { Some(sell_line(&format!("k{k}"), r.range(1, 40) as u32, r.below(5) as u32)) } else { None }
            })
            .collect();
        let mut orders = Vec::new();
        let mut managed = HashMap::new();
        for i in 0..r.below(12) {
            let order = LiveOrder {
                id: format!("o{i}"), key: key(r), name: String::new(), platinum: r.range(1, 40) as u32,
                quantity: r.range(1, 5) as u32, visible: r.chance(90), per_trade: 1,
            };
            let ours = r.chance(60);
            if ours {
                let edited = r.chance(20);
                managed.insert(order.id.clone(), Managed {
                    key: order.key.clone(), name: String::new(), slug: String::new(),
                    price: order.platinum + u32::from(edited), quantity: order.quantity, visible: order.visible,
                    listed_at: now(), repriced_at: None,
                });
            }
            // Some of ours are gone from the site.
            if !ours || r.chance(80) {
                orders.push(order);
            }
        }
        let cooldown: HashMap<String, DateTime<Utc>> =
            (0..r.below(5)).map(|_| (key(r), now() - chrono::Duration::hours(r.range(0, 48)))).collect();
        let unknown: HashSet<String> = (0..r.below(3)).map(|_| key(r)).collect();
        let limits = Limits { max_creates: r.below(6) as usize, may_grow: r.chance(75) };

        let out = reconcile(&sell, &unknown, &orders, &managed, &cooldown, now(), limits);

        let mut created = 0;
        for action in &out.actions {
            match action {
                Action::Update { order_id, .. } | Action::Delete { order_id, .. } => {
                    changes += 1;
                    assert!(managed.contains_key(order_id), "case {case}: {action:?} is not ours");
                    assert!(!out.released.contains(order_id), "case {case}: {action:?} was edited by hand");
                }
                Action::Create { key } => {
                    created += 1;
                    assert!(out.vanished.iter().all(|id| managed[id].key != *key), "case {case}: {key} just vanished");
                    let cooling = cooldown.get(key).is_some_and(|t| now() - *t < chrono::Duration::hours(24));
                    assert!(!cooling, "case {case}: {key} is cooling down");
                    assert!(orders.iter().all(|o| o.key != *key), "case {case}: {key} is already listed");
                }
            }
        }
        creates += created;
        assert!(created <= limits.max_creates, "case {case}");
        assert!(limits.may_grow || created == 0, "case {case}");
    }
    assert!(changes > 1_000 && creates > 1_000, "only {changes} changes and {creates} creates");
}

#[test]
fn buy_plans_stay_within_budget_and_always_leave_their_profit() {
    let mut lines = 0;
    for case in 0..3_000 {
        let r = &mut Rng::new(case);
        let mut world = World::random(r);
        let catalog = Catalog::from_items(world.items.clone());
        let slugs: Vec<String> = world.items.iter().map(|i| i.slug.clone()).collect();
        let some = |r: &mut Rng, percent| slugs.iter().filter(|_| r.chance(percent)).cloned().collect::<Vec<_>>();
        let cfg = BuyConfig {
            enabled: true,
            max_orders: r.range(1, 10) as u32,
            max_budget: r.range(10, 1_000) as u32,
            min_profit: r.range(5, 40) as u32,
            min_margin_pct: r.range(10, 80) as u32,
            min_weekly_sales: r.range(5, 100) as u32,
            max_item_price: r.range(10, 500) as u32,
            targets: if r.chance(50) { some(r, 30) } else { vec![] },
        };
        let locked = some(r, 10);
        let held: HashMap<String, i64> = slugs.iter().map(|s| (s.clone(), r.range(0, 3))).collect();

        let mut unknown = HashSet::new();
        let plan = plan_buys(&catalog, &mut world.market, &held, &locked, &cfg, &mut unknown);

        assert!(plan.len() <= cfg.max_orders as usize, "case {case}");
        assert!(plan.iter().map(|l| l.bid * l.quantity).sum::<u32>() <= cfg.max_budget, "case {case}");
        let keys: HashSet<&str> = plan.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(keys.len(), plan.len(), "case {case}: one order per item");
        for l in &plan {
            lines += 1;
            let bid = f64::from(l.bid);
            assert!(l.bid >= 5 && l.bid <= l.max_bid && l.max_bid <= cfg.max_item_price, "case {case}: {l:?}");
            assert!(l.bid < l.lowest_ask && l.expected_sell - bid >= f64::from(cfg.min_profit), "case {case}: {l:?}");
            assert!(l.expected_profit >= cfg.min_profit, "case {case}: {l:?}");
            let least = bid * (1.0 + f64::from(cfg.min_margin_pct) / 100.0);
            assert!(l.expected_sell >= least - 1e-9, "case {case}: margin {l:?}");
            assert!(l.trend_pct > -15.0 && l.weekly >= f64::from(cfg.min_weekly_sales), "case {case}: {l:?}");
            assert!(!locked.contains(&l.slug) && held[&l.slug] < 2, "case {case}: {l:?}");
            assert!(cfg.targets.is_empty() || cfg.targets.contains(&l.slug), "case {case}: {l:?}");
            assert!(!unknown.contains(&l.key), "case {case}: {l:?}");
        }
    }
    assert!(lines > 1_000, "only {lines} lines");
}

// ── 3. Sale bookkeeping ──────────────────────────────────────────────────────

#[test]
fn a_sale_closes_no_more_than_is_listed_or_offered() {
    let mut closures = 0;
    for case in 0..10_000 {
        let r = &mut Rng::new(case);
        let part = |i: u64| format!("p{i}");
        // Recipes name each part once, as `prime_sets` guarantees.
        let sets: HashMap<String, Vec<(String, i64)>> = (0..r.below(4))
            .map(|s| {
                let parts = (0..6)
                    .filter_map(|i| if r.chance(40) { Some((part(i), r.range(1, 3))) } else { None })
                    .collect();
                (format!("set{s}"), parts)
            })
            .collect();
        let any_key = |r: &mut Rng| if r.chance(25) { format!("set{}", r.below(4)) } else { part(r.below(6)) };
        let orders: Vec<LiveOrder> = (0..r.below(8))
            .map(|i| LiveOrder {
                id: format!("o{i}"), key: any_key(r), name: String::new(), platinum: 1,
                quantity: r.below(5) as u32, visible: true, per_trade: 1,
            })
            .collect();
        let offered: Vec<(String, i64)> = (0..r.below(8)).map(|_| (any_key(r), r.range(1, 9))).collect();

        let closed = match_sale(&offered, &orders, &sets);

        // Replays the closures against what was offered: a closed set takes its
        // parts, unless the trade named the set itself.
        let mut left: HashMap<&str, i64> = HashMap::new();
        for (key, n) in &offered {
            *left.entry(key).or_default() += n;
        }
        let mut per_order: HashMap<&str, u32> = HashMap::new();
        for (id, n) in &closed {
            closures += 1;
            assert!(*n > 0, "case {case}");
            let order = orders.iter().find(|o| o.id == *id).unwrap();
            let total = per_order.entry(&order.id).or_default();
            *total += n;
            assert!(*total <= order.quantity, "case {case}: {id} closed beyond its quantity");
            for _ in 0..*n {
                if let Some(copies) = left.get_mut(order.key.as_str()).filter(|c| **c > 0) {
                    *copies -= 1;
                    continue;
                }
                let parts = sets.get(&order.key).filter(|p| !p.is_empty());
                for (p, need) in parts.unwrap_or_else(|| panic!("case {case}: {} was not offered", order.key)) {
                    let copies = left.get_mut(p.as_str()).unwrap_or_else(|| panic!("case {case}: {p} not offered"));
                    *copies -= need;
                    assert!(*copies >= 0, "case {case}: more {p} closed than offered");
                }
            }
        }
    }
    assert!(closures > 1_000, "only {closures} closures");
}

// ── 5. Request rate ──────────────────────────────────────────────────────────

#[test]
fn no_sliding_window_ever_holds_more_than_the_limit() {
    let start = Instant::now();
    for (limit, window) in [(3, Duration::from_secs(1)), (10, Duration::from_secs(60))] {
        for case in 0..500 {
            let r = &mut Rng::new(case);
            let mut limiter = RateLimiter::new(limit, window);
            let mut at = start;
            let mut admitted: Vec<Instant> = Vec::new();
            for _ in 0..200 {
                // Bursts, small steps and gaps around the window's edge.
                at += match r.below(4) {
                    0 => Duration::ZERO,
                    1 => Duration::from_millis(r.below(50)),
                    2 => window / limit as u32,
                    _ => window - Duration::from_millis(5) + Duration::from_millis(r.below(11)),
                };
                match limiter.try_acquire_at(at) {
                    None => admitted.push(at),
                    Some(wait) if r.chance(30) => {
                        // Waiting as told is always enough.
                        at += wait;
                        assert!(limiter.try_acquire_at(at).is_none(), "case {case}: refused after its wait");
                        admitted.push(at);
                    }
                    Some(_) => {}
                }
            }
            for w in admitted.windows(limit + 1) {
                assert!(w[limit] - w[0] >= window, "case {case}: {} requests within {window:?}", limit + 1);
            }
        }
    }
}

// ── 6. Settings ──────────────────────────────────────────────────────────────

#[test]
fn sanitizing_twice_changes_nothing_and_every_field_is_in_range() {
    const PIECES: [&str; 8] = ["a", " ", "\n", "\t", "\u{2028}", "\u{a0}", "ğ", "{player}"];
    for case in 0..5_000 {
        let r = &mut Rng::new(case);
        let number = |r: &mut Rng| match r.below(4) {
            0 => 0,
            1 => r.below(20),
            2 => r.below(20_000),
            _ => u64::from(u32::MAX),
        };
        let text = |r: &mut Rng, max: u64| -> String { (0..r.below(max)).map(|_| PIECES[r.below(8) as usize]).collect() };
        let config = Config {
            max_listings: number(r) as usize,
            min_price: number(r) as u32,
            min_weekly_sales: number(r) as u32,
            daily_trades: number(r) as u32,
            cycle_minutes: number(r),
            rising_margin_pct: number(r) as u32,
            thank_you_message: text(r, 400),
            locked: (0..r.below(6)).map(|_| text(r, 4)).collect(),
            ducat_thresholds: DucatThresholds { low: number(r) as u32, mid: number(r) as u32, high: number(r) as u32 },
            strategy: STRATEGIES[r.below(3) as usize],
            ..Config::default()
        };

        let once = config.sanitized();
        assert_eq!(once, once.clone().sanitized(), "case {case}");
        assert!((1..=100).contains(&once.max_listings), "case {case}");
        assert!((1..=1000).contains(&once.min_price), "case {case}");
        assert!(once.min_weekly_sales <= 10_000 && once.daily_trades <= 100, "case {case}");
        assert!((5..=240).contains(&once.cycle_minutes) && once.rising_margin_pct <= 50, "case {case}");
        let t = once.ducat_thresholds;
        assert!([t.low, t.mid, t.high].iter().all(|v| (1..=500).contains(v)), "case {case}");
        assert!(once.thank_you_message.chars().count() <= 200, "case {case}");
        assert!(!once.thank_you_message.chars().any(char::is_control), "case {case}");
        let distinct: HashSet<&String> = once.locked.iter().collect();
        assert!(distinct.len() == once.locked.len(), "case {case}");
        assert!(once.locked.iter().all(|s| !s.is_empty() && s == s.trim()), "case {case}");
    }
}
