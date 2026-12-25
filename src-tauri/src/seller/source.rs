//! Reads what FrameForge already knows about the account: inventory, recipes and
//! mastery. Strictly read-only; FrameForge stays the only thing that scans.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::Deserialize;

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
    pub unique_name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub category: String,
    #[serde(default, deserialize_with = "or_default")]
    pub ducats: Option<u32>,
    #[serde(default, deserialize_with = "or_default")]
    pub masterable: bool,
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

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
    let bytes = std::fs::read(path)
        .map_err(|_| format!("FrameForge verisi bulunamadı ({name}). FrameForge'u bir kez açıp envanteri taratman gerekiyor."))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{name} okunamadı: {e}"))
}

impl GameData {
    pub fn is_current(&self, dir: &Path) -> bool {
        !self.stamp.is_empty() && self.stamp == STATIC_FILES.map(|f| modified(&dir.join(f)))
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        let stamp = STATIC_FILES.map(|f| modified(&dir.join(f))).to_vec();
        let items: Vec<GameItem> = read_json(&dir.join(STATIC_FILES[0]))?;
        let recipes = read_json(&dir.join(STATIC_FILES[1]))?;
        // A new account has no mastery file; nothing counts as built then.
        let mastered = read_json::<serde_json::Value>(&dir.join(STATIC_FILES[2]))
            .ok()
            .and_then(|v| v["affinity"].as_object().map(|m| m.keys().cloned().collect()))
            .unwrap_or_default();
        Ok(Self { items: items.into_iter().map(|i| (i.unique_name.clone(), i)).collect(), recipes, mastered, stamp })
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
