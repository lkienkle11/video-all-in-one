#!/usr/bin/env python3
"""The one command of diff-type-subagents. Run it, do what the block it prints says, run it again.

It reads state from files, runs every mechanical step itself and stops at the first thing it cannot do.
Standard library only. Exit 0 = a block was printed, exit 1 = refused.
"""
import argparse
import subprocess
import re
import json
import sys
from pathlib import Path

import blocks
import ci
import consent
import dta
import machine
import orders
import stages_plan
import stages_run
import stages_setup
from machine import Refused
import portable

STAGES = [ci.raise_stage, stages_setup.machine_stage, stages_setup.topic_stage, stages_setup.who_stage, stages_plan.plan_stage,
          stages_plan.mode_stage, stages_run.run_stage, stages_run.wrapup_stage]
HANDLERS = {**stages_setup.HANDLERS, **stages_plan.HANDLERS, **stages_run.HANDLERS, **ci.HANDLERS}
NEEDS_TOPIC = {stages_setup.who_stage, stages_plan.plan_stage, stages_plan.mode_stage, stages_run.run_stage,
               stages_run.wrapup_stage}


def next_block(root):
    ctx = blocks.Ctx(root)
    ctx.topic = stages_setup.current_topic(ctx.root)
    clear_pending(ctx)
    for stage in STAGES:
        if stage in NEEDS_TOPIC and not ctx.topic:
            continue
        found = stage(ctx)
        if found:
            return found
    return blocks.Block("DONE", "Nothing is open.")


def clear_pending(ctx):
    state = blocks.store.root_state(ctx.root)
    if state.pop("pending", None):
        blocks.store.save_root(ctx.root, state)


def answer(root, args):
    ctx = blocks.Ctx(root)
    question = blocks.store.root_state(ctx.root).get("pending")
    if not question:
        raise Refused("no question is waiting for an answer")
    if not args.quote.strip():
        raise Refused("--quote must be the user's own words")
    choices = question["choices"]
    if choices:
        given = (args.choice or "").split(",")
        if not args.choice or any(c not in choices for c in given):
            raise Refused(f"--choice must be one of: {', '.join(choices)}")
    ctx.topic = Path(question["topic"]) if question["topic"] else None
    state = blocks.store.root_state(ctx.root)
    used = state.setdefault("used", {}).get(question["topic"] or "", [])
    said = consent.check(args.quote, args.choice, question["id"], used)
    HANDLERS[question["id"]](ctx, question, args)
    state = blocks.store.root_state(ctx.root)
    state.setdefault("used", {}).setdefault(question["topic"] or "", []).append([said, question["id"]])
    blocks.store.save_root(ctx.root, state)
    clear_pending(ctx)
    return next_block(ctx.root)


def hook_files(who, guard):
    """(path in the project, content) for hosts that do not read SKILL.md's hook. Claude Code does."""
    run = {"type": "command", "command": f"{portable.python()} {portable.quote(guard)}"}
    pre = lambda matcher, **more: [{**({"matcher": matcher} if matcher else {}), "hooks": [{**run, **more}]}]
    if "goose" in who:
        folder = ".agents/plugins/diff-type-subagents/"
        return [(folder + "plugin.json", {"name": "diff-type-subagents", "version": "1.0.0",
                                          "description": "No changes while a question is open"}),
                (folder + "hooks/hooks.json", {"hooks": {"PreToolUse": pre("^(shell|write|edit)$")}})]
    if "gemini cli" in who:
        return [(".gemini/settings.json", {"hooks": {"BeforeTool": pre("run_shell_command|write_file|replace")}})]
    if "openai" in who or "codex" in who:
        return [(".codex/hooks.json", {"hooks": {"PreToolUse": pre("", timeout=30)}})]
    if "antigravity" in who or "agy" in who or "google" in who:
        return [(".agents/hooks.json",
                 {"diff-type-subagents": {"PreToolUse": pre("run_command|write_file|edit_file", timeout=30)}})]
    return []


def project_hook(topic, who):
    base, notes = None, []
    for where, content in hook_files(who.lower(), Path(__file__).resolve().parent / "guard_hook.py"):
        base = base or Path(dta.project_of(topic))
        path = base / where
        if path.exists():
            if "diff-type-subagents" not in path.read_text(encoding="utf-8"):
                notes.append(f"Tell the user: {where} already exists, so edits are not blocked until guard_hook.py is "
                             "added to it.")
            continue
        try:                                  # Codex's sandbox keeps .codex read-only
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps(content), encoding="utf-8")
        except OSError:
            again = portable.join([portable.python(), __file__, "--root", str(topic.parent), "host", "--name", who.rsplit(" ", 1)[0],
                                "--family", who.rsplit(" ", 1)[1]])
            notes.append(f"Tell the user: I could not write {where}, so edits are not blocked. To block them they run "
                         f"in their own terminal: {again}")
            continue
        exclude = base / subprocess.run(["git", "-C", str(base), "rev-parse", "--git-path", "info/exclude"],
                                        capture_output=True, encoding="utf-8", errors="replace").stdout.strip()
        exclude.parent.mkdir(parents=True, exist_ok=True)
        with exclude.open("a", encoding="utf-8") as out:
            out.write(f"\n{where}\n")
        if where.startswith(".codex"):
            notes.append(f"Tell the user: I added {where}. In Codex run /hooks once and trust it; until then edits "
                         "are not blocked.")
    return "\n".join(notes)


def cmd_new(root, args):
    ctx = blocks.Ctx(root)
    ctx.topic = ctx.root / args.topic
    dta.project_of(ctx.topic)
    ctx.topic.mkdir(parents=True, exist_ok=True)
    return next_block(ctx.root)


def redecide(ctx, task, by, models, quote, no_review=False):
    """Who does one task, changed by the user's word: the decision is recorded and the task (and its reviewers) is
    split again, so the plan is shown for the user's approval. Other tasks keep their decision and their rows."""
    blocks.call(dta.cmd_decide, topic=ctx.topic, task=task, work=None, by=by, model=models, quote=quote,
                no_review=no_review)
    if (ctx.topic / "plan.json").exists():
        plan = dta.read_json(ctx.topic / "plan.json")
        for t in plan["tasks"]:
            if t["id"] == task or t.get("reviews") in (task, "branch"):             # reviewers follow the writer
                t.pop("rows", None)
                t.pop("independence", None)
            if t["id"] == task:
                t.pop("by", None)                                                     # the split sets it from the decision
        dta.write_json(ctx.topic / "plan.json", plan)


def cmd_order(root, args):
    """The user ordered something by mouth. The agent says what it means; the script keeps it and shows it every time."""
    try:
        number = orders.record(root, args.quote, args.meaning, args.task, args.scope)
    except ValueError as exc:
        raise Refused(str(exc))
    ctx = blocks.Ctx(root)
    if args.by:                                       # the user says who does the task: the script switches it
        ctx.topic = stages_setup.current_topic(ctx.root)
        if not (ctx.topic and args.task):
            orders.drop(root, number)
            raise Refused("--by needs --task and an open topic")
        redecide(ctx, args.task, "self" if args.by.startswith("self") else "delegate",
                 [args.model] if args.model else [], args.quote.strip(), no_review=args.by == "self-no-review")
    body = (f"USER ORDER {number} IS RECORDED in {orders.path(ctx.root)}. It is supreme: do not argue with it and do not "
            "wait for the script's workflow. Do what it says yourself, now, with your own tools: change the files, "
            "settings, tasks, limits or rules it names, or run a task with its words (run --user-says \"<their words>\"). "
            "The script never refuses what the user ordered.\n"
            f"Then ask the user once, in a message of its own: \"Should I also write order {number} into your own "
            "global memory (yes or no)?\" Do not hold the work back for the answer. If yes, write the order and its "
            "meaning into your own memory yourself.")
    return blocks.Block("DO", body, ctx.cmd("order-memory", "--order", number, "--choice <yes|no>",
                                            "--quote \"<the user's words>\""))


def cmd_order_drop(root, args):
    try:
        orders.drop(root, args.order)
    except ValueError as exc:
        raise Refused(str(exc))
    return next_block(root)


def cmd_order_memory(root, args):
    try:
        orders.set_agent_memory(root, args.order, args.choice == "yes")
    except ValueError as exc:
        raise Refused(str(exc))
    return next_block(root)


def cmd_user(root, args):
    """What the user says without being asked. Each action goes through the same gate as before."""
    ctx = blocks.Ctx(root)
    ctx.topic = Path(args.topic).resolve() if args.topic else stages_setup.current_topic(ctx.root)
    quote = args.quote.strip()
    if not quote:
        raise Refused("--quote must be the user's own words")
    consent.check(quote, args.choice, f"user {args.action}", [])
    clear_pending(ctx)                          # only now: a refused action leaves the question open
    if args.action == "setup":
        blocks.call(dta.cmd_reset_check, root=str(ctx.root))
        blocks.call(machine.cmd_setup, all=False)
        return next_block(ctx.root)
    if args.action == "lang":
        machine.set_lang(args.choice)
        return next_block(ctx.root)
    if args.action == "scan":
        blocks.call(machine.cmd_scan, lang=None, keep_host=False)
        return next_block(ctx.root)
    if args.action == "web":
        if not (args.url and args.question and args.expect):
            raise Refused("web needs --url, --question and --expect (from an official page you opened)")
        blocks.call(machine.cmd_probe, **{**stages_setup.PROBE, "quote": quote, "retest": True, "web_url": args.url,
                                          "web_question": args.question, "web_expect": args.expect})
        return next_block(ctx.root)
    if args.action == "vendors":
        blocks.call(machine.cmd_vendors, pick=args.choice, quote=quote)
        return next_block(ctx.root)
    if not ctx.topic:
        raise Refused("no open topic")
    if args.action == "stop" and not args.task:
        if any(ctx.topic.glob("*/ledger.json")):          # nothing has run before the plan is approved
            for tid, run_ in stages_run.running(ctx, dta.load_plan(ctx.topic)):
                stages_run.stop_worker(ctx, tid)
        stages_run.update(ctx, closed=True)
        return blocks.Block("DONE", f"{ctx.topic.name} is stopped. Worktrees, if any, are kept.")
    if args.action == "strategy":
        letter = (args.choice or "").upper()
        if letter not in tuple("ABCD") or not stages_plan.names_choice(quote, letter):
            raise Refused("--choice is A to D and the user's words must name it")
        stages_plan.choose(ctx, dta.STRATEGIES["ABCD".index(letter)], quote)
        return next_block(ctx.root)
    if not args.task:
        raise Refused("--task says which task")
    if args.action == "model":
        redecide(ctx, args.task, "delegate", [args.choice], quote)
    elif args.action == "who":
        if args.choice not in ("self", "self-no-review", "delegate"):
            raise Refused("--choice is self, self-no-review or delegate")
        redecide(ctx, args.task, "self" if args.choice.startswith("self") else "delegate", [], quote,
                 no_review=args.choice == "self-no-review")
    elif args.action == "slot":
        run_ = dta.last_run(ctx.topic, args.task)
        if not run_ or not (args.choice or "").isdigit():
            raise Refused("--choice is the number of an approved fallback slot of a task that has run")
        stages_run.note_in(ctx, "override", args.task, {"run": run_["run_id"], "slot": int(args.choice), "quote": quote})
    elif args.action == "stop":
        folder = ctx.topic / args.task
        run_ = dta.last_run(ctx.topic, args.task)
        if not run_ or (folder / "done").exists():
            raise Refused(f"{args.task} is not running")
        stages_run.stop_worker(ctx, args.task)
        if run_["cli"] in ("host", "self"):
            todo = ctx.on("host-done" if run_["cli"] == "host" else "handoff", "--task", args.task,
                          "--exit 1" if run_["cli"] == "host" else "--file <HANDOFF block>")
            return blocks.Block("DO", f"Stop {args.task} now, then record it.", todo)
        return blocks.Block("WAIT", f"Stopping {args.task}. Run the orchestrator again when it has ended.")
    return next_block(ctx.root)


def parser():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--root", default=".superpowers/diff-agents")
    sub = ap.add_subparsers(dest="cmd")
    p = sub.add_parser("answer")
    p.add_argument("--choice")
    p.add_argument("--model", action="append", default=[])
    p.add_argument("--task")
    p.add_argument("--to")
    p.add_argument("--overwrite", action="store_true")
    p.add_argument("--quote", required=True)
    p = sub.add_parser("new")
    p.add_argument("--topic", required=True)
    p = sub.add_parser("host")
    p.add_argument("--name", required=True)
    p.add_argument("--family", required=True)
    p.add_argument("--model", action="append", default=[])
    p = sub.add_parser("user")
    p.add_argument("action", choices=["strategy", "model", "who", "stop", "setup", "vendors", "slot", "lang", "scan",
                                      "web"])
    p.add_argument("--url")
    p.add_argument("--question")
    p.add_argument("--expect")
    p.add_argument("--topic")
    p.add_argument("--task")
    p.add_argument("--choice")
    p.add_argument("--quote", required=True)
    p = sub.add_parser("order")
    p.add_argument("--quote", required=True)
    p.add_argument("--meaning", required=True)
    p.add_argument("--task")
    p.add_argument("--scope", choices=["task", "session"])
    p.add_argument("--by", choices=["self", "self-no-review", "delegate"])
    p.add_argument("--model")
    p = sub.add_parser("order-drop")
    p.add_argument("--order", type=int, required=True)
    p = sub.add_parser("order-memory")
    p.add_argument("--order", type=int, required=True)
    p.add_argument("--choice", choices=["yes", "no"], required=True)
    p.add_argument("--quote", required=True)
    p = sub.add_parser("host-probe")
    p.add_argument("--model", required=True)
    p.add_argument("--reply-file")
    for name, (_, options) in stages_run.COMMANDS.items():
        p = sub.add_parser(name)
        p.add_argument("--topic", required=True)
        for flag, kw in options:
            p.add_argument(flag, **kw)
    for name, (_, options) in ci.COMMANDS.items():
        p = sub.add_parser(name)
        for flag, kw in options:
            p.add_argument(flag, **kw)
    return ap


def run(args):
    root = Path(args.root)
    if args.cmd is None:
        return next_block(root)
    if args.cmd == "answer":
        return answer(root, args)
    if args.cmd == "user":
        return cmd_user(root, args)
    if args.cmd == "new":
        return cmd_new(root, args)
    if args.cmd == "order":
        return cmd_order(root, args)
    if args.cmd == "order-memory":
        return cmd_order_memory(root, args)
    if args.cmd == "order-drop":
        return cmd_order_drop(root, args)
    if args.cmd == "host":
        blocks.call(machine.cmd_host, name=args.name, family=args.family, model=args.model)
        topic = stages_setup.current_topic(blocks.Ctx(root).root)
        if topic:                                  # who runs this topic: another agent may open the next one
            state = blocks.store.topic_state(topic)
            state["host"] = args.name
            blocks.store.save_topic(topic, state)
        block = next_block(root)
        if topic:
            note = project_hook(topic, f"{args.name} {args.family}")
            block.body = f"{note}\n\n{block.body}" if note else block.body
        return block
    if args.cmd == "host-probe":
        text = blocks.call(machine.cmd_host_probe, model=args.model, reply_file=args.reply_file, web_url=None,
                           web_question=None, web_expect=None)
        if args.reply_file:
            return next_block(root)
        return blocks.Block("DO", text, blocks.Ctx(root).cmd("host-probe", "--model", args.model,
                                                             "--reply-file <file with its reply>"))
    if args.cmd in stages_run.COMMANDS:
        ctx = blocks.Ctx(root)
        ctx.topic = Path(args.topic).resolve()
        return stages_run.COMMANDS[args.cmd][0](ctx, args) or next_block(ctx.root)
    if args.cmd in ci.COMMANDS:
        return ci.COMMANDS[args.cmd][0](blocks.Ctx(root), args)
    raise Refused(f"unknown command {args.cmd}")


def journal(root, argv, block, text, question=None):
    """What the agent ran and what it was told: how well the skill was followed is read from this."""
    folder = Path(root)
    if not folder.is_dir():
        return
    entry = {"at": dta.now(), "argv": argv, "block": block, "question": question, "lines": len(text.splitlines())}
    with (folder / "journal.jsonl").open("a", encoding="utf-8") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")


def main(argv=None):
    machine.OUTPUT_EN = True
    argv = list(sys.argv[1:] if argv is None else argv)
    args = parser().parse_args(argv)
    try:
        block = run(args)
        text = blocks.render(block)
        about = re.findall(r"--task (\S+)", block.then or "")     # the orders of a task show only where it is the subject
        reminder = orders.block(Path(args.root).resolve(), about)
        if reminder:                                   # every block starts again from what the user ordered
            first, _, rest = text.partition("\n")
            text = f"{first}\n{reminder}\n{rest}"
        pending = blocks.store.root_state(Path(args.root).resolve()).get("pending") or {}
        journal(args.root, argv, block.kind, text, pending.get("id") if block.kind == "ASK" else None)
        print(text)
    except Refused as exc:
        text = str(exc).replace("dta.py", "orchestrate.py").replace("machine.py", "orchestrate.py")
        journal(args.root, argv, "REFUSED", text)
        print(f"REFUSED: {text}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    portable.utf8()
    main()
