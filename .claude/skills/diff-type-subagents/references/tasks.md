# Writing the task list and briefs

## Task list (`<topic>/tasks.json`)
Shape: [templates/tasks.json](templates/tasks.json). You describe; the script decides order, weight, rounds, who and reviewers.

| Field | Meaning |
|---|---|
| `id`, `title`, `work` | required; `work`: code, docs, writing, spec, plan, design, mockup, research ([work-types.md](work-types.md)) |
| `writes` | code and docs: the files it may change (plan files + ripple list). Drafts write their own folder: leave out |
| `reads`, `produces`, `consumes`, `shared` | what makes order. `produces` with `"fixed": true`: name and shape already fixed, nobody has to wait for it. `shared`: an irreversible resource or a check that cannot run twice |
| `after` | any other order, as `[{"task", "reason"}]` |
| `estimate_min` | 5 to 65; default by weight |
| `effort` | optional: `low`, `medium`, `high`, `xhigh`; overrides the effort from the weight for this task, for every model that has that level (others keep their own); `max` and `ultra` stay banned by policy |
| `review_min`, `review_effort`, `review_model` | optional: minutes (5 to 65), effort and `cli:model` of this task's review |
| `sensitive`, `needs_design`, `exact_steps: false` | raise the weight |
| `web`, `deep`, `run` | research needs the web or running commands |
| `extra_flags` | optional: flags added to this task's worker command only |
| `skills`, `no_skill_reason`, `ripple_classes` | shown in the table |
| `irreversible` | what cannot be undone (data, a shipped contract, deleting, production); the user approves it by name |

Top level, only when needed: `append_only` (paths where tasks only add lines, such as translation or test files: sharing one does not order the tasks in worktrees; a merge conflict stops and asks), `setup_command` (for new worktrees), `skill_resolution`, `delivery` ([skill-delivery.md](skill-delivery.md)), `parallel_limit`, `per_model_limit`, `final_review_effort`, `final_review_min`, `final_review_model` (the final review, this run only), `code_review_min` (minutes of step `CR`, the code review of the whole change, before the final review `RF`, which then judges its findings; `CR` and `RF` are always planned when a task writes, `CR` falls back to the final review's minutes), `code_review_model`, `code_review_effort` (of `CR` only; else the final review's), `review_from` (a commit or branch where the whole change began: `CR` and `RF` read from there to HEAD, for example `main` to review every task of a branch; default is where this run began). `CR` goes first to a vendor with its own review command (codex, claude); any other vendor (agy, gemini, opencode, cursor, ...) reads the whole change as a manual review, and the table says so.

When the user asks the chatting agent to split the tasks, it writes `<topic>/schedule.json`: rounds of task ids for each letter; the script checks them and shows the minutes.

To change tasks later, edit this file and run the orchestrator. A task that already ran keeps its work and files: add a new task instead.

## Ripple scan (every task writing the project)
Before fixing `writes` find what breaks: consumers of every changed function, type, table, endpoint, key or contract; generated artifacts; tests and fixtures of changed behaviour; guard checks (types, lint, schema, architecture); ordering that leaves a commit red.

A worker may apply only these without stopping, only in ripple-list files, reported under "Ripple edits": (1) propagate where compiler or validator flags; (2) update a test to assert the intentionally changed behaviour (never delete, skip or weaken); (3) regenerate an artifact with the project's command; (4) satisfy an enforced guard rule.

**Always stop and ask first:** irreversible, destructive or real-data work (dropping or rewriting data, editing a shipped migration, backfill, changing an externally consumed contract, deleting a resource, production). Ask for a backup or dry run.

## Brief (`<topic>/<task>/brief.md`)
Shape: [templates/brief.md](templates/brief.md). The script adds the user's recorded orders, the checklist and, after a failure, the handoff. A worker sees nothing else: no project rules, skills or chat.
- At most 1000 lines; the script sends a longer one back.
- One output with a fixed schema, readable and writable paths, stop condition, small batches. Copy exact test names, signatures, commands.
- Writing, spec, plan, design, mockup: reader or user, goal, required content, format, length, language, sources and style.
- Reviewer: what changed and the acceptance criteria. A built-in vendor review does not receive the brief.
- Read-only: no result file; the reply is the result.
- Never write only "use the TDD skill" or "follow the project rules": deliver them ([skill-delivery.md](skill-delivery.md)).

## Unknown vendor
Copy [templates/vendor.json](templates/vendor.json) into `<settings folder>/vendors.json` under its name; fill every field from the CLI's `--help` or official docs, never from memory; show the user. Then `orchestrate.py user scan`; probing decides what it can do.
