# Recovery: failure, fallback, quota, lost context

## A run failed or was rejected
A **violation is not this**: stop and ask.

```text
[ ] 1 check  [ ] 2 tell the user  [ ] 3 next slot  [ ] 4 launch
```

`dta.py check` classifies, writes `resume.md`, prints the slot (`dta.py next` again); `launch` puts `resume.md` into the successor's prompt. Tell the user task, model, error class, what comes next.

| Failure | Recognised by | Next |
|---|---|---|
| `rate-limit` | 429, limit on one model | sibling, then cross |
| `launch` | dies within 60 s, nothing changed | sibling, then cross |
| `model` | unknown, retired, not allowed | sibling, then cross; remembered unsupported |
| `server` | 5xx, overloaded | **same row** once after 2 min, then cross |
| `timeout` | stopped at Max | **same vendor and model** continues, max 2 times, then ask |
| `quota` | account limit | cross (siblings share it) |
| `auth` | not logged in | cross; tell the user to log in |
| `error` | anything else | same row once, then cross |
| rejected review | you rejected | cross |
| `correction` | small fix | same row |

Plan `"server_route": {"<family>": "sibling"}` changes the server rule (approve again).
**Own step (`self`):** no chain; ask the user: retry or delegate (plan change).
**No slot printed:** stop, report, ask; only the user's words allow `launch --slot N --user-says "<words>"`; a model outside the chain is a plan change. Never take the task over, restart from zero or lower a tier silently. Review weaker fallbacks closer; for high-value work say waiting may be better.

## Quota
Seen from the failed run. 20%+ normal; 5% to 20% only small preparation, one at a time, re-verified; below 5% start nothing, leave it to the user.

## Lost context or unsure
Run `dta.py step`; read the topic's `assignments.md` (Status, Next step) and ledgers. A decision found only in memory or a summary: ask. A topic without `plan.json` (older skill): rebuild it, get approval again.

## Stopping
All is in the topic folder; the user starts a new session with any agent.
