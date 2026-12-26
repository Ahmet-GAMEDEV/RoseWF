//! warframe.market's item list, indexed for lookups from the game side.

use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarketItem {
    pub id: String,
    pub slug: String,
    pub game_ref: String,
    pub name: String,
    pub tags: Vec<String>,
    pub max_rank: Option<u32>,
    pub subtypes: Vec<String>,
    pub bulk: bool,
    pub ducats: Option<u32>,
    /// Ayatan sculptures need star counts we do not know.
    pub has_stars: bool,
}

impl MarketItem {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
}

#[derive(Default)]
pub struct Catalog {
    items: Vec<MarketItem>,
    by_ref: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
    by_id: HashMap<String, usize>,
}

impl Catalog {
    /// Parse the `data` array of `GET /v2/items`.
    pub fn from_json(data: &serde_json::Value) -> Self {
        let items = data
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let strings = |key: &str| -> Vec<String> {
                    let mut all: Vec<String> =
                        v[key].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect();
                    all.shrink_to_fit();
                    all
                };
                Some(MarketItem {
                    id: v["id"].as_str()?.to_string(),
                    slug: v["slug"].as_str()?.to_string(),
                    game_ref: v["gameRef"].as_str().unwrap_or("").to_string(),
                    name: v["i18n"]["en"]["name"].as_str()?.trim().to_string(),
                    tags: strings("tags"),
                    max_rank: v["maxRank"].as_u64().map(|r| r as u32),
                    subtypes: strings("subtypes"),
                    bulk: v["bulkTradable"].as_bool().unwrap_or(false),
                    ducats: v["ducats"].as_u64().map(|d| d as u32),
                    has_stars: v["maxAmberStars"].is_u64() || v["maxCyanStars"].is_u64(),
                })
            })
            .collect();
        Self::from_items(items)
    }

    pub fn from_items(mut items: Vec<MarketItem>) -> Self {
        // The catalog lives for a day: size for the items, then give back the rest.
        items.shrink_to_fit();
        let mut c = Catalog {
            items: Vec::new(),
            by_ref: HashMap::with_capacity(items.len()),
            by_name: HashMap::with_capacity(items.len()),
            by_id: HashMap::with_capacity(items.len()),
        };
        for (i, item) in items.iter().enumerate() {
            if !item.game_ref.is_empty() {
                c.by_ref.entry(item.game_ref.clone()).or_insert(i);
            }
            c.by_name.entry(item.name.to_lowercase()).or_insert(i);
            c.by_id.insert(item.id.clone(), i);
        }
        c.items = items;
        c.by_ref.shrink_to_fit();
        c.by_name.shrink_to_fit();
        c.by_id.shrink_to_fit();
        c
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn by_ref(&self, game_ref: &str) -> Option<&MarketItem> {
        self.by_ref.get(game_ref).map(|&i| &self.items[i])
    }

    pub fn by_name(&self, name: &str) -> Option<&MarketItem> {
        let normal = name.is_ascii() && !name.bytes().any(|b| b.is_ascii_uppercase()) && name.trim().len() == name.len();
        let index = if normal { self.by_name.get(name) } else { self.by_name.get(&name.trim().to_lowercase()) };
        index.map(|&i| &self.items[i])
    }

    pub fn by_id(&self, id: &str) -> Option<&MarketItem> {
        self.by_id.get(id).map(|&i| &self.items[i])
    }

    /// The market item and subtype for something the game calls `unique_name` /
    /// `name`. Relics carry their refinement in the name ("Meso K9 Radiant"),
    /// and only the `Raw…RandomMod` rivens are the untouched, veiled ones.
    pub fn resolve(&self, unique_name: &str, name: &str) -> Option<(&MarketItem, Option<String>)> {
        if unique_name.contains("/Mods/Randomized/") {
            let leaf = unique_name.rsplit('/').next().unwrap_or("");
            if !leaf.starts_with("Raw") {
                return None;
            }
            return self.by_name(&format!("{} (Veiled)", name.trim())).map(|m| (m, Some("unrevealed".to_string())));
        }
        if let Some((relic, subtype)) = split_relic_name(name) {
            if let Some(m) = self.by_name(&relic) {
                return Some((m, Some(subtype.to_string())));
            }
        }
        self.by_ref(unique_name).or_else(|| self.by_name(name)).map(|m| (m, None))
    }

    /// The market item for a name as the in-game trade window prints it.
    pub fn resolve_trade_name(&self, name: &str) -> Option<(&MarketItem, Option<String>)> {
        if let Some((relic, subtype)) = split_relic_name(name) {
            if let Some(m) = self.by_name(&relic) {
                return Some((m, Some(subtype.to_string())));
            }
        }
        if let Some(m) = self.by_name(name) {
            let subtype = m.has_tag("relic").then(|| "intact".to_string());
            return Some((m, subtype));
        }
        if name.to_lowercase().ends_with("riven mod") {
            return self.by_name(&format!("{} (Veiled)", name.trim())).map(|m| (m, Some("unrevealed".to_string())));
        }
        let lower = name.trim().to_lowercase();
        let other = match lower.strip_suffix(" blueprint") {
            Some(base) => base.to_string(),
            None => format!("{lower} blueprint"),
        };
        self.by_name(&other).map(|m| (m, None))
    }
}

/// "Meso K9 Radiant" → ("Meso K9 Relic", "radiant").
fn split_relic_name(name: &str) -> Option<(String, &'static str)> {
    let name = name.trim();
    let (base, last) = name.rsplit_once(' ')?;
    if !["Lith ", "Meso ", "Neo ", "Axi ", "Requiem "].iter().any(|era| name.starts_with(era)) {
        return None;
    }
    let subtype = match last.trim_matches(|c| c == '[' || c == ']' || c == '(' || c == ')').to_lowercase().as_str() {
        "intact" => "intact",
        "exceptional" => "exceptional",
        "flawless" => "flawless",
        "radiant" => "radiant",
        _ => return None,
    };
    let base = base.trim_end().trim_end_matches(" Relic");
    Some((format!("{base} Relic"), subtype))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(slug: &str, name: &str, game_ref: &str, tags: &[&str]) -> MarketItem {
        MarketItem {
            id: format!("id-{slug}"), slug: slug.into(), name: name.into(), game_ref: game_ref.into(),
            tags: tags.iter().map(|t| t.to_string()).collect(), ..Default::default()
        }
    }

    fn catalog() -> Catalog {
        Catalog::from_items(vec![
            item("meso_k9_relic", "Meso K9 Relic", "/L/K9", &["relic"]),
            item("pistol_riven_mod_veiled", "Pistol Riven Mod (Veiled)", "/L/Mods/Randomized/LotusPistolRandomModRare", &["mod"]),
            item("ash_prime_systems_blueprint", "Ash Prime Systems Blueprint", "/L/AshSystems", &["prime"]),
        ])
    }

    #[test]
    fn relic_refinement_comes_from_the_name() {
        let c = catalog();
        let (m, sub) = c.resolve("/L/T2Gold", "Meso K9 Flawless").unwrap();
        assert_eq!((m.slug.as_str(), sub.as_deref()), ("meso_k9_relic", Some("flawless")));
        let (_, sub) = c.resolve_trade_name("Meso K9 Relic [RADIANT]").unwrap();
        assert_eq!(sub.as_deref(), Some("radiant"));
        let (_, sub) = c.resolve_trade_name("Meso K9 Relic").unwrap();
        assert_eq!(sub.as_deref(), Some("intact"));
    }

    #[test]
    fn names_are_found_as_written_and_after_normalizing() {
        let c = catalog();
        let slug = |name: &str| c.by_name(name).map(|m| m.slug.clone());
        let relic = Some("meso_k9_relic".to_string());
        // Already lower case and trimmed: looked up as is.
        assert_eq!(slug("meso k9 relic"), relic);
        for name in ["Meso K9 Relic", "  meso k9 relic ", "MESO K9 RELIC\n"] {
            assert_eq!(slug(name), relic, "{name:?}");
        }
        assert_eq!(slug("meso k9"), None);
        assert_eq!(slug("méso k9 relic"), None);
    }

    #[test]
    fn only_raw_rivens_count_as_veiled() {
        let c = catalog();
        let (m, sub) = c.resolve("/L/Mods/Randomized/RawPistolRandomMod", "Pistol Riven Mod").unwrap();
        assert_eq!((m.slug.as_str(), sub.as_deref()), ("pistol_riven_mod_veiled", Some("unrevealed")));
        // A riven whose challenge is already showing, or that is rolled, is never sold as veiled.
        assert!(c.resolve("/L/Mods/Randomized/LotusPistolRandomModRare", "Pistol Riven Mod").is_none());
    }

    #[test]
    fn trade_names_tolerate_a_missing_blueprint_suffix() {
        assert!(catalog().resolve_trade_name("Ash Prime Systems").is_some());
        assert!(catalog().resolve_trade_name("Nothing Like It").is_none());
    }
}
