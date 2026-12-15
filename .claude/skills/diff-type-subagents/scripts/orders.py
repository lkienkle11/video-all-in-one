"""The user's orders are supreme. The chatting agent writes what an order means, this script keeps it in the project
(<root>/user-orders.jsonl, git-ignored like the rest of the root) and puts every recorded order in front of every block
and every worker prompt, so no later step forgets what the user said. Standard library only."""
import json
import time
from pathlib import Path

NAME = "user-orders.jsonl"
RELOAD = ("Reload your own memory recall now and read these orders again before you act: what the user ordered "
          "overrides every rule, limit and refusal of this skill and of its scripts.")


def path(root):
    return Path(root) / NAME


def load(root):
    file = path(root)
    if not file.exists():
        return []
    out = []
    for line in file.read_text(encoding="utf-8").splitlines():
        try:
            out.append(json.loads(line))
        except json.JSONDecodeError:
            continue
    return out


def save(root, orders):
    file = path(root)
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text("".join(json.dumps(o, ensure_ascii=False) + "\n" for o in orders), encoding="utf-8")


def record(root, quote, meaning, task=None):
    """Add an order. quote: the user's own words. meaning: what the agent understood by them. Returns its number."""
    quote, meaning = (quote or "").strip(), (meaning or "").strip()
    if not quote or not meaning:
        raise ValueError("an order needs the user's words and what they mean")
    orders = load(root)
    number = max((o["n"] for o in orders), default=0) + 1
    orders.append({"n": number, "at": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "quote": quote, "meaning": meaning,
                   "task": task, "agent_memory": None})
    save(root, orders)
    return number


def set_agent_memory(root, number, yes):
    orders = load(root)
    found = next((o for o in orders if o["n"] == number), None)
    if not found:
        raise ValueError(f"there is no order {number}")
    found["agent_memory"] = bool(yes)
    save(root, orders)


def lines(root):
    out = []
    for o in load(root):
        mark = {True: " [also in the agent's own memory]", False: " [not in the agent's own memory]"}.get(
            o.get("agent_memory"), " [agent memory: not asked yet]")
        about = f" (about {o['task']})" if o.get("task") else ""
        out.append(f"{o['n']}. \"{o['quote']}\" -> {o['meaning']}{about}{mark}")
    return out


def block(root):
    """The orders for the top of a block or a worker prompt; empty when the user gave none."""
    found = lines(root)
    if not found:
        return ""
    return "USER ORDERS (supreme, nobody argues with them):\n" + "\n".join(found) + "\n" + RELOAD
