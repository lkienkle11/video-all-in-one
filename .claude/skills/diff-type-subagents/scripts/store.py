"""What the orchestrator keeps in JSON: state of a topic and of the handoff root (in the project, git-ignored),
and the history of this machine (in the settings folder, never in a project). Standard library only."""
import math

import dta
import machine

KEEP = 200


def topic_state(topic):
    return dta.read_json(topic / "orchestrate.json", default={})


def save_topic(topic, data):
    dta.write_json(topic / "orchestrate.json", data)


def root_state(root):
    return dta.read_json(root / "orchestrate.json", default={})


def save_root(root, data):
    root.mkdir(parents=True, exist_ok=True)
    dta.write_json(root / "orchestrate.json", data)


def history(kind, project):
    return machine.read_data("history.json", {}).get(kind, {}).get(project, [])


def record(kind, project, value):
    data = machine.read_data("history.json", {})
    rows = data.setdefault(kind, {}).setdefault(project, [])
    rows.append(value)
    del rows[:-KEEP]
    machine.save_data("history.json", data)


def propose_minutes(kind, project):
    """(minutes, evidence) from the last five records, or (None, why there is no number)."""
    last = [r["minutes"] for r in history(kind, project) if "minutes" in r][-5:]
    if not last:
        return None, "no history yet"
    return math.ceil(max(last) * 1.3), f"longest of the last {len(last)} runs: {max(last):g} min, plus 30%"
