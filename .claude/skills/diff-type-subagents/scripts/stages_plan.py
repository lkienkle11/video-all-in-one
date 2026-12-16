"""Stages between the split and the first run: the table, the run strategy, approval, the process mode."""
import re

import dta
import graph
import store
from blocks import Block, ask, call
from machine import Refused
from stages_setup import producing, task_list_block

LETTERS = "ABCD"
MODES = """How should the work run?
1. Stop after every task: I show the result and the next step and wait for a yes; you may add tasks first.
2. Run all tasks through: no questions while they run, except before downloads, installs and dangerous commands.
3. Run through to the end of release and cleanup: ask only for downloads and installs, dangerous commands, the CI and release time limits, the release version, and before deleting branches or worktrees.
4. Stop only at checkpoints: I work out where to stop from the order and size of the tasks; you may change them."""
NEVER_ASKED = {2: {"continue", "no-next-slot", "merge", "cleanup"}, 3: {"continue", "no-next-slot", "merge"}}


def may_ask(mode, question_id):
    """Spec 7a. A rule violation and a design the user judges are asked in every mode."""
    return question_id not in NEVER_ASKED.get(mode, set())


NO_ADVICE = "(To the agent: Give no advice on which to pick. The user chooses.)"
SPLITTER = """Who splits the tasks into the ways to run (A, B, C, D)?
- script: the script works out the rounds from the files and dependencies of each task and shows every option.
- agent: the chatting agent analyzes the tasks and writes the rounds of every option; the script checks them and shows the minutes.
(To the agent: ask this with AskUserQuestion, or your host's own question tool; without one, ask in text.)"""


def section(text, heading):
    lines = text.split("\n")
    start = next((i for i, x in enumerate(lines) if x.startswith(heading)), None)
    if start is None:
        return []
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith(("## ", "<!--"))), len(lines))
    return [x for x in lines[start:end] if x.strip()]


def short_table(ctx, rendered, *headings):
    """What a person needs to decide: who does what, how long, what may change. The rest stays in the file."""
    plan = dta.load_plan(ctx.topic)
    who = lambda t: "you (this chat)" if t.get("by") == "self" else dta.row_text(t["rows"][0])
    out = ["| Task | What | Done by | Backup | Reviewed by | Min (work / review) | May change |", "|---|---|---|---|---|---|---|"]
    for t in producing(plan):
        review = next((r for r in plan["tasks"] if r.get("reviews") == t["id"]), None)
        check = who(review) if review else "-"
        minutes = f"{dta.budget(plan, t)} / {dta.budget(plan, review)}" if review else dta.budget(plan, t)
        files = ", ".join(t.get("allowed_paths", [])) or "drafts only"
        backup = ", ".join(dta.row_text(r) for r in t.get("rows", [])[1:]) or "-"
        out.append(f"| {t['id']} | {t['title']} | {who(t)} | {backup} | {check} | {minutes} | {files} |")
    for t in producing(plan):
        if t.get("ripple_classes"):
            out.append(f"{t['id']} may also edit without asking: {'; '.join(t['ripple_classes'])}")
        if t.get("skills"):
            out.append(f"{t['id']} gives the worker these skills: {', '.join(map(str, t['skills']))}")
    out += warnings(plan)
    out += [f"{'Code review' if t['id'] == 'CR' else 'Final review'} of the whole change, from "
            f"{plan.get('review_from') or plan.get('start') or 'the start of this run'} ({dta.budget(plan, t)} min): "
            f"{who(t)}" + (f", {dta.method_of(t['rows'][0])}" if t.get("rows") and t["rows"][0]["cli"] not in ("host", "self") else "")
            for t in plan["tasks"] if t.get("reviews") == "branch"]
    for heading in headings:
        out += section(rendered, heading)
    out += [x for x in rendered.split("\n") if x.startswith("Default flags:") and "none" not in x]
    out.append(f"Full table, if they ask: {ctx.topic / 'assignments.md'}")
    return "\n".join(out)


def warnings(plan):
    """What approving also says yes to: work that cannot be undone, writing straight into the user's branch."""
    out = [f"CANNOT BE UNDONE: {t['id']}: {t['irreversible']}. Approving is a yes to this; ask for a backup or dry run."
           for t in producing(plan) if t.get("irreversible")]
    out += [f"SAME VENDOR: {t['id']} is reviewed by {t['rows'][0]['cli']} / {t['rows'][0]['model']}, the vendor that "
            "wrote the work: it may miss what the writer missed." for t in plan["tasks"]
            if t.get("review_model") and t.get("independence") == "low"]
    base = plan.get("base")
    if str(plan.get("strategy", "")).startswith("worktree") or not any(dta.repo_writer(t) for t in producing(plan)):
        return out
    branch = dta.git_text(base, "branch", "--show-current")
    if branch in dta.default_branch(base):
        out.append(f"WARNING: this writes straight into your default branch '{branch}'. Approving is a yes to this.")
    if dta.dirty(base):
        out.append(f"WARNING: your folder has uncommitted work {dta.dirty(base)[:5]}: the changes will mix with it.")
    return out


def mode_of(topic):
    return store.topic_state(topic).get("mode") or {}


def native_only(plan):
    return all(t.get("by") == "self" for t in plan["tasks"])


def render(ctx):
    return call(dta.cmd_render, topic=ctx.topic, next=None)


def approve(ctx, quote):
    call(dta.cmd_approve, topic=ctx.topic, next=None, quote=quote)
    state = store.topic_state(ctx.topic)
    state["approved_tasks"] = state.get("tasks_sha")
    store.save_topic(ctx.topic, state)


def take_schedule(ctx):
    """Read the chatting agent's split into the plan; a DO block when there is none or it cannot run."""
    path = ctx.topic / "schedule.json"
    raw = dta.read_json(ctx.topic / "plan.json")
    raw.pop("schedule", None)
    why = "There is no split yet."
    try:
        if path.exists():
            given = dta.read_json(path)
            dta.check_schedule(dta.load_plan(ctx.topic), given)
            raw["schedule"] = given
    except Refused as exc:
        why = str(exc)
    dta.write_json(ctx.topic / "plan.json", raw)
    if raw.get("schedule"):
        return None
    return Block("DO", f"{why}\nThe user asked you to split the tasks. Read what each task writes and uses in "
                       f"{ctx.topic / 'tasks.json'} and {ctx.topic / 'plan.json'}, then write {path}: "
                       '{"A": [["T1"], ["T2"]], "B": [...], "C": [...], "D": [...]}, rounds of task ids without '
                       "reviews (same round = parallel). A: one at a time. B: no worktree, so tasks of a round share "
                       "no file. C: at most two writing tasks of a group per round. D: as many as the limits allow. "
                       "C and D may put tasks that only share a file in one round; the merge can then conflict.",
                 ctx.cmd())


def answer_splitter(ctx, q, a):
    state = store.topic_state(ctx.topic)
    state["splitter"] = a.choice
    store.save_topic(ctx.topic, state)
    raw = dta.read_json(ctx.topic / "plan.json")        # the letters are asked again for this split
    for key in ("strategy", "strategy_quote", "schedule"):
        raw.pop(key, None)
    dta.write_json(ctx.topic / "plan.json", raw)


def choose(ctx, strategy, quote):
    call(dta.cmd_choose, topic=ctx.topic, next=None, strategy=strategy, quote=quote)


def plan_stage(ctx):
    state = store.topic_state(ctx.topic)
    asked = state.get("change_requested")
    if asked and asked.get("tasks_sha") == state.get("tasks_sha"):
        return task_list_block(ctx, f"The user wants changes: {asked['quote']}")
    approval = dta.approval_state(ctx.topic)
    if approval == "approved":
        return None
    try:
        plan = dta.load_plan(ctx.topic, strict=True)
        if native_only(plan):                        # one-task record: no table, no questions
            render(ctx)
            said = "you do it, without review (recorded with your answer who does it)"
            if not plan.get("strategy"):
                choose(ctx, "sequential", said)
            approve(ctx, said)
            return None
        single = len(plan["tasks"]) == 1 and not dta.repo_writer(plan["tasks"][0])
        splitter = store.topic_state(ctx.topic).get("splitter")
        if not splitter and not single:
            return ask(ctx, "splitter", SPLITTER, ["script", "agent"])
        if splitter == "agent" and not plan.get("strategy"):
            wrong = take_schedule(ctx)
            if wrong:
                return wrong
        table = render(ctx)
        if not plan.get("strategy"):
            if len(plan["tasks"]) == 1 and not dta.repo_writer(plan["tasks"][0]):
                choose(ctx, "sequential", "only one strategy possible")
                return plan_stage(ctx)
            choices = list(LETTERS[:len(dta.offered(plan))])
            short = short_table(ctx, table, "## Run strategy proposal", "## Why tasks wait")
            return ask(ctx, "strategy", short + f"\n\nWhich way to run: {', '.join(choices)}?\n{NO_ADVICE}", choices,
                       hint="--choice <letter>")
        state = store.topic_state(ctx.topic)
        mode = state.get("mode")
        added = state.get("tasks_sha") != state.get("approved_tasks")
        undoable = not any(t.get("irreversible") for t in producing(plan) if not dta.last_run(ctx.topic, t["id"]))
        if approval == "changed" and added and undoable and mode and mode["n"] in (2, 3):   # fix tasks ride on the mode answer
            approve(ctx, f"process mode {mode['n']}: {mode['quote']}")      # the answer may be one character
            state = store.topic_state(ctx.topic)
            mode = state["mode"]
            mode["decided"].append("plan changed during the run and was approved under the process mode")
            store.save_topic(ctx.topic, state)
            return None
    except Refused as exc:
        return task_list_block(ctx, str(exc))
    chosen = [x for x in table.split("\n") if x.startswith("Chosen strategy:")]
    trees = ["## Worktrees and branches"] if plan["strategy"].startswith("worktree") else []
    short = "\n".join(chosen + [short_table(ctx, table, *trees)])
    return ask(ctx, "approve", short + "\n\nApprove this, or change it?", ["approve", "change"])


def rounds_of(plan):
    out = []
    for members in dta.waves(plan, plan["strategy"]):
        group = [(t["id"], dta.budget(plan, t)) for t in members if t["kind"] != "review"]
        if group:
            out.append(group)
    return out


def mode_stage(ctx):
    plan = dta.load_plan(ctx.topic)
    if native_only(plan):
        return None
    mode = mode_of(ctx.topic)
    if not mode:
        return ask(ctx, "mode", f"{MODES}\n{NO_ADVICE}", ["1", "2", "3", "4"])
    if mode["n"] == 4 and not mode.get("confirmed"):
        stops = ", ".join(mode["checkpoints"]) or "none (all tasks fit in one group)"
        order = " → ".join(" + ".join(f"{i} ({m} min)" for i, m in group) for group in rounds_of(plan))
        ids = [t["id"] for t in producing(plan)]
        return ask(ctx, "checkpoints", f"Order: {order}\nProposed stops after: {stops}\nOk, or after which tasks?",
                   ["ok", *ids], hint="--choice <ok or task ids>")
    return None


def names_choice(quote, letter):
    strategy = dta.STRATEGIES[LETTERS.index(letter)]
    return bool(re.search(rf"(?<!\w){letter}(?!\w)", quote, re.I) or quote.strip().upper() == letter
                or re.search(rf"(?<![\w-]){strategy}(?![\w-])", quote.lower()))


def answer_strategy(ctx, q, a):
    if not names_choice(a.quote, a.choice):
        raise Refused(f"the user's words must name {a.choice} or '{dta.STRATEGIES[LETTERS.index(a.choice)]}'")
    choose(ctx, dta.STRATEGIES[LETTERS.index(a.choice)], a.quote)


def answer_approve(ctx, q, a):
    if a.choice == "approve":
        approve(ctx, a.quote)
    state = store.topic_state(ctx.topic)                  # approve writes the state too
    if a.choice == "approve":
        state.pop("change_requested", None)
    else:
        state["change_requested"] = {"quote": a.quote, "tasks_sha": state.get("tasks_sha")}
    store.save_topic(ctx.topic, state)


def answer_mode(ctx, q, a):
    plan = dta.load_plan(ctx.topic)
    state = store.topic_state(ctx.topic)
    n = int(a.choice)
    state["mode"] = {"n": n, "quote": a.quote, "passed": [], "decided": [],
                     "checkpoints": graph.checkpoints(rounds_of(plan)) if n == 4 else []}
    store.save_topic(ctx.topic, state)


def answer_checkpoints(ctx, q, a):
    state = store.topic_state(ctx.topic)
    if a.choice != "ok":
        state["mode"]["checkpoints"] = [c for c in a.choice.split(",") if c != "ok"]
    state["mode"]["confirmed"] = True
    store.save_topic(ctx.topic, state)


HANDLERS = {"splitter": answer_splitter, "strategy": answer_strategy, "approve": answer_approve, "mode": answer_mode,
            "checkpoints": answer_checkpoints}
