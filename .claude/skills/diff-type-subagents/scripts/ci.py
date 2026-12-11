"""CI, merge and release runs held to the minutes the user chose. One clock per stage, from the start of the run,
waiting for a machine included. Uses gh; without it nothing is claimed. Standard library only."""
import datetime as dt
import json
import os
import re
import subprocess
import time
from pathlib import Path

import dta
import machine
import stages_setup
import store
import timing
from blocks import Block, ask
from machine import Refused

STAGES = ["branch", "merge", "release", "deploy"]
LABELS = {"branch": "CI on a branch push", "merge": "merging into the main branch (CI, builds, packaging)",
          "release": "release (tag, build, sign, publish)", "deploy": "deploy"}
SETUP = r"set ?up|install|checkout|cache|download|toolchain"
BUILD = r"build|test|clippy|lint|compile|package|sign|publish"


def stages(project):
    """Which of the stages this project has, from its workflow files."""
    found = set()
    folder = project / ".github" / "workflows"
    for path in sorted(folder.glob("*.y*ml")) if folder.is_dir() else []:
        text = path.read_text(encoding="utf-8", errors="replace")
        block = re.search(r"^on:(.*?)(?=^\S|\Z)", text, flags=re.S | re.M)
        on = block.group(1) if block else ""
        if "tags:" in on:
            found.add("release")
        if "pull_request" in on:
            found.add("branch")
        if re.search(r"branches:[^\n]*\b(main|master)\b|branches:\s*\n(\s*-[^\n]*\n)*?\s*-\s*['\"]?(main|master)\b", on):
            found.add("merge")
        if re.match(r"\s*\[?[^\n]*\bpush\b[^\n]*\]?\s*\n", on) and "\n  " not in on.rstrip():
            found.update(("branch", "merge"))
        if "deploy" in path.stem.lower():
            found.add("deploy")
    return [s for s in STAGES if s in found]


def where(job):
    if job.get("status") in ("queued", "waiting", "pending", "requested"):
        return "waiting"
    step = next((s["name"] for s in job.get("steps") or [] if s.get("status") == "in_progress"), None)
    if step is None:
        return "waiting" if not job.get("steps") else "unknown"
    if re.search(SETUP, step.lower()):
        return "setup"
    return "build" if re.search(BUILD, step.lower()) else "unknown"


def tool():
    return os.environ.get("DTA_GH", "gh")


def gh_run(gh, *args):
    return machine.call([gh, *args], timeout=120)


def watch(run_id, limit_min, gh=None):
    """Follow a run; cancel it when its minutes pass. {result, minutes, jobs, detail}."""
    gh = gh or tool()
    while True:
        code, out, err = gh_run(gh, "run", "view", run_id, "--json", "status,conclusion,startedAt,createdAt,jobs")
        try:
            view = json.loads(out) if code == 0 else None
            since = (view.get("startedAt") or view.get("createdAt")) if view else None
            started = dt.datetime.fromisoformat(since.replace("Z", "+00:00")) if view else None
        except (ValueError, KeyError, AttributeError, TypeError):
            view = started = None
        if view is None:
            return {"result": "cannot-watch", "minutes": None, "jobs": [], "detail": err.strip() or f"exit {code}"}
        minutes = round((dt.datetime.now(dt.timezone.utc) - started).total_seconds() / 60, 1)
        jobs = [{"name": j["name"], "state": j.get("status"), "where": where(j)}
                for j in view.get("jobs", []) if j.get("conclusion") not in ("success", "skipped")]
        if view["status"] == "completed":
            result = "success" if view.get("conclusion") == "success" else "failure"
            return {"result": result, "minutes": minutes, "jobs": jobs, "detail": view.get("conclusion", "")}
        if minutes >= limit_min:
            code, out, err = gh_run(gh, "run", "cancel", run_id)
            result = "cancelled-for-time" if code == 0 else "cannot-cancel"
            return {"result": result, "minutes": minutes, "jobs": jobs, "detail": err.strip()}
        time.sleep(timing.minute_s() / 2)


# ---------------------------------------------------------------- limits, kept per project in the settings folder
def project_of(ctx):
    return dta.git_text(ctx.root if ctx.root.is_dir() else ctx.root.parent, "rev-parse", "--show-toplevel")


def limits(project):
    return machine.read_data("ci-limits.json", {}).get(project, {})


def set_limits(project, values, owner=None):
    """The limits belong to one release: `owner` is the topic they were chosen for."""
    data = machine.read_data("ci-limits.json", {})
    entry = data.setdefault(project, {})
    if owner is not None and entry.get("for") != owner:
        entry.clear()
        entry["for"] = owner
    entry.update(values)
    machine.save_data("ci-limits.json", data)


def owner_of(ctx):
    topic = ctx.topic or stages_setup.current_topic(ctx.root)
    return topic.name if topic else ""


def unset(project, owner):
    known = limits(project)
    if known.get("for", "") != owner:
        known = {}
    return [s for s in stages(Path(project)) if s not in known]


def question(ctx):
    """One round: every stage without a limit. None when there is nothing to ask."""
    project = project_of(ctx)
    todo = unset(project, owner_of(ctx))
    if not todo:
        return None
    lines, proposals = ["How many minutes at most for each? The clock starts with the run and includes waiting for "
                        "a CI machine. Answer per stage: proposed, 15, or your own number."], {}
    for stage in todo:
        number, evidence = store.propose_minutes(f"ci-{stage}", project)
        proposals[stage] = number
        offer = f"proposed {number} ({evidence})" if number else f"no proposal ({evidence})"
        lines.append(f"- {stage}: {LABELS[stage]}: {offer} | 15 | your number")
    return ask(ctx, "ci-limits", "\n".join(lines), data={"project": project, "proposals": proposals, "for": owner_of(ctx)},
               hint="--choice <stage=minutes,stage=proposed>")


def answer_limits(ctx, q, a):
    proposals = q["data"]["proposals"]
    values = {}
    for item in (a.choice or "").split(","):
        stage, _, value = item.strip().partition("=")
        if stage not in proposals:
            raise Refused(f"'{item}': stages are {', '.join(proposals)}")
        if value == "proposed" and proposals[stage]:
            values[stage] = proposals[stage]
        elif value.isdigit() and 0 < int(value) <= 360:
            values[stage] = int(value)
        else:
            raise Refused(f"'{item}': minutes, or 'proposed' when there is a proposal")
    missing = [s for s in proposals if s not in values]
    if missing:
        raise Refused(f"no answer for: {', '.join(missing)}")
    set_limits(q["data"]["project"], values, q["data"]["for"])


def answer_raise(ctx, q, a):
    stage, project = q["data"]["stage"], q["data"]["project"]
    if a.choice == "raise":
        if not (a.to or "").isdigit():
            raise Refused("--to <minutes> is the new limit the user gave")
        set_limits(project, {stage: int(a.to)})
    state = store.root_state(ctx.root)
    state.pop("raise", None)
    state.get("overruns", {}).pop(stage, None)
    store.save_root(ctx.root, state)


HANDLERS = {"ci-limits": answer_limits, "ci-raise": answer_raise}


def ask_raise(ctx, held):
    return ask(ctx, "ci-raise", held["body"], ["raise", "keep", "stop"],
               data={"stage": held["stage"], "project": held["project"]}, hint="--choice <one> [--to <minutes>]")


def raise_stage(ctx):
    """A second overrun is waiting for the user: it is asked until answered."""
    held = store.root_state(ctx.root).get("raise")
    return ask_raise(ctx, held) if held else None


# ---------------------------------------------------------------- commands
def rerun(run_id):
    code, out, err = gh_run(tool(), "run", "rerun", run_id, "--failed")
    if code:
        code, out, err = gh_run(tool(), "run", "rerun", run_id)
    return None if code == 0 else err.strip()


def cmd_ci_limits(ctx, args):
    return question(ctx) or Block("DONE", "Every stage of this project has a limit.")


def cmd_ci(ctx, args):
    project = project_of(ctx)
    limit = limits(project).get(args.stage)
    again = ctx.cmd("ci", "--run", args.run, "--stage", args.stage, *(["--tag", args.tag] if args.tag else []))
    if not limit:
        raise Refused(f"the user has not chosen a limit for '{args.stage}': {ctx.cmd('ci-limits')}")
    found = watch(args.run, limit)
    if found["result"] == "cannot-watch":
        return Block("DO", f"I cannot watch run {args.run}: {found['detail']}. Do not report a result; tell the user.")
    state = store.root_state(ctx.root)
    overruns = state.setdefault("overruns", {})
    if found["result"] == "success":
        store.record(f"ci-{args.stage}", project, {"minutes": found["minutes"], "run": args.run})
        overruns.pop(args.stage, None)
        store.save_root(ctx.root, state)
        return Block("DONE", f"Run {args.run}: success in {found['minutes']:g} min (limit {limit}).")
    table = "\n".join(f"- {j['name']}: {j['state']}, time went to {j['where']}" for j in found["jobs"])
    if found["result"] == "failure":
        return Block("DO", f"Run {args.run} failed ({found['detail']}):\n{table}\nRead the log and fix the cause.", again)
    if found["result"] == "cannot-cancel":
        return Block("DO", f"Run {args.run} is past {limit} min and could not be cancelled: {found['detail']}. "
                           "It may still be running; tell the user.", again)
    overruns[args.stage] = overruns.get(args.stage, 0) + 1
    store.save_root(ctx.root, state)
    head = f"Run {args.run} was cancelled at {found['minutes']:g} min (limit {limit}).\n{table}"
    if args.stage == "release" and args.tag:
        code, out, err = gh_run(tool(), "release", "view", args.tag)
        head += f"\nOn the release page for {args.tag}: {out.strip() if code == 0 else 'nothing found'}"
    if overruns[args.stage] >= 2:
        state["raise"] = {"stage": args.stage, "project": project, "body": head + "\nThat is the second time. Raise "
                          "the limit, keep it and make the run faster, or stop? Say why it is slow."}
        store.save_root(ctx.root, state)
        return ask_raise(ctx, state["raise"])
    places = {j["where"] for j in found["jobs"]}
    if places <= {"waiting", "setup"}:                    # no jobs listed yet: it never started
        problem = rerun(args.run)
        if problem:
            return Block("DO", head + f"\nThe rerun did not start: {problem}", again)
        return Block("DO", head + "\nOur code never ran: started again once with the same limit.", again)
    return Block("DO", head + "\nBuild, test or an unknown step: do not rerun blindly. Find the cause in the log and "
                              "fix it first.", again)


COMMANDS = {
    "ci-limits": (cmd_ci_limits, ()),
    "ci": (cmd_ci, (("--run", {"required": True}), ("--stage", {"required": True, "choices": STAGES}), ("--tag", {}))),
}
