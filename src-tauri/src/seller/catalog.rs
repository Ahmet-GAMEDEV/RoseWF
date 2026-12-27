//! warframe.market's item list, indexed for lookups from the game side.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;

use serde::de::{DeserializeOwned, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};

/// The only tags anything asks about, one bit each.
const TAGS: [&str; 8] = ["set", "prime", "mod", "arcane_enhancement", "relic", "requiem", "fish", "imprint"];

/// An item's tags, reduced to the ones in [`TAGS`]; all others are dropped. A
/// new tag has to be added there before [`MarketItem::has_tag`] can find it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemTags(u8);

impl ItemTags {
    fn bit(tag: &str) -> u8 {
        TAGS.iter().position(|t| *t == tag).map_or(0, |i| 1 << i)
    }

    pub fn contains(self, tag: &str) -> bool {
        self.0 & Self::bit(tag) != 0
    }
}

impl<S: AsRef<str>> FromIterator<S> for ItemTags {
    fn from_iter<I: IntoIterator<Item = S>>(tags: I) -> Self {
        Self(tags.into_iter().fold(0, |bits, t| bits | Self::bit(t.as_ref())))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarketItem {
    pub id: String,
    pub slug: String,
    pub game_ref: String,
    pub name: String,
    pub tags: ItemTags,
    pub max_rank: Option<u32>,
    /// Comes in variants (refinement, size, …) that each trade on their own.
    pub has_subtypes: bool,
    pub bulk: bool,
    pub ducats: Option<u32>,
    /// Ayatan sculptures need star counts we do not know.
    pub has_stars: bool,
}

impl MarketItem {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }
}

/// A field of an unexpected type reads as missing instead of failing the file.
pub(crate) fn lenient<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Maybe<T> {
        Is(T),
        Other(IgnoredAny),
    }
    Ok(match Maybe::<T>::deserialize(d)? {
        Maybe::Is(value) => Some(value),
        Maybe::Other(_) => None,
    })
}

/// Read an item list, either bare or wrapped as `{"data": [...]}`. Each element
/// is converted as it is read, so no tree of the whole file is ever built.
pub(crate) fn parse_item_list<R: DeserializeOwned, T>(bytes: &[u8], convert: fn(R) -> Option<T>) -> Result<Vec<T>, String> {
    struct List<R, T>(fn(R) -> Option<T>, PhantomData<R>);

    impl<'de, R: Deserialize<'de>, T> DeserializeSeed<'de> for List<R, T> {
        type Value = Vec<T>;
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Vec<T>, D::Error> {
            d.deserialize_any(self)
        }
    }

    impl<'de, R: Deserialize<'de>, T> Visitor<'de> for List<R, T> {
        type Value = Vec<T>;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an item list")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut out = Vec::new();
            while let Some(raw) = seq.next_element::<Option<R>>()? {
                out.extend(raw.and_then(self.0));
            }
            out.shrink_to_fit();
            Ok(out)
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Vec<T>, A::Error> {
            let mut out = Vec::new();
            while let Some(key) = map.next_key::<Cow<str>>()? {
                if key == "data" {
                    out = map.next_value_seed(List(self.0, PhantomData))?;
                } else {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            Ok(out)
        }

        /// `"data": null`.
        fn visit_unit<E>(self) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }
    }

    let mut d = serde_json::Deserializer::from_slice(bytes);
    let list = List(convert, PhantomData).deserialize(&mut d).map_err(|e| e.to_string())?;
    d.end().map_err(|e| e.to_string())?;
    Ok(list)
}

/// One element of `GET /v2/items`, only the parts we keep.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    #[serde(default, deserialize_with = "lenient")]
    id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    slug: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    game_ref: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    i18n: Option<RawI18n>,
    #[serde(default, deserialize_with = "lenient")]
    tags: Option<RawTags>,
    #[serde(default, deserialize_with = "lenient")]
    max_rank: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    subtypes: Option<Vec<IgnoredAny>>,
    #[serde(default, deserialize_with = "lenient")]
    bulk_tradable: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    ducats: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    max_amber_stars: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    max_cyan_stars: Option<u64>,
}

#[derive(Deserialize)]
struct RawI18n {
    en: Option<RawName>,
}

#[derive(Deserialize)]
struct RawName {
    #[serde(default, deserialize_with = "lenient")]
    name: Option<String>,
}

/// The tag array folded into bits while reading, without keeping the strings.
struct RawTags(ItemTags);

impl<'de> Deserialize<'de> for RawTags {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Tags;
        impl<'de> Visitor<'de> for Tags {
            type Value = RawTags;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of tags")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<RawTags, A::Error> {
                #[derive(Deserialize)]
                #[serde(untagged)]
                enum Tag<'a> {
                    #[serde(borrow)]
                    Str(Cow<'a, str>),
                    Other(IgnoredAny),
                }
                let mut bits = 0;
                while let Some(tag) = seq.next_element::<Tag<'de>>()? {
                    if let Tag::Str(s) = tag {
                        bits |= ItemTags::bit(&s);
                    }
                }
                Ok(RawTags(ItemTags(bits)))
            }
        }
        d.deserialize_seq(Tags)
    }
}

impl RawItem {
    fn into_item(self) -> Option<MarketItem> {
        let mut name = self.i18n?.en?.name?;
        if name.trim().len() != name.len() {
            name = name.trim().to_string();
        }
        Some(MarketItem {
            id: self.id?,
            slug: self.slug?,
            game_ref: self.game_ref.unwrap_or_default(),
            name,
            tags: self.tags.map(|t| t.0).unwrap_or_default(),
            max_rank: self.max_rank.map(|r| r as u32),
            has_subtypes: self.subtypes.is_some_and(|s| !s.is_empty()),
            bulk: self.bulk_tradable.unwrap_or(false),
            ducats: self.ducats.map(|d| d as u32),
            has_stars: self.max_amber_stars.is_some() || self.max_cyan_stars.is_some(),
        })
    }
}

#[derive(Default)]
pub struct Catalog {
    items: Vec<MarketItem>,
    by_ref: HashMap<Box<str>, usize>,
    by_name: HashMap<Box<str>, usize>,
    by_id: HashMap<Box<str>, usize>,
}

impl Catalog {
    /// Parse `GET /v2/items`: the whole response or just its `data` array.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        parse_item_list(bytes, RawItem::into_item).map(Self::from_items)
    }

    pub fn from_items(mut items: Vec<MarketItem>) -> Self {
        // The catalog lives for a day: size for the items, then give back the rest.
        items.shrink_to_fit();
        for item in &mut items {
            for text in [&mut item.id, &mut item.slug, &mut item.game_ref, &mut item.name] {
                text.shrink_to_fit();
            }
        }
        let mut c = Catalog {
            items: Vec::new(),
            by_ref: HashMap::with_capacity(items.len()),
            by_name: HashMap::with_capacity(items.len()),
            by_id: HashMap::with_capacity(items.len()),
        };
        for (i, item) in items.iter().enumerate() {
            if !item.game_ref.is_empty() {
                c.by_ref.entry(item.game_ref.as_str().into()).or_insert(i);
            }
            c.by_name.entry(item.name.to_lowercase().into_boxed_str()).or_insert(i);
            c.by_id.insert(item.id.as_str().into(), i);
        }
        c.items = items;
        c.by_ref.shrink_to_fit();
        c.by_name.shrink_to_fit();
        c.by_id.shrink_to_fit();
        c
    }

    /// Every item, in the order of the list.
    pub fn items(&self) -> &[MarketItem] {
        &self.items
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
        let index = if normal { self.by_name.get(name) } else { self.by_name.get(name.trim().to_lowercase().as_str()) };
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
pub(super) fn split_relic_name(name: &str) -> Option<(String, &'static str)> {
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
            tags: tags.iter().collect(), ..Default::default()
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

    const LIST: &str = r#"[
        {"id":"a","slug":"ash_set","gameRef":"/L/Ash","tags":["prime","set","warframe",7],"ducats":45,
         "i18n":{"en":{"name":" Ash Prime Set ","thumb":"x.png"}},"unknown":{"deep":[1,2]}},
        {"id":"b","slug":"relic","i18n":{"en":{"name":"Meso K9 Relic"}},"tags":["relic"],
         "subtypes":["intact","radiant"],"bulkTradable":true,"maxRank":null},
        {"id":"c","slug":"ayatan","i18n":{"en":{"name":"Ayatan"}},"maxAmberStars":2,"maxRank":"5","subtypes":[],"tags":null},
        {"slug":"no_id","i18n":{"en":{"name":"No Id"}}},
        {"id":"d","slug":"numbered","i18n":{"en":{"name":5}}},
        null
    ]"#;

    #[test]
    fn the_item_list_is_read_bare_or_wrapped() {
        let wrapped = format!(r#"{{"apiVersion":"0.1","data":{LIST},"error":null}}"#);
        for text in [LIST, &wrapped] {
            let c = Catalog::from_bytes(text.as_bytes()).unwrap();
            assert_eq!(c.len(), 3);
            let set = c.by_ref("/L/Ash").unwrap();
            assert_eq!((set.name.as_str(), set.ducats), ("Ash Prime Set", Some(45)));
            assert!(set.has_tag("set") && set.has_tag("prime") && !set.has_tag("mod") && !set.has_subtypes);
            let relic = c.by_id("b").unwrap();
            assert!(relic.has_tag("relic") && relic.has_subtypes && relic.bulk && relic.max_rank.is_none());
            let ayatan = c.by_name("ayatan").unwrap();
            assert!(ayatan.has_stars && !ayatan.has_subtypes && ayatan.max_rank.is_none());
            assert_eq!(ayatan.tags, ItemTags::default());
        }
    }

    #[test]
    fn a_broken_item_list_is_an_error() {
        for text in ["", "<html>", "[{", "[] []", "5"] {
            assert!(Catalog::from_bytes(text.as_bytes()).is_err(), "{text:?}");
        }
        for text in [r#"{"data":null}"#, "{}", "[]"] {
            assert!(Catalog::from_bytes(text.as_bytes()).unwrap().is_empty(), "{text}");
        }
    }

    #[test]
    fn every_known_tag_has_its_own_bit() {
        for tag in TAGS {
            let only: ItemTags = [tag].into_iter().collect();
            for other in TAGS {
                assert_eq!(only.contains(other), tag == other, "{tag} {other}");
            }
        }
        assert!(!ItemTags::from_iter(TAGS).contains("weapon"));
        assert_eq!(std::mem::size_of::<ItemTags>(), 1);
        assert!(
            std::mem::size_of::<MarketItem>() <= 128,
            "MarketItem grew to {} bytes",
            std::mem::size_of::<MarketItem>()
        );
    }
}
