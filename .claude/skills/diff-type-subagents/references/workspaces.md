# Worktrees, merging, cleanup

Only strategies C and D create anything, only for code and docs tasks (never drafts or research). The script does all git work; never create, merge or delete worktrees or branches by hand. A, B: writers run one at a time in the base; writing on the default branch needs the user's explicit yes; the base must be clean before the first write, else ask.

## Names (under `<handoff root>/worktrees/<topic>/`)
| Thing | Folder | Branch | Cut from |
|---|---|---|---|
| workspace (C, D) | `<w>/` | `diff-agents/<topic>/<w>` | base branch |
| task worktree (D) | `<w>--<task>/` | `diff-agents/<topic>/<w>--<task>` | workspace branch |
| read-only copy (D) | `<w>--ro-<task>/` | detached | workspace branch |
| final review copy (2+ workspaces) | `final/` | detached | base + all workspace branches merged |

State: `<topic>/workspaces.json`.

## During the run
`launch` creates a worktree when its first task starts (clean base required for a new workspace). Dependencies: only the plan's `setup_command`, once per new worktree; never install on your own. `integrate` commits reviewed work and merges task worktrees. Conflict or failed heavy check: that workspace stops, others continue; ask the user to resolve there or abandon. Never reset, rebase, force, or abort a merge you did not just start.

## Wrap-up (when `step` says so)
1. `dta.py wrapup --topic <t>` changes nothing: lists each worktree and branch, removable or why kept, plus leftover branches. Paste it.
2. Ask one after the other, default **no** to both: merge workspace branches into the base? remove what is removable?
3. Act on their words only:
   - `wrapup --merge --quote "..."`: real merge commits into base; refused on the default branch, a dirty base or unfinished tasks. Heavy checks once after.
   - `wrapup --clean --quote "..."`: removes only what this topic created that is clean, merged and unused (task worktrees, copies, workspaces, their and leftover merged branches), then prunes. Never forces, never `branch -D`, never touches the base.
   - `wrapup --keep w1,w2 --quote "..."`: kept by decision; topic settled.
   - `--abandon` (with `--clean`): also remove clean, merged worktrees of unfinished tasks.
4. Run `wrapup` once more; report what remains.

`dta.py reset-check` blocks `setup` while a run is active or a worktree is neither cleaned nor kept.
