# tenant-evidence — agent guide

Working title: **tenant-evidence**. A local-first privacy app for renters (desktop +
Android) to log apartment condition, repair requests and landlord communications in a
tamper-evident, hash-chained timeline, and export an evidence pack for disputes.
"Tamper-evident", never "court-admissible"; no legal advice.

Status: design approved (2026-12-23); implementation awaits plan execution. Docs live in
`docs/`.

## Resume protocol (any AI, any session)

1. Read this file.
2. Read `docs/status.md` — current milestone, current task, last commit, last
   verification, blockers, next action.
3. Read the current task card in `docs/plans/` (indexed by `docs/plan.md`). If it is
   marked in progress, inspect `git status`/`git diff` and either finish the small
   remainder or discard it deliberately; do not guess from memory.
4. Run `just check` before changing anything if code exists.
5. Update `docs/status.md` before and after each task. Commit at the end of every task.
6. If you are blocked or will stop mid-task, record exactly where you are in
   `docs/status.md` so the next agent can continue.

All state needed to resume lives in the repo. Do not rely on chat history.

## Layout

- `AGENTS.md` — canonical guide (this file); `CLAUDE.md` and `GEMINI.md` point here.
- `.opencode/opencode.jsonc` — project-scoped OpenCode config (MCP, formatter, permissions)
- `.opencode/skills/` — vendored plain-Markdown skills (see `.opencode/THIRD-PARTY.md`);
  any agent can read them
- `.opencode/agents/reviewer.md` — read-only Rust/privacy/security reviewer subagent
- `.opencode/plugins/` — empty on purpose
- `docs/design.md` — approved design (threat model, architecture, workflow)
- `docs/prd.md` — product requirements
- `docs/architecture.md` — technical detail, schemas, module layout
- `docs/milestones.md` — M0–M5 acceptance criteria
- `docs/adr/` — accepted decisions
- `docs/plan.md` — index of implementation plans in `docs/plans/`
- `docs/status.md` — live task ledger
- `../tenant-evidence-kit/` — upstream skill sources, sync scripts, research notes

## Agent policy

- **Never** edit or install anything in `~/.config/opencode/`, `~/.claude/`,
  `~/.agents/`, or other global agent locations. Everything for this project lives in
  `.opencode/` here or in `../tenant-evidence-kit/`.
- Use the project skills. Superpowers skills (`brainstorming`, `writing-plans`,
  `test-driven-development`, `systematic-debugging`, `verification-before-completion`,
  `requesting-code-review`, `subagent-driven-development`, ...) trigger by description.
  A reference like `superpowers:writing-plans` means skill ID `writing-plans`.
- pstack skills are on-demand (`disable-model-invocation: true`): load `architect`
  (+ `arena` for contested designs), `interrogate`, `unslop`,
  `typescript-best-practices` (+ `principle-type-system-discipline`), and `reflect`.
- Before claiming something works, run the real check and quote the result
  (`verification-before-completion`).
- Ask before any `git push`, remote creation, release, or destructive command.
- Ask before adding a dependency; prefer small, well-maintained crates. Approved stack
  is in `docs/adr/0003-stack-rust-tauri-svelte.md`; new dependencies are recorded.
- GitHub access is via the `gh` CLI (already authenticated, uses OS keyring). Do not
  add or use the GitHub MCP server; its OAuth does not authorize here
  (`docs/adr/0005-github-via-gh-cli.md`). Context7 MCP is optional and not required for
  any essential step.

## Working conventions

- Rust workspace; shared core crate (`crates/core`) has no Tauri dependency.
- Formatting: `cargo fmt`; lint: `cargo clippy --workspace --all-targets -- -D warnings`;
  tests: `cargo test --workspace`; `just check` wraps all gates and is what CI runs.
- Keep docs current: decisions and specs go in `docs/`; record new ADRs in `docs/adr/`.
- Product guardrails: offline by default, no telemetry, user owns the data; evidence
  exports must be reproducible and verifiable; no "court-admissible" claims.
- Plans are small task cards sized for one session; each ends with passing `just check`
  and a commit. Do not start a task without reading its card.

## Resolved decisions (2026-12-23)

- Threat model level 2: local hash chain + verifiable evidence pack; no external
  anchoring in MVP (`docs/adr/0001`).
- Single-file SQLite vault, single writer at a time, no merge (`docs/adr/0002`).
- Stack: Rust workspace + Tauri 2 + Svelte 5/Vite/TS (`docs/adr/0003`).
- AI-agnostic workflow with repo-resident status/plans (`docs/adr/0004`).
- GitHub via `gh` CLI (`docs/adr/0005`).

## Still open

- Final app name (check crates.io, GitHub, Play, AUR before M5).
- Exact PDF/image crate choice confirmed in M1/M3 plans.
- Release channel details (AUR/Flatpak/Play) decided in M5.
