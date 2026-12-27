<div align="center">
  <img src="docs/assets/rosewf-icon.png" alt="RoseWF Icon" width="128" height="128" />
  <h1>RoseWF</h1>
  <p><strong>Ultra-lightweight Warframe.market trading companion, automated seller & 13-template market intelligence suite.</strong></p>
  <p>
    <em>A specialized GPL-3.0 fork of <a href="https://github.com/WyrmStudios/FrameForge">FrameForge</a> by WyrmStudios.</em>
  </p>
  <p>
    <a href="LICENSE"><img alt="License: GNU GPL v3.0" src="https://img.shields.io/badge/License-GNU%20GPL%20v3.0-blue.svg" /></a>
    <img alt="Release: v1.0.0 Final" src="https://img.shields.io/badge/Release-v1.0.0%20Final-9ca3af.svg" />
    <img alt="Platform: Windows" src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6.svg" />
    <img alt="Stack: Rust + Tauri v2 + React 19" src="https://img.shields.io/badge/Stack-Rust%20%7C%20Tauri%20v2%20%7C%20React%2019-e0b454.svg" />
    <img alt="Warframe ToS Safe" src="https://img.shields.io/badge/Warframe%20ToS-Read--Only%20Safe-38d9c0.svg" />
  </p>
</div>

> **Final Release Notice:** **RoseWF v1.0.0** is the **final, complete version** of this project. **No further updates or maintenance are planned.** It is published publicly as-is under the **GNU General Public License v3.0 (GPL-3.0)** — anyone is welcome to fork, customize, or continue development (see the included AI contributor kit below).

---

## About the FrameForge Fork

**RoseWF** is a fork of [FrameForge](https://github.com/WyrmStudios/FrameForge) (GPL-3.0, WyrmStudios). It preserves FrameForge's battle-tested foundations — its `warframe.market` API client, `EE.log` trade & whisper parsers, and local inventory cache format — while stripping away unrelated modules and building a complete, ultra-low-RAM trading engine and market analytics suite on top.

> **Upstream Credit:** Original `wfm` client, `EE.log` log-tail/trade parsers, and inventory cache schema originate from [WyrmStudios/FrameForge](https://github.com/WyrmStudios/FrameForge). RoseWF remains strictly **GPL-3.0-only** and reads FrameForge's local inventory cache (`%LOCALAPPDATA%\FrameForge`) in read-only mode.

---

## Complete Feature Overview

### 1. Automated Trading & Zero-Alt-Tab Autopilot (`Auto Seller` Tab)
- **Smart Inventory Valuation & Listing:** Reads your local FrameForge inventory scan, keeps 1 copy of mods/arcanes (selling duplicate unranked copies if you own a ranked one), protects unbuilt Prime sets, separates low-value Prime parts for Ducats, and prices competitively against live order books and 90-day statistics.
- **Trial & Live Modes:** Preview every planned sell, hold, ducat, and buy decision in **Trial** mode before ever touching `warframe.market`, lock items you want to keep, then switch to **Live**.
- **Pricing Intelligence & Anti-Ping-Pong:** Supports 3 strategies (*Balanced*, *Fast Cash*, *Max Plat/Trade*), 4 one-click trade presets (*Fast Cash*, *Balanced*, *Patient Profit*, *Baro Weekend*), 48h rising-trend profit margins, and 48h/96h aged repricing with 24h anti-ping-pong and minimum-price floor protection.
- **Optional Auto-Buyer / Spread Flipper:** Disabled by default; places disciplined WTB orders within your max budget, order-slot cap, profit/margin thresholds, and a `-15%` falling-knife safeguard. Automatically pauses during Trade Reserve and never touches your manual WTB orders.
- **Trade Reserve & Daily Platinum Goal:** Protects your last *N* daily trades by keeping only high-value listings (`≥ minPrice`) open, tracks a daily net platinum goal with optional automatic `invisible` status once reached, and resets immediately at UTC midnight.
- **Smart Whisper Queue & Lowball Shield:** Detects incoming whispers from `EE.log`, compares buyer offers against your actual listed price and 7-day trend, groups multi-item buyers, generates one-click `/invite`, accept, busy (`2m`), and counter-offer messages, tracks lowball strikes with optional auto-blocklist, and supports scheduled **Quiet Hours**.
- **Zero-Alt-Tab Game & Trade Tracking:** Watches Warframe's process and `EE.log` to auto-switch WFM status (`ingame` / `online` / `invisible`, including debounced in-mission status), auto-closes sold/bought WFM orders on completed trades, and copies your custom thank-you whisper straight to the Windows clipboard (`CF_UNICODETEXT`) even while the game has focus.
- **Background Alerts & System Tray:** Minimize to Windows system tray with rich desktop notifications (buyer, item, price, 7-day trend, trade partner), taskbar flashing, toast cards, and synthesized Web Audio alert chimes (with 1-click *Send test notification*).
- **Safe JSON Settings Backup:** Export and restore all seller settings through a strict whitelist schema — **never** exports tokens, emails, or passwords.

### 2. Opportunities & Target Price Watchlist (`Opportunities` Tab)
- **Instant Buyers, Rising Movers, High-Value Picks & Falling Alerts:** Surfaces immediate cash opportunities and near-complete Prime sets (one part away from profitable assembly) with zero extra HTTP requests.
- **Target Price Watchlist:** Monitor up to 20 specific items/ranks/subtypes for Buy or Sell target prices in the background (zero CPU/network when no alert is active), with desktop + toast + chime alerts and ready-to-paste WFM whispers.

### 3. FIFO P&L & Portfolio Analytics (`Analytics` Tab)
- **14-Day Net Platinum SVG Chart:** Pure-SVG interactive chart with daily/weekly/total KPI cards and gross sell/buy summaries.
- **FIFO Flip Profit/Loss Ledger:** Matches completed purchases against sales using First-In-First-Out lots to compute realized profit, ROI %, open inventory lots, and live session `p/hour`.
- **Portfolio Liquidity Breakdown & CSV Export:** Splits your planned inventory into Fast Cash / Medium / Slow tiers and exports sales or plans to Excel-safe UTF-8 CSV (formula-injection protected).

### 4. Market Guide — 13 Built-In Intelligence Templates (`Market Guide` Tab)
Interactive 7-day / 30-day market category share donut chart (**Turnover %** and **Volume %**) plus 13 code-split templates:
1. **📊 Market Leaders** — Top items by volume, platinum turnover, and median price.
2. **💎 Prime & Relic Farm** — Vaulted vs. unvaulted Prime parts with highest drop-rate mission nodes from DE's drop tables.
3. **⚡ Profitable Mod Farm** — Most valuable liquid mods and their best drop locations.
4. **🔥 Live Riven Market** — DE weekly PC riven statistics with on-demand live `warframe.market` auction lookup.
5. **🎒 My Rivens & Valuator** — Read-only valuation of your owned rivens from FrameForge cache + manual riven price estimator.
6. **🔮 Relic Advisor** — Exact `E[max(X₁..X₄)]` Intact/Radiant/Intshare/Radshare EV, Void Trace ROI, sealed vs. open verdicts, and owned relic counts.
7. **⚖️ Set vs Parts** — Recipe-accurate assembly vs. part-out spread, bottleneck daily liquidity, and missing-part cost.
8. **📈 Stockpile & Charts** — Z-score, SMA, and P20–P80 support/resistance dip/peak signals with interactive SVG price & volume charts.
9. **🏛️ Syndicates & Baro** — Highest-value offerings across all 6 main Syndicates, Cephalon Simaris, and Kahl Stock, plus live Baro Ki'Teer profit verdicts & Prime Ducanator.
10. **⚡ Endo & Vosfor** — R0→Max Mod Endo ROI, Arcane R0↔Max merge arbitrage, and all 10 Loid Vosfor pack EVs with interactive trash-dissolve recycling.
11. **👑 Resurgence & Lich** — Live Varzia Prime Resurgence Plat/Aya ROI (`ending soon` warnings) and live Kuva Lich / Tenet Sister weapon auction pricer.
12. **⏱️ Plat/Hour Farm** — Capture, Disruption Rot C, Spy, Endless AABC, and 23 Deimos Corrupted Vault mod hourly EV planner with `0.7× / 1.0× / 1.3×` personal speed multiplier.
13. **🌀 Live Fissures & Cycles** — Live Void Fissures matched directly against your owned relics (including Omnia) ranked by Plat/Hour or Ducats/Hour, plus live Cetus/Eidolon, Orb Vallis, Cambion Drift, and Zariman cycle timers.

### 5. Manual Orders, Health Audit & Whisper Chat (`Orders & Chat` Tab)
- **Full Order & Riven Auction Manager:** Manage your live WFM sell/buy orders and riven auctions, inspect any item's live order book & 90-day price chart in one click, and track incoming/outgoing whispers.
- **Manual Order Health Audit & Approved Repricer:** Scans your visible orders (GET-only) against online `ingame` rivals (accounting for bulk `perTrade` unit pricing) and lets you apply `-1p undercut` or `match rival` updates only when you explicitly click approve.
- **Customizable Quick Chat Phrases:** One-click clipboard buttons for your favorite Warframe trade replies.

---

## Engineered for Minimal RAM & Background Efficiency

RoseWF is built in Rust + React with aggressive, verified memory discipline:
- **Zero-DOM Streaming Parsers:** `warframe.market` order books stream through a `DeserializeSeed` visitor (~20 MB → **~10 KB** peak RAM per request); market history, DE drop tables, live fissures, and mastery caches all stream without intermediate DOM trees.
- **`<15 ms` Fingerprinted Report Cache:** Market Guide computes a zero-read 64-bit FNV-1a metadata fingerprint across source caches so reopening the tab skips ~55 MB of JSON parsing.
- **Aggressive Code Splitting:** Heavy tabs and all 13 Market Guide templates load on demand (`MarketIntelView` shell is **12.2 kB**).
- **Near-Zero Tray Footprint:** Minimizing to tray switches WebView2 to `LOW` memory mode, trims the Windows working set (`K32EmptyWorkingSet`), evicts transient Rust & UI caches, closes idle Web Audio contexts after 5s, and halts inactive tab/window timers.

---

## Warframe ToS & `warframe.market` Compliance

| Policy Area | RoseWF Behavior |
| --- | --- |
| **In-Game Trades** | **Never automated.** Inviting, opening the trade window, placing items, and clicking accept stay 100% with the player. |
| **Input Injection & Memory Reading** | **Never used.** Zero keystrokes/mouse clicks sent to Warframe; zero game process memory reads; zero AFK bypasses. |
| **Data Sources** | Read-only local FrameForge cache (`%LOCALAPPDATA%\FrameForge`), read-only `EE.log`, and official public APIs (`warframe.market`, `relics.run`, `drops.warframestat.us`, `api.warframestat.us`, DE weekly rivens). |
| **Manual Orders** | **Never touched automatically.** Only orders created by RoseWF itself are managed by the Auto Seller / Auto Buyer. |
| **API Rate Limits & Identity** | Enforces 3 req/s global and 10 req/min auction limits, and identifies itself honestly as `RoseWF/<version>`. |
| **Credentials** | Session tokens are stored in **Windows Credential Manager** (`RoseWF_WFM`). Your password is never written to disk. |

> **Note:** `warframe.market` treats automated listing tools as a gray area and may change its rules in the future. You can use RoseWF purely in **Trial** mode or for **Market Guide / Watchlist / Manual Order Audit** without enabling automatic listing.

---

## Installation & Quick Start (Windows)

### Option A — Download Ready-to-Run Windows `.exe` (End Users)
1. Go to the repository's **[Releases](../../releases)** page (or the latest green **[GitHub Actions → CI & Windows Build](../../actions/workflows/ci.yml)** artifact `RoseWF-windows-x64`).
2. Download either:
   - **`RoseWF_1.0.0_x64-setup.exe`** (standard Windows installer), or
   - **`rosewf.exe`** (portable standalone executable — no install needed).
3. Run **[FrameForge](https://github.com/WyrmStudios/FrameForge)** once so it refreshes your local inventory cache (`%LOCALAPPDATA%\FrameForge`).
4. Launch **RoseWF**:
   - Inspect your planned listings in **Trial** mode and **Lock** anything you want to keep.
   - Sign in on the **Orders & Chat** tab.
   - Switch to **Live** when ready.

Settings, trade history, and caches are stored in `%LOCALAPPDATA%\RoseWF` (override with `ROSEWF_DATA_DIR`).

### Option B — Build from Source (Windows)

```powershell
# Prerequisites: Node.js 22+, Rust stable, MSVC Build Tools
git clone https://github.com/Ahmet-GAMEDEV/RoseWF.git
cd RoseWF
npm ci
npx tauri build --bundles nsis
```

Built executables:
- Installer: `src-tauri/target/release/bundle/nsis/RoseWF_1.0.0_x64-setup.exe`
- Portable app: `src-tauri/target/release/rosewf.exe`
- Dry-run CLI planner: `cargo run --manifest-path src-tauri/Cargo.toml --bin plan`

---

## AI-Friendly Development & Contributing

RoseWF includes a complete English **AI-assisted development setup** so anyone can extend, customize, or audit the codebase using **Antigravity, Claude Code, Codex, or Cursor**:

- **[`AGENTS.md`](AGENTS.md)** — Full architecture map, Supervisor + Worker loop, performance/RAM standards, and Warframe ToS red lines.
- **[`CLAUDE.md`](CLAUDE.md)** — Quick-reference instructions automatically loaded by Claude Code CLI.
- **[`CONTRIBUTING.md`](CONTRIBUTING.md)** — Local dev setup, Windows `.exe` build instructions, and PR checklist.
- **[`scripts/run-claude-worker.sh`](scripts/run-claude-worker.sh)** — Safe non-interactive Claude Code CLI worker wrapper with JSON run logs, session resume, and rate-limit detection.
- **[`.antigravity/cloud-setup.sh`](.antigravity/cloud-setup.sh)** — One-command Linux/cloud sandbox setup (Node, Rust, Clippy, Tauri GTK/WebKit libs, Claude Code CLI).

```bash
npm test                                                                         # 235+ frontend unit tests
npm run build                                                                    # TypeScript + Vite build
cargo test --manifest-path src-tauri/Cargo.toml                                  # 404+ Rust unit & contract tests
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings   # Zero-warning lint check
```

---

## Project Status (Final Release)

**RoseWF v1.0.0 is the final version of this application.** No further updates, bug fixes, or new features are planned. The full source code, build workflows, and AI development guides are released publicly so the community can freely fork and extend it under the GPL-3.0 license.

---

## License

Licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)** — see [`LICENSE`](LICENSE) for the full license text.  
Upstream credit: **[FrameForge](https://github.com/WyrmStudios/FrameForge)** by WyrmStudios.
