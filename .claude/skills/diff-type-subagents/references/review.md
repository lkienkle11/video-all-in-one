# Reviewing finished work

The script has already checked what changed against the allowed paths. Reviewer findings are leads, not facts.

## Your review of one task
- Verify each finding. Code: read the diff, run the verification commands yourself and read the output. Other work: read every output file against brief and checklist; open cited sources; disputed external facts: newest official page.
- Look closer at pilots and weaker fallbacks.
- Delivered skills: check the proof ([skill-delivery.md](skill-delivery.md) section 3). A failed proof makes the run invalid: say so and ask.
- Result: `passed`; `correction` (write the fix into `brief.md` first; same model again); `failed` (next model of another vendor).
- `design`, `mockup`: the user judges. No model here is proven to see a rendered image: say what nobody checked.

## Final review
The `branch` review looked at the whole change. Also use your host's own review mechanism, read-only (never one that applies fixes or posts comments); none: say so. Verify the findings. Critical and Important become a new task (failing test first); record the rest as deferred. Never say the work is reviewed before this is done.

## After a violation
Show exactly what happened. Undo only what is out of bounds, and only after the user agrees. Writes to git-ignored paths are not seen.
