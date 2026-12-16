"""Stages while tasks run and after: start, wait, check, review, commit, checkpoints, wrap-up, release."""
import argparse
import datetime as dt
import os
import re
import signal
import time
from pathlib import Path

import ci
import dta
import machine
import orders
import steps
import store
import timing
from blocks import Block, ask, call
from machine import Refused
from stages_plan import may_ask
from stages_setup import producing
import portable


BRIEF_LINES = 1000        # the longest brief the script accepts
MARGIN_MIN = 3            # the host's timeout comes after the script's own stop


# ---------------------------------------------------------------- stopping
def alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except OSError:
        return False


def kill_group(pid):
    try:
        if os.name == "nt":
            os.kill(pid, signal.SIGTERM)
        else:
            os.killpg(pid, signal.SIGTERM)
    except OSError:
        pass


def stop_worker(ctx, tid):
    """Mark first, so the run is read as 'the user stopped it', then stop the process."""
    folder = ctx.topic / tid
    (folder / "stopped-by-user").write_text(dta.now())
    pid = folder / "launch.pid"
    if pid.exists():
        kill_group(int(pid.read_text()))


def running(ctx, plan):
    return [(t["id"], last(ctx, t["id"])) for t in plan["tasks"]
            if last(ctx, t["id"]) and dta.is_active(ctx.topic / t["id"], last(ctx, t["id"]))]


def bury_orphans(ctx, plan):
    """The process that watched a worker is gone without a result: stop the worker, call it a timeout."""
    for tid, run in running(ctx, plan):
        folder = ctx.topic / tid
        runner = folder / "runner.pid"
        if run["cli"] in ("self", "host") or not runner.exists() or alive(int(runner.read_text())):
            continue
        if (folder / "launch.pid").exists():
            kill_group(int((folder / "launch.pid").read_text()))
        (folder / "timeout").write_text(dta.now())
        (folder / "exit.code").write_text("124")
        (folder / "done").write_text("")


def user_stopped(ctx, plan):
    for t in plan["tasks"]:
        run = last(ctx, t["id"])
        if run.get("reason") == "user-stop" and not words(ctx, t["id"])["user_says"]:
            return ask(ctx, "stopped", f"You stopped {t['id']} '{t.get('title', '')}'. Run it again, or stop here?",
                       ["rerun", "stop"], data={"task": t["id"]})
    return None


# ---------------------------------------------------------------- small facts
def last(ctx, tid):
    return dta.last_run(ctx.topic, tid)


def mode_n(ctx):
    return (store.topic_state(ctx.topic).get("mode") or {}).get("n", 2)


def elapsed_min(run, end=None):
    start = dt.datetime.fromisoformat(run["launched_at"]).timestamp()
    return ((end or time.time()) - start) / timing.minute_s()


def update(ctx, **fields):
    state = store.topic_state(ctx.topic)
    state.update(fields)
    store.save_topic(ctx.topic, state)


def note_in(ctx, key, tid, value):
    state = store.topic_state(ctx.topic)
    state.setdefault(key, {})[tid] = value
    store.save_topic(ctx.topic, state)


def words(ctx, tid):
    """The user's permission that goes with the next run of a task: after a violation, or past the chain."""
    state = store.topic_state(ctx.topic)
    run = last(ctx, tid)
    said = {"slot": None, "after_violation": None, "user_says": None}
    allowed = state.get("override", {}).get(tid)
    if allowed and allowed["run"] == run.get("run_id"):
        said.update(slot=allowed["slot"], user_says=allowed["quote"])
    violation = state.get("after_violation", {}).get(tid)
    if violation and violation["run"] == run.get("run_id"):
        said.update(slot=run.get("slot", 0), after_violation=violation["quote"])
    return said


def start_args(ctx, tid, **extra):
    return argparse.Namespace(topic=ctx.topic, task=tid, cwd=None, **{**words(ctx, tid), **extra})


# ---------------------------------------------------------------- the blocks of one running task
def native_block(ctx, tid):
    run, folder = last(ctx, tid), ctx.topic / tid
    body = (f"Do task {tid} yourself. Instructions and checklist: {folder / 'prompt.txt'}\n"
            f"Work in {run['working_folder']}.\nFirst start this timer as a background task: "
            f"{ctx.on('timer', '--task', tid)}\n"
            f"You have {run['limit_min']} minutes; after {run['limit_min'] - 1} only a handoff is accepted: "
            f"{ctx.on('handoff', '--task', tid, '--file <file with the HANDOFF block>')}")
    return Block("DO", body, ctx.on("done", "--task", tid))


def host_block(ctx, tid):
    run, folder = last(ctx, tid), ctx.topic / tid
    body = (f"Start a subagent of model {run['model']} with exactly the contents of {folder / 'prompt.txt'}, working "
            f"folder {run['working_folder']}.\nStart this timer as a background task; when it ends, stop the "
            f"subagent: {ctx.on('timer', '--task', tid)}\nSave its reply to a file, then report.")
    return Block("HOST", body, ctx.on("host-done", "--task", tid, "--exit <0 or 1>", "--log <reply file>"),
                 timeout_min=run["limit_min"])


# ---------------------------------------------------------------- stages
def check_finished(ctx, plan):
    for t in plan["tasks"]:
        run, folder = last(ctx, t["id"]), ctx.topic / t["id"]
        if run.get("compliance") != "pending" or not (folder / "done").exists():
            continue
        try:
            call(dta.cmd_check, topic=ctx.topic, task=t["id"], reason=None, evidence=None, allow_empty=False)
        except Refused:
            pass                                              # the verdict is in the ledger
        store.record("task", plan["base"], {"task": t["id"], "estimate": run["limit_min"],
                                            "minutes": round(elapsed_min(run, (folder / "done").stat().st_mtime), 1)})


def violations(ctx, plan):
    for t in plan["tasks"]:
        run = last(ctx, t["id"])
        if run.get("compliance") == "failed" and not words(ctx, t["id"])["after_violation"]:
            return ask(ctx, "violation", f"{t['id']} broke the rules: its run changed something it may not (files "
                       f"outside its paths, a commit or a branch). Changed: {run.get('changed')}. Nothing is undone "
                       "without your agreement. Run it again, or stop the topic?", ["rerun", "stop"],
                       data={"task": t["id"]})
    return None


def accept(ctx, plan):
    state = store.topic_state(ctx.topic)
    for t in plan["tasks"]:
        tid, run = t["id"], last(ctx, t["id"])
        if t["kind"] == "review" or dta.task_complete(plan, ctx.topic, t) or run.get("compliance") != "passed":
            continue
        if run.get("review") == "passed" and dta.repo_writer(t) and dta.uses_worktrees(plan):
            return Block("DO", f"Write the commit message of {tid} (follow the project's commit rules).",
                         ctx.on("commit", "--task", tid, "--message \"<message>\""))
        if run.get("status") != "done" or run.get("review") != "pending":
            continue
        reviewers = [r for r in plan["tasks"] if r.get("reviews") == tid]
        if any(not dta.task_complete(plan, ctx.topic, r) for r in reviewers):
            continue
        taste = steps.WORK[t["work"]].get("taste")
        said = state.get("accepted", {}).get(tid)
        if taste and (not said or said["run"] != run["run_id"]):
            return ask(ctx, "taste", f"{tid} is a {t['work']}: you judge it. Look at {run['working_folder']}. "
                       "Accept it, or send it back?", ["accept", "reject"], data={"task": tid})
        logs = ", ".join(str(ctx.topic / r["id"] / "run.log") for r in reviewers) or "none"
        extra = f" --user-accepts \"{said['quote']}\"" if taste else ""
        return Block("DO", f"Review {tid} yourself. Changed: {run.get('changed')} in {run['working_folder']}. "
                           f"Reviewer findings: {logs}. "
                           f"Rules: {dta.SKILL_DIR / 'references' / 'review.md'}.",
                     ctx.on("review", "--task", tid, "--result <passed|correction|failed>", "--note \"...\"") + extra)
    return None


def gate(ctx, plan):
    """Process modes 1 and 4: stop after a task, or at a checkpoint."""
    mode = store.topic_state(ctx.topic).get("mode") or {}
    if mode.get("n") not in (1, 4) or all(dta.task_complete(plan, ctx.topic, t) for t in plan["tasks"]):
        return None
    done = [t["id"] for t in producing(plan) if dta.task_complete(plan, ctx.topic, t)]
    new = [i for i in done if i not in mode["passed"] and (mode["n"] == 1 or i in mode["checkpoints"])]
    if not new:
        return None
    return ask(ctx, "continue", dta.board(ctx.topic) + f"\n\n{', '.join(new)} finished. Go on, change or add tasks "
               "first, or stop here?", ["continue", "tasks", "stop"], data={"done": done})


def no_next_slot(ctx, task, why):
    tid = task["id"]
    rows = ", ".join(dta.row_text(r) for r in task["rows"])
    if may_ask(mode_n(ctx), "no-next-slot"):
        return ask(ctx, "no-next-slot", f"{tid}: {why}\nApproved models: {rows}\nContinue once more, change its "
                   "estimate (never above 65), split it, or use another model?",
                   ["once-more", "estimate", "split", "model"], data={"task": tid},
                   hint="--choice <one> [--model <cli:model>]")
    return Block("DO", f"{tid}: {why}\nApproved models: {rows}\nThe process mode leaves this to you. Choose, and say why "
                       "(it is listed at the end).",
                 ctx.on("settle", "--task", tid, "--choice <once-more|estimate|split|model>", "--why \"...\""))


def start(ctx, plan):
    active, blocked = [], []
    for t in plan["tasks"]:
        run = last(ctx, t["id"])
        if run and dta.is_active(ctx.topic / t["id"], run):
            if run["cli"] == "self":
                return native_block(ctx, t["id"])
            active.append((t["id"], run))
    due = [str(ctx.topic / t["id"] / "brief.md") for t in plan["tasks"]       # all at once: parallel starts stay close
           if not (ctx.topic / t["id"] / "brief.md").exists() and not dta.ledger(ctx.topic, t["id"])["runs"]
           and all(dta.ready(plan, ctx.topic, t, d) for d in t["depends_on"])]
    if due:
        return Block("DO", f"Write these briefs, at most {BRIEF_LINES} lines each (shape: "
                           f"{dta.SKILL_DIR / 'references' / 'templates' / 'brief.md'}):\n" + "\n".join(due), ctx.cmd())
    for t in plan["tasks"]:
        tid, runs = t["id"], dta.ledger(ctx.topic, t["id"])["runs"]
        if any(tid == a for a, _ in active) or dta.task_complete(plan, ctx.topic, t):
            continue
        said = words(ctx, tid)
        slot, news = said["slot"], ""
        if not runs:
            if not all(dta.ready(plan, ctx.topic, t, d) for d in t["depends_on"]):
                continue
            slot = 0
        else:
            run = runs[-1]
            if run.get("review") == "passed" or (run.get("status") == "done" and run.get("review") == "pending"
                                                 and t["kind"] != "review" and not said["after_violation"]):
                continue
            if slot is None:
                slot, why = dta.route(plan, ctx.topic, t, runs)
                if slot is None:
                    if t["kind"] == "review" and run.get("status") == "done":
                        continue
                    return no_next_slot(ctx, t, why)
                if run.get("reason"):
                    news = (f"Tell the user first: {tid} did not finish on {dta.row_text(t['rows'][run.get('slot', 0)])} "
                            f"({why}). Next: {dta.row_text(t['rows'][slot])}.\n")
            old, new = ((r["cli"], r["model"], r["effort"]) for r in (run, t["rows"][slot]))
            if not news and old != new:
                news = f"Tell the user first: {tid} switches from {' / '.join(old)} to {' / '.join(new)}.\n"
        brief = ctx.topic / tid / "brief.md"
        size = sum(1 for x in brief.read_text(encoding="utf-8").splitlines() if x.strip())
        if size > BRIEF_LINES:
            return Block("DO", f"{brief} is {size} lines. Cut it to {BRIEF_LINES} lines: only what the worker needs.",
                         ctx.cmd())
        cli = t["rows"][slot]["cli"]
        args = start_args(ctx, tid, slot=said["slot"])
        try:
            if cli == "self":
                call(dta.cmd_self_start, **vars(args))
                return native_block(ctx, tid)
            if cli == "host":
                call(dta.cmd_host_start, host_task_id="orchestrator", **vars(args))
                return host_block(ctx, tid)
            dta.preflight(ctx.topic, plan, args, None)
        except Refused as exc:
            blocked.append(f"{tid}: {exc}")
            continue
        limit = dta.limit_for(t, runs, slot, bool(words(ctx, tid)["user_says"]))
        seen = dta.session_check({"cli": cli, "working_folder": "the worker's folder"})
        return Block("BACKGROUND", news + f"Start worker {tid} ({dta.row_text(t['rows'][slot])}) as a background task. The "
                                   f"script stops it at its limit.\n{seen}",
                     ctx.on("run", "--task", tid), timeout_min=limit + MARGIN_MIN)
    if active:
        hosts = [tid for tid, run in active if run["cli"] == "host"]
        if hosts:
            return host_block(ctx, hosts[0])
        return Block("WAIT", "Running: " + ", ".join(f"{tid} ({run['worker']})" for tid, run in active)
                     + ". End your turn.")
    if blocked:
        return Block("DO", "No task can start:\n" + "\n".join(blocked) + "\nTell the user what is wrong.", ctx.cmd())
    return None


def run_stage(ctx):
    state = store.topic_state(ctx.topic)
    asked = state.get("change_requested")
    if asked and asked.get("tasks_sha") == state.get("tasks_sha"):
        return Block("DO", f"Edit {ctx.topic / 'tasks.json'}: {asked['quote']}", ctx.cmd())
    plan = dta.load_plan(ctx.topic)
    bury_orphans(ctx, plan)
    check_finished(ctx, plan)
    return violations(ctx, plan) or user_stopped(ctx, plan) or accept(ctx, plan) or gate(ctx, plan) or start(ctx, plan)


# ---------------------------------------------------------------- after the tasks
def open_spaces(ctx):
    return {n: e for n, e in dta.ws_load(ctx.topic)["entries"].items() if e["state"] not in ("cleaned", "kept-by-user")}


def wrapup(ctx, quote, **what):
    return call(dta.cmd_wrapup, topic=ctx.topic, quote=quote,
                **{"merge": False, "clean": False, "abandon": False, "keep": None, **what})


def finish(ctx, plan):
    state = store.topic_state(ctx.topic)
    update(ctx, closed=True)
    lines = ["The topic is finished.", dta.board(ctx.topic)]
    if state.get("final_review"):
        lines.append(f"Final review: {state['final_review']['note']}")
    decided = (state.get("mode") or {}).get("decided")
    if decided:
        lines += ["Decided without asking:"] + [f"- {d}" for d in decided]
    if state.get("merge_note"):
        lines.append(f"Not merged: {state['merge_note']}")
    return Block("DONE", "\n".join(lines))


def release(ctx, plan):
    state = store.topic_state(ctx.topic)
    if state.get("released"):
        return None
    limits = ci.question(ctx)
    if limits:
        return limits
    if not state.get("version"):
        proposal = state.get("version_proposal")
        if not proposal:
            return Block("DO", "Release: propose the version number from the size of the work, with 2 or 3 facts.",
                         ctx.on("propose-version", "--version <X.Y.Z>", "--evidence \"...\""))
        return ask(ctx, "version", f"Proposed version {proposal['version']}: {proposal['evidence']}\nWhich version?",
                   hint="--choice <X.Y.Z>")
    return Block("DO", f"Release {state['version']} by the project's own release rules. Watch every CI or release "
                       f"run with: {ctx.cmd('ci', '--run <run id>', '--stage <branch|merge|release|deploy>')}",
                 ctx.on("released"))


def final_review(ctx, plan):
    """The review of the whole change: its findings reach the user only through the agent."""
    state = store.topic_state(ctx.topic)
    whole = [t["id"] for t in plan["tasks"] if t.get("reviews") == "branch"]
    tid = "RF" if "RF" in whole else next(iter(whole), None)
    if not tid or state.get("final_review", {}).get("tasks_sha", False) == state.get("tasks_sha"):
        return None
    how = ", ".join(f"{t['id']} by {dta.method_of(t['rows'][0])}" for t in plan["tasks"]
                    if t.get("reviews") == "branch" and t.get("rows") and t["rows"][0]["cli"] not in ("host", "self"))
    start = plan.get("review_from") or plan.get("start") or "the start of this run"
    return Block("DO", f"The final review {tid} is done. It read the change from {start} to HEAD ({how or 'no worker'}); "
                       f"if the owner wants more than that range reviewed, say so now: set review_from in tasks.json. "
                       f"Verify every finding in {ctx.topic / tid / 'run.log'} (rules: "
                       f"{dta.SKILL_DIR / 'references' / 'review.md'}). A Critical or Important finding becomes a new "
                       "task in tasks.json; otherwise record what you checked and what stays open.",
                 ctx.on("final-review", "--note \"...\""))


def remember_winner(plan, tid):
    """Compared versions: the one the user takes is preferred next time."""
    task = dta.find_task(plan, tid)
    if task.get("variant_of") and task.get("rows"):
        steps.add_preference(task["work"], f"{task['rows'][0]['cli']}:{task['rows'][0]['model']}")


def wrapup_stage(ctx):
    plan = dta.load_plan(ctx.topic)
    if not all(dta.task_complete(plan, ctx.topic, t) for t in plan["tasks"]):
        return None
    found = final_review(ctx, plan)
    if found:
        return found
    state = store.topic_state(ctx.topic)
    for t in plan["tasks"]:
        if t.get("draft") and not last(ctx, t["id"]).get("published"):
            return ask(ctx, "publish", f"Draft {t['id']} '{t['title']}' passed review. Put it into the project, or "
                       "keep it as a draft?", ["publish", "keep"], data={"task": t["id"]},
                       hint="--choice <one> [--to <path in the project>]")
    n = mode_n(ctx) if state.get("mode") else None
    if n == 3:
        quote = state["mode"]["quote"]
        if open_spaces(ctx) and not state.get("merged_tried"):
            try:
                wrapup(ctx, quote, merge=True)
            except Refused as exc:
                update(ctx, merge_note=str(exc))
            update(ctx, merged_tried=True)
        found = release(ctx, plan)
        if found:
            return found
        if open_spaces(ctx) and not state.get("cleanup"):
            return ask(ctx, "delete", wrapup(ctx, None) + "\n\nDelete what is removable?", ["clean", "keep"])
    elif n == 2 and not state.get("next_done"):
        said = f"\n\nNot merged: {state['merge_note']}" if state.get("merge_note") \
            else "\n\nMerged." if state.get("merged_tried") else ""
        return ask(ctx, "next", dta.board(ctx.topic) + said + "\n\nAll tasks are done. What next?",
                   ["merge", "clean", "release", "nothing"])
    elif n in (1, 4) and open_spaces(ctx):
        if not state.get("merged_tried"):
            return ask(ctx, "merge", wrapup(ctx, None) + "\n\nMerge the work into your branch?", ["merge", "no"])
        if not state.get("cleanup"):
            return ask(ctx, "cleanup", wrapup(ctx, None) + "\n\nRemove what is removable?", ["clean", "keep"])
    return finish(ctx, plan)


# ---------------------------------------------------------------- answers
def answer_stopped(ctx, q, a):
    tid = q["data"]["task"]
    if a.choice == "stop":
        update(ctx, closed=True)
    else:
        run = last(ctx, tid)
        note_in(ctx, "override", tid, {"run": run["run_id"], "slot": run.get("slot", 0), "quote": a.quote})


def answer_violation(ctx, q, a):
    tid = q["data"]["task"]
    if a.choice == "stop":
        update(ctx, closed=True)
    else:
        note_in(ctx, "after_violation", tid, {"run": last(ctx, tid)["run_id"], "quote": a.quote})


def answer_taste(ctx, q, a):
    tid = q["data"]["task"]
    run = last(ctx, tid)
    if a.choice == "accept":
        note_in(ctx, "accepted", tid, {"run": run["run_id"], "quote": a.quote})
    else:
        call(dta.cmd_review, topic=ctx.topic, task=tid, result="failed", note=a.quote, user_says=None,
             user_accepts=None)


def answer_continue(ctx, q, a):
    state = store.topic_state(ctx.topic)
    state["mode"]["passed"] = q["data"]["done"]
    if a.choice == "tasks":
        state["change_requested"] = {"quote": a.quote, "tasks_sha": state.get("tasks_sha")}
    if a.choice == "stop":
        state["closed"] = True
    store.save_topic(ctx.topic, state)


def settle(ctx, tid, choice, why, model=None):
    """What happens to a task with no next slot."""
    run = last(ctx, tid)
    plan = dta.load_plan(ctx.topic)
    task = dta.find_task(plan, tid)
    slot = run.get("slot", 0)
    if choice == "model":
        keys = [f"{r['cli']}:{r['model']}" for r in task["rows"]]
        if model not in keys:
            raise Refused(f"--model must be one of the approved rows: {', '.join(keys)}")
        slot = keys.index(model)
    note_in(ctx, "override", tid, {"run": run["run_id"], "slot": slot, "quote": why})
    if choice == "split":
        state = store.topic_state(ctx.topic)
        state["split"] = sorted(set(state.get("split", [])) | {tid})
        store.save_topic(ctx.topic, state)
    if choice in ("estimate", "split"):
        how = f"keep {tid} with fewer files and add new tasks for the rest" if choice == "split" \
            else f"set a new estimate_min for {tid}"
        update(ctx, change_requested={"quote": f"{choice} {tid} ({how}): {why}",
                                      "tasks_sha": store.topic_state(ctx.topic).get("tasks_sha")})


def answer_no_next_slot(ctx, q, a):
    settle(ctx, q["data"]["task"], a.choice, a.quote, a.model[0] if a.model else None)


def answer_publish(ctx, q, a):
    if a.choice == "publish" and not a.to:
        raise Refused("--to <path in the project> says where the user wants it")
    call(dta.cmd_publish, topic=ctx.topic, task=q["data"]["task"], to=a.to, keep=a.choice == "keep",
         overwrite=a.overwrite, quote=a.quote)
    if a.choice == "publish":
        remember_winner(dta.load_plan(ctx.topic), q["data"]["task"])


def answer_merge(ctx, q, a):
    if a.choice == "merge":
        try:
            wrapup(ctx, a.quote, merge=True)
        except Refused as exc:
            update(ctx, merge_note=str(exc))
    update(ctx, merged_tried=True)


def answer_cleanup(ctx, q, a):
    if a.choice == "clean":
        wrapup(ctx, a.quote, clean=True)
    elif open_spaces(ctx):                      # their decision, recorded: setup is not blocked by it later
        wrapup(ctx, a.quote, keep=",".join(open_spaces(ctx)))
    update(ctx, cleanup=a.quote)


def answer_next(ctx, q, a):
    if a.choice == "merge":
        answer_merge(ctx, q, a)
    elif a.choice == "clean":
        answer_cleanup(ctx, q, a)
    elif a.choice == "release":
        state = store.topic_state(ctx.topic)
        state["mode"].update(n=3, quote=a.quote)
        store.save_topic(ctx.topic, state)
    else:
        update(ctx, next_done=a.quote)


def answer_version(ctx, q, a):
    proposal = store.topic_state(ctx.topic)["version_proposal"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", a.choice or ""):
        raise Refused("--choice is the version number, X.Y.Z")
    if a.choice != proposal and a.choice not in a.quote:
        raise Refused("another number than the proposed one must be in the user's words")
    update(ctx, version=a.choice)


HANDLERS = {"stopped": answer_stopped, "violation": answer_violation, "taste": answer_taste, "continue": answer_continue,
            "no-next-slot": answer_no_next_slot, "publish": answer_publish, "merge": answer_merge,
            "cleanup": answer_cleanup, "delete": answer_cleanup, "next": answer_next, "version": answer_version}


# ---------------------------------------------------------------- commands the blocks name
def cmd_run(ctx, args):
    if args.extra_flags:                                 # flags for the worker of this task, until it passes review
        state = store.topic_state(ctx.topic)
        state.setdefault("extra_flags", {})[args.task] = portable.split(args.extra_flags)
        store.save_topic(ctx.topic, state)
    if args.user_says:                                   # the user ordered this run: it overrides the script's stops
        run = last(ctx, args.task)
        slot = args.slot if args.slot is not None else (run.get("slot", 0) if run else 0)
        note_in(ctx, "override", args.task, {"run": run.get("run_id") if run else None, "slot": slot,
                                             "quote": args.user_says})
    call(dta.cmd_launch, detach=False, **vars(start_args(ctx, args.task)))
    return Block("DONE", f"Worker {args.task} finished. Run the orchestrator again.", ctx.cmd())


def cmd_timer(ctx, args):
    run = last(ctx, args.task)
    if not run:
        raise Refused(f"{args.task} has no run")
    minutes = run["limit_min"] - (1 if run["cli"] == "self" else 0)
    done = ctx.topic / args.task / "done"
    while not done.exists() and elapsed_min(run) < minutes:
        time.sleep(min(1.0, timing.minute_s()))
    if done.exists():
        return Block("DONE", f"{args.task} finished before its time.")
    if run["cli"] == "self":
        return Block("DO", f"TIME: hand off {args.task} now.",
                     ctx.on("handoff", "--task", args.task, "--file <file with the HANDOFF block>"))
    return Block("HOST", f"TIME: stop the subagent of {args.task} now.",
                 ctx.on("host-done", "--task", args.task, "--exit 124", "--log <what it replied>"))


def own_run(ctx, tid):
    run = last(ctx, tid)
    if run.get("cli") != "self" or (ctx.topic / tid / "done").exists():
        raise Refused(f"{tid} is not a step you are doing")
    return run


def cmd_done(ctx, args):
    run = own_run(ctx, args.task)
    if elapsed_min(run) > run["limit_min"] - 1:
        raise Refused("the time of this step is up: only a handoff is accepted (command 'handoff')")
    call(dta.cmd_self_done, topic=ctx.topic, task=args.task)
    return None


def cmd_handoff(ctx, args):
    own_run(ctx, args.task)
    text = Path(args.file).read_text(encoding="utf-8")
    if not timing.parse_handoff(text):
        raise Refused("the file has no filled HANDOFF-BEGIN ... HANDOFF-END block")
    folder = ctx.topic / args.task
    (folder / "run.log").write_text(text, encoding="utf-8")
    (folder / "exit.code").write_text("0")
    (folder / "done").write_text("")
    return None


def cmd_host_done(ctx, args):
    call(dta.cmd_host_done, topic=ctx.topic, task=args.task, exit=args.exit, log=args.log)
    return None


def cmd_review(ctx, args):
    call(dta.cmd_review, topic=ctx.topic, task=args.task, result=args.result, note=args.note, user_says=None,
         user_accepts=args.user_accepts)
    if args.result == "passed":                          # what the user ordered for this task ends with it
        orders.close_task(ctx.root, args.task)
        state = store.topic_state(ctx.topic)
        if state.get("extra_flags", {}).pop(args.task, None) is not None:
            store.save_topic(ctx.topic, state)
    return None


def cmd_commit(ctx, args):
    call(dta.cmd_integrate, topic=ctx.topic, task=args.task, message=args.message)
    folders = ", ".join(e["path"] for e in open_spaces(ctx).values() if e.get("kind") == "workspace")
    return Block("DO", f"{args.task} is committed. Run the project's build and full tests in {folders}, one folder at a "
                       "time. A failure stops that folder: show it and ask.", ctx.cmd())


def cmd_settle(ctx, args):
    if may_ask(mode_n(ctx), "no-next-slot"):
        raise Refused("in this process mode the user decides: ask them")
    settle(ctx, args.task, args.choice, args.why, args.model)
    state = store.topic_state(ctx.topic)
    state["mode"]["decided"].append(f"{args.task}: {args.choice} ({args.why})")
    store.save_topic(ctx.topic, state)
    return None


def cmd_propose_version(ctx, args):
    update(ctx, version_proposal={"version": args.version, "evidence": args.evidence})
    return None


def cmd_final_review(ctx, args):
    update(ctx, final_review={"tasks_sha": store.topic_state(ctx.topic).get("tasks_sha"), "note": args.note})
    return None


def cmd_released(ctx, args):
    update(ctx, released=True)
    return None


TASK = (("--task", {"required": True}),)
COMMANDS = {
    "run": (cmd_run, TASK + (("--slot", {"type": int}), ("--user-says", {}), ("--extra-flags", {}))), "timer": (cmd_timer, TASK), "done": (cmd_done, TASK),
    "handoff": (cmd_handoff, TASK + (("--file", {"required": True}),)),
    "host-done": (cmd_host_done, TASK + (("--exit", {"type": int, "required": True}), ("--log", {}))),
    "review": (cmd_review, TASK + (("--result", {"choices": ["passed", "failed", "correction"], "required": True}),
                                   ("--note", {"required": True}), ("--user-accepts", {}))),
    "commit": (cmd_commit, TASK + (("--message", {"required": True}),)),
    "settle": (cmd_settle, TASK + (("--choice", {"choices": ["once-more", "estimate", "split", "model"],
                                                 "required": True}), ("--why", {"required": True}), ("--model", {}))),
    "propose-version": (cmd_propose_version, (("--version", {"required": True}), ("--evidence", {"required": True}))),
    "released": (cmd_released, ()),
    "final-review": (cmd_final_review, (("--note", {"required": True}),)),
}
