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
3. Download, install or run a dangerous command without asking. Type a safety-bypass flag.
4. Work around `REFUSED`, repair silently, take over a worker's task, publish, push or merge unless a block says so.
5. Approve your own work, or claim anything you did not check ([review](references/review.md)). Never invent a model, flag or capability.

Read when a block names them: [tasks and briefs](references/tasks.md) · [review](references/review.md) · [skills for workers](references/skill-delivery.md) · [checklists](references/work-types.md) · [worker rules](references/worker-rules.md). Broken orchestrator and the user agrees: `--user-says-direct "<their words>"`. Settings: `~/.claude/diff-type-subagents/` (`DTA_HOME` overrides).
