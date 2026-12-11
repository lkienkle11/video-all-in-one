#!/usr/bin/env python3
"""The one command of diff-type-subagents. Run it, do what the block it prints says, run it again.

It reads state from files, runs every mechanical step itself and stops at the first thing it cannot do.
Standard library only. Exit 0 = a block was printed, exit 1 = refused.
"""
import argparse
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
