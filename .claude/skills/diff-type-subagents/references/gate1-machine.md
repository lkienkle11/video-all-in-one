# Stage 1: vendors, models and abilities

**Every new delegation** (new topic) asks again: vendors, then models. Last choices are ⭐; models already tested on the same version are not probed or confirmed again. `render` refuses a new topic until this happened.

`M` = `python3 <skill>/scripts/machine.py`. Follow its `ASK:` / `NEXT:` lines. Never type model lists, abilities or flags from memory.

```text
[ ] 0 host (optional)  [ ] 1 scan  [ ] 2 user picks vendors  [ ] 3 list models  [ ] 4 user picks models
[ ] 5 probe (consent)  [ ] 6 report, user edits, confirm with tiers
```

0. **Yourself and your subagents.** If the chatting agent may do steps or start subagents: `M host --name "<your model>" --family <your vendor>`, plus `--model <name>` per subagent model your host really offers. Use the adapter's family name (`openai`, `anthropic`, `google`) so "another vendor reviews" is judged right.
1. **Scan:** `M scan --lang vi|en` (the user's language). Installed, version, login per known vendor; costs no quota. Not logged in = cannot be picked: give the user the printed login command; they log in themselves; scan again.
2. **Vendors, picked first.** Paste the table, ask as it says, then `M vendors --pick a,b --quote "<their words>"` (saved as next ⭐).
3. **Models:** `M models` (`--all` includes hidden ones). **Paste the tables; no question box.** Add your advice (code, docs, research, review). ⭐ = tested or picked before. **Do not ask about effort** (stage 2). A list is not proof: some CLIs list when signed out or list retired models. No list command: aliases shown; the user may type any name.
4. **Selection:** `M select --pick 1,3,beta:some-model --quote "<their words>"` (later: `--add`).
5. **Probe.** State the cost (per model 2 short calls, 3 with a web check), get consent, `M probe --quote "<their words>"`. In empty temp folders it proves read (also outside the folder), write, run by random token or file hash, never by claim or exit code.
   Web (needed for deep research): open an official docs page yourself, add `--web-url <url> --web-question "<q>" --web-expect "<answer, not contained in url or question>"` (`--retest` for tested models).
   Host models: `M host-probe --model <m>` prints a prompt; give it to one subagent, save its reply, rerun with `--reply-file`.
6. **Report:** `M report`, paste. Propose a tier per model (Small, Medium, Heavy, Very heavy) with a reason; ask: **change, add or swap any model?** (add: `select --add`, `probe`, `report`). Then `M confirm --tier cli:model=Heavy ... --quote "<their words>"`.

| Probe result | Meaning | Later |
|---|---|---|
| usable | read or write proven | cached |
| unsupported | vendor refuses the model (retired, unknown, not in plan) | dropped, not asked again |
| unknown | 429, quota, 5xx, timeout | probed again next time |
| auth | login refused | user logs in, probe again |
| unusable | answered, proved nothing | ask the user |

| Proven | Type (enforced at render) | May do |
|---|---|---|
| read + write + run | FULL | code, docs, research, review |
| read + write | DOCS | docs, research, review |
| read only | READ ONLY (vi: CHỈ ĐỌC) | research, review |
| plus web | +web | deep research |

## Saved settings and re-testing
In `DTA_HOME` if set, else `~/.claude/diff-type-subagents/`, else `~/.diff-type-subagents/` (`~` = `%USERPROFILE%` on Windows): `machine.json` (scan, picks, tested models), `recommend.json` (last choices, language), `projects.json` (granted flags), `vendors.json` (extra flags, extra vendors). An older `models.md` there is read as suggestions only.

| Event | Effect |
|---|---|
| new session | `dta.py step` checks version and login only; no model calls |
| new delegation | vendor and model questions again; only new or changed ones probed |
| vendor version changed | all tested models of that vendor are `stale`: probe all again |
| new vendor or model | only the new ones are probed |
| vendor refuses a model during a task | remembered as unsupported |
| `... setup` | `dta.py reset-check`, then `M setup` (old files renamed `.bak-*`) |
| hostname differs | `scan` refuses: ask `setup` or `scan --keep-host` |

## Special flags
Needed vendor flags (web search, tool pre-approval...) are in `scripts/vendors.json`; `M command --cli c --model m --mode write` shows the exact command.
- **Ordinary flag** (found in `--help` or official docs): `M flag --cli c [--model m] --add=<flag> --note "<source>"`, probe again.
- **Safety-bypass flag** (skips approvals, sandbox or folder trust): banned. Only if the model cannot do the job without it, and the user asks or agrees after you state plainly what it removes and that safer permissions were tried: `M grant --cli c --flag=<flag> --quote "<their sentence>" --project <repo>` (`--for write` default, `read`, `all`), then `M probe --project <repo> --quote "..."`. Stored on this machine for **that repository only**, overrides the ban there, shown in every assignment table; changing it needs approval again. `M grants`; `M revoke --cli c`.

## Unknown vendor
Copy `references/templates/vendor.json` into `<settings folder>/vendors.json` under its name; fill every field from the CLI's `--help` or official docs, never from memory; show the user. Then `scan`; probing decides what it can do.
