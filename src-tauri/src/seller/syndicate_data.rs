//! What syndicates sell for standing and can be traded on. Prices come from the
//! market; an entry warframe.market does not list is left out of the report.
//!
//! The table was written by hand. After a game update, or when in doubt, compare
//! it with warframe.market's items and DE's drop tables (needs the network):
//! `cargo test syndicate_table_matches_the_live_data -- --ignored --nocapture`

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyndicateKind {
    Augment,
    WeaponAugment,
    Weapon,
    ArchwingPart,
    Special,
}

#[derive(Clone, Copy, Debug)]
pub struct StaticSyndicateOffer {
    pub slug: &'static str,
    pub kind: SyndicateKind,
    /// The warframe an augment is for.
    pub warframe: Option<&'static str>,
    /// Everyone who sells it.
    pub syndicates: &'static [&'static str],
    pub standing_cost: u32,
    /// Paid in Kahl's Stock: `standing_cost` is then no standing at all.
    pub is_stock_currency: bool,
}

// Ids as in `SYNDICATES` of src/intel/helpers.ts.
const MERIDIAN: &str = "steel_meridian";
const HEXIS: &str = "arbiters_of_hexis";
const SUDA: &str = "cephalon_suda";
const PERRIN: &str = "perrin_sequence";
const VEIL: &str = "red_veil";
const LOKA: &str = "new_loka";
const SIMARIS: &str = "simaris";
const KAHL: &str = "kahl";

/// One line per group of offers that share everything but the item:
/// `Kind warframe [sellers] cost currency: slugs;`
macro_rules! offers {
    ($($kind:ident $warframe:tt $sellers:tt $cost:literal $currency:ident: $($slug:literal)+;)+) => {
        &[$($(StaticSyndicateOffer {
            slug: $slug,
            kind: SyndicateKind::$kind,
            warframe: offers!(@warframe $warframe),
            syndicates: &$sellers,
            standing_cost: $cost,
            is_stock_currency: offers!(@stock $currency),
        },)+)+]
    };
    (@warframe -) => { None };
    (@warframe $name:literal) => { Some($name) };
    (@stock standing) => { false };
    (@stock stock) => { true };
}

pub static SYNDICATE_OFFERS: &[StaticSyndicateOffer] = offers! {
    // ── Warframe augments: a warframe's augments all have the same sellers.
    Augment "Ash" [HEXIS, VEIL] 25_000 standing: "seeking_shuriken" "smoke_shadow" "fatal_teleport" "rising_storm";
    Augment "Atlas" [MERIDIAN, PERRIN] 25_000 standing:
        "path_of_statues" "tectonic_fracture" "ore_gaze" "rubble_heap" "titanic_rumbler";
    Augment "Banshee" [SUDA, PERRIN] 25_000 standing: "sonic_fracture" "resonance" "savage_silence" "resonating_quake";
    Augment "Baruuk" [HEXIS, LOKA] 25_000 standing: "elusive_retribution" "endless_lullaby" "reactive_storm" "serene_storm";
    Augment "Chroma" [MERIDIAN, VEIL] 25_000 standing:
        "afterburn" "everlasting_ward" "vexing_retaliation" "guided_effigy" "guardian_armor";
    Augment "Citrine" [SUDA, LOKA] 25_000 standing: "recrystalize";
    Augment "Dagath" [VEIL, LOKA] 25_000 standing: "spectral_spirit";
    Augment "Ember" [MERIDIAN, VEIL] 25_000 standing: "fireball_frenzy" "immolated_radiance" "healing_flame" "exothermic";
    Augment "Equinox" [HEXIS, LOKA] 25_000 standing: "duality" "calm_and_frenzy" "peaceful_provocation" "energy_transfer";
    Augment "Excalibur" [MERIDIAN, HEXIS] 25_000 standing: "surging_dash" "radiant_finish" "furious_javelin" "chromatic_blade";
    Augment "Frost" [MERIDIAN, SUDA] 25_000 standing:
        "freeze_force" "ice_wave_impedance" "chilling_globe" "icy_avalanche" "biting_frost";
    Augment "Gara" [PERRIN, LOKA] 25_000 standing: "shattered_storm" "mending_splinters" "spectrosiphon";
    Augment "Garuda" [MERIDIAN, VEIL] 25_000 standing: "dread_ward" "blood_forge" "blending_talons";
    Augment "Gauss" [HEXIS, PERRIN] 25_000 standing: "mach_crash" "thermal_transfer";
    Augment "Grendel" [MERIDIAN, HEXIS] 25_000 standing: "gourmand" "hearty_nourishment" "catapult";
    Augment "Gyre" [SUDA, PERRIN] 25_000 standing: "cathode_current" "coil_recharge";
    Augment "Harrow" [HEXIS, VEIL] 25_000 standing: "tribunal" "warding_thurible" "lasting_covenant";
    Augment "Hildryn" [MERIDIAN, PERRIN] 25_000 standing: "balefire_surge" "blazing_pillage" "aegis_gale";
    Augment "Hydroid" [SUDA, LOKA] 25_000 standing:
        "corroding_barrage" "viral_tempest" "tidal_impunity" "rousing_plunder" "pilfering_swarm" "curative_undertow";
    Augment "Inaros" [MERIDIAN, LOKA] 25_000 standing:
        "desiccation_s_curse" "elemental_sandstorm" "negation_swarm" "negation_armor";
    Augment "Ivara" [PERRIN, LOKA] 25_000 standing:
        "empowered_quiver" "piercing_navigator" "infiltrate" "concentrated_arrow";
    Augment "Khora" [MERIDIAN, LOKA] 25_000 standing: "accumulating_whipclaw" "venari_bodyguard" "pilfering_strangledome";
    Augment "Kullervo" [MERIDIAN, VEIL] 25_000 standing: "wrath_of_ukko";
    Augment "Lavos" [SUDA, VEIL] 25_000 standing: "swift_bite" "valence_formation";
    Augment "Limbo" [HEXIS, SUDA] 25_000 standing: "rift_haven" "rift_torrent" "cataclysmic_continuum";
    Augment "Loki" [HEXIS, SUDA] 25_000 standing:
        "savior_decoy" "damage_decoy" "hushed_invisibility" "safeguard_switch" "irradiating_disarm";
    Augment "Mag" [SUDA, PERRIN] 25_000 standing: "greedy_pull" "magnetized_discharge" "counter_pulse" "fracturing_crush";
    Augment "Mesa" [MERIDIAN, SUDA] 25_000 standing: "ballistic_bullseye" "staggering_shield" "muzzle_flash" "mesa_s_waltz";
    Augment "Mirage" [HEXIS, SUDA] 25_000 standing:
        "hall_of_malevolence" "explosive_legerdemain" "total_eclipse" "prism_guard";
    Augment "Nekros" [PERRIN, VEIL] 25_000 standing: "soul_survivor" "creeping_terrify" "despoil" "shield_of_shadows";
    Augment "Nezha" [HEXIS, PERRIN] 25_000 standing:
        "pyroclastic_flow" "reaping_chakram" "safeguard" "divine_retribution" "controlled_slide";
    Augment "Nidus" [VEIL, LOKA] 25_000 standing:
        "abundant_mutation" "teeming_virulence" "larva_burst" "parasitic_vitality" "insatiable";
    Augment "Nova" [HEXIS, PERRIN] 25_000 standing: "neutron_star" "antimatter_absorb" "escape_velocity" "molecular_fission";
    Augment "Nyx" [SUDA, LOKA] 25_000 standing: "mind_freak" "pacifying_bolts" "chaos_sphere" "assimilate" "singularity";
    Augment "Oberon" [MERIDIAN, LOKA] 25_000 standing:
        "smite_infusion" "hallowed_eruption" "phoenix_renewal" "hallowed_reckoning";
    Augment "Octavia" [SUDA, PERRIN] 25_000 standing: "partition_mallet" "conductor";
    Augment "Protea" [SUDA, PERRIN] 25_000 standing: "repair_dispensary" "temporal_artillery" "temporal_erosion";
    Augment "Revenant" [SUDA, VEIL] 25_000 standing: "blinding_reave" "mesmer_shield" "thrall_pact";
    Augment "Rhino" [MERIDIAN, PERRIN] 25_000 standing: "ironclad_charge" "iron_shrapnel" "piercing_roar" "reinforcing_stomp";
    Augment "Saryn" [VEIL, LOKA] 25_000 standing: "venom_dose" "revealing_spores" "regenerative_molt" "contagion_cloud";
    Augment "Sevagoth" [PERRIN, VEIL] 25_000 standing: "shadow_haze" "dark_propagation";
    Augment "Styanax" [MERIDIAN, HEXIS] 25_000 standing: "axios_javelineers" "intrepid_stand";
    Augment "Titania" [SUDA, LOKA] 25_000 standing:
        "spellbound_harvest" "beguiling_lantern" "razorwing_blitz" "ironclad_flight";
    Augment "Trinity" [PERRIN, LOKA] 25_000 standing: "pool_of_life" "vampire_leech" "abating_link" "champion_s_blessing";
    Augment "Valkyr" [MERIDIAN, VEIL] 25_000 standing:
        "swing_line" "eternal_war" "prolonged_paralysis" "enraged" "hysterical_assault";
    Augment "Vauban" [SUDA, PERRIN] 25_000 standing: "tesla_bank" "repelling_bastille" "photon_repeater";
    Augment "Volt" [HEXIS, SUDA] 25_000 standing: "shock_trooper" "shocking_speed" "transistor_shield" "capacitance";
    Augment "Voruna" [VEIL, LOKA] 25_000 standing: "prey_of_dynar" "ulfrun_s_endurance";
    Augment "Wisp" [VEIL, LOKA] 25_000 standing: "fused_reservoir" "critical_surge" "cataclysmic_gate";
    Augment "Wukong" [HEXIS, LOKA] 25_000 standing: "celestial_stomp" "enveloping_cloud" "primal_rage";
    Augment "Xaku" [HEXIS, VEIL] 25_000 standing: "untime_rift" "the_vast_untime" "vampiric_grasp";
    Augment "Yareli" [SUDA, LOKA] 25_000 standing: "merulina_guardian" "loyal_merulina" "surging_blades";
    Augment "Zephyr" [HEXIS, LOKA] 25_000 standing: "target_fixation" "jet_stream" "funnel_clouds" "airburst_rounds";

    // ── Weapon augments
    WeaponAugment - [MERIDIAN] 25_000 standing:
        "scattered_justice" "justice_blades" "shattering_justice" "neutralizing_justice";
    WeaponAugment - [HEXIS] 25_000 standing: "gilded_truth" "blade_of_truth" "avenging_truth" "stinging_truth";
    WeaponAugment - [SUDA] 25_000 standing: "entropy_burst" "entropy_flight" "entropy_detonation" "entropy_spike";
    WeaponAugment - [PERRIN] 25_000 standing: "sequence_burn" "toxic_sequence" "deadly_sequence" "voltage_sequence";
    WeaponAugment - [VEIL] 25_000 standing: "gleaming_blight" "eroding_blight" "stockpiled_blight" "toxic_blight";
    WeaponAugment - [LOKA] 25_000 standing: "winds_of_purity" "disarming_purity" "bright_purity" "lasting_purity";

    // ── Syndicate weapons
    Weapon - [MERIDIAN] 125_000 standing: "vaykor_hek" "vaykor_sydon";
    Weapon - [MERIDIAN] 100_000 standing: "vaykor_marelok";
    Weapon - [HEXIS] 125_000 standing: "telos_boltor" "telos_boltace";
    Weapon - [HEXIS] 100_000 standing: "telos_akbolto";
    Weapon - [SUDA] 125_000 standing: "synoid_simulor" "synoid_heliocor";
    Weapon - [SUDA] 100_000 standing: "synoid_gammacor";
    Weapon - [PERRIN] 125_000 standing: "secura_penta" "secura_lecta";
    Weapon - [PERRIN] 100_000 standing: "secura_dual_cestra";
    Weapon - [VEIL] 125_000 standing: "rakta_cernos" "rakta_dark_dagger";
    Weapon - [VEIL] 100_000 standing: "rakta_ballistica";
    Weapon - [LOKA] 125_000 standing: "sancti_tigris" "sancti_magistar";
    Weapon - [LOKA] 100_000 standing: "sancti_castanas";

    // ── Archwing weapon parts. Which of the six sells which part is not recorded
    // here: naming all of them hides no part from anyone.
    ArchwingPart - [MERIDIAN, HEXIS, SUDA, PERRIN, VEIL, LOKA] 20_000 standing:
        "corvas_barrel" "corvas_receiver" "corvas_stock"
        "cyngas_barrel" "cyngas_receiver" "cyngas_stock"
        "fluctus_barrel" "fluctus_limbs" "fluctus_stock"
        "velocitus_barrel" "velocitus_receiver" "velocitus_stock"
        "dual_decurion_barrel" "dual_decurion_receiver"
        "phaedra_barrel" "phaedra_receiver" "phaedra_stock"
        "centaur_aegis" "centaur_blade" "centaur_handle"
        "kaszas_blade" "kaszas_handle"
        "onorix_blade" "onorix_handle"
        "rathbone_handle" "rathbone_head"
        "agkuza_blade" "agkuza_guard" "agkuza_handle";

    // ── Cephalon Simaris
    Special - [SIMARIS] 100_000 standing:
        "energy_conversion" "health_conversion" "astral_autopsy" "companion_weapon_riven_mod_veiled";
    Special - [SIMARIS] 75_000 standing:
        "looter" "detect_vulnerability" "reawaken" "negate" "ambush" "energy_generator" "botanist";

    // ── Kahl
    Special - [KAHL] 40 stock: "archon_continuity" "archon_flow" "archon_intensify" "archon_stretch" "archon_vitality";
};

/// A slug without its separators. An apostrophe is written both as `_` and as
/// nothing (`mesa_s_waltz`, `mesas_waltz`); without separators the two are equal.
pub fn slug_key(slug: &str) -> String {
    slug.replace('_', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    const MAIN: [&str; 6] = [MERIDIAN, HEXIS, SUDA, PERRIN, VEIL, LOKA];

    #[test]
    fn the_syndicate_table_is_consistent() {
        let mut slugs = HashSet::new();
        for o in SYNDICATE_OFFERS {
            assert!(slugs.insert(slug_key(o.slug)), "{} is listed twice", o.slug);
            assert!(o.slug.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'), "{}", o.slug);
            assert!(o.standing_cost > 0, "{}", o.slug);
            assert!(!o.syndicates.is_empty(), "{}", o.slug);
            assert_eq!(o.syndicates.iter().collect::<HashSet<_>>().len(), o.syndicates.len(), "{}", o.slug);
            let known = |id: &&str| MAIN.contains(id) || [SIMARIS, KAHL].contains(id);
            assert!(o.syndicates.iter().all(known), "{}: {:?}", o.slug, o.syndicates);
            assert_eq!(o.is_stock_currency, o.syndicates == [KAHL], "{}", o.slug);
            assert_eq!(o.warframe.is_some(), o.kind == SyndicateKind::Augment, "{}", o.slug);
        }
        let count = |kind| SYNDICATE_OFFERS.iter().filter(|o| o.kind == kind).count();
        assert!(count(SyndicateKind::Augment) >= 90);
        assert_eq!((count(SyndicateKind::WeaponAugment), count(SyndicateKind::Weapon)), (24, 18));
        for id in MAIN {
            assert!(SYNDICATE_OFFERS.iter().any(|o| o.kind == SyndicateKind::Augment && o.syndicates.contains(&id)), "{id}");
        }
    }

    /// Every string in `value`, whatever its shape.
    fn strings<'a>(value: &'a serde_json::Value, out: &mut Vec<&'a str>) {
        match value {
            serde_json::Value::String(s) => out.push(s),
            serde_json::Value::Array(list) => list.iter().for_each(|v| strings(v, out)),
            serde_json::Value::Object(map) => map.values().for_each(|v| strings(v, out)),
            _ => {}
        }
    }

    fn letters(text: &str) -> String {
        text.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase()
    }

    #[test]
    #[ignore = "needs the network; run it by hand to check the table"]
    fn syndicate_table_matches_the_live_data() {
        let timeout = std::time::Duration::from_secs(60);
        let get = |url: &str| crate::wfm::Wfm::new().get_bytes(url, timeout).unwrap();
        let catalog = super::super::catalog::Catalog::from_bytes(&get("https://api.warframe.market/v2/items")).unwrap();
        let names: HashMap<String, &str> = catalog.items().iter().map(|i| (slug_key(&i.slug), i.name.as_str())).collect();
        let tables: serde_json::Value =
            serde_json::from_slice(&get("https://drops.warframestat.us/data/syndicates.json")).unwrap();
        // Everything DE's table says about a syndicate, by the syndicate's name.
        let sold: Vec<(String, HashSet<String>)> = tables
            .get("syndicates")
            .unwrap_or(&tables)
            .as_object()
            .expect("an object of syndicates")
            .iter()
            .map(|(name, offers)| {
                let mut found = Vec::new();
                strings(offers, &mut found);
                (letters(name), found.into_iter().map(|s| letters(s.split(" (").next().unwrap_or(s))).collect())
            })
            .collect();

        let mut wrong = Vec::new();
        for offer in SYNDICATE_OFFERS {
            let Some(name) = names.get(&slug_key(offer.slug)) else {
                wrong.push(format!("{}: not on warframe.market", offer.slug));
                continue;
            };
            let actual: Vec<&str> =
                sold.iter().filter(|(_, items)| items.contains(&letters(name))).map(|(s, _)| s.as_str()).collect();
            let matches = actual.len() == offer.syndicates.len()
                && offer.syndicates.iter().all(|id| actual.iter().any(|s| s.contains(&letters(id))));
            if !matches {
                wrong.push(format!("{}: table has {:?}, DE has {actual:?}", offer.slug, offer.syndicates));
            }
        }
        assert!(wrong.is_empty(), "{} mismatches:\n{}", wrong.len(), wrong.join("\n"));
    }
}
