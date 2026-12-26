//! Reads what FrameForge already knows about the account: inventory, recipes and
//! mastery. Strictly read-only; FrameForge stays the only thing that scans.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::catalog::lenient;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct OwnedItem {
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub amount: i64,
    /// Copies per rank. FrameForge leaves the ranked copy out of this map, so
    /// `amount` above the rank-0 count means a leveled copy exists.
    #[serde(default)]
    pub mod_ranks: Option<BTreeMap<String, i64>>,
    #[serde(default)]
    pub mastery_rank: Option<i64>,
}

impl OwnedItem {
    pub fn unranked(&self) -> i64 {
        match &self.mod_ranks {
            Some(ranks) => ranks.get("0").copied().unwrap_or(0).min(self.amount),
            None => self.amount,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Component {
    pub unique_name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default = "one")]
    pub count: i64,
    #[serde(default)]
    pub components: Vec<Component>,
}

fn one() -> i64 {
    1
}

/// FrameForge writes `null` for fields it does not know yet.
fn or_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct GameItem {
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub category: String,
    #[serde(default, deserialize_with = "or_default")]
    pub ducats: Option<u32>,
    #[serde(default, deserialize_with = "or_default")]
    pub masterable: bool,
    /// "Common", "Uncommon", "Rare" or "Legendary", for mods and arcanes.
    #[serde(default, deserialize_with = "lenient")]
    pub rarity: Option<String>,
}

/// The item list keyed by unique name. The name is stored once, as the key, and
/// entries are moved into the map as they are read.
struct ItemMap(HashMap<String, GameItem>);

impl<'de> Deserialize<'de> for ItemMap {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Entry {
            unique_name: String,
            #[serde(default, deserialize_with = "or_default")]
            name: String,
            #[serde(default, deserialize_with = "or_default")]
            category: String,
            #[serde(default, deserialize_with = "or_default")]
            ducats: Option<u32>,
            #[serde(default, deserialize_with = "or_default")]
            masterable: bool,
            #[serde(default, deserialize_with = "lenient")]
            rarity: Option<String>,
        }
        struct Items;
        impl<'de> serde::de::Visitor<'de> for Items {
            type Value = ItemMap;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of items")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<ItemMap, A::Error> {
                let mut map = HashMap::new();
                while let Some(e) = seq.next_element::<Entry>()? {
                    let item = GameItem {
                        name: e.name,
                        category: e.category,
                        ducats: e.ducats,
                        masterable: e.masterable,
                        rarity: e.rarity,
                    };
                    map.insert(e.unique_name, item);
                }
                map.shrink_to_fit();
                Ok(ItemMap(map))
            }
        }
        d.deserialize_seq(Items)
    }
}

fn shrink_components(list: &mut Vec<Component>) {
    list.shrink_to_fit();
    for c in list {
        shrink_components(&mut c.components);
    }
}

/// Item list, recipes and mastery: large files that change only when FrameForge
/// refreshes them, so they are parsed once and kept.
#[derive(Default)]
pub struct GameData {
    pub items: HashMap<String, GameItem>,
    pub recipes: HashMap<String, Vec<Component>>,
    pub mastered: HashSet<String>,
    stamp: Vec<Option<SystemTime>>,
}

pub struct Inventory {
    pub items: HashMap<String, OwnedItem>,
    /// When FrameForge last wrote the file.
    pub saved_at: DateTime<Utc>,
}

const STATIC_FILES: [&str; 3] = ["items_cache.json", "recipes_cache.json", "mastery-progress-v1.json"];

/// Affinity at rank 30. Frames, companions and vehicles need twice what weapons do.
const FRAME_MAX_AFFINITY: f64 = 900_000.0;
const WEAPON_MAX_AFFINITY: f64 = 450_000.0;
const FRAME_CATEGORIES: [&str; 7] =
    ["Warframes", "Companions", "Sentinels", "Pets", "Archwing", "Necramechs", "K-Drives"];

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
    let bytes = std::fs::read(path)
        .map_err(|_| format!("FrameForge verisi bulunamadı ({name}). FrameForge'u bir kez açıp envanteri taratman gerekiyor."))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{name} okunamadı: {e}"))
}

/// Unique names of everything leveled to max rank. An `affinity` entry alone only
/// says the item was used; a half leveled one still has to keep its parts.
/// Items of unknown category count as weapons.
pub fn parse_mastered(raw: &serde_json::Value, items: &HashMap<String, GameItem>) -> HashSet<String> {
    let max_affinity = |unique: &str| {
        let frame = items
            .get(unique)
            .is_some_and(|i| FRAME_CATEGORIES.iter().any(|c| c.eq_ignore_ascii_case(&i.category)));
        if frame { FRAME_MAX_AFFINITY } else { WEAPON_MAX_AFFINITY }
    };
    let leveled = raw["affinity"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(unique, xp)| xp.as_f64().is_some_and(|xp| xp >= max_affinity(unique)))
        .map(|(unique, _)| unique.clone());
    // A plain list of mastered items, should FrameForge start writing one.
    let listed = raw["mastered"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from));
    leveled.chain(listed).collect()
}

impl GameData {
    pub fn is_current(&self, dir: &Path) -> bool {
        !self.stamp.is_empty() && self.stamp == STATIC_FILES.map(|f| modified(&dir.join(f)))
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        let stamp = STATIC_FILES.map(|f| modified(&dir.join(f))).to_vec();
        let ItemMap(items) = read_json(&dir.join(STATIC_FILES[0]))?;
        let mut recipes: HashMap<String, Vec<Component>> = read_json(&dir.join(STATIC_FILES[1]))?;
        // A new account has no mastery file; nothing counts as built then.
        let mut mastered = read_json::<serde_json::Value>(&dir.join(STATIC_FILES[2]))
            .ok()
            .map(|v| parse_mastered(&v, &items))
            .unwrap_or_default();
        // Kept for as long as the app runs.
        recipes.values_mut().for_each(shrink_components);
        recipes.shrink_to_fit();
        mastered.shrink_to_fit();
        Ok(Self { items, recipes, mastered, stamp })
    }
}

pub fn load_inventory(dir: &Path) -> Result<Inventory, String> {
    #[derive(Deserialize)]
    struct File {
        items: HashMap<String, OwnedItem>,
    }
    let path = dir.join("inventory_state_cache.json");
    let file: File = read_json(&path)?;
    if !file.items.values().any(|i| i.amount > 0) {
        return Err("FrameForge envanteri boş görünüyor. Warframe açıkken FrameForge'un taramasını bekle.".into());
    }
    let saved_at = modified(&path).map(DateTime::<Utc>::from).unwrap_or_else(Utc::now);
    Ok(Inventory { items: file.items, saved_at })
}

/// One stat line of a revealed riven.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RivenStatEntry {
    #[serde(default, alias = "Tag", deserialize_with = "lenient_or_default")]
    pub tag: String,
    #[serde(default, alias = "Value", deserialize_with = "lenient_or_default")]
    pub value: f64,
}

/// A riven as FrameForge caches it (`BlobRivenEntry`). Every field is optional,
/// and one of an unexpected type reads as missing.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct OwnedRiven {
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub item_id: String,
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub item_type: String,
    #[serde(default, deserialize_with = "state_name")]
    pub riven_state: Option<String>,
    /// The weapon the riven fits; absent while it is veiled.
    #[serde(default, deserialize_with = "lenient")]
    pub compat: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub lvl_req: Option<u32>,
    #[serde(default, deserialize_with = "lenient")]
    pub polarity: Option<String>,
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub mod_rank: u8,
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub count: u32,
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub rerolls: u32,
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub mod_name: String,
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub buffs: Vec<RivenStatEntry>,
    #[serde(default, deserialize_with = "lenient_or_default")]
    pub curses: Vec<RivenStatEntry>,
}

fn lenient_or_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(lenient(d)?.unwrap_or_default())
}

/// A state written as a plain string or as an enum object (`{"Name": {..}}`).
fn state_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Some(s),
        serde_json::Value::Object(o) if o.len() == 1 => o.keys().next().cloned(),
        _ => None,
    })
}

/// The rivens in FrameForge's inventory cache. A missing file or field, or
/// anything unreadable, gives an empty list; a bad entry is skipped.
pub fn load_owned_rivens(dir: &Path) -> Vec<OwnedRiven> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default, deserialize_with = "lenient_or_default")]
        rivens: Vec<serde_json::Value>,
    }
    read_json::<File>(&dir.join("inventory_state_cache.json"))
        .map(|file| file.rivens.into_iter().filter(|v| v.is_object()).filter_map(|v| serde_json::from_value(v).ok()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_rivens_are_read_leniently_and_their_absence_is_fine() {
        let dir = std::env::temp_dir().join(format!("trader-test-{}-rivens", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // No file at all, then a file that is not JSON, then one without rivens.
        assert!(load_owned_rivens(&dir).is_empty());
        let write = |text: &str| std::fs::write(dir.join("inventory_state_cache.json"), text).unwrap();
        for text in ["<html>", r#"{"items":{}}"#, r#"{"items":{},"rivens":null}"#, r#"{"rivens":{}}"#] {
            write(text);
            assert!(load_owned_rivens(&dir).is_empty(), "{text}");
        }

        write(
            r#"{"items":{"/L/a":{"name":"A","amount":1}},"rivens":[
                {"item_id":"r1","item_type":"/L/Mods/Randomized/LotusRifleRandomModRare","riven_state":{"Unveiled":{"x":1}},
                 "compat":"/L/Braton","lvl_req":12,"polarity":"madurai","mod_rank":8,"count":1,"rerolls":3,"mod_name":"Visi-critatis",
                 "buffs":[{"tag":"crit","value":120.5,"extra":true}],"curses":[{"tag":"zoom","value":-30}],"future":1},
                {"item_id":"r2","riven_state":"Veiled","compat":null,"mod_rank":"x","buffs":null},
                5, null
            ]}"#,
        );
        let rivens = load_owned_rivens(&dir);
        assert_eq!(rivens.len(), 2);
        let first = &rivens[0];
        assert_eq!((first.riven_state.as_deref(), first.compat.as_deref()), (Some("Unveiled"), Some("/L/Braton")));
        assert_eq!((first.lvl_req, first.mod_rank, first.rerolls), (Some(12), 8, 3));
        assert_eq!(first.buffs, [RivenStatEntry { tag: "crit".into(), value: 120.5 }]);
        assert_eq!(first.curses.len(), 1);
        let second = &rivens[1];
        assert_eq!((second.riven_state.as_deref(), &second.compat, second.mod_rank), (Some("Veiled"), &None, 0));
        assert!(second.buffs.is_empty());
        // The inventory itself reads as before.
        assert_eq!(load_inventory(&dir).unwrap().items["/L/a"].amount, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn null_fields_read_as_empty() {
        let item: GameItem =
            serde_json::from_str(r#"{"unique_name":"/L/x","name":null,"category":null,"ducats":null,"masterable":null}"#).unwrap();
        assert!(!item.masterable && item.name.is_empty() && item.ducats.is_none());
        let owned: OwnedItem = serde_json::from_str(r#"{"name":null,"amount":null,"mastery_rank":null}"#).unwrap();
        assert_eq!(owned.amount, 0);
    }

    #[test]
    fn a_ranked_copy_is_not_counted_as_unranked() {
        let owned: OwnedItem = serde_json::from_str(r#"{"name":"X","amount":4,"mod_ranks":{"0":3}}"#).unwrap();
        assert_eq!((owned.amount, owned.unranked()), (4, 3));
        let only_ranked: OwnedItem = serde_json::from_str(r#"{"amount":1,"mod_ranks":{"5":1}}"#).unwrap();
        assert_eq!(only_ranked.unranked(), 0);
        let no_ranks: OwnedItem = serde_json::from_str(r#"{"amount":7,"mod_ranks":null}"#).unwrap();
        assert_eq!(no_ranks.unranked(), 7);
    }

    fn items(entries: &[(&str, &str)]) -> HashMap<String, GameItem> {
        entries
            .iter()
            .map(|(u, c)| (u.to_string(), GameItem { category: c.to_string(), ..Default::default() }))
            .collect()
    }

    fn mastered(category: &str, xp: serde_json::Value) -> bool {
        let raw = serde_json::json!({ "affinity": { "/L/x": xp } });
        parse_mastered(&raw, &items(&[("/L/x", category)])).contains("/L/x")
    }

    #[test]
    fn frames_companions_and_vehicles_need_900k_affinity() {
        for category in ["Warframes", "Companions", "Sentinels", "Pets", "Archwing", "Necramechs", "K-Drives", "warFRAMES"] {
            assert!(!mastered(category, 300_000.into()), "{category}");
            assert!(!mastered(category, 899_999.into()), "{category}");
            assert!(mastered(category, 900_000.into()), "{category}");
        }
    }

    #[test]
    fn weapons_and_unknown_things_need_450k_affinity() {
        for category in ["Primary", "Secondary", "Melee", "Arch-Gun", "Arch-Melee", "Amp", "Whatever", ""] {
            assert!(!mastered(category, 200_000.into()), "{category}");
            assert!(!mastered(category, 449_999.into()), "{category}");
            assert!(mastered(category, 450_000.into()), "{category}");
            assert!(mastered(category, serde_json::json!(450_000.5)), "{category}");
        }
        // Not in the item list at all.
        let raw = serde_json::json!({ "affinity": { "/L/new": 450_000, "/L/half": 449_999 } });
        assert_eq!(parse_mastered(&raw, &HashMap::new()), HashSet::from(["/L/new".to_string()]));
    }

    #[test]
    fn unusable_affinity_values_are_ignored() {
        use serde_json::json;
        for xp in [json!(0), json!(-900_000), json!(-1.5), json!(null), json!("900000"), json!(true), json!({}), json!([900_000])] {
            assert!(!mastered("Primary", xp.clone()), "{xp}");
        }
        for raw in [json!(null), json!({}), json!({ "affinity": null }), json!({ "affinity": [1], "mastered": "/L/x" })] {
            assert!(parse_mastered(&raw, &HashMap::new()).is_empty(), "{raw}");
        }
    }

    #[test]
    fn an_explicit_mastered_list_is_merged_in() {
        let raw = serde_json::json!({ "affinity": { "/L/a": 450_000, "/L/b": 1 }, "mastered": ["/L/c", 5, null, "/L/a"] });
        assert_eq!(parse_mastered(&raw, &HashMap::new()), HashSet::from(["/L/a".to_string(), "/L/c".to_string()]));
    }

    #[test]
    fn loaded_data_is_keyed_by_unique_name_without_spare_capacity() {
        let dir = std::env::temp_dir().join(format!("trader-test-{}-compact", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
        write(
            STATIC_FILES[0],
            r#"[{"unique_name":"/L/a","name":"Old","category":null},
                {"unique_name":"/L/a","name":"New","ducats":15,"masterable":true,"rarity":"Rare","extra":[1]},
                {"unique_name":"/L/odd","rarity":5}, {"unique_name":"/L/none","rarity":null}, {"unique_name":"/L/old"}]"#,
        );
        let part = r#"{"unique_name":"/L/p","components":[]}"#;
        let five = [part; 5].join(",");
        write(STATIC_FILES[1], &format!(r#"{{"/L/a":[{{"unique_name":"/L/b","components":[{five}]}}]}}"#));
        let game = GameData::load(&dir).unwrap();
        let item = &game.items["/L/a"];
        assert_eq!((game.items.len(), item.name.as_str(), item.ducats, item.masterable), (4, "New", Some(15), true));
        assert_eq!(item.rarity.as_deref(), Some("Rare"));
        assert!(["/L/odd", "/L/none", "/L/old"].iter().all(|u| game.items[*u].rarity.is_none()));
        let top = &game.recipes["/L/a"];
        assert_eq!((top.capacity(), top[0].components.len(), top[0].components.capacity()), (1, 5, 5));

        // An entry without a name to key it by is still an error.
        write(STATIC_FILES[0], r#"[{"name":"X"}]"#);
        assert!(GameData::load(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loading_does_not_master_a_half_leveled_prime_frame() {
        let dir = std::env::temp_dir().join(format!("trader-test-{}-mastery", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
        write(
            STATIC_FILES[0],
            r#"[{"unique_name":"/L/half","name":"Half Prime","category":"Warframes"},
                {"unique_name":"/L/done","name":"Done Prime","category":"Warframes"},
                {"unique_name":"/L/gun","name":"Gun Prime","category":"Primary"}]"#,
        );
        write(STATIC_FILES[1], "{}");
        write(STATIC_FILES[2], r#"{"affinity":{"/L/half":600000,"/L/done":900000,"/L/gun":600000}}"#);
        let game = GameData::load(&dir).unwrap();
        assert_eq!(game.mastered, HashSet::from(["/L/done".to_string(), "/L/gun".to_string()]));
        assert_eq!(game.items.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
