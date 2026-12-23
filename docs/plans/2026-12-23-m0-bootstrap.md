# M0 Bootstrap Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Create the Rust workspace, `just check` gate, CI, and doc-check script so every later session can resume safely from the repository.

**Architecture:** Cargo workspace with three placeholder crates (`core`, `evidence`, `cli`), a `justfile` wrapping fmt/clippy/test/docs checks, a small shell doc-sanity script, and a Linux CI workflow that runs the same `just check`.

**Tech Stack:** Rust stable, Cargo workspace, `just`, Bash, GitHub Actions.

**Spec:** `docs/design.md` (and `docs/architecture.md`, `docs/milestones.md` M0, `docs/adr/0004-ai-agnostic-workflow.md`).

## Global Constraints

- Offline by default, no telemetry, user owns data; evidence exports reproducible and verifiable.
- "Tamper-evident evidence record"; never "court-admissible"; no legal advice.
- Never edit global agent config (`~/.config/opencode`, `~/.claude`, etc.).
- Ask before `git push`, remote creation, releases, destructive commands, or new dependencies outside approved stack.
- `just check` is the single gate: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, doc sanity.
- GitHub access via `gh` CLI; no GitHub MCP.
- Each task updates `docs/status.md` (in progress → done with commit hash) and ends with a commit. Do not push.

## Review Focus

- Running `just check` from a clean clone with only stable Rust + `just` installed must pass (no hidden local tools, no Python, no Node).
- `just check` must exit non-zero if a required continuity doc or agent pointer is missing.
- `cargo clippy --workspace --all-targets -- -D warnings` must stay clean on placeholder crates (no unused warnings).
- CI and local runs must execute the same checks (CI calls `just check`, no duplicated command list).
- A mid-task cutoff must leave only small uncommitted changes: commits are per task, status file updated with hash.

---

### Task 1: Workspace skeleton

**Files:**
- Create: `Cargo.toml`
- Create: `crates/core/Cargo.toml`, `crates/core/src/lib.rs`
- Create: `crates/evidence/Cargo.toml`, `crates/evidence/src/lib.rs`
- Create: `crates/cli/Cargo.toml`, `crates/cli/src/main.rs`
- Create: `.gitignore`
- Create: `rust-toolchain.toml`

**Interfaces:**
- Consumes: nothing.
- Produces: workspace members `tenant-evidence-core`, `tenant-evidence-evidence`, `tenant-evidence-cli` (binary `tenant-evidence`); later tasks add dependencies and modules to these crates.

- [ ] **Step 1: Mark M0 Task 1 in progress in `docs/status.md`**

Set Task line to `M0 Task 1 — Workspace skeleton (in progress)`.

- [ ] **Step 2: Create root workspace files**

`Cargo.toml`:

```toml
[workspace]
resolver = "2"
members = ["crates/core", "crates/evidence", "crates/cli"]

[workspace.package]
version = "0.1.0"
edition = "2021"
rust-version = "1.80"

[workspace.lints.rust]
unsafe_code = "forbid"
```

`rust-toolchain.toml`:

```toml
[toolchain]
channel = "stable"
components = ["rustfmt", "clippy"]
```

`.gitignore`:

```
/target
node_modules/
.DS_Store
*.swp
```

- [ ] **Step 3: Create placeholder crates**

`crates/core/Cargo.toml`:

```toml
[package]
name = "tenant-evidence-core"
version.workspace = true
edition.workspace = true
rust-version.workspace = true

[lints]
workspace = true
```

`crates/core/src/lib.rs`:

```rust
//! Shared domain, hash chain, storage and verification for tenant-evidence.
```

`crates/evidence/Cargo.toml` (same pattern, name `tenant-evidence-evidence`, plus):

```toml
[dependencies]
tenant-evidence-core = { path = "../core" }
```

`crates/evidence/src/lib.rs`:

```rust
//! Evidence pack manifest, PDF rendering and verification for tenant-evidence.
```

`crates/cli/Cargo.toml` (name `tenant-evidence-cli`, binary `tenant-evidence`, plus):

```toml
[[bin]]
name = "tenant-evidence"
path = "src/main.rs"

[dependencies]
tenant-evidence-core = { path = "../core" }
tenant-evidence-evidence = { path = "../evidence" }
```

`crates/cli/src/main.rs`:

```rust
fn main() {
    eprintln!("tenant-evidence: CLI not implemented yet");
    std::process::exit(2);
}
```

- [ ] **Step 4: Verify the workspace builds and tests**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
Expected: all commands exit 0 (0 tests run is fine at this step).

- [ ] **Step 5: Update `docs/status.md` and commit**

Set Task line done, add next action M0 Task 2, record command result. Then:

```bash
git add Cargo.toml rust-toolchain.toml .gitignore crates docs .opencode AGENTS.md CLAUDE.md GEMINI.md
git commit -m "scaffold rust workspace with core, evidence and cli crates"
```

This is the initial commit and also brings the pre-written docs, plans, ADRs and
project-local agent config under version control.

---

### Task 2: `just check` gate, doc sanity script, CI, README

**Files:**
- Create: `justfile`
- Create: `scripts/check-docs.sh`
- Create: `.github/workflows/ci.yml`
- Create: `README.md`
- Modify: `docs/status.md`

**Interfaces:**
- Consumes: workspace from Task 1.
- Produces: `just check`, `just fmt`, `scripts/check-docs.sh [root]` (exits 0 when required files exist, 1 listing missing ones).

- [ ] **Step 1: Mark M0 Task 2 in progress in `docs/status.md`**

- [ ] **Step 2: Write the doc sanity script**

`scripts/check-docs.sh` (executable, `chmod +x`):

```bash
#!/usr/bin/env bash
set -euo pipefail
root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
required=(
  AGENTS.md CLAUDE.md GEMINI.md
  docs/design.md docs/prd.md docs/architecture.md docs/milestones.md
  docs/plan.md docs/status.md
  docs/adr/0001-hash-chain-and-export-verification.md
  docs/adr/0002-single-writer-portable-vault.md
  docs/adr/0003-stack-rust-tauri-svelte.md
  docs/adr/0004-ai-agnostic-workflow.md
  docs/adr/0005-github-via-gh-cli.md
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
```

- [ ] **Step 3: Write the justfile**

`justfile`:

```just
set shell := ["bash", "-euo", "pipefail", "-c"]

# Run every quality gate (what CI runs).
check: fmt-check lint test docs-check

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

docs-check:
    ./scripts/check-docs.sh
```

- [ ] **Step 4: Write CI and README**

`.github/workflows/ci.yml`:

```yaml
name: ci
on:
  push:
  pull_request:
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: taiki-e/install-action@just
      - run: just check
```

`README.md`: short description (local-first tamper-evident renter evidence app, working
title), status line pointing to `docs/`, resume-for-agents pointer to `AGENTS.md` and
`docs/status.md`, and quickstart:

```
just check      # run all gates
just fmt        # format
```

- [ ] **Step 5: Verify the gate and its failure mode**

Run: `just check`
Expected: exit 0, ends with `docs ok`.

Run: `tmp=$(mktemp -d); ./scripts/check-docs.sh "$tmp"; echo "exit=$?"`
Expected: prints `missing or empty: AGENTS.md` (and others), `exit=1`.

Run: `just check`
Expected: exit 0 again.

- [ ] **Step 6: Update `docs/status.md` and commit**

Set M0 complete, next action: write/execute M1 plan (`docs/plans/2026-12-23-m1-core.md`
Task 1). Then:

```bash
git add justfile scripts/check-docs.sh .github/workflows/ci.yml README.md docs/status.md
git commit -m "add just check gate, doc sanity script and CI workflow"
```

---

## M0 done when

- `just check` passes locally and the CI workflow content matches it.
- `scripts/check-docs.sh` fails on a missing doc and passes in the repo.
- `docs/status.md` shows M0 complete and points to M1 Task 1.
