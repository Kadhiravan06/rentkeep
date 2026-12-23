# Third-party skills (project-local)

The skill folders in `.opencode/skills/` are vendored, unmodified copies of MIT-licensed
skills. Upstream source clones and full license texts live in `../../tenant-evidence-kit/`
(`upstream/`, `licenses/`, `selected-skills.md`).

## obra/superpowers — MIT, Copyright (c) 2025 Jesse Vincent

- brainstorming
- writing-plans
- executing-plans
- subagent-driven-development
- test-driven-development
- systematic-debugging
- verification-before-completion
- requesting-code-review
- receiving-code-review
- using-git-worktrees
- finishing-a-development-branch

## backnotprop/pstack (mirror of cursor/plugins/pstack) — MIT, Copyright (c) 2026 Lauren Tan

- architect
- arena
- interrogate
- unslop
- reflect
- typescript-best-practices
- principle-type-system-discipline

Notes:

- Superpowers skills sometimes write cross-references as `superpowers:<name>`; in this
  project the skill ID is simply `<name>` (for example `writing-plans`).
- `pstack` on-demand skills are marked `disable-model-invocation: true`: load them
  explicitly, e.g. "use the `architect` skill" / "run `interrogate` on this diff".
- `reflect` mentions `poteto-mode` for harness transcript locations, which is not vendored.
  In OpenCode, point it at this session's transcript in `~/.local/share/opencode/` if needed.
- gstack is not installed (see `../tenant-evidence-kit/notes/AGENT-SETUP.md`).
