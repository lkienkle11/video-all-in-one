"""One time number per task: the estimate. It is also the limit the worker is held to. Standard library only."""
import os
import re

import machine
from machine import Refused

DEFAULTS = {"Small": 10, "Medium": 20, "Heavy": 30, "Very heavy": 40}
LOW, HIGH = 5, 65
CONTINUATION = {"continuation_ratio": 0.75, "continuation_floor_min": 5}
BEGIN, END = "HANDOFF-BEGIN", "HANDOFF-END"
FIELDS = {"done": "Done", "in_progress": "In progress", "not_done": "Not done", "next_step": "Next step",
          "files": "Files"}
STOPPED = ("timeout", "stuck", "handoff")  # reasons after which the same model continues


def estimate(task):
    value = task.get("estimate_min", DEFAULTS.get(task.get("weight")))
    if not isinstance(value, int) or isinstance(value, bool) or not LOW <= value <= HIGH:
        raise Refused(f"{task.get('id', '?')}: estimate_min must be {LOW} to {HIGH} minutes, not {value!r}; "
                      "split a longer task")
    return value


def minute_s():
    """Seconds in a minute. DTA_MINUTE_S can only shorten it (the tests use that)."""
    try:
        return min(60.0, float(os.environ["DTA_MINUTE_S"]))
    except (KeyError, ValueError):
        return 60.0


def next_limit(previous):
    """Minutes of a continuation: part of the run before it (timing.json in the settings folder)."""
    cfg = {**CONTINUATION, **machine.read_data("timing.json", {})}
    return max(cfg["continuation_floor_min"], int(previous * cfg["continuation_ratio"] + 0.5))


def deadline_block(minutes, started):
    lines = [f"TIME: started {started}. You have {minutes} minutes and are stopped at the end of them; "
             f"hand off after {minutes - 1} minutes.",
             "To hand off, stop working and end your final reply with exactly this block (use 'none' when empty):",
             BEGIN, *(f"{label}: <{label.lower()}>" for label in FIELDS.values()), END,
             "Send the same block when you finish early."]
    return "\n".join(lines)


def parse_handoff(text):
    """The last filled handoff block of a log, or None. An echoed, unfilled template does not count."""
    for body in reversed(re.findall(rf"^{BEGIN}\s*$(.*?)^{END}\s*$", text, flags=re.S | re.M)):
        found, key = {k: [] for k in FIELDS}, None
        for line in body.strip().splitlines():
            for name, label in FIELDS.items():
                if line.startswith(label + ":"):
                    key, line = name, line[len(label) + 1:]
                    break
            if key and line.strip():
                found[key].append(line.strip())
        out = {k: "\n".join(v) for k, v in found.items()}
        if any(v and not v.startswith("<") for v in out.values()):
            return out
    return None


def work_left(handoff):
    word = lambda k: (handoff or {}).get(k, "").strip(" .-").lower()
    closed = word("in_progress") == word("next_step") == "none"      # then "Not done" is a stated limit
    return bool(handoff) and word("not_done") not in ("", "none", "nothing") and not closed
