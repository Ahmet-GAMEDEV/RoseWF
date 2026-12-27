//! What ranking up a mod costs, what mods and arcanes dissolve into, and what
//! Loid's arcane collections hold.
//!
//! The collections were written from memory: neither their contents nor
//! [`TIER_WEIGHTS`] have been checked against the game. Where FrameForge's item
//! list knows an arcane's rarity, that replaces the one given here. To compare the
//! slugs with warframe.market (needs the network):
//! `cargo test pack_arcanes_are_on_the_market -- --ignored --nocapture`

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Legendary,
}

use Rarity::{Common, Legendary, Rare, Uncommon};

impl Rarity {
    pub fn parse(text: &str) -> Option<Self> {
        [Common, Uncommon, Rare, Legendary].into_iter().find(|r| r.name().eq_ignore_ascii_case(text.trim()))
    }

    pub fn name(self) -> &'static str {
        match self {
            Common => "Common",
            Uncommon => "Uncommon",
            Rare => "Rare",
            Legendary => "Legendary",
        }
    }

    /// The rarity of a mod no list knows. Rare unless the name says more: a cost
    /// taken too high never makes a mod look better than it is.
    pub fn of_unknown_mod(slug: &str) -> Self {
        let legendary = ["primed_", "archon_", "umbral_", "sacrificial_"].iter().any(|p| slug.starts_with(p));
        if legendary { Legendary } else { Rare }
    }

    /// Endo for the first rank; each further rank costs twice the one before.
    fn base_endo(self) -> u32 {
        match self {
            Common => 10,
            Uncommon => 20,
            Rare => 30,
            Legendary => 40,
        }
    }
}

// ─── Endo ─────────────────────────────────────────────────────────────────────

const TOP_MOD_RANK: u32 = 10;

/// Endo to take a mod from rank 0 to `max_rank`.
pub fn endo_cost(rarity: Rarity, max_rank: u32) -> u32 {
    rarity.base_endo() * ((1 << max_rank.min(TOP_MOD_RANK)) - 1)
}

/// Credits that go with that much Endo: 48.3 each.
pub fn credit_cost(endo: u32) -> u64 {
    u64::from(endo) * 483 / 10
}

/// Endo from dissolving a mod of `max_rank`: what an unranked copy gives and
/// three quarters of what was put into it.
pub fn dissolve_endo(rarity: Rarity, max_rank: u32) -> f64 {
    f64::from(rarity.base_endo()) / 2.0 + f64::from(endo_cost(rarity, max_rank)) * 0.75
}

// ─── Vosfor ───────────────────────────────────────────────────────────────────

pub const PACK_VOSFOR: f64 = 200.0;
const PACK_DRAWS: f64 = 3.0;
/// Keeps the endless series of recycled packs finite.
const MAX_RECYCLE: f64 = 0.9;

/// Vosfor from dissolving one unranked arcane.
pub fn vosfor_value(rarity: Rarity) -> u32 {
    match rarity {
        Common => 18,
        Uncommon => 22,
        Rare => 24,
        Legendary => 84,
    }
}

/// Unranked copies that make one arcane of `max_rank`.
pub fn copies_needed(max_rank: u32) -> u32 {
    (max_rank + 1) * (max_rank + 2) / 2
}

/// How likely a draw is to be of each tier, before tiers a collection lacks are
/// left out. An assumption, see the top of the file.
const TIER_WEIGHTS: [(Rarity, f64); 4] = [(Common, 0.50), (Uncommon, 0.30), (Rare, 0.15), (Legendary, 0.05)];

/// The chance of each arcane of a collection, given all their rarities. Arcanes
/// of a tier are equally likely. The sum is 1.
pub fn drop_chances(rarities: &[Rarity]) -> Vec<f64> {
    let count = |rarity| rarities.iter().filter(|r| **r == rarity).count() as f64;
    let total: f64 = TIER_WEIGHTS.iter().filter(|(r, _)| count(*r) > 0.0).map(|(_, w)| w).sum();
    let chance = |rarity: Rarity| {
        let weight = TIER_WEIGHTS.iter().find(|(r, _)| *r == rarity).map_or(0.0, |(_, w)| *w);
        weight / total / count(rarity)
    };
    rarities.iter().map(|r| chance(*r)).collect()
}

/// One arcane of a pack, for [`calc_pack_ev`].
#[derive(Clone, Copy, Debug)]
pub struct Drop {
    /// 0 to 1, for each draw.
    pub chance: f64,
    /// 0 when it never sold.
    pub price: f64,
    pub daily_volume: f64,
    pub vosfor: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PackEv {
    /// Platinum from the arcanes of one pack that are sold.
    pub direct_ev: f64,
    /// Share of the next pack that dissolving the others pays for.
    pub recycle_fraction: f64,
    pub total_ev: f64,
    pub plat_per_1k_vosfor: f64,
}

/// What one pack brings in when arcanes below `min_price` or `min_daily`, and
/// those that never sold, are dissolved. They buy a fraction f of another pack, that one f of a third, and
/// so on: E·(1 + f + f² + …) = E / (1 − f). The same sum as `calcPackEv` in
/// src/intel/helpers.ts.
pub fn calc_pack_ev(drops: &[Drop], min_price: f64, min_daily: f64) -> PackEv {
    let (mut direct_ev, mut recycled) = (0.0, 0.0);
    for d in drops {
        let expected = PACK_DRAWS * d.chance;
        if d.price > 0.0 && d.price >= min_price && d.daily_volume >= min_daily {
            direct_ev += expected * d.price;
        } else {
            recycled += expected * d.vosfor;
        }
    }
    let recycle_fraction = f64::min(recycled / PACK_VOSFOR, MAX_RECYCLE);
    let total_ev = direct_ev / (1.0 - recycle_fraction);
    PackEv { direct_ev, recycle_fraction, total_ev, plat_per_1k_vosfor: total_ev * (1000.0 / PACK_VOSFOR) }
}

// ─── Collections ──────────────────────────────────────────────────────────────

pub struct ArcanePack {
    pub key: &'static str,
    pub name: &'static str,
    pub arcanes: &'static [(&'static str, Rarity)],
}

/// `"key" "Name" { Rarity: slugs; … }`
macro_rules! packs {
    ($($key:literal $name:literal { $($rarity:ident: $($slug:literal)+;)+ })+) => {
        &[$(ArcanePack { key: $key, name: $name, arcanes: &[$($(($slug, $rarity),)+)+] },)+]
    };
}

pub static PACKS: &[ArcanePack] = packs! {
    "eidolon" "Eidolon" {
        Common: "arcane_consequence" "arcane_deflection" "arcane_ice" "arcane_nullifier" "arcane_resistance" "arcane_warmth";
        Uncommon: "arcane_acceleration" "arcane_agility" "arcane_awakening" "arcane_eruption" "arcane_guardian"
            "arcane_healing" "arcane_momentum" "arcane_phantasm" "arcane_strike" "arcane_tempo" "arcane_trickery"
            "arcane_velocity" "arcane_victory";
        Rare: "arcane_aegis" "arcane_arachne" "arcane_avenger" "arcane_fury" "arcane_precision" "arcane_pulse"
            "arcane_rage" "arcane_ultimatum";
        Legendary: "arcane_barrier" "arcane_energize" "arcane_grace";
    }
    "ostron" "Ostron" {
        Common: "magus_husk" "magus_vigor" "virtuos_null" "virtuos_tempo";
        Uncommon: "exodia_brave" "exodia_force" "exodia_hunt" "exodia_might" "exodia_triumph" "exodia_valor"
            "magus_cadence" "magus_cloud" "virtuos_fury" "virtuos_strike";
        Rare: "exodia_contagion" "exodia_epidemic" "magus_elevate" "magus_nourish" "magus_replenish"
            "virtuos_ghost" "virtuos_shadow" "virtuos_trojan";
    }
    "solaris" "Solaris" {
        Common: "magus_drive" "magus_firewall" "magus_overload" "virtuos_spike";
        Uncommon: "magus_accelerant" "magus_destruct" "magus_glitch" "magus_melt" "magus_revert"
            "virtuos_forge" "virtuos_surge";
        Rare: "magus_anomaly" "magus_lockdown" "magus_repair" "pax_bolt" "pax_charge" "pax_seeker" "pax_soar";
    }
    "necralisk" "Necralisk" {
        Rare: "residual_boils" "residual_malodor" "residual_shock" "residual_viremia"
            "theorem_contagion" "theorem_demulcent" "theorem_infection";
    }
    "steel" "Steel" {
        Rare: "primary_deadhead" "primary_dexterity" "secondary_deadhead" "secondary_dexterity";
        Legendary: "primary_merciless" "secondary_merciless";
    }
    "zariman" "Zariman" {
        Uncommon: "cascadia_accuracy" "emergence_dissipate" "emergence_renewed" "emergence_savior"
            "eternal_logistics" "fractalized_reset" "molt_vigor";
        Rare: "cascadia_empowered" "cascadia_flare" "cascadia_overcharge" "eternal_eradicate" "eternal_onslaught"
            "molt_efficiency" "molt_reconstruct";
        Legendary: "molt_augmented";
    }
    "duviri" "Duviri" {
        Uncommon: "magus_aggress" "primary_obstruct" "secondary_shiver";
        Rare: "arcane_intention" "arcane_power_ramp" "arcane_reaper" "primary_blight" "primary_exhilarate"
            "secondary_outburst";
    }
    "cavia" "Cavia" {
        Uncommon: "melee_retaliation" "melee_vortex" "secondary_encumber" "secondary_surge";
        Rare: "melee_animosity" "melee_exposure" "melee_fortification" "melee_influence";
        Legendary: "melee_crescendo" "melee_duplicate";
    }
    "hex" "1999 (Hex)" {
        Uncommon: "arcane_bellicose" "arcane_impetus" "arcane_truculence" "secondary_enervate";
        Rare: "arcane_camisado" "arcane_crepuscular" "arcane_escapist" "arcane_hot_shot" "melee_doughty"
            "primary_crux" "secondary_fortifier";
    }
    "lua" "Lua (Conjunction)" {
        Uncommon: "akimbo_slip_shot" "longbow_sharpshot" "primary_plated_round" "shotgun_vendetta";
        Rare: "arcane_blessing" "arcane_double_back" "arcane_rise" "arcane_steadfast" "conjunction_voltage" "primary_frostbite";
    }
};

/// The rarity the collections give an arcane.
pub fn pack_rarity(slug: &str) -> Option<Rarity> {
    PACKS.iter().flat_map(|p| p.arcanes).find(|(s, _)| *s == slug).map(|(_, r)| *r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn ranking_up_costs_what_the_game_asks() {
        let costs = |rank| [Common, Uncommon, Rare, Legendary].map(|r| endo_cost(r, rank));
        assert_eq!(costs(10), [10_230, 20_460, 30_690, 40_920]);
        assert_eq!(costs(5), [310, 620, 930, 1_240]);
        assert_eq!((endo_cost(Rare, 1), endo_cost(Rare, 0), endo_cost(Rare, 99)), (30, 0, 30_690));
        assert_eq!(costs(10).map(credit_cost), [494_109, 988_218, 1_482_327, 1_976_436]);
        near(dissolve_endo(Rare, 10), 15.0 + 30_690.0 * 0.75);
    }

    #[test]
    fn rarities_are_read_in_any_case_and_guessed_with_care() {
        assert_eq!(["Common", "UNCOMMON", " rare ", "Legendary"].map(Rarity::parse), [Common, Uncommon, Rare, Legendary].map(Some));
        assert_eq!(Rarity::parse("Epic"), None);
        assert_eq!(["primed_flow", "archon_stretch", "serration"].map(Rarity::of_unknown_mod), [Legendary, Legendary, Rare]);
    }

    #[test]
    fn copies_add_up_rank_by_rank() {
        assert_eq!([0, 3, 5].map(copies_needed), [1, 10, 21]);
    }

    fn drop(chance: f64, price: f64, vosfor: f64, daily_volume: f64) -> Drop {
        Drop { chance, price, daily_volume, vosfor }
    }

    #[test]
    fn a_pack_is_worth_its_sales_plus_the_packs_its_leftovers_pay_for() {
        // The same numbers as in helpers.test.ts. One is too cheap, one too slow:
        // 3 × (0.25 × 40 + 0.25 × 24) = 48 of 200 Vosfor.
        let ev = calc_pack_ev(&[drop(0.5, 20.0, 24.0, 5.0), drop(0.25, 4.0, 40.0, 5.0), drop(0.25, 90.0, 24.0, 0.5)], 10.0, 1.0);
        near(ev.direct_ev, 30.0);
        near(ev.recycle_fraction, 0.24);
        near(ev.plat_per_1k_vosfor, 30.0 / 0.76 * 5.0);
        // The closed form is the limit of the series.
        near(ev.total_ev, (0..200).map(|n| 30.0 * 0.24_f64.powi(n)).sum());
    }

    #[test]
    fn a_pack_without_prices_is_worth_nothing_and_recycling_is_capped() {
        let unpriced = calc_pack_ev(&[drop(1.0, 0.0, 24.0, 0.0)], 10.0, 1.0);
        near(unpriced.recycle_fraction, 0.36);
        assert_eq!((unpriced.direct_ev, unpriced.total_ev, unpriced.plat_per_1k_vosfor), (0.0, 0.0, 0.0));
        assert_eq!(calc_pack_ev(&[drop(1.0, 0.0, 24.0, 0.0)], 0.0, 0.0), unpriced);
        assert_eq!(calc_pack_ev(&[], 10.0, 1.0), PackEv::default());

        let endless = calc_pack_ev(&[drop(0.1, 100.0, 24.0, 5.0), drop(0.9, 1.0, 200.0, 5.0)], 10.0, 1.0);
        assert_eq!(endless.recycle_fraction, MAX_RECYCLE);
        assert!((endless.total_ev - 300.0).abs() < 1e-6);
    }

    #[test]
    fn the_ten_collections_are_consistent() {
        assert_eq!(PACKS.len(), 10);
        assert_eq!(PACKS.iter().map(|p| p.key).collect::<HashSet<_>>().len(), 10);
        let mut slugs = HashSet::new();
        for pack in PACKS {
            let rarities: Vec<Rarity> = pack.arcanes.iter().map(|(_, r)| *r).collect();
            let chances = drop_chances(&rarities);
            near(chances.iter().sum(), 1.0);
            assert!(chances.iter().all(|c| *c > 0.0), "{}", pack.key);
            for (slug, _) in pack.arcanes {
                assert!(slugs.insert(*slug), "{slug} is listed twice");
                assert!(slug.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'), "{slug}");
            }
        }
        assert_eq!((pack_rarity("arcane_energize"), pack_rarity("serration")), (Some(Legendary), None));
    }

    #[test]
    #[ignore = "needs the network; run it by hand to check the table"]
    fn pack_arcanes_are_on_the_market() {
        let timeout = std::time::Duration::from_secs(60);
        let bytes = crate::wfm::Wfm::new().get_bytes("https://api.warframe.market/v2/items", timeout).unwrap();
        let catalog = super::super::catalog::Catalog::from_bytes(&bytes).unwrap();
        let arcanes: Vec<&str> =
            catalog.items().iter().filter(|i| i.has_tag("arcane_enhancement")).map(|i| i.slug.as_str()).collect();
        let listed: Vec<&str> = PACKS.iter().flat_map(|p| p.arcanes).map(|(s, _)| *s).collect();
        let unknown: Vec<_> = listed.iter().filter(|s| !arcanes.contains(s)).collect();
        let in_no_pack: Vec<_> = arcanes.iter().filter(|s| !listed.contains(s)).collect();
        println!("hiçbir pakette olmayanlar: {in_no_pack:?}");
        assert!(unknown.is_empty(), "warframe.market'te yok: {unknown:?}");
    }
}
