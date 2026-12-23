# ADR 0005 — GitHub access via `gh` CLI, not MCP

Date: 2026-12-23
Status: accepted

## Context

The project-scoped GitHub remote MCP server returned 401 and its OAuth did not authorize
here. The GitHub CLI (`gh`) is already authenticated on this machine.

## Decision

Remove the GitHub MCP server from `.opencode/opencode.jsonc`. Use `gh` for GitHub
operations (issues, PRs, auth status, releases), with read-only `gh` commands allowed
by the project config and anything mutating still asking first. Context7 MCP remains
optional and non-essential.

## Consequences

- GitHub workflows work from any shell-capable agent without OAuth setup.
- Tokens stay in the OS keyring managed by `gh`; never commit credentials.
