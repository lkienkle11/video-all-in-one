# Stage 2: plan, table, approval

In order; copy into your task list:

```text
[ ] 1 topic folder  [ ] 2 tasks + who does each  [ ] 3 ripple scan  [ ] 4 skills
[ ] 5 edges         [ ] 6 allocate               [ ] 7 reviewers    [ ] 8 delivery table + intake
[ ] 9 plan.json + render -> paste, ask strategy, STOP
[ ] 10 choose -> paste, take changes, STOP       [ ] 11 approve
```

Steps 1 to 8 are read-only analysis you do yourself.

## 1. Topic folder
If a worker does or reviews anything: first this delegation's vendor and model questions (gate1-machine.md steps 1 to 4; probe only new). Folder `<handoff root>/YYYY-MM-DD-<topic>/` (lowercase, digits, hyphens; not `probe` or `worktrees`). `git check-ignore <handoff root>`; not ignored: stop and ask. Topic with unfinished entries: ask whether it is the same one. Approval of a spec or plan is not approval of the assignment.

## 2. Tasks and who does each
Per task: `work` (review tasks: `"kind": "review"`), research deep (web) or running commands, files written and read, what it produces and consumes, irreversible or not, skills the worker must read ("none" with a reason). Then `dta.py ask --topic <folder>` ([intake.md](intake.md)), **stop**, `dta.py decide`. `render` refuses a producing task without the user's answer, or a plan departing from it.

## 3. Ripple scan (every task writing the project)
Before fixing allowed paths find what breaks: consumers of every changed function, type, table, endpoint, key or contract; generated artifacts; tests and fixtures of changed behaviour; guard checks (types, lint, schema, architecture); ordering that leaves a commit red. Allowed paths = plan files + ripple list.

A worker may apply only these without stopping, only in ripple-list files, reported under "Ripple edits": (1) propagate where compiler or validator flags; (2) update a test to assert the intentionally changed behaviour (never delete, skip or weaken); (3) regenerate an artifact with the project's command; (4) satisfy an enforced guard rule.

**Always stop and ask:** irreversible, destructive or real-data work (dropping or rewriting data, editing a shipped migration, backfill, changing an externally consumed contract, deleting a resource, production). Ask for a backup or dry run.

## 4–6. Skills, edges, allocation
- Skills: [skill-delivery.md](skill-delivery.md) section 1 for each. Conflict, missing skill or broken link: stop.
- Edges: [parallel-groups.md](parallel-groups.md); write each into `depends_on`. The script computes rounds and folders.
- Allocate: give each task its `weight` ([allocation.md](allocation.md)); `dta.py split --topic <folder>` writes writer, `sibling`, `cross`, effort and the review tasks. Leave `rows` out.

## 7. Reviewers
Every writing task (any kind, including yours) gets its own review task (`"kind": "review", "reviews": "<task id>"`), and the plan a final one (`"reviews": "branch"`). A reviewer is a row: vendor, model, **effort**, `review_method`:

| review_method | Runs |
|---|---|
| `builtin` (default for code if the vendor has one) | the vendor's own review command (e.g. `codex exec review`, `claude -p "/code-review ..."`) |
| `skill:<name>` | a review skill that CLI has; verify the name exists |
| `manual` (default otherwise) | the model reviews from scratch with the review rules and your brief |

Built-in review reads a code diff, so a target with a draft is `manual` or `skill:<name>`. Reviewer from another vendor than the writer; a read-only model is a fine reviewer. Skipping needs the user's words in `no_review_reason` / `no_final_review_reason`.

## 8. Delivery table and intake
One row per (chain row, skill) (skill-delivery.md). Ask intake.md questions 2 to 4.

## 9. plan.json, render, ask strategy
Write `plan.json` from [templates/plan.json](templates/plan.json) without `rows`, then `dta.py split`. Rows hold only `cli`, `model`, `effort`, `role` (`review_method`); commands, families, tiers, abilities come from the registry. Draft tasks: no `allowed_paths`. `"by": "self"`: no `rows`. A task reading a draft lists it in `depends_on`. A `brief.md` per task folder (gate4-run.md).

`dta.py render --topic <folder>`; fix every refusal. **Paste all output unchanged**; add below ripple lists, split recommendations, unverified facts. **End your turn.**

## 10. Choose
`dta.py choose --topic <folder> --strategy sequential|parallel|worktree|worktree-parallel --quote "<their words>"` (A–D; no code or docs task: only A, B). Choosing C or D is permission to create worktrees and branches under the handoff root, commit reviewed work there and merge task branches into workspace branches: read [workspaces.md](workspaces.md), set `"setup_command"` if new worktrees need one. Paste the new output (unchanged parts are not reprinted). Each change: edit, `render`, paste. **End your turn.**

## 11. Approve
Only after they approve the table they last saw: `dta.py approve --topic <folder> --quote "<their words>"`. Choosing a strategy is not approval unless their words say both.

**After approval**, any change: edit (or `choose`), `render`, show, new words, `approve`. Moving to the slot the script names after a failure is not a change.
