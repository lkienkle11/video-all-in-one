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
        table = render(ctx)
        if not plan.get("strategy"):
            if len(plan["tasks"]) == 1 and not dta.repo_writer(plan["tasks"][0]):
                choose(ctx, "sequential", "only one strategy possible")
                return plan_stage(ctx)
            choices = list(LETTERS[:len(dta.offered(plan))])
            return ask(ctx, "strategy", table + f"\n\nWhich way to run: {', '.join(choices)}?", choices,
                       hint="--choice <letter>")
        state = store.topic_state(ctx.topic)
        mode = state.get("mode")
        added = state.get("tasks_sha") != state.get("approved_tasks")
        if approval == "changed" and added and mode and mode["n"] in (2, 3):   # fix tasks ride on the mode answer
            approve(ctx, f"process mode {mode['n']}: {mode['quote']}")      # the answer may be one character
            state = store.topic_state(ctx.topic)
            mode = state["mode"]
            mode["decided"].append("plan changed during the run and was approved under the process mode")
            store.save_topic(ctx.topic, state)
            return None
    except Refused as exc:
        return task_list_block(ctx, str(exc))
    return ask(ctx, "approve", table + "\n\nApprove this table, or change it?", ["approve", "change"])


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
        return ask(ctx, "mode", MODES, ["1", "2", "3", "4"])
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


HANDLERS = {"strategy": answer_strategy, "approve": answer_approve, "mode": answer_mode,
            "checkpoints": answer_checkpoints}
