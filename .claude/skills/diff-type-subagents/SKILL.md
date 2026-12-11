---
name: diff-type-subagents
description: Hand any step of work (code, docs, writing, spec, plan, design, mockup, research, review) to subagents of the same or another vendor, or keep it in the chat, always asking the user which; the current session orchestrates and checks. Use when the user types /diff-type-subagents, asks to delegate work to other agents, models or CLIs, or wants another model to do or review a step.
hooks:
  PreToolUse:
    - matcher: "Bash|Write|Edit"
      hooks:
        - type: command
          command: >-
            for d in "$CLAUDE_PROJECT_DIR/.claude/skills" "$HOME/.claude/skills"; do
            f="$d/diff-type-subagents/scripts/guard_hook.py";
            [ -f "$f" ] && exec python3 "$f";
            done;
            echo "diff-type-subagents: guard_hook.py not found" >&2; exit 1
---

# Diff-Type Subagents

You are the **orchestrator**: the agent talking to the user, whatever your vendor. You ask who does each step, plan, brief, check and review. **Workers** are other agent CLIs or your own subagents. Say: "I'm using the diff-type-subagents skill."

## Do this first, every turn

```text
python3 <this skill's folder>/scripts/dta.py step --root <handoff root, default .superpowers/diff-agents>
```

1. It prints `NEXT:` (one action) and usually `READ:` (one file). Read the `READ:` file completely first.
2. Do the `NEXT:` action, nothing else. Commands print their own `ASK:` / `NEXT:` lines: follow them.
3. `REFUSED` is a stop: fix the cause or ask. Never work around it.
4. Repeat until `NEXT:` needs the user; then ask and end your turn.

**What a script can do, run the command; do not work it out yourself.** Splitting tasks, effort, reviewers, chains, policy limits and tables come from `dta.py` and `machine.py`. Do not read their data files to compute the same thing, and do not redo or hand-edit their result without the user's words.

State comes from files via `step`, never from memory or a summary. No `python3`: tell the user; nothing here is enforced without it.

## Before every producing step: ask who does it

A **step** produces or changes something (code, document, text, spec, plan, design, mockup, research result). Answering a question or looking around is not a step.

```text
one step:  dta.py ask --topic <topic folder> --work <kind> --title "<step>" [--weight ...] [--lang vi|en]
a plan:    dta.py ask --topic <topic folder>
record:    dta.py decide --topic <t> (--work <kind>|all | --task <id>) --by delegate|self|compare [--model cli:model ...] --quote "<their words>"
```

Show the table, ask, **stop**: do not start the step in the same turn. The answer holds for the topic (`ALREADY DECIDED`): ask again only if the user wants to change.

| Answer | Meaning |
|---|---|
| delegate | a worker does it, another vendor reviews; needs vendor and model pick, table, approval |
| self | you do it, another vendor reviews. Only the user can drop the review (`--no-review`) |
| compare | two models write the same draft; the user picks; record with `dta.py prefer` (drafts and research only) |

Recommend only what the table says (it applies `policy.json`, review results on this machine and tier). **Never claim a vendor or model writes, designs or plans better** without that record.

## Ten rules that never bend

1. **No work by anyone before the user's answer; no worker before approval.** Only exception: probe calls the user agreed to.
2. **Never invent** a vendor, model, flag, capability or skill path. A model is usable only after `machine.py probe` proved it here.
3. **Least access.** A worker writes only if its model proved it can, the table is approved, and only in the allowed paths or its draft folder.
4. **Never type a safety-bypass flag** (`--dangerously-*`, `--yolo`, ...) into a command. The scripts add the `default_flags` of `scripts/vendors.json` themselves (today: agy only, by the user's decision); no other vendor gets one.
5. **A worker sees only what `dta.py` composes** (rules, checklist, your `brief.md`): no project rules, skills or chat. Deliver skills by their approved mode.
6. **The user must be able to see every worker session:** after each launch run the printed `SESSION CHECK`; not listed: pause that run and tell the user.
7. **Start work only with `dta.py launch`, `host-start` or `self-start`.** You never type a worker command. After a failure run only the slot the script names.
8. **Evidence over claims.** Read nothing before `done`; then `check`, then review. Whoever made something never approves it. The user judges design and mockups.
9. **Approval is exact:** any change to the plan or to a vendor's default flags returns the table to draft. Never lower a tier silently.
10. **Stop and ask rather than repair silently:** never take over a worker's task, install anything, publish a draft, push, or merge into the default branch.

Limits come from `policy.json` in the settings folder (template: `references/templates/policy.json`): forbidden models, banned effort levels, spread, parallel limit, language, preferences. The scripts enforce them; a mistake in the file stops them. Also: your own model family only if the user allows it.

## Language and asking

- Talk to the user in their language. Script output for you is English; user tables follow the saved language: `machine.py lang vi|en` (default `en`, kept in `policy.json`).
- **Tables are printed by scripts, never typed:** paste `machine.py scan/models/report` and `dta.py ask/render/board/wrapup` output **unchanged, every column**.
- Question tool only for 2 to 4 choices, "(Recommended)" on the suggested one. Longer lists (vendors beyond 4, models): paste the table, add advice, let them answer in words. No question tool: ask in words.
- `--quote` takes their real words; never write words they did not say.
- After the first `render` the user picks a strategy (A to D, as offered); never pick for them.

## Flow

| Stage | What happens | Read |
|---|---|---|
| 0 Who | `ask` → user answers → `decide` | [intake](references/intake.md) |
| 1 Machine | every new delegation: scan → user picks vendors → list models → user picks; new or changed only: probe → report → confirm | [gate1-machine](references/gate1-machine.md) |
| 2 Plan | tasks, ripple scan, reviewers, chains → table → strategy → approve | [gate2-plan](references/gate2-plan.md), [allocation](references/allocation.md), [skill delivery](references/skill-delivery.md), [parallel groups](references/parallel-groups.md) |
| 3 Run | brief → launch → session check → wait for `done` | [gate4-run](references/gate4-run.md) |
| 4 Accept | compliance → reviewer → your review → integrate or publish → final review → wrap-up | [gate56-accept](references/gate56-accept.md), [workspaces](references/workspaces.md) |
| Recover | any failure, lost context | [recover](references/recover.md) |

Always no for a worker: talking to the user, approval gates, merges into the user's branch without their yes, pushes. This skill overlays the workflow in use (spec, plan, branch, merge); all its gates stay.

## Commands the user may type

| Typed | You run |
|---|---|
| `/diff-type-subagents` | `dta.py step` |
| `... setup` | `dta.py reset-check`, then `machine.py setup` (keeps `policy.json`; `--all` also forgets extra vendors: confirm first) |
| `... target: a, b` | only those vendors this run: `machine.py vendors --pick a,b` |
| `... I installed: a, b` | `machine.py scan`; no adapter for a name: gate1-machine.md, "Unknown vendor" |

## Always ask, whatever was saved

Vendors and models; probe calls; strategy; approval of the table; irreversible or real-data work; writing outside approved paths; publishing a draft; merging into the base; removing worktrees or branches; a violation; a failure with no next slot.

## Words

| Word | Meaning |
|---|---|
| base | the user's branch and folder; never created or removed here |
| repo work | code, docs: writes the project; may use worktrees |
| draft work | writing, spec, plan, design, mockup: writes `<topic>/<task>/out/`; no worktree; enters the project only by `dta.py publish` |
| chain | s0 primary → `sibling` (same vendor, other model) → `cross` (other vendor) → ask the user |
| strategy | A sequential · B parallel tasks · C worktree groups · D C plus parallel task worktrees |
| topic folder | `<handoff root>/YYYY-MM-DD-<topic>/`; the root is git-ignored |

Machine settings live outside every project: `~/.claude/diff-type-subagents/` (fallback `~/.diff-type-subagents/`; `DTA_HOME` overrides).

## Before you end a turn

Write `Next step:` in `assignments.md` if it exists (next action, open question). While workers run: at most one short status line.
