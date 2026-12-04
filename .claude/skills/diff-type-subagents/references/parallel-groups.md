# Parallel groups and scheduling

Mechanical: same task list, same result. A missing fact is asked or marked `[Unverified]`, never guessed. Parallelism never depends on vendor.

## Run strategy (user picks after seeing the table)
| Pick | `strategy` | Overlaps | Git |
|---|---|---|---|
| A | `sequential` | nothing | none |
| B | `parallel` | read-only tasks and drafts; a project writer runs alone | none |
| C | `worktree` | different workspaces; one at a time inside each | worktree + branch per workspace |
| D | `worktree-parallel` | anything without an edge; parallel writers each get a task worktree | workspace + task worktrees |

Drafts write their own `out/`: under B–D they run beside anything without an edge, never need a worktree, never form a workspace. No code or docs task: only A and B. The table, round diagram and overlap list are printed by the script.

## Inputs per task, in plan order
Files written (plan + ripple), files read (incl. by its checks), produced and consumed items (name, signature, heading, table, column, or content such as a result file), ordering constraints, read-only?, irreversible?

## Edges (unit = file)
| Edge | Condition | Direction |
|---|---|---|
| a write-write | same file or generated artifact | earlier listed first |
| b write-read | one writes what the other reads | earlier listed first |
| c dependency | consumes what the other produces. HARD (content created by the run): producer first for every part. SOFT (name or shape fixed in the plan's Interfaces): ignored for a part writing only its own files; applies to integration parts and checks | producer first |
| d ordering | ripple scan: would redden a check or break a consumer | as the scan says |
| e shared | same irreversible resource, or a guard that cannot run twice (read-only too) | earlier listed first |
| f folder | a read-only run without own folder and an active writer in it (at planning it counts as having one unless setup cannot give one) | writers first |

Read-only tasks use only b, c, e, f.

## Computed by the script (do not redo)
- **Workspace** `w1`...: code and docs tasks connected by `depends_on`, also through a draft between them; a draft depending on code is told which workspace folder holds it. Research with no code before it reads the project folder: no worktree, does not merge the groups depending on it. A task review stays with its task; the final review belongs to none.
- **Round:** earliest after all dependencies, within `parallel_limit`, at most `per_model_limit` runs of one model (429 protection), within the strategy. Dependents also wait for the review.
- **Folder** (C, D): writers of one workspace sharing a round get task worktrees; a read-only run beside writers a detached copy; a group writing nothing reads the base; else the workspace folder.

## Limits
`parallel_limit` (default 3) counts all active runs. Quota 5% to 20% left: set 1; below 5%: start none. Writers need separate folders; a branch alone is not a folder.

## Split evaluation (per workspace)
Own-file part of X = files X writes that no earlier task writes; integration part = its other written files. Candidate = both non-empty. Split all candidates at once (own part first, integration after, with an edge; parts inherit every read and HARD dependency, SOFT only the integration part); recount groups. Fewer: report `split recommended: <with> groups against <without>`, else `split not recommended`. A split is a proposal the user approves, with its own rows, paths and reviews.

## Record
`## Parallel groups` in `assignments.md`: one line per forcing pair (`T3 after T2: (a) both write X`) and the split line; same order in each `depends_on`.
