#!/usr/bin/env python3
"""The one command of diff-type-subagents. Run it, do what the block it prints says, run it again.

It reads state from files, runs every mechanical step itself and stops at the first thing it cannot do.
Standard library only. Exit 0 = a block was printed, exit 1 = refused.
"""
import argparse
import os
import signal
import sys
from pathlib import Path

import blocks
import ci
import dta
import machine
import stages_plan
import stages_run
import stages_setup
from machine import Refused

STAGES = [stages_setup.machine_stage, stages_setup.topic_stage, stages_setup.who_stage, stages_plan.plan_stage,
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
    HANDLERS[question["id"]](ctx, question, args)
    clear_pending(ctx)
    return next_block(ctx.root)


def cmd_new(root, args):
    ctx = blocks.Ctx(root)
    ctx.topic = ctx.root / args.topic
    dta.project_of(ctx.topic)
    return stages_setup.task_list_block(ctx)


def cmd_user(root, args):
    """What the user says without being asked. Each action goes through the same gate as before."""
    ctx = blocks.Ctx(root)
    ctx.topic = Path(args.topic).resolve() if args.topic else stages_setup.current_topic(ctx.root)
    clear_pending(ctx)
    quote = args.quote.strip()
    if not quote:
        raise Refused("--quote must be the user's own words")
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
        blocks.call(dta.cmd_decide, topic=ctx.topic, task=args.task, work=None, by="delegate", model=[args.choice],
                    quote=quote, no_review=False)
        plan = dta.read_json(ctx.topic / "plan.json")
        for t in plan["tasks"]:
            if t["id"] == args.task or t.get("reviews") in (args.task, "branch"):   # reviewers follow the writer
                t.pop("rows", None)
                t.pop("independence", None)
        dta.write_json(ctx.topic / "plan.json", plan)
    elif args.action == "slot":
        run_ = dta.last_run(ctx.topic, args.task)
        if not run_ or not (args.choice or "").isdigit():
            raise Refused("--choice is the number of an approved fallback slot of a task that has run")
        stages_run.note_in(ctx, "override", args.task, {"run": run_["run_id"], "slot": int(args.choice), "quote": quote})
    elif args.action == "stop":
        pid = ctx.topic / args.task / "launch.pid"
        if not pid.exists() or (ctx.topic / args.task / "done").exists():
            raise Refused(f"{args.task} has no running worker process (stop a subagent in your own tool)")
        if os.name == "nt":
            os.kill(int(pid.read_text()), signal.SIGTERM)
        else:
            os.killpg(int(pid.read_text()), signal.SIGTERM)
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
    p.add_argument("--quote", required=True)
    p = sub.add_parser("new")
    p.add_argument("--topic", required=True)
    p = sub.add_parser("host")
    p.add_argument("--name", required=True)
    p.add_argument("--family", required=True)
    p.add_argument("--model", action="append", default=[])
    p = sub.add_parser("user")
    p.add_argument("action", choices=["strategy", "model", "stop", "setup", "vendors", "slot", "lang", "scan",
                                      "web"])
    p.add_argument("--url")
    p.add_argument("--question")
    p.add_argument("--expect")
    p.add_argument("--topic")
    p.add_argument("--task")
    p.add_argument("--choice")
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
    if args.cmd == "host":
        blocks.call(machine.cmd_host, name=args.name, family=args.family, model=args.model)
        return next_block(root)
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


def main(argv=None):
    machine.OUTPUT_EN = True
    args = parser().parse_args(argv)
    try:
        print(blocks.render(run(args)))
    except Refused as exc:
        text = str(exc).replace("dta.py", "orchestrate.py").replace("machine.py", "orchestrate.py")
        print(f"REFUSED: {text}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
