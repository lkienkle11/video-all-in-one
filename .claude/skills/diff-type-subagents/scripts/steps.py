"""Work types, "who does this step" and model recommendation for diff-type-subagents (standard library only).

A recommendation uses only facts on this machine: proven capabilities, the tier the user confirmed,
review results recorded by dta.py, and the limits and preferences in policy.json. No vendor is assumed to be better.
"""
import json
import re
from collections import Counter
from pathlib import Path

import machine
from machine import TIERS, Refused

SKILL_DIR = Path(__file__).resolve().parent.parent
DECIDERS = ["delegate", "self", "compare"]

# output: where a writer writes. repo = allowed paths in the project (worktrees under C/D);
# draft = its own folder under the topic, never a worktree, published into the project only on the user's word.
WORK = {
    "code":     {"kind": "write", "output": "repo",  "caps": ["read", "write", "run"], "en": "code"},
    "docs":     {"kind": "write", "output": "repo",  "caps": ["write"], "en": "docs"},
    "writing":  {"kind": "write", "output": "draft", "caps": ["write"], "en": "writing"},
    "spec":     {"kind": "write", "output": "draft", "caps": ["write"], "en": "spec"},
    "plan":     {"kind": "write", "output": "draft", "caps": ["write"], "en": "plan"},
    "design":   {"kind": "write", "output": "draft", "caps": ["write"], "en": "design", "taste": True},
    "mockup":   {"kind": "write", "output": "draft", "caps": ["write"], "en": "mockup", "taste": True},
    "research": {"kind": "research", "output": None, "caps": ["read"], "en": "research"},
    "review":   {"kind": "review", "output": None, "caps": ["read"], "en": "review"},
}


def label(work):
    return WORK[work]["en"]


def rubric(work):
    """The review checklist of one kind of work, from references/work-types.md."""
    text = (SKILL_DIR / "references" / "work-types.md").read_text(encoding="utf-8")
    found = re.search(rf"^## {work}\b[^\n]*\n(?:(?!^## ).*\n)*?```text\n(.*?)^```", text, flags=re.S | re.M)
    if not found:
        raise Refused(f"references/work-types.md has no checklist for '{work}'")
    return found.group(1).strip()


def self_row():
    host = machine.registry().get("host")
    if not host:
        return None
    return {"cli": "self", "model": host["name"], "effort": "-"}


# ---------------------------------------------------------------- decisions: who does a step
def decisions(topic):
    path = topic / "decisions.json"
    if not path.exists():
        return {"work": {}, "task": {}}
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise Refused(f"invalid JSON in {path}: {exc}")


def decision_for(topic, task):
    data = decisions(topic)
    return data["task"].get(task["id"]) or data["work"].get(task["work"]) or data["work"].get("*")


def check_decisions(topic, tasks, errors):
    """Every producing task needs the user's answer to 'who does it', and the plan must follow the answer."""
    compare = {}
    for t in tasks:
        if t["kind"] == "review":
            continue
        d = decision_for(topic, t)
        if not d:
            errors.append(f"{t['id']}: the user has not said who does this {t['work']} step "
                          f"(dta.py ask --topic ..., then dta.py decide)")
            continue
        mine = t.get("by", "delegate")
        if d["by"] == "self" and mine != "self":
            errors.append(f"{t['id']}: the user said the chatting agent does it: set \"by\": \"self\" and remove rows")
        elif d["by"] != "self" and mine == "self":
            errors.append(f"{t['id']}: the user chose '{d['by']}', the plan says self")
        elif d["by"] == "delegate" and d["models"]:
            first = f"{t['rows'][0]['cli']}:{t['rows'][0]['model']}"
            if first not in d["models"]:
                errors.append(f"{t['id']}: the user chose {', '.join(d['models'])}, row 0 is {first}")
        elif d["by"] == "compare":
            compare.setdefault((t["work"], tuple(d["models"])), []).append(t)
    for t in tasks:
        targets = [t] if t["kind"] != "review" else \
            [w for w in tasks if w["kind"] != "review" and t.get("reviews") in (w["id"], "branch")]
        limit = named_limit(topic, targets)
        for row in t.get("rows") or []:
            key = f"{row['cli']}:{row['model']}"
            if limit and row["cli"] != "self" and key not in limit:
                errors.append(f"{t['id']}: the user named only {', '.join(sorted(limit))}; {key} is not one of them")
    for (work, models), group in compare.items():
        have = {f"{t['rows'][0]['cli']}:{t['rows'][0]['model']}" for t in group if t.get("variant_of")}
        if not set(models) <= have or len({t.get("variant_of") for t in group}) != 1:
            errors.append(f"compare {work}: write one task per model ({', '.join(models)}), each with the same "
                          "\"variant_of\" and that model in row 0")


def named_limit(topic, targets):
    """The models the user named for these tasks, when they cover two vendors or more: then nobody else writes,
    reviews or stands by. One vendor only limits the writer, so that another vendor can still review."""
    named = set()
    for t in targets:
        d = decision_for(topic, t)
        if d and d["by"] == "delegate":
            named |= set(d["models"])
    return named if len({family_of(k.split(":")[0]) for k in named}) > 1 else None


# ---------------------------------------------------------------- recommendation
def track(entry, work):
    s = entry.get("score", {}).get(work, {})
    total = s.get("first", 0) + s.get("fixed", 0) + s.get("rejected", 0)
    return s, total


def family_of(cli):
    if cli in ("host", "self"):
        return machine.registry().get("host", {}).get("family", "host")
    return machine.adapters().get(cli, {}).get("family", cli)


def candidates(base, work, weight, caps=None, exclude_family=None):
    """Usable, confirmed models that proved what the work needs, best first, each with the reason."""
    caps = caps or WORK[work]["caps"] + (["read_outside"] if WORK[work]["output"] == "draft" else [])
    prefer = machine.policy()["prefer"].get(work, [])
    want = TIERS.index(weight)
    out = []
    data = machine.registry()
    for key in sorted(data["models"]):
        info = machine.model_info(key)
        if not info.get("selected") or key.split(":")[0] not in data["picked"]:
            continue                                  # only what the user picked for this delegation
        if info.get("status") != "usable" or not info.get("confirmed") or machine.forbidden_model(key):
            continue
        if any(info.get("caps", {}).get(c) != "yes" for c in caps):
            continue
        family = family_of(key.split(":")[0])
        if family == exclude_family:
            continue
        tier = TIERS.index(info.get("tier", "Small"))
        if tier < want:
            continue
        s, total = track(info, work)
        rate = s.get("first", 0) / total if total else 0
        bucket = 1 if total < 2 else 0 if rate >= 0.7 else 2 if rate < 0.5 else 1
        why = []
        if key in prefer:
            why.append("your stated preference for this kind")
        first = f"{s.get('first', 0)}/{total}"
        why.append(f"passed first review {first}" if total
                   else "no review result for this kind yet")
        why.append(f"tier {info.get('tier', 'Small')} " + ("fits" if tier == want
                                                           else "above need"))
        rank = (prefer.index(key) if key in prefer else 99, bucket, tier - want, -s.get("first", 0), key)
        out.append({"key": key, "family": family, "why": "; ".join(why), "rank": rank, "proven": bool(total or key in prefer)})
    return sorted(out, key=lambda c: c["rank"])


def two(found):
    """Best candidate and the best one from another vendor."""
    if not found:
        return None, None
    other = next((c for c in found[1:] if c["family"] != found[0]["family"]), found[1] if len(found) > 1 else None)
    return found[0], other


def reviewer_for(base, weight, doer_family):
    found = candidates(base, "review", weight, caps=["read"], exclude_family=doer_family)
    return found[0] if found else None


# ---------------------------------------------------------------- splitting a plan
EFFORT_FOR = {"Small": "low", "Medium": "medium", "Heavy": "high", "Very heavy": "xhigh"}
EFFORTS = ["low", "medium", "high", "xhigh", "max", "ultra"]


def effort_for(key, weight):
    """The level of the task's weight, or the nearest one the model has that policy.json does not ban."""
    banned = machine.policy()["banned_efforts"]
    have = [e for e in machine.model_info(key).get("efforts") or [] if e in EFFORTS and e not in banned]
    if not have:
        return "-"
    want = EFFORTS.index(EFFORT_FOR[weight])
    return min(have, key=lambda e: (abs(EFFORTS.index(e) - want), EFFORTS.index(e) < want))


def pick(found, load, spread):
    """require: the vendor with the least work goes first. prefer: only among equally ranked. off: best rank."""
    if spread == "off":
        return found[0]
    if spread == "prefer":
        return min(found, key=lambda c: (c["rank"][:3], load[c["family"]], load[c["key"]], c["rank"]))
    return min(found, key=lambda c: (load[c["family"]], load[c["key"]], c["rank"]))


def row_of(candidate, weight, role=None):
    cli, model = candidate["key"].split(":", 1)
    row = {"role": role} if role else {}
    return {**row, "cli": cli, "model": model, "effort": effort_for(candidate["key"], weight)}


def set_chain(task, first, pool, weight):
    """Primary, then another model of the same vendor, then the lowest enough tier of another vendor."""
    rows = [row_of(first, weight)]
    model = first["key"].split(":", 1)[1]
    for role, found in (("sibling", [c for c in pool if c["family"] == first["family"]
                                     and c["key"].split(":", 1)[1] != model]),
                        ("cross", sorted((c for c in pool if c["family"] != first["family"]),
                                         key=lambda c: (c["rank"][2], c["rank"])))):
        task.pop(f"no_{role}_reason", None)
        if found:
            rows.append(row_of(found[0], weight, role))
        else:
            task[f"no_{role}_reason"] = "no other model on this machine fits"
    # the task's own 'effort' was said for the first model, so backups keep the one from the weight;
    # a model that lacks that level keeps its own too
    want = task.get("effort")
    if want and want not in machine.policy()["banned_efforts"]:
        if want in (machine.model_info(first["key"]).get("efforts") or []):
            rows[0]["effort"] = want
    task["rows"] = rows


# what the plan or a task may say about a review; a changed value gets the review assigned again
REVIEW_KEYS = ("estimate_min", "effort", "review_model", "depends_on")


def review_settings(plan, rid, target, task):
    """The declared minutes, effort and model of one review. A code review step comes before the final review."""
    if target == "branch":
        cr = rid == "CR"      # the code review may name its own model and effort
        out = {"estimate_min": cr and plan.get("code_review_min") or plan.get("final_review_min"),
               "effort": cr and plan.get("code_review_effort") or plan.get("final_review_effort"),
               "review_model": cr and plan.get("code_review_model") or plan.get("final_review_model"),
               "depends_on": ["CR"] if rid == "RF" else None}
    else:
        out = {"estimate_min": task.get("review_min"), "effort": task.get("review_effort"),
               "review_model": task.get("review_model")}
    return {k: v for k, v in out.items() if v}


def has_review(cli):
    return bool(machine.adapters().get(cli, {}).get("review"))


def wanted_reviews(plan, producing):
    """The review entries a plan needs: one per writing task, then the reviews of the whole change."""
    writes = [t for t in producing if WORK[t["work"]]["kind"] == "write"]
    wanted = [(f"R{t['id']}", t["id"], t) for t in writes if not t.get("no_review_reason")]
    if writes and not plan.get("no_final_review_reason"):
        wanted += [(rid, "branch", {}) for rid in ("CR", "RF")]       # both always: the code review is never left out
    return [{"id": rid, "work": "review", "reviews": target, **review_settings(plan, rid, target, task)}
            for rid, target, task in wanted]


def missing_reviews(plan):
    """The review entries the plan needs and does not hold."""
    tasks = plan["tasks"]
    made = [t for t in tasks if t.get("work", t.get("kind")) == "review"]
    covered = {(t.get("reviews"), t.get("id") == "CR") for t in made}
    producing = [t for t in tasks if t not in made]
    return [r for r in wanted_reviews(plan, producing) if (r["reviews"], r["id"] == "CR") not in covered]


def split(topic, raw, base, again=False, ask_first=True):
    """Give every task of a plan a writer and a reviewer, spread over vendors as policy.json says.
    Returns (plan, {task id: why nobody could be given}). Rows already written are kept unless again=True."""
    plan = json.loads(json.dumps(raw))
    plan.setdefault("base", base)
    tasks = plan.setdefault("tasks", [])
    spread = machine.policy()["spread"]
    for t in tasks:
        t.setdefault("work", t.get("kind") if t.get("kind") in ("research", "review")
                     else "docs" if t.get("writes_code") is False else "code")
        if t["work"] not in WORK:
            raise Refused(f"{t.get('id')}: work must be one of {list(WORK)}")
        if again and t.get("by") != "self" and not t.get("variant_of"):
            for key in ("rows", "independence"):
                t.pop(key, None)
    by_id = {t["id"]: t for t in tasks}
    producing = [t for t in tasks if WORK[t["work"]]["kind"] != "review"]
    writing, reviewing, problems = Counter(), Counter(), {}

    def count(load, row):
        load[family_of(row["cli"])] += 1
        load[f"{row['cli']}:{row['model']}"] += 1

    for t in tasks:
        if t.get("rows"):
            count(reviewing if t["work"] == "review" else writing, t["rows"][0])

    for t in sorted(producing, key=lambda t: -TIERS.index(t.get("weight", "Medium"))):
        t.setdefault("weight", "Medium")
        decision = decision_for(topic, t)
        if not decision and ask_first:
            raise Refused(f"{t['id']}: the user has not said who does it: dta.py ask, then dta.py decide")
        if decision and decision["by"] == "self":
            t["by"] = "self"
        if decision and decision.get("no_review"):
            t.setdefault("no_review_reason", decision["quote"])
        if t.get("by") == "self" or t.get("rows"):
            continue
        info = WORK[t["work"]]
        caps = list(info["caps"])
        if info["output"] == "draft" or any(by_id.get(d, {}).get("work") in WORK
                                            and WORK[by_id[d]["work"]]["output"] == "draft"
                                            for d in t.get("depends_on", [])):
            caps.append("read_outside")
        if t.get("web") or t.get("deep"):
            caps.append("web")
        caps += t.get("extra_needs", []) + (["run_read"] if t.get("run") and info["kind"] != "write" else [])
        pool = candidates(base, t["work"], t["weight"], caps=caps)
        named = decision["models"] if decision else []
        found = [c for c in pool if not named or c["key"] in named]
        if not found:
            problems[t["id"]] = f"no confirmed model for {t['work']}, {t['weight']}" \
                                + (f" among {', '.join(named)}" if named else "")
            continue
        first = pick(found, writing, spread)
        set_chain(t, first, found if named_limit(topic, [t]) else pool, t["weight"])
        count(writing, t["rows"][0])
        t.setdefault("why", f"split by script (spread {spread}): {first['why']}")

    kind = lambda t: WORK[t["work"]]["kind"]
    writes = [t for t in producing if kind(t) == "write"]
    # one review per writing task; the whole change may have two: the code review and the final review
    covered = {(t.get("reviews"), t.get("id") == "CR") for t in tasks if t["work"] == "review"}
    for review in wanted_reviews(plan, producing):
        if (review["reviews"], review["id"] == "CR") not in covered:
            if review["id"] in by_id:
                raise Refused(f"cannot add the review of {review['reviews']}: the id {review['id']} is taken")
            tasks.append(review)

    for t in [t for t in tasks if t["work"] == "review"]:
        t.setdefault("kind", "review")
        targets = [w for w in producing if t["reviews"] in (w["id"], "branch") and (t["reviews"] != "branch" or w in writes)]
        if not targets:
            continue
        worst = max(targets, key=lambda w: TIERS.index(w["weight"]))
        t.setdefault("weight", worst["weight"])
        # the plan may set the final review's effort for this run only; a changed value picks its rows again
        want = review_settings(plan, t["id"], "branch", {}).get("effort")
        if t["reviews"] == "branch" and t.get("effort") != want:
            t.pop("rows", None)
            t.pop("effort", None)
            if want:
                t["effort"] = want
        if t.get("rows") or t.get("by") == "self":
            continue
        if worst.get("by") == "self":
            family = family_of("self")
        elif worst.get("rows"):
            family = family_of(worst["rows"][0]["cli"])
        else:
            problems[t["id"]] = f"{worst['id']} has no writer yet"
            continue
        caps = ["read"] + (["read_outside"] if any(WORK[w["work"]]["output"] == "draft" for w in targets) else [])
        limit = named_limit(topic, targets)
        own = t["id"] == "CR"       # the code review prefers the vendor's own command; a vendor without one reads instead
        allowed = lambda found: [c for c in found if not limit or c["key"] in limit]
        own_first = lambda found: [c for c in found if has_review(c["key"].split(":", 1)[0])] or found if own else found
        found = own_first(allowed(candidates(base, "review", t["weight"], caps=caps, exclude_family=family)))
        if t.get("review_model"):
            found = [c for c in found if c["key"] == t["review_model"]]
            if not found:       # the user named this reviewer: the writer's vendor is allowed, and warned about
                found = [c for c in allowed(candidates(base, "review", t["weight"], caps=caps))
                         if c["key"] == t["review_model"]]
                if found:
                    t["independence"] = "low"
            if not found:
                problems[t["id"]] = f"{t['review_model']} cannot review {t['reviews']} (confirmed, strong enough)"
                continue
        if not found:
            found = own_first(allowed(candidates(base, "review", t["weight"], caps=caps)))
            if not found:
                problems[t["id"]] = f"no confirmed model can review at {t['weight']}"
                continue
            t["independence"] = "low"
        first = pick(found, reviewing, spread)
        set_chain(t, first, found, t["weight"])
        if t["id"] == "RF" and plan.get("code_review_min"):
            for row in t["rows"]:       # the vendor's own review already ran as CR; this one reads the brief
                row["review_method"] = "manual"
        count(reviewing, t["rows"][0])
        t.setdefault("why", "split by script: another vendor than the writer")
        if own and not has_review(t["rows"][0]["cli"]):
            t["why"] += f"; {t['rows'][0]['cli']} has no review command of its own, so it reads the whole change as a manual review"
    return plan, problems


# ---------------------------------------------------------------- scores and preferences
def record_score(key, work, outcome):
    data = machine.registry()
    m = data["models"].get(key)
    if m is None:
        return
    s = m.setdefault("score", {}).setdefault(work, {"first": 0, "fixed": 0, "rejected": 0})
    s[outcome] += 1
    machine.save_data("machine.json", data)


def add_preference(work, key):
    if work not in WORK:
        raise Refused(f"--work must be one of {list(WORK)}")
    if key not in machine.registry()["models"]:
        raise Refused(f"{key} is not in the machine registry")
    prefer = dict(machine.policy()["prefer"])
    prefer[work] = [key] + [k for k in prefer.get(work, []) if k != key]
    machine.save_policy(prefer=prefer)
