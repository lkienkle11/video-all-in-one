# Kinds of work and how each is reviewed

`dta.py` copies the kind's checklist (below) into writer and reviewer prompts; do not paste it.

| work | Writer writes | Needs | Review | User must see it |
|---|---|---|---|---|
| `code` | project (allowed paths; worktree under C/D) | read, write, run | vendor review command, review skill, or manual | no |
| `docs` | project (same) | write | manual or skill | no |
| `writing`, `spec`, `plan` | draft folder `<topic>/<task>/out/`, never a worktree | write, read outside its folder | manual or skill | no |
| `design`, `mockup` | draft folder | write, read outside its folder | manual or skill | **yes**: `passed` needs your words |
| `research` | nothing: the reply is the result | read (+web if deep) | optional | no |

A built-in review reads a git diff: only for code targets without drafts. A draft enters the project only when the user says where, after review, on the user's words. `docs` edits the project's own files; new text for the user to judge first is `writing`. The chatting agent may do any producing kind (the user answers `self`); another vendor still reviews.

## code
```text
REVIEW FOCUS (code): behaviour against the acceptance criteria; bugs and edge cases with a concrete failing input; tests that fail without the change; callers and types the change breaks; security and data loss risks.
```

## docs
```text
REVIEW FOCUS (docs): every command, name, path and claim matches the code or the cited source; nothing required is missing; a reader can follow the steps without guessing.
```

## writing
```text
REVIEW FOCUS (writing): the stated reader and goal; facts and figures that need a source; structure and order; repetition and filler; tone and language consistent with the brief; length within the limit.
```

## spec
```text
REVIEW FOCUS (spec): each requirement testable; contradictions and undefined terms; error, empty and permission cases; scope and non-goals; assumptions not confirmed by the user, listed as open questions.
```

## plan
```text
REVIEW FOCUS (plan): each step has an owner, input, output and a way to verify it; dependencies and order; steps that cannot be undone; risks without a response; anything in the goal that no step delivers.
```

## design
```text
REVIEW FOCUS (design): every requirement and user flow covered; states (empty, loading, error, long text, small screen); consistency with the existing design system; contrast and keyboard access; what you could NOT judge because you saw no rendered image.
```

## mockup
```text
REVIEW FOCUS (mockup): screens and elements the brief asks for; states and small screen layout; labels and sample data realistic; consistency with the existing design system; what you could NOT judge because you saw no rendered image.
```

## research
```text
REVIEW FOCUS (research): each claim has a source that says it; sources current and official where possible; missing counter-evidence; conclusions that go further than the evidence.
```
