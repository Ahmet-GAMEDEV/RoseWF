//! EE.log parsers for finished trades and warframe.market whispers.
//!
//! Extracted from FrameForge's `log_watcher.rs` (GPL-3.0, WyrmStudios). Reading
//! the log is plain file I/O; nothing here touches the game process.

use std::collections::HashMap;

// ── Trade dialog parser ───────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct ParsedTrade {
    pub with_player: String,
    pub trade_type: String,
    pub offered_items: Vec<(String, i64)>,
    pub offered_plat: i64,
    pub received_items: Vec<(String, i64)>,
    pub received_plat: i64,
    pub session_id: String,
    pub timestamp: String,
}

const MAX_TRADE_BUFFER_BYTES: usize = 256 * 1024;
const TRADE_SUCCESS_MARKER: &str = "the trade was successful";
/// What the trade buffer keeps allocated once a trade is read.
const IDLE_TRADE_BUFFER_BYTES: usize = 4096;

/// ASCII case-insensitive `contains`, without a lowercased copy.
pub(crate) fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    needle.is_empty() || haystack.as_bytes().windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

/// ASCII case-insensitive `rfind`. The index is a character boundary: non-ASCII
/// bytes only match exactly, so a match starts where the needle's first
/// character does.
fn rfind_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return Some(haystack.len());
    }
    haystack.as_bytes().windows(needle.len()).rposition(|w| w.eq_ignore_ascii_case(needle))
}

/// ASCII case-insensitive `find`. Safe to slice `haystack` at the returned
/// index because non-ASCII bytes only match themselves.
fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return Some(0);
    }
    haystack.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle))
}

/// Clean a single item line from a trade dialog:
/// strips Warframe PUA rank-dot characters and normalises mod rank suffixes.
pub fn clean_trade_item(raw: &str) -> String {
    let raw = raw.trim();
    let filled = raw.chars().filter(|&c| c == '\u{E114}').count();
    let total  = raw.chars().filter(|&c| c == '\u{E114}' || c == '\u{E112}').count();
    if total > 0 {
        let base: String = raw.chars().take_while(|&c| c != '\u{E114}' && c != '\u{E112}').collect();
        let base = base.trim();
        return if filled == 0 { format!("{} (R0)", base) } else { format!("{} (R{})", base, filled) };
    }
    if let Some(p) = raw.find(" (") {
        let inside = &raw[p + 2..];
        if let Some(r) = find_ascii_ci(inside, "rank ") {
            let rank_n = inside[r + 5..].trim_end_matches(')').trim();
            return format!("{} (R{})", &raw[..p], rank_n);
        }
        return raw[..p].trim().to_string();
    }
    raw.to_string()
}

/// Parse all items from one section of a trade dialog (offered or received).
/// Handles both repeated-line stacking and "Item x N" inline quantities.
fn extract_trade_items(section: &str) -> Vec<(String, i64)> {
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, i64> = HashMap::new();
    for line in section.lines() {
        let raw = line.trim();
        if raw.is_empty() || contains_ascii_ci(raw, "platinum") { continue; }
        let (raw_name, qty) = if let Some(x_pos) = raw.rfind(" x ") {
            let qty_part = raw[x_pos + 3..].trim();
            if let Ok(n) = qty_part.parse::<i64>() { (&raw[..x_pos], n) } else { (raw, 1i64) }
        } else {
            (raw, 1i64)
        };
        let name = clean_trade_item(raw_name);
        if !name.is_empty() {
            if !counts.contains_key(&name) { order.push(name.clone()); }
            *counts.entry(name).or_insert(0) += qty;
        }
    }
    order.into_iter().map(|k| { let q = counts[&k]; (k, q) }).collect()
}

/// Parse the full trade confirmation dialog from EE.log.
/// Returns None if the dialog doesn't contain the expected markers.
fn parse_trade_dialog(raw: &str) -> Option<ParsedTrade> {
    // Player names in this dialog are sometimes suffixed by a private-use-area
    // glyph (e.g. U+E000, an in-game rank/status icon) with no preceding space —
    // strip trailing PUA codepoints so `with_player` doesn't carry it along.
    let with_player = raw.find("will receive from ")
        .and_then(|i| { let a = &raw[i + 18..]; a.find(" the following").map(|j| {
            a[..j].trim().trim_end_matches(|c: char| ('\u{E000}'..='\u{F8FF}').contains(&c)).trim().to_string()
        }) })?;
    let offered_raw = raw.find("You are offering:")
        .and_then(|i| { let a = &raw[i + 17..]; a.find("and will receive from").map(|j| a[..j].trim().to_string()) })
        .unwrap_or_default();
    let received_raw = raw.find("the following:")
        .and_then(|i| { let a = &raw[i + 14..]; a.find(", title=").map(|j| a[..j].trim().to_string()) })
        .unwrap_or_default();

    let parse_plat = |s: &str| -> i64 {
        s.find("Platinum x ")
            .and_then(|i| s[i + 11..].split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };

    let offered_plat  = parse_plat(&offered_raw);
    let received_plat = parse_plat(&received_raw);
    let offered_items  = extract_trade_items(&offered_raw);
    let received_items = extract_trade_items(&received_raw);

    if offered_items.is_empty() && received_items.is_empty() && offered_plat == 0 && received_plat == 0 {
        return None;
    }

    let trade_type = if offered_plat > 0 { "purchase" } else if received_plat > 0 { "sale" } else { "trade" };
    let now = chrono::Utc::now();

    Some(ParsedTrade {
        with_player,
        trade_type: trade_type.to_string(),
        offered_items,
        offered_plat,
        received_items,
        received_plat,
        session_id: now.format("%Y%m%dT%H%M%S%3f").to_string(),
        timestamp: now.to_rfc3339(),
    })
}

/// Keep enough raw EE.log text to reconstruct a trade dialog when Windows wakes
/// the tailer while Warframe is still writing the multi-line log entry.
pub fn collect_trade_completion(
    buf: &str,
    trade_buffer: &mut String,
) -> (bool, Option<ParsedTrade>) {
    trade_buffer.push_str(buf);
    if trade_buffer.len() > MAX_TRADE_BUFFER_BYTES {
        let mut start = trade_buffer.len() - MAX_TRADE_BUFFER_BYTES;
        while !trade_buffer.is_char_boundary(start) {
            start += 1;
        }
        trade_buffer.drain(..start);
    }

    let mut scan_start = trade_buffer
        .len()
        .saturating_sub(buf.len() + TRADE_SUCCESS_MARKER.len());
    while !trade_buffer.is_char_boundary(scan_start) {
        scan_start += 1;
    }
    if !contains_ascii_ci(&trade_buffer[scan_start..], TRADE_SUCCESS_MARKER) {
        return (false, None);
    }

    let trade = rfind_ascii_ci(trade_buffer, "dialog::createokcancel")
        .and_then(|start| parse_trade_dialog(&trade_buffer[start..]));
    trade_buffer.clear();
    trade_buffer.shrink_to(IDLE_TRADE_BUFFER_BYTES);
    (true, trade)
}

// ── Mission / hub detection ──────────────────────────────────────────────────

/// Whether the player can trade right now, as far as the log tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameActivity {
    InMission,
    /// Orbiter, dojo, relay or town.
    InHub,
}

const LEVEL_LOAD: &str = "Loading level: ";
const MISSION_OVER: [&str; 3] = ["EndOfMatch.lua", "MissionComplete", "Returning to Orbiter"];
const HUB_LEVELS: [&str; 13] = [
    "Loading level: /Lotus/Levels/Proc/PlayerShip",
    "Loading level: /Lotus/Levels/Liset",
    "Loading level: /Lotus/Levels/Dojo",
    "Loading level: /Lotus/Levels/Relay",
    "Loading level: /Lotus/Levels/Hub",
    "Loading level: /Lotus/Levels/Cetus",
    "Loading level: /Lotus/Levels/Solaris",
    "Loading level: /Lotus/Levels/DeimosHub",
    "Loading level: /Lotus/Levels/ZarimanHub",
    "Loading level: /Lotus/Levels/SanctumHub",
    "Loading level: /Lotus/Levels/MallHub",
    "Loading level: /Lotus/Levels/IronWake",
    "Loading level: /Lotus/Levels/Maroo",
];

/// What an EE.log line says about where the player is; `None` for most lines.
/// Allocates nothing: it runs on every line the game writes.
pub fn detect_game_activity(line: &str) -> Option<GameActivity> {
    let has = |needle: &&str| contains_ascii_ci(line, needle);
    if MISSION_OVER.iter().any(has) {
        return Some(GameActivity::InHub);
    }
    if contains_ascii_ci(line, LEVEL_LOAD) {
        // The hub paths are only worth searching for on a level load.
        let hub = HUB_LEVELS.iter().any(has);
        return Some(if hub { GameActivity::InHub } else { GameActivity::InMission });
    }
    ["MissionStarted", "StartRound"].iter().any(has).then_some(GameActivity::InMission)
}

// ── WFM whisper parsing ──────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct ParsedWfmWhisper {
    pub from: String,
    pub item: Option<String>,
    pub price: Option<u64>,
    /// Always the *local player's own* role in the trade: "buy" means the
    /// local player is the buyer (`from` is the seller), "sell" means the
    /// local player is the seller (`from` is the buyer) — regardless of
    /// which literal phrase ("I want to buy"/"I want to sell") appears in
    /// the message, and regardless of who actually sent it. See `incoming`.
    pub direction: &'static str,
    /// false for a whisper the local client sent ("IRC out:" — the message
    /// text describes the local player's own intent directly); true for one
    /// the local client received ("IRC in:" — the message text describes
    /// the *sender's* intent, which is the opposite of the local player's
    /// role, and the real sender must be read from the IRC prefix rather
    /// than the PRIVMSG target, which here is the local player).
    pub incoming: bool,
}

/// Find the IRC sender nick from a prefix of the form ":Nick!user@host"
/// appearing somewhere before "PRIVMSG " on an incoming IRC line. Standard
/// IRC wire format is ":<prefix> PRIVMSG <target> :<text>"; we scan tokens
/// right-to-left so a log-line marker that happens to start with ':' earlier
/// in the string (there are none today, but nothing guarantees that stays
/// true) can't be mistaken for the sender.
fn extract_irc_sender(before_privmsg: &str) -> Option<String> {
    before_privmsg
        .split_whitespace()
        .rev()
        .find(|tok| tok.starts_with(':') && tok.contains('!'))
        .and_then(|tok| tok[1..].find('!').map(|i| tok[1..1 + i].to_string()))
}

/// Parse a WFM trade-whisper line from EE.log, sent or received.
///
/// Outgoing real format: "... IRC out: PRIVMSG <name> :Hi! I want to buy: \"<item>\" for N platinum. (warframe.market)"
/// ("@From " never appears for outgoing whispers — PRIVMSG's target *is* the trade partner.)
///
/// Incoming format is NOT yet confirmed against a real captured EE.log line —
/// no "IRC in:" sample has been seen. This assumes Warframe mirrors standard
/// IRC wire syntax for the sender prefix: "... IRC in: :<name>!user@host PRIVMSG <local player> :Hi! I want to buy: \"<item>\" for N platinum. (warframe.market)".
/// If a real sample ever contradicts this, the WFM whisper debug log (see
/// `parse_and_emit_wfm_whisper`) is what should be used to correct it.
pub fn parse_wfm_whisper(raw: &str) -> ParsedWfmWhisper {
    let lower = raw.to_lowercase();
    // Default to the only shape this parser originally supported (outgoing)
    // if neither direction tag is present, so unrecognized lines don't
    // regress into being treated as incoming.
    let incoming = lower.contains("irc in:") && !lower.contains("irc out:");

    let privmsg_idx = raw.find("PRIVMSG ");
    let privmsg_target = privmsg_idx
        .map(|i| &raw[i + 8..])
        .and_then(|s| s.split(" :").next())
        .map(|s| s.trim().to_string());

    let from = if incoming {
        privmsg_idx
            .and_then(|i| extract_irc_sender(&raw[..i]))
            .unwrap_or_else(|| "Unknown".to_string())
    } else {
        privmsg_target.unwrap_or_else(|| "Unknown".to_string())
    };

    // The phrase always describes whoever SENT the whisper's own stated
    // intent. For an outgoing whisper that's the local player, so it's used
    // directly; for an incoming one it's the trade partner, so the local
    // player's actual role is the opposite.
    let (stated, item_prefix) = if raw.contains("want to sell: \"") {
        ("sell", "want to sell: \"")
    } else {
        ("buy", "want to buy: \"")
    };
    let direction: &'static str = if incoming {
        if stated == "sell" { "buy" } else { "sell" }
    } else {
        stated
    };

    let item = {
        let suffix = "\" for ";
        raw.find(item_prefix).and_then(|i| {
            let rest = &raw[i+item_prefix.len()..];
            rest.find(suffix).map(|j| sanitize_chat_item_name(&rest[..j]))
        })
    };
    let price: Option<u64> = raw.find(" for ").and_then(|i| {
        let rest = &raw[i+5..];
        rest.find(" platinum").and_then(|j| rest[..j].trim().parse().ok())
    });
    ParsedWfmWhisper { from, item, price, direction, incoming }
}

fn sanitize_chat_item_name(s: &str) -> String {
    let rank = s.chars().filter(|&c| ('\u{E000}'..='\u{F8FF}').contains(&c)).count();
    let clean = s.chars()
        .filter(|&c| !('\u{E000}'..='\u{F8FF}').contains(&c) && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if rank > 0 { format!("{clean} (R{rank})") } else { clean }
}

#[cfg(test)]
mod wfm_whisper_tests {
    use super::*;

    /// Real EE.log line (player name redacted) captured directly from a live
    /// game session for the "trade partner shows as Unknown" report
    /// (2026-11-08). The old extraction looked for an "@From " token that
    /// never appears for outgoing whispers — the recipient is the PRIVMSG
    /// target instead — and the item prefix was missing the colon that
    /// actually precedes the opening quote, so `item` was always None.
    #[test]
    fn outgoing_whisper_extracts_recipient_item_and_price() {
        let raw = "2602.089 Net [Info]: IRC out: PRIVMSG Mojhe1 :Hi! I want to buy: \"Mecha Recharge (rank 0)\" for 20 platinum. (warframe.market)";

        let parsed = parse_wfm_whisper(raw);

        assert_eq!(parsed.from, "Mojhe1");
        assert_eq!(parsed.item, Some("Mecha Recharge (rank 0)".to_string()));
        assert_eq!(parsed.price, Some(20));
        assert_eq!(parsed.direction, "buy", "local player is buying, so `from` is the seller, not someone who 'wants' the item");
        assert!(!parsed.incoming);
    }

    /// The seller-side WFM template ("want to sell") must be recognized too,
    /// and must not be misclassified as "buy" just because the message also
    /// contains the word "buy" nowhere relevant.
    #[test]
    fn outgoing_whisper_detects_sell_direction() {
        let raw = "Net [Info]: IRC out: PRIVMSG Buyer99 :Hi! I want to sell: \"Primed Flow\" for 15 platinum. (warframe.market)";

        let parsed = parse_wfm_whisper(raw);

        assert_eq!(parsed.from, "Buyer99");
        assert_eq!(parsed.item, Some("Primed Flow".to_string()));
        assert_eq!(parsed.direction, "sell", "local player is selling, so `from` is the buyer");
    }

    /// Second real example, with a dotted player name and a multi-word item,
    /// confirming the fix generalizes beyond the first captured line.
    #[test]
    fn outgoing_whisper_handles_dotted_names_and_multiword_items() {
        let raw = "Net [Info]: IRC out: PRIVMSG Mr.FaHai :Hi! I want to buy: \"Momentous Bond (rank 0)\" for 18 platinum. (warframe.market)";

        let parsed = parse_wfm_whisper(raw);

        assert_eq!(parsed.from, "Mr.FaHai");
        assert_eq!(parsed.item, Some("Momentous Bond (rank 0)".to_string()));
        assert_eq!(parsed.price, Some(18));
    }

    /// A line with no PRIVMSG target at all should fall back to "Unknown"
    /// rather than panicking or extracting garbage.
    #[test]
    fn whisper_without_privmsg_falls_back_to_unknown() {
        let raw = "some unrelated line mentioning (warframe.market) with no PRIVMSG";

        let parsed = parse_wfm_whisper(raw);

        assert_eq!(parsed.from, "Unknown");
        assert_eq!(parsed.item, None);
    }

    /// SPECULATIVE: no real "IRC in:" EE.log line has been captured yet. This
    /// assumes Warframe mirrors standard IRC wire syntax (":nick!user@host
    /// PRIVMSG target :text") for incoming lines, same as the outgoing
    /// format assumption documented on `parse_wfm_whisper`. If the WFM
    /// whisper debug log ever captures a real incoming line that doesn't
    /// match this, update this test (and the parser) from that real sample.
    #[test]
    fn incoming_whisper_flips_direction_and_reads_real_sender() {
        let raw = "Net [Info]: IRC in: :Mojhe1!Mojhe1@entries.warframe.com PRIVMSG LocalPlayer :Hi! I want to buy: \"Mecha Recharge (rank 0)\" for 20 platinum. (warframe.market)";

        let parsed = parse_wfm_whisper(raw);

        assert_eq!(parsed.from, "Mojhe1", "the trade partner, never the local player");
        assert_eq!(parsed.item, Some("Mecha Recharge (rank 0)".to_string()));
        assert_eq!(parsed.price, Some(20));
        assert!(parsed.incoming);
        assert_eq!(parsed.direction, "sell", "the sender wants to buy, so the local player's role is selling");
    }

    /// Same speculative format, "want to sell" case — local player's role
    /// must flip to "buy".
    #[test]
    fn incoming_whisper_sell_phrase_flips_to_local_buy() {
        let raw = "Net [Info]: IRC in: :Buyer99!Buyer99@entries.warframe.com PRIVMSG LocalPlayer :Hi! I want to sell: \"Primed Flow\" for 15 platinum. (warframe.market)";

        let parsed = parse_wfm_whisper(raw);

        assert_eq!(parsed.from, "Buyer99");
        assert!(parsed.incoming);
        assert_eq!(parsed.direction, "buy", "the sender wants to sell, so the local player's role is buying");
    }

    /// If an incoming line doesn't carry a recognizable IRC sender prefix,
    /// fall back to "Unknown" — never reuse the PRIVMSG target, which for an
    /// incoming line is the local player, not the trade partner.
    #[test]
    fn incoming_whisper_without_recognizable_prefix_falls_back_to_unknown() {
        let raw = "Net [Info]: IRC in: PRIVMSG LocalPlayer :Hi! I want to buy: \"Primed Flow\" for 15 platinum. (warframe.market)";

        let parsed = parse_wfm_whisper(raw);

        assert_eq!(parsed.from, "Unknown");
        assert!(parsed.incoming);
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;

    #[test]
    fn a_level_load_outside_the_hubs_is_a_mission() {
        for line in [
            "12.3 Sys [Info]: Loading level: /Lotus/Levels/Proc/Grineer/GrineerGalleonExterminate",
            "Script [Info]: ThemedSquadOverlay.lua: MissionStarted",
            "Game [Info]: startround 2",
        ] {
            assert_eq!(detect_game_activity(line), Some(GameActivity::InMission), "{line}");
        }
    }

    #[test]
    fn hubs_and_the_end_of_a_mission_are_tradeable() {
        for line in HUB_LEVELS.iter().chain(&MISSION_OVER) {
            let line = format!("99.1 Sys [Info]: {line}/x");
            assert_eq!(detect_game_activity(&line), Some(GameActivity::InHub), "{line}");
        }
        let shouted = "LOADING LEVEL: /LOTUS/LEVELS/DOJO/clan";
        assert_eq!(detect_game_activity(shouted), Some(GameActivity::InHub));
    }

    #[test]
    fn other_lines_say_nothing() {
        for line in ["", "Net [Info]: Sending LOADING message", "Script [Info]: Dialog::CreateOkCancel(description=x)"] {
            assert_eq!(detect_game_activity(line), None, "{line}");
        }
    }
}

#[cfg(test)]
mod trade_dialog_tests {
    use super::*;

    /// Real (player-redacted) dialog text captured from EE.log for a trade where
    /// the local player sold 4 Sevagoth Prime blueprints for 33 platinum. The
    /// player name is followed by a private-use-area glyph (U+E000) with no
    /// preceding space, and item lines are prefixed with a bare '\r'.
    /// Regression coverage for the "trades not detected" report (2026-09-28):
    /// the backend-modularization refactor (eaaaa42) accidentally turned the
    /// single-stage `received_raw` extraction into a two-stage one that
    /// re-searched the already-stripped substring for "the following:" — a
    /// string that, by construction, could never be found there again, so
    /// every trade's received side (items and/or platinum) silently vanished.
    #[test]
    fn trade_sale_for_platinum_extracts_received_plat_and_offered_items() {
        let raw = "1037.335 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:\n\rSevagoth Prime Chassis Blueprint\n\rSevagoth Prime Neuroptics Blueprint\n\rSevagoth Prime Systems Blueprint\n\rSevagoth Prime Blueprint\r\n\r\nand will receive from Winter.Mine\u{E000} the following:\n\rPlatinum x 33, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)\n";

        let parsed = parse_trade_dialog(raw).expect("dialog should parse");
        assert_eq!(parsed.with_player, "Winter.Mine", "trailing PUA glyph should be stripped from the player name");
        assert_eq!(parsed.trade_type, "sale");
        assert_eq!(parsed.received_plat, 33, "platinum received must survive the received_raw extraction");
        assert_eq!(parsed.offered_plat, 0);
        assert!(parsed.received_items.is_empty());
        assert_eq!(
            parsed.offered_items,
            vec![
                ("Sevagoth Prime Chassis Blueprint".to_string(), 1),
                ("Sevagoth Prime Neuroptics Blueprint".to_string(), 1),
                ("Sevagoth Prime Systems Blueprint".to_string(), 1),
                ("Sevagoth Prime Blueprint".to_string(), 1),
            ]
        );
    }

    /// A purchase (offering platinum, receiving an item) must also keep its
    /// received side — this was silently empty under the same bug, which meant
    /// `useOverlays.ts`'s `tradeType === "purchase"` branch had nothing to log.
    #[test]
    fn trade_purchase_extracts_received_items() {
        let raw = "Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:\r\nPlatinum x 20\r\n\r\nand will receive from Buyer123 the following:\r\nAyatan Anasa Sculpture, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)";

        let parsed = parse_trade_dialog(raw).expect("dialog should parse");
        assert_eq!(parsed.trade_type, "purchase");
        assert_eq!(parsed.offered_plat, 20);
        assert_eq!(parsed.received_items, vec![("Ayatan Anasa Sculpture".to_string(), 1)]);
    }

    fn dialog(offered: &str, received: &str) -> String {
        format!("Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:\r\n{offered}\r\n\r\nand will receive from Buyer123 the following:\r\n{received}, title= leftItem=/Menu/Confirm_Item_Ok)\n")
    }

    #[test]
    fn quantities_repeats_and_rank_dots_add_up_per_item() {
        let flow_r2 = "Primed Flow \u{E114}\u{E114}\u{E112}\u{E112}";
        let flow_r0 = "Primed Flow \u{E112}\u{E112}\u{E112}\u{E112}";
        let offered = format!("Forma Blueprint x 3\r\n{flow_r2}\r\nForma Blueprint\r\n{flow_r0}\r\n{flow_r2}");
        let parsed = parse_trade_dialog(&dialog(&offered, "Platinum x 40")).expect("dialog should parse");
        assert_eq!(
            parsed.offered_items,
            vec![
                ("Forma Blueprint".to_string(), 4),
                ("Primed Flow (R2)".to_string(), 2),
                ("Primed Flow (R0)".to_string(), 1),
            ]
        );
        assert_eq!((parsed.trade_type.as_str(), parsed.received_plat), ("sale", 40));
    }

    #[test]
    fn items_for_items_is_a_plain_trade() {
        let parsed = parse_trade_dialog(&dialog("Forma Blueprint", "Orokin Cell x 2")).expect("dialog should parse");
        assert_eq!(parsed.trade_type, "trade");
        assert_eq!((parsed.offered_plat, parsed.received_plat), (0, 0));
        assert_eq!(parsed.offered_items, vec![("Forma Blueprint".to_string(), 1)]);
        assert_eq!(parsed.received_items, vec![("Orokin Cell".to_string(), 2)]);
    }

    #[test]
    fn an_overflowing_buffer_is_cut_on_a_character_boundary() {
        // Three bytes each, so the cut at `len - MAX` falls inside a character.
        let filler = "€".repeat(MAX_TRADE_BUFFER_BYTES);
        assert!(!filler.is_char_boundary(filler.len() - MAX_TRADE_BUFFER_BYTES));
        let mut buffer = String::new();
        assert!(!collect_trade_completion(&filler, &mut buffer).0);
        assert!(buffer.len() <= MAX_TRADE_BUFFER_BYTES && buffer.len() > MAX_TRADE_BUFFER_BYTES - 3);

        // A trade written after the overflow is still read.
        let log = format!("{}The trade was successful\n", dialog("Forma Blueprint", "Platinum x 9"));
        let (done, parsed) = collect_trade_completion(&log, &mut buffer);
        assert!(done && buffer.is_empty());
        assert_eq!(parsed.expect("trade").received_plat, 9);
    }

    #[test]
    fn the_marker_search_may_start_inside_a_character() {
        let mut buffer = "€".repeat(100) + "a";
        let start = buffer.len() + 1 - (1 + TRADE_SUCCESS_MARKER.len());
        assert!(!buffer.is_char_boundary(start));
        assert!(!collect_trade_completion("x", &mut buffer).0);
    }

    #[test]
    fn ascii_case_insensitive_search_keeps_utf8_offsets() {
        let text = "Títle €€ DIALOG::CreateOkCancel first, then Dialog::createOKcancel Éñ";
        let at = rfind_ascii_ci(text, "dialog::createokcancel").expect("found");
        assert_eq!(at, text.rfind("Dialog::createOKcancel").unwrap());
        assert!(text[at..].starts_with("Dialog::createOKcancel"));
        assert!(contains_ascii_ci(text, "dialog::CREATEOKCANCEL FIRST"));
        assert!(contains_ascii_ci(text, "Éñ"), "non-ASCII matches exactly");
        assert!(!contains_ascii_ci(text, "éÑ"), "and is not case folded");
        assert!(!contains_ascii_ci("naïf", "much longer than the text"));
        assert_eq!(rfind_ascii_ci("naïf", "none"), None);
        assert!(contains_ascii_ci("", ""));
        assert_eq!(rfind_ascii_ci("ab", ""), Some(2));
    }

    #[test]
    fn a_finished_trade_gives_the_big_buffer_back() {
        let mut buffer = String::new();
        collect_trade_completion(&"x".repeat(200 * 1024), &mut buffer);
        assert!(buffer.capacity() >= 200 * 1024);

        let log = format!("{}THE TRADE WAS SUCCESSFUL\n", dialog("Forma Blueprint", "Platinum x 9"));
        let (done, parsed) = collect_trade_completion(&log, &mut buffer);
        assert!(done && parsed.is_some());
        assert!(buffer.capacity() <= IDLE_TRADE_BUFFER_BYTES, "capacity {}", buffer.capacity());
    }

    #[test]
    fn trade_completion_reassembles_split_log_reads() {
        let chunks = [
            "unrelated log text\nDialog::CreateOkCan",
            "cel(description=Are you sure? You are off",
            "ering:\r\nSaryn Prime Chassis Blueprint\r\n\r\nand will receive from Buyer123 the follow",
            "ing:\r\nPlatinum x 15, title= leftItem=/Menu/Confirm_Item_Ok)\nThe trade was succ",
            "essful\n",
        ];
        let mut trade_buffer = String::new();
        let mut result = None;

        for chunk in chunks {
            let (_, parsed) = collect_trade_completion(chunk, &mut trade_buffer);
            if parsed.is_some() {
                result = parsed;
            }
        }

        let parsed = result.expect("split dialog and completion should be reconstructed");
        assert_eq!(parsed.with_player, "Buyer123");
        assert_eq!(parsed.trade_type, "sale");
        assert_eq!(parsed.received_plat, 15);
        assert_eq!(parsed.offered_items, vec![("Saryn Prime Chassis Blueprint".to_string(), 1)]);
        assert!(trade_buffer.is_empty());
    }
}
