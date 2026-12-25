#!/usr/bin/env bash
set -euo pipefail

echo "=== [1/4] Checking Node & npm dependencies ==="
node -v
npm -v
if [ ! -d "node_modules" ]; then
  npm ci
else
  echo "node_modules already present."
fi

echo "=== [2/4] Checking Linux Tauri/Rust build dependencies ==="
if [ "$(uname -s)" = "Linux" ]; then
  if command -v apt-get >/dev/null 2>&1; then
    if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null || ! pkg-config --exists openssl 2>/dev/null; then
      SUDO=""
      if [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null 2>&1; then
        SUDO="sudo"
      fi
      echo "Installing required Linux system libraries for Tauri/Rust compilation..."
      $SUDO apt-get update -qq || true
      $SUDO apt-get install -y -qq \
        pkg-config \
        libssl-dev \
        libgtk-3-dev \
        libwebkit2gtk-4.1-dev \
        libayatana-appindicator3-dev \
        librsvg2-dev \
        libsoup-3.0-dev \
        libjavascriptcoregtk-4.1-dev \
        jq || echo "WARN: Some apt packages could not be installed; continuing..."
    else
      echo "Required Linux pkg-config libraries already installed."
    fi
  fi
fi

echo "=== [3/4] Checking Rust toolchain ==="
if command -v cargo >/dev/null 2>&1; then
  rustc --version
  cargo --version
  rustup component add clippy 2>/dev/null || true
else
  echo "Installing rustup + stable toolchain..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
  export PATH="$HOME/.cargo/bin:$PATH"
  rustc --version
  cargo --version
fi

echo "=== [4/4] Checking Claude Code CLI & Auth ==="
if ! command -v claude >/dev/null 2>&1; then
  echo "Installing Claude Code CLI (@anthropic-ai/claude-code)..."
  npm install -g @anthropic-ai/claude-code --allow-scripts=@anthropic-ai/claude-code || npm install -g @anthropic-ai/claude-code
fi
if ! claude --version >/dev/null 2>&1; then
  CLAUDE_INSTALL_SCRIPT="$(npm root -g)/@anthropic-ai/claude-code/install.cjs"
  if [ -f "$CLAUDE_INSTALL_SCRIPT" ]; then
    echo "Running Claude Code native binary install script..."
    node "$CLAUDE_INSTALL_SCRIPT"
  else
    echo "Reinstalling Claude Code CLI with install scripts allowed..."
    npm install -g @anthropic-ai/claude-code --allow-scripts=@anthropic-ai/claude-code
  fi
fi
claude --version

if [ -n "${CLAUDE_CODE_OAUTH_TOKEN:-}" ]; then
  echo "Auth: CLAUDE_CODE_OAUTH_TOKEN is set."
elif [ -n "${ANTHROPIC_API_KEY:-}" ]; then
  echo "Auth: ANTHROPIC_API_KEY is set."
else
  echo "WARN: Neither CLAUDE_CODE_OAUTH_TOKEN nor ANTHROPIC_API_KEY is set."
  echo "Checking existing claude auth status..."
  claude auth status || true
fi

mkdir -p .claude/supervisor/runs
echo "=== Cloud setup complete ==="
