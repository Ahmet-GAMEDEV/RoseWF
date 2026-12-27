# Contributing to RoseWF

Thank you for contributing to **RoseWF**! This repository is designed to be effortless to work on both **manually** and with **AI coding assistants** (Antigravity, Claude Code, Codex, Cursor, etc.).

## Prerequisites

- **Node.js 22+** (`npm test` uses Node's built-in `--experimental-strip-types --test` runner — no heavy test frameworks required)
- **Rust stable** (`rustup` + `clippy`)
- **Windows:** MSVC Build Tools & WebView2 Runtime (already preinstalled on Windows 10/11)
- **Linux (CI / development):** Run `bash .antigravity/cloud-setup.sh` to install required Tauri/WebKitGTK libraries automatically

## Local Development

```bash
npm ci
npm run app                                              # Run Tauri desktop app in dev mode
npm test                                                 # Run all frontend unit tests
npm run build                                            # Type-check + production Vite bundle
cargo test --manifest-path src-tauri/Cargo.toml          # Run all Rust unit & contract tests
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## Building a Windows Installer / Portable `.exe`

On Windows:

```powershell
npm ci
npx tauri build --bundles nsis
```

Outputs:
- **Installer:** `src-tauri/target/release/bundle/nsis/RoseWF_<version>_x64-setup.exe`
- **Portable EXE:** `src-tauri/target/release/rosewf.exe`
- **Dry-run CLI:** `cargo build --manifest-path src-tauri/Cargo.toml --release --bin plan` → `src-tauri/target/release/plan.exe`

## Developing with AI Agents

1. **Read [`AGENTS.md`](AGENTS.md)** (general AI agent playbook) and **[`CLAUDE.md`](CLAUDE.md)** (Claude Code quick reference).
2. **Use the included worker wrapper** if orchestrating Claude Code from a supervisor agent:
   ```bash
   PROMPT=$(cat <<'EOF'
   Describe the focused change, affected files, and unit tests to add.
   EOF
   )
   CLAUDE_MODEL=opus bash scripts/run-claude-worker.sh "my-feature-slug" "$PROMPT"
   ```
3. **Verify independently** before opening a Pull Request:
   - `npm test` passes with 0 failures
   - `npm run build` passes with 0 TypeScript or Vite errors
   - `cargo test` passes with 0 failures
   - `cargo clippy --all-targets -- -D warnings` passes with 0 warnings
   - Changes strictly respect Warframe ToS and `warframe.market` rules (see [`AGENTS.md`](AGENTS.md#4-hard-red-lines-never-violate))

## License

RoseWF is licensed under **GPL-3.0-only**, matching upstream [FrameForge](https://github.com/WyrmStudios/FrameForge) by WyrmStudios. All contributions are accepted under GPL-3.0-only.
