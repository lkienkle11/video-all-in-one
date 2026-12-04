# Allocation: which worker gets which task

Same inputs, same result. `dta.py ask` applies steps 2, 5, 6; its recommendation is row 0 unless step 3 or the user says otherwise. Facts come from `machine.py report`; limits (forbidden models, effort ceiling, spread, quota) from `policy.md` in the settings folder, else [templates/policy.md](templates/policy.md) defaults.

## Weight: Small < Medium < Heavy < Very heavy
Files in allowed paths: up to 2 Small, 3 to 8 Medium, more Heavy; read-only without files Small. No exact steps in plan: +1. Failed once: +1. Data, security or public contract: at least Heavy. Needs a design decision the plan lacks, or failed twice: Very heavy, say why. A review takes the weight of the reviewed task; the final review that of the heaviest writer.

## Steps
1. **Mechanical?** A command or script fully does it: do that, no worker.
2. **Filter** (enforced): usable and confirmed, with proven abilities. code: read+write+run; docs: write; writing, spec, plan, design, mockup: write + read outside its folder; research: read (deep: +web); review: read (+ read outside for drafts).
3. **Your filters:** not forbidden by policy; session visible to the user; quota below 20%: only small read-only work.
4. **Independence:** reviewer from another vendor than the writer. None eligible: same vendor, another session, `"independence": "low"`, tell the user.
5. **Rank** among tier ≥ weight (none: stop and ask; their words in `tier_quote`; never downgrade silently): user's stated preference for the kind (`dta.py prefer`) → review record (2+ results: ≥70% passed first time ahead, under 50% behind) → tier closest to weight → more first-time passes.
6. **Tie-break:** same files as an assigned task → same vendor (unless spread `require`) → fewer tasks this run → more quota → `report` order.
7. **Effort** (within model list and ceiling): Small low, Medium medium, Heavy high, Very heavy xhigh; nearest existing; `-` if none.

## What you may say about a pick
Only proven abilities, tier, review record, user preference; with no record say it rests on ability and tier. Vendor is not a quality claim: the doer may be any vendor (also yours, if allowed), the **reviewer** another. `dta.py review` records first pass / passed after correction / rejected per kind of work.

## Chain
| slot | role | rule |
|---|---|---|
| s0 | primary | winner of the steps |
| s1 | `sibling` | same vendor, **another model** (another effort is not enough), tier ≥ weight |
| s2 | `cross` | another vendor, lowest tier ≥ weight |
| s3 | `cross` | optional second one |

When each is used: [recover.md](recover.md). `"by": "self"` has no chain. A role nobody fits: omit and write `no_sibling_reason` / `no_cross_reason`; never lower the tier to fill it. The chain ends in "ask the user".

## Pilot
`(pilot)` = this model, effort and kind never passed review on this vendor version: review closely; the script refuses further such tasks until it passes (recorded automatically).

## Record
`## Allocation record` in `assignments.md`: per task weight and signals, chosen row, deciding step, dropped rows and why; the same reason, short, in `why`.
