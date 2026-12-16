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


def record(root, quote, meaning, task=None, scope=None):
    """Add an order. quote: the user's own words. meaning: what the agent understood by them. Returns its number.
    scope 'task' (the default when a task is named): shown only for that task and over when the task passes review.
    scope 'session': shown everywhere until it is dropped."""
    quote, meaning = (quote or "").strip(), (meaning or "").strip()
    if not quote or not meaning:
        raise ValueError("an order needs the user's words and what they mean")
    scope = scope or ("task" if task else "session")
    if scope not in ("task", "session") or (scope == "task" and not task):
        raise ValueError("scope is 'task' (with --task) or 'session'")
    orders = load(root)
    number = max((o["n"] for o in orders), default=0) + 1
    orders.append({"n": number, "at": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "quote": quote, "meaning": meaning,
                   "task": task, "scope": scope, "state": "open", "agent_memory": None})
    save(root, orders)
    return number


def close_task(root, task):
    """The task passed review: its orders are over. Returns how many were closed."""
    orders, n = load(root), 0
    for o in orders:
        if o.get("scope") == "task" and o.get("task") == task and o.get("state", "open") == "open":
            o["state"], n = "closed", n + 1
    if n:
        save(root, orders)
    return n


def drop(root, number):
    orders = load(root)
    found = next((o for o in orders if o["n"] == number), None)
    if not found:
        raise ValueError(f"there is no order {number}")
    found["state"] = "dropped"
    save(root, orders)


def visible(root, tasks=()):
    """The open orders that count here: every session order, and the task orders of the tasks this block is about."""
    return [o for o in load(root) if o.get("state", "open") == "open"
            and (o.get("scope", "session") == "session" or o.get("task") in set(tasks))]


def set_agent_memory(root, number, yes):
    orders = load(root)
    found = next((o for o in orders if o["n"] == number), None)
    if not found:
        raise ValueError(f"there is no order {number}")
    found["agent_memory"] = bool(yes)
    save(root, orders)


def lines(root, tasks=()):
    out = []
    for o in visible(root, tasks):
        mark = {True: " [also in the agent's own memory]", False: " [not in the agent's own memory]"}.get(
            o.get("agent_memory"), " [agent memory: not asked yet]")
        about = f" (only {o['task']}, until it passes review)" if o.get("scope") == "task" else ""
        out.append(f"{o['n']}. \"{o['quote']}\" -> {o['meaning']}{about}{mark}")
    return out


def block(root, tasks=()):
    """The orders for the top of a block or a worker prompt; empty when none counts here."""
    found = lines(root, tasks)
    if not found:
        return ""
    return "USER ORDERS (supreme, nobody argues with them):\n" + "\n".join(found) + "\n" + RELOAD
