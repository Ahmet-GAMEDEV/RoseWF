use super::*;
use crate::seller::source::{GameItem, OwnedItem};

fn now() -> DateTime<Utc> {
    "2026-12-25T12:00:00Z".parse().unwrap()
}

/// A market where every item has a fixed price and volume.
#[derive(Default)]
struct Fake {
    prices: HashMap<String, (f64, f64)>,
    offline: HashSet<String>,
}
impl MarketData for Fake {
    fn quick(&self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Option<super::super::market::Quick> {
        self.prices.get(&item.slug).map(|p| super::super::market::Quick { median: p.0, volume: p.1 / 7.0 })
    }
    fn sales(&mut self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Result<Option<Sales>, String> {
        if self.offline.contains(&item.slug) {
            return Err("HTTP 503".into());
        }
        Ok(self.prices.get(&item.slug).map(|p| Sales { value: p.0, weekly: p.1 }))
    }
    fn book(&mut self, item: &MarketItem, _: Option<u32>, _: Option<&str>) -> Result<Book, String> {
        let p = self.prices.get(&item.slug).map_or(0.0, |p| p.0);
        Ok(Book { asks: vec![p, p, p], bids: vec![] })
    }
}

struct World {
    inv: Inventory,
    game: GameData,
    items: Vec<MarketItem>,
    market: Fake,
    cfg: Config,
    listed: HashMap<String, Listed>,
    sold: HashMap<String, i64>,
}

impl World {
    fn new() -> Self {
        World {
            inv: Inventory { items: HashMap::new(), saved_at: now() },
            game: GameData::default(),
            items: Vec::new(),
            market: Fake::default(),
            cfg: Config::default(),
            listed: HashMap::new(),
            sold: HashMap::new(),
        }
    }
    fn add(&mut self, slug: &str, tags: &[&str], price: f64, weekly: f64) -> &mut MarketItem {
        self.items.push(MarketItem {
            id: slug.into(), slug: slug.into(), game_ref: format!("/L/{slug}"), name: slug.replace('_', " "),
            tags: tags.iter().map(|t| t.to_string()).collect(), ..Default::default()
        });
        self.market.prices.insert(slug.into(), (price, weekly));
        self.items.last_mut().unwrap()
    }
    fn own(&mut self, slug: &str, amount: i64, ranks: Option<&[(&str, i64)]>) {
        self.inv.items.insert(format!("/L/{slug}"), OwnedItem {
            name: slug.replace('_', " "),
            amount,
            mod_ranks: ranks.map(|r| r.iter().map(|(k, v)| (k.to_string(), *v)).collect()),
            mastery_rank: None,
        });
    }
    /// A prime weapon made of `a` and `b`, sold for the given set price.
    fn prime(&mut self, set_price: f64, part_prices: (f64, f64), ducats: u32) {
        self.add("Foo_Prime_Set", &["set", "prime"], set_price, 100.0).game_ref = "/L/foo".into();
        self.add("Foo_Prime_A", &["prime"], part_prices.0, 100.0).ducats = Some(ducats);
        self.add("Foo_Prime_B", &["prime"], part_prices.1, 100.0).ducats = Some(ducats);
        self.game.items.insert("/L/foo".into(), GameItem {
            unique_name: "/L/foo".into(), name: "Foo Prime".into(), category: "Primary".into(), ..Default::default()
        });
        let part = |slug: &str| Component { unique_name: format!("/L/{slug}"), name: slug.replace('_', " "), count: 1, components: vec![] };
        self.game.recipes.insert("/L/foo".into(), vec![part("Foo_Prime_A"), part("Foo_Prime_B")]);
    }
    fn plan(&mut self) -> Plan {
        let catalog = Catalog::from_items(self.items.clone());
        let inputs = Inputs {
            inventory: &self.inv, game: &self.game, catalog: &catalog, config: &self.cfg, listed: &self.listed, sold: &self.sold,
        };
        plan(&inputs, &mut self.market, now())
    }
}

fn sold(plan: &Plan) -> Vec<(&str, u32)> {
    plan.sell.iter().map(|l| (l.slug.as_str(), l.quantity)).collect()
}

#[test]
fn keeps_one_copy_of_a_mod_unless_a_ranked_one_exists() {
    let mut w = World::new();
    w.add("plain", &["mod"], 10.0, 100.0).max_rank = Some(5);
    w.add("maxed", &["mod"], 9.0, 100.0).max_rank = Some(5);
    w.own("plain", 3, Some(&[("0", 3)]));
    w.own("maxed", 3, Some(&[("0", 2)]));
    let p = w.plan();
    assert_eq!(sold(&p), vec![("plain", 2), ("maxed", 2)]);
    assert_eq!(p.sell[0].rank, Some(0));
}

#[test]
fn the_last_copy_is_only_sold_when_the_user_allows_it() {
    let mut w = World::new();
    w.add("single", &["mod"], 100.0, 100.0).max_rank = Some(5);
    w.own("single", 1, Some(&[("0", 1)]));
    assert!(w.plan().sell.is_empty());
    w.cfg.sell_singles = true;
    assert_eq!(sold(&w.plan()), vec![("single", 1)]);
}

#[test]
fn unpopular_or_cheap_items_are_left_out() {
    let mut w = World::new();
    w.add("rare_fake_price", &["mod"], 248.0, 4.0).max_rank = Some(5);
    w.add("cheap", &["mod"], 2.0, 900.0).max_rank = Some(5);
    w.own("rare_fake_price", 5, Some(&[("0", 5)]));
    w.own("cheap", 50, Some(&[("0", 50)]));
    assert!(w.plan().sell.is_empty());
}

#[test]
fn parts_of_a_half_collected_prime_are_kept() {
    let mut w = World::new();
    w.prime(50.0, (30.0, 30.0), 45);
    w.own("Foo_Prime_A", 1, None);
    let p = w.plan();
    assert!(p.sell.is_empty() && p.ducats.is_empty());
    assert_eq!(p.kept.len(), 1);
    // Once the weapon is built, the same part is spare.
    w.game.mastered.insert("/L/foo".into());
    assert_eq!(sold(&w.plan()), vec![("Foo_Prime_A", 1)]);
}

#[test]
fn a_full_spare_set_is_sold_whole_when_that_pays_more() {
    let mut w = World::new();
    w.prime(50.0, (20.0, 20.0), 45);
    w.game.mastered.insert("/L/foo".into());
    w.own("Foo_Prime_A", 2, None);
    w.own("Foo_Prime_B", 1, None);
    let p = w.plan();
    // One set, and the extra A on its own; no part is promised twice.
    assert_eq!(sold(&p), vec![("Foo_Prime_Set", 1), ("Foo_Prime_A", 1)]);
    w.market.prices.insert("Foo_Prime_Set".into(), (25.0, 100.0));
    assert_eq!(sold(&w.plan()), vec![("Foo_Prime_A", 2), ("Foo_Prime_B", 1)]);
}

#[test]
fn cheap_prime_parts_become_ducats() {
    let mut w = World::new();
    w.prime(12.0, (2.0, 5.0), 100);
    w.game.mastered.insert("/L/foo".into());
    w.own("Foo_Prime_A", 3, None);
    w.own("Foo_Prime_B", 1, None);
    w.market.prices.insert("Foo_Prime_Set".into(), (5.0, 100.0));
    let p = w.plan();
    assert!(p.sell.is_empty());
    let d: Vec<_> = p.ducats.iter().map(|d| (d.slug.as_str(), d.quantity, d.ducats)).collect();
    assert_eq!(d, vec![("Foo_Prime_A", 3, 100), ("Foo_Prime_B", 1, 100)]);
}

#[test]
fn a_failed_price_lookup_neither_sells_nor_burns_the_item() {
    let mut w = World::new();
    w.prime(50.0, (30.0, 30.0), 45);
    w.game.mastered.insert("/L/foo".into());
    w.own("Foo_Prime_A", 1, None);
    w.market.offline.insert("Foo_Prime_A".into());
    let p = w.plan();
    assert!(p.sell.is_empty() && p.ducats.is_empty());
    assert!(p.unknown.contains("Foo_Prime_A||"));
    assert_eq!(p.notes.len(), 1);
}

#[test]
fn copies_sold_since_the_last_scan_are_not_offered_again() {
    let mut w = World::new();
    w.add("plain", &["mod"], 10.0, 100.0).max_rank = Some(5);
    w.own("plain", 4, Some(&[("0", 4)]));
    w.sold.insert("plain|0|".into(), 2);
    assert_eq!(sold(&w.plan()), vec![("plain", 1)]);
}

#[test]
fn locked_items_are_untouchable() {
    let mut w = World::new();
    w.prime(50.0, (2.0, 30.0), 100);
    w.game.mastered.insert("/L/foo".into());
    w.own("Foo_Prime_A", 1, None);
    w.own("Foo_Prime_B", 1, None);
    w.cfg.locked = vec!["Foo_Prime_A".into(), "Foo_Prime_B".into()];
    let p = w.plan();
    assert!(p.sell.is_empty() && p.ducats.is_empty());
    assert_eq!(p.kept.len(), 2);
}

#[test]
fn leveled_gear_and_items_needing_unknown_details_are_skipped() {
    let mut w = World::new();
    w.add("prisma_gun", &["weapon"], 60.0, 100.0);
    w.add("sculpture", &[], 60.0, 100.0).has_stars = true;
    w.add("scene", &[], 60.0, 100.0).subtypes = vec!["regular".into(), "atragraph".into()];
    for slug in ["prisma_gun", "sculpture", "scene"] {
        w.own(slug, 2, None);
    }
    w.inv.items.get_mut("/L/prisma_gun").unwrap().mastery_rank = Some(30);
    assert!(w.plan().sell.is_empty());
}

#[test]
fn only_so_many_listings_are_open_at_once() {
    let mut w = World::new();
    for (i, slug) in ["a", "b", "c"].iter().enumerate() {
        w.add(slug, &["mod"], 30.0 - i as f64, 100.0).max_rank = Some(5);
        w.own(slug, 2, Some(&[("0", 2)]));
    }
    w.cfg.max_listings = 2;
    let p = w.plan();
    assert_eq!(sold(&p), vec![("a", 1), ("b", 1)]);
    assert_eq!(p.waiting.len(), 1);
    // An open listing is not swapped out for a marginally better one.
    w.listed.insert("c|0|".into(), Listed { hours: 1.0, ..Default::default() });
    assert!(w.plan().sell.iter().any(|l| l.slug == "c"));
}

fn sales(value: f64, weekly: f64) -> Sales {
    Sales { value, weekly }
}
fn book(asks: &[f64], bid: Option<f64>) -> Book {
    use super::super::market::Bid;
    Book { asks: asks.to_vec(), bids: bid.map(|price| Bid { price, user: "x".into(), in_game: true }).into_iter().collect() }
}

#[test]
fn list_price_follows_real_sales_not_wishful_asks() {
    assert_eq!(list_price(sales(10.0, 100.0), &book(&[30.0, 30.0, 30.0], None), None), 12);
    assert_eq!(list_price(sales(10.0, 100.0), &book(&[9.0, 9.0, 10.0], None), None), 9);
    // One troll listing at 1p does not drag the price down with it.
    assert_eq!(list_price(sales(10.0, 100.0), &book(&[1.0, 9.0, 10.0], None), None), 9);
    assert_eq!(list_price(sales(10.0, 100.0), &book(&[1.0, 1.0, 1.0], None), None), 6);
    // A buyer who already offers more gets the item at that price.
    assert_eq!(list_price(sales(10.0, 100.0), &book(&[9.0], Some(11.0)), None), 11);
    // Nobody sells it: price by sales if it moves, otherwise do not list.
    assert_eq!(list_price(sales(10.0, 100.0), &book(&[], None), None), 10);
    assert_eq!(list_price(sales(10.0, 2.0), &book(&[], None), None), 0);
}

#[test]
fn an_unsold_listing_gets_cheaper_but_not_below_the_floor() {
    let b = book(&[8.0, 11.0, 12.0], None);
    let aged = |hours| list_price(sales(10.0, 100.0), &b, Some(Listed { hours, ..Default::default() }));
    assert_eq!((aged(1.0), aged(50.0), aged(100.0)), (11, 8, 7));
    let crashed = book(&[2.0, 11.0, 12.0], None);
    assert_eq!(list_price(sales(10.0, 100.0), &crashed, Some(Listed { hours: 500.0, ..Default::default() })), 6);
}

#[test]
fn an_old_listing_undercuts_at_most_once_a_day() {
    let priced = |asks: &[f64], hours, since| {
        let listed = Listed { hours, hours_since_reprice: since, current_price: None };
        list_price(sales(10.0, 100.0), &book(asks, None), Some(listed))
    };
    let asks = [8.0, 11.0, 12.0];
    assert_eq!(priced(&asks, 96.0, None), 7, "first cut");
    // Lowered recently: match the cheapest seller, do not go below.
    assert_eq!(priced(&asks, 96.0, Some(0.0)), 8);
    assert_eq!(priced(&asks, 100.0, Some(2.0)), 8);
    assert_eq!(priced(&asks, 100.0, Some(23.9)), 8);
    // A rival who answers our 7 with 7 is matched, not undercut again.
    assert_eq!(priced(&[7.0, 11.0, 12.0], 100.0, Some(2.0)), 7);
    // A day later one more platinum may go.
    assert_eq!(priced(&[7.0, 11.0, 12.0], 120.0, Some(24.0)), 6);
    assert_eq!(priced(&[7.0, 11.0, 12.0], 121.0, Some(25.0)), 6);
    // Never below 60 % of the sale value, recent cut or not.
    for since in [None, Some(2.0), Some(25.0)] {
        assert_eq!(priced(&[6.0, 11.0, 12.0], 500.0, since), 6);
        assert_eq!(priced(&[2.0, 11.0, 12.0], 500.0, since), 6);
    }
    // Younger listings are not affected by an earlier cut.
    assert_eq!(priced(&asks, 50.0, Some(2.0)), 8);
    assert_eq!(priced(&asks, 1.0, Some(2.0)), 11);
}

#[test]
fn a_recent_cut_is_held_instead_of_bouncing_back_to_the_rival() {
    // Sale value 8 puts the floor at 4.8, low enough to see every step.
    let priced = |value, rival: f64, bid, hours, since, current| {
        let listed = Listed { hours, hours_since_reprice: since, current_price: Some(current) };
        list_price(sales(value, 100.0), &book(&[rival, 11.0, 12.0], bid), Some(listed))
    };
    // Rival at 8: the old listing goes to 7.
    assert_eq!(priced(8.0, 8.0, None, 96.0, None, 9), 7);
    // Two hours later the rival has not moved: stay at 7, do not jump back to 8.
    assert_eq!(priced(8.0, 8.0, None, 98.0, Some(2.0), 7), 7);
    // The rival drops to 6: match, do not cut to 5.
    assert_eq!(priced(8.0, 6.0, None, 98.0, Some(2.0), 7), 6);
    // A day after the cut one more platinum may go.
    assert_eq!(priced(8.0, 6.0, None, 121.0, Some(24.0), 6), 5);
    assert_eq!(priced(8.0, 8.0, None, 121.0, Some(25.0), 7), 7);
    // The floor and a higher bid still beat the held price.
    assert_eq!(priced(20.0, 13.0, None, 98.0, Some(2.0), 7), 12);
    assert_eq!(priced(8.0, 8.0, Some(10.0), 98.0, Some(2.0), 7), 10);
}

#[test]
fn ducat_thresholds_match_what_a_part_is_worth_to_baro() {
    assert!(beats_ducats(6, Some(15)) && !beats_ducats(5, Some(25)));
    assert!(beats_ducats(8, Some(65)) && !beats_ducats(7, Some(45)));
    assert!(beats_ducats(10, Some(100)) && !beats_ducats(9, Some(100)));
}

#[test]
fn settings_are_brought_back_into_range() {
    let clean = |max_listings, min_price, min_weekly_sales, daily_trades, cycle_minutes| {
        let c = Config { max_listings, min_price, min_weekly_sales, daily_trades, cycle_minutes, ..Config::default() }.sanitized();
        (c.max_listings, c.min_price, c.min_weekly_sales, c.daily_trades, c.cycle_minutes)
    };
    // Below the range. 0 daily trades means no limit and stays.
    assert_eq!(clean(0, 0, 0, 0, 0), (1, 1, 0, 0, 5));
    // The edges are allowed.
    assert_eq!(clean(1, 1, 0, 1, 5), (1, 1, 0, 1, 5));
    assert_eq!(clean(100, 1000, 10_000, 100, 240), (100, 1000, 10_000, 100, 240));
    // Above the range.
    assert_eq!(clean(101, 1001, 10_001, 101, 241), (100, 1000, 10_000, 100, 240));
    assert_eq!(clean(usize::MAX, u32::MAX, u32::MAX, u32::MAX, u64::MAX), (100, 1000, 10_000, 100, 240));
    assert_eq!(Config::default().sanitized(), Config::default());
}
