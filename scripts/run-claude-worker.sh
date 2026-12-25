#!/usr/bin/env bash
# Wrapper for Antigravity Remote Agent (Supervisor) to invoke Claude Code CLI (Worker).
# Usage:
#   bash scripts/run-claude-worker.sh <task_slug> <prompt> [resume_session_id]
set -euo pipefail

if [ "$#" -lt 2 ]; then
  echo "Usage: $0 <task_slug> <prompt> [resume_session_id]" >&2
  exit 2
fi

TASK_SLUG="$1"
PROMPT="$2"
RESUME_ID="${3:-}"

if ! command -v claude >/dev/null 2>&1; then
  echo "ERROR: 'claude' CLI not found. Run 'bash .antigravity/cloud-setup.sh' first." >&2
  exit 127
fi

RUN_DIR=".claude/supervisor/runs"
mkdir -p "$RUN_DIR"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
SAFE_SLUG="$(printf '%s' "$TASK_SLUG" | tr -cs 'a-zA-Z0-9._-' '_')"
OUT_JSON="$RUN_DIR/${STAMP}_${SAFE_SLUG}.json"
ERR_LOG="$RUN_DIR/${STAMP}_${SAFE_SLUG}.stderr.log"

CLAUDE_ARGS=(
  -p
  --permission-mode acceptEdits
  --output-format json
  --allowedTools "Read,Edit,Write,MultiEdit,Glob,Grep,Bash(cargo *),Bash(cd src-tauri && cargo *),Bash(npm *),Bash(npx *),Bash(git status*),Bash(git diff*),Bash(git log*)"
  --disallowedTools "Bash(git push*),Bash(git reset --hard*),Bash(rm -rf *)"
)

if [ -n "${CLAUDE_MODEL:-}" ]; then
  CLAUDE_ARGS+=(--model "$CLAUDE_MODEL")
fi

if [ -n "${CLAUDE_EFFORT:-}" ]; then
  CLAUDE_ARGS+=(--effort "$CLAUDE_EFFORT")
fi

if [ -n "$RESUME_ID" ]; then
  CLAUDE_ARGS+=(--resume "$RESUME_ID")
fi

echo ">>> Launching Claude Code worker for task: $TASK_SLUG"
set +e
claude "${CLAUDE_ARGS[@]}" -- "$PROMPT" </dev/null >"$OUT_JSON" 2>"$ERR_LOG"
STATUS=$?
set -e

if [ -s "$ERR_LOG" ]; then
  echo ">>> Claude stderr (last 30 lines):"
  tail -n 30 "$ERR_LOG"
fi

if command -v jq >/dev/null 2>&1 && [ -s "$OUT_JSON" ]; then
  SESSION_ID="$(jq -r '.session_id // empty' "$OUT_JSON" 2>/dev/null || true)"
  IS_ERROR="$(jq -r '.is_error // false' "$OUT_JSON" 2>/dev/null || true)"
  RESULT_TEXT="$(jq -r '.result // empty' "$OUT_JSON" 2>/dev/null || true)"
  COST_USD="$(jq -r '.total_cost_usd // empty' "$OUT_JSON" 2>/dev/null || true)"
  echo ">>> Session ID: ${SESSION_ID:-none}"
  [ -n "$COST_USD" ] && echo ">>> Cost USD: $COST_USD"
  echo ">>> Result:"
  printf '%s\n' "$RESULT_TEXT"
  if [ "$IS_ERROR" = "true" ]; then
    if printf '%s' "$RESULT_TEXT" | grep -qiE 'rate.?limit|quota|limit reached|usage limit|credit|429'; then
      echo ">>> [CLAUDE_QUOTA_OR_RATE_LIMIT] Claude hit rate limit or quota (log: $OUT_JSON)" >&2
      exit 42
    fi
    echo ">>> Claude reported is_error=true (log: $OUT_JSON)" >&2
    exit 1
  fi
else
  echo ">>> Raw output saved to $OUT_JSON"
  head -c 4000 "$OUT_JSON" || true
  echo ""
fi

if [ "$STATUS" -ne 0 ]; then
  if grep -qiE 'rate.?limit|quota|limit reached|usage limit|credit|429' "$OUT_JSON" "$ERR_LOG" 2>/dev/null; then
    echo ">>> [CLAUDE_QUOTA_OR_RATE_LIMIT] Claude exited with $STATUS due to rate limit/quota" >&2
    exit 42
  fi
  echo ">>> Claude exited with code $STATUS (logs: $OUT_JSON, $ERR_LOG)" >&2
  exit "$STATUS"
fi

echo ">>> Claude Code worker finished cleanly (log: $OUT_JSON)"
