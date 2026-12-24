#!/usr/bin/env bash
# Fail if app source gains network APIs or URLs. The desktop app must stay offline.
set -euo pipefail
root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
pattern='fetch\s*\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|https?://|wss?://'
matches="$(grep -RInE "$pattern" \
  "$root/apps/app/src" \
  "$root/apps/app/src-tauri/src" || true)"
if [[ -n "$matches" ]]; then
  echo "offline check failed: network access patterns found:" >&2
  echo "$matches" >&2
  exit 1
fi
echo "offline ok"
