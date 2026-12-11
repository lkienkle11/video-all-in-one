# diff-type-subagents

For each step of work (code, docs, writing, spec, plan, design, mockup, research, review) it asks who does it, then delegates to AI agents of the same or another vendor, or keeps it in the chat, with review. The session you talk to (Claude Code, Codex, Antigravity, Gemini CLI or another agent reading `SKILL.md`) orchestrates; workers are any agent CLI with an adapter, or the host's subagents. Needs `python3` and `git`.

## Install
Copy this folder to your agent's skills folder, e.g. `~/.claude/skills/` (Claude Code) or `.agents/skills/` in a project (Codex, Antigravity).

## Use
Type `/diff-type-subagents`, or ask your agent to delegate. It runs `scripts/orchestrate.py`, which does the order of things: who does each step, the plan table, strategy and process mode (you always choose), running, checking, reviews, merge, release limits and cleanup. Say what you want to change at any time ("use another model", "stop T2", "I installed X", "set up again").

## Ask in every session (optional)
An agent loads a skill only when a request matches. To ask in every session of a project, add to `CLAUDE.md`, `AGENTS.md` or your rules file:

```text
Before any step that produces or changes something (code, docs, writing, spec, plan, design, mockup, research), use the diff-type-subagents skill and ask me who does it.
```

## Language and settings
Tell your agent your language. Settings live on your machine, never in a project: `~/.claude/diff-type-subagents/`, else `~/.diff-type-subagents/` (`~` is `%USERPROFILE%` on Windows); `DTA_HOME` overrides.

## Adapters
`scripts/vendors.json` ships codex, claude, agy and gemini. Their flags were read from `--help` (codex, claude, gemini) or official docs only (agy) on 2026-12-04, without a signed-in account: the probe on your machine decides whether a model works. Add others in your own `vendors.json` (template in `references/templates/`).

## Limits of the scripts
They cannot force the agent to run them, verify that a quoted answer is real, judge taste or review quality, or see writes to git-ignored paths.

## Hook
While a question to you is open it blocks changes to the project; to leave, say "stop the skill". It also blocks bypass flags and a spec or plan nobody was asked to write, and asks before `git push/merge/rebase/reset --hard`, downloads, installs and workers started around the orchestrator.

| Host | Where | State (2026-12-11) |
|---|---|---|
| Antigravity | `.agents/hooks.json`, added by the orchestrator | blocked a live edit |
| Claude Code | `SKILL.md` header | unit tests only |
| Codex | `.codex/hooks.json`; run `/hooks` once to trust it | unit tests only |
| Gemini CLI, goose | `.gemini/settings.json`, `.agents/plugins/` | from their docs, never run |
| Cursor, aider, opencode | none | instructions only |

Added files stay out of git and an existing file is not touched.
