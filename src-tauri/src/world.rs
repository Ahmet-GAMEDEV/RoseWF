//! The live void fissures and open-world cycles, from the public WarframeStat API.
//!
//! Kept apart from the market report: this is out of date within minutes, the
//! report only after hours. `src/intel/fissureMatch.ts` mirrors the types.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::paths;
use crate::wfm::Wfm;

const WORLD_TTL: Duration = Duration::from_secs(120);
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const API: &str = "https://api.warframestat.us/pc";
const STALE_NOTE: &str = "Canlı dünya durumu güncellenemedi, son kayıt gösteriliyor";

/// Id, name and endpoint.
const CYCLES: [(&str, &str, &str); 4] = [
    ("cetus", "Cetus / Eidolon", "cetusCycle"),
    ("vallis", "Orb Vallis", "vallisCycle"),
    ("cambion", "Cambion Drift", "cambionCycle"),
    ("zariman", "Zariman", "zarimanCycle"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveFissure {
    pub id: String,
    pub node: String,
    pub mission_type: String,
    pub tier: String,
    pub tier_num: u8,
    pub enemy: String,
    pub expiry: Option<String>,
    /// Steel Path.
    pub is_hard: bool,
    /// Railjack Void Storm.
    pub is_storm: bool,
    pub est_minutes: f64,
    /// "fast" | "medium" | "slow"
    pub speed_tag: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldCycle {
    pub id: String,
    pub name: String,
    pub state: String,
    /// The state in Turkish.
    pub state_label: String,
    /// The state worth playing for: night on Cetus, when the Eidolons are out.
    pub is_bonus: bool,
    pub expiry: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveWorldState {
    /// ISO 8601, UTC.
    pub fetched_at: String,
    pub fissures: Vec<LiveFissure>,
    pub cycles: Vec<WorldCycle>,
    pub notes: Vec<String>,
}

// ─── Parsing ──────────────────────────────────────────────────────────────────

/// Every field is optional, so that one the API leaves out costs nothing else.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFissure {
    id: Option<String>,
    node: Option<String>,
    mission_type: Option<String>,
    tier: Option<String>,
    tier_num: Option<u8>,
    enemy: Option<String>,
    expiry: Option<String>,
    expired: Option<bool>,
    is_hard: Option<bool>,
    is_storm: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCycle {
    state: Option<String>,
    expiry: Option<String>,
    is_day: Option<bool>,
    is_warm: Option<bool>,
    is_corpus: Option<bool>,
}

fn parse_time(iso: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(iso).ok().map(|t| t.with_timezone(&Utc))
}

/// A rough guess at one run, by a squad that knows the mission.
fn estimate_fissure_minutes(mission_type: &str, is_storm: bool) -> f64 {
    let minutes = match mission_type.trim().to_lowercase().as_str() {
        "capture" => 1.5,
        "disruption" => 2.5,
        // The game's own name for it is "Extermination".
        "exterminate" | "extermination" | "rescue" | "sabotage" | "excavation" | "skirmish" | "spy" => 3.0,
        "void cascade" | "void flood" | "void armageddon" | "alchemy" => 4.0,
        _ => 5.0,
    };
    if is_storm {
        minutes + 2.0
    } else {
        minutes
    }
}

fn speed_tag(minutes: f64) -> &'static str {
    if minutes <= 2.5 {
        "fast"
    } else if minutes <= 3.5 {
        "medium"
    } else {
        "slow"
    }
}

fn tier_number(tier: &str) -> u8 {
    match tier.to_lowercase().as_str() {
        "lith" => 1,
        "meso" => 2,
        "neo" => 3,
        "axi" => 4,
        "requiem" => 5,
        _ => 6,
    }
}

/// `None` for one that is over, or that lacks its node or tier.
fn live_fissure(raw: RawFissure, now: DateTime<Utc>) -> Option<LiveFissure> {
    let ends = raw.expiry.as_deref().and_then(parse_time);
    if raw.expired == Some(true) || ends.is_some_and(|t| t <= now) {
        return None;
    }
    let node = raw.node.filter(|n| !n.is_empty())?;
    let tier = raw.tier.filter(|t| !t.is_empty())?;
    let mission_type = raw.mission_type.unwrap_or_else(|| "Bilinmiyor".into());
    let (is_hard, is_storm) = (raw.is_hard.unwrap_or(false), raw.is_storm.unwrap_or(false));
    let est_minutes = estimate_fissure_minutes(&mission_type, is_storm);
    Some(LiveFissure {
        // The page keys its rows by it, so it has to tell them apart.
        id: raw.id.filter(|id| !id.is_empty()).unwrap_or_else(|| format!("{node}|{tier}|{is_hard}|{is_storm}")),
        tier_num: raw.tier_num.unwrap_or_else(|| tier_number(&tier)),
        node,
        mission_type,
        tier,
        enemy: raw.enemy.unwrap_or_default(),
        expiry: raw.expiry.filter(|_| ends.is_some()),
        is_hard,
        is_storm,
        est_minutes,
        speed_tag: speed_tag(est_minutes).into(),
    })
}

/// The fissures still open at `now`, the quickest first. One unreadable entry
/// is skipped; an error only when none can be read.
fn parse_fissures(bytes: &[u8], now: DateTime<Utc>) -> Result<Vec<LiveFissure>, String> {
    let entries: Vec<serde_json::Value> = serde_json::from_slice(bytes).map_err(|e| format!("Parse: {e}"))?;
    let total = entries.len();
    let raw: Vec<RawFissure> = entries.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
    if raw.is_empty() && total > 0 {
        return Err("Parse: no readable fissure".into());
    }
    let mut fissures: Vec<LiveFissure> = raw.into_iter().filter_map(|f| live_fissure(f, now)).collect();
    fissures.sort_by(|a, b| {
        a.est_minutes.total_cmp(&b.est_minutes).then(a.tier_num.cmp(&b.tier_num)).then_with(|| a.node.cmp(&b.node))
    });
    Ok(fissures)
}

/// An error for a state this cycle does not have.
fn parse_cycle(id: &str, name: &str, bytes: &[u8]) -> Result<WorldCycle, String> {
    let raw: RawCycle = serde_json::from_slice(bytes).map_err(|e| format!("Parse: {e}"))?;
    let pick = |flag: Option<bool>, yes: &str, no: &str| flag.map(|f| if f { yes } else { no }.to_string());
    let state = raw.state.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).or_else(|| match id {
        "cetus" => pick(raw.is_day, "day", "night"),
        "vallis" => pick(raw.is_warm, "warm", "cold"),
        "zariman" => pick(raw.is_corpus, "corpus", "grineer"),
        _ => None,
    });
    let state = state.ok_or("Parse: no cycle state")?;
    let state_label = match (id, state.as_str()) {
        ("cetus", "night") => "Gece · Eidolon",
        ("cetus", "day") => "Gündüz",
        ("vallis", "warm") => "Sıcak",
        ("vallis", "cold") => "Soğuk",
        ("cambion", "fass") => "Fass",
        ("cambion", "vome") => "Vome",
        ("zariman", "grineer") => "Grineer",
        ("zariman", "corpus") => "Corpus",
        _ => return Err(format!("Parse: unknown {id} state")),
    };
    Ok(WorldCycle {
        id: id.into(),
        name: name.into(),
        is_bonus: id == "cetus" && state == "night",
        state,
        state_label: state_label.into(),
        expiry: raw.expiry.filter(|e| parse_time(e).is_some()),
    })
}

// ─── Loading ──────────────────────────────────────────────────────────────────

static CACHE: Mutex<Option<(SystemTime, LiveWorldState)>> = Mutex::new(None);
/// Held during a download: a second caller waits and then finds it cached.
static LOADING: Mutex<()> = Mutex::new(());

/// The state and when it was fetched.
type Cached = Option<(SystemTime, LiveWorldState)>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lets go of the copy in memory; the one on disk stays.
pub(crate) fn clear_memory_cache() {
    *lock(&CACHE) = None;
}

/// The live state, at most [`WORLD_TTL`] old unless the API is unreachable.
/// Blocks on the network and disk: call it off the UI thread.
pub(crate) fn load(wfm: &Wfm, force_refresh: bool) -> Result<LiveWorldState, String> {
    let path = paths::data_dir().join("cache").join("world_live.json");
    let fetch = |endpoint: &str| wfm.get_bytes(&format!("{API}/{endpoint}"), HTTP_TIMEOUT);
    load_with(&CACHE, &path, force_refresh, SystemTime::now, fetch)
}

fn load_with(
    memory: &Mutex<Cached>,
    path: &Path,
    force_refresh: bool,
    now: impl Fn() -> SystemTime,
    fetch: impl Fn(&str) -> Result<Vec<u8>, String> + Sync,
) -> Result<LiveWorldState, String> {
    // A time in the future, after the clock was set back, is not fresh.
    let is_fresh = |at: SystemTime| now().duration_since(at).is_ok_and(|age| age < WORLD_TTL);
    let from_memory = || lock(memory).as_ref().filter(|(at, _)| is_fresh(*at)).map(|(_, world)| world.clone());
    if !force_refresh {
        // Before waiting for a download under way.
        if let Some(world) = from_memory() {
            return Ok(world);
        }
    }
    let _loading = lock(&LOADING);
    if !force_refresh {
        if let Some(world) = from_memory() {
            return Ok(world);
        }
        if let Some((at, world)) = read_stored(path).filter(|(at, _)| is_fresh(*at)) {
            // With its own age, so that the two caches do not add up.
            *lock(memory) = Some((at, world.clone()));
            return Ok(world);
        }
    }

    match fetch_world(&now, fetch) {
        Ok((at, world)) => {
            store(path, &world);
            *lock(memory) = Some((at, world.clone()));
            Ok(world)
        }
        Err(e) => {
            let last = lock(memory).clone().or_else(|| read_stored(path));
            let (_, mut world) = last.ok_or(e)?;
            let now = DateTime::<Utc>::from(now());
            world.fissures.retain(|f| !f.expiry.as_deref().and_then(parse_time).is_some_and(|t| t <= now));
            // Not cached: the next call tries the API again.
            world.notes.insert(0, STALE_NOTE.into());
            Ok(world)
        }
    }
}

/// All five endpoints at once, so that a dead API costs one timeout, not five.
/// What fails is left out with a note; an error only when everything fails.
fn fetch_world(
    now: impl Fn() -> SystemTime,
    fetch: impl Fn(&str) -> Result<Vec<u8>, String> + Sync,
) -> Result<(SystemTime, LiveWorldState), String> {
    let fetch = &fetch;
    let (fissures, cycles) = std::thread::scope(|scope| {
        let fissures = scope.spawn(move || fetch("fissures"));
        let cycles = CYCLES.map(|(_, _, endpoint)| scope.spawn(move || fetch(endpoint)));
        let crashed = |_| Err("Task: download thread panicked".to_string());
        (fissures.join().unwrap_or_else(crashed), cycles.map(|c| c.join().unwrap_or_else(crashed)))
    });

    let at = now();
    let mut world = LiveWorldState {
        fetched_at: DateTime::<Utc>::from(at).to_rfc3339_opts(SecondsFormat::Millis, true),
        fissures: Vec::new(),
        cycles: Vec::new(),
        notes: Vec::new(),
    };
    let mut first_error = None;
    let mut failed = |what: String, e: String| {
        tracing::warn!("{what} alınamadı: {e}");
        first_error.get_or_insert(e);
        world.notes.push(format!("{what} alınamadı"));
    };
    match fissures.and_then(|bytes| parse_fissures(&bytes, at.into())) {
        Ok(list) => world.fissures = list,
        Err(e) => failed("Fissure listesi".into(), e),
    }
    for ((id, name, _), bytes) in CYCLES.into_iter().zip(cycles) {
        match bytes.and_then(|bytes| parse_cycle(id, name, &bytes)) {
            Ok(cycle) => world.cycles.push(cycle),
            Err(e) => failed(format!("{name} döngüsü"), e),
        }
    }
    match first_error {
        Some(e) if world.notes.len() == CYCLES.len() + 1 => Err(format!("WarframeStat yanıt vermedi: {e}")),
        _ => Ok((at, world)),
    }
}

/// The stored state, whatever its age. Anything wrong with the file only means
/// that it is not used.
fn read_stored(path: &Path) -> Cached {
    let world: LiveWorldState = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some((parse_time(&world.fetched_at)?.into(), world))
}

fn store(path: &Path, world: &LiveWorldState) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let written = serde_json::to_vec(world).map_err(std::io::Error::from).and_then(|b| paths::atomic_write(path, &b));
    if let Err(e) = written {
        tracing::warn!("canlı dünya durumu önbelleğe yazılamadı: {e}");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use super::*;

    fn now() -> DateTime<Utc> {
        parse_time("2026-12-27T12:00:00.000Z").unwrap()
    }

    fn after(secs: u64) -> SystemTime {
        SystemTime::from(now()) + Duration::from_secs(secs)
    }

    fn raw(id: &str, mission: &str, tier: &str, tier_num: u8) -> serde_json::Value {
        json!({
            "id": id, "node": format!("{id} (Void)"), "missionType": mission, "tier": tier, "tierNum": tier_num,
            "enemy": "Orokin", "activation": "2026-12-27T11:00:00.000Z", "expiry": "2026-12-27T12:30:00.000Z",
            "expired": false, "isHard": false, "isStorm": false,
        })
    }

    fn with(mut object: serde_json::Value, key: &str, value: serde_json::Value) -> serde_json::Value {
        object[key] = value;
        object
    }

    fn parse(fissures: &[serde_json::Value]) -> Vec<LiveFissure> {
        parse_fissures(&serde_json::to_vec(fissures).unwrap(), now()).unwrap()
    }

    #[test]
    fn fissures_that_are_over_are_left_out() {
        let open = raw("open", "Capture", "Lith", 1);
        let left = parse(&[
            open.clone(),
            with(open.clone(), "expired", json!(true)),
            with(open.clone(), "expiry", json!("2026-12-27T11:59:59.000Z")),
            with(open.clone(), "expiry", json!("2026-12-27T12:00:00.000Z")),
            // Without an end, only the flag can say that it is over.
            with(raw("without end", "Capture", "Lith", 1), "expiry", json!(null)),
        ]);
        let ids: Vec<_> = left.iter().map(|f| (f.id.as_str(), f.expiry.as_deref())).collect();
        assert_eq!(ids, [("open", Some("2026-12-27T12:30:00.000Z")), ("without end", None)]);
    }

    #[test]
    fn fissures_carry_their_kind_and_speed() {
        let found = parse(&[
            raw("a", "Capture", "Lith", 1),
            raw("b", "Exterminate", "Meso", 2),
            with(raw("c", "Survival", "Axi", 4), "isHard", json!(true)),
            with(raw("d", "Capture", "Neo", 3), "isStorm", json!(true)),
        ]);
        let rows: Vec<_> =
            found.iter().map(|f| (f.id.as_str(), f.est_minutes, f.speed_tag.as_str(), f.is_hard, f.is_storm)).collect();
        let expected = [
            ("a", 1.5, "fast", false, false),
            ("b", 3.0, "medium", false, false),
            ("d", 3.5, "medium", false, true),
            ("c", 5.0, "slow", true, false),
        ];
        assert_eq!(rows, expected);
    }

    #[test]
    fn minutes_follow_the_mission() {
        let groups: [(f64, &[&str]); 5] = [
            (1.5, &["Capture", "capture"]),
            (2.5, &["Disruption"]),
            (3.0, &["Exterminate", "Extermination", "Rescue", "Sabotage", "Excavation", "Skirmish", "Spy"]),
            (4.0, &["Void Cascade", "Void Flood", "Void Armageddon", "Alchemy"]),
            (5.0, &["Survival", "Defense", "Interception", "Mobile Defense", "Hijack", "Defection", "Yeni Görev", ""]),
        ];
        for (minutes, missions) in groups {
            for mission in missions {
                assert_eq!(estimate_fissure_minutes(mission, false), minutes, "{mission}");
                assert_eq!(estimate_fissure_minutes(mission, true), minutes + 2.0, "{mission}");
            }
        }
        assert_eq!([2.5, 2.6, 3.5, 3.6].map(speed_tag), ["fast", "medium", "medium", "slow"]);
    }

    #[test]
    fn fissures_are_sorted_by_minutes_then_tier_then_node() {
        let found = parse(&[
            raw("z", "Capture", "Meso", 2),
            raw("b", "Capture", "Lith", 1),
            raw("s", "Survival", "Lith", 1),
            raw("a", "Capture", "Lith", 1),
        ]);
        assert_eq!(found.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["a", "b", "z", "s"]);
    }

    #[test]
    fn missing_fields_do_not_cost_the_other_fissures() {
        let nameless = json!({ "node": "Hepit (Void)", "tier": "Axi", "missionType": null });
        let found = parse(&[nameless, json!({ "tier": "Axi" }), json!("bozuk")]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].tier_num), ("Hepit (Void)|Axi|false|false", 4));

        assert_eq!(parse_fissures(b"[]", now()), Ok(vec![]));
        assert!(parse_fissures(b"[1, 2]", now()).is_err());
        assert!(parse_fissures(br#"{"error":"down"}"#, now()).is_err());
    }

    #[test]
    fn cycles_are_labelled_and_fall_back_to_their_flags() {
        for (id, body, state, label, bonus) in [
            ("cetus", json!({ "state": "night", "isDay": false }), "night", "Gece · Eidolon", true),
            ("cetus", json!({ "state": "day" }), "day", "Gündüz", false),
            ("cetus", json!({ "isDay": false }), "night", "Gece · Eidolon", true),
            ("vallis", json!({ "state": "warm" }), "warm", "Sıcak", false),
            ("vallis", json!({ "state": "cold" }), "cold", "Soğuk", false),
            ("vallis", json!({ "isWarm": true }), "warm", "Sıcak", false),
            ("vallis", json!({ "state": null, "isWarm": false }), "cold", "Soğuk", false),
            ("cambion", json!({ "state": "fass" }), "fass", "Fass", false),
            ("cambion", json!({ "state": "Vome" }), "vome", "Vome", false),
            ("zariman", json!({ "state": "grineer" }), "grineer", "Grineer", false),
            ("zariman", json!({ "state": "corpus" }), "corpus", "Corpus", false),
            ("zariman", json!({ "state": "", "isCorpus": true }), "corpus", "Corpus", false),
            ("zariman", json!({ "isCorpus": false }), "grineer", "Grineer", false),
        ] {
            let body = with(body, "expiry", json!("2026-12-27T12:30:00.000Z"));
            let cycle = parse_cycle(id, "Ad", &serde_json::to_vec(&body).unwrap()).unwrap();
            assert_eq!((cycle.id.as_str(), cycle.name.as_str()), (id, "Ad"));
            assert_eq!((cycle.state.as_str(), cycle.state_label.as_str(), cycle.is_bonus), (state, label, bonus), "{body}");
            assert_eq!(cycle.expiry.as_deref(), Some("2026-12-27T12:30:00.000Z"));
        }
        let unreadable =
            [("cetus", "{}"), ("cambion", r#"{"isWarm":true}"#), ("vallis", r#"{"state":"night"}"#), ("cetus", "<html>")];
        for (id, body) in unreadable {
            assert!(parse_cycle(id, "Ad", body.as_bytes()).is_err(), "{id} {body}");
        }
    }

    const ENDPOINTS: [&str; 5] = ["fissures", "cetusCycle", "vallisCycle", "cambionCycle", "zarimanCycle"];

    /// A stand-in API that counts its requests; `down` lists what fails.
    struct Api {
        requests: AtomicUsize,
        down: Vec<&'static str>,
    }

    impl Api {
        fn new(down: &[&'static str]) -> Self {
            Self { requests: AtomicUsize::new(0), down: down.to_vec() }
        }

        fn get(&self, endpoint: &str) -> Result<Vec<u8>, String> {
            self.requests.fetch_add(1, Ordering::Relaxed);
            if self.down.contains(&endpoint) {
                return Err("HTTP 503: ".into());
            }
            let body = match endpoint {
                "fissures" => json!([raw("a", "Capture", "Lith", 1)]),
                "cetusCycle" => json!({ "state": "night", "expiry": "2026-12-27T12:30:00.000Z" }),
                "vallisCycle" => json!({ "state": "cold" }),
                "cambionCycle" => json!({ "state": "fass" }),
                "zarimanCycle" => json!({ "state": "corpus" }),
                other => return Err(format!("HTTP 404: {other}")),
            };
            Ok(serde_json::to_vec(&body).unwrap())
        }

        fn load(&self, memory: &Mutex<Cached>, path: &Path, force: bool, at: SystemTime) -> Result<LiveWorldState, String> {
            load_with(memory, path, force, || at, |endpoint| self.get(endpoint))
        }

        fn requests(&self) -> usize {
            self.requests.load(Ordering::Relaxed)
        }
    }

    /// A directory of its own, and the file in a `cache` that does not exist yet.
    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("fft-world-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("cache").join("world_live.json");
        (dir, path)
    }

    #[test]
    fn a_fresh_state_costs_no_request() {
        let (dir, path) = scratch("fresh");
        let (api, memory) = (Api::new(&[]), Mutex::new(None));
        let first = api.load(&memory, &path, false, after(0)).unwrap();
        assert_eq!((api.requests(), first.fissures.len(), first.cycles.len()), (5, 1, 4));
        assert!(first.notes.is_empty());

        // From memory: the file is gone.
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(api.load(&memory, &path, false, after(119)).unwrap(), first);
        // From disk, as after a restart or a trim; it keeps its age.
        std::fs::write(&path, bytes).unwrap();
        *lock(&memory) = None;
        assert_eq!(api.load(&memory, &path, false, after(100)).unwrap(), first);
        assert_eq!(lock(&memory).as_ref().unwrap().0, after(0));
        assert_eq!(api.requests(), 5);

        assert_ne!(api.load(&memory, &path, false, after(120)).unwrap().fetched_at, first.fetched_at);
        assert_eq!(api.requests(), 10);
        api.load(&memory, &path, true, after(121)).unwrap();
        assert_eq!(api.requests(), 15);
        // The clock was set back.
        api.load(&memory, &path, false, after(0)).unwrap();
        assert_eq!(api.requests(), 20);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_fails_is_noted_and_the_rest_is_kept() {
        let (dir, path) = scratch("partial");
        let world = Api::new(&["fissures", "vallisCycle"]).load(&Mutex::new(None), &path, false, after(0)).unwrap();
        assert!(world.fissures.is_empty());
        assert_eq!(world.cycles.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["cetus", "cambion", "zariman"]);
        assert_eq!(world.notes, ["Fissure listesi alınamadı", "Orb Vallis döngüsü alınamadı"]);

        let world = Api::new(&ENDPOINTS[1..]).load(&Mutex::new(None), &path, true, after(0)).unwrap();
        assert_eq!((world.fissures.len(), world.cycles.len(), world.notes.len()), (1, 0, 4));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn when_all_fails_the_last_state_is_shown_without_what_is_over() {
        let (dir, path) = scratch("down");
        let (up, down, memory) = (Api::new(&[]), Api::new(&ENDPOINTS), Mutex::new(None));
        let error = down.load(&memory, &path, false, after(0)).unwrap_err();
        assert!(error.contains("HTTP 503"), "{error}");

        let last = up.load(&memory, &path, false, after(0)).unwrap();
        let noted = LiveWorldState { notes: vec![STALE_NOTE.into()], ..last.clone() };
        assert_eq!(down.load(&memory, &path, true, after(60)).unwrap(), noted);
        // From disk; the note is not stored, and every call tries again.
        let trimmed = Mutex::new(None);
        for _ in 0..2 {
            assert_eq!(down.load(&trimmed, &path, false, after(600)).unwrap(), noted);
        }
        assert_eq!(down.requests(), 20);
        assert_eq!(read_stored(&path).unwrap().1, last);
        // The fissure ended half an hour in.
        assert!(down.load(&trimmed, &path, false, after(1800)).unwrap().fissures.is_empty());

        std::fs::write(&path, "{").unwrap();
        assert!(down.load(&trimmed, &path, false, after(60)).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The field names `src/intel/fissureMatch.ts` reads.
    #[test]
    fn the_json_matches_the_page() {
        let (dir, path) = scratch("schema");
        let world = Api::new(&[]).load(&Mutex::new(None), &path, false, after(0)).unwrap();
        let mut page = serde_json::to_value(&world).unwrap();
        page["cycles"].as_array_mut().unwrap().truncate(2);
        let expected = json!({
            "fetched_at": "2026-12-27T12:00:00.000Z",
            "fissures": [{
                "id": "a", "node": "a (Void)", "mission_type": "Capture", "tier": "Lith", "tier_num": 1, "enemy": "Orokin",
                "expiry": "2026-12-27T12:30:00.000Z", "is_hard": false, "is_storm": false, "est_minutes": 1.5, "speed_tag": "fast",
            }],
            "cycles": [
                {
                    "id": "cetus", "name": "Cetus / Eidolon", "state": "night", "state_label": "Gece · Eidolon",
                    "is_bonus": true, "expiry": "2026-12-27T12:30:00.000Z",
                },
                {
                    "id": "vallis", "name": "Orb Vallis", "state": "cold", "state_label": "Soğuk",
                    "is_bonus": false, "expiry": null,
                },
            ],
            "notes": [],
        });
        assert_eq!(page, expected);
        assert_eq!(read_stored(&path), Some((after(0), world)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
