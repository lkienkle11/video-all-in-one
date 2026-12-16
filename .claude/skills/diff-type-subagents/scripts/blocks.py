"""The one block the orchestrator prints, the question it waits for, and calls into the older scripts."""
import argparse
import contextlib
import io
from dataclasses import dataclass
from pathlib import Path

import machine
import store
import portable

ME = Path(__file__).resolve().parent / "orchestrate.py"
DROP = ("NEXT:", "ASK", "READ:", "THEN:", "[draft saved", "Paste everything")


# an agent has reported success and ended its turn with work still pending
UNFINISHED = {"DO": "NOT FINISHED: carry on now with this; never report the work as done from here.",
              "BACKGROUND": "NOT FINISHED: never report the work as done. Start it in the background, then run the "
                            "orchestrator again right away: it hands you what may run beside it, or says WAIT. Run it "
                            "again too when a worker ends.",
              "HOST": "NOT FINISHED: never report the work as done. When your subagent ends, run THEN."}


@dataclass
class Block:
    kind: str                       # ASK DO BACKGROUND HOST WAIT DONE
    body: str
    then: str = ""
    timeout_min: int = None
    question: dict = None


class Ctx:
    def __init__(self, root):
        self.root = Path(root).resolve()
        self.topic = None

    def cmd(self, *args):
        return " ".join([portable.python(), portable.quote(ME), "--root", portable.quote(self.root),
                         *(str(a) for a in args)])

    def on(self, *args):
        """A command about the current topic."""
        return self.cmd(args[0], "--topic", portable.quote(self.topic), *args[1:])


def clean(text):
    """The tables of a script, without its instructions to the agent."""
    out, skipping = [], False
    for line in text.splitlines():
        if line.startswith(DROP):
            skipping = True
        elif skipping and line.startswith((" ", "\t")):
            pass
        else:
            skipping = False
            if "dta.py" not in line and "machine.py" not in line:
                out.append(line)
    return "\n".join(out).strip()


def call(fn, **args):
    """Run a command function of dta.py or machine.py here and give back what it printed, cleaned."""
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        fn(argparse.Namespace(**args))
    return clean(out.getvalue())


def ask(ctx, qid, body, choices=None, data=None, hint=""):
    question = {"id": qid, "choices": choices, "data": data or {},
                "topic": str(ctx.topic) if ctx.topic else None}
    state = store.root_state(ctx.root)
    state["pending"] = question
    store.save_root(ctx.root, state)
    return Block("ASK", body, ctx.cmd("answer", hint or ("--choice <one>" if choices else ""),
                                      "--quote \"<the user's words>\""), question=question)


def render(block):
    out = [f"BLOCK: {block.kind}"]
    if block.kind == "ASK":
        out.append(f"SPEAK: {machine.user_lang()} — show everything below in this language, drop and add nothing, "
                   "ask, and end your turn.\n"
                   "REPLY: Edit no file while this question is open, also not on 'just fix it' or a complaint about the "
                   "questions; then offer one way out: stop the skill and you fix it, once they say 'dừng skill' or 'stop the skill'. If they hand the choice back to you ('you pick', 'gì cũng được') do NOT run THEN: explain "
                   "the options in plain words and ask again. If they do pick, record it with THEN first, even "
                   "'nothing'. To stop instead: user stop --quote")
    if block.kind in UNFINISHED:
        out.append(UNFINISHED[block.kind])
    out.append(block.body)
    if block.question and block.question["choices"]:
        out.append("CHOICES: " + " | ".join(block.question["choices"]))
    if block.timeout_min:
        out.append(f"timeout: {block.timeout_min} min")
    if block.then:
        out.append(f"THEN: {block.then}")
    return "\n".join(out)
