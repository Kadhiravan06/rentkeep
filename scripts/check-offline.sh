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

# The release Android manifest must not request any permission directly (including
# INTERNET). A debug-only overlay may add INTERNET for the local Vite dev server;
# dependency permissions are audited against the built APK in docs/manual-test-m4.md.
manifest="$root/apps/app/src-tauri/gen/android/app/src/main/AndroidManifest.xml"
if [[ -f "$manifest" ]] && grep -q 'android.permission.INTERNET' "$manifest"; then
  echo "offline check failed: release AndroidManifest.xml requests INTERNET" >&2
  exit 1
fi
if [[ -f "$manifest" ]] && grep -q '<uses-permission' "$manifest"; then
  echo "offline check failed: release AndroidManifest.xml declares permissions; keep release permissions in audited plugin manifests" >&2
  exit 1
fi
release_overlay="$root/apps/app/src-tauri/gen/android/app/src/release/AndroidManifest.xml"
if [[ -f "$release_overlay" ]] && grep -q '<uses-permission' "$release_overlay"; then
  echo "offline check failed: release AndroidManifest.xml declares permissions" >&2
  exit 1
fi

# Skip `generated/`, which Tauri's build writes from upstream templates and ignores in git.
kotlin_dir="$root/apps/app/src-tauri/gen/android/app/src/main/java"
if [[ -d "$kotlin_dir" ]]; then
  kotlin_matches="$(grep -RInE --exclude-dir=generated "$pattern|HttpURLConnection|okhttp|OkHttp" "$kotlin_dir" || true)"
  if [[ -n "$kotlin_matches" ]]; then
    echo "offline check failed: network access patterns found in Android Kotlin sources:" >&2
    echo "$kotlin_matches" >&2
    exit 1
  fi
fi
echo "offline ok"
