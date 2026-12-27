// ==============================================================================
// warframe.market client
// ==============================================================================
//
// `Wfm` is the single seam to warframe.market. A caller names an endpoint and
// gets a result; the rate limits, the Bearer-vs-`JWT` auth scheme, the CSRF
// dance and the blueprint-slug retry quirk all live behind the interface rather
// than in the ~40 command handlers that used to reach for them by hand.
//
// What stays *outside* this module, at the Tauri boundary: acquiring a session
// (the login webview + injected token scrape needs an `AppHandle`), persisting
// it to the OS keyring, the price-prefetch queue and its event emission, and the
// multi-source pricing glue. Those speak to the OS or to the app; `Wfm` speaks
// only WFM.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{BufReader, Read};
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::seller::intel::{percentile, title_case};

const API_BASE: &str = "https://api.warframe.market";
/// warframe.market asks every client to identify itself and never to pose as a
/// browser (wfm-docs, docs/rules/overview.md).
const USER_AGENT: &str = concat!("FrameForgeTrader/", env!("CARGO_PKG_VERSION"));

// ==============================================================================
// Wire types
// ==============================================================================

/// The warframe.market login state — a token bundle, never the credentials that
/// produced it. Held in memory only; the boundary persists it to the keyring.
/// `Debug` is written by hand so that no token reaches a log or a panic message.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct WfmSession {
    pub access_token: String,
    pub refresh_token: String,
    pub client_id: String,
    pub device_id: String,
    pub username: String,
    pub status: String, // "online" | "ingame" | "invisible" | "offline"
    /// v1 JWT captured from the Authorization response header during signin.
    /// v1 endpoints (/v1/auctions/create etc.) require this; they reject v2 OAuth Bearer tokens.
    #[serde(default)]
    pub v1_jwt: String,
}

impl std::fmt::Debug for WfmSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const HIDDEN: &str = "[REDACTED]";
        f.debug_struct("WfmSession")
            .field("access_token", &HIDDEN)
            .field("refresh_token", &HIDDEN)
            .field("client_id", &self.client_id)
            .field("device_id", &self.device_id)
            .field("username", &self.username)
            .field("status", &self.status)
            .field("v1_jwt", &HIDDEN)
            .finish()
    }
}

impl WfmSession {
    pub fn auth_header(&self) -> String {
        format!("Bearer {}", self.access_token)
    }
    /// Auth header for v1 WFM endpoints. WFM v1 uses "JWT <token>" scheme, not Bearer.
    pub fn v1_auth_header(&self) -> String {
        if !self.v1_jwt.is_empty() {
            format!("JWT {}", self.v1_jwt)
        } else {
            format!("Bearer {}", self.access_token)
        }
    }
}

#[derive(serde::Serialize)]
pub struct WfmItem {
    pub id: String,
    pub item_name: String,
    pub url_name: String,
    /// Address of a small picture, when the site has one.
    pub thumb: Option<String>,
}

#[derive(serde::Deserialize)]
pub struct WfmRivenAttribute {
    url_name: String,
    positive: bool,
    value: f64,
}

// ==============================================================================
// Rate limiter
// ==============================================================================
//
// A sliding-window limiter. `try_acquire` records a slot or reports how long to
// sleep; the caller sleeps *after* the lock is released so no request blocks
// another while merely waiting its turn.

pub(crate) struct RateLimiter {
    times: VecDeque<Instant>,
    limit: usize,
    window: Duration,
}

impl RateLimiter {
    pub(crate) fn new(limit: usize, window: Duration) -> Self {
        Self { times: VecDeque::new(), limit, window }
    }

    /// Returns None if a slot is available (and records the timestamp),
    /// or Some(duration) if the caller should sleep before retrying.
    fn try_acquire(&mut self) -> Option<Duration> {
        self.try_acquire_at(Instant::now())
    }

    /// `try_acquire` at a given moment, so tests can choose the timing.
    pub(crate) fn try_acquire_at(&mut self, now: Instant) -> Option<Duration> {
        let wait = self.blocked_for(now);
        if wait.is_none() {
            self.times.push_back(now);
        }
        wait
    }

    /// How long until a slot is free, without taking it.
    fn blocked_for(&mut self, now: Instant) -> Option<Duration> {
        while let Some(&front) = self.times.front() {
            if now.duration_since(front) >= self.window {
                self.times.pop_front();
            } else {
                break;
            }
        }
        if self.times.len() < self.limit {
            None
        } else {
            let oldest = *self.times.front().expect("times.len() >= limit >= 1, so the window is non-empty");
            Some(self.window.saturating_sub(now.duration_since(oldest)) + Duration::from_millis(10))
        }
    }
}

// ==============================================================================
// The client
// ==============================================================================

/// Everything `POST /v2/order` accepts for the items this app sells. Fields the
/// item does not support must be absent, or WFM rejects the order.
#[derive(Clone, Debug)]
pub struct NewOrder {
    pub item_id: String,
    pub order_type: String,
    pub platinum: u32,
    pub quantity: u32,
    pub visible: bool,
    pub rank: Option<u32>,
    pub subtype: Option<String>,
    /// Required for bulk-tradable items, forbidden otherwise.
    pub per_trade: Option<u32>,
}

pub struct Wfm {
    /// `API_BASE`, except in tests.
    base: String,
    session: Mutex<Option<WfmSession>>,
    /// General limit: ≤3 requests/second across every WFM endpoint.
    limiter: Mutex<RateLimiter>,
    /// Contract limit: ≤10 requests/minute for /v1/auctions/... (rivens, liches, sisters).
    auction_limiter: Mutex<RateLimiter>,
    /// Shared agent so every request — not just the few call sites that set
    /// their own `.timeout()` — has a ceiling. A stalled connection on an
    /// unbounded one would otherwise hang its caller forever, the same way a
    /// stalled updater download used to (see CHANGELOG v4.9.1).
    agent: ureq::Agent,
    /// Statuses a test instance was asked to set, in order.
    #[cfg(test)]
    pub(crate) sent_statuses: Mutex<Vec<String>>,
}

impl Default for Wfm {
    fn default() -> Self {
        // ureq is built without its default rustls backend, so HTTPS only works
        // through the connector given here (the same TLS stack tungstenite uses).
        let tls = native_tls::TlsConnector::new().expect("the system TLS library initialises");
        Self {
            base: API_BASE.into(),
            session: Mutex::new(None),
            limiter: Mutex::new(RateLimiter::new(3, Duration::from_secs(1))),
            auction_limiter: Mutex::new(RateLimiter::new(10, Duration::from_secs(60))),
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(20))
                .tls_connector(Arc::new(tls))
                // Holds for redirects too. Tests talk to local plain-HTTP servers.
                .https_only(!cfg!(test))
                .build(),
            #[cfg(test)]
            sent_statuses: Mutex::default(),
        }
    }
}

impl Wfm {
    pub fn new() -> Self {
        Self::default()
    }

    // ── Rate limiting (internal) ──────────────────────────────────────────────

    /// Block until the general 3/sec budget allows another request.
    fn wait(&self) {
        loop {
            let sleep_dur = self.limiter.lock().unwrap_or_else(|e| e.into_inner()).try_acquire();
            match sleep_dur {
                None => break,
                Some(d) => std::thread::sleep(d),
            }
        }
    }

    /// Block until both the general 3/sec and the auction 10/min budgets allow one.
    fn auction_wait(&self) {
        while let Some(d) = self.try_acquire_auction() {
            std::thread::sleep(d);
        }
    }

    /// Take a slot in both budgets at once, or neither. A general slot taken
    /// before a long wait for the auction budget would be stale when the request
    /// is finally sent, letting concurrent callers exceed 3/sec.
    fn try_acquire_auction(&self) -> Option<Duration> {
        let mut auction = self.auction_limiter.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = auction.blocked_for(Instant::now()) {
            return Some(d);
        }
        if let Some(d) = self.limiter.lock().unwrap_or_else(|e| e.into_inner()).try_acquire() {
            return Some(d);
        }
        auction.times.push_back(Instant::now());
        None
    }

    /// A client logged in to a stand-in server.
    #[cfg(test)]
    pub fn for_test(base: String) -> Self {
        let wfm = Self { base, ..Self::default() };
        wfm.set_session(WfmSession {
            access_token: "old".into(),
            refresh_token: "refresh".into(),
            client_id: String::new(),
            device_id: String::new(),
            username: "me".into(),
            status: "invisible".into(),
            v1_jwt: String::new(),
        });
        wfm
    }

    // ── Request building (internal) ───────────────────────────────────────────

    fn request(&self, method: &str, path: &str, auth_header: &str) -> ureq::Request {
        let url = format!("{}{}", self.base, path);
        let req = match method {
            "POST" => self.agent.post(&url),
            "PUT" => self.agent.put(&url),
            "PATCH" => self.agent.patch(&url),
            "DELETE" => self.agent.delete(&url),
            _ => self.agent.get(&url),
        };
        req.set("Authorization", auth_header)
            .set("Content-Type", "application/json")
            .set("Accept", "application/json")
            .set("language", "en")
            .set("platform", "pc")
            .set("User-Agent", USER_AGENT)
    }

    #[tracing::instrument(level = "debug", skip_all, fields(method = %method, path = %path))]
    fn call(&self, method: &str, path: &str, auth_header: &str) -> Result<ureq::Response, String> {
        self.request(method, path, auth_header).call().map_err(http_error)
    }

    #[tracing::instrument(level = "debug", skip_all, fields(method = %method, path = %path))]
    fn send_json(
        &self,
        method: &str,
        path: &str,
        auth_header: &str,
        body: impl serde::Serialize,
    ) -> Result<ureq::Response, String> {
        self.request(method, path, auth_header).send_json(body).map_err(http_error)
    }

    // ── Auth derivation (internal) ────────────────────────────────────────────

    /// Bearer auth header, or an error when there is no session.
    fn auth(&self) -> Result<String, String> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.auth_header())
            .ok_or_else(|| "Not logged in to warframe.market".into())
    }

    /// v1 ("JWT ...") auth header, or an error when there is no session.
    fn v1_auth(&self) -> Result<String, String> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.v1_auth_header())
            .ok_or_else(|| "Not logged in to warframe.market".into())
    }

    /// Bearer auth header when logged in, or `None` — for read endpoints that
    /// work anonymously but return richer data with a session.
    fn auth_opt(&self) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.auth_header())
    }

    /// The raw access token, or an error when there is no session.
    fn access_token(&self) -> Result<String, String> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.access_token.clone())
            .ok_or_else(|| "Not logged in".into())
    }

    // ── Session lifecycle ─────────────────────────────────────────────────────

    fn set_session(&self, s: WfmSession) {
        *self.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    }

    pub fn clear_session(&self) {
        *self.session.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// (username, status) for the current session, or None if not logged in.
    pub fn identity(&self) -> Option<(String, String)> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| (s.username.clone(), s.status.clone()))
    }

    /// Serialize the current token bundle to the JSON shape the boundary saves.
    pub fn token_json(&self) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| {
                serde_json::json!({
                    "accessToken":  s.access_token,
                    "refreshToken": s.refresh_token,
                    "clientId":     s.client_id,
                    "deviceId":     s.device_id,
                    "v1Jwt":        s.v1_jwt,
                })
                .to_string()
            })
    }

    /// Overwrite the in-memory status so `identity()` reflects a status change.
    fn set_cached_status(&self, status: String) {
        if let Some(s) = self.session.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            s.status = status;
        }
    }

    /// GET /v2/me with a Bearer token and return the parsed body. The three
    /// callers that validate a token *before* it lives in the session can't route
    /// through `self.call` (which reads the token from the session), so they share
    /// this instead. `err_ctx` prefixes the failure string each caller wants.
    fn me(&self, access_token: &str, err_ctx: &str) -> Result<serde_json::Value, String> {
        self.wait();
        let response = self.agent
            .get(&format!("{}/v2/me", self.base))
            .set("Authorization", &format!("Bearer {}", access_token))
            .set("language", "en")
            .set("platform", "pc")
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| redact_sensitive(&format!("{}: {}", err_ctx, e)))?;
        read_json_streaming(response)
    }

    /// Restore a session from a saved token JSON string, validating via /v2/me.
    /// Returns (username, status).
    pub fn restore_from_json(&self, jwt: &str) -> Result<(String, String), String> {
        // Backward compat: an old save was the bare access token, not a JSON bundle.
        let data: serde_json::Value =
            serde_json::from_str(jwt).unwrap_or_else(|_| serde_json::json!({ "accessToken": jwt }));
        let access_token = data["accessToken"].as_str().unwrap_or(jwt).to_string();
        let refresh_token = data["refreshToken"].as_str().unwrap_or("").to_string();
        let client_id = data["clientId"].as_str().unwrap_or("").to_string();
        let device_id = data["deviceId"].as_str().unwrap_or("").to_string();
        let v1_jwt = data["v1Jwt"].as_str().unwrap_or("").to_string();

        let json = self.me(&access_token, "401")?;
        let username = json["data"]["ingameName"].as_str().unwrap_or("Tenno").to_string();
        let status = json["data"]["status"].as_str().unwrap_or("offline").to_string();

        self.set_session(WfmSession {
            access_token,
            refresh_token,
            client_id,
            device_id,
            username: username.clone(),
            status: status.clone(),
            v1_jwt,
        });
        Ok((username, status))
    }

    /// Log in via v1 signin (current recommended method per WFM Discord).
    /// The token arrives in the set-cookie header as "JWT=eyJ...".
    /// Returns the ingame username.
    pub fn login(&self, email: &str, password: &str) -> Result<String, String> {
        let body = serde_json::json!({ "email": email, "password": password });
        self.wait();
        let resp = self.agent
            .post(&format!("{}/v1/auth/signin", self.base))
            .set("Content-Type", "application/json")
            .set("Authorization", "JWT")
            .set("User-Agent", USER_AGENT)
            .send_string(&body.to_string())
            // The status line only: a response body could echo the e-mail back.
            .map_err(|e| redact_sensitive(&format!("Login failed: {}", e)))?;

        let token = resp
            .header("set-cookie")
            .and_then(|h| h.split(';').next())
            .and_then(|s| s.strip_prefix("JWT="))
            .map(|s| s.to_string())
            .ok_or("No JWT token in response cookies")?;

        let json: serde_json::Value = read_json_streaming(resp)?;
        let username = json["payload"]["user"]["ingame_name"].as_str().unwrap_or("Tenno").to_string();
        let status = json["payload"]["user"]["status"].as_str().unwrap_or("offline").to_string();

        self.set_session(WfmSession {
            v1_jwt: token.clone(), // v1 login: JWT is the auth token for v1 endpoints
            access_token: token,
            refresh_token: String::new(),
            client_id: String::new(),
            device_id: String::new(),
            username: username.clone(),
            status,
        });
        Ok(username)
    }

    /// Use the stored refresh token to silently mint a new access token.
    pub fn refresh(&self) -> Result<(), String> {
        let (refresh_token, client_id, device_id) = {
            let lock = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let s = lock.as_ref().ok_or("Not logged in")?;
            (s.refresh_token.clone(), s.client_id.clone(), s.device_id.clone())
        };
        if refresh_token.is_empty() {
            return Err("No refresh token".into());
        }
        let body = serde_json::json!({
            "grantType": "refresh_token",
            "clientId": client_id,
            "deviceId": device_id,
            "refreshToken": refresh_token,
        });
        self.wait();
        let response = self.agent
            .post(&format!("{}/auth/refresh", self.base))
            .set("Content-Type", "application/json")
            .set("User-Agent", USER_AGENT)
            .send_string(&body.to_string())
            .map_err(|e| redact_sensitive(&format!("Refresh: {}", e)))?;
        let json: serde_json::Value = read_json_streaming(response)?;
        let new_access = json["data"]["accessToken"].as_str().ok_or("No accessToken")?.to_string();
        let new_refresh = json["data"]["refreshToken"].as_str().unwrap_or(&refresh_token).to_string();
        let mut lock = self.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = lock.as_mut() {
            s.access_token = new_access;
            s.refresh_token = new_refresh;
        }
        Ok(())
    }

    /// Fetch the user's actual current status from WFM (/v2/me).
    /// Returns one of: "online" | "ingame" | "invisible" | "offline".
    pub fn fetch_status(&self) -> Result<String, String> {
        let token = self.access_token()?;
        let json = self.me(&token, "Status fetch")?;
        Ok(json["data"]["status"].as_str().unwrap_or("offline").to_string())
    }

    /// Set WFM online status via WebSocket. Connects, authenticates, sends the
    /// status with a 6-hour duration (so it persists after disconnect), then
    /// closes. Values: "online" | "ingame" | "invisible".
    pub fn set_status(&self, status: &str) -> Result<(), String> {
        // The socket sends the token, and WFM's error payload is passed on.
        self.send_status(status).map_err(|e| redact_sensitive(&e))
    }

    fn send_status(&self, status: &str) -> Result<(), String> {
        if !["online", "ingame", "invisible"].contains(&status) {
            return Err("Status must be: online, ingame, or invisible".into());
        }
        let token = self.access_token()?;
        // A test instance points elsewhere and has no socket: remember instead.
        #[cfg(test)]
        if self.base != API_BASE {
            self.sent_statuses.lock().unwrap().push(status.to_string());
            self.set_cached_status(status.to_string());
            return Ok(());
        }
        let status_for_ws = status.to_string();

        use tungstenite::{client::IntoClientRequest, stream::MaybeTlsStream, Message};
        use std::net::TcpStream;

        const HOST: &str = "ws.warframe.market:443";
        const RW_TIMEOUT: Duration = Duration::from_secs(5);

        let addr = HOST
            .parse::<std::net::SocketAddr>()
            .or_else(|_| {
                use std::net::ToSocketAddrs;
                HOST.to_socket_addrs()?
                    .next()
                    .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no addr"))
            })
            .map_err(|e| format!("DNS: {}", e))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
            .map_err(|e| format!("TCP connect: {}", e))?;
        tcp.set_read_timeout(Some(RW_TIMEOUT)).ok();
        tcp.set_write_timeout(Some(RW_TIMEOUT)).ok();

        let mut req = "wss://ws.warframe.market/socket"
            .into_client_request()
            .map_err(|e| format!("WS request: {}", e))?;
        // WFM's WS gateway requires the "wfm" subprotocol and rejects the handshake
        // (HTTP 403) without it — see docs/websockets/overview.mdx in 42bytes-team/wfm-docs.
        req.headers_mut().insert(
            "Sec-WebSocket-Protocol",
            "wfm".parse().map_err(|e| format!("WS header: {}", e))?,
        );
        // WFM's third-party client rules require a descriptive User-Agent identifying
        // the app, or the connection may be blocked — see docs/rules/overview.md.
        req.headers_mut().insert(
            "User-Agent",
            USER_AGENT.parse().map_err(|e| format!("WS header: {}", e))?,
        );
        let (mut ws, _) = tungstenite::client_tls(req, tcp).map_err(|e| format!("WS connect: {}", e))?;

        match ws.get_ref() {
            MaybeTlsStream::Plain(s) => {
                let _ = s.set_read_timeout(Some(RW_TIMEOUT));
            }
            MaybeTlsStream::NativeTls(s) => {
                let _ = s.get_ref().set_read_timeout(Some(RW_TIMEOUT));
            }
            _ => {}
        }

        let send = |ws: &mut tungstenite::WebSocket<_>, route: &str, payload: serde_json::Value| {
            let msg = serde_json::json!({ "route": route, "payload": payload, "id": route }).to_string();
            ws.send(Message::Text(msg.into())).map_err(|e| format!("WS send: {}", e))
        };

        let wait_for = |ws: &mut tungstenite::WebSocket<_>, ok_route: &str, err_route: &str| -> Result<(), String> {
            for _ in 0..20 {
                match ws.read() {
                    Ok(Message::Text(text)) => {
                        let v: serde_json::Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                        let route = v["route"].as_str().unwrap_or("");
                        if route == ok_route {
                            return Ok(());
                        }
                        if route == err_route {
                            return Err(format!("WFM error: {}", v["payload"]));
                        }
                    }
                    Err(e) => return Err(format!("WS read: {}", e)),
                    _ => {}
                }
            }
            Err("WS response timeout".into())
        };

        send(&mut ws, "@wfm|cmd/auth/signIn", serde_json::json!({ "token": token }))?;
        wait_for(&mut ws, "@wfm|cmd/auth/signIn:ok", "@wfm|cmd/auth/signIn:error")?;

        send(
            &mut ws,
            "@wfm|cmd/status/set",
            serde_json::json!({ "status": status_for_ws, "duration": 21600 }),
        )?;
        wait_for(&mut ws, "@wfm|cmd/status/set:ok", "@wfm|cmd/status/set:error")?;

        let _ = ws.close(None);
        self.set_cached_status(status.to_string());
        Ok(())
    }

    // ── Orders ────────────────────────────────────────────────────────────────

    /// Current buy + sell orders for an item, each sorted best-first and capped
    /// at 15. When `mod_rank` or `subtype` is set, only orders for that rank or
    /// subtype (relic refinement, riven state, …) are kept.
    pub fn item_orders(
        &self,
        url_name: &str,
        mod_rank: Option<u32>,
        subtype: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        self.item_orders_capped(url_name, mod_rank, subtype, 15)
    }

    /// `item_orders` without the cap, from the same single request. The cap
    /// keeps ingame users first, so it would hide a cheaper online one from a
    /// price watch.
    pub fn item_orders_uncapped(
        &self,
        url_name: &str,
        mod_rank: Option<u32>,
        subtype: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        self.item_orders_capped(url_name, mod_rank, subtype, usize::MAX)
    }

    fn item_orders_capped(
        &self,
        url_name: &str,
        mod_rank: Option<u32>,
        subtype: Option<&str>,
        cap: usize,
    ) -> Result<serde_json::Value, String> {
        validate_path_segment(url_name, "item name")?;
        let auth = self.auth_opt();
        self.wait();
        let mut req = self.agent
            .get(&format!("{}/v2/orders/item/{}", self.base, url_name))
            .set("language", "en")
            .set("platform", "pc")
            .set("User-Agent", USER_AGENT);
        if let Some(ref h) = auth {
            req = req.set("Authorization", h);
        }
        let response = req.call().map_err(|e| format!("orders: {}", e))?;
        parse_item_orders_reader(response.into_reader(), mod_rank, subtype, cap)
    }

    /// The internal WFM item detail for a slug (needed to create orders). The
    /// caller enriches it further; `Wfm` returns only what the wire gives.
    pub fn item_info(&self, url_name: &str) -> Result<serde_json::Value, String> {
        validate_path_segment(url_name, "item name")?;
        let auth = self.auth_opt().unwrap_or_default();
        self.wait();
        let response = self
            .call("GET", &format!("/v2/items/{}", url_name), &auth)
            .map_err(|e| format!("Item info: {}", e))?;
        read_json_streaming::<serde_json::Value>(response).map(|j| j["data"].clone())
    }

    /// The authenticated user's active buy + sell orders.
    pub fn my_orders(&self) -> Result<serde_json::Value, String> {
        let auth = self.auth()?;
        self.wait();
        let response = self.call("GET", "/v2/orders/my", &auth).map_err(|e| format!("Get orders: {}", e))?;
        read_json_streaming::<serde_json::Value>(response).map(|j| j["data"].clone())
    }

    /// How the user's visible orders compare with those of ingame rivals. Only
    /// reads: a new price is set by `update_order`, when the user asks for it.
    ///
    /// `slugs` maps item ids to slugs, since an order names its item by id. An
    /// order that could not be compared (unknown item, failed request, past
    /// [`MAX_AUDIT_GROUPS`]) is left out.
    pub fn audit_my_orders(&self, slugs: &HashMap<String, String>) -> Result<Vec<OrderAuditItem>, String> {
        let (username, _) = self.identity().ok_or("Not logged in to warframe.market")?;
        let orders = self.my_orders()?;

        // Orders of one variant share a single request.
        type Variant<'a> = (&'a str, Option<u32>, Option<&'a str>);
        let mut groups: Vec<(Variant, Vec<&serde_json::Value>)> = Vec::new();
        for order in orders.as_array().into_iter().flatten() {
            let listed = order["visible"] == true && (order["type"] == "sell" || order["type"] == "buy");
            if !listed || order["id"].as_str().is_none() || unit_platinum(order).is_none() {
                continue;
            }
            let id = order["itemId"].as_str().or_else(|| order["item"]["id"].as_str());
            let Some(slug) = id.and_then(|id| slugs.get(id)).map(String::as_str).or_else(|| order["item"]["slug"].as_str())
            else {
                continue;
            };
            let variant = (slug, json_u32(&order["rank"]), order["subtype"].as_str());
            match groups.iter().position(|(v, _)| *v == variant) {
                Some(i) => groups[i].1.push(order),
                None if groups.len() < MAX_AUDIT_GROUPS => groups.push((variant, vec![order])),
                None => {}
            }
        }

        let mut report = Vec::new();
        let mut failures = 0;
        for ((slug, rank, subtype), members) in groups {
            match self.item_orders_uncapped(slug, rank, subtype) {
                Ok(book) => report.extend(members.iter().map(|o| evaluate_order_health(o, slug, &book, &username))),
                Err(e) => {
                    failures += 1;
                    // One bad item must not cost the whole report, but with the
                    // site down every further request would run into its timeout.
                    if failures == MAX_AUDIT_FAILURES {
                        if report.is_empty() {
                            return Err(e);
                        }
                        break;
                    }
                }
            }
        }
        if report.is_empty() && failures > 0 {
            return Err("Rakip ilanlar alınamadı, biraz sonra yeniden dene.".into());
        }
        Ok(report)
    }

    /// Create a buy or sell order.
    pub fn create_order(&self, order: &NewOrder) -> Result<serde_json::Value, String> {
        if !matches!(order.order_type.as_str(), "sell" | "buy") {
            return Err("Order type must be: sell or buy".into());
        }
        let auth = self.auth()?;
        let body = order_body(order);
        self.wait();
        let response = self
            .send_json("POST", "/v2/order", &auth, &body)
            .map_err(|e| format!("Create order: {}", e))?;
        read_json_streaming::<serde_json::Value>(response).map(|j| j["data"].clone())
    }

    /// Update an order's price, quantity, or visibility.
    pub fn update_order(
        &self,
        order_id: &str,
        platinum: u32,
        quantity: u32,
        visible: bool,
    ) -> Result<serde_json::Value, String> {
        validate_path_segment(order_id, "order id")?;
        let auth = self.auth()?;
        let body = serde_json::json!({ "platinum": platinum, "quantity": quantity, "visible": visible });
        self.wait();
        let response = self
            .send_json("PATCH", &format!("/v2/order/{}", order_id), &auth, &body)
            .map_err(|e| format!("Update order: {}", e))?;
        read_json_streaming::<serde_json::Value>(response).map(|j| j["data"].clone())
    }

    /// Delete an order.
    pub fn delete_order(&self, order_id: &str) -> Result<(), String> {
        validate_path_segment(order_id, "order id")?;
        let auth = self.auth()?;
        self.wait();
        self.call("DELETE", &format!("/v2/order/{}", order_id), &auth)
            .map_err(|e| format!("Delete order: {}", e))?;
        Ok(())
    }

    /// Record a sale or purchase against an order. WFM decrements the quantity
    /// and removes a fully completed order while retaining transaction history.
    pub fn close_order(&self, order_id: &str, quantity: u32) -> Result<serde_json::Value, String> {
        validate_path_segment(order_id, "order id")?;
        let auth = self.auth()?;
        let body = serde_json::json!({ "quantity": quantity });
        self.wait();
        let response = self
            .send_json("POST", &format!("/v2/order/{}/close", order_id), &auth, &body)
            .map_err(|e| format!("Close order: {}", e))?;
        read_json_streaming::<serde_json::Value>(response).map(|j| j["data"].clone())
    }

    // ── Riven auctions (v1) ───────────────────────────────────────────────────

    /// Known riven attribute url_names, scraped from live auction listings
    /// (/v1/riven/attributes was removed by WFM).
    pub fn riven_attributes(&self) -> Result<Vec<String>, String> {
        self.auction_wait();
        let response = self.agent
            .get(&format!("{}/v1/auctions/search", self.base))
            .query("type", "riven")
            .set("language", "en")
            .set("platform", "pc")
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| format!("Search: {}", e))?;
        let json: serde_json::Value = read_json_streaming(response)?;
        let mut seen = std::collections::HashSet::new();
        if let Some(auctions) = json["payload"]["auctions"].as_array() {
            for auction in auctions {
                if let Some(attrs) = auction["item"]["attributes"].as_array() {
                    for attr in attrs {
                        if let Some(url) = attr["url_name"].as_str() {
                            seen.insert(url.to_string());
                        }
                    }
                }
            }
        }
        let mut list: Vec<String> = seen.into_iter().collect();
        list.sort();
        Ok(list)
    }

    /// The cheapest live direct-sale riven auctions for one weapon (public
    /// data, no session), at most [`MAX_RIVEN_RESULTS`], trimmed to what the UI
    /// shows.
    pub fn search_riven_auctions(&self, weapon_url_name: &str) -> Result<serde_json::Value, String> {
        validate_path_segment(weapon_url_name, "weapon name")?;
        // It goes into the query, where `&` would start another field.
        if weapon_url_name.contains('&') {
            return Err("Invalid weapon name".into());
        }
        self.auction_wait();
        let url = format!(
            "{}/v1/auctions/search?type=riven&weapon_url_name={weapon_url_name}&sort_by=price_asc&buyout_policy=direct",
            self.base
        );
        let response = self
            .agent
            .get(&url)
            .set("language", "en")
            .set("platform", "pc")
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| format!("Riven search: {}", http_error(e)))?;
        Ok(compact_riven_auctions(read_json_streaming(response)?))
    }

    /// The live direct-sale auctions of Kuva Lich (`"lich"`) or Tenet Sister
    /// (`"sister"`) weapons, as [`compact_adversary_auctions`] sums them up. One
    /// request, and none at all for a value warframe.market would not know.
    pub fn search_adversary_auctions(
        &self,
        kind: &str,
        weapon: Option<&str>,
        element: Option<&str>,
        has_ephemera: Option<bool>,
        min_damage: Option<u32>,
    ) -> Result<serde_json::Value, String> {
        if !["lich", "sister"].contains(&kind) {
            return Err("Invalid adversary kind".into());
        }
        let mut url = format!("{}/v1/auctions/search?type={kind}&sort_by=price_asc&buyout_policy=direct", self.base);
        if let Some(w) = weapon {
            validate_path_segment(w, "weapon name")?;
            if w.contains('&') {
                return Err("Invalid weapon name".into());
            }
            url.push_str(&format!("&weapon_url_name={w}"));
        }
        if let Some(e) = element {
            if !ADVERSARY_ELEMENTS.contains(&e) {
                return Err("Invalid element".into());
            }
            url.push_str(&format!("&element={e}"));
        }
        if let Some(has) = has_ephemera {
            url.push_str(&format!("&having_ephemera={has}"));
        }
        if let Some(d) = min_damage {
            url.push_str(&format!("&damage_min={}", d.clamp(25, 60)));
        }
        self.auction_wait();
        let response = self
            .agent
            .get(&url)
            .set("language", "en")
            .set("platform", "pc")
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| format!("Lich/Sister search: {}", http_error(e)))?;
        Ok(compact_adversary_auctions(kind, &read_json_streaming(response)?))
    }

    /// Post a revealed riven as an auction. Returns the full response JSON; the
    /// caller extracts the new auction id for its own bookkeeping.
    #[allow(clippy::too_many_arguments)]
    pub fn create_riven_auction(
        &self,
        weapon_url_name: &str,
        riven_name: &str,
        mastery_level: u32,
        mod_rank: u8,
        re_rolls: u32,
        polarity: &str,
        attributes: &[WfmRivenAttribute],
        starting_price: u32,
        buyout_price: Option<u32>,
        minimal_reputation: u32,
        note: &str,
        visible: bool,
        is_direct_sell: bool,
    ) -> Result<serde_json::Value, String> {
        let auth = self.v1_auth()?;
        let attrs: Vec<serde_json::Value> = attributes
            .iter()
            .map(|a| serde_json::json!({ "url_name": a.url_name, "positive": a.positive, "value": a.value }))
            .collect();
        let mut payload = serde_json::json!({
            "item": {
                "type": "riven",
                "weapon_url_name": weapon_url_name,
                "name": riven_name,
                "mastery_level": mastery_level,
                "mod_rank": mod_rank,
                "re_rolls": re_rolls,
                "polarity": polarity,
                "attributes": attrs,
            },
            "starting_price": starting_price,
            "minimal_reputation": minimal_reputation,
            "note": note,
            "visible": visible,
            "is_direct_sell": is_direct_sell,
        });
        // WFM v1 requires buyout_price to be present (null = no buyout).
        payload["buyout_price"] = serde_json::json!(buyout_price);
        self.auction_wait();
        let resp = self
            .send_json("POST", "/v1/auctions/create", &auth, payload)
            .map_err(auction_error("Create riven auction"))?;
        read_json_named(resp, "Parse auction response")
    }

    /// Switch an auction between Auction and Direct Sale by close-and-recreate
    /// (WFM's update endpoint won't change is_direct_sell). Fetches the full
    /// entry first so attributes and polarity carry over. Returns the auction
    /// that now stands in for `auction_id`. When WFM rejected the new type,
    /// that is the original listing put back, together with the rejection
    /// reason — the old auction is closed before the new one is attempted, so
    /// a straight `?` on the create would otherwise leave the riven unlisted.
    pub fn switch_riven_type(
        &self,
        auction_id: &str,
        new_is_direct_sell: bool,
        starting_price: u32,
        buyout_price: Option<u32>,
        visible: bool,
    ) -> Result<(serde_json::Value, Option<String>), String> {
        validate_path_segment(auction_id, "auction id")?;
        let auth = self.v1_auth()?;

        // Fetch the full detail so every field (attributes, polarity, ...) carries over.
        self.auction_wait();
        let response = self
            .call("GET", &format!("/v1/auctions/entry/{}", auction_id), &auth)
            .map_err(auction_error("Fetch auction"))?;
        let entry: serde_json::Value = read_json_named(response, "Parse auction entry")?;

        let auction = &entry["payload"]["auction"];
        let item = &auction["item"];
        let item_payload = serde_json::json!({
            "type":            "riven",
            "weapon_url_name": item["weapon_url_name"],
            "name":            item["name"],
            "mastery_level":   item["mastery_level"],
            "mod_rank":        item["mod_rank"],
            "re_rolls":        item["re_rolls"],
            "polarity":        item["polarity"],
            "attributes":      item["attributes"],
        });
        let note = auction["note"].as_str().unwrap_or("").to_string();
        let minimal_reputation = auction["minimal_reputation"].as_u64().unwrap_or(0) as u32;

        // Close the old auction.
        self.auction_wait();
        self.call("PUT", &format!("/v1/auctions/entry/{}/close", auction_id), &auth)
            .map_err(auction_error("Delete auction"))?;

        let create = |starting_price: u32, buyout_price: Option<u32>, visible: bool, is_direct_sell: bool| -> Result<serde_json::Value, String> {
            let mut payload = serde_json::json!({
                "item":               item_payload,
                "starting_price":     starting_price,
                "minimal_reputation": minimal_reputation,
                "note":               note,
                "visible":            visible,
                "is_direct_sell":     is_direct_sell,
            });
            payload["buyout_price"] = serde_json::json!(buyout_price);
            self.auction_wait();
            let response = self
                .send_json("POST", "/v1/auctions/create", &auth, payload)
                .map_err(auction_error("Create riven auction"))?;
            read_json_named(response, "Parse auction response")
        };

        // Create the replacement with the chosen type.
        let rejected = match create(starting_price, buyout_price, visible, new_is_direct_sell) {
            Ok(json) => return Ok((json, None)),
            Err(e) => e,
        };
        // The old listing is already closed. Put it back as it was, so a
        // rejected switch does not leave the riven unlisted.
        let (orig_starting, orig_buyout, orig_visible, orig_direct_sell) =
            original_riven_listing_params(auction, starting_price, visible, new_is_direct_sell);
        match create(orig_starting, orig_buyout, orig_visible, orig_direct_sell) {
            Ok(json) => Ok((json, Some(format!("{rejected}. The listing was put back unchanged.")))),
            Err(e) => Err(format!("{rejected}. The old listing is closed and could not be put back: {e}")),
        }
    }

    /// Close (delete) a riven auction.
    pub fn delete_auction(&self, auction_id: &str) -> Result<(), String> {
        validate_path_segment(auction_id, "auction id")?;
        let auth = self.v1_auth()?;
        self.auction_wait();
        self.call("PUT", &format!("/v1/auctions/entry/{}/close", auction_id), &auth)
            .map_err(auction_error("Delete auction"))?;
        Ok(())
    }

    /// Update an auction's starting price, buyout price, and visibility.
    /// `buyout_price = None` clears the buyout.
    pub fn update_auction(
        &self,
        auction_id: &str,
        starting_price: u32,
        buyout_price: Option<u32>,
        visible: bool,
    ) -> Result<(), String> {
        validate_path_segment(auction_id, "auction id")?;
        let auth = self.v1_auth()?;
        let mut body = serde_json::json!({ "starting_price": starting_price, "visible": visible });
        body["buyout_price"] = buyout_price.map_or(serde_json::Value::Null, |v| serde_json::json!(v));
        self.auction_wait();
        self.send_json("PUT", &format!("/v1/auctions/entry/{}", auction_id), &auth, body)
            .map_err(auction_error("Update auction"))?;
        Ok(())
    }

    /// Toggle an auction's visibility.
    pub fn set_auction_visible(&self, auction_id: &str, visible: bool) -> Result<(), String> {
        validate_path_segment(auction_id, "auction id")?;
        let auth = self.v1_auth()?;
        self.auction_wait();
        self.send_json(
            "PUT",
            &format!("/v1/auctions/entry/{}", auction_id),
            &auth,
            serde_json::json!({ "visible": visible }),
        )
        .map_err(auction_error("Set auction visibility"))?;
        Ok(())
    }

    /// The current user's riven auctions. Phase 1 hits the profile endpoint
    /// (visible auctions); phase 2 fetches each stored id not already returned
    /// (hidden auctions FrameForge created), skipping closed ones.
    ///
    /// The second value lists the stored ids that are gone for good — closed, or
    /// unknown to WFM (HTTP 404) — so the caller can forget them. Any other
    /// failure keeps the id: it is the only way back to a hidden auction.
    pub fn my_riven_auctions(&self, stored_ids: &[String]) -> Result<(serde_json::Value, Vec<String>), String> {
        let (v1_auth, username) = {
            let lock = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let s = lock.as_ref().ok_or("Not logged in to warframe.market")?;
            (s.v1_auth_header(), s.username.clone())
        };
        validate_path_segment(&username, "username")?;

        self.auction_wait();
        let response = self
            .call("GET", &format!("/v1/profile/{}/auctions", username), &v1_auth)
            .map_err(|e| format!("Fetch auctions: {}", e))?;
        let mut profile_resp: serde_json::Value = read_json_named(response, "Parse auctions")?;

        let mut auctions = match profile_resp["payload"]["auctions"].take() {
            serde_json::Value::Array(auctions) => auctions,
            _ => Vec::new(),
        };
        let is_closed = |auction: &serde_json::Value| auction["closed"].as_bool().unwrap_or(false);
        let mut gone = Vec::new();

        for id in stored_ids {
            if let Some(listed) = auctions.iter().find(|a| a["id"].as_str() == Some(id)) {
                if is_closed(listed) {
                    gone.push(id.clone());
                }
                continue;
            }
            // A damaged saved id is forgotten, never put into an address.
            if validate_path_segment(id, "auction id").is_err() {
                gone.push(id.clone());
                continue;
            }
            self.auction_wait();
            let mut entry: serde_json::Value = match self.call("GET", &format!("/v1/auctions/entry/{}", id), &v1_auth) {
                Ok(r) => match read_json_streaming(r) {
                    Ok(j) => j,
                    Err(_) => continue,
                },
                Err(e) => {
                    if e.starts_with("HTTP 404") {
                        gone.push(id.clone());
                    }
                    continue;
                }
            };
            let auction = entry["payload"]["auction"].take();
            if is_closed(&auction) {
                gone.push(id.clone());
            } else if auction.is_object() {
                auctions.push(auction);
            }
        }
        Ok((serde_json::json!({ "payload": { "auctions": auctions } }), gone))
    }

    // ── Catalogue and market data (public, no session) ────────────────────────

    /// Download a file over the shared agent. For other hosts only: it takes no
    /// rate-limit slot, so warframe.market endpoints must not go through here.
    pub fn get_bytes(&self, url: &str, timeout: Duration) -> Result<Vec<u8>, String> {
        let secure = url.starts_with("https://");
        #[cfg(test)]
        let secure = secure || url.starts_with("http://127.0.0.1:") || url.starts_with("http://[::1]:");
        if !secure {
            return Err("Refused: only https downloads are allowed".into());
        }
        let response = self
            .agent
            .get(url)
            .timeout(timeout)
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(http_error)?;
        read_body(response)
    }

    fn get_public(&self, path: &str) -> Result<serde_json::Value, String> {
        read_json_streaming(self.public_response(path)?)
    }

    fn public_response(&self, path: &str) -> Result<ureq::Response, String> {
        self.wait();
        self.agent
            .get(&format!("{}{}", self.base, path))
            .set("language", "en")
            .set("platform", "pc")
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(http_error)
    }

    /// The full tradable item list, exactly as WFM sends it. Left unparsed so
    /// that callers can read just what they keep.
    pub fn items_raw_bytes(&self) -> Result<Vec<u8>, String> {
        read_body(self.public_response("/v2/items")?)
    }

    /// Closed-sale statistics (48 hours and 90 days) for one item, unparsed.
    pub fn sales_statistics_bytes(&self, slug: &str) -> Result<Vec<u8>, String> {
        validate_path_segment(slug, "item name")?;
        read_body(self.public_response(&format!("/v1/items/{}/statistics", slug))?)
    }

    /// The best five sell and buy orders of users who are online right now.
    pub fn top_orders(&self, slug: &str, rank: Option<u32>, subtype: Option<&str>) -> Result<serde_json::Value, String> {
        validate_path_segment(slug, "item name")?;
        // The subtype goes into the query, where `&` would start another field.
        if let Some(s) = subtype {
            validate_path_segment(s, "subtype")?;
            if s.contains('&') {
                return Err("Invalid subtype".into());
            }
        }
        let mut path = format!("/v2/orders/item/{}/top", slug);
        if let Some(r) = rank {
            path.push_str(&format!("?rank={}", r));
        } else if let Some(s) = subtype {
            path.push_str(&format!("?subtype={}", s));
        }
        self.get_public(&path).map(|j| j["data"].clone())
    }
}

// ==============================================================================
// Pure helpers (no session, no network) — the tested core
// ==============================================================================

/// Most item variants one audit looks up: ten seconds of the request budget.
const MAX_AUDIT_GROUPS: usize = 30;
/// Failed lookups after which an audit gives up.
const MAX_AUDIT_FAILURES: u32 = 3;

/// One of the user's orders next to its ingame rivals. All prices are per unit.
/// The shape is `OrderAuditItem` in the frontend's orderAudit.ts.
#[derive(Clone, Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OrderAuditItem {
    pub order_id: String,
    pub slug: String,
    /// "sell" | "buy"
    pub order_type: String,
    pub my_price: u32,
    pub my_quantity: u32,
    pub rank: Option<u32>,
    pub subtype: Option<String>,
    pub best_competitor: Option<u32>,
    pub second_competitor: Option<u32>,
    pub competitor_count: u32,
    /// "undercut" | "underpriced" | "best" | "noCompetition"
    pub status: &'static str,
    pub suggested_price: Option<u32>,
    /// Suggested price minus the current one; 0 without a suggestion.
    pub delta: i32,
}

fn json_u32(value: &serde_json::Value) -> Option<u32> {
    value.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// Price of one unit in whole platinum, at least 1. `platinum` is the price of a
/// whole bundle of `perTrade` units. The frontend's `unitPrice` must agree.
fn unit_platinum(order: &serde_json::Value) -> Option<u32> {
    let bundle = order["perTrade"].as_f64().unwrap_or(1.0).max(1.0);
    let platinum = json_u32(&order["platinum"]).filter(|p| *p > 0)?;
    Some((f64::from(platinum) / bundle).round().max(1.0) as u32)
}

/// Compare the user's `order` with the ingame rivals on its side of `book`, an
/// answer of [`Wfm::item_orders_uncapped`] for the same variant.
pub fn evaluate_order_health(
    order: &serde_json::Value,
    slug: &str,
    book: &serde_json::Value,
    my_username: &str,
) -> OrderAuditItem {
    let buying = order["type"] == "buy";
    let side = if buying { "buy" } else { "sell" };
    let my_price = unit_platinum(order).unwrap_or(0);
    let me = my_username.to_lowercase();
    // The id is checked as well: the session name is a placeholder when the
    // site did not send one, and we must never outbid ourselves.
    let is_mine = |o: &serde_json::Value| {
        (o["id"].is_string() && o["id"] == order["id"])
            || o["user"]["ingameName"].as_str().is_some_and(|name| name.to_lowercase() == me)
    };

    let mut rivals: Vec<u32> = book[side]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["user"]["status"] == "ingame" && !is_mine(o))
        .filter_map(unit_platinum)
        .collect();
    rivals.sort_unstable();
    if buying {
        rivals.reverse();
    }

    // A gap worth closing: at least 5p and 12% of the higher price.
    let wide_gap = |low: u32, high: u32| high - low >= 5 && f64::from(high - low) / f64::from(high) >= 0.12;
    let (status, suggested_price) = match rivals.first().copied() {
        None => ("noCompetition", None),
        Some(best) if buying => {
            let above = best.saturating_add(1);
            if best > my_price {
                ("undercut", Some(above))
            } else if wide_gap(best, my_price) {
                ("underpriced", Some(above.min(my_price)))
            } else {
                ("best", None)
            }
        }
        Some(best) => {
            let below = best.saturating_sub(1).max(1);
            if best < my_price {
                ("undercut", Some(below))
            } else if wide_gap(my_price, best) {
                ("underpriced", Some(below.max(my_price)))
            } else {
                ("best", None)
            }
        }
    };

    OrderAuditItem {
        order_id: order["id"].as_str().unwrap_or_default().to_string(),
        slug: slug.to_string(),
        order_type: side.to_string(),
        my_price,
        my_quantity: json_u32(&order["quantity"]).unwrap_or(1),
        rank: json_u32(&order["rank"]),
        subtype: order["subtype"].as_str().map(str::to_string),
        best_competitor: rivals.first().copied(),
        second_competitor: rivals.get(1).copied(),
        competitor_count: rivals.len() as u32,
        status,
        suggested_price,
        delta: suggested_price.map_or(0, |p| (p as i32).wrapping_sub(my_price as i32)),
    }
}

/// Largest response accepted; the big downloads are a few megabytes.
const MAX_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;

/// The whole body of a response.
fn read_body(response: ureq::Response) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    response
        .into_reader()
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|e| format!("Parse: {}", e))?;
    if body.len() as u64 > MAX_RESPONSE_BYTES {
        return Err("Parse: response too large".into());
    }
    Ok(body)
}

/// The body of a response as JSON, under the same size cap.
fn read_json_streaming<T: DeserializeOwned>(response: ureq::Response) -> Result<T, String> {
    read_json_named(response, "Parse")
}

/// `read_json_streaming`, with `what` in front of the error.
fn read_json_named<T: DeserializeOwned>(response: ureq::Response, what: &str) -> Result<T, String> {
    read_json_bounded(response.into_reader(), MAX_RESPONSE_BYTES).map_err(|e| format!("{what}: {e}"))
}

/// JSON of at most `limit` bytes, parsed while it is read.
fn read_json_bounded<T: DeserializeOwned, R: Read>(reader: R, limit: u64) -> Result<T, String> {
    read_seed_bounded(PhantomData::<T>, reader, limit)
}

fn read_seed_bounded<S, T, R: Read>(seed: S, reader: R, limit: u64) -> Result<T, String>
where
    S: for<'de> DeserializeSeed<'de, Value = T>,
{
    let mut body = reader.take(limit + 1);
    let mut json = serde_json::Deserializer::from_reader(BufReader::new(&mut body));
    let parsed = seed.deserialize(&mut json).and_then(|value| json.end().map(|()| value));
    drop(json);
    // Checked first: a body cut off at the limit is also a syntax error.
    if body.limit() == 0 {
        return Err("response too large".into());
    }
    parsed.map_err(|e| e.to_string())
}

// ── The public order book ─────────────────────────────────────────────────────
//
// A popular item has thousands of orders with some twenty fields each. They are
// filtered while the answer is read, so no tree of the whole answer is built.
// A field of an unexpected type reads as missing instead of failing the book.

/// A JSON string, number or boolean; anything else is `Other`.
enum Scalar {
    Text(Box<str>),
    Number(serde_json::Number),
    Flag(bool),
    Other,
}

impl<'de> Deserialize<'de> for Scalar {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct AnyScalar;
        impl<'de> Visitor<'de> for AnyScalar {
            type Value = Scalar;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any value")
            }
            fn visit_str<E>(self, v: &str) -> Result<Scalar, E> {
                Ok(Scalar::Text(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Scalar, E> {
                Ok(Scalar::Number(v.into()))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Scalar, E> {
                Ok(Scalar::Number(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Scalar, E> {
                Ok(serde_json::Number::from_f64(v).map_or(Scalar::Other, Scalar::Number))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Scalar, E> {
                Ok(Scalar::Flag(v))
            }
            fn visit_unit<E>(self) -> Result<Scalar, E> {
                Ok(Scalar::Other)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Scalar, A::Error> {
                IgnoredAny.visit_seq(seq).map(|_| Scalar::Other)
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Scalar, A::Error> {
                IgnoredAny.visit_map(map).map(|_| Scalar::Other)
            }
        }
        d.deserialize_any(AnyScalar)
    }
}

impl From<Scalar> for Option<Box<str>> {
    fn from(v: Scalar) -> Self {
        if let Scalar::Text(s) = v { Some(s) } else { None }
    }
}

impl From<Scalar> for Box<str> {
    fn from(v: Scalar) -> Self {
        Option::<Box<str>>::from(v).unwrap_or_default()
    }
}

impl From<Scalar> for Option<serde_json::Number> {
    fn from(v: Scalar) -> Self {
        if let Scalar::Number(n) = v { Some(n) } else { None }
    }
}

impl From<Scalar> for Option<u32> {
    fn from(v: Scalar) -> Self {
        if let Scalar::Number(n) = v { n.as_u64()?.try_into().ok() } else { None }
    }
}

impl From<Scalar> for u32 {
    fn from(v: Scalar) -> Self {
        Option::<u32>::from(v).unwrap_or_default()
    }
}

impl From<Scalar> for i64 {
    fn from(v: Scalar) -> Self {
        if let Scalar::Number(n) = v { n.as_i64().unwrap_or_default() } else { 0 }
    }
}

impl From<Scalar> for Option<bool> {
    fn from(v: Scalar) -> Self {
        if let Scalar::Flag(b) = v { Some(b) } else { None }
    }
}

fn scalar<'de, D: Deserializer<'de>, T: From<Scalar>>(d: D) -> Result<T, D::Error> {
    Scalar::deserialize(d).map(T::from)
}

/// The visitor methods for scalars, for visitors that want an object or a list.
macro_rules! scalars_read_as {
    ($value:expr) => {
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("any value")
        }
        fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok($value)
        }
        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok($value)
        }
    };
}
pub(crate) use scalars_read_as;

/// Reads an object as `T`, and any other value as an empty `T`.
struct ObjectOrDefault<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de> + Default> DeserializeSeed<'de> for ObjectOrDefault<T> {
    type Value = T;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<T, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, T: Deserialize<'de> + Default> Visitor<'de> for ObjectOrDefault<T> {
    type Value = T;
    scalars_read_as!(T::default());

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<T, A::Error> {
        IgnoredAny.visit_seq(seq).map(|_| T::default())
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map))
    }
}

fn object<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    ObjectOrDefault(PhantomData).deserialize(d)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompactUser {
    #[serde(default, deserialize_with = "scalar")]
    ingame_name: Box<str>,
    #[serde(default, deserialize_with = "scalar")]
    reputation: i64,
    #[serde(default, deserialize_with = "scalar")]
    status: Box<str>,
}

/// The parts of a public order that anything reads. Serialises to
/// `WfmPublicOrder` in the frontend's market.ts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompactOrder {
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "Option::is_none")]
    id: Option<Box<str>>,
    #[serde(rename = "type", default, deserialize_with = "scalar")]
    order_type: Box<str>,
    /// Kept as sent, so a fractional price is neither rounded nor lost.
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "Option::is_none")]
    platinum: Option<serde_json::Number>,
    #[serde(default, deserialize_with = "scalar")]
    quantity: u32,
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "Option::is_none")]
    rank: Option<u32>,
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "Option::is_none")]
    subtype: Option<Box<str>>,
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "Option::is_none")]
    per_trade: Option<u32>,
    /// Passed on only when `false`: price watches skip hidden orders.
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "is_not_false")]
    visible: Option<bool>,
    #[serde(default, deserialize_with = "object")]
    user: CompactUser,
}

fn is_not_false(flag: &Option<bool>) -> bool {
    *flag != Some(false)
}

impl CompactOrder {
    fn status_rank(&self) -> u8 {
        match &*self.user.status {
            "ingame" => 0,
            "online" => 1,
            _ => 2,
        }
    }

    /// `platinum` is the price of a whole bundle of `perTrade` units. The
    /// fallback stands in for a missing price, so that order sorts last.
    fn unit_price(&self, fallback: f64) -> f64 {
        let bundle = f64::from(self.per_trade.unwrap_or(1).max(1));
        self.platinum.as_ref().and_then(|p| p.as_f64()).map_or(fallback, |p| p / bundle)
    }

    fn whole_price(&self, fallback: i64) -> i64 {
        self.platinum.as_ref().and_then(|p| p.as_i64()).unwrap_or(fallback)
    }
}

/// Ingame sellers before online before offline, then the cheapest per unit.
fn best_sell_first(a: &CompactOrder, b: &CompactOrder) -> Ordering {
    a.status_rank()
        .cmp(&b.status_rank())
        .then_with(|| a.unit_price(f64::INFINITY).total_cmp(&b.unit_price(f64::INFINITY)))
        .then_with(|| a.whole_price(999_999).cmp(&b.whole_price(999_999)))
}

/// Ingame buyers before online before offline, then the richest per unit.
fn best_buy_first(a: &CompactOrder, b: &CompactOrder) -> Ordering {
    a.status_rank()
        .cmp(&b.status_rank())
        .then_with(|| b.unit_price(0.0).total_cmp(&a.unit_price(0.0)))
        .then_with(|| b.whole_price(0).cmp(&a.whole_price(0)))
}

/// One side of the book: the best `cap` orders of those added.
struct BookSide {
    orders: Vec<CompactOrder>,
    cap: usize,
    best_first: fn(&CompactOrder, &CompactOrder) -> Ordering,
}

impl BookSide {
    fn new(cap: usize, best_first: fn(&CompactOrder, &CompactOrder) -> Ordering) -> Self {
        Self { orders: Vec::new(), cap, best_first }
    }

    /// Cuts the list back now and then, so it never holds the whole book. The
    /// sort is stable, so equal orders end up as if all were sorted at once.
    fn push(&mut self, order: CompactOrder) {
        self.orders.push(order);
        if self.orders.len() >= self.cap.saturating_mul(2).max(64) {
            self.cut();
        }
    }

    fn cut(&mut self) {
        self.orders.sort_by(self.best_first);
        self.orders.truncate(self.cap);
    }

    fn into_json(mut self) -> Result<serde_json::Value, serde_json::Error> {
        self.cut();
        self.orders.into_iter().map(serde_json::to_value).collect()
    }
}

/// Takes the orders out of an answer that is being read.
struct BookReader<'f> {
    mod_rank: Option<u32>,
    subtype: Option<&'f str>,
    sell: BookSide,
    buy: BookSide,
}

impl BookReader<'_> {
    /// Filtered before the cap, so a rare variant still fills its own list.
    fn add(&mut self, order: CompactOrder) {
        let wanted = self.mod_rank.is_none_or(|rank| order.rank == Some(rank))
            && self.subtype.is_none_or(|s| order.subtype.as_deref() == Some(s));
        match &*order.order_type {
            "sell" if wanted => self.sell.push(order),
            "buy" if wanted => self.buy.push(order),
            _ => {}
        }
    }
}

/// The whole answer: `{"data": [orders], ...}`.
struct Answer<'a, 'f>(&'a mut BookReader<'f>);

impl<'de> DeserializeSeed<'de> for Answer<'_, '_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Answer<'_, '_> {
    type Value = ();
    scalars_read_as!(());

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<(), A::Error> {
        IgnoredAny.visit_seq(seq).map(drop)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<Cow<str>>()? {
            if key == "data" {
                map.next_value_seed(OrderList(&mut *self.0))?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

/// The value of `"data"`.
struct OrderList<'a, 'f>(&'a mut BookReader<'f>);

impl<'de> DeserializeSeed<'de> for OrderList<'_, '_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for OrderList<'_, '_> {
    type Value = ();
    scalars_read_as!(());

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(order) = seq.next_element_seed(ObjectOrDefault(PhantomData))? {
            self.0.add(order);
        }
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        IgnoredAny.visit_map(map).map(drop)
    }
}

/// `{"sell": [...], "buy": [...]}` out of a `/v2/orders/item/` answer: only
/// orders of the given rank and subtype, best first, at most `cap` on each side.
fn parse_item_orders_reader<R: Read>(
    reader: R,
    mod_rank: Option<u32>,
    subtype: Option<&str>,
    cap: usize,
) -> Result<serde_json::Value, String> {
    let mut book = BookReader {
        mod_rank,
        subtype,
        sell: BookSide::new(cap, best_sell_first),
        buy: BookSide::new(cap, best_buy_first),
    };
    read_seed_bounded(Answer(&mut book), reader, MAX_RESPONSE_BYTES).map_err(|e| format!("parse: {}", e))?;
    let side = |side: BookSide| side.into_json().map_err(|e| format!("parse: {}", e));
    // Built by hand: `json!` would serialise, and so copy, both lists again.
    let sides = [("sell".to_string(), side(book.sell)?), ("buy".to_string(), side(book.buy)?)];
    Ok(serde_json::Value::Object(sides.into_iter().collect()))
}

/// Check a value before it becomes one segment of a URL path, so that it cannot
/// reach another endpoint or add a query. The value is left out of the error.
pub(crate) fn validate_path_segment(value: &str, field: &str) -> Result<(), String> {
    let forbidden = |c: char| c.is_control() || c.is_whitespace() || "/\\?#%:".contains(c);
    if value.is_empty() || value.len() > 128 || value == "." || value.contains("..") || value.contains(forbidden) {
        return Err(format!("Invalid {field}"));
    }
    Ok(())
}

/// `text` with tokens and passwords masked, for anything that ends up in an
/// error message or a log.
pub(crate) fn redact_sensitive(text: &str) -> String {
    let mut out = text.to_string();
    for scheme in ["bearer ", "jwt ", "jwt="] {
        out = mask_after(&out, scheme, token_value);
    }
    // Also matches "accessToken", "refresh_token" and the like.
    for key in ["token\"", "password\""] {
        out = mask_after(&out, key, json_string_value);
    }
    mask_jwts(&out)
}

/// Mask the value after each `marker` (lower-case ASCII, matched in any case).
/// `find` says where the value sits in the text that follows the marker.
fn mask_after(text: &str, marker: &str, find: fn(&str) -> std::ops::Range<usize>) -> String {
    let lower = text.to_ascii_lowercase();
    let (mut out, mut copied) = (String::with_capacity(text.len()), 0);
    for (at, _) in lower.match_indices(marker) {
        let after = at + marker.len();
        if after < copied {
            continue;
        }
        let value = find(&text[after..]);
        if !value.is_empty() {
            out.push_str(&text[copied..after + value.start]);
            out.push_str("[REDACTED]");
            copied = after + value.end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// The token at the start of `rest`.
fn token_value(rest: &str) -> std::ops::Range<usize> {
    let part = |b: u8| b.is_ascii_alphanumeric() || b"-_.~+/=".contains(&b);
    0..rest.bytes().position(|b| !part(b)).unwrap_or(rest.len())
}

/// The inside of the string in `: "..."`; empty when the value is not a string.
fn json_string_value(rest: &str) -> std::ops::Range<usize> {
    let after_colon = rest.trim_start().strip_prefix(':').map(str::trim_start);
    let Some(value) = after_colon.and_then(|v| v.strip_prefix('"')) else { return 0..0 };
    let mut escaped = false;
    let length = value.bytes().position(|b| {
        let closing = b == b'"' && !escaped;
        escaped = b == b'\\' && !escaped;
        closing
    });
    let start = rest.len() - value.len();
    start..start + length.unwrap_or(value.len())
}

/// Replace every `eyJ….….…` (a JSON Web Token) with `[REDACTED_JWT]`.
fn mask_jwts(text: &str) -> String {
    let bytes = text.as_bytes();
    let part_end = |from: usize| {
        from + bytes[from..].iter().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')).count()
    };
    let (mut out, mut copied, mut from) = (String::with_capacity(text.len()), 0, 0);
    while let Some(found) = text[from..].find("eyJ") {
        let start = from + found;
        let header = part_end(start);
        // A later "eyJ" inside this run would end the same way, so skip it.
        from = header;
        let (mut end, mut parts) = (header, 1);
        while parts < 3 && bytes.get(end) == Some(&b'.') && part_end(end + 1) > end + 1 {
            end = part_end(end + 1);
            parts += 1;
        }
        if parts == 3 && header > start + 3 {
            out.push_str(&text[copied..start]);
            out.push_str("[REDACTED_JWT]");
            (copied, from) = (end, end);
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Warframe uses Private Use Area glyphs for rank pips in some item names.
/// Standard UI fonts render those glyphs as boxes, so omit them at the boundary.
pub fn sanitize_display_name(name: &str) -> String {
    name.chars()
        .filter(|&c| !('\u{E000}'..='\u{F8FF}').contains(&c) && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

/// Turn a ureq error into "HTTP <code>: <reason>". The body matters: WFM explains
/// a refused order there ("app.order.error.exceededOrderLimit...").
fn http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            // Masked before it is cut, so no half token survives the cut.
            let body = redact_sensitive(&resp.into_string().unwrap_or_default());
            format!("HTTP {}: {}", code, body.chars().take(300).collect::<String>())
        }
        other => redact_sensitive(&other.to_string()),
    }
}

/// The JSON body for a new order, leaving out every field the item lacks.
fn order_body(order: &NewOrder) -> serde_json::Value {
    let mut body = serde_json::json!({
        "itemId": order.item_id, "type": order.order_type, "platinum": order.platinum,
        "quantity": order.quantity, "visible": order.visible,
    });
    if let Some(rank) = order.rank {
        body["rank"] = serde_json::json!(rank);
    }
    if let Some(subtype) = &order.subtype {
        body["subtype"] = serde_json::json!(subtype);
    }
    if let Some(n) = order.per_trade {
        body["perTrade"] = serde_json::json!(n);
    }
    body
}

/// Map a ureq auction error to the "<action>: HTTP <code>: <body>" message the
/// v1 auction commands all report, reading the response body for the reason.
fn auction_error(action: &'static str) -> impl Fn(String) -> String {
    move |e| format!("{}: {}", action, e)
}

const MAX_RIVEN_RESULTS: usize = 25;

/// The open, visible auctions of a search answer, in the order given.
fn compact_riven_auctions(mut answer: serde_json::Value) -> serde_json::Value {
    let auctions = match answer["payload"]["auctions"].take() {
        serde_json::Value::Array(auctions) => auctions,
        _ => Vec::new(),
    };
    auctions
        .into_iter()
        .filter(|a| a["closed"] != true && a["visible"] != false)
        .take(MAX_RIVEN_RESULTS)
        .map(|mut a| {
            let mut item = a["item"].take();
            serde_json::json!({
                "id": a["id"].take(),
                "buyout_price": a["buyout_price"].take(),
                "starting_price": a["starting_price"].take(),
                "top_bid": a["top_bid"].take(),
                "rerolls": item["re_rolls"].take(),
                "mod_rank": item["mod_rank"].take(),
                "mastery_level": item["mastery_level"].take(),
                "polarity": item["polarity"].take(),
                "name": item["name"].take(),
                "attributes": item["attributes"].take(),
                "owner_name": a["owner"]["ingame_name"].take(),
                "owner_status": a["owner"]["status"].take(),
            })
        })
        .collect()
}

const ADVERSARY_ELEMENTS: [&str; 7] = ["toxin", "heat", "magnetic", "cold", "electricity", "radiation", "impact"];
const MAX_ADVERSARY_RESULTS: usize = 25;

/// The open auctions of sellers who are online, cheapest first. The figures are
/// of all of them, the list holds the first [`MAX_ADVERSARY_RESULTS`]. The shape
/// is `AdversarySearchResult` in the frontend's resurgenceHelpers.ts.
fn compact_adversary_auctions(kind: &str, raw: &serde_json::Value) -> serde_json::Value {
    let price = |v: &serde_json::Value| v.as_f64().filter(|p| *p > 0.0);
    let mut open: Vec<(f64, &serde_json::Value)> = raw["payload"]["auctions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["closed"] != true && a["visible"] != false)
        .filter(|a| matches!(a["owner"]["status"].as_str(), Some("ingame" | "online")))
        .filter_map(|a| Some((price(&a["buyout_price"]).or_else(|| price(&a["starting_price"]))?, a)))
        .collect();
    open.sort_by(|a, b| a.0.total_cmp(&b.0));

    let prices: Vec<f64> = open.iter().map(|(p, _)| *p).collect();
    let at = |p: f64| (!prices.is_empty()).then(|| percentile(&prices, p));
    let auctions: Vec<serde_json::Value> = open
        .iter()
        .take(MAX_ADVERSARY_RESULTS)
        .map(|(buyout, a)| {
            let item = &a["item"];
            let weapon = item["weapon_url_name"].as_str().unwrap_or_default();
            serde_json::json!({
                "id": a["id"].as_str().unwrap_or_default(),
                "seller": a["owner"]["ingame_name"].as_str().unwrap_or_default(),
                "status": a["owner"]["status"],
                "weapon": weapon,
                "weapon_name": title_case(&weapon.replace('_', " ")),
                "element": item["element"].as_str().unwrap_or_default(),
                "damage": item["damage"].as_f64().unwrap_or(0.0),
                "has_ephemera": item["having_ephemera"] == true,
                "ephemera": item["ephemera"].as_str(),
                "buyout_price": buyout,
                "starting_price": price(&a["starting_price"]).unwrap_or(*buyout),
            })
        })
        .collect();
    serde_json::json!({
        "kind": kind,
        "total_found": open.len(),
        "min_price": at(0.0),
        "median_price": at(0.5),
        "p75_price": at(0.75),
        "auctions": auctions,
    })
}

/// The params to recreate `auction` exactly as it was, for when WFM rejects
/// a riven type switch after the original has already been closed. Reads
/// from the fetched auction JSON; a missing/wrong-typed field falls back to
/// the value the caller was about to switch to (the closest we can get back
/// to "unchanged" without that field).
fn original_riven_listing_params(
    auction: &serde_json::Value,
    starting_price: u32,
    visible: bool,
    new_is_direct_sell: bool,
) -> (u32, Option<u32>, bool, bool) {
    let starting = auction["starting_price"].as_u64().unwrap_or(starting_price as u64) as u32;
    let buyout = auction["buyout_price"].as_u64().map(|v| v as u32);
    let visible = auction["visible"].as_bool().unwrap_or(visible);
    // The type being switched away from is the type the original listing had.
    let direct_sell = auction["is_direct_sell"].as_bool().unwrap_or(!new_is_direct_sell);
    (starting, buyout, visible, direct_sell)
}

// ==============================================================================
// Tests — the pure core, no network
// ==============================================================================

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn default_agent_has_a_request_timeout() {
        // A stalled connection on an unbounded ureq free-function call could
        // hang its caller forever (the same bug class fixed for the updater in
        // v4.9.1) — every Wfm request must go through an agent with a timeout.
        let debug = format!("{:?}", Wfm::default().agent);
        assert!(
            debug.contains("timeout: Some("),
            "expected the shared agent to carry a timeout, got: {debug}"
        );
    }

    #[test]
    fn order_body_leaves_out_fields_the_item_does_not_have() {
        let mut o = NewOrder {
            item_id: "x".into(), order_type: "sell".into(), platinum: 9, quantity: 2, visible: true,
            rank: None, subtype: None, per_trade: None,
        };
        let b = order_body(&o);
        assert!(b.get("rank").is_none() && b.get("subtype").is_none() && b.get("perTrade").is_none());
        o.rank = Some(0);
        o.per_trade = Some(1);
        o.subtype = Some("intact".into());
        let b = order_body(&o);
        assert_eq!((b["rank"].as_u64(), b["perTrade"].as_u64(), b["subtype"].as_str()), (Some(0), Some(1), Some("intact")));
    }

    #[test]
    fn the_client_identifies_itself_and_not_as_a_browser() {
        assert!(USER_AGENT.starts_with("FrameForgeTrader/"));
        assert!(!USER_AGENT.contains("Mozilla"));
    }

    #[test]
    fn original_listing_params_read_back_what_was_there() {
        let auction = serde_json::json!({
            "starting_price": 40, "buyout_price": 90, "visible": false, "is_direct_sell": false,
        });
        // Switching away from Auction (is_direct_sell false) to Direct Sale (true).
        assert_eq!(
            original_riven_listing_params(&auction, 999, true, true),
            (40, Some(90), false, false),
        );
    }

    #[test]
    fn original_listing_params_fall_back_when_fields_are_missing() {
        // A buyout-less auction has no "buyout_price" key at all.
        let auction = serde_json::json!({ "starting_price": 40, "visible": true });
        let (starting, buyout, visible, direct_sell) =
            original_riven_listing_params(&auction, 999, false, true);
        assert_eq!((starting, buyout, visible), (40, None, true));
        // No "is_direct_sell" to read back — falls back to the opposite of
        // the type that was being switched to (the type that was asked for
        // was by definition not what the listing already was).
        assert!(!direct_sell);
    }

    #[test]
    fn original_listing_params_fall_back_on_wrong_types() {
        let auction = serde_json::json!({
            "starting_price": "not a number", "visible": "not a bool", "is_direct_sell": "nope",
        });
        assert_eq!(
            original_riven_listing_params(&auction, 123, true, false),
            (123, None, true, true),
        );
    }

    #[test]
    fn rate_limiter_admits_up_to_limit_then_defers() {
        let mut rl = RateLimiter::new(3, Duration::from_secs(1));
        assert!(rl.try_acquire().is_none());
        assert!(rl.try_acquire().is_none());
        assert!(rl.try_acquire().is_none());
        // Fourth within the window must be told to wait.
        assert!(rl.try_acquire().is_some());
    }

    #[test]
    fn rate_limiter_window_slides_one_slot_at_a_time() {
        let window = Duration::from_secs(60);
        let mut rl = RateLimiter::new(3, window);
        for _ in 0..3 {
            assert!(rl.try_acquire().is_none());
        }
        let wait = rl.try_acquire().expect("full");
        assert!(wait <= window + Duration::from_millis(10) && wait > window - Duration::from_secs(5));
        assert_eq!(rl.times.len(), 3, "a refused request takes no slot");

        // Only the oldest request leaves the window: exactly one more fits.
        rl.times[0] = Instant::now().checked_sub(window).unwrap();
        assert!(rl.try_acquire().is_none());
        assert!(rl.try_acquire().is_some());
    }

    #[test]
    fn rate_limiter_admits_again_after_the_advised_wait() {
        let mut rl = RateLimiter::new(2, Duration::from_millis(50));
        assert!(rl.try_acquire().is_none() && rl.try_acquire().is_none());
        std::thread::sleep(rl.try_acquire().expect("full"));
        assert!(rl.try_acquire().is_none());
    }

    #[test]
    fn an_auction_request_takes_both_budgets_or_neither() {
        let wfm = Wfm::new();
        let used = || (wfm.limiter.lock().unwrap().times.len(), wfm.auction_limiter.lock().unwrap().times.len());

        // General budget full: no auction slot is spent while waiting.
        for _ in 0..3 {
            assert!(wfm.limiter.lock().unwrap().try_acquire().is_none());
        }
        assert!(wfm.try_acquire_auction().is_some());
        assert_eq!(used(), (3, 0));

        // Auction budget full: no general slot is spent while waiting.
        wfm.limiter.lock().unwrap().times.clear();
        for _ in 0..10 {
            assert!(wfm.auction_limiter.lock().unwrap().try_acquire().is_none());
        }
        assert!(wfm.try_acquire_auction().is_some());
        assert_eq!(used(), (0, 10));

        wfm.auction_limiter.lock().unwrap().times.clear();
        assert!(wfm.try_acquire_auction().is_none());
        assert_eq!(used(), (1, 1));
    }

    /// A local server that answers one request per response, in order; hands
    /// back what it received.
    pub(crate) fn answer_in_order(
        responses: Vec<(u16, &'static str)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            responses
                .into_iter()
                .map(|(status, body)| {
                    let mut reader = BufReader::new(listener.accept().unwrap().0);
                    let (mut request, mut length) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                            length = n.trim().parse().unwrap();
                        }
                        request.push_str(&line);
                        if line.trim().is_empty() {
                            break;
                        }
                    }
                    let mut sent = vec![0; length];
                    reader.read_exact(&mut sent).unwrap();
                    request.push_str(&String::from_utf8_lossy(&sent));
                    write!(
                        reader.get_mut(),
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                    request
                })
                .collect()
        });
        (address, server)
    }

    pub(crate) fn answer_once(status: u16, body: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let (address, server) = answer_in_order(vec![(status, body)]);
        (address, std::thread::spawn(move || server.join().unwrap().remove(0)))
    }

    #[test]
    fn closed_and_unknown_stored_auctions_are_reported_as_gone() {
        let (base, server) = answer_in_order(vec![
            (200, r#"{"payload":{"auctions":[{"id":"shown","closed":false},{"id":"sold","closed":true}]}}"#),
            (200, r#"{"payload":{"auction":{"id":"hidden","closed":false}}}"#),
            (200, r#"{"payload":{"auction":{"id":"closed","closed":true}}}"#),
            (404, r#"{"error":"app.errors.not_found"}"#),
            (500, "oops"),
            (200, "not json"),
        ]);
        let stored: Vec<String> =
            ["shown", "sold", "hidden", "closed", "missing", "broken", "garbled"].map(String::from).into();
        let (json, gone) = Wfm::for_test(base).my_riven_auctions(&stored).unwrap();

        assert_eq!(gone, ["sold", "closed", "missing"]);
        let listed: Vec<&str> =
            json["payload"]["auctions"].as_array().unwrap().iter().filter_map(|a| a["id"].as_str()).collect();
        assert_eq!(listed, ["shown", "sold", "hidden"]);
        // Ids the profile already returned are not fetched a second time.
        let requests = server.join().unwrap();
        assert!(requests[1].starts_with("GET /v1/auctions/entry/hidden "), "{}", requests[1]);
    }

    #[test]
    fn a_riven_search_refuses_bad_names_and_keeps_25_live_auctions() {
        let wfm = Wfm::for_test("http://127.0.0.1:9".into());
        for bad in ["", "..", "a/b", "soma&type=lich", "soma?x", "a b"] {
            assert_eq!(wfm.search_riven_auctions(bad), Err("Invalid weapon name".into()), "{bad:?}");
        }

        let auction = |id: usize, closed: bool, visible: bool| {
            serde_json::json!({
                "id": id.to_string(), "closed": closed, "visible": visible, "buyout_price": 100 + id,
                "starting_price": 90, "top_bid": null, "note": "dropped",
                "item": { "name": "visi-cron", "re_rolls": 4, "mod_rank": 8, "mastery_level": 12, "polarity": "madurai",
                          "attributes": [{ "url_name": "critical_chance", "positive": true, "value": 100.0 }] },
                "owner": { "ingame_name": "Seller", "status": "ingame", "reputation": 5 },
            })
        };
        let mut auctions = vec![auction(0, true, true), auction(1, false, false)];
        auctions.extend((2..40).map(|i| auction(i, false, true)));
        let body = serde_json::json!({ "payload": { "auctions": auctions } }).to_string();
        let (base, server) = answer_once(200, Box::leak(body.into_boxed_str()));
        let found = Wfm::for_test(base).search_riven_auctions("soma").unwrap();
        let request = server.join().unwrap();
        assert!(
            request.starts_with("GET /v1/auctions/search?type=riven&weapon_url_name=soma&sort_by=price_asc&buyout_policy=direct "),
            "{request}"
        );
        let found = found.as_array().unwrap();
        assert_eq!((found.len(), found[0]["id"].as_str(), found[24]["id"].as_str()), (25, Some("2"), Some("26")));
        assert_eq!(found[0]["rerolls"], 4);
        assert_eq!((found[0]["owner_name"].as_str(), found[0]["owner_status"].as_str()), (Some("Seller"), Some("ingame")));
        assert_eq!(found[0]["attributes"][0]["url_name"], "critical_chance");
        assert!(found[0].get("note").is_none());
    }

    #[test]
    fn an_adversary_search_refuses_values_that_could_change_the_query() {
        // Port 9 is never contacted: each call fails before any request.
        let wfm = Wfm::for_test("http://127.0.0.1:9".into());
        for bad in ["", "riven", "LICH", "lich&type=riven", "lich "] {
            assert_eq!(wfm.search_adversary_auctions(bad, None, None, None, None), Err("Invalid adversary kind".into()), "{bad:?}");
        }
        for bad in ["", "..", "a/b", "kuva_nukor&type=riven", "kuva?x", "kuva nukor", "a%26b", "a#b"] {
            let result = wfm.search_adversary_auctions("lich", Some(bad), None, None, None);
            assert_eq!(result, Err("Invalid weapon name".into()), "{bad:?}");
        }
        for bad in ["", "void", "Toxin", "toxin&damage_min=60"] {
            let result = wfm.search_adversary_auctions("sister", None, Some(bad), None, None);
            assert_eq!(result, Err("Invalid element".into()), "{bad:?}");
        }
        assert!(wfm.auction_limiter.lock().unwrap().times.is_empty());
    }

    #[test]
    fn an_adversary_search_sends_one_request_with_the_chosen_filters() {
        let body = r#"{"payload":{"auctions":[]}}"#;
        let (base, server) = answer_in_order(vec![(200, body), (200, body), (500, "oops")]);
        let wfm = Wfm::for_test(base);
        let none = wfm.search_adversary_auctions("lich", Some("kuva_nukor"), Some("toxin"), Some(true), Some(99)).unwrap();
        assert_eq!(
            none,
            serde_json::json!({ "kind": "lich", "total_found": 0, "min_price": null, "median_price": null,
                                "p75_price": null, "auctions": [] })
        );
        wfm.search_adversary_auctions("sister", None, None, Some(false), Some(0)).unwrap();
        let failed = wfm.search_adversary_auctions("sister", None, None, None, None);
        assert_eq!(failed, Err("Lich/Sister search: HTTP 500: oops".into()));
        assert_eq!(wfm.auction_limiter.lock().unwrap().times.len(), 3);

        let common = "sort_by=price_asc&buyout_policy=direct";
        let expected = [
            format!("type=lich&{common}&weapon_url_name=kuva_nukor&element=toxin&having_ephemera=true&damage_min=60"),
            format!("type=sister&{common}&having_ephemera=false&damage_min=25"),
            format!("type=sister&{common}"),
        ];
        for (request, query) in server.join().unwrap().iter().zip(expected) {
            assert!(request.starts_with(&format!("GET /v1/auctions/search?{query} ")), "{request}");
        }
    }

    #[test]
    fn adversary_auctions_are_priced_over_all_online_sellers_and_cut_to_25() {
        let auction = |id: &str, status: &str, buyout: Option<u32>, starting: u32| {
            serde_json::json!({
                "id": id, "closed": false, "visible": true, "buyout_price": buyout, "starting_price": starting,
                "item": { "type": "lich", "weapon_url_name": "kuva_twin_stubbas", "element": "toxin", "damage": 52.5, "having_ephemera": true },
                "owner": { "ingame_name": "Seller", "status": status },
            })
        };
        let mut hidden = auction("hidden", "ingame", Some(1), 1);
        hidden["visible"] = false.into();
        let mut closed = auction("closed", "ingame", Some(1), 1);
        closed["closed"] = true.into();
        let mut list = vec![
            hidden,
            closed,
            auction("offline", "offline", Some(1), 1),
            auction("free", "ingame", Some(0), 0),
            serde_json::Value::Null,
            // No buyout: the starting price counts.
            auction("bid", "online", None, 5),
        ];
        // Dearest first: 390, 380, …, 10.
        list.extend((1..40).rev().map(|i| auction(&i.to_string(), "ingame", Some(i * 10), 1)));
        let found = compact_adversary_auctions("lich", &serde_json::json!({ "payload": { "auctions": list } }));

        // 5, 10, 20, …, 390.
        assert_eq!((&found["kind"], &found["total_found"]), (&"lich".into(), &40.into()));
        assert_eq!((&found["min_price"], &found["median_price"]), (&5.0.into(), &195.0.into()));
        assert_eq!(found["p75_price"], 292.5);
        let rows = found["auctions"].as_array().unwrap();
        assert_eq!((rows.len(), &rows[0]["id"], &rows[24]["id"]), (25, &"bid".into(), &"24".into()));
        assert_eq!((&rows[0]["buyout_price"], &rows[0]["starting_price"]), (&5.0.into(), &5.0.into()));
        assert_eq!(
            rows[1],
            serde_json::json!({
                "id": "1", "seller": "Seller", "status": "ingame", "weapon": "kuva_twin_stubbas",
                "weapon_name": "Kuva Twin Stubbas", "element": "toxin", "damage": 52.5, "has_ephemera": true,
                "ephemera": null, "buyout_price": 10.0, "starting_price": 1.0,
            })
        );
        use crate::seller::intel::tests::{json_fields, ts_fields};
        assert_eq!(json_fields(&found), ts_fields("AdversarySearchResult"));
        assert_eq!(json_fields(&rows[0]), ts_fields("AdversaryAuctionRow"));

        for odd in ["null", "[]", r#"{"payload":{"auctions":5}}"#] {
            assert_eq!(compact_adversary_auctions("sister", &serde_json::from_str(odd).unwrap())["total_found"], 0, "{odd}");
        }
    }

    #[test]
    fn get_bytes_returns_the_body_and_reports_http_errors() {
        let (base, server) = answer_in_order(vec![(200, "mirror"), (404, "gone")]);
        let wfm = Wfm::new();
        let timeout = Duration::from_secs(5);
        assert_eq!(wfm.get_bytes(&format!("{base}/prices.json"), timeout).unwrap(), b"mirror");
        assert_eq!(wfm.get_bytes(&base, timeout), Err("HTTP 404: gone".into()));
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("GET /prices.json "));
        assert!(requests[0].contains("FrameForgeTrader/"));
    }

    #[test]
    fn path_segments_that_could_change_the_address_are_refused() {
        for good in ["ash_prime_set", "66f1a2b3c4d5e6f708192a3b", "Tenno-1_x.y", &"a".repeat(128)] {
            assert_eq!(validate_path_segment(good, "id"), Ok(()), "{good}");
        }
        let long = "a".repeat(129);
        for bad in [
            "", ".", "..", "../me", "a..b", "a/b", "a\\b", "a?b=1", "a#x", "%2f", "a%2e%2e", "a:b", "a b",
            "a\tb", "a\nb", "a\0b", long.as_str(),
        ] {
            assert_eq!(validate_path_segment(bad, "id"), Err("Invalid id".into()), "{bad:?}");
        }
    }

    #[test]
    fn every_call_that_builds_a_path_refuses_a_traversal() {
        // Port 9 is never contacted: each call fails before any request.
        let wfm = Wfm::for_test("http://127.0.0.1:9".into());
        let bad = "../me";
        let errors = [
            wfm.item_orders(bad, None, None).map(drop),
            wfm.item_info(bad).map(drop),
            wfm.update_order(bad, 1, 1, true).map(drop),
            wfm.delete_order(bad),
            wfm.close_order(bad, 1).map(drop),
            wfm.switch_riven_type(bad, true, 1, None, true).map(drop),
            wfm.delete_auction(bad),
            wfm.update_auction(bad, 1, None, true),
            wfm.set_auction_visible(bad, true),
            wfm.sales_statistics_bytes(bad).map(drop),
            wfm.top_orders(bad, None, None).map(drop),
            wfm.top_orders("relic", None, Some("intact&rank=1")).map(drop),
        ];
        for (n, result) in errors.into_iter().enumerate() {
            assert!(result.as_ref().is_err_and(|e| e.starts_with("Invalid ")), "call {n}: {result:?}");
        }
        wfm.session.lock().unwrap().as_mut().unwrap().username = bad.into();
        assert_eq!(wfm.my_riven_auctions(&[]), Err("Invalid username".into()));
    }

    #[test]
    fn a_damaged_stored_auction_id_is_forgotten_without_a_request() {
        let (base, server) = answer_in_order(vec![(200, r#"{"payload":{"auctions":[]}}"#)]);
        let stored = ["../../v2/me", "a?b=1"].map(String::from);
        let (_, gone) = Wfm::for_test(base).my_riven_auctions(&stored).unwrap();
        assert_eq!(gone, stored);
        assert_eq!(server.join().unwrap().len(), 1);
    }

    #[test]
    fn downloads_over_cleartext_are_refused() {
        for url in ["http://example.com/x", "http://127.0.0.1.example.com/x", "ftp://example.com/x", "file:///etc/passwd"] {
            let error = Wfm::new().get_bytes(url, Duration::from_secs(1)).unwrap_err();
            assert!(error.starts_with("Refused"), "{url}: {error}");
        }
    }

    #[test]
    fn an_order_must_be_to_sell_or_to_buy() {
        let order = NewOrder {
            item_id: "x".into(), order_type: "gift".into(), platinum: 1, quantity: 1, visible: true,
            rank: None, subtype: None, per_trade: None,
        };
        let wfm = Wfm::for_test("http://127.0.0.1:9".into());
        assert_eq!(wfm.create_order(&order), Err("Order type must be: sell or buy".into()));
    }

    #[test]
    fn debug_output_of_a_session_shows_no_token() {
        let session = WfmSession {
            access_token: "secret-access".into(),
            refresh_token: "secret-refresh".into(),
            client_id: "client".into(),
            device_id: "device".into(),
            username: "me".into(),
            status: "online".into(),
            v1_jwt: "secret-v1".into(),
        };
        let shown = format!("{session:?} {session:#?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("[REDACTED]") && shown.contains("me"));
    }

    #[test]
    fn tokens_and_passwords_are_masked() {
        for (text, masked) in [
            ("Authorization: Bearer abc.def-1_2", "Authorization: Bearer [REDACTED]"),
            ("set-cookie: JWT=abc123; Path=/", "set-cookie: JWT=[REDACTED]; Path=/"),
            ("sent jwt abc123, again JWT xyz", "sent jwt [REDACTED], again JWT [REDACTED]"),
            ("bad token eyJhbGci.eyJzdWIi.c2ln-_9!", "bad token [REDACTED_JWT]!"),
            ("ışık eyJa.b.c ve eyJd.e.f", "ışık [REDACTED_JWT] ve [REDACTED_JWT]"),
            (
                r#"{"refreshToken":"r1","password": "p\"w","n":1}"#,
                r#"{"refreshToken":"[REDACTED]","password": "[REDACTED]","n":1}"#,
            ),
        ] {
            assert_eq!(redact_sensitive(text), masked);
        }
        // Nothing secret: left exactly as it was.
        for plain in ["HTTP 401: expired", "eyJ", "eyJabc.def", "eyJ.a.b", r#"{"password":["app.account.password_invalid"]}"#] {
            assert_eq!(redact_sensitive(plain), plain);
        }
    }

    #[test]
    fn an_error_body_is_masked_before_it_is_cut() {
        let body: &'static str = Box::leak(format!("{}Bearer {}", "x".repeat(280), "s".repeat(80)).into_boxed_str());
        let (base, _server) = answer_once(403, body);
        let error = Wfm::for_test(base).my_orders().unwrap_err();
        assert!(error.contains("Bearer [REDACTED]") && !error.contains("sss"), "{error}");
    }

    #[test]
    fn a_failed_login_reports_neither_the_email_nor_the_password() {
        let (base, _server) = answer_once(401, r#"{"error":"tenno@example.com hunter2"}"#);
        let error = Wfm::for_test(base).login("tenno@example.com", "hunter2").unwrap_err();
        assert!(error.starts_with("Login failed") && error.contains("401"), "{error}");
        assert!(!error.contains("tenno@example.com") && !error.contains("hunter2"), "{error}");
    }

    #[test]
    fn the_shared_agent_speaks_tls() {
        // Without a connector ureq fails every https:// URL before the handshake.
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut first = [0; 1];
            listener.accept().unwrap().0.read_exact(&mut first).unwrap();
            first[0]
        });
        assert!(Wfm::new().get_bytes(&url, Duration::from_secs(5)).is_err());
        // 0x16 opens a TLS handshake record.
        assert_eq!(server.join().unwrap(), 0x16);
    }

    /// Platinum of the sell orders `item_orders` keeps from a fixed response.
    fn sell_prices(rank: Option<u32>, subtype: Option<&str>) -> Vec<u64> {
        let (base, server) = answer_once(200, r#"{"data":[
            {"type":"sell","platinum":5,"subtype":"intact","user":{"status":"ingame"}},
            {"type":"sell","platinum":20,"subtype":"radiant","user":{"status":"ingame"}},
            {"type":"sell","platinum":30,"rank":0,"user":{"status":"ingame"}},
            {"type":"sell","platinum":90,"rank":10,"user":{"status":"ingame"}}
        ]}"#);
        let book = Wfm::for_test(base).item_orders("x", rank, subtype).unwrap();
        server.join().unwrap();
        book["sell"].as_array().unwrap().iter().map(|o| o["platinum"].as_u64().unwrap()).collect()
    }

    #[test]
    fn item_orders_filters_by_subtype() {
        assert_eq!(sell_prices(None, Some("radiant")), [20]);
        assert_eq!(sell_prices(None, Some("intact")), [5]);
        assert!(sell_prices(None, Some("flawless")).is_empty());
    }

    #[test]
    fn item_orders_filters_by_rank_and_keeps_all_without_a_filter() {
        assert_eq!(sell_prices(Some(0), None), [30]);
        assert_eq!(sell_prices(None, None), [5, 20, 30, 90]);
    }

    #[test]
    fn item_orders_sorts_bundles_by_unit_price_before_the_cap() {
        // Fifteen 7p singles would push a plain price sort's 30p bundle (5p each)
        // off the sell list; the 8p single beats every one of them as a buy.
        let single = |kind: &str, platinum: u32| {
            serde_json::json!({"type": kind, "platinum": platinum, "perTrade": 1, "user": {"status": "ingame"}})
        };
        let mut data = Vec::new();
        for kind in ["sell", "buy"] {
            data.extend((0..15).map(|_| single(kind, 7)));
            data.push(serde_json::json!({"type": kind, "platinum": 30, "perTrade": 6, "user": {"status": "ingame"}}));
        }
        data.push(single("buy", 8));
        let body: &'static str = Box::leak(serde_json::json!({ "data": data }).to_string().into_boxed_str());

        let (base, server) = answer_once(200, body);
        let book = Wfm::for_test(base).item_orders("x", None, None).unwrap();
        server.join().unwrap();
        let prices = |side: &str| -> Vec<u64> {
            book[side].as_array().unwrap().iter().map(|o| o["platinum"].as_u64().unwrap()).collect()
        };
        let (sell, buy) = (prices("sell"), prices("buy"));
        assert_eq!((sell.len(), sell[0], sell[1]), (15, 30, 7));
        // Buy: richest per unit first, so the 5p-each bundle falls past the cap.
        assert_eq!((buy.len(), buy[0], buy[1]), (15, 8, 7));
        assert!(!buy.contains(&30));
    }

    /// An order as the site sends it, with all the fields nobody here reads.
    fn wire_order(id: &str, kind: &str, platinum: u32, status: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut order = serde_json::json!({
            "id": id, "type": kind, "platinum": platinum, "quantity": 2, "visible": true,
            "createdAt": "2024-01-01T00:00:00Z", "creationDate": "2024-01-01", "updatedAt": "2024-01-02T00:00:00Z",
            "itemId": "54aae292e7798909064f1575", "group": "all", "region": "en", "platform": "pc",
            "note": "quote \" slash \\ ışık \u{1F600}", "tags": ["a", { "b": [1, 2.5, null] }], "closed": false,
            "user": {
                "id": "u1", "ingameName": format!("Tenno-{id}"), "slug": "tenno", "avatar": "user/avatar/x.png",
                "reputation": 7, "platform": "pc", "crossplay": true, "locale": "en", "status": status,
                "lastSeen": "2024-01-02T00:00:00Z", "background": null,
                "activity": { "type": "UNKNOWN", "details": "x", "startedAt": null },
            },
        });
        order.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        order
    }

    fn parse_book(answer: &serde_json::Value, rank: Option<u32>, subtype: Option<&str>, cap: usize) -> serde_json::Value {
        parse_item_orders_reader(answer.to_string().as_bytes(), rank, subtype, cap).unwrap()
    }

    fn book_ids<'a>(book: &'a serde_json::Value, side: &str) -> Vec<&'a str> {
        book[side].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_streamed_book_keeps_exactly_the_fields_that_are_read() {
        let extra = serde_json::json!({ "rank": 0, "subtype": "radiant", "perTrade": 6 });
        let answer = serde_json::json!({
            "apiVersion": "0.22.7", "meta": { "data": [{ "type": "sell" }] },
            "data": [
                wire_order("full", "sell", 30, "ingame", extra),
                wire_order("bare", "buy", 4, "offline", serde_json::json!({})),
                wire_order("other", "gift", 1, "ingame", serde_json::json!({})),
            ],
            "error": null,
        });
        assert_eq!(
            parse_book(&answer, None, None, 15),
            serde_json::json!({
                "sell": [{
                    "id": "full", "type": "sell", "platinum": 30, "quantity": 2, "rank": 0, "subtype": "radiant",
                    "perTrade": 6, "user": { "ingameName": "Tenno-full", "reputation": 7, "status": "ingame" },
                }],
                "buy": [{
                    "id": "bare", "type": "buy", "platinum": 4, "quantity": 2,
                    "user": { "ingameName": "Tenno-bare", "reputation": 7, "status": "offline" },
                }],
            })
        );
    }

    #[test]
    fn a_streamed_book_is_filtered_sorted_and_cut() {
        let plain = || serde_json::json!({});
        let mut data = Vec::new();
        for kind in ["sell", "buy"] {
            data.extend([
                wire_order("offline", kind, 5, "offline", plain()),
                wire_order("online", kind, 5, "online", plain()),
                wire_order("single", kind, 7, "ingame", plain()),
                // 5p each, as much as the single after it.
                wire_order("bundle", kind, 30, "ingame", serde_json::json!({ "perTrade": 6 })),
                wire_order("five", kind, 5, "ingame", plain()),
            ]);
        }
        let answer = serde_json::json!({ "data": data });
        let book = parse_book(&answer, None, None, usize::MAX);
        assert_eq!(book_ids(&book, "sell"), ["five", "bundle", "single", "online", "offline"]);
        assert_eq!(book_ids(&book, "buy"), ["single", "bundle", "five", "online", "offline"]);
        let book = parse_book(&answer, None, None, 2);
        assert_eq!(book_ids(&book, "sell"), ["five", "bundle"]);
        assert_eq!(book_ids(&book, "buy"), ["single", "bundle"]);

        let variant = |id, rank: Option<u32>, subtype: Option<&str>| {
            wire_order(id, "sell", 9, "ingame", serde_json::json!({ "rank": rank, "subtype": subtype }))
        };
        let answer = serde_json::json!({ "data": [
            variant("a", Some(0), Some("intact")), variant("b", Some(5), Some("intact")),
            variant("c", Some(0), Some("radiant")), variant("d", None, None),
        ] });
        assert_eq!(book_ids(&parse_book(&answer, Some(0), None, 15), "sell"), ["a", "c"]);
        assert_eq!(book_ids(&parse_book(&answer, None, Some("intact"), 15), "sell"), ["a", "b"]);
        assert_eq!(book_ids(&parse_book(&answer, Some(0), Some("radiant"), 15), "sell"), ["c"]);
        assert_eq!(book_ids(&parse_book(&answer, None, None, 15), "sell"), ["a", "b", "c", "d"]);
    }

    #[test]
    fn a_long_book_is_cut_while_reading_as_if_it_were_sorted_at_once() {
        // Many ties, so an unstable cut would show.
        let data: Vec<_> = (0..1000u32)
            .map(|i| {
                let kind = if i % 3 == 0 { "buy" } else { "sell" };
                let status = ["offline", "online", "ingame"][(i * 7 % 11 % 3) as usize];
                wire_order(&i.to_string(), kind, i * 37 % 23, status, serde_json::json!({ "perTrade": i % 4 }))
            })
            .collect();
        let answer = serde_json::json!({ "data": data });
        let all = parse_book(&answer, None, None, usize::MAX);
        assert_eq!(book_ids(&all, "sell").len() + book_ids(&all, "buy").len(), 1000);
        for cap in [0, 1, 15, 40, 200] {
            let cut = parse_book(&answer, None, None, cap);
            for side in ["sell", "buy"] {
                assert_eq!(cut[side].as_array().unwrap()[..], all[side].as_array().unwrap()[..cap], "{side} {cap}");
            }
        }
    }

    #[test]
    fn missing_null_and_odd_fields_do_not_fail_a_book() {
        let body = r#"{"data":[
            {"type":"sell"},
            {"type":"sell","id":null,"platinum":null,"quantity":null,"rank":null,"subtype":null,"perTrade":null,"visible":null,"user":null},
            {"type":"sell","id":5,"platinum":"9","quantity":-1,"rank":1.5,"subtype":[],"perTrade":{},"visible":"no","user":[1]},
            {"type":"sell","id":"half","platinum":12.5,"quantity":1,"user":{"ingameName":null,"reputation":"x","status":"ingame"}},
            {"type":"sell","id":"hidden","platinum":3,"quantity":1,"visible":false,"user":{"ingameName":"H","reputation":-2,"status":"ingame"}},
            {"type":7}, {}, null, 5, "text", true, [1, {"type":"sell"}]
        ]}"#;
        let book = parse_item_orders_reader(body.as_bytes(), None, None, 15).unwrap();
        let empty = serde_json::json!({ "type": "sell", "quantity": 0, "user": { "ingameName": "", "reputation": 0, "status": "" } });
        assert_eq!(
            book,
            serde_json::json!({ "buy": [], "sell": [
                // `visible` is passed on here, so that a price watch can skip it.
                { "id": "hidden", "type": "sell", "platinum": 3, "quantity": 1, "visible": false,
                  "user": { "ingameName": "H", "reputation": -2, "status": "ingame" } },
                { "id": "half", "type": "sell", "platinum": 12.5, "quantity": 1,
                  "user": { "ingameName": "", "reputation": 0, "status": "ingame" } },
                empty, empty, empty,
            ] })
        );

        // An answer without orders is an empty book, a damaged one is an error.
        for odd in ["{}", "null", "[]", "5", r#"{"data":null}"#, r#"{"data":{"type":"sell"}}"#] {
            let book = parse_item_orders_reader(odd.as_bytes(), None, None, 15);
            assert_eq!(book, Ok(serde_json::json!({ "sell": [], "buy": [] })), "{odd}");
        }
        for bad in ["", "<html>", r#"{"data":[{"type":"sell"}"#, r#"{"data":[]} x"#] {
            let error = parse_item_orders_reader(bad.as_bytes(), None, None, 15).unwrap_err();
            assert!(error.starts_with("parse: "), "{bad}: {error}");
        }
    }

    #[test]
    fn an_unreadable_answer_keeps_the_prefix_of_its_call() {
        let (base, server) = answer_in_order(vec![(200, "<html>"); 7]);
        let wfm = Wfm::for_test(base);
        let order = NewOrder {
            item_id: "i".into(), order_type: "sell".into(), platinum: 1, quantity: 1, visible: true, rank: None,
            subtype: None, per_trade: None,
        };
        let auction = wfm.create_riven_auction("soma", "x", 8, 0, 0, "madurai", &[], 1, None, 0, "", true, true);
        for (error, prefix) in [
            (auction.unwrap_err(), "Parse auction response: "),
            (wfm.create_order(&order).unwrap_err(), "Parse: "),
            (wfm.update_order("o1", 1, 1, true).unwrap_err(), "Parse: "),
            (wfm.close_order("o1", 1).unwrap_err(), "Parse: "),
            (wfm.riven_attributes().unwrap_err(), "Parse: "),
            (wfm.switch_riven_type("a1", true, 1, None, true).unwrap_err(), "Parse auction entry: "),
            (wfm.my_riven_auctions(&[]).unwrap_err(), "Parse auctions: "),
        ] {
            assert!(error.starts_with(prefix), "{prefix}: {error}");
        }
        server.join().unwrap();
    }

    #[test]
    fn a_body_one_byte_over_the_limit_is_refused() {
        let body = br#"{"data":[1,2]}"#;
        let size = body.len() as u64;
        let read = |limit| read_json_bounded::<serde_json::Value, _>(&body[..], limit);
        assert_eq!(read(size).unwrap()["data"][1], 2);
        assert_eq!(read(size - 1), Err("response too large".into()));
        assert_eq!(read(3), Err("response too large".into()));
        // Broken but small: the syntax error is reported.
        assert!(read_json_bounded::<serde_json::Value, _>(&b"{"[..], 9).unwrap_err().contains("EOF"));

        // An order book padded with blanks to the real limit, then past it.
        let book = |size: u64| {
            let start = br#"{"data":[]}"#;
            let padding = std::io::repeat(b' ').take(size - start.len() as u64);
            parse_item_orders_reader(start.chain(padding), None, None, 15)
        };
        assert!(book(MAX_RESPONSE_BYTES).is_ok());
        assert_eq!(book(MAX_RESPONSE_BYTES + 1), Err("parse: response too large".into()));
    }

    #[test]
    fn compact_orders_stay_small() {
        let (user, order) = (std::mem::size_of::<CompactUser>(), std::mem::size_of::<CompactOrder>());
        assert!(user <= 40, "CompactUser = {user}");
        assert!(order <= 128, "CompactOrder = {order}");
    }

    /// An order in the book: (platinum, perTrade, user, status).
    type BookEntry<'a> = (u32, u32, &'a str, &'a str);

    /// Audit of a `kind` order of "Me" at `price` against `rivals`.
    fn audit(kind: &str, price: u32, rivals: &[BookEntry]) -> OrderAuditItem {
        let side: Vec<_> = rivals
            .iter()
            .map(|(platinum, per_trade, name, status)| {
                serde_json::json!({ "platinum": platinum, "perTrade": per_trade,
                                    "user": { "ingameName": name, "status": status } })
            })
            .collect();
        let mine = serde_json::json!({ "id": "o1", "type": kind, "platinum": price, "quantity": 3, "visible": true });
        evaluate_order_health(&mine, "flow", &serde_json::json!({ kind: side }), "Me")
    }

    fn verdict(kind: &str, price: u32, rivals: &[u32]) -> (&'static str, Option<u32>, i32) {
        let rivals: Vec<BookEntry> = rivals.iter().map(|p| (*p, 1, "Rival", "ingame")).collect();
        let item = audit(kind, price, &rivals);
        (item.status, item.suggested_price, item.delta)
    }

    #[test]
    fn a_sell_order_is_judged_against_the_cheapest_rival() {
        assert_eq!(verdict("sell", 50, &[]), ("noCompetition", None, 0));
        assert_eq!(verdict("sell", 50, &[60, 45, 47]), ("undercut", Some(44), -6));
        assert_eq!(verdict("sell", 20, &[60, 45]), ("underpriced", Some(44), 24));
        assert_eq!(verdict("sell", 45, &[45]), ("best", None, 0));
        // Both limits must be met: 4p is too little, and so is 5p of 100p.
        assert_eq!(verdict("sell", 6, &[10]).0, "best");
        assert_eq!(verdict("sell", 95, &[100]).0, "best");
        assert_eq!(verdict("sell", 88, &[100]), ("underpriced", Some(99), 11));
        // Never below 1p.
        assert_eq!(verdict("sell", 5, &[1]), ("undercut", Some(1), -4));
        assert_eq!(verdict("sell", 1, &[1]), ("best", None, 0));
    }

    #[test]
    fn a_buy_order_is_judged_against_the_highest_rival() {
        assert_eq!(verdict("buy", 30, &[]), ("noCompetition", None, 0));
        assert_eq!(verdict("buy", 30, &[10, 35, 20]), ("undercut", Some(36), 6));
        assert_eq!(verdict("buy", 60, &[10, 35]), ("underpriced", Some(36), -24));
        assert_eq!(verdict("buy", 35, &[35]), ("best", None, 0));
        assert_eq!(verdict("buy", 10, &[6]).0, "best");
        assert_eq!(verdict("buy", 100, &[95]).0, "best");
        assert_eq!(verdict("buy", 100, &[88]), ("underpriced", Some(89), -11));
    }

    #[test]
    fn only_other_ingame_players_are_rivals() {
        let item = audit(
            "sell",
            50,
            &[(1, 1, "ME", "ingame"), (2, 1, "me", "ingame"), (3, 1, "Away", "offline"), (4, 1, "Site", "online"),
              (0, 1, "Free", "ingame"), (48, 1, "Second", "ingame"), (40, 1, "First", "ingame")],
        );
        assert_eq!((item.best_competitor, item.second_competitor, item.competitor_count), (Some(40), Some(48), 2));
        assert_eq!(audit("buy", 5, &[(9, 1, "mE", "ingame")]).status, "noCompetition");

        // Without our real name in the session the order id still gives us away.
        let mine = serde_json::json!({ "id": "o1", "type": "sell", "platinum": 5,
                                       "user": { "ingameName": "Real", "status": "ingame" } });
        let book = serde_json::json!({ "sell": [mine] });
        assert_eq!(evaluate_order_health(&mine, "flow", &book, "Tenno").competitor_count, 0);
    }

    #[test]
    fn bundles_are_compared_by_unit_price() {
        // 30p for six is 5p each, cheaper than the 7p single.
        let item = audit("sell", 9, &[(7, 1, "Single", "ingame"), (30, 6, "Bundle", "ingame")]);
        assert_eq!((item.best_competitor, item.second_competitor, item.suggested_price), (Some(5), Some(7), Some(4)));
        // Our own bundle as well: 60p for six is 10p each.
        let mine = serde_json::json!({ "id": "o1", "type": "sell", "platinum": 60, "perTrade": 6, "quantity": 12 });
        let book = serde_json::json!({ "sell": [{ "platinum": 8, "user": { "ingameName": "A", "status": "ingame" } }] });
        let item = evaluate_order_health(&mine, "flow", &book, "Me");
        assert_eq!((item.my_price, item.suggested_price, item.delta), (10, Some(7), -3));
        for (platinum, per_trade, unit) in [(31, 6, 5), (33, 6, 6), (1, 6, 1), (7, 0, 7)] {
            let order = serde_json::json!({ "platinum": platinum, "perTrade": per_trade });
            assert_eq!(unit_platinum(&order), Some(unit), "{platinum}/{per_trade}");
        }
    }

    #[test]
    fn an_audit_row_has_the_fields_the_frontend_expects() {
        use crate::seller::intel::tests::{json_fields, ts_fields};
        let row = serde_json::to_value(audit("sell", 50, &[(45, 1, "Rival", "ingame")])).unwrap();
        assert_eq!(json_fields(&row), ts_fields("OrderAuditItem"));
        assert_eq!(
            row,
            serde_json::json!({
                "orderId": "o1", "slug": "flow", "orderType": "sell", "myPrice": 50, "myQuantity": 3, "rank": null,
                "subtype": null, "bestCompetitor": 45, "secondCompetitor": null, "competitorCount": 1,
                "status": "undercut", "suggestedPrice": 44, "delta": -6,
            })
        );
    }

    #[test]
    fn an_audit_asks_once_per_variant_and_changes_nothing() {
        let (base, server) = answer_in_order(vec![
            (200, r#"{"data":[
                {"id":"s0","type":"sell","itemId":"i1","rank":0,"platinum":20,"quantity":1,"visible":true},
                {"id":"b0","type":"buy","itemId":"i1","rank":0,"platinum":5,"quantity":1,"visible":true},
                {"id":"s5","type":"sell","itemId":"i1","rank":5,"platinum":40,"quantity":1,"visible":true},
                {"id":"hidden","type":"sell","itemId":"i2","platinum":9,"quantity":1,"visible":false},
                {"id":"unknown","type":"sell","itemId":"i9","platinum":9,"quantity":1,"visible":true},
                {"id":"broken","type":"sell","itemId":"i3","platinum":9,"quantity":1,"visible":true}
            ]}"#),
            (200, r#"{"data":[
                {"id":"s0","type":"sell","rank":0,"platinum":20,"user":{"ingameName":"ME","status":"ingame"}},
                {"id":"x","type":"sell","rank":0,"platinum":15,"user":{"ingameName":"A","status":"ingame"}},
                {"id":"y","type":"buy","rank":0,"platinum":8,"user":{"ingameName":"B","status":"ingame"}}
            ]}"#),
            (200, r#"{"data":[{"id":"x","type":"sell","rank":0,"platinum":15,"user":{"ingameName":"A","status":"ingame"}}]}"#),
            (500, "oops"),
        ]);
        let slugs = HashMap::from([("i1", "flow"), ("i2", "vitality"), ("i3", "broken")].map(|(k, v)| (k.into(), v.into())));
        let report = Wfm::for_test(base).audit_my_orders(&slugs).unwrap();
        let seen: Vec<_> = report.iter().map(|r| (r.order_id.as_str(), r.status, r.suggested_price)).collect();
        assert_eq!(
            seen,
            [("s0", "undercut", Some(14)), ("b0", "undercut", Some(9)), ("s5", "noCompetition", None)]
        );
        let requests = server.join().unwrap();
        for (request, path) in requests.iter().zip(["/v2/orders/my", "/v2/orders/item/flow", "/v2/orders/item/flow", "/v2/orders/item/broken"]) {
            assert!(request.starts_with(&format!("GET {path} ")), "{request}");
        }
    }

    #[test]
    fn an_audit_stops_at_the_variant_limit_and_when_the_site_is_down() {
        let orders: Vec<_> = (0..MAX_AUDIT_GROUPS + 5)
            .map(|i| serde_json::json!({ "id": format!("o{i}"), "type": "sell", "platinum": 9, "quantity": 1,
                                         "visible": true, "item": { "slug": format!("item_{i}") } }))
            .collect();
        let mine: &'static str = Box::leak(serde_json::json!({ "data": orders }).to_string().into_boxed_str());

        let mut answers = vec![(200, mine)];
        answers.extend([(200, r#"{"data":[]}"#); MAX_AUDIT_GROUPS]);
        let (base, server) = answer_in_order(answers);
        let wfm = Wfm::for_test(base);
        // The real pace would make this test take ten seconds.
        *wfm.limiter.lock().unwrap() = RateLimiter::new(1000, Duration::from_secs(1));
        assert_eq!(wfm.audit_my_orders(&HashMap::new()).unwrap().len(), MAX_AUDIT_GROUPS);
        server.join().unwrap();

        let (base, server) = answer_in_order(vec![(200, mine), (500, "x"), (500, "x"), (500, "x")]);
        let error = Wfm::for_test(base).audit_my_orders(&HashMap::new()).unwrap_err();
        assert!(error.starts_with("orders: "), "{error}");
        server.join().unwrap();

        let wfm = Wfm::new();
        assert_eq!(wfm.audit_my_orders(&HashMap::new()), Err("Not logged in to warframe.market".into()));
    }

    fn tokens(wfm: &Wfm) -> (String, String) {
        let json: serde_json::Value = serde_json::from_str(&wfm.token_json().unwrap()).unwrap();
        (json["accessToken"].as_str().unwrap().into(), json["refreshToken"].as_str().unwrap().into())
    }

    #[test]
    fn a_refresh_sends_the_refresh_token_and_stores_the_new_pair() {
        let (base, server) = answer_once(200, r#"{"data":{"accessToken":"new","refreshToken":"next"}}"#);
        let wfm = Wfm::for_test(base);
        wfm.refresh().unwrap();
        assert_eq!(tokens(&wfm), ("new".into(), "next".into()));
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /auth/refresh "));
        assert!(request.contains(r#""refreshToken":"refresh""#));
    }

    #[test]
    fn a_refresh_without_a_new_refresh_token_keeps_the_old_one() {
        let (base, _server) = answer_once(200, r#"{"data":{"accessToken":"new"}}"#);
        let wfm = Wfm::for_test(base);
        wfm.refresh().unwrap();
        assert_eq!(tokens(&wfm), ("new".into(), "refresh".into()));
    }

    #[test]
    fn a_failed_refresh_leaves_the_session_as_it_was() {
        for (status, body) in [(401, r#"{"error":"expired"}"#), (200, r#"{"data":{}}"#), (200, "not json")] {
            let (base, _server) = answer_once(status, body);
            let wfm = Wfm::for_test(base);
            assert!(wfm.refresh().is_err(), "{status} {body}");
            assert_eq!(tokens(&wfm), ("old".into(), "refresh".into()));
        }
    }

    #[test]
    fn a_login_without_a_refresh_token_cannot_refresh() {
        // Port 9 is never contacted: the call fails before any request.
        let wfm = Wfm::for_test("http://127.0.0.1:9".into());
        wfm.session.lock().unwrap().as_mut().unwrap().refresh_token.clear();
        assert_eq!(wfm.refresh(), Err("No refresh token".into()));
        wfm.clear_session();
        assert_eq!(wfm.refresh(), Err("Not logged in".into()));
    }
}
