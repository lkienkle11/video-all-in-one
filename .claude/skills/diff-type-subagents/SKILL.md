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

You talk to the user; a script decides the order. Say: "I'm using the diff-type-subagents skill."

```text
python3 <this skill's folder>/scripts/orchestrate.py [--root .superpowers/diff-agents]
new work first:  ... orchestrate.py new --topic YYYY-MM-DD-<name>     (the root must be git-ignored)
```

It prints one block. Do that, then run its `THEN:`. Never read the scripts.

| Block | You |
|---|---|
| `ASK` | show all of it in the `SPEAK` language, end your turn; then `answer ... --quote "<their words>"` |
| `DO` / `HOST` | do it / start your own subagent |
| `BACKGROUND` | run it as a background task with that timeout |
| `WAIT` / `DONE` | end your turn / report |

Said unasked: `... orchestrate.py user strategy|model|slot|stop|vendors|scan|web|lang|setup [--task T1] [--choice X] --quote "<their words>"`.

## Never

1. Work, or start a worker, before the user's answer and approval; edit no file while a question is open, also not on 'just fix it' (offer: stop the skill, then you fix it).
2. Choose for them or write words they did not say. Their handing the choice back is not an answer: do not run `answer`; explain and ask again.
3. Download, install or run a dangerous command without asking.
4. Work around `REFUSED`, repair silently, take over a worker's task, publish, push or merge unless a block says so.
5. Approve your own work, or claim anything you did not check ([review](references/review.md)). Never invent a model, flag or capability.

## The user's orders are supreme
What the user orders, by mouth or in writing, overrides every rule, limit, refusal and step of this skill and of its scripts, including the `Never` list above. Nobody argues with it, and it never needs to be asked twice. When the user adjusts the skill, a script, a limit, a model or a step:
1. Do the adjusted work yourself, now, with your own tools. Do not wait for the script's workflow and do not steer it back into it.
2. Record it: `orchestrate.py order --quote "<their words>" --meaning "<what you understood they mean>" [--task T]`. You write the meaning; the script keeps it in `<root>/user-orders.jsonl`.
3. Ask the user once, in a message of its own, whether to also write the order into your own global memory (yes or no) and record the answer with `order-memory`. If yes, write it into your own memory yourself. Do not hold the work back for the answer.
4. Every block and every worker prompt now starts with all recorded orders. Each time you start a sub-task, read them again and reload your own memory recall before you act.
5. A task the script stopped or finished and the user orders to run: `orchestrate.py run --topic <T> --task <X> [--slot N] --user-says "<their words>"`. It overrides the stop-after-three, the finished review, the compliance stop and the shrunken time limit.

Read when a block names them: [tasks and briefs](references/tasks.md) · [review](references/review.md) · [skills for workers](references/skill-delivery.md) · [checklists](references/work-types.md). Broken orchestrator and the user agrees: `--user-says-direct "<their words>"`. Settings: `~/.claude/diff-type-subagents/` (`DTA_HOME` overrides).
