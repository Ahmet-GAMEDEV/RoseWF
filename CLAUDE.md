# CLAUDE.md — Guide for Claude Code in RoseWF

Welcome to **RoseWF** (a GPL-3.0 fork of [FrameForge](https://github.com/WyrmStudios/FrameForge)). Read [`AGENTS.md`](AGENTS.md) for the full architecture map, AI Supervisor/Worker workflow, and design rules.

## Quick Commands

```bash
# Frontend (Node 22+, zero extra test runners — uses built-in node:test)
npm test
npx tsc --noEmit
npm run build

# Rust backend
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

# Targeted fast Rust test examples
cargo test --manifest-path src-tauri/Cargo.toml --lib seller::planner
cargo test --manifest-path src-tauri/Cargo.toml --lib seller::engine
cargo test --manifest-path src-tauri/Cargo.toml --lib wfm
cargo test --manifest-path src-tauri/Cargo.toml --lib world

# Windows release executable & NSIS installer (run on Windows)
npx tauri build --bundles nsis

# Read-only CLI dry-run planner
cargo run --manifest-path src-tauri/Cargo.toml --bin plan
```

## Non-Negotiable Rules

1. **Warframe ToS:** Strictly read-only `EE.log` + FrameForge local JSON caches + OS clipboard writes. Never inject keystrokes/mouse clicks, read process memory, or automate the in-game trade window.
2. **warframe.market API:** Respect the 3 req/s rate limiter (`wfm.rs`), keep the `RoseWF/<version>` User-Agent, and never touch manually created or manually edited user orders.
3. **All user-facing text must be English** (UI, notifications, Rust error strings, logs, docs).
4. **No new external Cargo crates or npm packages** unless explicitly requested.
5. **Keep RAM & bundle footprint minimal:** Preserve lazy chunks (`MarketIntelView` ~12 kB shell), zero-DOM streaming parsers (`wfm.rs`, `intel.rs`, `world.rs`, `source.rs`), `useActiveInterval` zero-wakeup timers, and `size_of` contracts.
6. **Test every change:** Add unit tests alongside every bug fix or behavior change, and keep Rust ↔ TypeScript schema contract tests green.
