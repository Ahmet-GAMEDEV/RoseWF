//! Compares the plan with the listings that exist and says what to change.
//!
//! The rule that matters most: only listings this app opened are ever touched.
//! A listing the user made, or edited by hand on the site, belongs to the user.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::buyer::BuyLine;
use super::catalog::Catalog;
use super::listing_key;
use super::planner::SellLine;

/// A listing that exists on warframe.market right now.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveOrder {
    pub id: String,
    pub key: String,
    pub name: String,
    pub platinum: u32,
    pub quantity: u32,
    pub visible: bool,
    /// Units per trade; `platinum` pays for all of them. This app only opens
    /// orders of one.
    pub per_trade: u32,
}

/// A listing this app opened, as it last left it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Managed {
    pub key: String,
    pub name: String,
    pub slug: String,
    pub price: u32,
    pub quantity: u32,
    pub visible: bool,
    pub listed_at: DateTime<Utc>,
    /// When this app last lowered the price. Missing in older state files.
    #[serde(default)]
    pub repriced_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Create { key: String },
    Update { order_id: String, key: String, price: u32, quantity: u32 },
    Delete { order_id: String, key: String },
}

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub actions: Vec<Action>,
    /// Ours, but gone from the site: sold out or deleted by the user.
    pub vanished: Vec<String>,
    /// Ours, but edited by hand since: the user's from now on.
    pub released: Vec<String>,
    /// Planned items the user already lists themselves.
    pub manual: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// New listings per cycle, so a bad plan cannot flood the site.
    pub max_creates: usize,
    /// False when the inventory is too old to trust: nothing new, nothing more.
    pub may_grow: bool,
}

/// Sell orders from `GET /v2/orders/my`, with keys that match the plan's.
pub fn parse_my_orders(raw: &serde_json::Value, catalog: &Catalog) -> Vec<LiveOrder> {
    parse_orders(raw, catalog, "sell")
}

/// Buy orders from the same answer: the user's own, which are only ever closed
/// by a purchase that fills them, and those the automatic buyer opened.
pub fn parse_my_buy_orders(raw: &serde_json::Value, catalog: &Catalog) -> Vec<LiveOrder> {
    parse_orders(raw, catalog, "buy")
}

fn parse_orders(raw: &serde_json::Value, catalog: &Catalog, side: &str) -> Vec<LiveOrder> {
    raw.as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["type"] == side)
        .filter_map(|o| {
            let item = catalog.by_id(o["itemId"].as_str().or_else(|| o["item"]["id"].as_str())?)?;
            let rank = o["rank"].as_u64().map(|r| r as u32);
            Some(LiveOrder {
                id: o["id"].as_str()?.to_string(),
                key: listing_key(&item.slug, rank, o["subtype"].as_str()),
                name: item.name.clone(),
                platinum: o["platinum"].as_u64()? as u32,
                quantity: o["quantity"].as_u64().unwrap_or(1) as u32,
                visible: o["visible"].as_bool().unwrap_or(true),
                per_trade: o["perTrade"].as_u64().map_or(1, |n| n.max(1) as u32),
            })
        })
        .collect()
}

pub fn reconcile(
    sell: &[SellLine],
    unknown: &HashSet<String>,
    orders: &[LiveOrder],
    managed: &HashMap<String, Managed>,
    cooldown: &HashMap<String, DateTime<Utc>>,
    now: DateTime<Utc>,
    limits: Limits,
) -> Outcome {
    let mut out = Outcome::default();
    let by_id: HashMap<&str, &LiveOrder> = orders.iter().map(|o| (o.id.as_str(), o)).collect();
    let planned: HashMap<&str, &SellLine> = sell.iter().map(|l| (l.key.as_str(), l)).collect();
    let mut occupied: HashSet<&str> = HashSet::new();

    let mut ours: Vec<(&String, &Managed)> = managed.iter().collect();
    ours.sort_by(|a, b| a.0.cmp(b.0));
    for (order_id, m) in ours {
        let Some(order) = by_id.get(order_id.as_str()) else {
            out.vanished.push(order_id.clone());
            // Its cooldown is only recorded from this outcome: keep this call
            // from opening the listing again.
            occupied.insert(&m.key);
            continue;
        };
        occupied.insert(&m.key);
        // Sales on the site lower the quantity; only the user raises it.
        if order.platinum != m.price || order.visible != m.visible || order.per_trade != 1 || order.quantity > m.quantity {
            out.released.push(order_id.clone());
            continue;
        }
        if unknown.contains(&m.key) {
            continue;
        }
        let Some(line) = planned.get(m.key.as_str()) else {
            out.actions.push(Action::Delete { order_id: order_id.clone(), key: m.key.clone() });
            continue;
        };
        let quantity = if limits.may_grow { line.quantity } else { line.quantity.min(order.quantity) };
        // Follow the market, but not every one-platinum twitch of an expensive item.
        let step = (f64::from(order.platinum) * 0.04).max(1.0);
        let price_moved = (f64::from(line.price) - f64::from(order.platinum)).abs() >= step;
        if price_moved || quantity != order.quantity {
            let price = if price_moved { line.price } else { order.platinum };
            out.actions.push(Action::Update { order_id: order_id.clone(), key: m.key.clone(), price, quantity });
        }
    }

    for order in orders.iter().filter(|o| !managed.contains_key(&o.id)) {
        if planned.contains_key(order.key.as_str()) {
            out.manual.push(order.key.clone());
        }
        occupied.insert(&order.key);
    }

    if limits.may_grow {
        let fresh = sell
            .iter()
            .filter(|l| l.quantity > 0 && !occupied.contains(l.key.as_str()))
            .filter(|l| cooldown.get(&l.key).is_none_or(|t| now - *t >= Duration::hours(24)))
            .take(limits.max_creates);
        out.actions.extend(fresh.map(|l| Action::Create { key: l.key.clone() }));
    }
    // ensures: only our own orders are changed, and growth stays within limits.
    debug_assert!(
        out.actions.iter().all(|a| match a {
            Action::Update { order_id, .. } | Action::Delete { order_id, .. } => managed.contains_key(order_id),
            Action::Create { .. } => true,
        }),
        "reconcile: touches a listing it did not open"
    );
    debug_assert!(
        out.actions.iter().filter(|a| matches!(a, Action::Create { .. })).count()
            <= if limits.may_grow { limits.max_creates } else { 0 },
        "reconcile: creates beyond the limits"
    );
    out
}

/// [`reconcile`] for buy orders, under the same rules: the user's own are never
/// touched, one of ours edited by hand becomes the user's, and one the user
/// deleted stays away for a day.
///
/// Two differences, because these spend platinum: a lowered quantity counts as
/// edited by hand too, and a bid above the line's `max_bid` always comes down,
/// however small the step.
pub fn reconcile_buys(
    buy: &[BuyLine],
    unknown: &HashSet<String>,
    buy_orders: &[LiveOrder],
    managed_buys: &HashMap<String, Managed>,
    buy_cooldown: &HashMap<String, DateTime<Utc>>,
    now: DateTime<Utc>,
    max_creates: usize,
) -> Outcome {
    let mut out = Outcome::default();
    let by_id: HashMap<&str, &LiveOrder> = buy_orders.iter().map(|o| (o.id.as_str(), o)).collect();
    let planned: HashMap<&str, &BuyLine> = buy.iter().map(|l| (l.key.as_str(), l)).collect();
    let mut occupied: HashSet<&str> = HashSet::new();

    let mut ours: Vec<(&String, &Managed)> = managed_buys.iter().collect();
    ours.sort_by(|a, b| a.0.cmp(b.0));
    for (order_id, m) in ours {
        occupied.insert(&m.key);
        let Some(order) = by_id.get(order_id.as_str()) else {
            out.vanished.push(order_id.clone());
            continue;
        };
        if (order.platinum, order.quantity, order.visible, order.per_trade) != (m.price, m.quantity, m.visible, 1) {
            out.released.push(order_id.clone());
            continue;
        }
        if unknown.contains(&m.key) {
            continue;
        }
        let Some(line) = planned.get(m.key.as_str()) else {
            out.actions.push(Action::Delete { order_id: order_id.clone(), key: m.key.clone() });
            continue;
        };
        let step = (f64::from(order.platinum) * 0.04).max(1.0);
        let price_moved =
            order.platinum > line.max_bid || (f64::from(line.bid) - f64::from(order.platinum)).abs() >= step;
        if price_moved || line.quantity != order.quantity {
            let price = if price_moved { line.bid } else { order.platinum };
            let quantity = line.quantity;
            out.actions.push(Action::Update { order_id: order_id.clone(), key: m.key.clone(), price, quantity });
        }
    }

    for order in buy_orders {
        if !managed_buys.contains_key(&order.id) && planned.contains_key(order.key.as_str()) {
            out.manual.push(order.key.clone());
        }
        occupied.insert(&order.key);
    }

    let fresh = buy
        .iter()
        .filter(|l| l.quantity > 0 && !occupied.contains(l.key.as_str()))
        .filter(|l| buy_cooldown.get(&l.key).is_none_or(|t| now - *t >= Duration::hours(24)))
        .take(max_creates);
    out.actions.extend(fresh.map(|l| Action::Create { key: l.key.clone() }));

    // ensures: only our own orders are changed, and growth stays within the cap.
    debug_assert!(
        out.actions.iter().all(|a| match a {
            Action::Update { order_id, .. } | Action::Delete { order_id, .. } =>
                managed_buys.contains_key(order_id) && !out.released.contains(order_id),
            Action::Create { key } => buy_orders.iter().all(|o| o.key != *key),
        }),
        "reconcile_buys: touches a buy order it did not open"
    );
    debug_assert!(
        out.actions.iter().filter(|a| matches!(a, Action::Create { .. })).count() <= max_creates,
        "reconcile_buys: creates beyond the cap"
    );
    out
}

/// Which listings a finished in-game trade completes. The game names a set by
/// its parts, so sets are matched first and use up their parts.
///
/// `sets` maps a set's listing key to the parts it consists of, each named once
/// with a count above 0, as `planner::prime_sets` builds them.
pub fn match_sale(
    offered: &[(String, i64)],
    orders: &[LiveOrder],
    sets: &HashMap<String, Vec<(String, i64)>>,
) -> Vec<(String, u32)> {
    let mut left: HashMap<&str, i64> = HashMap::new();
    for (key, n) in offered {
        *left.entry(key).or_insert(0) += n;
    }
    let mut closed = Vec::new();
    for order in orders {
        let Some(parts) = sets.get(&order.key).filter(|p| !p.is_empty()) else { continue };
        let whole = parts.iter().map(|(k, n)| left.get(k.as_str()).copied().unwrap_or(0) / n).min().unwrap_or(0);
        let sold = whole.min(i64::from(order.quantity));
        if sold > 0 {
            for (k, n) in parts {
                *left.entry(k).or_insert(0) -= n * sold;
            }
            closed.push((order.id.clone(), sold as u32));
        }
    }
    for order in orders {
        // A set may already be partly closed through its parts.
        let done: u32 = closed.iter().filter(|c| c.0 == order.id).map(|c| c.1).sum();
        let n = left.get(order.key.as_str()).copied().unwrap_or(0).min(i64::from(order.quantity - done));
        if n > 0 {
            *left.entry(&order.key).or_insert(0) -= n;
            closed.push((order.id.clone(), n as u32));
        }
    }
    // ensures: no order is closed beyond what it lists.
    debug_assert!(
        orders.iter().all(|o| closed.iter().filter(|c| c.0 == o.id).map(|c| c.1).sum::<u32>() <= o.quantity),
        "match_sale: closes more than is listed"
    );
    closed
}

/// Which buy orders a finished purchase fills. The rules are those of
/// [`match_sale`]: sets before their parts, never more than an order asks for.
pub fn match_purchase(
    received: &[(String, i64)],
    buy_orders: &[LiveOrder],
    sets: &HashMap<String, Vec<(String, i64)>>,
) -> Vec<(String, u32)> {
    match_sale(received, buy_orders, sets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seller::planner::Kind;

    const GROW: Limits = Limits { max_creates: 10, may_grow: true };

    fn now() -> DateTime<Utc> {
        "2026-12-25T12:00:00Z".parse().unwrap()
    }
    fn line(key: &str, price: u32, quantity: u32) -> SellLine {
        SellLine {
            key: key.into(), item_id: key.into(), slug: key.into(), name: key.into(), kind: Kind::Mod, rank: None,
            subtype: None, bulk: false, quantity, price, value: 0.0, weekly: 0.0, trend_pct: 0.0,
            trend: Default::default(), margin_note: None, reason: String::new(), buyer: None, score: 0.0,
        }
    }
    fn order(id: &str, key: &str, platinum: u32, quantity: u32) -> LiveOrder {
        LiveOrder { id: id.into(), key: key.into(), name: key.into(), platinum, quantity, visible: true, per_trade: 1 }
    }
    fn ours(id: &str, key: &str, price: u32, quantity: u32) -> (String, Managed) {
        let m = Managed { key: key.into(), name: key.into(), slug: key.into(), price, quantity, visible: true, listed_at: now(), repriced_at: None };
        (id.into(), m)
    }
    fn run(sell: &[SellLine], orders: &[LiveOrder], managed: Vec<(String, Managed)>, limits: Limits) -> Outcome {
        reconcile(sell, &HashSet::new(), orders, &managed.into_iter().collect(), &HashMap::new(), now(), limits)
    }

    #[test]
    fn creates_what_is_missing_up_to_the_cap() {
        let sell = [line("a", 10, 1), line("b", 9, 1), line("c", 8, 1)];
        let out = run(&sell, &[], vec![], Limits { max_creates: 2, may_grow: true });
        assert_eq!(out.actions, vec![Action::Create { key: "a".into() }, Action::Create { key: "b".into() }]);
    }

    #[test]
    fn never_touches_a_listing_the_user_made() {
        // Same item, wrong price, not in the plan: still not ours to change.
        let orders = [order("u1", "a", 99, 1), order("u2", "z", 1, 1)];
        let out = run(&[line("a", 10, 1)], &orders, vec![], GROW);
        assert_eq!(out.actions, vec![]);
        assert_eq!(out.manual, vec!["a".to_string()]);
    }

    #[test]
    fn a_listing_edited_by_hand_is_handed_over() {
        let out = run(&[line("a", 10, 1)], &[order("o1", "a", 25, 1)], vec![ours("o1", "a", 10, 1)], GROW);
        assert_eq!(out.released, vec!["o1".to_string()]);
        assert_eq!(out.actions, vec![]);
    }

    #[test]
    fn a_raised_quantity_or_a_bundle_is_an_edit_by_hand_and_a_lowered_quantity_a_sale() {
        let bundle = LiveOrder { per_trade: 6, ..order("o1", "a", 10, 3) };
        for edited in [order("o1", "a", 10, 5), bundle.clone()] {
            for sell in [vec![line("a", 20, 3)], vec![]] {
                let out = run(&sell, std::slice::from_ref(&edited), vec![ours("o1", "a", 10, 3)], GROW);
                assert_eq!((out.released, out.actions), (vec!["o1".to_string()], vec![]), "{edited:?}");
            }
        }
        let out = run(&[line("a", 10, 2)], &[order("o1", "a", 10, 2)], vec![ours("o1", "a", 10, 3)], GROW);
        assert_eq!(out, Outcome::default());
        let out = run_buys(&[bid("a", 10, 60)], &[LiveOrder { quantity: 1, ..bundle }], vec![ours("o1", "a", 10, 1)]);
        assert_eq!((out.released, out.actions), (vec!["o1".to_string()], vec![]));
    }

    #[test]
    fn removes_what_is_no_longer_planned_but_not_what_could_not_be_priced() {
        let orders = [order("o1", "gone", 10, 1), order("o2", "offline", 10, 1)];
        let managed: HashMap<_, _> = [ours("o1", "gone", 10, 1), ours("o2", "offline", 10, 1)].into();
        let unknown = HashSet::from(["offline".to_string()]);
        let out = reconcile(&[], &unknown, &orders, &managed, &HashMap::new(), now(), GROW);
        assert_eq!(out.actions, vec![Action::Delete { order_id: "o1".into(), key: "gone".into() }]);
    }

    #[test]
    fn small_price_moves_are_ignored_and_big_ones_followed() {
        let managed = || vec![ours("o1", "a", 100, 2)];
        assert_eq!(run(&[line("a", 98, 2)], &[order("o1", "a", 100, 2)], managed(), GROW).actions, vec![]);
        assert_eq!(
            run(&[line("a", 90, 2)], &[order("o1", "a", 100, 2)], managed(), GROW).actions,
            vec![Action::Update { order_id: "o1".into(), key: "a".into(), price: 90, quantity: 2 }]
        );
    }

    #[test]
    fn an_old_inventory_may_only_shrink_listings() {
        let limits = Limits { max_creates: 10, may_grow: false };
        let orders = [order("o1", "a", 10, 2), order("o2", "b", 10, 5)];
        let managed = vec![ours("o1", "a", 10, 2), ours("o2", "b", 10, 5)];
        let out = run(&[line("a", 10, 9), line("b", 10, 3), line("new", 10, 1)], &orders, managed, limits);
        assert_eq!(out.actions, vec![Action::Update { order_id: "o2".into(), key: "b".into(), price: 10, quantity: 3 }]);
    }

    #[test]
    fn a_listing_the_user_deleted_is_not_put_back_the_same_day() {
        let sell = [line("a", 10, 1)];
        let out = run(&sell, &[], vec![ours("o1", "a", 10, 1)], GROW);
        assert_eq!(out.vanished, vec!["o1".to_string()]);
        let recent = HashMap::from([("a".to_string(), now() - Duration::hours(2))]);
        let out = reconcile(&sell, &HashSet::new(), &[], &HashMap::new(), &recent, now(), GROW);
        assert_eq!(out.actions, vec![]);
        let old = HashMap::from([("a".to_string(), now() - Duration::hours(30))]);
        let out = reconcile(&sell, &HashSet::new(), &[], &HashMap::new(), &old, now(), GROW);
        assert_eq!(out.actions.len(), 1);
    }

    #[test]
    fn a_vanished_listing_is_not_reopened_by_the_pass_that_finds_it_gone() {
        let sell = [line("a", 10, 1), line("b", 9, 1)];
        // No cooldown yet: the caller only starts it from this outcome.
        let out = run(&sell, &[], vec![ours("o1", "a", 10, 1)], Limits { max_creates: 1, may_grow: true });
        assert_eq!(out.vanished, vec!["o1".to_string()]);
        assert_eq!(out.actions, vec![Action::Create { key: "b".into() }], "nor does it use up the cap");
    }

    fn bid(key: &str, bid: u32, max_bid: u32) -> BuyLine {
        BuyLine {
            key: key.into(), slug: key.into(), name: key.into(), item_id: key.into(), rank: None, subtype: None, bulk: false,
            bid, max_bid, quantity: 1, top_competitor_bid: None, lowest_ask: 500, expected_sell: 500.0,
            expected_profit: 20, margin_pct: 25.0, weekly: 100.0, trend_pct: 0.0, reason: String::new(),
        }
    }
    fn run_buys(buy: &[BuyLine], orders: &[LiveOrder], managed: Vec<(String, Managed)>) -> Outcome {
        reconcile_buys(buy, &HashSet::new(), orders, &managed.into_iter().collect(), &HashMap::new(), now(), 5)
    }

    #[test]
    fn a_buy_order_the_user_made_is_never_touched_or_doubled() {
        let orders = [order("u1", "a", 3, 7), order("u2", "z", 1, 1)];
        let out = run_buys(&[bid("a", 50, 60)], &orders, vec![]);
        assert_eq!(out, Outcome { manual: vec!["a".into()], ..Default::default() });
        // Nor when the automatic buyer has nothing planned.
        assert_eq!(run_buys(&[], &orders, vec![]), Outcome::default());
    }

    #[test]
    fn a_buy_order_edited_by_hand_is_handed_over() {
        let hidden = LiveOrder { visible: false, ..order("o1", "a", 50, 1) };
        for edited in [order("o1", "a", 55, 1), order("o1", "a", 50, 4), hidden] {
            for buy in [vec![bid("a", 50, 60)], vec![]] {
                let out = run_buys(&buy, std::slice::from_ref(&edited), vec![ours("o1", "a", 50, 1)]);
                assert_eq!((out.released, out.actions), (vec!["o1".to_string()], vec![]), "{edited:?}");
            }
        }
    }

    #[test]
    fn a_deleted_buy_order_stays_away_for_a_day() {
        let buy = [bid("a", 50, 60)];
        let out = run_buys(&buy, &[], vec![ours("o1", "a", 50, 1)]);
        assert_eq!((out.vanished, out.actions), (vec!["o1".to_string()], vec![]));
        for (hours, creates) in [(23, 0), (24, 1)] {
            let cooldown = HashMap::from([("a".to_string(), now() - Duration::hours(hours))]);
            let out = reconcile_buys(&buy, &HashSet::new(), &[], &HashMap::new(), &cooldown, now(), 5);
            assert_eq!(out.actions.len(), creates, "{hours} hours");
        }
    }

    #[test]
    fn our_buy_orders_follow_the_plan() {
        let act = |buy: &[BuyLine]| run_buys(buy, &[order("o1", "a", 100, 1)], vec![ours("o1", "a", 100, 1)]).actions;
        let update = |price| vec![Action::Update { order_id: "o1".into(), key: "a".into(), price, quantity: 1 }];
        assert_eq!(act(&[bid("a", 102, 120)]), vec![], "a small step is ignored");
        assert_eq!(act(&[bid("a", 110, 120)]), update(110));
        assert_eq!(act(&[bid("a", 98, 120)]), vec![]);
        assert_eq!(act(&[bid("a", 98, 98)]), update(98), "above the limit it always comes down");
        assert_eq!(act(&[]), vec![Action::Delete { order_id: "o1".into(), key: "a".into() }]);

        let managed = [ours("o1", "a", 100, 1)].into();
        let unknown = HashSet::from(["a".to_string()]);
        let out = reconcile_buys(&[], &unknown, &[order("o1", "a", 100, 1)], &managed, &HashMap::new(), now(), 5);
        assert_eq!(out, Outcome::default(), "could not be priced: left alone");
    }

    #[test]
    fn new_buy_orders_stop_at_the_cap() {
        let buy: Vec<BuyLine> = ["a", "b", "c"].map(|k| bid(k, 50, 60)).into();
        for cap in 0..4 {
            let out = reconcile_buys(&buy, &HashSet::new(), &[], &HashMap::new(), &HashMap::new(), now(), cap);
            assert_eq!(out.actions.len(), cap);
        }
    }

    #[test]
    fn a_sold_set_closes_the_set_listing_not_its_parts() {
        let sets = HashMap::from([("set".to_string(), vec![("a".to_string(), 1), ("b".to_string(), 2)])]);
        let orders = [order("o-a", "a", 5, 3), order("o-set", "set", 40, 1)];
        let offered = [("a".to_string(), 2), ("b".to_string(), 2)];
        // One whole set plus one extra "a".
        assert_eq!(match_sale(&offered, &orders, &sets), vec![("o-set".to_string(), 1), ("o-a".to_string(), 1)]);
        // Without all the parts it is an ordinary part sale.
        assert_eq!(match_sale(&offered[..1], &orders, &sets), vec![("o-a".to_string(), 2)]);
    }

    #[test]
    fn buy_and_sell_orders_are_read_apart() {
        use crate::seller::catalog::MarketItem;
        let item = MarketItem { id: "id-a".into(), slug: "a".into(), name: "A".into(), ..Default::default() };
        let catalog = Catalog::from_items(vec![item]);
        let raw = serde_json::json!([
            { "id": "b1", "type": "buy", "itemId": "id-a", "platinum": 7, "quantity": 3 },
            { "id": "s1", "type": "sell", "itemId": "id-a", "platinum": 9, "quantity": 1 },
            { "id": "b2", "type": "buy", "itemId": "unknown", "platinum": 1, "quantity": 1 },
        ]);
        let ids = |orders: Vec<LiveOrder>| orders.into_iter().map(|o| o.id).collect::<Vec<_>>();
        assert_eq!(ids(parse_my_buy_orders(&raw, &catalog)), ["b1"]);
        assert_eq!(ids(parse_my_orders(&raw, &catalog)), ["s1"]);

        let raw = serde_json::json!([
            { "id": "s2", "type": "sell", "itemId": "id-a", "platinum": 9, "quantity": 6, "perTrade": 6 },
            { "id": "s3", "type": "sell", "itemId": "id-a", "platinum": 9, "quantity": 6, "perTrade": null },
        ]);
        assert_eq!(parse_my_orders(&raw, &catalog).iter().map(|o| o.per_trade).collect::<Vec<_>>(), [6, 1]);
    }

    #[test]
    fn a_purchase_fills_buy_orders_fully_partly_and_never_beyond() {
        let orders = [order("b1", "a", 7, 3)];
        let got = |n| match_purchase(&[("a".to_string(), n)], &orders, &HashMap::new());
        assert_eq!(got(3), vec![("b1".to_string(), 3)]);
        assert_eq!(got(1), vec![("b1".to_string(), 1)]);
        assert_eq!(got(9), vec![("b1".to_string(), 3)]);
        assert_eq!(match_purchase(&[("z".to_string(), 1)], &orders, &HashMap::new()), vec![]);
    }

    #[test]
    fn a_bought_set_fills_the_set_order_before_the_part_orders() {
        let sets = HashMap::from([("set".to_string(), vec![("a".to_string(), 1), ("b".to_string(), 1)])]);
        let orders = [order("b-a", "a", 5, 1), order("b-set", "set", 40, 1)];
        let received = [("a".to_string(), 1), ("b".to_string(), 1)];
        assert_eq!(match_purchase(&received, &orders, &sets), vec![("b-set".to_string(), 1)]);
    }

    #[test]
    fn a_sale_never_closes_more_than_is_listed() {
        let orders = [order("o1", "x", 5, 2)];
        assert_eq!(match_sale(&[("x".to_string(), 6)], &orders, &HashMap::new()), vec![("o1".to_string(), 2)]);
        assert_eq!(match_sale(&[("y".to_string(), 1)], &orders, &HashMap::new()), vec![]);
    }
}
