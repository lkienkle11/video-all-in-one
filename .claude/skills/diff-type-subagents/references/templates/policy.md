# Notes for the agent (optional)

Forbidden models, banned effort, spread and parallel limit are NOT here: they are in `policy.json`, which the scripts read.

Copy to the settings folder as `policy.md` only when the user wants to change a default or remember something; show a diff before every write. Without this file the defaults below apply. Vendors, models, capabilities and tiers are not kept here: `machine.py` records them. `[Proposed]` = a default the user may change.

| Item | Value |
|---|---|
| Own model family as worker | (ask the first time) |
| Quota thresholds | [Proposed] 20% or more normal; 5% to 20% only small preparation; below 5% start nothing |
| Runs of one model at once | [Proposed] 2 (copied to `per_model_limit` in plan.json) |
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
