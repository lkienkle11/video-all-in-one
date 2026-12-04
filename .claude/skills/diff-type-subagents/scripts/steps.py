"""Work types, "who does this step" and model recommendation for diff-type-subagents (standard library only).

A recommendation uses only facts on this machine: proven capabilities, the tier the user confirmed,
review results recorded by dta.py, and preferences the user stated. No vendor is assumed to be better.
"""
import json
import re
from pathlib import Path

import machine
from machine import TIERS, Refused

SKILL_DIR = Path(__file__).resolve().parent.parent
DECIDERS = ["delegate", "self", "compare"]

# output: where a writer writes. repo = allowed paths in the project (worktrees under C/D);
# draft = its own folder under the topic, never a worktree, published into the project only on the user's word.
WORK = {
    "code":     {"kind": "write", "output": "repo",  "caps": ["write", "run"], "vi": "viết code", "en": "code"},
    "docs":     {"kind": "write", "output": "repo",  "caps": ["write"], "vi": "cập nhật docs", "en": "docs"},
    "writing":  {"kind": "write", "output": "draft", "caps": ["write"], "vi": "viết văn, nội dung", "en": "writing"},
    "spec":     {"kind": "write", "output": "draft", "caps": ["write"], "vi": "viết spec", "en": "spec"},
    "plan":     {"kind": "write", "output": "draft", "caps": ["write"], "vi": "lập plan", "en": "plan"},
    "design":   {"kind": "write", "output": "draft", "caps": ["write"], "vi": "thiết kế", "en": "design", "taste": True},
    "mockup":   {"kind": "write", "output": "draft", "caps": ["write"], "vi": "dựng mockup", "en": "mockup", "taste": True},
    "research": {"kind": "research", "output": None, "caps": ["read"], "vi": "nghiên cứu", "en": "research"},
    "review":   {"kind": "review", "output": None, "caps": ["read"], "vi": "review", "en": "review"},
}


def label(work, vi=True):
    return WORK[work]["vi" if vi else "en"]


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
    for (work, models), group in compare.items():
        have = {f"{t['rows'][0]['cli']}:{t['rows'][0]['model']}" for t in group if t.get("variant_of")}
        if not set(models) <= have or len({t.get("variant_of") for t in group}) != 1:
            errors.append(f"compare {work}: write one task per model ({', '.join(models)}), each with the same "
                          "\"variant_of\" and that model in row 0")


# ---------------------------------------------------------------- recommendation
def track(entry, work):
    s = entry.get("score", {}).get(work, {})
    total = s.get("first", 0) + s.get("fixed", 0) + s.get("rejected", 0)
    return s, total


def candidates(base, work, weight, caps=None, exclude_family=None):
    """Usable, confirmed models that proved what the work needs, best first, each with the reason."""
    caps = caps or WORK[work]["caps"] + (["read_outside"] if WORK[work]["output"] == "draft" else [])
    prefer = machine.recommend().get("prefer", {}).get(work, [])
    want = TIERS.index(weight)
    out = []
    for key in sorted(machine.registry()["models"]):
        info = machine.model_info(key, base)
        if info.get("status") != "usable" or not (info.get("confirmed") or info.get("with_grant")):
            continue
        if any(info.get("caps", {}).get(c) != "yes" for c in caps):
            continue
        cli = key.split(":")[0]
        family = (machine.registry().get("host", {}).get("family", "host") if cli == "host"
                  else machine.adapters().get(cli, {}).get("family", cli))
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
            why.append(machine.tr("your stated preference for this kind", "bạn từng chốt ưu tiên cho loại việc này"))
        first = f"{s.get('first', 0)}/{total}"
        why.append(machine.tr(f"passed first review {first}", f"qua review lần đầu {first}") if total
                   else machine.tr("no review result for this kind yet", "chưa có kết quả review loại việc này"))
        why.append(f"tier {info.get('tier', 'Small')} " + (machine.tr("fits", "vừa đủ") if tier == want
                                                           else machine.tr("above need", "cao hơn mức cần")))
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
    rec = machine.recommend()
    order = rec.setdefault("prefer", {}).get(work, [])
    rec["prefer"][work] = [key] + [k for k in order if k != key]
    machine.save_data("recommend.json", rec)
