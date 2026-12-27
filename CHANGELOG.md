# Changelog

All notable changes to **RoseWF** (forked from [FrameForge](https://github.com/WyrmStudios/FrameForge)) are documented here.

## v1.0.1 — Final Release Hotfix (No Further Updates Planned)

### Bug Fix — Incoming In-Game Whisper Alerts & Sound Chime
- **Fixed missing sound/notification on incoming buyer whispers:** Warframe's `EE.log` does not record incoming private message bodies (`IRC in: PRIVMSG ...`), only `ChatRedux::AddTab: Adding tab with channel name: F<Player><PUA> to index <N>` when another player opens a whisper tab. RoseWF now parses real `ChatRedux::AddTab` DM events, strips trailing Warframe PUA platform glyphs, suppresses self-initiated whispers (`IRC out: WHOIS / WHO / PRIVMSG`), respects blocked buyers and Quiet Hours, and immediately fires the notification chime, Windows taskbar flash, desktop notification, top-right Toast card, and Buyer Queue entry with one-click `/invite <Player>` & `"2 min"` buttons.
- Preserves full item/price/lowball parsing whenever full WFM whisper lines are present, and prevents duplicate alerts.

## v1.0.0 — Initial Public Release

### Rebrand, Identity & Distribution
- Rebranded from *FrameForge Trader* to **RoseWF** (`v1.0.0`) with a custom glowing blue Warframe lotus-rose app icon (`32×32`, `128×128`, `256×256`, `512×512`, multi-size Windows `.ico`, macOS `.icns`).
- Full English localization across all UI tabs, 13 Market Guide templates, desktop notifications, tray menu, Rust errors/verdicts, CSV/JSON exports, and documentation.
- Seamless backward compatibility: reads FrameForge inventory cache (`%LOCALAPPDATA%\FrameForge`), supports legacy `FrameForgeTrader_WFM` credentials and `frameforge-trader-config` JSON backups.
- Added GitHub Actions CI & Release workflows (`.github/workflows/ci.yml`, `.github/workflows/release.yml`) to build verified Windows NSIS installers (`RoseWF_*_x64-setup.exe`) and portable `rosewf.exe` executables automatically.
- Added an English AI-contributor kit (`AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, `.antigravity/cloud-setup.sh`, `scripts/run-claude-worker.sh`).

### Trading Automation (100% Warframe ToS Compliant)
- **Automated Seller Engine:** Reads FrameForge inventory caches, filters mastered vs. unbuilt Prime sets, prices against live order books & 90-day statistics, enforces 48h/96h repricing with 24h anti-ping-pong protection and floor guards, and preserves all user-created/edited orders.
- **Zero-Alt-Tab Autopilot:** Lightweight 10s game/inventory/UTC-midnight watcher, `EE.log` mission/hub detection (`InMission`/`InHub`) with debounced WFM status management, daily trade cutoff, auto-copy whisper/invite/thank-you via native Windows clipboard (`CF_UNICODETEXT`), and automatic WTB closing on completed purchases.
- **Optional Auto-Buyer / Spread Flipper:** Disabled by default; enforces budget, slot, margin, liquidity, and `-15%` falling-knife guardrails, and automatically pauses during Trade Reserve without touching manual WTB orders.
- **Trade Reserve & Daily Plat Goal:** Reserves the last *N* daily trades for high-value items (`≥ minPrice`), supports daily net platinum targets with optional automatic `invisible` mode, and resets immediately at UTC midnight.
- **Smart Whisper Queue & Lowball Shield:** Groups multi-item buyers, tracks wait urgency, generates one-click invites/counter-offers/busy replies, tracks lowball strikes with optional auto-blocklist, and enforces customizable Quiet Hours.
- **Manual Order Health Audit & Quick Chat:** Read-only scanner comparing your visible orders against `ingame` rivals (bulk `perTrade` unit-price aware), one-click/bulk approved repricer, and customizable quick chat phrases.
- **Target Price Watchlist:** Zero-CPU idle background watcher (`Condvar`) with desktop notifications, taskbar flash, toast cards, and Web Audio chimes.
- **Safe JSON Config Backup & Trade Presets:** 4 one-click trade presets plus whitelist-validated JSON export/import that never exports tokens or credentials.

### Market Intelligence Suite (13 Templates)
1. **Market Leaders** — 7-day / 30-day category share SVG donut chart & top movers by volume, turnover, and price.
2. **Prime & Relic Farm** — Vaulted/unvaulted status and highest drop-rate mission nodes from DE drop tables.
3. **Profitable Mod Farm** — High-value liquid mods and best drop sources.
4. **Live Riven Market** — DE `weeklyRivensPC.json` dataset with on-demand live WFM auction lookup.
5. **My Rivens & Valuator** — Read-only FrameForge riven valuation plus interactive manual riven estimator.
6. **Relic Advisor** — Exact `E[max(X₁..X₄)]` Intact/Radiant/Intshare/Radshare EV, Void Trace ROI, and open-vs-sell verdicts.
7. **Set vs Parts Arbitrage** — Recipe-accurate assembly vs. part-out spread, bottleneck liquidity, and missing-part cost.
8. **Stockpile & Charts** — Z-score / SMA / P20–P80 dip & peak investment signals with pure-SVG interactive price/volume charts.
9. **Syndicates & Baro** — Most profitable offerings across all 6 main Syndicates, Cephalon Simaris, and Kahl Stock, plus live Baro Ki'Teer & Prime Ducanator.
10. **Endo & Vosfor** — R0→Max Mod Endo ROI, Arcane R0↔Max merge arbitrage, and all 10 Loid Vosfor pack EVs with geometric recycling.
11. **Resurgence & Lich** — Live Varzia Prime Resurgence Plat/Aya ROI and live Kuva Lich / Tenet Sister auction pricer.
12. **Plat/Hour Mission Farm** — Capture, Disruption Rot C, Spy, Endless AABC, and 23 Deimos Corrupted Vault mod EVs per hour with personal speed multiplier.
13. **Live Fissures & World Cycles** — Live Void Fissures matched to your owned relics (including Omnia) with Plat/Hour rankings and Cetus/Vallis/Cambion/Zariman cycle timers.

### Extreme Low-RAM, Streaming & Security Hardening
- **Fingerprinted Disk Report Cache (`<15 ms` reopen):** FNV-1a metadata fingerprinting skips re-parsing ~55 MB of JSON when caches are fresh, with Baro/Varzia rotation-boundary and FrameForge TOCTOU invalidation.
- **Zero-DOM Streaming Parsers:** `wfm.rs` `DeserializeSeed` order book parser (~20 MB → ~10 KB peak RAM), streaming `intel.rs` history aggregator, streaming `world.rs` fissure parser, streaming `source.rs` mastery parser, 40B `MirrorRecord`, 56B `Component`, 1-byte `ItemTags`.
- **Ultra-Light WebView2 & Frontend:** `React.lazy` route + 13-template code splitting (`MarketIntelView` initial chunk **113.9 kB → 12.2 kB**, `-89%`), auto-closing idle `AudioContext`, zero-wakeup `useActiveInterval` timers gated on window + tab visibility, Windows WebView2 `LOW` memory target + `K32EmptyWorkingSet` when minimized to tray, and Orokin `ErrorBoundary` isolation.
- **Security & Correctness:** Strict CSP, `https_only` redirects, `validate_path_segment`, 32 MB response caps, `redact_sensitive` log masking, Unix `0o600` atomic file permissions, UTF-8 safe `EE.log` parsing, zero panicking `.unwrap()` calls in production Rust, and 639+ automated tests with 0 Linux & Windows clippy warnings.
