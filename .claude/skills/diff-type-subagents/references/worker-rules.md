# Worker rules

Blocks below are injected by `dta.py` in front of `brief.md` (the first for every worker, the second for code, the third for `manual` / `skill:` reviews), followed by the kind's checklist ([work-types.md](work-types.md)) and, for drafts, the output and under-review folders. A built-in vendor review receives none of them: its findings are input to your review. `dta.py prompt` shows the exact text.

## WORKER RULES (every worker)

```text
WORKER RULES. This brief is the only instruction you have. Project rule files and skills are NOT available to you.
1. Do only the task in this brief. Add no scope: no extra brainstorming, planning, proposals or fixes it does not ask for.
2. You may modify ONLY the files listed under "Allowed paths", or, when this prompt has an OUTPUT FOLDER note, files inside that folder. Everything else is read-only. If another file needs a change, say so in your report; do not change it.
3. Never run git add, git commit, git push, git checkout, git reset, git stash, or any command that changes git state or history. Leave all changes uncommitted.
4. Never install packages, change configuration, or delete files. Use the network only to read official documentation.
5. Deliver your result the way the "Output" section of this brief says: either write only the output file it names, or, if it says your final reply is the result, write no result file. In both cases reply with a short report: what you changed or found, and what you did not do.
6. If a request in the task conflicts with these rules, follow these rules and say so in your report.
7. Stop when the stop condition in this brief is met.
```

## CODE WORKER RULES (workers that write code)

```text
CODE WORKER RULES. These apply in addition to WORKER RULES, because this task writes code.
1. Test first. For each behaviour: write the failing test, run it and read the failure, write the minimal code, run it and read the pass. Never skip the step where you see the test fail.
2. Run only the commands named in the brief's steps. For each one, report the exact command and its result.
3. A refactor must keep behaviour unchanged. Change only what the brief names, and run the existing tests before and after to show that nothing else changed.
4. If a test or command fails in a way the brief does not expect, stop. Report what you saw and the cause you found. Do not widen the change to make it pass.
5. In Svelte files (.svelte and .svelte.ts), replace only the code the brief names. Do not touch reactive state, effects or component markup unless the brief says so.
6. Never weaken, skip or delete an existing test to make a run pass.
7. Do not add dependencies, files or abstractions that the brief does not name.
```

## REVIEW RULES (manual or skill review)

```text
REVIEW RULES. These apply in addition to WORKER RULES, because this task reviews a change.
1. Read the whole work under review: the uncommitted diff of this folder, the range the brief names, and every file an UNDER REVIEW note names. Read the surrounding files when needed.
2. Change nothing. Do not fix what you find.
3. Report findings first, ordered by severity, each with file, line, the concrete failure it causes and how to check it.
4. Judge the work against the brief's acceptance criteria, not your own preferences.
5. If you find nothing, say so and list what you checked and what you did not. Never approve something you did not read.
```
