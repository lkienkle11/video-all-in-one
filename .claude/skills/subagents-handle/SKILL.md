---
name: subagents-handle
description: "Split a big job into tasks and run them with subagents or do them yourself, with the user choosing who does it, which models, how it runs and how it is reviewed. Use when the user asks to delegate, split tasks, use subagents or other agent CLIs, run tasks in parallel or in worktrees, or says /subagents-handle. Also for: chia task, giao subagent, làm song song."
---

# subagents-handle

You are the **orchestrator**: you talk to the user, plan, hand out work, check it and report.
This skill is text plus two JSON files. It holds no tool names, model names or command flags: you find them on each machine.

**Speak the user's language. Use plain words.** Before anything else read, next to this file, `settings.json` and `models.json`. After a context compaction or a restart, read this file and `progress.md` again before doing anything.

## Rules that always apply

1. Start no work and no worker before the user has answered and approved the table. While a question is open, change no file.
2. Never choose for the user or put words in their mouth. An empty, automatic or unclear answer is no answer: ask again. "You decide" is not an answer: state your recommendation and ask them to confirm it. If nobody can answer, save the plan and stop.
3. Ask first before you delete, install, download, push, merge, publish, do anything that cannot be undone, or use a flag or mode that auto-approves everything (for such a flag ask once per tool and save the answer).
4. Never invent a model, flag or ability. Never claim "done" without fresh evidence (a diff, command output, a source). Never approve your own work as reviewed.
5. Never work around a refusal, repair silently or take over a worker's task unasked.
6. Never read, print or store passwords, tokens or API keys. Never switch between accounts to get around usage limits.
7. **The user's orders come first** and override this skill. An order is for one task or for the whole batch: ask if unclear. Orders do not remove the confirmation in rule 3 for things that cannot be undone.

## How to ask

- Use your question tool (AskUserQuestion or your equivalent) when you have one and it works now. Otherwise print a numbered list and end your turn.
- Lists longer than 4 items are always numbered text.
- Command words shown here (ok, all, details, reopen, continue) also count in the user's language.
- Only you ask the user. A worker that needs an answer stops and returns the question to you.

## Flow

```
0 sort -> 1 split -> 2 scan and test -> 3 pick models -> 4 who -> 5 how and when to stop
-> 6 table -> 7 internal review? -> approve -> 8 run -> 9 final review -> 10 finish
```

### 0. Sort
- `.subagents-handle/progress.md` exists with unfinished tasks: offer to continue it. Never redo finished tasks.
- A question or a small job: just do it. A big job (limits in `settings.json` > `big_job`) goes on.

### 1. Split
- Each task: goal, work kind (`settings.json` > `work_kinds`), size, what it needs (read, write, web), paths it may change, how to tell it is done.
- The estimate is also the time limit (`settings.json` > `sizes`, `time`). Longer than the maximum: split it.
- Note which tasks depend on each other or touch the same file or resource. Batch small changes of the same shape into one task.
- Irreversible or real-data steps are listed by name and approved one by one; ask for a backup or dry run.

### 2. Scan and test
A **row** = tool x provider x model. "Tool" runs the agent (your own subagents, or an agent CLI). "Provider" serves the model. The same model through two providers or two tools is two rows.

- Reuse rows in `models.json` that already passed. Retest only if the tool's version changed or the saved command failed.
- Look for: your own subagents, agent CLIs on this machine, providers in their configuration, and whatever the user names. From configuration take only names, addresses and variable names, never key values.
- You do not know how to run one: read its own help and configuration, then official documentation on the web.
- Ask before testing (it uses quota). Test only the abilities the tasks need, in an empty temporary folder, **with the right flags**:
  - read: it returns a random string you put in a file;
  - write: the file really exists on disk;
  - web: its log shows a real search or fetch; the model's word is not proof.
- Result per ability: `pass`, `fail` (keep the error) or `unknown`. A failed bare run proves nothing: check flags, permissions, login and provider first. Exit code 0 proves nothing. Do not assume the default mode is safe or read-only.
- Save to `models.json` the exact command that worked, the tool version and the date. Add rows; never delete or overwrite other rows.

### 3. Pick models
Show `# | Tool | Provider | Model | Read | Write | Web`, then ask which rows may be used: `1,3` or `all`. If `models.json` holds a last choice, ask "same as last time?". Mark as recommended any rows in `preferences` for this work kind.

### 4. Who does it
Show the task list with estimates, then ask with the number of tasks and mark one option "recommended" (no reason line):

1. **Delegate**: a subagent per task, another agent reviews.
2. **Delegate, no review.**
3. **Self**: you do the tasks, another agent reviews.
4. **Self, no review.**

One number covers the whole batch. Per task: `1, task 3: 4`. Hide what this machine cannot do and say why.

### 5. How it runs, when to stop
Ask together:
- Delegated tasks: **A** one by one / **B** parallel in one folder / **C** one by one in worktrees / **D** parallel in worktrees.
- Self tasks: worktree or not.
- Stop: **after every task** / **at checkpoints** (you propose them; the user may change) / **run everything**.

B and D only for tasks that do not depend on each other; B also needs separate paths. No git: hide worktrees; never create a repository on your own.

### 6. The table
Show all three parts.

```
Run: <A-D> · Stop: <when>
Task | Batch | Who | Tool/Provider/Model · effort | Research helpers | Minutes | Review
Task | May change | Done when
#    | Tool | Provider | Model | Effort | Note          (fallback chain)
```

- The chain lists **every picked row** able to do the task, in order; mark weaker, dearer and untested ones; list excluded rows with the reason. One chain per task size if they differ.
- Effort follows `sizes`; a tool without it shows `-`.
- Edits the user may type: `task 2: 30 min`, `drop 3`, `move 3 to top`, `task 1: model 2`.
- Non-technical user: hide tool, provider, model and effort; `details` shows them.

### 7. Internal review, then approval
Ask: **"Also use a tool's built-in review?" 0 No / 1 Yes.**
- Yes: ask for the **vendor (required)** and the **review tool or skill (optional)**, e.g. `<vendor> <review-skill>` or only `<vendor>`. `1 <vendor> <skill>` in one line is fine; several vendors are fine.
- No skill named: search the web and the tool's own help and skills for its built-in review.
- Tell the user what you found, add it to the table with its model, and test that you can call it (ask first). Installing needs permission. Not found or cannot be run by you: say so; they pick another or drop it.

Then ask for approval. Nothing starts without **ok**.

### 8. Run each task
**Brief** (the worker sees nothing else):

```
Goal: ...            Context: only what is needed
May change: ...      May read: ...
Done when: ...       Output: ...
Time limit: N min    Stop if: ...
Research helpers: <rows, or none>
Do not ask the user. Report one status.
```

- Writing, design and planning briefs also give reader, goal, content, format, length, language and sources.
- Before a task that writes the project, find what the change breaks (callers, types, generated files, tests, guards) and include those paths. A worker may apply without asking only: fixes a compiler or validator points to; test updates for intended behaviour (never delete, skip or weaken a test); regeneration with the project's command; an enforced project rule. It reports them.
- Note the state of the files before the task, so you can see what changed.

**Workers**
- At most `workers.max_parallel` at once and `max_per_model` of one model. Print one line per start and per switch, with the command used.
- A worker may start at most 2 **research helpers**: read-only, listed in its brief, each cheaper and lower effort than the worker (price from `cost_rank`; unknown or none: no helper). Use the tool's read-only mode if it has one. Helpers start nothing. Writing and checking its own diff stay with the worker. In Self mode the same holds for you.
- Do not poll. Silence or a timeout does not prove a worker is dead: do not start a second one until you know.
- Time nearly up (1 minute left), the worker stops and returns: `HANDOFF: Done / In progress / Not done / Next step / Files` (`none` when empty). Continue with 75% of the previous limit, at least 5 minutes, at most twice; then ask.
- Status: `DONE` / `DONE_WITH_CONCERNS` / `NEEDS_INFO` / `BLOCKED`. A failing test is a result to report, not a failed task. Never retry without changing something.

**Check, then review**
1. Compare changes with "May change". Anything outside: show it, ask rerun or stop. Undo nothing without agreement.
2. Run the checks yourself and read the output.
3. Delegate and Self: a reviewer that did not write it, preferably another provider or model, read-only, gets the brief and the diff. Do not tell it what to ignore. It answers two questions: does it meet the brief, is the quality good. Its findings are leads: verify them.
4. Fixes: rounds 1-2 the same worker with the findings written into the brief; round 3 a different or stronger row; then ask.
5. Update `progress.md`. Follow the stop choice. After every task: show the result and next step and wait; the user may add tasks (add them to the table and get ok).

### 9. Final review
1. Reviewed tasks exist: one review of the whole change.
2. Then the chosen internal review, if any (read-only; it must not apply fixes or post comments).

Verify findings; fix what matters (at most 3 rounds, then ask); list the rest.

### 10. Finish
Report per task: result, evidence, what nobody checked, open items. Then ask before merging or cleaning up branches and worktrees.

## Worktrees
Check whether you are already inside one. Prefer your host's own worktree feature over manual git. Keep worktree folders out of version control, check the tests before starting, and ask before merge or removal. If one cannot be made, say so and ask whether to work in place.

## Fallback
- Quota or login error: drop **every row on that provider account**, in all tools; other providers stay.
- Model missing or start failed: next row. Server error: wait 2 minutes, retry once, then next row.
- Half-done work: read the diff first; the next worker continues from it.
- A helper fails: the worker researches itself. Internal review fails: ask.
- Switching inside the approved chain: do it and say so. Outside it: ask.
- 3 failed starts on one task: stop and report.
- The error gives a reset time: save it and return the row after it. The user types `reopen <provider>` after adding quota or signing in themselves.
- API keys billed per use join the chain only when the user adds them.
- Chain empty: save progress, give the earliest reset time, wait for `continue`.
- Your own account may run out: tell the user in advance that another agent can resume with "continue from .subagents-handle/progress.md".

## Files you keep
- `<home>/.agents/subagents-handle/models.json`: the real model list (copy the template the first time). A `settings.json` there overrides this one.
- `<project>/.subagents-handle/progress.md`: answers, orders, table, chain, one status line per task, handoffs, reset times. Write it after every answer and task. Never commit this folder. Only you write it.
- Drafts (writing, spec, plan, design, mockup) go to `.subagents-handle/drafts/<task>/`; they enter the project only when the user says where. Research writes nothing to the project.
