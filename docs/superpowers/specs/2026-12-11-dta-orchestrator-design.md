# Design: one orchestrator script for diff-type-subagents

Date: 2026-12-11 · Status: approved by the owner on 2026-12-11
Scope: the whole skill folder `.claude/skills/diff-type-subagents/` (SKILL.md, README.md, references/, scripts/).

## 1. Intent

Today the agent steers the skill itself: it reads long reference files, writes `plan.json` by hand, picks which command to run and what time limit to use. It made up limits, ran tasks one after another although the user chose parallel running, and did work the script should have done. The owner wants **one script that conducts everything in the skill**, so the agent follows the script instead of steering. The agent handles only what a script cannot do.

Success: in a normal run the agent repeats one command, does exactly what it prints, and never chooses a step, a strategy, a time limit or a dependency on its own.

## 2. Requirements from the owner

| # | Requirement |
|---|---|
| R1 | One script orchestrates the whole skill sequence for every task: asking the user for vendors and models, deciding at each step whether to ask, native (the chatting agent) or subagent, running, checking, reviewing. |
| R2 | The agent relies on the script first and on the skill text as little as possible. |
| R3 | The script forces asking the user which strategy to use: A, B, C or D. |
| R4 | The way tasks are split must be fixed (see section 6). |
| R5 | Every task has an estimate, at most 65 minutes, whether native or subagent. The spawn timeout is the estimate. **There is no separate Max.** |
| R6 | The agent doing a task starts its own clock at estimate minus 1 minute (so at most 64). After it, it may only hand off: done, not done, in progress. A subagent task is continued by a new agent of the same type; a native task is continued by the chatting agent from that handoff. |
| R7 | CI/CD has no fixed limit. The user is asked the maximum minutes (section 8): each time question offers a number the script proposes from the size of the work, 15 minutes, or the user's own number. The run is held to that number; it is never fixed or left to the script or agent alone. (Owner, 2026-12-11; replaces the earlier 10 minutes.) |
| R8 | Change the whole skill folder where needed, not only SKILL.md and dta.py. |
| R9 | A continuation gets less time than the run before it, 3/4 of it, shrinking again each time. Then stop and ask. |
| R10 | CI/CD time limits are asked in one round, once, one question per stage; not asked again unless a stage still exceeds its limit after two fix runs: then stop and ask whether to raise it, with the reason it is slow. |
| R11 | Before task execution starts, the user picks the process mode (section 7a). Four options shown, **no recommendation**. |
| R12 | Whatever the script needs to keep (answers, configuration, state, history) is saved in JSON files and loaded next time, so later recommendations are more accurate. The process-mode question still has no recommendation. |
| R13 | Script output, stored questions, options and data are in English; superpowers specs and plans stay English. The agent talks to the user (questions, decisions, explanations) in the user's saved language (Vietnamese for this owner), translating what the script prints. This replaces the rule of pasting tables unchanged. |

## 3. Constraints

- Python standard library and git only; works on another machine after copying the folder; nothing added to the user's agent settings.
- `machine.json`, `policy.json` and `vendors.json` keep their meaning.
- A script cannot open a question in the user's client, cannot call the host's subagent tool, cannot interrupt the chatting agent, and cannot prove that a quoted answer is real. For these it prints the exact action and refuses to go on otherwise.

## 4. Approaches

1. **A new script on top of the existing ones (chosen by the owner, 2026-12-11).** It reuses the gates of `dta.py` and `machine.py`. Cost: two layers to keep consistent.
2. Extend `dta.py` itself: less new code, but the file is already about 2,700 lines.
3. Rewrite all into one script: cleanest later, longest, and likely to lose rules that work.

## 5. The orchestrator: `scripts/orchestrate.py`

### 5.1 One command

```text
python3 <skill>/scripts/orchestrate.py [--root .superpowers/diff-agents]
```

It reads state from files, **runs every mechanical step itself** (scan, quick checks, split, render, check, integrate, building prompts and resume files), and stops at the first thing it cannot do, printing exactly one block:

| Block | Meaning | The agent does |
|---|---|---|
| `ASK` | the user must answer; question text, options and the table are printed | show all of it, translated into the user's language (R13), nothing dropped or added; ask; end the turn |
| `DO` | work that needs judgment: write the task list, a brief, its own review, a commit message, a native task | do it, then run the command it prints |
| `BACKGROUND` | a command the host must run as a background task (a worker or a timer) | start it exactly as printed, with the printed timeout |
| `HOST` | a host subagent must be spawned or stopped | do it with the printed prompt, then report back |
| `WAIT` | workers are running | end the turn |
| `DONE` | nothing is open | report |

Answers go back with `orchestrate.py answer --quote "<user's words>"`. It accepts only an answer to the question that is pending.

### 5.2 When it asks

The script decides; the agent never adds or skips a question. Asked: who does each kind of work; vendors and models for a new delegation; probe consent; **strategy**; approval of the table; irreversible or destructive work; publishing a draft; the process mode (7a); the CI time limits (8); merging and cleanup; a rule violation; a failure with no next slot. Already answered questions are not asked again within a topic. In process modes 2 and 3, section 7a limits what is asked while tasks run.

### 5.3 Strategy (R3)

After the table, the script always asks A, B, C or D when more than one is possible, and never preselects. The answer's quote must name the chosen letter or strategy name. Next to each option it prints the number of rounds and the estimated total time computed from this plan, so the user sees whether parallel running gains anything.

### 5.4 Old commands

`SKILL.md` tells the agent to call only `orchestrate.py`. The commands of `dta.py` and `machine.py` that change state refuse a direct call and name the orchestrator. (Builder's call: how the orchestrator identifies itself. This stops mistakes, not a determined bypass.) If the orchestrator itself is broken, an old command may be called directly only on the user's word (`--user-says`), and that is recorded.

### 5.5 What the user says unprompted

`orchestrate.py user <action> --quote "<their words>"` covers: change the strategy, change the model of a task, stop a task, run setup, limit the vendors, force a fallback slot. Each goes through the same gate as today. (Agent's call.)

### 5.6 Saved state (R12)

JSON files, in two places: per topic (answers, process mode, time limits, task state, handoffs index) under the topic folder; per machine and project (history of estimates against real durations, CI durations, earlier answers) in the settings folder of the skill, never committed to a project. Proposals shown with a question come from this history and name it; with no history the script says so. A saved answer is reused only where this document says so. (File names and layout: builder's call.)

## 6. Task splitting (R4)

What is wrong today: the agent writes `depends_on` by hand and the rounds follow it, so a strategy chosen for parallel running can end up fully sequential without the user knowing why. The script does not split anything; `split` only assigns writers and reviewers.

New division of labour:

- The agent gives, per task: title, kind of work, files written, files read, what it produces and consumes, estimate in minutes. An extra "must come after X" needs a written reason.
- The script computes: weight (rules of `allocation.md`), every dependency from the files and products, groups, rounds, writer, reviewer, fallbacks, effort.
- The table shows, for every pair forced into sequence, why (the file or product, or the written reason).
- A product whose name or shape is fixed before the run can be marked so; it then does not force order for a task writing only its own files (today's soft rule). A shared irreversible resource is its own field and forces order. (Agent's call.)
- A task with an estimate over 65 minutes is refused: split it.
- A task can be added or changed during a run with a command; the change goes back to approval as today.
- Spread over vendors stays as `policy.json` says.

## 7. Time (R5, R6)

- Each task has one number: the estimate, 5 to 65 minutes. `Max`, `time_limit_min` and the second column disappear. Defaults when the agent gives none (owner, 2026-12-11): Small 10, Medium 20, Heavy 30, Very heavy 40. A review takes the weight of what it reviews. The agent may write another number per task, up to 65; the table shows it before approval.
- **CLI worker:** the script starts it and stops it at the estimate. The prompt states the start time, the handoff time (estimate minus 1) and the handoff format. A read-only worker hands off in its reply.
- **Host subagent:** the script gives the same prompt and a timer command to run in the background; when the timer ends the agent stops the subagent.
- **Native task:** the script records the start and gives the timer command (`BACKGROUND`). After the handoff time the only accepted report is a handoff.
- **Handoff** (`<task>/handoff.md`): done, in progress, not done, next step, files touched. If a worker is stopped without writing one, the script builds it from the changed files and the end of the log, and says it did so.
- **Continuation (R9):** same vendor and model, new session, with the handoff in its prompt and 3/4 of the limit of the run before, rounded to whole minutes, never under 5 (the ratio is the owner's; the 5-minute floor is the agent's call; both are one setting in a JSON file). Example for 20: 20, 15, 11. After two continuations the script stops and asks the user: continue once more, change the estimate (never above 65), split the task, or move to another model. Native tasks follow the same rule.
- **What is timed (R5, "all tasks"):** every producing step and every review, also a native step without review, which gets a one-task record and no approval table. Short bookkeeping (a commit message, recording an answer) is not timed. (Agent's call.)

## 7a. Process mode (R11)

Asked once per topic, after the table is approved and before the first task starts.

1. **Stop after every task.** The agent shows the result and the next step and waits for a yes. The user may add tasks in front of the next one.
2. **Run all tasks through.** No questions while tasks run; the agent decides problems from itself or from subagents. It still asks before downloading or installing anything and before a dangerous command. It stops when all tasks are done; the user decides what is next (fixes, cleanup, deploy, CI/CD, release).
3. **Run through to the end of release and cleanup.** Like 2 but also release and cleanup. It asks only for: downloads and installs, dangerous commands, the CI/CD/release/deploy time limits, the release version number, and before deleting branches or worktrees.
4. **Ask at computed checkpoints.** Before running, the script analyses the task order and sizes without doing anything, proposes where to stop (for example after 3 tasks, then after 5 more), the user may change the groups, and it stops only there.

In modes 2 and 3 the choice covers fix tasks added during the run with the approved strategy, models and limits; each is logged and listed at the end. (Agent's call.)

## 8. CI, merge, release time limits (R7, R10)

- One round of questions before the first stage that needs one. Only the stages the project has (found from its workflow files):
  - CI on a branch push: how many minutes at most?
  - Merge into the main branch (CI and builds that run there, including packaging): how many minutes at most?
  - Release (tag, build, sign, publish): how many minutes at most?
  - Deploy, only if the project has one: how many minutes at most?
- **One clock per stage (owner, 2026-12-11):** it starts when the run is started and includes waiting for a CI machine. There is no separate waiting limit.
- Each time question offers: a number the script proposes with its evidence, 15 minutes, or the user's number. Local build and test are inside the task estimates and are not asked.
- `orchestrate.py ci --run <id>` watches in the background and cancels the run when the stage's limit passes; job results are printed. Without a chosen limit it refuses to start.
- **After a run is cancelled for time (owner, 2026-12-11):**
  1. The script reports where the time went: waiting for a machine, setting up or installing, or build and test, from job and step timings.
  2. Waiting or installing (our code never ran): rerun the unfinished jobs once with the same limit.
  3. Build or test (the code may hang): no blind rerun; the agent finds the cause and fixes it first.
  4. Over the limit a second time: stop and ask the user: raise the limit, keep it and make the run faster, or stop; say why it is slow.
  Steps are classified by their names in the workflow; an unrecognised step counts as unknown: no automatic rerun, the agent reads the log.
- A cancelled release: before any rerun the script checks what already exists on the release page and tells the user; it never publishes over it. (Agent's call.)
- It uses `gh`; without `gh` it says it cannot and does not pretend.

## 9. Files

- New: `scripts/orchestrate.py` (may be several modules if it grows), `scripts/tests/` (standard-library `unittest`).
- Changed: `dta.py` (time model, dependency computation, add/change task, direct-call refusal, and the crash `KeyError: 'kind'` in `approved_or_loaded` when a plan is invalid), `steps.py`, `machine.py` (only the direct-call refusal), `SKILL.md` (short: run the script, obey the block, the rules that never bend), references (cut to what the agent still needs for `DO` blocks), `templates/plan.json`, `templates/brief.md`, `templates/policy.md`, `README.md`.
- Existing topics under the handoff root stay readable; a topic approved under the old format is rendered and approved again.

## 10. Testing

Test first, in a temporary git repository with a fake vendor adapter (no real model calls): every block type; the strategy question cannot be skipped; computed dependencies; refusal over 65 minutes; a worker stopped at its estimate yields a handoff and a continuation with 3/4 of the time (floor 5); each process mode asks exactly what 7a allows; native timer and handoff; CI refuses without a chosen limit, and cancels at it (waiting for a machine included), reporting where the time went and rerunning only in the cases of section 8, with a fake `gh`; the old gates still refuse what they refused.

## 11. Non-goals and anti-goals

- Not a daemon or a service; no new dependencies; no hooks added to user settings (the hook already declared in SKILL.md stays).
- No change to the Rust application.
- Failure: the agent still has to read many reference files to know the next step, or can pick a strategy, limit or dependency by itself.

## 12. Decided with the owner

- 2026-12-11: continuation ratio 3/4; time questions for branch CI, merge to main, release, and one clock that includes waiting for a CI machine; mode 3 still asks the version number and before deleting.
- 2026-12-11: the agent's calls on timing of native work, user-initiated commands and refusing direct calls are accepted, with a way to call the old commands directly only on the user's word, recorded.
- 2026-12-11: approach 1; default estimates 10/20/30/40; no Max; CI limit asked per release (R7); do not copy the change to other repositories unless the owner asks.
