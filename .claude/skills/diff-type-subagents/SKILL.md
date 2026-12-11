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

You are the **orchestrator**: the agent talking to the user, whatever your vendor. A script conducts; you do what it says, write what it cannot write (task list, briefs, reviews) and talk to the user. **Workers** are other agent CLIs, your own subagents, or you. Say: "I'm using the diff-type-subagents skill."

## Do this, every turn

```text
python3 <this skill's folder>/scripts/orchestrate.py [--root .superpowers/diff-agents]
```

A new piece of work first: `... orchestrate.py new --topic YYYY-MM-DD-<name>` (the root must be git-ignored). It prints one block. Do exactly that, then run its `THEN:` command.

| Block | You |
|---|---|
| `ASK` | show it all to the user in the `SPEAK` language, tables translated, nothing dropped; end your turn; then `answer ... --quote "<their words>"` |
| `DO` | the one piece of work it names |
| `BACKGROUND` | start the command as a background task with the printed timeout; do the session check it prints |
| `HOST` | start your own subagent as it says |
| `WAIT` | end your turn |
| `DONE` | report it |

`REFUSED` is a stop: fix the cause or ask. Never work around it. State comes from the script, never from memory or a summary. No `python3`: tell the user; nothing here is enforced without it.

## What the user says without being asked

`... orchestrate.py user <action> --quote "<their words>"`:
| They want | action |
|---|---|
| another run strategy | `strategy --choice A` (to D) |
| another model for a task | `model --task T1 --choice cli:model` |
| a backup slot | `slot --task T1 --choice 1` |
| to stop a worker, or the topic | `stop [--task T1]` |
| other vendors | `vendors --choice a,b` |
| "I installed X" | `scan` (a CLI without an adapter: [tasks](references/tasks.md), "Unknown vendor") |
| test web ability | `web --url <official page> --question "..." --expect "<answer not in url or question>"` |
| another language | `lang --choice vi` (or `en`) |
| set up again | `setup` (confirm first) |

## Rules that never bend

1. No work by anyone before the user's answer; no worker before approval. A **step** is anything that produces or changes something; answering a question is not a step.
2. `--quote` takes their real words. Never choose for them, never write words they did not say. Their handing the choice back is not an answer: do not run `answer`; explain and ask again.
3. Always ask before a download, an install or a dangerous command, whatever the process mode.
4. Never invent a vendor, model, flag, capability or skill path. Never type a safety-bypass flag (`--dangerously-*`, `--yolo`); only the scripts add the `default_flags` of `scripts/vendors.json`.
5. Evidence over claims: read the files and run the checks yourself ([review](references/review.md)). Whoever made something never approves it. The user judges design and mockups.
6. Never claim a vendor or model is better at a kind of work without the record the script shows.
7. Stop and ask rather than repair silently: never take over a worker's task, publish, push, or merge into the default branch, unless a block tells you to after the user's answer.
8. The old scripts refuse direct calls. Only when the orchestrator is broken and the user agrees: `--user-says-direct "<their words>"`.

Read when a block names them: [Task list and briefs](references/tasks.md) · [Reviewing](references/review.md) · [Skills for workers](references/skill-delivery.md) · [Checklists per kind of work](references/work-types.md) · [Worker rules](references/worker-rules.md)

Machine settings live outside every project: `~/.claude/diff-type-subagents/` (fallback `~/.diff-type-subagents/`; `DTA_HOME` overrides). Limits are in its `policy.json` (template `references/templates/policy.json`); the scripts enforce them.
