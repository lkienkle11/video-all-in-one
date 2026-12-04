# Policy (the user's own limits; optional)

Copy to the settings folder as `policy.md` only when the user wants to change a default or remember something; show a diff before every write. Without this file the defaults below apply. Vendors, models, capabilities and tiers are not kept here: `machine.py` records them. `[Proposed]` = a default the user may change.

| Item | Value |
|---|---|
| Forbidden as worker | (none stated: which vendors, models or effort levels may never be a worker) |
| Own model family as worker | (ask the first time) |
| Effort ceiling | [Proposed] below the highest effort level of each CLI, unless the user asks |
| Spread between vendors | [Proposed] prefer (prefer, require, off) |
| Quota thresholds | [Proposed] 20% or more normal; 5% to 20% only small preparation; below 5% start nothing |
| Parallel limit / runs of one model | [Proposed] 3 / 2 (copied to `parallel_limit`, `per_model_limit` in plan.json) |
| Time budget in minutes, Est / Max | [Proposed] Small 5/15, Medium 10/20, Heavy 20/40, Very heavy 35/60 (changes go to `time_budget` in plan.json) |
| Command prefix | (none: a prefix for commands you run and read; never part of a worker command) |
| Handoff root | [Proposed] `.superpowers/diff-agents/` (must be ignored by git) |

## Skill source roots

Where skills are looked up by name (`references/skill-delivery.md` section 1). Order is precedence. Project-relative or `~/` patterns only. A row is added after you checked the folder and the user confirmed.

| Path pattern | Scope | Agents that scan it | Status | Date |
|---|---|---|---|---|

## Standing consents

Added only after "yes and remember" in words, with a diff. No row means no consent. "forget <consent>" removes a row.

| Consent | Covers | Granted | Scope |
|---|---|---|---|
