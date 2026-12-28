#!/usr/bin/env bash
set -euo pipefail
root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
required=(
  AGENTS.md CLAUDE.md GEMINI.md
  docs/design.md docs/prd.md docs/architecture.md docs/milestones.md
  docs/plan.md docs/status.md docs/manual-test-m2.md docs/manual-test-m3.md
  docs/manual-test-m4.md
  docs/adr/0001-hash-chain-and-export-verification.md
  docs/adr/0002-single-writer-portable-vault.md
  docs/adr/0003-stack-rust-tauri-svelte.md
  docs/adr/0004-ai-agnostic-workflow.md
  docs/adr/0005-github-via-gh-cli.md
  docs/adr/0006-m2-desktop-dependencies.md
  docs/adr/0007-m3-evidence-dependencies.md
  docs/adr/0008-m4-android-tooling.md
)
missing=0
for f in "${required[@]}"; do
  if [[ ! -s "$root/$f" ]]; then
    echo "missing or empty: $f" >&2
    missing=1
  fi
done
if [[ "$missing" -ne 0 ]]; then
  exit 1
fi
echo "docs ok"
