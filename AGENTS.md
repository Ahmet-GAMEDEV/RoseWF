# RoseWF — AI Agent & Contributor Playbook (`AGENTS.md`)

RoseWF is built and maintained with a **human-friendly, AI-native workflow**. Whether you are using **Antigravity**, **Claude Code**, **Codex**, **Cursor**, or developing manually, follow this playbook to keep the codebase fast, reliable, low-memory, and strictly compliant with Warframe's Terms of Service.

---

## 1. Repository Architecture Map

RoseWF is a **Tauri v2 (Rust backend + React 19 / TypeScript / Tailwind CSS v4 frontend)** desktop application forked from [FrameForge](https://github.com/WyrmStudios/FrameForge) (GPL-3.0).

### Rust Backend (`src-tauri/src/`)
| File / Module | Responsibility |
| --- | --- |
| `lib.rs` | Tauri app bootstrap, IPC command registration, desktop notifications, system tray, WebView2 low-memory hook, startup `.tmp` pruning |
| `paths.rs` | `%LOCALAPPDATA%\RoseWF` data dir, read-only `%LOCALAPPDATA%\FrameForge` cache dir, crash-safe `atomic_write`, `prune_stale_temp_files` |
| `credentials.rs` | Windows Credential Manager (`RoseWF_WFM`, legacy `FrameForgeTrader_WFM` read fallback); never stores passwords |
| `platform/windows.rs`, `unix.rs` | Windows process lookup (zero-alloc prefix filter), native `CF_UNICODETEXT` clipboard, working-set trim (`K32EmptyWorkingSet`), file identity (`FileId`) |
| `log_tail.rs`, `game_log.rs` | Zero-copy incremental `EE.log` reader (handles rotation/restarts/partial UTF-8) + trade dialog, WFM whisper, and mission/hub activity parsers |
| `wfm.rs`, `wfm_commands.rs` | Rate-limited (3 req/s + 10 riven/min) `warframe.market` client, single `native-tls` stack, zero-DOM `DeserializeSeed` streaming order book parser (`~10 KB` peak RAM), 32 MB bounded I/O, manual order health audit |
| `watchlist.rs` | Background target-price alert thread (0 CPU/network when idle via `Condvar`, shared order book requests, 30m cooldown) |
| `world.rs` | Live Void Fissures & open-world cycles (`api.warframestat.us`), 5 parallel requests, 2-minute memory + disk cache, zero-DOM fissure parser |
| `seller/source.rs` | Read-only FrameForge inventory, recipe, mastery, and riven cache readers (`Box<str>` / 56B `Component`, streaming mastery parser) |
| `seller/catalog.rs` | Warframe unique-name ↔ `warframe.market` slug/item index (`Box<str>` keys, 1-byte `ItemTags`) |
| `seller/market.rs` | Shared disk-cached item catalog, 90-day stats, 40B `MirrorRecord` price mirror, bounded 256-entry order book cache, full idle eviction |
| `seller/planner.rs` | Pure deterministic sell planner: strategies, trend rising-margin, ducat thresholds, Trade Reserve (`effective_min_price` & `effective_auto_buy`), near-sets |
| `seller/buyer.rs` | Optional Auto-Buyer / spread flipper (default OFF, budget/slot/falling-knife `-15%` guardrails) |
| `seller/reconcile.rs` | Diffs planned listings against live WFM orders while strictly preserving user-created and user-edited orders |
| `seller/engine.rs` | Background seller state machine, 10s game/inventory/UTC-day watcher, whisper pricing & lowball shield, quiet hours, lock-free atomic save |
| `seller/intel.rs` | 12-template market analytics engine (`relics.run` streaming history, DE drop tables, weekly rivens, Baro, Varzia, Endo/Vosfor, Syndicates, Plat/Hour missions) + FNV-1a fingerprinted `<15 ms` disk report cache |

### Frontend (`src/`)
| Directory / File | Responsibility |
| --- | --- |
| `App.tsx` | 5-tab command shell, versioned `seller_state_if_changed` polling, lazy tab loading, idle UI eviction, `ErrorBoundary` wrappers |
| `seller/` | Auto Seller command center, Smart Whisper Queue, Settings + JSON config backup (`configBackup.ts`), Trade Presets, Opportunities + Watchlist, FIFO P&L Analytics, Web Audio chimes (auto-closing `AudioContext`), Toast Stack |
| `market/` | `WfmTrading.tsx` (orders, manual order health audit & approved repricer, riven auctions, whispers, quick chat phrases) & `ItemMarketPopup.tsx` |
| `intel/` | `MarketIntelView.tsx` (`12 kB` lazy shell) + 13 independently code-split template modules (`fissuresWorld`, `farmPlanner`, `resurgenceLich`, `endoVosfor`, `baroSyndicate`, `stockpileAdvisor`, `setArbitrage`, `relicAdvisor`, `rivens`, `dropFarms`, `templates`) |
| `shared/` | Pure-SVG `PriceVolumeChart`, `ErrorBoundary`, zero-wakeup `useActiveInterval`, `useWindowActive`, `useWindowHidden`, `useIdleEvictor`, `useFlash`, `pollSchedule` |

---

## 2. Hybrid AI Supervisor + Worker Workflow

This repository ships with ready-to-use scripts for autonomous or assisted AI development:

- **Environment bootstrap (Linux / cloud sandboxes):**
  ```bash
  bash .antigravity/cloud-setup.sh
  ```
- **Delegate a focused task to Claude Code CLI (Worker):**
  ```bash
  PROMPT=$(cat <<'EOF'
  Task description, target files, acceptance criteria, and required unit tests.
  Do not run git commit or git push.
  EOF
  )
  CLAUDE_MODEL=opus bash scripts/run-claude-worker.sh "task-slug" "$PROMPT"
  ```
  - Always pass prompts via a single-quoted `<<'EOF'` heredoc so shell backticks and `$` are never expanded.
  - To request revisions in the same session: `bash scripts/run-claude-worker.sh "task-slug-rev1" "$PROMPT" "<session_id>"`.
  - When parallelizing frontend work in `git worktree` directories with symlinked `node_modules`, never run `npm ci` or `npm install` inside the worktree.

### Standard Verification Loop (Required Before Every Commit)
Never trust a worker's summary blindly — independently inspect `git diff` and run:
```bash
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```
When cross-compiling from Linux, also verify the Windows target:
```bash
cargo clippy --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-gnu --all-targets -- -D warnings
```

---

## 3. Performance & Low-RAM Engineering Standards

1. **Zero unnecessary dependencies:** Do not add new Cargo crates or npm packages without strong justification.
2. **Keep startup & background RAM near zero:**
   - Use `React.lazy` for non-startup tabs and heavy sub-templates.
   - Gate all periodic timers with `useActiveInterval` + `useWindowActive` + tab `visible` so hidden windows and inactive tabs trigger zero wake-ups.
   - Stream large JSON payloads with `BufReader` / `DeserializeSeed` instead of materializing multi-megabyte `serde_json::Value` DOM trees.
   - Preserve `size_of` struct contracts and release transient caches on idle / minimize-to-tray.
3. **Preserve Rust ↔ TypeScript contracts:** Keep JSON field names synced with `src/seller/types.ts`, `src/intel/types.ts`, and `src/intel/fissureMatch.ts`. Contract unit tests in `engine_tests.rs`, `intel.rs`, `world.rs`, and `wfm.rs` enforce schema parity.
4. **Keep Windows first-class:** Never break `#[cfg(target_os = "windows")]` blocks or `src-tauri/src/platform/windows.rs`.

---

## 4. Hard Red Lines (Never Violate)

- **Warframe Terms of Service:** NEVER read game memory, inject keyboard/mouse input into Warframe, automate in-game trade windows, or implement AFK bypasses. RoseWF reads only `EE.log` and FrameForge's local JSON caches, and only writes to the OS clipboard when copying chat messages for the player to paste.
- **warframe.market Respect:** Preserve the 3 req/s global rate limit (and 10 req/min riven auction limit). Never modify, reprice, or delete orders created or edited manually by the user. Always identify the client honestly via the `RoseWF/<version>` User-Agent.
- **Security & Privacy:** Never hardcode, log, or commit tokens, passwords, or secrets. Keep `validate_path_segment`, `https_only` redirects, 32 MB response bounds, CSP headers, and `redact_sensitive` intact.
- **Zero Panics in Production Rust:** Avoid `.unwrap()` in non-test Rust code; handle malformed API/cache payloads gracefully.
