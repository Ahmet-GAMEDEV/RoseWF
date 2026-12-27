use super::*;
use crate::seller::planner::{Kind, Trend};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

fn now() -> DateTime<Utc> {
    "2026-12-25T12:00:00Z".parse().unwrap()
}

// ── A stand-in for warframe.market ───────────────────────────────────────────

#[derive(Default)]
struct Site {
    orders: Vec<Value>,
    /// "METHOD path" of every request, in order.
    calls: Vec<String>,
    token: &'static str,
    next_id: u32,
    refresh_fails: bool,
}

impl Site {
    fn answer(&mut self, method: &str, path: &str, token: &str, body: Value) -> (u16, Value) {
        self.calls.push(format!("{method} {path}"));
        if path == "/auth/refresh" {
            if self.refresh_fails {
                return (401, json!({ "error": "refresh token expired" }));
            }
            return (200, json!({ "data": { "accessToken": "new", "refreshToken": "refresh2" } }));
        }
        if token != format!("Bearer {}", self.token) {
            return (401, json!({ "error": "unauthorized" }));
        }
        let id = path.split('/').nth(3).unwrap_or("").to_string();
        let at = self.orders.iter().position(|o| o["id"] == id.as_str());
        match (method, path) {
            ("GET", "/v2/orders/my") => (200, json!({ "data": self.orders })),
            ("POST", "/v2/order") => {
                self.next_id += 1;
                let mut order = body;
                order["id"] = json!(format!("o{}", self.next_id));
                self.orders.push(order.clone());
                (200, json!({ "data": order }))
            }
            _ => {
                let Some(at) = at else { return (404, json!({ "error": "no such order" })) };
                match method {
                    "PATCH" => {
                        for field in ["platinum", "quantity", "visible"] {
                            self.orders[at][field] = body[field].clone();
                        }
                    }
                    "DELETE" => drop(self.orders.remove(at)),
                    _ => {
                        let left = self.orders[at]["quantity"].as_u64().unwrap() - body["quantity"].as_u64().unwrap();
                        self.orders[at]["quantity"] = json!(left);
                        if left == 0 {
                            self.orders.remove(at);
                        }
                    }
                }
                (200, json!({ "data": {} }))
            }
        }
    }
}

fn serve(site: Arc<Mutex<Site>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                lines.push(line.trim().to_string());
            }
            let Some(first) = lines.first() else { continue };
            let mut request = first.split(' ');
            let (method, path) = (request.next().unwrap(), request.next().unwrap());
            let header = |name: &str| {
                lines.iter().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string()))
            };
            let mut body = vec![0; header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let (status, answer) =
                site.lock().unwrap().answer(method, path, &header("authorization").unwrap_or_default(), body);
            let text = answer.to_string();
            let _ = write!(
                reader.get_mut(),
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            );
        }
    });
    address
}

struct Rig {
    engine: Arc<Engine>,
    site: Arc<Mutex<Site>>,
    catalog: Catalog,
    dir: PathBuf,
    /// Trade notices the engine sent, in order.
    notices: Arc<Mutex<Vec<String>>>,
}

impl Rig {
    /// An engine in live mode, logged in to a site that accepts `token`.
    fn new(name: &str, token: &'static str) -> Self {
        let dir = std::env::temp_dir().join(format!("trader-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let site = Arc::new(Mutex::new(Site { token, ..Default::default() }));
        let wfm = Arc::new(Wfm::for_test(serve(site.clone())));
        let notices = Arc::new(Mutex::new(Vec::new()));
        let seen = notices.clone();
        let engine = Engine::new(wfm, dir.clone(), Box::new(move |notice| {
            let text = match notice {
                Notice::Sale(s) => format!("sale {}", s.player),
                Notice::TradeCompleted { sale, auto_copy } => {
                    format!("trade {} {} {auto_copy} {}", sale.player, sale.platinum, sale.thank_you.unwrap_or_default())
                }
                _ => return,
            };
            seen.lock().unwrap().push(text);
        }));
        engine.set_mode(Mode::Live).unwrap();
        let item = |slug: &str, max_rank| MarketItem {
            id: format!("id-{slug}"), slug: slug.into(), name: slug.into(), game_ref: slug.into(), max_rank, ..Default::default()
        };
        let catalog = Catalog::from_items(vec![item("flow", Some(5)), item("part", None), item("mine", None)]);
        Self { engine, site, catalog, dir, notices }
    }
    /// What the site shows now, read the way a live cycle reads it.
    fn orders(&self) -> Vec<LiveOrder> {
        reconcile::parse_my_orders(&self.engine.authed(|w| w.my_orders()).unwrap(), &self.catalog)
    }
    fn apply(&self, sell: Vec<SellLine>) -> Result<(), String> {
        self.engine.apply(&plan(sell), &self.orders(), now())
    }
    /// (name, platinum, quantity) of every order on the site.
    fn listed(&self) -> Vec<(String, u64, u64)> {
        let site = self.site.lock().unwrap();
        let mut all: Vec<_> = site
            .orders
            .iter()
            .map(|o| (o["itemId"].as_str().unwrap()[3..].to_string(), o["platinum"].as_u64().unwrap(), o["quantity"].as_u64().unwrap()))
            .collect();
        all.sort();
        all
    }
    fn writes(&self) -> usize {
        self.site.lock().unwrap().calls.iter().filter(|c| !c.starts_with("GET")).count()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn line(slug: &str, rank: Option<u32>, price: u32, quantity: u32) -> SellLine {
    SellLine {
        key: listing_key(slug, rank, None), item_id: format!("id-{slug}"), slug: slug.into(), name: slug.into(), kind: Kind::Mod,
        rank, subtype: None, bulk: false, quantity, price, value: f64::from(price), weekly: 100.0, trend_pct: 0.0,
        trend: Trend::Stable, margin_note: None, reason: String::new(),
        buyer: None, score: 0.0,
    }
}

fn plan(sell: Vec<SellLine>) -> Plan {
    Plan {
        created_at: now(), inventory_at: now(), sell, waiting: vec![], ducats: vec![], kept: vec![], unknown: HashSet::new(), notes: vec![], near_sets: vec![], buy: vec![],
    }
}

fn row(name: &str, platinum: u64, quantity: u64) -> (String, u64, u64) {
    (name.into(), platinum, quantity)
}

// ── Live mode against that site ──────────────────────────────────────────────

#[test]
fn live_mode_opens_updates_and_removes_only_its_own_listings() {
    let rig = Rig::new("lifecycle", "old");
    rig.site.lock().unwrap().orders.push(
        json!({ "id": "user1", "type": "sell", "itemId": "id-mine", "platinum": 99, "quantity": 1, "visible": true }),
    );
    rig.apply(vec![line("flow", Some(0), 10, 3), line("part", None, 20, 1), line("mine", None, 5, 1)]).unwrap();
    assert_eq!(rig.listed(), vec![row("flow", 10, 3), row("mine", 99, 1), row("part", 20, 1)]);
    let sent = rig.site.lock().unwrap().orders.clone();
    let flow = sent.iter().find(|o| o["itemId"] == "id-flow").unwrap();
    assert_eq!((flow["type"].as_str(), flow["rank"].as_u64()), (Some("sell"), Some(0)));

    // The same plan again changes nothing.
    let before = rig.writes();
    rig.apply(vec![line("flow", Some(0), 10, 3), line("part", None, 20, 1)]).unwrap();
    assert_eq!(rig.writes(), before);

    // Price follows the plan; what is no longer planned goes; the user's stays.
    rig.apply(vec![line("flow", Some(0), 8, 2)]).unwrap();
    assert_eq!(rig.listed(), vec![row("flow", 8, 2), row("mine", 99, 1)]);

    // The listings it opened are still known after a restart.
    let store: Store = serde_json::from_slice(&std::fs::read(rig.dir.join(STATE_FILE)).unwrap()).unwrap();
    assert_eq!(store.managed.values().map(|m| (m.slug.as_str(), m.price, m.quantity)).collect::<Vec<_>>(), vec![("flow", 8, 2)]);

    rig.engine.on_clear();
    assert_eq!(rig.listed(), vec![row("mine", 99, 1)]);
}

#[test]
fn a_sale_closes_the_listing_and_a_sold_out_item_may_be_listed_again() {
    let rig = Rig::new("sale", "old");
    rig.apply(vec![line("flow", Some(0), 10, 3)]).unwrap();
    let sold = |n| [(listing_key("flow", Some(0), None), n)];
    rig.engine.close_sold(&sold(1), &rig.orders(), &HashMap::new()).unwrap();
    assert_eq!(rig.listed(), vec![row("flow", 10, 2)]);
    // Our own bookkeeping agrees, so the next cycle sees no manual edit.
    let before = rig.writes();
    rig.apply(vec![line("flow", Some(0), 10, 2)]).unwrap();
    assert_eq!(rig.writes(), before);

    rig.engine.close_sold(&sold(2), &rig.orders(), &HashMap::new()).unwrap();
    assert_eq!(rig.listed(), vec![]);
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    assert_eq!(rig.listed(), vec![row("flow", 10, 1)], "selling out is not the user deleting the listing");
}

#[test]
fn an_expired_token_is_renewed_and_a_dead_session_stops_the_seller() {
    let rig = Rig::new("token", "new");
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    assert_eq!(rig.listed().len(), 1);

    rig.site.lock().unwrap().token = "revoked";
    let failed = rig.engine.authed(|w| w.my_orders()).map(|_| ());
    rig.engine.finish_cycle(failed, Mode::Live);
    let state = rig.engine.snapshot();
    assert_eq!(state.mode, Mode::Stopped);
    assert!(state.error.unwrap().contains("Log in again"));
}

#[test]
fn nothing_is_written_once_stopped_or_from_an_old_inventory() {
    let rig = Rig::new("stopped", "old");
    let orders = rig.orders();
    rig.engine.set_mode(Mode::Stopped).unwrap();
    rig.engine.apply(&plan(vec![line("flow", Some(0), 10, 1)]), &orders, now()).unwrap();
    assert_eq!(rig.writes(), 0);

    rig.engine.set_mode(Mode::Live).unwrap();
    let old = Plan { inventory_at: now() - chrono::Duration::hours(30), ..plan(vec![line("flow", Some(0), 10, 1)]) };
    rig.engine.apply(&old, &orders, now()).unwrap();
    assert_eq!(rig.writes(), 0);
}

#[test]
fn a_second_copy_of_the_app_cannot_sell() {
    let rig = Rig::new("second", "old");
    let second = Engine::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())), rig.dir.clone(), Box::new(|_| {}));
    assert!(second.set_mode(Mode::Live).is_err());

    // Nor may it hide in the tray, even with the shared settings asking for it.
    rig.engine.set_config(Config { minimize_to_tray: true, ..Config::default() });
    let third = Engine::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())), rig.dir.clone(), Box::new(|_| {}));
    assert!(rig.engine.should_minimize_to_tray());
    assert!(!third.should_minimize_to_tray());
}

#[test]
fn log_line_ids_grow_and_stay_with_their_line() {
    let rig = Rig::new("log-ids", "old");
    rig.engine.log("info", "one");
    rig.engine.log("warn", "two");
    let before: Vec<(u64, String)> = rig.engine.snapshot().log.into_iter().map(|l| (l.id, l.text)).collect();
    assert!(before[0].0 > before[1].0, "newest first: {before:?}");

    // Enough lines to push old ones out of the list.
    for i in 0..LOG_LINES - 1 {
        rig.engine.log("info", format!("line {i}"));
    }
    let after = rig.engine.snapshot().log;
    assert!(after.windows(2).all(|w| w[0].id > w[1].id));
    let kept = after.last().unwrap();
    assert_eq!((kept.id, kept.text.as_str()), (before[0].0, "two"));
}

#[test]
fn log_buffers_give_memory_back_after_a_burst() {
    let rig = Rig::new("log-buffers", "old");
    let path = rig.dir.join("EE.log");
    std::fs::write(&path, "").unwrap();
    let mut reader = GameLogReader::new(LogTail::from_end(path.clone()));
    assert!(!rig.engine.read_game_log(&mut reader), "nothing new yet");

    let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    write!(file, "{}", "x".repeat(600 * 1024)).unwrap();
    assert!(rig.engine.read_game_log(&mut reader));
    assert!(reader.carry.capacity() >= 600 * 1024, "an unfinished line is kept whole");

    writeln!(file).unwrap();
    rig.engine.read_game_log(&mut reader);
    assert!(reader.carry.capacity() <= IDLE_LOG_BUFFER_BYTES, "carry {}", reader.carry.capacity());

    // A relaunch drops both buffers and their memory.
    reader.trade.reserve(600 * 1024);
    std::fs::write(&path, "new\n").unwrap();
    assert!(rig.engine.read_game_log(&mut reader));
    assert!(reader.trade.capacity() <= IDLE_LOG_BUFFER_BYTES, "trade {}", reader.trade.capacity());
}

#[test]
fn the_log_is_polled_slowly_only_while_the_game_is_quiet() {
    let secs = |running, since: Option<u64>| log_poll_interval(running, since.map(Duration::from_secs)).as_secs();
    assert_eq!(secs(false, None), 5);
    assert_eq!(secs(false, Some(61)), 5);
    assert_eq!(secs(false, Some(3)), 1, "a log being written means the game is up");
    assert_eq!(secs(true, None), 1);
}

#[test]
fn only_a_price_cut_is_remembered_as_a_reprice() {
    let rig = Rig::new("reprice", "old");
    let apply = |price: u32, quantity: u32, hours| {
        let when = now() + chrono::Duration::hours(hours);
        rig.engine.apply(&plan(vec![line("flow", Some(0), price, quantity)]), &rig.orders(), when).unwrap();
        assert_eq!(rig.listed(), vec![row("flow", price.into(), quantity.into())]);
        rig.engine.lock().store.managed.values().next().unwrap().repriced_at
    };
    let at = |hours| Some(now() + chrono::Duration::hours(hours));
    assert_eq!(apply(20, 1, 0), None, "a new listing was never repriced");
    assert_eq!(apply(20, 2, 1), None, "quantity only");
    assert_eq!(apply(25, 2, 2), None, "price rise");
    assert_eq!(apply(18, 2, 3), at(3), "price cut");
    assert_eq!(apply(18, 3, 4), at(3), "quantity only keeps the time");
    assert_eq!(apply(22, 3, 5), at(3), "price rise keeps the time");
    assert_eq!(apply(15, 1, 6), at(6), "the next cut moves it");

    // It survives a restart.
    let store = load_store(&rig.dir);
    assert_eq!(store.managed.values().next().unwrap().repriced_at, at(6));
}

#[test]
fn a_state_file_from_before_reprice_times_still_loads() {
    let old = r#"{ "key": "flow|0|", "name": "Flow", "slug": "flow", "price": 10, "quantity": 2,
                   "visible": true, "listedAt": "2026-12-20T12:00:00Z" }"#;
    let m: Managed = serde_json::from_str(old).unwrap();
    assert_eq!((m.price, m.quantity, m.repriced_at), (10, 2, None));
    let state = listed_state(&m, now());
    assert_eq!((state.hours, state.hours_since_reprice, state.current_price), (120.0, None, Some(10)));

    let cut = Managed { repriced_at: Some(now() - chrono::Duration::minutes(90)), ..m };
    assert_eq!(listed_state(&cut, now()).hours_since_reprice, Some(1.5));
}

// ── The game's log ───────────────────────────────────────────────────────────

#[test]
fn whispers_in_the_game_log_become_judged_offers() {
    let rig = Rig::new("log", "old");
    rig.engine.lock().plan = Some(Arc::new(plan(vec![line("flow", Some(0), 20, 1)])));
    let path = rig.dir.join("EE.log");
    std::fs::write(&path, "Net [Info]: IRC in: :Old!x@y PRIVMSG Me :Hi! I want to buy: \"flow (rank 0)\" for 1 platinum. (warframe.market)\n").unwrap();
    let mut reader = GameLogReader::new(LogTail::from_end(path.clone()));
    rig.engine.read_game_log(&mut reader);
    let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    // Written in two pieces, as the game may do.
    write!(file, "Net [Info]: IRC in: :Bob!x@y PRIVMSG Me :Hi! I want to buy: \"flow (ra").unwrap();
    rig.engine.read_game_log(&mut reader);
    writeln!(file, "nk 0)\" for 20 platinum. (warframe.market)").unwrap();
    rig.engine.read_game_log(&mut reader);
    let events: Vec<Event> = rig.engine.lock().events.drain(..).collect();
    for event in events {
        if let Event::Whisper(w) = event {
            rig.engine.on_whisper(w);
        }
    }
    let offers = rig.engine.snapshot().offers;
    assert_eq!(offers.len(), 1, "only what was written after the app started");
    assert!(offers[0].from == "Bob" && offers[0].accept);
}

#[test]
fn a_whisper_is_matched_by_rank_and_subtype() {
    let flow = line("flow", Some(0), 10, 1);
    assert!(is_about("Flow (rank 0)", &flow) && is_about("flow", &flow));
    assert!(!is_about("Flow (rank 5)", &flow), "a maxed copy is a different listing");
    assert!(!is_about("Flow State (rank 0)", &flow));
    let relic = SellLine { name: "Meso V20 Relic".into(), subtype: Some("intact".into()), ..line("meso", None, 20, 1) };
    assert!(is_about("Meso V20 Relic (intact)", &relic) && !is_about("Meso V20 Relic (radiant)", &relic));
    let riven = SellLine { name: "Pistol Riven Mod (Veiled)".into(), ..line("riven", None, 10, 1) };
    assert!(is_about("Pistol Riven Mod (Veiled)", &riven));
}

#[test]
fn an_offer_carries_the_trend_of_its_plan_line() {
    let rig = Rig::new("offer-trend", "old");
    let rising = SellLine { trend_pct: 18.5, trend: Trend::Rising, ..line("flow", Some(0), 40, 1) };
    let falling = SellLine { trend_pct: -14.0, trend: Trend::Falling, ..line("part", None, 20, 1) };
    {
        let mut inner = rig.engine.lock();
        inner.plan = Some(Arc::new(Plan { waiting: vec![falling], ..plan(vec![rising]) }));
        inner.store.managed.insert("o1".into(), open_listing("flow|0|", "flow", 50));
    }
    // Priced from the open listing, with the trend of the line behind it.
    let open = whisper(&rig, "flow (rank 0)", 50);
    assert_eq!((open.listed_price, open.trend_pct, open.trend), (Some(50), Some(18.5), Some(Trend::Rising)));
    let waiting = whisper(&rig, "part", 20);
    assert_eq!((waiting.trend_pct, waiting.trend), (Some(-14.0), Some(Trend::Falling)));
    let unknown = whisper(&rig, "other", 20);
    assert_eq!((unknown.trend_pct, unknown.trend), (None, None));
}

#[test]
fn alerts_are_on_by_default_and_for_old_settings_and_can_be_switched_off() {
    let defaults = Config::default();
    assert!(defaults.sound_alerts && defaults.flash_taskbar);
    let old: Config = serde_json::from_str(r#"{ "minPrice": 7 }"#).unwrap();
    assert!(old.sound_alerts && old.flash_taskbar);
    let off: Config = serde_json::from_str(r#"{ "soundAlerts": false, "flashTaskbar": false }"#).unwrap();
    assert!(!off.sound_alerts && !off.flash_taskbar);

    let rig = Rig::new("flash", "old");
    assert!(rig.engine.should_flash_taskbar());
    rig.engine.set_config(off.sanitized());
    assert!(!rig.engine.should_flash_taskbar());
}

// ── Controls ─────────────────────────────────────────────────────────────────

#[test]
fn an_offer_is_dismissed_by_id_even_after_newer_ones_arrive() {
    let rig = Rig::new("dismiss", "old");
    let whisper = |from: &str| {
        let line = format!("Net [Info]: IRC in: :{from}!x@y PRIVMSG Me :Hi! I want to buy: \"flow\" for 10 platinum. (warframe.market)");
        rig.engine.on_whisper(parse_wfm_whisper(&line));
    };
    let offers = || rig.engine.snapshot().offers.iter().map(|o| (o.id, o.from.clone())).collect::<Vec<_>>();
    whisper("Ann");
    whisper("Bob");
    assert_eq!(offers(), vec![(2, "Bob".into()), (1, "Ann".into())]);

    // Cat writes between the list being drawn and the click on Ann's offer.
    whisper("Cat");
    rig.engine.dismiss_offer(1);
    assert_eq!(offers(), vec![(3, "Cat".into()), (2, "Bob".into())]);

    // Dismissing twice does nothing, and an id is never handed out again.
    rig.engine.dismiss_offer(1);
    rig.engine.dismiss_offer(3);
    whisper("Dee");
    assert_eq!(offers(), vec![(4, "Dee".into()), (2, "Bob".into())]);
}

#[test]
fn only_a_manual_run_discards_the_cached_order_books() {
    let rig = Rig::new("refresh", "old");
    let mut market = LiveMarket::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())));
    market.cache_book("flow||", Default::default());

    // A timed cycle keeps them.
    rig.engine.begin_cycle(&mut market);
    assert_eq!(market.cached_books(), 1);

    rig.engine.run_now();
    {
        let inner = rig.engine.lock();
        assert!(inner.run_now && inner.refresh_books);
    }
    rig.engine.begin_cycle(&mut market);
    assert_eq!(market.cached_books(), 0);
    let inner = rig.engine.lock();
    assert!(!inner.run_now && !inner.refresh_books, "one press refreshes once");
}

#[test]
fn saved_settings_are_read_back_within_bounds() {
    let dir = std::env::temp_dir().join(format!("trader-test-{}-saved-config", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |text: &str| std::fs::write(dir.join(STATE_FILE), text).unwrap();

    assert_eq!(load_saved_config(&dir), Config::default(), "no file yet");

    write(r#"{ "config": { "minPrice": 12, "dailyTrades": 0, "locked": ["flow"] } }"#);
    let expected = Config { min_price: 12, daily_trades: 0, locked: vec!["flow".into()], ..Config::default() };
    assert_eq!(load_saved_config(&dir), expected);

    write(r#"{ "config": { "maxListings": 5000, "dailyTrades": 500, "cycleMinutes": 0 } }"#);
    let config = load_saved_config(&dir);
    assert_eq!((config.max_listings, config.daily_trades, config.cycle_minutes), (100, 100, 5));

    write("{ \"config\": ");
    assert_eq!(load_saved_config(&dir), Config::default(), "broken file");
    let _ = std::fs::remove_dir_all(&dir);
}

// ── System tray ──────────────────────────────────────────────────────────────

#[test]
fn closing_to_the_tray_follows_the_saved_setting() {
    let rig = Rig::new("tray", "old");
    assert!(!rig.engine.should_minimize_to_tray(), "off until asked for");

    rig.engine.set_config(Config { minimize_to_tray: true, ..Config::default() });
    assert!(rig.engine.should_minimize_to_tray());
    assert!(load_saved_config(&rig.dir).minimize_to_tray);

    rig.engine.set_config(Config::default());
    assert!(!rig.engine.should_minimize_to_tray());
}

#[test]
fn the_mode_is_readable_without_a_snapshot() {
    let rig = Rig::new("mode", "old");
    for mode in [Mode::Stopped, Mode::Trial, Mode::Live] {
        rig.engine.set_mode(mode).unwrap();
        assert_eq!(rig.engine.mode(), mode);
    }
}

// ── Whisper prices ───────────────────────────────────────────────────────────

fn open_listing(key: &str, name: &str, price: u32) -> Managed {
    Managed {
        key: key.into(), name: name.into(), slug: name.into(), price, quantity: 1, visible: true,
        listed_at: now(), repriced_at: None,
    }
}

fn whisper(rig: &Rig, item: &str, price: u32) -> Offer {
    let line = format!("Net [Info]: IRC in: :Bob!x@y PRIVMSG Me :Hi! I want to buy: \"{item}\" for {price} platinum. (warframe.market)");
    rig.engine.on_whisper(parse_wfm_whisper(&line));
    rig.engine.snapshot().offers[0].clone()
}

#[test]
fn a_whisper_is_judged_against_the_open_listing_not_the_plan() {
    let rig = Rig::new("managed-price", "old");
    {
        let mut inner = rig.engine.lock();
        inner.plan = Some(Arc::new(plan(vec![line("flow", Some(0), 40, 1)])));
        inner.store.managed.insert("o1".into(), open_listing("flow|0|", "flow", 50));
    }
    // 40p is the plan's price, but the buyer saw 50p: a hand-lowered whisper.
    let low = whisper(&rig, "flow (rank 0)", 40);
    assert_eq!((low.listed_price, low.market_value, low.diff_pct), (Some(50), Some(40.0), Some(-20)));
    assert!(!low.accept);
    assert_eq!(low.verdict, "WARNING: Below listed price! (listed: 50p, difference: -20%) — ask for 50p.");
    assert_eq!(low.reply, "/w Bob Hi! My listing is 50p, I can do 50p.");

    let exact = whisper(&rig, "flow (rank 0)", 50);
    assert!(exact.accept && exact.diff_pct == Some(0));
    assert_eq!(exact.verdict, "Exact listed price (50p) — accept.");

    let high = whisper(&rig, "flow (rank 0)", 55);
    assert!(high.accept && high.diff_pct == Some(10));
    assert_eq!(high.verdict, "+5p over listed price (50p) — accept now!");
}

#[test]
fn an_offer_near_the_price_must_also_be_near_the_value() {
    let judge = |price, value| judge_offer("Bob", "Flow", price, Some(50), value, now());
    let near = judge(45, Some(50.0));
    assert!(near.accept);
    assert_eq!(near.verdict, "Close to listed price (-10%, listed: 50p) — acceptable.");
    assert!(judge(45, None).accept);
    assert!(!judge(45, Some(60.0)).accept, "our listing is already far under the value");
    assert!(!judge(44, Some(40.0)).accept);
}

#[test]
fn open_listings_are_matched_by_rank_and_subtype() {
    let managed: HashMap<String, Managed> = [
        ("a", open_listing("flow|0|", "Flow", 10)),
        ("b", open_listing("flow|5|", "Flow", 90)),
        ("c", open_listing("meso||intact", "Meso V20 Relic", 8)),
        ("d", open_listing("meso||radiant", "Meso V20 Relic", 30)),
    ]
    .into_iter()
    .map(|(id, m)| (id.to_string(), m))
    .collect();
    let ask = |item| our_price(item, &managed, None).0;
    assert_eq!((ask("Flow (rank 0)"), ask("Flow (rank 5)"), ask("Flow (R5)")), (Some(10), Some(90), Some(90)));
    assert_eq!((ask("Meso V20 Relic (intact)"), ask("Meso V20 Relic (radiant)")), (Some(8), Some(30)));
    assert_eq!((ask("Flow (rank 3)"), ask("Flow State"), ask("Meso V20 Relic (flawless)")), (None, None, None));
}

#[test]
fn another_rank_is_not_priced_from_the_open_listing() {
    let rig = Rig::new("other-rank", "old");
    {
        let mut inner = rig.engine.lock();
        inner.plan = Some(Arc::new(plan(vec![line("flow", Some(5), 90, 1)])));
        inner.store.managed.insert("o1".into(), open_listing("flow|0|", "flow", 10));
    }
    assert_eq!(whisper(&rig, "flow (rank 5)", 90).listed_price, Some(90), "falls back to the plan");
    let unknown = whisper(&rig, "flow (rank 3)", 90);
    assert_eq!((unknown.listed_price, unknown.diff_pct, unknown.accept), (None, None, false));
}

// ── Small rules ──────────────────────────────────────────────────────────────

#[test]
fn offers_are_judged_against_our_price() {
    let judge = |price, ask| judge_offer("Bob", "Flow", price, ask, None, now());
    assert!(judge(30, Some(30)).accept);
    assert!(judge(27, Some(30)).accept);
    let low = judge(20, Some(30));
    assert!(!low.accept && low.reply == "/w Bob Hi! My listing is 30p, I can do 30p.");
    assert!(!judge(30, None).accept);
}

#[test]
fn a_sale_counts_until_the_inventory_catches_up() {
    let p = Pending { baseline: 5, sold: 2, at: now() };
    assert!(still_pending(&p, Some(5), now()));
    assert!(!still_pending(&p, Some(3), now()), "FrameForge has seen the sale");
    assert!(!still_pending(&p, Some(5), now() + chrono::Duration::hours(25)));
}

#[test]
fn the_trade_allowance_resets_at_midnight_utc() {
    let sale = |at: &str| Sale { at: at.parse().unwrap(), player: String::new(), items: vec![], platinum: 1, thank_you: None };
    let sales = [sale("2026-12-24T23:59:00Z"), sale("2026-12-25T00:01:00Z"), sale("2026-12-25T11:00:00Z")];
    assert_eq!(trades_on(&sales, now()), 2);
}

#[test]
fn traded_names_map_to_listing_keys() {
    let item = |slug: &str, name: &str, max_rank| MarketItem { slug: slug.into(), name: name.into(), max_rank, ..Default::default() };
    let c = Catalog::from_items(vec![item("flow", "Flow", Some(5)), item("a_bp", "A Prime Blueprint", None)]);
    assert_eq!(traded_key("Flow (R3)", &c).as_deref(), Some("flow|3|"));
    assert_eq!(traded_key("Flow", &c).as_deref(), Some("flow|0|"));
    assert_eq!(traded_key("A Prime", &c).as_deref(), Some("a_bp||"));
    assert_eq!(traded_key("Unheard Of", &c), None);
}

#[test]
fn traded_names_keep_relic_refinement_rank_and_suffix_apart() {
    let item = |slug: &str, name: &str, max_rank, tags: &[&str]| MarketItem {
        id: slug.into(), slug: slug.into(), name: name.into(), max_rank,
        tags: tags.iter().collect(), ..Default::default()
    };
    let c = Catalog::from_items(vec![
        item("meso_k9_relic", "Meso K9 Relic", None, &["relic"]),
        item("primed_flow", "Primed Flow", Some(10), &["mod"]),
        item("arcane_grace", "Arcane Grace", Some(5), &["arcane_enhancement"]),
        item("pistol_riven_mod_veiled", "Pistol Riven Mod (Veiled)", None, &["mod"]),
        item("ash_prime_systems_blueprint", "Ash Prime Systems Blueprint", None, &["prime"]),
        item("forma", "Forma", None, &[]),
    ]);
    let cases = [
        ("Meso K9 Relic", "meso_k9_relic||intact"),
        ("Meso K9 Intact", "meso_k9_relic||intact"),
        ("Meso K9 Relic [EXCEPTIONAL]", "meso_k9_relic||exceptional"),
        ("Meso K9 Relic [FLAWLESS]", "meso_k9_relic||flawless"),
        ("Meso K9 Relic [RADIANT]", "meso_k9_relic||radiant"),
        ("Meso K9 Radiant", "meso_k9_relic||radiant"),
        ("Primed Flow", "primed_flow|0|"),
        ("Primed Flow (R0)", "primed_flow|0|"),
        ("Primed Flow (R5)", "primed_flow|5|"),
        ("Primed Flow (R10)", "primed_flow|10|"),
        ("Arcane Grace (R5)", "arcane_grace|5|"),
        ("Pistol Riven Mod", "pistol_riven_mod_veiled||unrevealed"),
        ("Ash Prime Systems", "ash_prime_systems_blueprint||"),
        ("Ash Prime Systems Blueprint", "ash_prime_systems_blueprint||"),
        ("Forma Blueprint", "forma||"),
        // An item without ranks ignores one that was read.
        ("Forma (R3)", "forma||"),
    ];
    for (name, key) in cases {
        assert_eq!(traded_key(name, &c).as_deref(), Some(key), "{name}");
    }
    assert_eq!(traded_key("Rifle Riven Mod", &c), None);
}

#[test]
fn the_thank_you_whisper_is_built_from_the_template() {
    let build = build_thank_you_whisper;
    let default = Config::default().thank_you_message;
    assert_eq!(build("Bob", &default).as_deref(), Some("/w Bob Ty for the trade! Have a great day!"));
    assert_eq!(build(" Bob ", "Thanks {player}, bye {player}").as_deref(), Some("/w Bob Thanks Bob, bye Bob"));
    assert_eq!(build("Bob", "/w {player} o7").as_deref(), Some("/w Bob o7"));
    assert_eq!(build("Bob", "/W {player} o7").as_deref(), Some("/W Bob o7"));
    assert_eq!(build("Bob", "{player}").as_deref(), Some("/w Bob Bob"));
    assert_eq!(build("Bob", "Ty!\r\nBye\t\u{7}o7\u{2028}").as_deref(), Some("/w Bob Ty! Bye o7"));
    // Non-ASCII at the start must not be cut in the middle.
    assert_eq!(build("Bob", "éñ thanks").as_deref(), Some("/w Bob éñ thanks"));
    for (player, template) in [("", "Ty"), ("  ", "Ty"), ("Bob", ""), ("Bob", " \n ")] {
        assert_eq!(build(player, template), None, "{player:?} {template:?}");
    }
}

#[test]
fn a_sale_saved_before_thank_you_messages_still_loads() {
    let old = r#"{ "at": "2026-12-20T12:00:00Z", "player": "Bob", "items": ["Flow"], "platinum": 10 }"#;
    let sale: Sale = serde_json::from_str(old).unwrap();
    assert_eq!((sale.platinum, sale.thank_you.clone()), (10, None));
    let new = Sale { thank_you: Some("/w Bob ty".into()), ..sale };
    assert_eq!(serde_json::to_value(new).unwrap()["thankYou"], "/w Bob ty");
}

fn trade(kind: &str, offered: &[&str], offered_plat: i64, received_plat: i64) -> ParsedTrade {
    ParsedTrade {
        with_player: "Bob".into(), trade_type: kind.into(),
        offered_items: offered.iter().map(|n| (n.to_string(), 1)).collect(), offered_plat,
        received_items: vec![], received_plat, session_id: String::new(), timestamp: String::new(),
    }
}

/// A worker that never reaches the real site.
fn offline_worker() -> Worker {
    Worker {
        market: LiveMarket::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into()))),
        catalog: Some((Instant::now(), Arc::new(Catalog::default()))),
        game: GameData::default(),
        status: None,
        watch: Watch::default(),
    }
}

/// An offline worker holding all three kinds of memory a stopped seller gives up.
fn loaded_worker() -> Worker {
    let mut worker = offline_worker();
    worker.game.recipes.insert("part".into(), vec![]);
    worker.market.cache_book("part", Default::default());
    worker
}

#[test]
fn an_item_for_item_trade_counts_but_is_no_sale() {
    let rig = Rig::new("swap", "old");
    rig.engine.on_trade(&mut offline_worker(), trade("trade", &["Flow"], 0, 0), Mode::Trial);
    assert_eq!(rig.engine.snapshot().trades_today, 1);
    assert_eq!(*rig.notices.lock().unwrap(), ["trade Bob 0 false /w Bob Ty for the trade! Have a great day!"]);
}

#[test]
fn every_finished_trade_carries_the_saved_thank_you() {
    let rig = Rig::new("thanks", "old");
    rig.engine.set_config(Config { thank_you_message: "o7 {player}".into(), auto_copy_thank_you: true, ..Config::default() });
    let mut worker = offline_worker();
    rig.engine.on_trade(&mut worker, trade("sale", &[], 0, 15), Mode::Trial);
    rig.engine.on_trade(&mut worker, trade("purchase", &[], 20, 0), Mode::Trial);
    assert_eq!(*rig.notices.lock().unwrap(), ["sale Bob", "trade Bob 15 true /w Bob o7 Bob", "trade Bob -20 true /w Bob o7 Bob"]);
    assert_eq!(load_store(&rig.dir).sales[0].thank_you.as_deref(), Some("/w Bob o7 Bob"));

    // Switched off: the trade is still recorded, with nothing to copy.
    rig.engine.set_config(Config { thank_you_message: String::new(), ..Config::default() });
    rig.engine.on_trade(&mut worker, trade("purchase", &[], 5, 0), Mode::Trial);
    assert_eq!(rig.engine.snapshot().sales[0].thank_you, None);
}

#[test]
fn a_failed_refresh_reports_the_401_and_does_not_retry() {
    let rig = Rig::new("refresh-fails", "new");
    rig.site.lock().unwrap().refresh_fails = true;
    let error = rig.engine.authed(|w| w.my_orders()).map(|_| ()).unwrap_err();
    assert!(error.contains("HTTP 401"), "{error}");
    assert_eq!(rig.site.lock().unwrap().calls, ["GET /v2/orders/my", "POST /auth/refresh"]);
    rig.engine.finish_cycle(Err(error), Mode::Live);
    assert_eq!(rig.engine.snapshot().mode, Mode::Stopped);
}

// ── Versioned snapshots ──────────────────────────────────────────────────────

/// The new snapshot after a change, having checked that it is reported once.
fn changed(rig: &Rig, since: &mut u64, what: &str) -> Snapshot {
    let state = rig.engine.snapshot_if_changed(*since, None).unwrap_or_else(|| panic!("{what}: not reported"));
    assert!(state.version > *since, "{what}");
    *since = state.version;
    assert!(rig.engine.snapshot_if_changed(*since, None).is_none(), "{what}: reported twice");
    state
}

#[test]
fn an_unchanged_state_is_not_sent_again() {
    let rig = Rig::new("version", "old");
    let mut since = 0;
    changed(&rig, &mut since, "first poll");
    assert_eq!(rig.engine.snapshot().version, since, "reading changes nothing");
    rig.engine.run_now();
    rig.engine.dismiss_offer(99);
    assert!(rig.engine.snapshot_if_changed(since, None).is_none(), "nothing visible happened");

    rig.engine.set_mode(Mode::Trial).unwrap();
    assert_eq!(changed(&rig, &mut since, "mode").mode, Mode::Trial);
    rig.engine.set_config(Config { min_price: 9, ..Config::default() });
    assert_eq!(changed(&rig, &mut since, "config").config.min_price, 9);

    whisper(&rig, "flow", 10);
    let id = changed(&rig, &mut since, "offer").offers[0].id;
    rig.engine.dismiss_offer(id);
    assert!(changed(&rig, &mut since, "dismissed").offers.is_empty());

    let mut market = LiveMarket::new(Arc::new(Wfm::for_test("http://127.0.0.1:9".into())));
    rig.engine.begin_cycle(&mut market);
    assert!(changed(&rig, &mut since, "cycle start").busy);
    rig.engine.finish_cycle(Ok(()), Mode::Trial);
    assert!(!changed(&rig, &mut since, "cycle end").busy);

    rig.engine.set_mode(Mode::Live).unwrap();
    changed(&rig, &mut since, "live");
    rig.apply(vec![line("flow", Some(0), 10, 2)]).unwrap();
    assert_eq!(changed(&rig, &mut since, "listing opened").managed.len(), 1);
    rig.apply(vec![line("flow", Some(0), 8, 2)]).unwrap();
    assert_eq!(changed(&rig, &mut since, "listing updated").managed[0].price, 8);
    rig.engine.close_sold(&[(listing_key("flow", Some(0), None), 1)], &rig.orders(), &HashMap::new()).unwrap();
    assert_eq!(changed(&rig, &mut since, "listing sold").managed[0].quantity, 1);
    rig.engine.on_clear();
    assert!(changed(&rig, &mut since, "listings cleared").managed.is_empty());

    rig.engine.on_trade(&mut offline_worker(), trade("purchase", &[], 5, 0), Mode::Stopped);
    assert_eq!(changed(&rig, &mut since, "trade").sales.len(), 1);
}

#[test]
fn changes_from_outside_the_engine_are_noticed() {
    let rig = Rig::new("version-outside", "old");
    let mut since = 0;
    assert_eq!(changed(&rig, &mut since, "first poll").username.as_deref(), Some("me"));

    // Logging out happens in the warframe.market client, not in the engine.
    rig.engine.wfm.clear_session();
    assert_eq!(changed(&rig, &mut since, "logout").username, None);

    // Like midnight UTC, this moves today's count without anyone bumping.
    let sale = Sale { at: Utc::now(), player: "Bob".into(), items: vec![], platinum: 1, thank_you: None };
    rig.engine.lock().store.sales.push(sale);
    assert_eq!(changed(&rig, &mut since, "trade count").trades_today, 1);
}

#[test]
fn a_snapshot_shares_the_plan_and_serializes_it_in_full() {
    let rig = Rig::new("shared-plan", "old");
    let shared = Arc::new(plan(vec![line("flow", Some(0), 20, 1)]));
    rig.engine.lock().plan = Some(shared.clone());
    let state = rig.engine.snapshot();
    assert!(Arc::ptr_eq(state.plan.as_ref().unwrap(), &shared));
    let json = serde_json::to_value(&state).unwrap();
    assert_eq!(json["plan"]["sell"][0]["price"], 20);
    assert_eq!(json["version"], state.version);
}

#[test]
fn an_unchanged_plan_is_not_sent_again() {
    let rig = Rig::new("plan-version", "old");
    let first = rig.engine.snapshot_if_changed(0, None).unwrap();
    assert_eq!((first.plan_version, first.plan_unchanged, first.plan.is_none()), (0, false, true));

    rig.engine.lock().set_plan(Arc::new(plan(vec![line("flow", Some(0), 20, 1)])));
    let planned = rig.engine.snapshot_if_changed(first.version, Some(0)).unwrap();
    assert_eq!((planned.plan_version, planned.plan_unchanged), (1, false));
    assert!(planned.plan.is_some());

    // A log line and an offer change the state, not the plan.
    rig.engine.log("info", "x");
    whisper(&rig, "flow", 20);
    let later = rig.engine.snapshot_if_changed(planned.version, Some(1)).unwrap();
    assert_eq!((later.plan_version, later.plan_unchanged), (1, true));
    assert!(later.plan.is_none());
    let json = serde_json::to_value(&later).unwrap();
    assert_eq!((&json["planVersion"], &json["planUnchanged"], &json["plan"]), (&json!(1), &json!(true), &Value::Null));
    // A changed username alone does not force the plan through either.
    assert!(rig.engine.snapshot_since_plan(Some(1)).plan.is_none());

    // A caller without it, and the unconditional snapshot, get the whole plan.
    assert!(rig.engine.snapshot_if_changed(planned.version, None).unwrap().plan.is_some());
    let full = rig.engine.snapshot();
    assert!(full.plan.is_some() && !full.plan_unchanged);

    rig.engine.lock().set_plan(Arc::new(plan(vec![])));
    let next = rig.engine.snapshot_if_changed(later.version, Some(1)).unwrap();
    assert_eq!((next.plan_version, next.plan_unchanged), (2, false));
    assert!(next.plan.is_some());
}

// ── Saving ───────────────────────────────────────────────────────────────────

fn saved_min_price(rig: &Rig) -> u32 {
    load_store(&rig.dir).config.min_price
}

#[test]
fn an_older_state_never_overwrites_a_newer_one() {
    let rig = Rig::new("save-order", "old");
    let prepare = |min_price| {
        let mut inner = rig.engine.lock();
        inner.store.config.min_price = min_price;
        rig.engine.prepare_save(&mut inner)
    };
    let (older, newer) = (prepare(11), prepare(12));
    assert!(older.as_ref().unwrap().0 < newer.as_ref().unwrap().0);
    assert!(!newer.as_ref().unwrap().1.contains(&b'\n'), "compact JSON");
    rig.engine.flush_save(newer);
    rig.engine.flush_save(older);
    assert_eq!(saved_min_price(&rig), 12);
}

#[test]
fn the_state_stays_readable_while_a_write_is_waiting() {
    let rig = Rig::new("save-unlocked", "old");
    let writing = rig.engine.save_lock.lock().unwrap();
    let engine = rig.engine.clone();
    let saver = std::thread::spawn(move || engine.set_config(Config { min_price: 13, ..Config::default() }));
    let deadline = Instant::now() + Duration::from_secs(10);
    // The saver is stuck on the file, yet the state can be locked and read.
    loop {
        if let Ok(inner) = rig.engine.inner.try_lock() {
            if inner.store.config.min_price == 13 {
                break;
            }
        }
        assert!(Instant::now() < deadline, "the state lock is held across the write");
        std::thread::yield_now();
    }
    assert!(!saver.is_finished());
    drop(writing);
    saver.join().unwrap();
    assert_eq!(saved_min_price(&rig), 13);
}

#[test]
fn a_cycle_that_changes_nothing_writes_no_state() {
    let rig = Rig::new("save-skip", "old");
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    let file = rig.dir.join(STATE_FILE);
    std::fs::remove_file(&file).unwrap();
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    assert!(!file.exists());

    // An expired cooldown is a change.
    rig.engine.lock().store.cooldown.insert("old||".into(), now() - chrono::Duration::hours(25));
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    assert!(load_store(&rig.dir).cooldown.is_empty());

    // So is a listing the user deleted on the site.
    std::fs::remove_file(&file).unwrap();
    rig.site.lock().unwrap().orders.clear();
    rig.apply(vec![]).unwrap();
    let store = load_store(&rig.dir);
    assert!(store.managed.is_empty() && store.cooldown.contains_key("flow|0|"));
}

#[test]
fn a_failed_write_is_retried_by_the_next_cycle() {
    let rig = Rig::new("save-retry", "old");
    let file = rig.dir.join(STATE_FILE);
    // A file cannot be renamed over a directory.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    std::fs::remove_dir(&file).unwrap();
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    assert_eq!(load_store(&rig.dir).managed.len(), 1);
}

// ── Sales statistics ─────────────────────────────────────────────────────────

fn traded(at: &str, items: &[&str], platinum: i64) -> Sale {
    let items = items.iter().map(|i| i.to_string()).collect();
    Sale { at: at.parse().unwrap(), player: "Bob".into(), items, platinum, thank_you: None }
}

#[test]
fn sales_are_summed_for_today_the_week_and_all_time() {
    let sales = [
        traded("2026-12-01T10:00:00Z", &["old"], 100),
        // Seven days back is outside, six is inside.
        traded("2026-12-18T23:59:59Z", &["edge out"], 1),
        traded("2026-12-19T00:00:00Z", &["edge in"], 20),
        traded("2026-12-24T23:59:59Z", &["yesterday"], 30),
        traded("2026-12-25T00:00:00Z", &["today"], 40),
        // A purchase lowers the net and still counts as a trade.
        traded("2026-12-25T11:00:00Z", &[], -15),
    ];
    let s = summarize_sales(&sales, now());
    assert_eq!((s.today_plat, s.today_count), (25, 2));
    assert_eq!((s.week_plat, s.week_count), (75, 4));
    assert_eq!((s.total_plat, s.total_count), (176, 6));
    assert_eq!((s.sold_plat, s.sold_count, s.bought_plat, s.bought_count), (191, 5, 15, 1));
    let none = summarize_sales(&[], now());
    assert_eq!(SalesSummary { daily_series: vec![], ..none }, SalesSummary::default());
}

#[test]
fn the_daily_series_holds_the_last_fourteen_utc_days() {
    let sales = [
        // Fourteen days back is outside, thirteen is the first entry.
        traded("2026-12-11T23:59:59Z", &["too old"], 1000),
        traded("2026-12-12T00:00:00Z", &["first"], 7),
        traded("2026-12-24T23:59:59Z", &["yesterday"], 30),
        traded("2026-12-25T00:00:00Z", &["today"], 40),
        traded("2026-12-25T11:00:00Z", &[], -55),
        // A clock that ran ahead must not end up in another day.
        traded("2026-12-26T00:00:00Z", &["tomorrow"], 500),
    ];
    let series = summarize_sales(&sales, now()).daily_series;
    assert_eq!(series.len(), 14);
    let dates: Vec<&str> = series.iter().map(|d| d.date.as_str()).collect();
    let expected: Vec<String> = (12..=25).map(|day| format!("2026-12-{day}")).collect();
    assert_eq!(dates, expected);
    let traded_days: Vec<_> =
        series.iter().filter(|d| d.count > 0).map(|d| (d.date.as_str(), d.platinum, d.count)).collect();
    assert_eq!(traded_days, vec![("2026-12-12", 7, 1), ("2026-12-24", 30, 1), ("2026-12-25", -15, 2)]);
    assert!(series.iter().filter(|d| d.count == 0).all(|d| d.platinum == 0));

    let empty = summarize_sales(&[], now()).daily_series;
    assert_eq!(empty.len(), 14);
    assert!(empty.iter().all(|d| d.platinum == 0 && d.count == 0));
}

#[test]
fn the_top_items_are_the_five_that_earned_most() {
    let at = "2026-12-25T10:00:00Z";
    let sales = [
        traded(at, &["Flow ×3"], 30),
        traded(at, &["Flow"], 15),
        traded(at, &["B", "A"], 25),
        traded(at, &["A", "B"], 25),
        traded(at, &["c"], 40),
        traded(at, &["d"], 30),
        traded(at, &["e"], 20),
        traded(at, &["f"], 10),
        // Neither a purchase nor a swap earns anything.
        traded(at, &["bought"], -500),
        traded(at, &["swapped"], 0),
    ];
    let top: Vec<_> = summarize_sales(&sales, now()).top_items.into_iter().map(|t| (t.name, t.count, t.platinum)).collect();
    let row = |name: &str, count, platinum| (name.to_string(), count, platinum);
    assert_eq!(top, vec![row("A + B", 2, 50), row("Flow", 4, 45), row("c", 1, 40), row("d", 1, 30), row("e", 1, 20)]);
}

// ── Zero alt-tab automation ──────────────────────────────────────────────────

/// Replace the OS clipboard, which only exists on Windows, with a list.
fn fake_clipboard(rig: &mut Rig) -> Arc<Mutex<Vec<String>>> {
    let copied = Arc::new(Mutex::new(Vec::new()));
    let seen = copied.clone();
    // The engine was never spawned, so this is its only owner.
    Arc::get_mut(&mut rig.engine).unwrap().clipboard = Box::new(move |text| {
        seen.lock().unwrap().push(text.to_string());
        Ok(())
    });
    copied
}

fn offer_from(rig: &Rig, from: &str, price: u32) -> Offer {
    let line = format!("Net [Info]: IRC in: :{from}!x@y PRIVMSG Me :Hi! I want to buy: \"flow\" for {price} platinum. (warframe.market)");
    rig.engine.on_whisper(parse_wfm_whisper(&line));
    rig.engine.snapshot().offers[0].clone()
}

fn sell_flow(rig: &Rig) {
    rig.engine.lock().plan = Some(Arc::new(plan(vec![line("flow", Some(0), 20, 1)])));
}

fn statuses(rig: &Rig) -> Vec<String> {
    rig.engine.wfm.sent_statuses.lock().unwrap().clone()
}

#[test]
fn an_acceptable_offer_puts_the_chosen_text_on_the_clipboard() {
    let mut rig = Rig::new("auto-copy", "old");
    let copied = fake_clipboard(&mut rig);
    sell_flow(&rig);

    assert_eq!(offer_from(&rig, "Ann", 20).auto_copied, None, "off by default");
    rig.engine.set_config(Config { auto_copy_offer: OfferAutoCopy::Invite, ..Config::default() });
    assert_eq!(offer_from(&rig, "Bob", 20).auto_copied.as_deref(), Some("invite"));
    rig.engine.set_config(Config { auto_copy_offer: OfferAutoCopy::Reply, ..Config::default() });
    let replied = offer_from(&rig, "Cat", 20);
    assert_eq!(replied.auto_copied.as_deref(), Some("reply"));
    rig.engine.on_activity(GameActivity::InMission);
    assert_eq!(offer_from(&rig, "Dee", 20).auto_copied.as_deref(), Some("busy"));
    assert_eq!(
        *copied.lock().unwrap(),
        ["/invite Bob", replied.reply.as_str(), "/w Dee Hi, in a mission right now — 2 min please!"]
    );
}

#[test]
fn a_low_offer_is_never_copied_and_a_refused_clipboard_is_not_claimed() {
    let mut rig = Rig::new("auto-copy-low", "old");
    let copied = fake_clipboard(&mut rig);
    sell_flow(&rig);
    rig.engine.set_config(Config { auto_copy_offer: OfferAutoCopy::Invite, ..Config::default() });
    for in_mission in [false, true] {
        rig.engine.lock().in_mission = in_mission;
        let low = offer_from(&rig, "Bob", 5);
        assert!(!low.accept && low.auto_copied.is_none());
    }
    assert!(copied.lock().unwrap().is_empty());

    Arc::get_mut(&mut rig.engine).unwrap().clipboard = Box::new(|_| Err("busy".into()));
    assert_eq!(offer_from(&rig, "Ann", 20).auto_copied, None);
}

#[test]
fn a_finished_trade_clears_that_buyer_and_names_the_next() {
    let mut rig = Rig::new("queue", "old");
    let copied = fake_clipboard(&mut rig);
    sell_flow(&rig);
    offer_from(&rig, "Ann", 20);
    offer_from(&rig, "BOB", 20);
    offer_from(&rig, "Low", 1);
    offer_from(&rig, "Cat", 20);
    rig.engine.on_trade(&mut offline_worker(), trade("sale", &[], 0, 20), Mode::Trial);
    let state = rig.engine.snapshot();
    assert_eq!(state.offers.iter().map(|o| o.from.as_str()).collect::<Vec<_>>(), ["Cat", "Low", "Ann"]);
    assert!(state.log.iter().any(|l| l.text == "Next buyer ready: Ann (flow, 20p)"), "longest waiting first");
    assert!(copied.lock().unwrap().is_empty(), "the thank-you keeps the clipboard");
}

#[test]
fn the_last_trade_of_the_day_makes_the_seller_invisible_at_once() {
    let rig = Rig::new("quota", "old");
    rig.engine.set_config(Config { daily_trades: 2, ..Config::default() });
    let mut worker = offline_worker();
    rig.engine.on_trade(&mut worker, trade("trade", &[], 0, 0), Mode::Live);
    assert!(statuses(&rig).is_empty());
    rig.engine.on_trade(&mut worker, trade("trade", &[], 0, 0), Mode::Live);
    assert_eq!(statuses(&rig), ["invisible"]);
    assert!(rig.engine.snapshot().log.iter().any(|l| l.text.contains("trades used today")));

    // Neither a trial nor a user who manages the status themselves.
    rig.engine.on_trade(&mut worker, trade("trade", &[], 0, 0), Mode::Trial);
    rig.engine.set_config(Config { daily_trades: 2, auto_status: false, ..Config::default() });
    rig.engine.on_trade(&mut worker, trade("trade", &[], 0, 0), Mode::Live);
    assert_eq!(statuses(&rig).len(), 1);
}

#[test]
fn the_status_follows_missions_after_a_pause_and_only_when_it_differs() {
    let rig = Rig::new("mission", "old");
    rig.engine.set_config(Config { mission_status_mode: MissionStatusMode::Invisible, ..Config::default() });
    rig.engine.lock().game_running = true;
    let mut worker = offline_worker();
    let mut go = |activity| {
        rig.engine.on_activity(activity);
        rig.engine.apply_mission_status(&mut worker, Mode::Live);
    };
    rig.engine.on_activity(GameActivity::InMission);
    let due = rig.engine.lock().status_due.expect("debounced");
    assert!(due > Instant::now() + Duration::from_secs(13));
    assert!(rig.engine.snapshot().in_mission && statuses(&rig).is_empty());

    go(GameActivity::InMission);
    go(GameActivity::InMission);
    go(GameActivity::InHub);
    assert_eq!(statuses(&rig), ["invisible", "ingame"]);

    rig.engine.set_config(Config::default());
    go(GameActivity::InMission);
    assert_eq!(statuses(&rig).len(), 2, "switched off");
}

#[test]
fn the_watcher_follows_the_game_and_the_inventory() {
    let rig = Rig::new("watch", "old");
    let mut worker = offline_worker();
    let at = |secs| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs));
    let ran = || std::mem::take(&mut rig.engine.lock().run_now);
    ran();

    rig.engine.watch_game(&mut worker, Mode::Live, true, at(100));
    assert!(!ran() && statuses(&rig).is_empty(), "the first look only takes note");
    rig.engine.on_activity(GameActivity::InMission);
    rig.engine.watch_game(&mut worker, Mode::Live, false, at(100));
    assert_eq!(statuses(&rig), ["invisible"]);
    assert!(!rig.engine.lock().in_mission && !rig.engine.snapshot().game_running);
    rig.engine.watch_game(&mut worker, Mode::Live, true, at(100));
    assert_eq!(statuses(&rig), ["invisible", "ingame"]);

    assert!(!ran(), "the same file");
    rig.engine.watch_game(&mut worker, Mode::Live, true, at(200));
    assert!(ran());
    rig.engine.watch_game(&mut worker, Mode::Live, true, at(300));
    assert!(!ran(), "too soon after the last one");
    worker.watch.triggered = None;
    rig.engine.watch_game(&mut worker, Mode::Live, true, at(300));
    assert!(ran(), "but not forgotten");
}

#[test]
fn only_changes_of_activity_are_read_from_the_log_and_never_from_chat() {
    let rig = Rig::new("activity-log", "old");
    let path = rig.dir.join("EE.log");
    std::fs::write(&path, "").unwrap();
    let mut reader = GameLogReader::new(LogTail::from_end(path.clone()));
    rig.engine.read_game_log(&mut reader);
    let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let mut read = |text: &str| {
        writeln!(file, "{text}").unwrap();
        rig.engine.read_game_log(&mut reader);
        let events: Vec<Event> = rig.engine.lock().events.drain(..).collect();
        events.into_iter().filter_map(|e| match e {
            Event::Activity(a) => Some(a),
            _ => None,
        }).collect::<Vec<_>>()
    };
    assert_eq!(read("IRC in: :X!x@y PRIVMSG Me :MissionStarted"), []);
    assert_eq!(read("MissionStarted\nStartRound"), [GameActivity::InMission]);
    assert_eq!(read("Loading level: /Lotus/Levels/Dojo/a"), [GameActivity::InHub]);
}

#[test]
fn a_purchase_closes_only_matching_buy_orders() {
    let rig = Rig::new("buy-close", "old");
    let order = |id: &str, kind: &str, item: &str, quantity: u32| {
        json!({ "id": id, "type": kind, "itemId": format!("id-{item}"), "platinum": 5, "quantity": quantity, "visible": true })
    };
    rig.site.lock().unwrap().orders =
        vec![order("s1", "sell", "part", 1), order("b1", "buy", "part", 3), order("b2", "buy", "mine", 1)];
    let got = |n| [(listing_key("part", None, None), n)];
    let quantities = || {
        let site = rig.site.lock().unwrap();
        site.orders.iter().map(|o| (o["id"].as_str().unwrap().to_string(), o["quantity"].as_u64().unwrap())).collect::<Vec<_>>()
    };
    let row = |id: &str, n: u64| (id.to_string(), n);
    rig.engine.close_buy_orders(&got(2), &rig.catalog, &HashMap::new()).unwrap();
    assert_eq!(quantities(), [row("s1", 1), row("b1", 1), row("b2", 1)]);
    rig.engine.close_buy_orders(&got(5), &rig.catalog, &HashMap::new()).unwrap();
    assert_eq!(quantities(), [row("s1", 1), row("b2", 1)]);
}

// ── Automatic buyer ──────────────────────────────────────────────────────────

fn buying() -> BuyConfig {
    BuyConfig { enabled: true, ..Default::default() }
}

fn wtb(slug: &str, rank: Option<u32>, bid: u32) -> BuyLine {
    BuyLine {
        key: listing_key(slug, rank, None), slug: slug.into(), name: slug.into(), item_id: format!("id-{slug}"), rank,
        subtype: None, bulk: false, bid, max_bid: bid + 20, quantity: 1, top_competitor_bid: None, lowest_ask: 500,
        expected_sell: 500.0, expected_profit: 50, margin_pct: 50.0, weekly: 100.0, trend_pct: 0.0, reason: String::new(),
    }
}

impl Rig {
    /// The buy side of a live cycle with this plan.
    fn apply_buys(&self, buy: Vec<BuyLine>, config: &BuyConfig) {
        self.engine.set_config(Config { auto_buy: config.clone(), ..Config::default() });
        let raw = self.engine.authed(|w| w.my_orders()).unwrap();
        let orders = reconcile::parse_my_buy_orders(&raw, &self.catalog);
        let plan = Plan { buy, ..plan(vec![]) };
        self.engine.apply_buys(&plan, &HashSet::new(), &orders, config, now()).unwrap();
    }
    fn user_order(&self, id: &str, kind: &str, item: &str, platinum: u32) {
        self.site.lock().unwrap().orders.push(
            json!({ "id": id, "type": kind, "itemId": format!("id-{item}"), "platinum": platinum, "quantity": 1, "visible": true }),
        );
    }
}

#[test]
fn the_buyer_opens_updates_and_removes_only_its_own_orders() {
    let rig = Rig::new("buyer-lifecycle", "old");
    rig.user_order("user1", "buy", "mine", 3);
    // The user's own order for "mine" stays, and no second one joins it.
    rig.apply_buys(vec![wtb("flow", Some(0), 50), wtb("part", None, 30), wtb("mine", None, 40)], &buying());
    assert_eq!(rig.listed(), vec![row("flow", 50, 1), row("mine", 3, 1), row("part", 30, 1)]);
    let sent = rig.site.lock().unwrap().orders.clone();
    let flow = sent.iter().find(|o| o["itemId"] == "id-flow").unwrap();
    assert_eq!((flow["type"].as_str(), flow["rank"].as_u64()), (Some("buy"), Some(0)));
    let names: Vec<String> = rig.engine.snapshot().managed_buys.into_iter().map(|m| m.name).collect();
    assert_eq!(names, ["flow", "part"]);

    let before = rig.writes();
    rig.apply_buys(vec![wtb("flow", Some(0), 50), wtb("part", None, 30)], &buying());
    assert_eq!(rig.writes(), before, "the same plan changes nothing");

    rig.apply_buys(vec![wtb("flow", Some(0), 60)], &buying());
    assert_eq!(rig.listed(), vec![row("flow", 60, 1), row("mine", 3, 1)]);
    assert_eq!(load_store(&rig.dir).managed_buys.len(), 1, "still known after a restart");
}

#[test]
fn a_disabled_buyer_takes_down_its_orders_and_then_does_nothing() {
    let rig = Rig::new("buyer-off", "old");
    rig.user_order("user1", "buy", "mine", 3);
    rig.apply_buys(vec![wtb("part", None, 30)], &buying());
    assert_eq!(rig.listed().len(), 2);
    let off = BuyConfig::default();
    rig.apply_buys(vec![], &off);
    assert_eq!(rig.listed(), vec![row("mine", 3, 1)]);
    let before = rig.writes();
    rig.apply_buys(vec![], &off);
    assert_eq!(rig.writes(), before);
}

#[test]
fn a_buy_order_edited_or_deleted_by_the_user_is_respected() {
    let rig = Rig::new("buyer-manual", "old");
    let buy = || vec![wtb("flow", Some(0), 50), wtb("part", None, 30)];
    rig.apply_buys(buy(), &buying());
    {
        let mut site = rig.site.lock().unwrap();
        site.orders.retain(|o| o["itemId"] != "id-flow");
        site.orders[0]["platinum"] = json!(12);
    }
    let before = rig.writes();
    rig.apply_buys(buy(), &buying());
    rig.apply_buys(vec![], &buying());
    assert_eq!(rig.writes(), before);
    assert_eq!(rig.listed(), vec![row("part", 12, 1)]);
    let store = load_store(&rig.dir);
    assert!(store.managed_buys.is_empty());
    assert_eq!(store.buy_cooldown.keys().collect::<Vec<_>>(), [&listing_key("flow", Some(0), None)]);
}

#[test]
fn a_filled_buy_order_frees_its_budget_at_once_and_without_a_cooldown() {
    let rig = Rig::new("buyer-filled", "old");
    rig.apply_buys(vec![wtb("part", None, 30)], &buying());
    let got = [(listing_key("part", None, None), 1)];
    rig.engine.close_buy_orders(&got, &rig.catalog, &HashMap::new()).unwrap();
    assert!(rig.engine.snapshot().managed_buys.is_empty());
    let store = load_store(&rig.dir);
    assert!(store.managed_buys.is_empty() && store.buy_cooldown.is_empty());
    rig.apply_buys(vec![wtb("part", None, 30)], &buying());
    assert_eq!(rig.listed(), vec![row("part", 30, 1)], "it may be bought again");

    // Bought two of three: the rest stays open and stays ours.
    let id = rig.engine.lock().store.managed_buys.keys().next().unwrap().clone();
    rig.engine.lock().store.managed_buys.get_mut(&id).unwrap().quantity = 3;
    rig.site.lock().unwrap().orders[0]["quantity"] = json!(3);
    rig.engine.close_buy_orders(&[(listing_key("part", None, None), 2)], &rig.catalog, &HashMap::new()).unwrap();
    assert_eq!(load_store(&rig.dir).managed_buys[&id].quantity, 1);
}

#[test]
fn open_buy_orders_never_exceed_the_budget_or_the_slots() {
    let rig = Rig::new("buyer-budget", "old");
    let config = BuyConfig { max_budget: 100, ..buying() };
    rig.apply_buys(vec![wtb("part", None, 60)], &config);
    // "part" could not be priced, so its order stays and still counts.
    let next = |bid, config: &BuyConfig| {
        let orders = reconcile::parse_my_buy_orders(&rig.engine.authed(|w| w.my_orders()).unwrap(), &rig.catalog);
        let unknown = HashSet::from([listing_key("part", None, None)]);
        let plan = Plan { buy: vec![wtb("flow", Some(0), bid)], ..plan(vec![]) };
        rig.engine.apply_buys(&plan, &unknown, &orders, config, now()).unwrap();
        rig.listed()
    };
    assert_eq!(next(41, &config), vec![row("part", 60, 1)]);
    assert_eq!(next(40, &BuyConfig { max_orders: 1, ..config.clone() }), vec![row("part", 60, 1)]);
    assert_eq!(next(40, &config), vec![row("flow", 40, 1), row("part", 60, 1)]);
    // Raising a bid is held to the budget as well.
    assert_eq!(next(50, &config), vec![row("flow", 40, 1), row("part", 60, 1)]);
}

#[test]
fn no_buy_order_is_opened_once_stopped_or_from_an_old_inventory() {
    let rig = Rig::new("buyer-stopped", "old");
    rig.engine.set_config(Config { auto_buy: buying(), ..Config::default() });
    let apply = |plan: Plan| rig.engine.apply_buys(&plan, &HashSet::new(), &[], &buying(), now()).unwrap();
    let fresh = || Plan { buy: vec![wtb("part", None, 30)], ..plan(vec![]) };
    apply(Plan { inventory_at: now() - chrono::Duration::hours(30), ..fresh() });
    rig.engine.set_mode(Mode::Trial).unwrap();
    apply(fresh());
    // Switched off while the cycle was still running.
    rig.engine.set_mode(Mode::Live).unwrap();
    rig.engine.set_config(Config::default());
    apply(fresh());
    assert_eq!(rig.writes(), 0);
}

#[test]
fn clearing_removes_the_bots_orders_on_both_sides() {
    let rig = Rig::new("buyer-clear", "old");
    rig.user_order("user1", "buy", "mine", 3);
    rig.apply(vec![line("flow", Some(0), 90, 1)]).unwrap();
    rig.apply_buys(vec![wtb("part", None, 30)], &buying());
    // Neither side takes the other's orders for its own.
    rig.apply(vec![line("flow", Some(0), 90, 1)]).unwrap();
    assert_eq!(rig.listed().len(), 3);
    rig.engine.on_clear();
    assert_eq!(rig.listed(), vec![row("mine", 3, 1)]);
    let store = load_store(&rig.dir);
    assert!(store.managed.is_empty() && store.managed_buys.is_empty());
}

#[test]
fn a_state_file_from_before_the_buyer_loads_with_it_switched_off() {
    let old = r#"{ "config": { "minPrice": 7 }, "managed": {}, "was_live": true }"#;
    let store: Store = serde_json::from_str(old).unwrap();
    assert_eq!((store.config.min_price, store.was_live), (7, true));
    assert_eq!(store.config.auto_buy, BuyConfig::default());
    assert!(!store.config.auto_buy.enabled && store.managed_buys.is_empty() && store.buy_cooldown.is_empty());

    let partial: Config = serde_json::from_str(r#"{ "autoBuy": { "enabled": true, "maxBudget": 5 } }"#).unwrap();
    assert_eq!(partial.sanitized().auto_buy, BuyConfig { max_budget: 10, ..buying() });
}

#[test]
fn stock_is_counted_by_slug_and_whole_sets_from_their_parts() {
    let map = |list: &[(&str, i64)]| list.iter().map(|(k, n)| (k.to_string(), *n)).collect::<HashMap<_, _>>();
    let amounts = map(&[("meso||intact", 1), ("meso||radiant", 2), ("a||", 5), ("b||", 4)]);
    let sets = HashMap::from([
        ("set||".to_string(), vec![("a||".to_string(), 1), ("b||".to_string(), 2)]),
        ("other||".to_string(), vec![("a||".to_string(), 1), ("none||".to_string(), 1)]),
    ]);
    let free = free_by_slug(&amounts, &map(&[("b||", 1)]), &sets);
    assert_eq!(free, map(&[("meso", 3), ("a", 5), ("b", 3), ("set", 1), ("other", 0)]));
}

#[test]
fn settings_from_before_automation_load_with_safe_values() {
    let old: Config = serde_json::from_str(r#"{ "minPrice": 7, "autoStatus": true }"#).unwrap();
    assert_eq!(old.mission_status_mode, MissionStatusMode::Off);
    assert_eq!(old.auto_copy_offer, OfferAutoCopy::Off);
    assert!(old.auto_close_buy_orders);
    let new: Config =
        serde_json::from_str(r#"{ "missionStatusMode": "invisible", "autoCopyOffer": "reply", "autoCloseBuyOrders": false }"#).unwrap();
    assert_eq!((new.mission_status_mode, new.auto_copy_offer), (MissionStatusMode::Invisible, OfferAutoCopy::Reply));
    assert!(!new.auto_close_buy_orders);
}

#[test]
fn the_snapshot_summarizes_more_sales_than_it_lists() {
    let rig = Rig::new("summary", "good");
    let sale = Sale { at: Utc::now(), player: "Bob".into(), items: vec!["flow".into()], platinum: 2, thank_you: None };
    rig.engine.lock().store.sales = vec![sale; 60];
    let snapshot = rig.engine.snapshot();
    assert_eq!(snapshot.sales.len(), 50);
    assert_eq!((snapshot.sales_summary.total_count, snapshot.sales_summary.total_plat), (60, 120));
    // The export reads them all.
    assert_eq!(rig.engine.all_sales().len(), 60);
}

// ── Memory ───────────────────────────────────────────────────────────────────

#[test]
fn a_worker_releases_everything_it_can_load_again() {
    let mut worker = loaded_worker();
    worker.release_idle_memory();
    assert!(!worker.holds_idle_memory());
    assert!(worker.catalog.is_none() && worker.game.recipes.is_empty());
    assert_eq!(worker.market.cached_books(), 0);

    // Each kind counts on its own.
    let empty = || Worker { catalog: None, ..offline_worker() };
    assert!(!empty().holds_idle_memory());
    assert!(offline_worker().holds_idle_memory());
    let mut game = empty();
    game.game.recipes.insert("part".into(), vec![]);
    assert!(game.holds_idle_memory());
    let mut market = empty();
    market.market.cache_book("part", Default::default());
    assert!(market.holds_idle_memory());
}

#[test]
fn a_stopped_seller_frees_its_memory_without_being_asked() {
    let rig = Rig::new("idle-memory", "good");
    rig.engine.set_mode(Mode::Stopped).unwrap();
    let worker = loaded_worker();
    rig.engine.report_memory(&worker);
    assert_eq!(rig.engine.memory_flags(), (true, true));
    let engine = rig.engine.clone();
    std::thread::spawn(move || engine.work_with(worker));
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.engine.memory_flags() != (false, false) {
        assert!(Instant::now() < deadline, "still holding {:?}", rig.engine.memory_flags());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn trimming_a_live_seller_keeps_what_it_works_with() {
    let rig = Rig::new("trim-live", "old");
    rig.apply(vec![line("part", None, 10, 1)]).unwrap();
    rig.engine.lock().set_plan(Arc::new(plan(vec![line("part", None, 10, 1)])));
    rig.engine.lock().events.push_back(Event::Activity(GameActivity::InMission));
    let before = rig.engine.snapshot();
    let writes = rig.writes();

    rig.engine.trim_memory();
    rig.engine.trim_memory();
    {
        let inner = rig.engine.lock();
        // The waiting event is still first, and one trim is queued, not two.
        assert_eq!(inner.events.len(), 2);
        assert!(matches!(inner.events[0], Event::Activity(GameActivity::InMission)));
        assert!(matches!(inner.events[1], Event::TrimMemory));
    }
    let mut worker = loaded_worker();
    rig.engine.on_trim_memory(&mut worker, Mode::Live);
    assert_eq!(worker.market.cached_books(), 0);
    assert_eq!(rig.engine.memory_flags(), (true, true));

    let after = rig.engine.snapshot();
    assert_eq!((after.mode, after.version, after.managed.len()), (Mode::Live, before.version, 1));
    assert!(after.plan.is_some());
    assert_eq!(after.log.len(), before.log.len());
    assert_eq!(rig.writes(), writes, "nothing was sent to the site");

    rig.engine.on_trim_memory(&mut worker, Mode::Stopped);
    assert_eq!(rig.engine.memory_flags(), (false, false));
}

#[test]
fn a_purchase_records_received_items_for_fifo_ledger() {
    let rig = Rig::new("purchase-items", "old");
    let mut bought = trade("purchase", &[], 60, 0);
    bought.received_items = vec![("Arcane Energize".into(), 2)];
    rig.engine.on_trade(&mut offline_worker(), bought, Mode::Trial);
    let saved = rig.engine.all_sales();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].platinum, -60);
    assert_eq!(saved[0].items, vec!["Arcane Energize ×2"]);
}

#[test]
fn lowball_offer_produces_counter_reply_and_normal_offer_does_not() {
    let now = Utc::now();
    let low = judge_offer("LowBuyer", "Flow", 10, Some(25), Some(24.0), now);
    assert!(!low.accept);
    assert_eq!(low.stage, OfferStage::New);
    assert_eq!(low.counter_reply.as_deref(), Some("/w LowBuyer Hi! My listing is 25p, I can do 25p."));

    let ok = judge_offer("GoodBuyer", "Flow", 25, Some(25), Some(24.0), now);
    assert!(ok.accept);
    assert_eq!(ok.counter_reply, None);

    let unlisted = judge_offer("Random", "Unknown", 10, None, None, now);
    assert!(!unlisted.accept);
    assert_eq!(unlisted.counter_reply, None);
}

#[test]
fn copy_next_invite_picks_oldest_acceptable_and_marks_buyers_bundle_invited() {
    let mut rig = Rig::new("next-invite", "old");
    let copied = fake_clipboard(&mut rig);
    sell_flow(&rig);
    let low = offer_from(&rig, "LowBall", 5);
    let first = offer_from(&rig, "Ann", 20);
    let second_ann = offer_from(&rig, "ann", 22);
    let later = offer_from(&rig, "Bob", 20);
    assert_eq!((low.stage, first.stage, second_ann.stage, later.stage), (OfferStage::New, OfferStage::New, OfferStage::New, OfferStage::New));

    // Picks Ann (oldest acceptable), skips LowBall, copies /invite Ann, marks BOTH of Ann's offers Invited.
    let picked = rig.engine.copy_next_invite().unwrap().expect("should pick Ann");
    assert_eq!(picked.id, first.id);
    assert_eq!(picked.stage, OfferStage::Invited);
    assert_eq!(*copied.lock().unwrap(), vec!["/invite Ann"]);

    let snap = rig.engine.snapshot();
    for o in &snap.offers {
        if o.from.eq_ignore_ascii_case("ann") {
            assert_eq!(o.stage, OfferStage::Invited);
        } else {
            assert_eq!(o.stage, OfferStage::New);
        }
    }

    // Second call skips Ann (already Invited) and picks Bob.
    let next = rig.engine.copy_next_invite().unwrap().expect("should pick Bob");
    assert_eq!(next.id, later.id);
    assert_eq!(*copied.lock().unwrap(), vec!["/invite Ann", "/invite Bob"]);

    // Third call has nobody left to invite (only LowBall is New + !accept).
    assert!(rig.engine.copy_next_invite().unwrap().is_none());

    // set_offer_stage updates stage and bumps snapshot version.
    let v_before = rig.engine.snapshot().version;
    rig.engine.set_offer_stage(low.id, OfferStage::Countered);
    let after = rig.engine.snapshot();
    assert!(after.version > v_before);
    assert_eq!(after.offers.iter().find(|o| o.id == low.id).unwrap().stage, OfferStage::Countered);
}

#[test]
fn quiet_hours_handles_normal_and_midnight_ranges() {
    use super::planner::{is_quiet_hour, QuietHours};
    let off = QuietHours { enabled: false, start_hour: 0, end_hour: 23, mute_sounds: true, go_invisible: true };
    assert!(!is_quiet_hour(12, &off));

    let same = QuietHours { enabled: true, start_hour: 5, end_hour: 5, mute_sounds: true, go_invisible: true };
    assert!(!is_quiet_hour(5, &same));

    let day = QuietHours { enabled: true, start_hour: 14, end_hour: 18, mute_sounds: true, go_invisible: true };
    assert!(!is_quiet_hour(13, &day) && is_quiet_hour(14, &day) && is_quiet_hour(17, &day) && !is_quiet_hour(18, &day));

    let night = QuietHours { enabled: true, start_hour: 23, end_hour: 7, mute_sounds: true, go_invisible: true };
    assert!(!is_quiet_hour(22, &night) && is_quiet_hour(23, &night) && is_quiet_hour(0, &night) && is_quiet_hour(6, &night) && !is_quiet_hour(7, &night));
}

#[test]
fn lowball_shield_tracks_strikes_auto_blocks_and_silences_blocked_buyers() {
    let rig = Rig::new("lowball-shield", "old");
    sell_flow(&rig);
    rig.engine.set_config(Config { auto_block_lowball_strikes: 2, ..Config::default() });

    let first = offer_from(&rig, "LowBaller", 5);
    assert!(!first.accept && first.lowball_strikes == 1);
    assert!(rig.engine.snapshot().config.blocked_buyers.is_empty());

    // Second lowball reaches strike limit = 2 -> auto-blocked for future whispers.
    let second = offer_from(&rig, "lowballer", 6);
    assert_eq!(second.lowball_strikes, 2);
    assert_eq!(rig.engine.snapshot().config.blocked_buyers, vec!["lowballer"]);

    // Third whisper from the now-blocked buyer is silently suppressed (no offer added).
    let before_count = rig.engine.snapshot().offers.len();
    rig.engine.on_whisper(ParsedWfmWhisper {
        incoming: true,
        from: "LOWBALLER".into(),
        direction: "sell",
        item: Some("flow".into()),
        price: Some(7),
    });
    let snap = rig.engine.snapshot();
    assert_eq!(snap.offers.len(), before_count);
    assert!(snap.log.iter().any(|l| l.text.contains("Blocked buyer muted")));

    // Manual block_buyer removes any open offers from that buyer; unblock_buyer restores them.
    rig.engine.block_buyer("LowBaller");
    assert!(rig.engine.snapshot().offers.is_empty());
    rig.engine.unblock_buyer("LOWBALLER");
    assert!(rig.engine.snapshot().config.blocked_buyers.is_empty());
}

// ── Trade reserve and daily goal ─────────────────────────────────────────────

#[test]
fn reaching_the_daily_goal_makes_the_seller_invisible_at_once() {
    let rig = Rig::new("goal", "old");
    rig.engine.set_config(Config { daily_plat_goal: 100, invisible_at_daily_goal: true, ..Config::default() });
    rig.engine.lock().game_running = true;
    let mut worker = offline_worker();
    let ran = || std::mem::take(&mut rig.engine.lock().run_now);
    ran();

    rig.engine.on_trade(&mut worker, trade("sale", &[], 0, 99), Mode::Live);
    assert!(!rig.engine.snapshot().daily_goal_reached && statuses(&rig).is_empty() && !ran());
    rig.engine.on_trade(&mut worker, trade("sale", &[], 0, 1), Mode::Live);
    let state = rig.engine.snapshot();
    assert!(state.daily_goal_reached && ran());
    assert_eq!(statuses(&rig), ["invisible"]);
    assert!(state.log.iter().any(|l| l.text == "Daily goal of 100p reached; you are now invisible."));
    // Crossed once: later sales neither resend the status nor start a cycle.
    rig.engine.on_trade(&mut worker, trade("sale", &[], 0, 5), Mode::Live);
    assert_eq!(statuses(&rig).len(), 1);
    assert!(!ran());
    // Net platinum: a purchase takes it back under the goal.
    rig.engine.on_trade(&mut worker, trade("purchase", &[], 10, 0), Mode::Live);
    assert!(!rig.engine.snapshot().daily_goal_reached);
}

#[test]
fn the_status_only_hides_at_the_goal_when_asked_to() {
    let at = |platinum| Today { trades: 1, platinum };
    let cfg = Config { daily_plat_goal: 100, invisible_at_daily_goal: true, ..Config::default() };
    assert_eq!(wanted_status(true, at(99), false, &cfg), "ingame");
    assert_eq!(wanted_status(true, at(100), false, &cfg), "invisible");
    let shown = Config { invisible_at_daily_goal: false, ..cfg.clone() };
    assert_eq!(wanted_status(true, at(100), false, &shown), "ingame");
    let no_goal = Config { daily_plat_goal: 0, ..cfg };
    assert_eq!(wanted_status(true, at(100), false, &no_goal), "ingame");
    assert!(!goal_reached(0, &no_goal));
}

#[test]
fn a_trade_that_starts_the_reserve_starts_a_cycle() {
    let rig = Rig::new("reserve", "old");
    let trade_reserve = planner::TradeReserve { enabled: true, reserve_trades: 1, min_price: 50 };
    rig.engine.set_config(Config { daily_trades: 3, trade_reserve, ..Config::default() });
    let mut worker = offline_worker();
    let ran = || std::mem::take(&mut rig.engine.lock().run_now);
    ran();
    // Purchases hand over no items, but use up a trade all the same.
    let mut buy = || {
        rig.engine.on_trade(&mut worker, trade("purchase", &[], 1, 0), Mode::Trial);
        (rig.engine.snapshot().reserve_active, ran())
    };
    assert_eq!(buy(), (false, false));
    assert_eq!(buy(), (true, true));
    assert_eq!(buy(), (false, false), "none left to protect");
}

#[test]
fn today_is_the_utc_day_and_net_of_purchases() {
    let sales = [
        traded("2026-12-24T23:59:59Z", &["yesterday"], 500),
        traded("2026-12-25T00:00:00Z", &["today"], 40),
        traded("2026-12-25T11:00:00Z", &[], -15),
    ];
    let today = Today::of(&sales, now());
    assert_eq!(today, Today { trades: 2, platinum: 25 });
    let summary = summarize_sales(&sales, now());
    assert_eq!((summary.today_count, summary.today_plat), (today.trades, today.platinum));
}

#[test]
fn a_state_file_from_before_the_reserve_loads_with_it_switched_off() {
    let rig = Rig::new("old-reserve", "old");
    let old = r#"{ "config": { "minPrice": 7, "dailyTrades": 12 }, "managed": {}, "sales": [], "was_live": true }"#;
    std::fs::write(rig.dir.join(STATE_FILE), old).unwrap();
    let store = load_store(&rig.dir);
    assert_eq!((store.config.min_price, store.config.daily_trades, store.was_live), (7, 12, true));
    assert_eq!(store.config.trade_reserve, planner::TradeReserve::default());
    assert_eq!((store.config.daily_plat_goal, store.config.invisible_at_daily_goal), (0, false));
    let snapshot = serde_json::to_value(rig.engine.snapshot()).unwrap();
    assert_eq!((&snapshot["reserveActive"], &snapshot["dailyGoalReached"]), (&json!(false), &json!(false)));
}

#[test]
fn the_reserve_takes_down_only_the_buyers_own_orders_and_midnight_reopens_them() {
    let rig = Rig::new("reserve-buys", "old");
    rig.user_order("user1", "buy", "mine", 3);
    rig.apply_buys(vec![wtb("part", None, 30)], &buying());
    assert_eq!(rig.listed(), vec![row("mine", 3, 1), row("part", 30, 1)]);

    let trade_reserve = planner::TradeReserve { enabled: true, reserve_trades: 5, min_price: 50 };
    let config = Config { daily_trades: 18, trade_reserve, auto_buy: buying(), ..Config::default() };
    rig.engine.set_config(config.clone());
    let raw = rig.engine.authed(|w| w.my_orders()).unwrap();
    let orders = reconcile::parse_my_buy_orders(&raw, &rig.catalog);
    let paused = planner::effective_auto_buy(&config, 13);
    rig.engine.apply_buys(&plan(vec![]), &HashSet::new(), &orders, &paused, now()).unwrap();
    assert_eq!(rig.listed(), vec![row("mine", 3, 1)]);
    {
        let inner = rig.engine.lock();
        assert!(inner.store.managed_buys.is_empty() && inner.store.buy_cooldown.is_empty());
        assert!(inner.store.config.auto_buy.enabled);
    }

    assert_eq!(planner::effective_auto_buy(&config, 0), buying());
    rig.apply_buys(vec![wtb("part", None, 30)], &buying());
    assert_eq!(rig.listed(), vec![row("mine", 3, 1), row("part", 30, 1)]);
}

// ── What changes with the clock ──────────────────────────────────────────────

#[test]
fn quiet_hours_beginning_and_ending_are_reported_once_each() {
    let mut inner = Inner::default();
    inner.store.config.quiet_hours =
        planner::QuietHours { enabled: true, start_hour: 23, end_hour: 7, ..Default::default() };
    // The UTC day stays the same throughout. Gives how often the version grew.
    let look = |inner: &mut Inner, hour| {
        let before = inner.version;
        inner.observe_at(None, now(), hour);
        (inner.version - before, inner.snapshot().in_quiet_hours)
    };
    look(&mut inner, 22);
    for (hour, expected) in
        [(22, (0, false)), (23, (1, true)), (0, (0, true)), (6, (0, true)), (7, (1, false)), (8, (0, false))]
    {
        assert_eq!(look(&mut inner, hour), expected, "{hour}:00");
    }
    inner.store.config.quiet_hours.enabled = false;
    assert_eq!(look(&mut inner, 23), (0, false), "switched off");
}

#[test]
fn midnight_utc_brings_the_seller_back_without_waiting_for_the_next_cycle() {
    let rig = Rig::new("midnight", "old");
    let config = Config { daily_trades: 2, ..Config::default() };
    rig.engine.set_config(config.clone());
    rig.engine.lock().game_running = true;
    let mut worker = offline_worker();
    let ran = || std::mem::take(&mut rig.engine.lock().run_now);
    let day = |n| NaiveDate::from_ymd_opt(2026, 12, n).unwrap();

    // Out of trades and so invisible; then those trades are yesterday's.
    for _ in 0..2 {
        rig.engine.on_trade(&mut worker, trade("trade", &[], 0, 0), Mode::Live);
    }
    assert_eq!(statuses(&rig), ["invisible"]);
    ran();
    rig.engine.watch_day(&mut worker, Mode::Live, day(25));
    rig.engine.watch_day(&mut worker, Mode::Live, day(25));
    assert!(!ran(), "the same day");
    for sale in &mut rig.engine.lock().store.sales {
        sale.at -= chrono::Duration::days(1);
    }
    rig.engine.watch_day(&mut worker, Mode::Live, day(26));
    assert_eq!(statuses(&rig), ["invisible", "ingame"]);
    assert!(ran());
    rig.engine.watch_day(&mut worker, Mode::Live, day(26));
    assert!(!ran(), "once a day");

    // A trial decides again but touches no status; a stopped seller does nothing.
    rig.engine.watch_day(&mut worker, Mode::Trial, day(27));
    assert!(ran() && statuses(&rig).len() == 2);
    rig.engine.watch_day(&mut worker, Mode::Stopped, day(28));
    assert!(!ran());

    // Nothing is renewed when nothing is counted.
    let mut wakes = |config: Config, today| {
        rig.engine.set_config(config);
        ran();
        rig.engine.watch_day(&mut worker, Mode::Trial, today);
        ran()
    };
    let uncounted = Config { daily_trades: 0, ..config };
    assert!(!wakes(uncounted.clone(), day(29)));
    assert!(wakes(Config { daily_plat_goal: 100, ..uncounted }, day(30)));
}

#[test]
fn quiet_hours_change_the_status_on_the_hour() {
    let rig = Rig::new("quiet-status", "old");
    let mut worker = offline_worker();
    // The status goes by the real clock: windows around it, wide enough for an
    // hour that turns during the test.
    let hour = Local::now().hour() as u8;
    let window = |from: u8, to: u8, go_invisible| {
        let quiet_hours = planner::QuietHours {
            enabled: true, start_hour: (hour + from) % 24, end_hour: (hour + to) % 24, mute_sounds: true, go_invisible,
        };
        rig.engine.set_config(Config { quiet_hours, ..Config::default() });
        rig.engine.lock().run_now = false;
    };
    let mut look = |mode, hour: u8| {
        rig.engine.watch_quiet(&mut worker, mode, hour % 24);
        statuses(&rig)
    };
    rig.engine.lock().game_running = true;

    window(0, 3, true);
    assert!(look(Mode::Live, hour + 23).is_empty(), "the first look only takes note");
    assert_eq!(look(Mode::Live, hour), ["invisible"]);
    assert_eq!(look(Mode::Live, hour).len(), 1, "once");
    window(6, 9, true);
    assert_eq!(look(Mode::Live, hour), ["invisible", "ingame"]);

    // A trial touches no status, nor do quiet hours that only mute.
    window(0, 3, true);
    assert_eq!(look(Mode::Trial, hour).len(), 2);
    window(0, 3, false);
    assert_eq!(look(Mode::Live, hour).len(), 2);
    assert!(!rig.engine.lock().run_now);

    // What could not be sent is left to a cycle, which is retried.
    rig.engine.wfm.clear_session();
    window(0, 3, true);
    assert_eq!(look(Mode::Live, hour).len(), 2);
    assert!(rig.engine.lock().run_now);
}

#[test]
fn the_last_trade_of_the_day_starts_a_cycle_that_takes_the_buy_orders_down() {
    let rig = Rig::new("last-trade", "old");
    rig.engine.set_config(Config { daily_trades: 2, auto_buy: buying(), ..Config::default() });
    rig.engine.lock().run_now = false;
    let mut worker = offline_worker();
    let mut buy = || {
        rig.engine.on_trade(&mut worker, trade("purchase", &[], 1, 0), Mode::Trial);
        std::mem::take(&mut rig.engine.lock().run_now)
    };
    assert_eq!([buy(), buy(), buy()], [false, true, false]);
}

// ── Bookkeeping at the edges ─────────────────────────────────────────────────

#[test]
fn copies_the_user_closed_on_the_site_do_not_turn_a_sale_into_a_deletion() {
    let rig = Rig::new("site-closed", "old");
    rig.apply(vec![line("flow", Some(0), 10, 3)]).unwrap();
    rig.site.lock().unwrap().orders[0]["quantity"] = json!(2);
    rig.engine.close_sold(&[(listing_key("flow", Some(0), None), 2)], &rig.orders(), &HashMap::new()).unwrap();
    assert!(rig.listed().is_empty() && rig.engine.snapshot().managed.is_empty());
    rig.apply(vec![line("flow", Some(0), 10, 1)]).unwrap();
    assert_eq!(rig.listed(), vec![row("flow", 10, 1)], "sold out, so it may be listed again");
}

#[test]
fn one_listing_that_cannot_be_closed_does_not_keep_the_others_open() {
    let rig = Rig::new("close-rest", "old");
    rig.apply(vec![line("flow", Some(0), 10, 1), line("part", None, 20, 1)]).unwrap();
    let orders = rig.orders();
    // The first one is gone by the time it is closed.
    rig.site.lock().unwrap().orders.remove(0);
    let sold = [(listing_key("flow", Some(0), None), 1), (listing_key("part", None, None), 1)];
    assert!(rig.engine.close_sold(&sold, &orders, &HashMap::new()).unwrap_err().contains("HTTP 404"));
    assert!(rig.listed().is_empty());
}

#[test]
fn a_full_blocklist_drops_its_oldest_entry_and_unblocking_clears_the_strikes() {
    let rig = Rig::new("blocklist", "old");
    sell_flow(&rig);
    let blocked_buyers: Vec<String> = (0..200).map(|i| format!("p{i}")).collect();
    rig.engine.set_config(Config { blocked_buyers, auto_block_lowball_strikes: 2, ..Config::default() });
    let blocked = || rig.engine.snapshot().config.blocked_buyers;

    rig.engine.block_buyer("Manual");
    offer_from(&rig, "Cheap", 5);
    offer_from(&rig, "Cheap", 5);
    let list = blocked();
    assert_eq!((list.len(), list[0].as_str()), (200, "p2"));
    assert_eq!(list[198..], ["Manual", "Cheap"]);

    rig.engine.unblock_buyer("cheap");
    assert_eq!(offer_from(&rig, "Cheap", 5).lowball_strikes, 1);
    assert!(!blocked().contains(&"Cheap".to_string()), "one low offer is not two");
}

#[test]
fn an_absurd_offer_does_not_wrap_around_to_a_small_one() {
    let rig = Rig::new("huge-offer", "old");
    sell_flow(&rig);
    rig.engine.on_whisper(ParsedWfmWhisper {
        incoming: true,
        from: "Bob".into(),
        direction: "sell",
        item: Some("flow".into()),
        price: Some((1 << 32) + 20),
    });
    assert_eq!(rig.engine.snapshot().offers[0].price, u32::MAX);
}

#[test]
fn stock_under_two_game_names_is_added_up() {
    let flow = MarketItem {
        id: "flow".into(), slug: "flow".into(), name: "flow".into(), game_ref: "/L/flow".into(), max_rank: Some(5),
        ..Default::default()
    };
    let catalog = Catalog::from_items(vec![flow]);
    let owned = |amount| source::OwnedItem { name: "flow".into(), amount, ..Default::default() };
    let items = HashMap::from([("/L/flow".to_string(), owned(3)), ("/L/beginner/flow".to_string(), owned(2))]);
    let inventory = Inventory { items, saved_at: now() };
    let stock = stock_by_key(&inventory, &GameData::default(), &catalog, &Config::default());
    assert_eq!(stock, HashMap::from([("flow|0|".to_string(), 5)]));
}

// ── The contract with the frontend ───────────────────────────────────────────

/// The field names of an interface in `src/seller/types.ts`.
fn ts_fields(interface: &str) -> std::collections::BTreeSet<String> {
    let source = include_str!("../../../src/seller/types.ts").replace("\r\n", "\n");
    let start = format!("export interface {interface} {{\n");
    let body = source.split_once(&start).unwrap_or_else(|| panic!("no interface {interface}")).1;
    let body = body.split_once("\n}").unwrap().0;
    // A comment has no single word in front of a colon.
    let name = |line: &str| {
        let name = line.trim().split_once(':')?.0.trim_end_matches('?').to_string();
        name.chars().all(|c| c.is_ascii_alphanumeric()).then_some(name)
    };
    body.lines().filter_map(name).collect()
}

#[test]
fn the_snapshot_has_exactly_the_fields_the_frontend_knows() {
    let rig = Rig::new("contract", "old");
    let snapshot = serde_json::to_value(rig.engine.snapshot()).unwrap();
    let config = &snapshot["config"];
    for (interface, value) in [
        ("SellerState", &snapshot),
        ("SalesSummary", &snapshot["salesSummary"]),
        ("SellerConfig", config),
        ("BuyConfig", &config["autoBuy"]),
        ("QuietHours", &config["quietHours"]),
        ("TradeReserve", &config["tradeReserve"]),
    ] {
        let sent: std::collections::BTreeSet<String> = value.as_object().unwrap().keys().cloned().collect();
        assert_eq!(sent, ts_fields(interface), "{interface}");
    }
    for flag in ["reserveActive", "dailyGoalReached", "inQuietHours", "planUnchanged"] {
        assert!(snapshot[flag].is_boolean(), "{flag}");
    }
    assert!(snapshot["tradesToday"].is_u64() && snapshot["planVersion"].is_u64() && snapshot["managedBuys"].is_array());
}

#[test]
fn chat_redux_add_tab_emits_incoming_whisper_offer_and_ignores_self_initiated_dm() {
    let dir = std::env::temp_dir().join(format!("trader-test-{}-addtab", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let offered = Arc::new(Mutex::new(Vec::<Offer>::new()));
    let seen = offered.clone();
    let engine = Engine::new(
        Arc::new(Wfm::new()),
        dir.clone(),
        Box::new(move |notice| {
            if let Notice::Offer(o) = notice {
                seen.lock().unwrap().push(o);
            }
        }),
    );

    let log_path = dir.join("EE.log");
    std::fs::write(&log_path, "").unwrap();
    let mut reader = GameLogReader::new(LogTail::from_end(log_path.clone()));
    let t0 = Instant::now();

    // Write a real incoming DM tab + a self-initiated DM tab (WHOIS + AddTab) + a public tab.
    let mut file = std::fs::OpenOptions::new().append(true).open(&log_path).unwrap();
    writeln!(
        file,
        "10.000 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: T_EN_EU to index 3\r\n\
         11.000 Net [Info]: IRC out: WHOIS `SelfTarget\r\n\
         11.200 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: FSelfTarget\u{e000} to index 6\r\n\
         12.000 Script [Info]: ChatRedux.lua: ChatRedux::AddTab: Adding tab with channel name: FRealBuyer\u{e006} to index 7\r"
    )
    .unwrap();

    assert!(engine.read_game_log_at(&mut reader, t0));
    assert!(reader.tabs.has_pending(), "incoming DM waits briefly to ensure no outgoing PRIVMSG follows");
    assert!(engine.lock().events.is_empty());

    // After 1 second with no outgoing PRIVMSG, the incoming buyer tab flushes even without new log lines.
    assert!(!engine.read_game_log_at(&mut reader, t0 + Duration::from_secs(1)));
    assert!(!reader.tabs.has_pending());

    let events: Vec<Event> = engine.lock().events.drain(..).collect();
    assert_eq!(events.len(), 1);
    for event in events {
        if let Event::Whisper(w) = event {
            engine.on_whisper(w);
        }
    }

    let got = offered.lock().unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].from, "RealBuyer");
    assert!(got[0].item.is_empty());
    assert_eq!(got[0].price, 0);
    assert!(got[0].accept, "incoming whisper alert plays the accept chime");
    assert_eq!(got[0].reply, "/w RealBuyer Hi! Sure, inviting you now.");

    // Blocked buyers stay silent on AddTab whispers too.
    drop(got);
    engine.block_buyer("BlockedBuyer");
    engine.on_whisper(ParsedWfmWhisper {
        from: "BlockedBuyer".into(),
        item: None,
        price: None,
        direction: "sell",
        incoming: true,
    });
    assert_eq!(offered.lock().unwrap().len(), 1, "blocked buyer must not trigger Offer/sound");

    let _ = std::fs::remove_dir_all(&dir);
}


