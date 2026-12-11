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

## What the scripts enforce
Only signed-in vendors can be picked; only probed and confirmed models are planned, only for proven work; no plan without your answer on who does each step; every writing task needs another vendor's review (or your words to skip); no approval before you pick a strategy; drafts stay outside the project until you say where; design and mockups pass only on your words; workers start only with script-built commands; a failure allows only the matching backup; workers stop at their time limit and hand over to a shorter run; CI and release runs are held to your minutes; changes outside allowed paths are caught; worktrees are managed by script, never forced, never into the default branch; forbidden models, banned effort levels, spread and the parallel limit come from `policy.json`; bypass flags are refused except a vendor's `default_flags` in `scripts/vendors.json` (agy only), which are added to every run.

## What they cannot do
Force the agent to run them, or to ask about a step it never puts in a topic; judge taste or see a rendered design; verify that a quoted approval is real; see writes to git-ignored paths; judge review quality; confirm a worker session is visible.

## Hook (Claude Code only)
Declared in `SKILL.md`, so it comes with the skill: nothing to install, and it is active only in a session that has loaded the skill. It blocks a new spec or plan until you said who writes it, blocks bypass flags typed by the agent, and makes Claude Code ask before `git push/merge/rebase/reset --hard`, before downloads and installs, and when a worker CLI starts around the orchestrator. It looks for the skill in the project's `.claude/skills`, then in `~/.claude/skills`. Do not add it to `settings.json` too.
