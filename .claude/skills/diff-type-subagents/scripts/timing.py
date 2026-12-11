"""One time number per task: the estimate. It is also the limit the worker is held to. Standard library only."""
import os

from machine import Refused

DEFAULTS = {"Small": 10, "Medium": 20, "Heavy": 30, "Very heavy": 40}
LOW, HIGH = 5, 65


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
