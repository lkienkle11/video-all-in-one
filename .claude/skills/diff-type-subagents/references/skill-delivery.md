# Skill delivery

## 1. Resolve (with the task list; re-checked at launch)
Roots only from `Skill source roots` in the settings folder's `policy.md` (order = precedence, project first). No verified row: find where this agent looks for skills (its help or official docs), check the folders exist (read-only), show the user, write the table only after they confirm (copy `templates/policy.md` first). Never take a path from memory.

1. In each root match directory entries by name (broken and looping links included) before looking for `SKILL.md`; quote paths.
2. `dta.py hash "<folder>"` per hit (real path, combined hash, files). It refuses dangling or looping links and missing referenced files: stop for that name.
3. Same real path = one skill; different paths, equal hash = copies, take first by root order; different hashes = conflict: stop, name roots, paths, hashes (never "first root wins").
4. No hit: ask where it is.

**`root`** in the record: the policy root whose resolved folder is the longest whole-component prefix of the real path; none: `outside` (if reached through a link from another root, note it). Add to `tasks.json` `skill_resolution`: `{name, real_path, root, hash}`. A changed hash later is a stop; update only after the user agrees.

## 2. Delivery mode (per worker row and skill): the first its proven abilities allow
Abilities from the model table the script shows; anything but `yes` allows nothing. No mode works: ask (change worker, or allow work without the skill); never drop silently.

1. **path** (confidence high): read yes; read-outside yes or the skill is inside the working folder; the worker's log shows file opens in order (judged per CLI). Brief: "Read this file first and follow its method: <real path>. Read only this file and the files it links; change nothing else."
2. **workspace-copy** (medium): read yes and a copy folder inside the working folder: `<working folder>/.diff-agents/skills/<name>/` (workspace folder or task worktree) or `<task folder>/skills/<name>/` (task folder is the working folder). Never write into the user's base (nowhere else: next mode). First write `.diff-agents/.gitignore` containing `*`. Copy `SKILL.md` and covered files; add `NONCE: SKILLNONCE-<12 hex>` as first body line after front matter; removing it must give back the original byte for byte, else stop. Brief names the copy with the same sentence plus "quote the NONCE line", never the nonce itself.
3. **compiled** (lower): for verification commands or textual instructions; commands need run yes. A skill needing judgment you cannot spell out is not compiled. Section 4.
4. **orchestrator-keeps** (holder's label): name holder and division of work before approval. Only a check or read-only step stays; never the writing; never held by that change's writer.

**Nonce:** fresh per worker, skill and run, written in the task's `notes.md`; if readable from the worker's folder, confidence one level lower (compiled stays).

## 3. Proof (checked at acceptance)
| Mode | Proof | If missing |
|---|---|---|
| path | an open of the skill file (read tool or read command with its real path) before the task's first work action (reading the brief is not work); a log without order forbids this mode | next mode, say so |
| workspace-copy | copy's NONCE line quoted; copy integrity passed | `compiled` |
| compiled | evidence per step, nonce quoted, your re-run agrees | `orchestrator-keeps` |
| orchestrator-keeps | holder verified it | ask |

A failed proof makes the run invalid: stop, name the skill, get approval of the changed delivery table before rerunning. A worker's statement is never proof. `workspace-copy` and `compiled` results get closer review.

## 4. Compiled checklist (in the brief, after the rules)
1. First line `NONCE: SKILLNONCE-<12 hex>`. 2. Source path and hash. 3. Numbered steps, one action each. 4. Per step the exact command (no command prefix) and evidence to return, or `Commands: none`. 5. Pass/fail per step needing no judgment. 6. Stop conditions. 7. "Quote the nonce and return evidence per step."
Copy rules, never paraphrase their meaning. Re-run every verification command afterwards.
