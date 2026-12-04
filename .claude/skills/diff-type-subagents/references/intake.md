# Who does it, intake, standing consents

## Who does this step (before every producing step)
1. Name the kind: `code`, `docs`, `writing`, `spec`, `plan`, `design`, `mockup`, `research` ([work-types.md](work-types.md) table). Several kinds = several steps: write a plan.
2. Topic folder `<handoff root>/YYYY-MM-DD-<topic>/`. The root must be git-ignored, else ask the user to add it.
3. `dta.py ask --topic <folder> --work <kind> --title "<step>"` (`--weight`, `--task <id>`), or with `plan.json`: `dta.py ask --topic <folder>` (all kinds at once).
4. Paste the table; ask its choices (max 4 in a question tool) and whether the answer covers every step of that kind or only this one. **End your turn.**
5. `dta.py decide ... --quote "<their words>"` ("delegate all as recommended": `--work all --by delegate`; a named model: `--model cli:model`). Follow its `NEXT:`.

| They chose | Then |
|---|---|
| delegate | stage 1, then a plan, even for one task |
| self | `decide` asks about another vendor's review (recommended). Yes: plan with a `"by": "self"` task and its review task. No, in their words: `--no-review`, do the step, say it is unreviewed |
| compare | two tasks with the same `"variant_of"`, one model each in row 0; after both reviews show both, ask, `dta.py prefer --work <kind> --model <winner> --quote "..."`, publish the winner, `publish --keep` the other |

Nothing tested here yet (the table says so): offer "you do it", or set up vendors first.

## Intake
**Once per topic**, only what files, the typed command or a standing consent do not answer. Vendors and models belong to stage 1.

| # | Question | Default | Can be remembered |
|---|---|---|---|
| 1 | Delegate from the start, or only at execution? (only if the command was typed at the first step of a workflow) | only at execution | no |
| 2 | Independent final review of the whole change (task `reviews: "branch"`)? | yes | yes |
| 3 | Pre-approve the four ripple classes (gate2-plan.md)? Only if a task writes the project | the four classes | yes (kinds only; files stay per task) |
| 4 | Only if no workflow gave a base: use the checked-out branch, or will you check out another? You never switch branches. On the default branch another is required unless the user explicitly agrees | **none: answer in words** | no |

"Accept the defaults" answers all but 4 and stores no consent. A default is never permission to run a worker, spend quota, create a branch or choose where workers write. Parallelism is not asked here (A to D after the first table). Answers go in `## Intake` of `assignments.md`, in their words; a resumed topic asks only what is unanswered.

## Standing consents
`## Standing consents` table of `policy.md` in the settings folder (copy `references/templates/policy.md` there first, show a diff). Written only after "yes and remember" in words; a row covers exactly what it names. A remembered probe consent names vendors at their versions: another version is asked again. "forget <name>" removes a row after a diff. No row = no consent.
