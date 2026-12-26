//! The automatic seller: decides what to sell, for how much, and keeps the
//! warframe.market listings in line with those decisions.
//!
//! * `source`    reads the inventory FrameForge already captured (read-only)
//! * `catalog`   maps game items to warframe.market items
//! * `market`    prices: bulk mirror, sale statistics, live order book
//! * `planner`   pure decision rules, no network or disk
//! * `buyer`     pure decision rules for buy orders, off by default
//! * `reconcile` pure diff between the plan and the listings that exist
//! * `engine`    the loop that ties them together and is the only writer
//! * `intel`     market research, farm guide and riven prices (read-only)
//! * `syndicate_data` what syndicates sell for standing, a fixed table
//! * `endo_vosfor_data` Endo and Vosfor costs, Loid's arcane collections

pub mod buyer;
pub mod catalog;
#[cfg(test)]
mod contracts_tests;
mod endo_vosfor_data;
pub mod engine;
pub mod intel;
pub mod market;
pub mod planner;
pub mod reconcile;
pub mod source;
mod syndicate_data;

/// Identity of one listing: the same item at another rank or refinement is a
/// different product with a different price.
pub fn listing_key(slug: &str, rank: Option<u32>, subtype: Option<&str>) -> String {
    format!("{}|{}|{}", slug, rank.map(|r| r.to_string()).unwrap_or_default(), subtype.unwrap_or(""))
}
