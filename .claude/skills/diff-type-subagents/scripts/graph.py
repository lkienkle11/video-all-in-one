"""The plan from the task list: weights, dependencies and reasons. Only files, products and 'after' make the order."""
import dta
import machine
import steps
import store
import timing
from machine import TIERS, Refused

CARRIED = ("rows", "by", "why", "no_sibling_reason", "no_cross_reason", "no_review_reason", "independence")
OPTIONAL = ("web", "deep", "run", "by", "skills", "no_skill_reason", "ripple_classes", "irreversible", "reads", "variant_of", "effort", "review_model", "review_effort", "review_min", "extra_flags")
KEPT = ("strategy", "strategy_quote", "parallel_limit", "per_model_limit", "setup_command", "skill_resolution",
        "delivery", "server_route", "server_wait_s", "no_final_review_reason", "lang")


# what the task list may say about the whole plan
DECLARED = ("setup_command", "skill_resolution", "delivery", "parallel_limit", "per_model_limit", "final_review_effort",
            "final_review_min", "final_review_model", "code_review_min",
            "code_review_model", "code_review_effort", "review_from",
            "append_only")


def weight(task, failures=0):
    writes = task.get("writes") or []
    if task.get("needs_design") or failures >= 2:
        return "Very heavy"
    files = sum(3 if p.endswith("/") or any(c in p for c in "*?[") else 1 for p in writes)
    level = 0 if files <= 2 else 1 if files <= 8 else 2
    level += (task.get("exact_steps") is False) + (failures == 1)
    if task.get("sensitive"):
        level = max(level, 2)
    return TIERS[min(level, len(TIERS) - 1)]


def overlap(one, two):
    return sorted({x for x in one for y in two if dta.path_allowed(x, [y]) or dta.path_allowed(y, [x])})


def reaches(after, start, goal):
    """True when `start` already waits for `goal`, directly or through others."""
    todo, seen = list(after.get(start, ())), set()
    while todo:
        d = todo.pop()
        if d == goal:
            return True
        if d not in seen:
            seen.add(d)
            todo += after.get(d, ())
    return False


def edges(tasks, append_only=()):
    """[{task, after, why}], at most one per pair. Files and shared things go earlier-listed first."""
    ids = [t["id"] for t in tasks]
    if len(ids) != len(set(ids)):
        raise Refused("task ids are not unique")
    after, out = {i: [] for i in ids}, []

    def add(task, other, why, kind="order"):
        if other in after[task]:
            return
        if task == other or reaches(after, other, task):
            raise Refused(f"dependency cycle between {task} and {other}: {why}")
        after[task].append(other)
        out.append({"task": task, "after": other, "why": why, "kind": kind})

    for t in tasks:
        for item in t.get("after") or []:
            if item.get("task") not in after or not str(item.get("reason", "")).strip():
                raise Refused(f"{t['id']}: 'after' needs a known task and a written reason")
            add(t["id"], item["task"], item["reason"].strip())
    made = {}
    for t in tasks:
        for item in t.get("produces") or []:
            made.setdefault(item["name"], []).append((t["id"], bool(item.get("fixed"))))
    for t in tasks:
        for name in t.get("consumes") or []:
            for producer, fixed in made.get(name, []):
                if producer != t["id"] and not fixed:
                    add(t["id"], producer, f"{t['id']} uses '{name}', which {producer} produces")
    for i, a in enumerate(tasks):
        for b in tasks[i + 1:]:
            x, y = a["id"], b["id"]
            if reaches(after, x, y) or reaches(after, y, x):
                continue
            both = overlap(a.get("writes") or [], b.get("writes") or [])
            added = [p for p in both if not dta.path_allowed(p, list(append_only))]
            soft, both = bool(both) and not added, added      # lines only added: no order from that alone
            read = overlap(a.get("writes") or [], b.get("reads") or [])
            written = overlap(a.get("reads") or [], b.get("writes") or [])
            shared = sorted(set(a.get("shared") or []) & set(b.get("shared") or []))
            why = (f"both write {', '.join(both)}" if both else
                   f"{y} reads {', '.join(read)}, which {x} writes" if read else
                   f"{y} writes {', '.join(written)}, which {x} reads" if written else
                   f"they share {', '.join(shared)}" if shared else None)
            if why:
                add(y, x, why, "files" if both and not (read or written or shared) else "order")
            elif soft:
                out.append({"task": y, "after": x, "why": f"both add lines to shared files", "kind": "soft"})
    return out


def planned(task):
    """One task of plan.json from one entry of tasks.json."""
    tid, work = task.get("id"), task.get("work")
    if not tid or not task.get("title"):
        raise Refused(f"{tid or '?'}: every task needs 'id' and 'title'")
    if work not in steps.WORK or work == "review":
        raise Refused(f"{tid}: 'work' must be one of {[w for w in steps.WORK if w != 'review']}")
    out = {"id": tid, "title": task["title"], "work": work, "weight": weight(task)}
    out["estimate_min"] = timing.estimate({**out, **({"estimate_min": task["estimate_min"]}
                                                     if "estimate_min" in task else {})})
    info = steps.WORK[work]
    if info["kind"] == "write" and info["output"] == "repo":
        if not task.get("writes"):
            raise Refused(f"{tid}: '{work}' needs 'writes', the files it changes")
        out["allowed_paths"] = list(task["writes"])
    for key in ("effort", "review_effort"):
        if task.get(key) is not None and task[key] not in steps.EFFORTS:
            raise Refused(f"{tid}: '{key}' must be one of {steps.EFFORTS}")
    minutes(tid, "review_min", task.get("review_min"))
    if task.get("extra_flags") is not None and not (isinstance(task["extra_flags"], list)
                                                    and all(isinstance(f, str) for f in task["extra_flags"])):
        raise Refused(f"{tid}: 'extra_flags' is a list of texts, the flags added to this task's worker command")
    out.update({k: task[k] for k in OPTIONAL if task.get(k)})
    return out


def minutes(where, key, value):
    if value is not None and (type(value) is not int or not timing.LOW <= value <= timing.HIGH):
        raise Refused(f"{where}: '{key}' must be {timing.LOW} to {timing.HIGH} minutes, not {value!r}")


def shapes(tasks_doc):
    """Refuse a task list of the wrong shape before anything reads it."""
    if not isinstance(tasks_doc, dict) or not isinstance(tasks_doc.get("tasks"), list) or not tasks_doc["tasks"]:
        raise Refused('tasks.json is {"tasks": [ ... ]} with at least one task')
    for key in ("final_review_effort", "code_review_effort"):
        if tasks_doc.get(key) is not None and tasks_doc[key] not in steps.EFFORTS:
            raise Refused(f"'{key}' must be one of {steps.EFFORTS}")
    shared = tasks_doc.get("append_only", [])
    if not (isinstance(shared, list) and all(isinstance(x, str) for x in shared)):
        raise Refused("'append_only' is a list of paths")
    for key in ("final_review_min", "code_review_min"):
        minutes("tasks.json", key, tasks_doc.get(key))
    for key in ("final_review_model", "code_review_model"):
        if not isinstance(tasks_doc.get(key, ""), str):
            raise Refused(f"'{key}' is a text, cli:model")
    if "review_from" in tasks_doc and not (isinstance(tasks_doc["review_from"], str) and tasks_doc["review_from"]):
        raise Refused("'review_from' is a git commit or branch where the whole change began")
    for t in tasks_doc["tasks"]:
        if not isinstance(t, dict) or not isinstance(t.get("id"), str):
            raise Refused(f"every task is an object with a text 'id': {t!r}")
        for key in ("writes", "reads", "consumes", "shared", "skills", "ripple_classes"):
            if not (isinstance(t.get(key, []), list) and all(isinstance(x, str) for x in t.get(key, []))):
                raise Refused(f"{t['id']}: '{key}' is a list of texts")
        for key, need in (("produces", "name"), ("after", "task")):
            if not (isinstance(t.get(key, []), list)
                    and all(isinstance(x, dict) and isinstance(x.get(need), str) for x in t.get(key, []))):
                raise Refused(f"{t['id']}: '{key}' is a list of objects with a '{need}'")


def build_plan(tasks_doc, old_plan, base):
    shapes(tasks_doc)
    ref = tasks_doc.get("review_from")
    if ref and not dta.git_ok(base, "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"):
        raise Refused(f"'review_from' {ref!r} is not a commit or branch of this project")
    given = tasks_doc["tasks"]
    tasks = [planned(t) for t in given]
    found = edges(given, tasks_doc.get("append_only") or ())
    for t in tasks:
        t["depends_on"] = [e["after"] for e in found if e["task"] == t["id"] and e["kind"] != "soft"]
        for key, kind in (("file_after", "files"), ("soft_after", "soft")):
            linked = [e["after"] for e in found if e["task"] == t["id"] and e["kind"] == kind]
            if linked:
                t[key] = linked
    old = {t["id"]: t for t in (old_plan or {}).get("tasks", [])}
    same = set()
    for t in tasks:
        was = old.get(t["id"])
        if was and all(was.get(k) == t.get(k) for k in ("title", "work", "allowed_paths", "weight", "effort")):
            same.add(t["id"])
            t.update({k: was[k] for k in CARRIED if k in was})
    reviews = [t for t in old.values() if t.get("work", t.get("kind")) == "review"
               and (t.get("reviews") == "branch" or t.get("reviews") in same)]
    plan = {k: (old_plan or {})[k] for k in KEPT if k in (old_plan or {})}
    plan.update({k: tasks_doc[k] for k in DECLARED if k in tasks_doc})
    if (old_plan or {}).get("start"):
        plan["start"] = old_plan["start"]
    by_id = {t["id"]: t for t in tasks}

    def current(review):
        rid, target = review["id"], review.get("reviews")
        if target == "branch" and any(t["id"] not in same for t in tasks):
            return False        # a writer may change, and the reviewer must be another vendor
        want = steps.review_settings(plan, rid, target, by_id.get(target, {}))
        return all(review.get(k) == want.get(k) for k in steps.REVIEW_KEYS)

    return {**plan, "base": base, "tasks": tasks + [r for r in reviews if current(r)], "edges": found}


def apply(topic):
    """Rebuild plan.json from tasks.json. Returns the ids added or changed. A task that ran stays."""
    old = dta.read_json(topic / "plan.json", default={})
    base = old.get("base") or dta.git_text(topic, "rev-parse", "--show-toplevel")
    plan = build_plan(dta.read_json(topic / "tasks.json"), old, base)
    if "start" not in plan and dta.git_ok(base, "rev-parse", "HEAD"):
        plan["start"] = dta.git_text(base, "rev-parse", "HEAD")     # where the run began, for the code review
    was = {t["id"]: t for t in old.get("tasks", [])}
    now = {t["id"]: i for i, t in enumerate(plan["tasks"])}
    for tid, before in was.items():
        if not dta.ledger(topic, tid)["runs"]:
            continue
        if before.get("work", before.get("kind")) == "review":
            if tid not in now:          # a review that ran stays
                if before.get("reviews") == "branch":      # one of the whole change takes the plan's settings again
                    fresh = steps.review_settings(plan, tid, "branch", {})
                    if before.get("review_model") != fresh.get("review_model") or before.get("effort") != fresh.get("effort"):
                        before = {k: v for k, v in before.items() if k != "rows"}
                    before = {**{k: v for k, v in before.items() if k not in steps.REVIEW_KEYS}, **fresh}
                plan["tasks"].append(before)
            continue
        after = plan["tasks"][now[tid]] if tid in now else None
        paths = before.get("allowed_paths", [])
        split = tid in store.topic_state(topic).get("split", []) \
            and dta.last_run(topic, tid).get("review") != "passed"
        if split and after is not None:
            paths = [x for x in paths if dta.path_allowed(x, after.get("allowed_paths", []))]
        if after is None or after["work"] != before.get("work") \
                or any(not dta.path_allowed(x, after.get("allowed_paths", [])) for x in paths):
            raise Refused(f"{tid} already ran: it cannot be removed, changed to other work or lose files; "
                          "add a new task instead")
        plan["tasks"][now[tid]] = {**before, "depends_on": after["depends_on"], "weight": after["weight"],
                                   "estimate_min": after["estimate_min"],
                                   **({"allowed_paths": after["allowed_paths"]} if paths else {})}
    changed = [t["id"] for t in plan["tasks"] if t.get("work") != "review" and t.get("kind") != "review"
               and any(was.get(t["id"], {}).get(k) != t.get(k) for k in ("title", "work", "allowed_paths"))]
    dta.write_json(topic / "plan.json", plan)
    return changed


def checkpoints(rounds):
    """Where to stop in process mode 4: close a group at the end of a round once it holds 5 tasks or 60 minutes.
    rounds: [[(task id, minutes)]]. Returns the last id of every group except the final one."""
    out, count, minutes = [], 0, 0
    for i, members in enumerate(rounds):
        count += len(members)
        minutes += max((m for _, m in members), default=0)
        if (count >= 5 or minutes >= 60) and i + 1 < len(rounds):
            out.append(members[-1][0])
            count, minutes = 0, 0
    return out
