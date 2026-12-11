# DTA Orchestrator Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One script, `scripts/orchestrate.py`, conducts the whole diff-type-subagents sequence, so the agent never chooses a step, strategy, time limit or dependency.

**Architecture:** New small modules (`timing`, `graph`, `store`, `blocks`, `orchestrate`, `ci`) sit on top of `dta.py` and `machine.py`. The orchestrator imports them and calls their functions in process, captures their printed text, and prints exactly one block. `dta.py` changes only where the behaviour itself changes (time, continuation, dependencies, direct-call refusal).

**Tech Stack:** Python 3 standard library, git, `gh` (CI only), `unittest`.

**Spec:** `docs/superpowers/specs/2026-12-11-dta-orchestrator-design.md`

All paths below are relative to `.claude/skills/diff-type-subagents/` unless they start with `docs/`.

## Global Constraints

- Python standard library and git only. No new dependency, no daemon, no hook added to user settings.
- One time number per task: estimate, **5 to 65 minutes**; defaults **Small 10, Medium 20, Heavy 30, Very heavy 40**. No `Max`.
- Handoff time = estimate − 1 minute. Continuation limit = **3/4** of the previous run, rounded half up, floor **5**; after **2** continuations ask the user.
- Script output, stored questions and data are English. Each block names the user's saved language for the agent to speak.
- Process-mode and strategy questions carry **no recommendation and no preselection**.
- CI: one clock per stage, started with the run, waiting for a machine included.
- No test calls a real model or the network.
- Do not copy the change to other repositories. Do not touch the Rust app.
- Commits: `type(scope): description`, body with **Scope / What did / Reviewed / Tested**, no AI attribution lines.
- Test command (from repo root): `python3 -m unittest discover -s .claude/skills/diff-type-subagents/scripts/tests`

## Review Focus

1. A topic written in the old format (`time_limit_min`, `time_budget`, old approval line) must not crash: it goes back to draft and is approved again. (Task 1)
2. A worker that writes no handoff, or a broken one, still gets a continuation, from a handoff the script builds and labels as built. (Task 2)
3. `answer` with no pending question, or with a choice that is not offered, changes nothing and is refused. (Task 6)
4. Two tasks that each read what the other writes get one edge (earlier listed first), never a cycle. (Task 3)
5. `gh` missing, signed out, or an unknown run id: say it cannot watch; never report a result. (Task 10)

## One ruling for the owner to confirm

Modes 2 and 3 say "no questions while tasks run". A **rule violation** (a worker wrote outside its paths, or committed) and a **design or mockup the user judges** will still be asked: deciding them would break the skill's never-bend rules. A failure with no next slot is decided by the agent in modes 2 and 3 and listed at the end.

---

### Task 1: One time number per task

**Files:**
- Create: `scripts/timing.py`, `scripts/tests/__init__.py`, `scripts/tests/helpers.py`, `scripts/tests/fake_cli.py`, `scripts/tests/test_timing.py`
- Modify: `scripts/dta.py` (`TIME_BUDGET`, `budget`, `totals`, `derive`, `main_rows`, `TEXT` headings, `board`, `register`, `cmd_next`, `next_obligation`)

**Interfaces — Produces:**
- `timing.DEFAULTS = {"Small": 10, "Medium": 20, "Heavy": 30, "Very heavy": 40}`; `timing.LOW = 5`; `timing.HIGH = 65`
- `timing.estimate(task: dict) -> int` (`task["estimate_min"]` or the default of `task["weight"]`; `Refused` outside 5–65)
- `timing.minute_s() -> float` (60, or the smaller value of env `DTA_MINUTE_S`)
- `dta.budget(plan, task) -> int`; `derive()[id]` has `"est"` and no `"max"`; ledger entries have `limit_min == estimate_min`
- `helpers.Project` (context manager): temp git repo with `.superpowers/` ignored, `DTA_HOME` with a fake vendor `fake` and `fake2` (two families) pointing at `fake_cli.py`, models usable and confirmed; `.topic(name, plan: dict) -> Path`; `.run(script, *args) -> subprocess.CompletedProcess`
- `fake_cli.py`: answers `--version` and the login check; otherwise does what a `FAKE:` line in its prompt says: `write <path>`, `sleep <seconds>`, `print <text>`, `exit <code>`

- [ ] **Step 1: Failing tests**

```python
class Estimate(unittest.TestCase):
    def test_defaults_by_weight(self):
        for weight, minutes in {"Small": 10, "Medium": 20, "Heavy": 30, "Very heavy": 40}.items():
            self.assertEqual(timing.estimate({"weight": weight}), minutes)

    def test_limits(self):
        self.assertEqual(timing.estimate({"weight": "Small", "estimate_min": 65}), 65)
        for bad in (4, 66):
            with self.assertRaises(machine.Refused):
                timing.estimate({"id": "T1", "weight": "Small", "estimate_min": bad})

class Ledger(unittest.TestCase):
    def test_launch_uses_the_estimate_as_its_limit(self):
        with helpers.Project() as p:
            topic = p.approved_topic(estimate_min=7)
            p.run("dta.py", "launch", "--topic", topic, "--task", "T1")
            run = json.loads((topic / "T1/ledger.json").read_text())["runs"][-1]
            self.assertEqual((run["estimate_min"], run["limit_min"]), (7, 7))

    def test_old_plan_with_time_limit_goes_back_to_draft(self):
        with helpers.Project() as p:
            topic = p.old_format_topic()            # has time_budget and time_limit_min, old approval
            done = p.run("dta.py", "board", "--topic", topic)
            self.assertNotIn("Traceback", done.stderr)
            self.assertNotEqual(dta.approval_state(topic), "approved")
```

- [ ] **Step 2:** Run the test command. Expected: FAIL (`No module named 'timing'`).
- [ ] **Step 3:** Write `timing.py` and the helpers; replace `TIME_BUDGET` use with `timing`. `approval_state` returns `"changed"` when the raw plan holds `time_budget` or any `time_limit_min`; `load_plan` ignores those keys. Table headings show `Min` instead of `Est / Max`.
- [ ] **Step 4:** Run the test command. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): use one estimate as the time limit of a task`.

### Task 2: Handoff and continuation

**Files:**
- Modify: `scripts/timing.py`, `scripts/dta.py` (`compose`, `register`, `route`, `cmd_check`, `write_resume`), `references/worker-rules.md`
- Test: `scripts/tests/test_handoff.py`

**Interfaces — Produces:**
- `timing.next_limit(previous: int) -> int`; ratio and floor read from `timing.json` in the settings folder (`{"continuation_ratio": 0.75, "continuation_floor_min": 5}` when absent)
- `timing.deadline_block(estimate: int, started: str) -> str`: start time, handoff time, and the format: lines `HANDOFF-BEGIN`, `Done:`, `In progress:`, `Not done:`, `Next step:`, `Files:`, `HANDOFF-END`, written in the final reply
- `timing.parse_handoff(text: str) -> dict | None` (keys `done, in_progress, not_done, next_step, files`)
- `<task>/handoff.md`; ledger `reason` value `"handoff"`, treated by `route` like `"timeout"`

- [ ] **Step 1: Failing tests**

```python
class Continuation(unittest.TestCase):
    def test_three_quarters_with_floor(self):
        self.assertEqual([timing.next_limit(n) for n in (20, 15, 6, 5)], [15, 11, 5, 5])

    def test_handoff_with_work_left_continues_on_same_row(self):
        # worker exits 0 and reports "Not done: tests"
        self.assertEqual(run["reason"], "handoff")
        slot, why = dta.route(plan, topic, task, runs)
        self.assertEqual(slot, 0)
        # the next launch
        self.assertEqual(next_run["limit_min"], 15)          # previous 20
        self.assertIn("Not done: tests", prompt_text)

    def test_no_handoff_gets_a_built_one(self):
        # worker sleeps past its limit with DTA_MINUTE_S=0.05
        text = (topic / "T1/handoff.md").read_text()
        self.assertIn("built by the script", text)
        self.assertIn("src/a.txt", text)                     # from the changed files

    def test_third_stop_asks(self):
        slot, why = dta.route(plan, topic, task, three_stopped_runs)
        self.assertIsNone(slot)
        self.assertIn("ask the user", why)

    def test_prompt_names_the_handoff_time(self):
        self.assertIn("hand off after 19 minutes", prompt_text)   # estimate 20
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** `compose` appends `deadline_block`; `register` sets `limit_min` to `next_limit(previous limit)` when the previous run ended with `timeout`, `stuck` or `handoff`; `cmd_check` writes `handoff.md` (parsed from `run.log`, else built from changed files and the last 20 log lines) and sets reason `handoff` when `not_done` is not empty/"none". `RESUME_MAX` stays 2.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): hand off before the limit and continue with 3/4 of it`.

### Task 3: The script computes the plan from the task list

**Files:**
- Create: `scripts/graph.py`, `scripts/tests/test_graph.py`

**Interfaces — Consumes:** `timing.estimate`, `dta.path_allowed`, `steps.WORK`.
**Produces:**
- Input file `<topic>/tasks.json`: `{"tasks": [{"id", "title", "work", "writes": [path], "reads": [path], "produces": [{"name", "fixed": bool}], "consumes": [name], "shared": [str], "after": [{"task", "reason"}], "estimate_min"?, "exact_steps"?: bool, "sensitive"?: bool, "needs_design"?: str}]}`
- `graph.weight(task: dict, failures: int = 0) -> str`
- `graph.edges(tasks: list) -> list[dict]` (`{"task", "after", "why"}`, one per pair, direction earlier-listed first except products and `after`)
- `graph.build_plan(tasks_doc: dict, old_plan: dict | None, base: str) -> dict` (plan.json shape: `allowed_paths` from `writes`, `depends_on` from edges, `edges` kept for display, `rows`/`by`/`why` of an unchanged task carried over)

- [ ] **Step 1: Failing tests** (`t(id, **fields)` builds a task with empty lists)

```python
def test_weight_rules(self):
    self.assertEqual(graph.weight(t("a", writes=["x", "y"])), "Small")
    self.assertEqual(graph.weight(t("a", writes=["x", "y", "z"])), "Medium")
    self.assertEqual(graph.weight(t("a", writes=[str(i) for i in range(9)])), "Heavy")
    self.assertEqual(graph.weight(t("a", writes=["x"], sensitive=True)), "Heavy")
    self.assertEqual(graph.weight(t("a", writes=["x"], exact_steps=False)), "Medium")
    self.assertEqual(graph.weight(t("a", needs_design="no API yet")), "Very heavy")

def test_independent_files_have_no_edge(self):
    self.assertEqual(graph.edges([t("a", writes=["x"]), t("b", writes=["y"])]), [])

def test_directory_overlap_orders_the_pair(self):
    self.assertEqual(pairs([t("a", writes=["src/"]), t("b", writes=["src/m.py"])]), [("b", "a")])

def test_mutual_reads_give_one_edge(self):
    found = pairs([t("a", writes=["x"], reads=["y"]), t("b", writes=["y"], reads=["x"])])
    self.assertEqual(found, [("b", "a")])

def test_producer_first_even_when_listed_later(self):
    found = pairs([t("a", consumes=["api"]), t("b", produces=[{"name": "api", "fixed": False}])])
    self.assertEqual(found, [("a", "b")])

def test_fixed_product_does_not_order(self):
    self.assertEqual(pairs([t("a", writes=["a"], produces=[{"name": "api", "fixed": True}]),
                            t("b", writes=["b"], consumes=["api"])]), [])

def test_shared_resource_and_reason(self):
    found = graph.edges([t("a", shared=["prod db"]), t("b", shared=["prod db"])])
    self.assertIn("prod db", found[0]["why"])

def test_after_needs_a_reason_and_cycle_is_refused(self):
    with self.assertRaises(machine.Refused):
        graph.edges([t("a"), t("b", after=[{"task": "a", "reason": ""}])])
    with self.assertRaises(machine.Refused):
        graph.edges([t("a", after=[{"task": "b", "reason": "r"}]), t("b", after=[{"task": "a", "reason": "r"}])])

def test_over_65_is_refused_with_split_advice(self):
    with self.assertRaisesRegex(machine.Refused, "split"):
        graph.build_plan({"tasks": [t("a", work="code", writes=["x"], estimate_min=66)]}, None, "/tmp")
```

- [ ] **Step 2:** Run. Expected: FAIL (`No module named 'graph'`).
- [ ] **Step 3:** Implement. A directory or glob in `writes` counts as 3 files. Edge priority per pair: `after`, products, write-write, write-read, shared.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): compute weights and dependencies from the task list`.

### Task 4: Add or change a task during a run; fix the invalid-plan crash

**Files:**
- Modify: `scripts/graph.py`, `scripts/dta.py` (`approved_or_loaded`)
- Test: `scripts/tests/test_change.py`

**Interfaces — Produces:** `graph.apply(topic: Path) -> list[str]`: reads `tasks.json`, rebuilds `plan.json`, returns the ids added or changed; `Refused` when a task that already has a run was removed or had its `writes` narrowed. Chosen strategy is kept.

- [ ] **Step 1: Failing tests**

```python
def test_added_task_returns_plan_to_draft(self):
    self.assertEqual(graph.apply(topic), ["T2"])
    self.assertEqual(dta.approval_state(topic), "changed")
    self.assertEqual(plan_json["strategy"], "sequential")

def test_finished_task_cannot_be_removed(self):
    with self.assertRaisesRegex(machine.Refused, "already ran"):
        graph.apply(topic)

def test_invalid_plan_is_a_refusal_not_a_keyerror(self):
    # a task with "work" but no "kind" and no rows
    done = p.run("dta.py", "check", "--topic", topic, "--task", "T1")
    self.assertIn("REFUSED", done.stderr)
    self.assertNotIn("Traceback", done.stderr)
```

- [ ] **Step 2:** Run. Expected: FAIL (`KeyError: 'kind'` among them).
- [ ] **Step 3:** Implement; in `approved_or_loaded` derive `kind` from `steps.WORK` and default `rows` to `[]`, re-raising the original `Refused` if the task is still unusable.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `fix(dta): change tasks mid-run and refuse an invalid plan cleanly`.

### Task 5: Saved state and history

**Files:**
- Create: `scripts/store.py`, `scripts/tests/test_store.py`

**Interfaces — Produces:**
- `store.topic_state(topic) -> dict` / `store.save_topic(topic, dict)` — `<topic>/orchestrate.json`
- `store.root_state(root) -> dict` / `store.save_root(root, dict)` — `<root>/orchestrate.json` (pending question without a topic, CI limits for the current release)
- `store.record(kind: str, project: str, value: dict)` and `store.history(kind, project) -> list[dict]` — `history.json` in `machine.home()`, newest last, at most 200 per kind and project
- `store.propose_minutes(kind, project) -> tuple[int | None, str]`: `ceil(max(last 5 "minutes") * 1.3)` and the evidence text; `(None, "no history yet")` when empty

- [ ] **Step 1: Failing tests:** round trip of both state files; history is kept outside the project folder; `propose_minutes` for minutes `[8, 10, 9]` returns `13` with `"10"` in the evidence; empty history returns `None`.
- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement with `machine.save_data` / `dta.write_json`.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): keep answers, limits and history in json`.

### Task 6: Orchestrator core — blocks, answers, machine and intake stages

**Files:**
- Create: `scripts/blocks.py`, `scripts/orchestrate.py`, `scripts/tests/test_orchestrate_intake.py`
- Modify: `scripts/machine.py` (`lang`, `tr`)

**Interfaces — Produces:**
- `blocks.Block(kind: str, body: str, then: str = "", timeout_min: int | None = None, question: dict | None = None)`, kinds `ASK DO BACKGROUND HOST WAIT DONE`; `blocks.render(block, speak: str) -> str` starting `BLOCK: <kind>` and, for `ASK`, `SPEAK: <speak>; translate everything, drop and add nothing`
- `question = {"id": str, "choices": [str] | None, "topic": str | None, "data": {}}`, saved as `pending`
- `orchestrate.next_block(root: Path) -> blocks.Block`; stages are functions `(ctx) -> Block | None` listed in `orchestrate.STAGES` in order: `machine`, `topic`, `who`, `plan`, `mode`, `run`, `accept`, `wrapup`
- `orchestrate.answer(root, choice: str | None, models: list[str], quote: str) -> blocks.Block`
- CLI: `orchestrate.py [--root R]`, `answer [--choice X] [--model M]... --quote Q`, `new --topic YYYY-MM-DD-name`, `host --name N --family F [--model M]...`
- `machine.OUTPUT_EN: bool` — when true `machine.lang()` and `tr()` give English; `machine.user_lang()` returns the saved one

- [ ] **Step 1: Failing tests**

```python
def test_fresh_machine_scans_itself_and_asks_vendors(self):
    out = orch(p)                                   # saved language "vi"
    self.assertIn("BLOCK: ASK", out); self.assertIn("SPEAK: vi", out)
    self.assertNotIn("Chọn", out)                   # script text stays English
    self.assertEqual(pending(p)["id"], "vendors")

def test_answer_without_question_or_outside_choices_is_refused(self):
    self.assertIn("REFUSED", p.run("orchestrate.py", "answer", "--quote", "yes").stderr)
    self.assertIn("REFUSED", answer(p, "--choice", "nosuchvendor", "--quote", "x").stderr)
    self.assertEqual(pending(p)["id"], "vendors")

def test_ready_machine_without_topic_asks_for_a_task_list(self):
    out = orch(ready_p)
    self.assertIn("BLOCK: DO", out); self.assertIn("orchestrate.py", out); self.assertIn("tasks.json", out)

def test_task_list_leads_to_who_question_then_split(self):
    # write tasks.json, run orchestrate
    self.assertEqual(pending(p)["id"], "who")
    answer(p, "--choice", "delegate", "--quote", "delegate everything")
    self.assertTrue(all(t["rows"] for t in plan_json(topic)["tasks"]))

def test_no_block_ever_names_dta_py(self):
    self.assertNotIn("dta.py", every_output_of_the_flow)
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement. Mechanical commands are called as `dta.cmd_*` / `machine.cmd_*` with an `argparse.Namespace` under `contextlib.redirect_stdout`; only their tables go into a block body (lines starting `NEXT:`, `ASK:`, `READ:`, `THEN:` are dropped). Question ids here: `vendors`, `models`, `probe`, `confirm`, `who`. The scan is run by the script; `host` is a `DO` block when unregistered.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): add the orchestrator for setup and intake`.

### Task 7: Table, strategy, approval

**Files:**
- Modify: `scripts/orchestrate.py`, `scripts/dta.py` (`proposal`, `render_tables`)
- Test: `scripts/tests/test_orchestrate_plan.py`

**Interfaces — Produces:** question ids `strategy` (choices `A B C D` as offered) and `approve`; `dta.proposal` prints no "best" note; one line per edge: `T2 after T1: <why>`.

- [ ] **Step 1: Failing tests**

```python
def test_strategy_is_always_asked_with_rounds_and_minutes(self):
    out = orch(p)
    self.assertEqual(pending(p)["id"], "strategy")
    for letter in "ABCD": self.assertIn(f"| {letter} |", out)
    self.assertNotIn("recommended", out.lower())
    self.assertIn("T2 after T1: both write src/a.txt", out)

def test_quote_must_name_the_choice(self):
    bad = answer(p, "--choice", "C", "--quote", "ok go on")
    self.assertIn("REFUSED", bad.stderr)
    answer(p, "--choice", "C", "--quote", "chọn C")
    self.assertEqual(plan_json(topic)["strategy"], "worktree")

def test_only_one_offered_strategy_is_not_asked(self):    # a single read-only task
    self.assertEqual(plan_json(topic)["strategy"], "sequential")

def test_approval_then_nothing_runs_before_it(self):
    self.assertEqual(pending(p)["id"], "approve")
    self.assertFalse((topic / "T1/ledger.json").exists())
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement the `plan` stage. A quote names a choice when it holds the letter as a separate word or the strategy name. A task list newer than `plan.json` is applied with `graph.apply` first. With one offered strategy the script records it with the quote `only one strategy possible`.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): force the strategy question and show why tasks wait`.

### Task 8: Process mode and checkpoints

**Files:**
- Modify: `scripts/orchestrate.py`, `scripts/graph.py`
- Test: `scripts/tests/test_modes.py`

**Interfaces — Produces:**
- topic state `mode = {"n": 1|2|3|4, "quote": str, "checkpoints": [task_id], "passed": [task_id], "decided": [str]}`
- `graph.checkpoints(rounds: list[list[tuple[str, int]]]) -> list[str]`: close a group at the end of a round once it holds 5 tasks or 60 minutes; return the last id of each group except the final one
- `orchestrate.may_ask(mode: int, question_id: str) -> bool`
- question ids `mode` (choices `1 2 3 4`), `continue`, `checkpoints`

- [ ] **Step 1: Failing tests**

```python
def test_mode_question_after_approval_without_recommendation(self):
    out = orch(p)
    self.assertEqual(pending(p)["id"], "mode")
    self.assertNotIn("recommend", out.lower())

def test_checkpoint_grouping(self):
    rounds = [[("T1", 20)], [("T2", 30)], [("T3", 20)], [("T4", 10)]]
    self.assertEqual(graph.checkpoints(rounds), ["T3"])

def test_what_each_mode_asks(self):
    always = ["install", "danger", "violation", "taste"]
    for mode in (1, 2, 3, 4):
        for q in always: self.assertTrue(orchestrate.may_ask(mode, q))
    self.assertTrue(orchestrate.may_ask(1, "continue"))
    for q in ("continue", "no-next-slot", "merge", "cleanup"):
        self.assertFalse(orchestrate.may_ask(2, q))
    for q in ("ci-limits", "version", "delete"):
        self.assertTrue(orchestrate.may_ask(3, q))
    self.assertFalse(orchestrate.may_ask(3, "merge"))

def test_mode_1_stops_after_each_task(self):
    self.assertEqual(pending(p)["id"], "continue")

def test_mode_2_logs_its_own_decision(self):
    self.assertIn("BLOCK: DO", out)
    self.assertTrue(topic_state(topic)["mode"]["decided"])
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement the `mode` stage with the four option texts of spec 7a. Mode 4 shows the proposed groups as question `checkpoints`; the answer may give other ids with `--choice T2,T5`. In modes 2 and 3 a fix task added through `tasks.json` is approved by the script with the quote of the mode answer and appended to `decided`.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): ask the process mode and stop only where it says`.

### Task 9: Run, check, review, integrate, wrap up

**Files:**
- Modify: `scripts/orchestrate.py`
- Test: `scripts/tests/test_orchestrate_run.py`

**Interfaces — Produces:** CLI `run --topic T --task X` (foreground worker, meant for a background task), `timer --topic T --task X`, `host-done --topic T --task X --exit N --log F`, `done --topic T --task X` and `handoff --topic T --task X --file F` (native), `review --topic T --task X --result passed|correction|failed --note N [--user-accepts Q]`, `commit --topic T --task X --message M`. Real minutes of every finished run are saved with `store.record("task", ...)`.

- [ ] **Step 1: Failing tests**

```python
def test_missing_brief_is_a_do_block(self):
    self.assertIn("brief.md", out); self.assertIn("BLOCK: DO", out)

def test_worker_is_a_background_block_with_its_timeout(self):
    self.assertIn("BLOCK: BACKGROUND", out)
    self.assertIn("orchestrate.py run --topic", out); self.assertIn("timeout: 20 min", out)

def test_finished_worker_is_checked_without_being_asked(self):
    p.run("orchestrate.py", "run", "--topic", topic, "--task", "T1")
    orch(p)
    self.assertEqual(last_run(topic, "T1")["compliance"], "passed")

def test_native_task_gets_a_timer_and_late_done_is_refused(self):
    self.assertIn("orchestrate.py timer", out)
    # DTA_MINUTE_S=0.01, wait past the handoff time
    self.assertIn("handoff", p.run("orchestrate.py", "done", "--topic", topic, "--task", "T1").stderr)

def test_mode_3_asks_the_version_before_releasing(self):
    out = drive_with_fake_workers(p, mode=3, stop_at="version")
    self.assertEqual(pending(p)["id"], "version")

def test_whole_topic_ends_in_done(self):
    final = drive_with_fake_workers(p, mode=2)
    self.assertIn("BLOCK: DONE", final)
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement the `run`, `accept`, `wrapup` stages over `dta.topic_next` facts (use `ready`, `route`, `task_complete`, not its strings). Host subagent: `HOST` block with the prompt path, then a `BACKGROUND` timer of `estimate` minutes. Native: timer of `estimate − 1`. A native step without review gets a one-task plan with no approval table. `merge`, `cleanup`, `publish`, `violation`, `no-next-slot` are questions or `DO` decisions according to `may_ask`. In mode 3 a `release` stage follows `wrapup`: `ci-limits` (Task 10), question `version` (the proposed number and its evidence come from the agent through a `DO` block first), then a `DO` block to follow the project's own release rules, watching each run with `orchestrate.py ci`; deleting branches or worktrees is question `delete`.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): conduct running, checking and wrap-up`.

### Task 10: CI, merge and release limits

**Files:**
- Create: `scripts/ci.py`, `scripts/tests/test_ci.py`, `scripts/tests/fake_gh.py`
- Modify: `scripts/orchestrate.py`

**Interfaces — Produces:**
- `ci.stages(project: Path) -> list[str]` from `.github/workflows/*`: subset of `branch`, `merge`, `release`, `deploy`
- `ci.where(job: dict) -> str`: `waiting` (not started), `setup` (step name matches `set up|setup|install|checkout|cache|download|toolchain`), `build` (`build|test|clippy|lint|compile|package|sign|publish`), else `unknown`
- `ci.watch(run_id: str, limit_min: int, gh: str = "gh") -> dict` (`{"result": "success"|"failure"|"cancelled-for-time"|"cannot-watch", "minutes", "jobs": [{"name", "state", "where"}]}`); the clock starts at the run's `startedAt`; poll every 30 s (scaled by `timing.minute_s`)
- CLI `ci-limits` (asks one question per existing stage, ids `ci-branch`, `ci-merge`, `ci-release`, `ci-deploy`; choices `proposed`, `15`, or a number) and `ci --run ID --stage S [--tag vX.Y.Z]`

- [ ] **Step 1: Failing tests**

```python
def test_refuses_without_a_chosen_limit(self):
    self.assertIn("REFUSED", p.run("orchestrate.py", "ci", "--run", "1", "--stage", "branch").stderr)

def test_cancels_at_the_limit_counting_the_wait(self):
    # fake run: queued the whole time
    self.assertEqual(result["result"], "cancelled-for-time")
    self.assertIn("cancel 1", fake_gh_log)
    self.assertEqual(result["jobs"][0]["where"], "waiting")

def test_setup_stall_reruns_once_build_stall_does_not(self):
    self.assertEqual(fake_gh_log_setup.count("rerun"), 1)
    self.assertNotIn("rerun", fake_gh_log_build)
    self.assertNotIn("rerun", fake_gh_log_unknown)

def test_second_overrun_asks_to_raise(self):
    self.assertEqual(pending(p)["id"], "ci-raise")

def test_cancelled_release_reports_what_exists_before_rerun(self):
    self.assertLess(log.index("release view v1.0.0"), log.index("rerun"))

def test_no_gh_says_cannot_watch(self):
    self.assertEqual(ci.watch("1", 15, gh="/nonexistent")["result"], "cannot-watch")
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Check `gh run rerun --help` for how cancelled jobs are rerun, then implement. Durations of successful runs are saved with `store.record("ci-<stage>", ...)` and feed the proposed number.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): hold ci and release runs to the limit the user chose`.

### Task 11: Direct calls refused; what the user says unprompted

**Files:**
- Modify: `scripts/dta.py` (`main`), `scripts/machine.py` (`main`), `scripts/guard_hook.py`, `scripts/orchestrate.py`
- Test: `scripts/tests/test_direct.py`

**Interfaces — Produces:**
- Global option `--user-says-direct "<their words>"` on both scripts; guarded: dta `ask decide split prefer publish self-start self-done render choose approve launch host-start host-done check review integrate wrapup`; machine `scan lang host vendors models select probe host-probe confirm setup`. Allowed calls are appended to `direct-calls.jsonl` in the settings folder. In-process calls and `_exec` are not guarded.
- CLI `user <strategy|model|stop|setup|vendors|slot> [--topic T] [--task X] [--choice V] --quote Q`
- `guard_hook` asks the user before download or install commands (`curl -o`/`-O`, `wget`, `brew|apt|apt-get|pip|pip3|npm|pnpm|yarn|cargo install`, `npm i`)

Tests of earlier tasks that call `dta.py` directly pass `--user-says-direct test`.

- [ ] **Step 1: Failing tests**

```python
def test_state_changing_call_is_refused_and_names_the_orchestrator(self):
    done = p.run("dta.py", "approve", "--topic", topic, "--quote", "ok")
    self.assertIn("orchestrate.py", done.stderr)

def test_direct_call_on_the_users_word_is_recorded(self):
    self.assertIn("because it is broken", (home / "direct-calls.jsonl").read_text())

def test_user_changes_strategy_and_needs_new_approval(self):
    answer_user(p, "strategy", "--choice", "A", "--quote", "đổi sang A")
    self.assertEqual(pending(p)["id"], "approve")

def test_hook_asks_before_install(self):
    self.assertEqual(hook({"command": "brew install ffmpeg"}), "ask")
    self.assertIsNone(hook({"command": "git status"}))
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Implement. Update the `dta.py` messages of `guard_hook` to name `orchestrate.py`.
- [ ] **Step 4:** Run. Expected: PASS.
- [ ] **Step 5:** Commit `feat(dta): route every action through the orchestrator`.

### Task 12: Cut the skill text down to the script

**Files:**
- Modify: `SKILL.md`, `README.md`, `references/*.md`, `references/templates/plan.json`, `references/templates/brief.md`, `references/templates/policy.md`
- Create: `references/templates/tasks.json`
- Test: `scripts/tests/test_skill_text.py`

- [ ] **Step 1: Failing tests**

```python
def test_skill_names_only_the_orchestrator(self):
    text = (SKILL / "SKILL.md").read_text()
    self.assertNotRegex(text, r"\bdta\.py [a-z]")
    self.assertNotRegex(text, r"\bmachine\.py [a-z]")
    self.assertLess(len(text.splitlines()), 70)

def test_no_text_mentions_max_minutes(self):
    for f in SKILL.rglob("*.md"):
        self.assertNotRegex(f.read_text(), r"Est / Max|time_limit_min|Past Max")

def test_references_that_are_linked_exist(self):
    dta.covered_files(SKILL)          # raises on a missing file

def test_tasks_template_builds_a_plan(self):
    graph.build_plan(json.loads((SKILL / "references/templates/tasks.json").read_text()), None, "/tmp")
```

- [ ] **Step 2:** Run. Expected: FAIL.
- [ ] **Step 3:** Rewrite `SKILL.md`: run the orchestrator; obey the one block; talk in `SPEAK`'s language and translate every table; the rules that never bend; always ask before downloads, installs and dangerous commands. Delete reference files whose whole content the script now does (`gate1-machine`, `gate2-plan`, `allocation`, `parallel-groups`) after moving any rule the agent still needs for a `DO` block; keep `worker-rules.md` and `work-types.md` (the scripts read them). Keep the hook header.
- [ ] **Step 4:** Run the full test command. Expected: PASS. Then run `python3 .claude/skills/diff-type-subagents/scripts/orchestrate.py --root <scratch dir>` once in a scratch git repo and read the printed block.
- [ ] **Step 5:** Commit `docs(dta): reduce the skill to the orchestrator`.
