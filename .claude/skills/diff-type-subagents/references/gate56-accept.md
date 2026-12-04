# Stage 4: compliance, review, integrate or publish

Per finished run:

```text
[ ] 1 check  [ ] 2 skill proof  [ ] 3 reviewer run  [ ] 4 your review  [ ] 5 record  [ ] 6 integrate or publish
```

## 1. Compliance
`dta.py check --topic <t> --task <id>`: against baseline, head and branch unchanged; read-only runs changed nothing; writers changed only allowed paths; draft steps changed nothing in the project and left only plain files in their folder. Classifies failures, writes `resume.md`. A writing task with exit 0 and no change = failed (`--allow-empty` only if nothing needed changing). Wrong class: `--reason <class>`; overriding one read from the log needs `--evidence`.
`VIOLATION`: stop, show exactly what happened, undo only what is out of bounds and only after the user agrees. No fallback. Writes to git-ignored paths are not seen.

## 2. Skill proof
Every delivered skill (skill-delivery.md section 3). Failure invalidates the run.

## 3. Reviewer run
Launch the task's review task (`step` names it), `check` it. It reviews the uncommitted change in the writer's folder, or the draft folder. Any change after a review (correction) needs review again.

## 4. Your own review
Findings are leads: verify each. Code: read the diff, run the verification commands yourself and read the output. Other work: read every output file against brief and checklist; open cited sources. Disputed external facts: newest official page. Look closer at pilots and weaker fallbacks.

## 5. Record
`dta.py review --topic <t> --task <id> --result passed|correction|failed --note "<what you checked>"`.
- `passed` is refused until the reviewer finished on this version; only the user waives (`--user-says`).
- `design`, `mockup`: show the user the files first; `passed` needs `--user-accepts "<their words>"`. No model here is proven to see a rendered image: say what nobody checked.
- A draft edited after its checked run cannot pass or publish: fix via `correction`.
- `correction`: write the fix into `brief.md`, launch again (same row), review again.
- `failed`: next slot is another vendor.

## 6a. Publish (drafts)
`step` asks once all is accepted: where in the project, or keep as draft. `dta.py publish --topic <t> --task <id> --to <path> --quote "<their words>"` (or `--keep`). Copies, never commits, refuses to overwrite a differing file without `--overwrite` (needs their words).

## 6b. Integrate (C, D; code and docs)
`dta.py integrate --topic <t> --task <id> --message "<by project commit rules>"`: stages allowed paths only, commits in the task's worktree, merges a task worktree into its workspace (no AI attribution). Conflict: aborted and reported; ask. Then heavy checks (build, full tests) in the workspace folder, one workspace at a time; failure stops that workspace; ask. A or B: no commits; the change stays uncommitted.

## Final review (before offering any merge)
1. The `branch` review task: all workspaces together (A, B: working tree) plus every draft (with drafts: manual with each checklist).
2. Your host's own review mechanism, read-only (never one that applies fixes or posts comments), effort by size and risk. None: say so.
3. Verify findings; fix Critical and Important, failing test first, via a new approved task; record the rest as deferred.
Record mechanism, model, effort, result under `## Final review` in `assignments.md`. Never say the work is reviewed before that.

Then wrap-up: [workspaces.md](workspaces.md).
