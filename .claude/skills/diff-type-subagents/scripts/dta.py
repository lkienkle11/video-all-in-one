#!/usr/bin/env python3
"""Mechanical gates for diff-type-subagents. Standard library only.

Start every turn with 'step': it prints the one next action. Every command prints what it checked.
Exit 0 = allowed/passed, exit 1 = refused/failed. A refusal is a stop: fix the cause or ask the user.
"""
import argparse
import datetime as dt
import fnmatch
import hashlib
import json
import os
import re
import shlex
import signal
import subprocess
import sys
import time
from pathlib import Path

import machine
import steps
import timing
from machine import Refused, now, TIERS

SKILL_DIR = Path(__file__).resolve().parent.parent
ME = Path(__file__).resolve()
STATIC_START = "<!-- plan:rest -->"
PLAN_START, PLAN_END = "<!-- plan:start -->", "<!-- plan:end -->"
STRATEGIES = ["sequential", "parallel", "worktree", "worktree-parallel"]
RESUME_MAX = 2         # resumes of the same row after a timeout, then ask
SERVER_WAIT_S = 120    # wait before retrying the same row after a server error
PER_MODEL_LIMIT = 2    # active runs of one (cli, model), to avoid 429
LAUNCH_FAIL_S = 60     # a failure faster than this, with no change, is a launch error
REASONS = ["rate-limit", "quota", "server", "timeout", "stuck", "auth", "model", "launch", "error", "wrong-mode"]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read_json(path, default=None):
    if not path.exists():
        if default is None:
            raise Refused(f"missing file: {path}")
        return default
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise Refused(f"invalid JSON in {path}: {exc}")


def write_text(path, text):
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)


def write_json(path, data):
    write_text(path, json.dumps(data, indent=2, ensure_ascii=False) + "\n")


# ---------------------------------------------------------------- skill hash
def covered_files(skill_dir):
    main = skill_dir / "SKILL.md"
    if not main.is_file():
        raise Refused(f"no SKILL.md in {skill_dir}")
    text = re.sub(r"^(```|~~~).*?^\1[^\n]*$", "", main.read_text(encoding="utf-8"),
                  flags=re.S | re.M)
    links = re.findall(r"\]\(([^)\s]+)\)", text)
    ticked = [t for t in re.findall(r"`([^`\s]+)`", text) if "/" in t]
    # a path inside an example command (a code span with spaces) is not a file the reader must open
    prose = re.sub(r"`[^`\n]*`", lambda m: " " if re.search(r"\s", m.group()) else m.group(), text)
    bare = re.findall(r"(?<![\w/`(.])((?:references|scripts|assets|templates|examples)/[^\s`)\]]+)", prose)
    files, notes = {"SKILL.md"}, []
    refs = [(r, True) for r in links + bare]
    refs += [(r, bool(re.match(r"(\./)?(references|scripts|assets|templates|examples)/", r))) for r in ticked]
    for raw, required in refs:
        ref = raw.split("#")[0].rstrip(".,;:!?\"'")
        if not ref or "://" in ref or ref.startswith(("/", "~", "mailto:")) or any(c in ref for c in "<>*{}$"):
            continue
        target = Path(os.path.normpath(skill_dir / ref))
        if not str(target).startswith(str(skill_dir) + os.sep):
            notes.append(f"outside the skill folder, not covered: {ref}")
            continue
        if not target.exists():
            if required:
                raise Refused(f"skill {skill_dir.name}: referenced file is missing: {ref}")
            notes.append(f"backticked path with no file, ignored: {ref}")
            continue
        if target.is_file():
            files.add(target.relative_to(skill_dir).as_posix())
    return sorted(files, key=lambda s: s.encode()), notes


def skill_hash(path):
    p = Path(path).expanduser()
    if p.is_symlink() and not p.exists():
        raise Refused(f"dangling symlink or symlink loop: {p}")
    real = Path(os.path.realpath(p))
    files, notes = covered_files(real)
    body = "".join(f"{sha((real / f).read_bytes())}  {f}\n" for f in files)
    return {"real_path": str(real), "hash": sha(body.encode()), "covered": files, "notes": notes}


# ---------------------------------------------------------------- git
def git(cwd, *args):
    out = subprocess.run(["git", "-C", str(cwd), *args], capture_output=True)
    if out.returncode != 0:
        msg = (out.stderr or out.stdout).decode(errors="replace").strip()
        raise Refused(f"git {' '.join(args)} failed in {cwd}: {msg}")
    return out.stdout


def git_text(cwd, *args):
    return git(cwd, *args).decode(errors="replace").strip()


def git_ok(cwd, *args):
    return subprocess.run(["git", "-C", str(cwd), *args], capture_output=True).returncode == 0


def dirty(cwd):
    raw = git(cwd, "status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames")
    return [r[3:] for r in raw.decode(errors="surrogateescape").split("\0") if r]


def snapshot(cwd):
    cwd = Path(os.path.realpath(cwd))
    top = Path(git_text(cwd, "rev-parse", "--show-toplevel"))
    head = git_text(top, "rev-parse", "HEAD")
    branch = git_text(top, "branch", "--show-current")
    raw = git(top, "status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames")
    files = {}
    for rec in raw.decode(errors="surrogateescape").split("\0"):
        if not rec:
            continue
        state, name = rec[:2], rec[3:]
        f = top / name
        if f.is_symlink():
            digest = "link:" + os.readlink(f)
        elif f.is_file():
            digest = sha(f.read_bytes())
        else:
            digest = "absent"
        index = git(top, "ls-files", "-s", "--", name).decode(errors="replace").strip()
        files[name] = [state, digest, index]
    return {"top": str(top), "head": head, "branch": branch, "files": files}


def tree(folder):
    """Every file under a draft folder with its digest."""
    folder, out = Path(folder), {}
    for f in sorted(folder.rglob("*")) if folder.is_dir() else []:
        if f.is_symlink():
            out[f.relative_to(folder).as_posix()] = "link:" + os.readlink(f)
        elif f.is_file():
            out[f.relative_to(folder).as_posix()] = sha(f.read_bytes())
    return out


def tree_digest(files):
    return sha(json.dumps(files, sort_keys=True).encode())


def changed_paths(before, after):
    names = set(before["files"]) | set(after["files"])
    return sorted(n for n in names if before["files"].get(n) != after["files"].get(n))


def path_allowed(name, patterns):
    for pat in patterns:
        pat = pat.strip()
        if pat.endswith("/") and name.startswith(pat):
            return True
        if name == pat or fnmatch.fnmatchcase(name, pat):
            return True
    return False


# ---------------------------------------------------------------- plan
def uses_worktrees(plan):
    return plan.get("strategy") in ("worktree", "worktree-parallel")


def budget(plan, task):
    """Minutes of a task: its estimate, which is also the limit."""
    return timing.estimate(task)


def needs(task):
    """Capabilities a row must have proven for this task."""
    web = ["web"] if task.get("web") or task.get("deep") else []
    extra = task.get("extra_needs", [])
    if task["kind"] == "write":
        return list(dict.fromkeys(steps.WORK[task["work"]]["caps"] + web + extra))
    return list(dict.fromkeys(["read"] + web + (["run_read"] if task.get("run") else []) + extra))


def work_name(task, vi=True):
    if task["kind"] == "research" and task.get("deep"):
        return "nghiên cứu sâu" if vi else "deep research"
    if task["kind"] == "review":
        return "review"
    return steps.label(task["work"], vi)


def repo_writer(task):
    """Writes into the project (needs isolation), as opposed to a draft folder or nothing."""
    return task["writes"] and not task.get("draft")


family_of = steps.family_of


def method_of(row):
    if row.get("review_method"):
        return row["review_method"]
    return "builtin" if row["cli"] not in ("host", "self") and machine.adapters().get(row["cli"], {}).get("review") \
        else "manual"


def check_chain(task, errors):
    tid, rows = task.get("id"), task.get("rows") or []
    if not rows or rows[0]["cli"] == "self":
        return
    first = rows[0]
    roles = ["primary"] + [r.get("role") for r in rows[1:]]
    for i, row in enumerate(rows[1:], 1):
        if row.get("role") not in ("sibling", "cross"):
            errors.append(f"{tid}: row {i} needs role 'sibling' (same vendor, other model) or 'cross' (other vendor)")
        elif row["role"] == "sibling":
            if row["family"] != first["family"]:
                errors.append(f"{tid}: row {i} is a sibling but its vendor differs from row 0")
            if row.get("model") == first.get("model"):
                errors.append(f"{tid}: row {i} is a sibling with the same model as row 0; another effort of the "
                              "same model does not escape that model's rate limit")
        elif row["family"] == first["family"]:
            errors.append(f"{tid}: row {i} is 'cross' but has the same vendor as row 0")
    if roles[1:] != sorted(roles[1:], key=lambda r: r != "sibling"):
        errors.append(f"{tid}: list sibling rows before cross rows")
    if "sibling" not in roles and not task.get("no_sibling_reason"):
        errors.append(f"{tid}: no sibling row; add one or write 'no_sibling_reason'")
    if "cross" not in roles and not task.get("no_cross_reason"):
        errors.append(f"{tid}: no cross-vendor row; add one or write 'no_cross_reason'")


def check_row(plan, task, i, row, errors):
    """The row must name a model that was probed on this machine, confirmed, and able to do the work."""
    tid, key = task["id"], f"{row['cli']}:{row['model']}"
    if row["cli"] == "self":
        return
    banned = machine.forbidden_model(key)
    if banned:
        errors.append(f"{tid}: row {i}: {key} is forbidden by policy.json ('{banned}')")
    if row["effort"] in machine.policy()["banned_efforts"] and not task.get("effort_quote"):
        errors.append(f"{tid}: row {i}: effort '{row['effort']}' is banned by policy.json. "
                      "Ask the user; only their words go into 'effort_quote'")
    info = machine.model_info(key)
    if info is None:
        errors.append(f"{tid}: row {i}: {key} is not in the machine registry (machine.py select, probe)")
        return
    if info.get("status") != "usable":
        errors.append(f"{tid}: row {i}: {key} is '{info.get('status')}', not usable")
        return
    if not info.get("confirmed"):
        errors.append(f"{tid}: row {i}: {key} was not confirmed by the user (machine.py report, confirm)")
    missing = [c for c in needs(task) if info.get("caps", {}).get(c) != "yes"]
    if missing:
        errors.append(f"{tid}: row {i}: {key} cannot do '{work_name(task, False)}': not proven: {', '.join(missing)}")
    if row["effort"] != "-" and info.get("efforts") and row["effort"] not in info["efforts"]:
        errors.append(f"{tid}: row {i}: effort '{row['effort']}' is not in {info['efforts']} of {key}")
    if TIERS.index(info.get("tier", "Small")) < TIERS.index(task["weight"]) and not task.get("tier_quote"):
        errors.append(f"{tid}: row {i}: {key} is tier {info.get('tier', 'Small')}, task is {task['weight']}. "
                      "Ask the user; only their words go into 'tier_quote'")
    if task["kind"] == "review":
        method = method_of(row)
        if method == "builtin" and not task.get("builtin_ok"):
            errors.append(f"{tid}: row {i}: a vendor's review command reads a code diff; use 'manual' or 'skill:<name>'")
        elif method == "builtin" and (row["cli"] == "host" or not machine.adapters().get(row["cli"], {}).get("review")):
            errors.append(f"{tid}: row {i}: {row['cli']} has no built-in review: use 'manual' or 'skill:<name>'")
        elif method not in ("builtin", "manual") and not method.startswith("skill:"):
            errors.append(f"{tid}: row {i}: review_method is builtin, manual or skill:<name>")


def load_plan(topic, strict=None):
    """strict checks every row against the machine registry (while drafting). An approved plan stays readable
    when one of its models is later refused by the vendor: the chosen row is checked again at launch."""
    if strict is None:
        strict = approval_state(topic) != "approved"
    raw = read_json(topic / "plan.json")
    plan = json.loads(json.dumps(raw))
    plan.setdefault("lang", machine.lang())
    for t in plan.get("tasks") or []:
        t["lang"] = plan["lang"]
    errors = []
    tasks = plan.get("tasks") or []
    if not tasks:
        errors.append("plan.json has no tasks")
    if not os.path.isabs(plan.get("base", "")):
        errors.append("'base' must be the absolute path of the user's working folder")
    ids = [t.get("id") for t in tasks]
    if len(ids) != len(set(ids)):
        errors.append("task ids are not unique")
    by_id = {t.get("id"): t for t in tasks}
    if plan.get("strategy") and (plan["strategy"] not in STRATEGIES or not plan.get("strategy_quote")):
        errors.append("'strategy' is set only by 'dta.py choose' with the user's words")
    for t in tasks:
        if not t.get("kind") and t.get("work") in steps.WORK:
            t["kind"] = steps.WORK[t["work"]]["kind"]
        if t.get("kind") == "write":
            t.setdefault("work", "code" if t.get("writes_code", True) else "docs")
        elif t.get("kind") in ("research", "review"):
            t.setdefault("work", t["kind"])
    for t in tasks:
        tid = t.get("id") or "?"
        if t.get("kind") not in ("research", "write", "review"):
            errors.append(f"{tid}: give 'work' ({', '.join(steps.WORK)})")
            continue
        if t["work"] not in steps.WORK or steps.WORK[t["work"]]["kind"] != t["kind"]:
            errors.append(f"{tid}: work '{t['work']}' does not fit kind '{t['kind']}'")
            continue
        t["writes"] = t["kind"] == "write"
        t["writes_code"] = t["work"] == "code"
        output = t.get("output") or steps.WORK[t["work"]]["output"]
        t["draft"] = t["writes"] and output == "draft"
        if t["writes"] and output not in ("repo", "draft"):
            errors.append(f"{tid}: output must be repo or draft")
        if t["work"] == "code" and t["draft"]:
            errors.append(f"{tid}: code is written in the project (output repo), not in a draft folder")
        if t["kind"] == "review":
            target = t.get("reviews")
            if target != "branch" and (target not in by_id or by_id[target].get("kind") == "review"):
                errors.append(f"{tid}: 'reviews' must be a task id or \"branch\"")
                continue
            if target != "branch":
                t.setdefault("weight", by_id[target].get("weight"))
            t.setdefault("title", f"review {target}")
        if t.get("by", "delegate") not in ("delegate", "self"):
            errors.append(f"{tid}: by is delegate or self")
        if t.get("by") == "self":
            row = steps.self_row()
            if t.get("rows") and any(r.get("cli") != "self" for r in t["rows"]):
                errors.append(f"{tid}: a step the chatting agent does itself has no rows")
            if not row:
                errors.append(f"{tid}: register the chatting agent first (machine.py host --name ... --family ...), "
                              "so its reviewer can be from another vendor")
            t["rows"] = [row or {"cli": "self", "model": "?", "effort": "-"}]
            t.setdefault("why", "user: the chatting agent does it")
        for key in ("id", "title", "weight", "rows", "why"):
            if t.get(key) in (None, "", []):
                errors.append(f"{tid}: missing '{key}'")
        if t.get("weight") not in timing.DEFAULTS:
            errors.append(f"{tid}: weight must be one of {list(timing.DEFAULTS)}")
        else:
            try:
                timing.estimate(t)
            except Refused as exc:
                errors.append(str(exc))
        if t["draft"]:
            if t.get("allowed_paths"):
                errors.append(f"{tid}: a draft step writes only in its own folder: remove allowed_paths "
                              "(or set output repo)")
            t["allowed_paths"] = []
        elif t["writes"] and not t.get("allowed_paths"):
            errors.append(f"{tid}: a writing task needs allowed_paths")
        for i, row in enumerate(t.get("rows") or []):
            if not row.get("cli") or not row.get("model"):
                errors.append(f"{tid}: row {i} needs 'cli' and 'model'")
            if row.get("cli") == "self" and t.get("by") != "self":
                errors.append(f"{tid}: row {i}: 'self' is set with \"by\": \"self\"")
            row.setdefault("effort", "-")
            row["family"] = family_of(row.get("cli", "?"))
            row["mode"] = "write" if t["writes"] else "read"
        for dep in t.get("depends_on", []):
            if dep not in by_id:
                errors.append(f"{tid}: unknown dependency {dep}")
    if errors:
        raise Refused("plan.json is not valid:\n  - " + "\n  - ".join(sorted(set(errors))))
    for t in tasks:
        if t["kind"] == "review":
            targets = [w for w in tasks if w["kind"] != "review" and
                       (w["id"] == t["reviews"] or (t["reviews"] == "branch" and w["writes"]))]
            t["target_works"] = list(dict.fromkeys(w["work"] for w in targets))
            t["builtin_ok"] = "code" in t["target_works"] and not any(w["draft"] for w in targets)
            t["taste"] = False
            if any(w["draft"] for w in targets):
                t["extra_needs"] = ["read_outside"] if t["reviews"] == "branch" else []
            for row in t["rows"]:
                if not row.get("review_method"):
                    row["review_method"] = method_of(row) if t["builtin_ok"] else "manual"
        elif any(by_id[d].get("draft") for d in t.get("depends_on", []) if d in by_id):
            t["extra_needs"] = ["read_outside"]
    for t in tasks:  # pilot: this model, effort and kind of work never passed a review on this vendor version
        for row in t["rows"] if t["kind"] != "review" and t.get("by") != "self" else []:
            info = machine.model_info(f"{row['cli']}:{row['model']}")
            if info is not None and f"{row['effort']}/{t['kind']}" not in info.get("passed", []):
                row["marks"] = list(dict.fromkeys(row.get("marks", []) + ["pilot"]))

    # review coverage and implied order
    reviewers = {}
    for t in tasks:
        if t["kind"] == "review":
            reviewers.setdefault(t["reviews"], []).append(t["id"])
    for t in tasks:
        if t["writes"] and t["id"] not in reviewers and not t.get("no_review_reason"):
            errors.append(f"{t['id']}: no code review task (kind review, reviews \"{t['id']}\"); add one, or "
                          "'no_review_reason' with the user's words")
    if any(t["writes"] for t in tasks) and "branch" not in reviewers and not plan.get("no_final_review_reason"):
        errors.append("no final review task (reviews \"branch\"); add one or write 'no_final_review_reason'")
    plain = [t["id"] for t in tasks if t["kind"] != "review"]
    for t in tasks:
        deps = list(t.get("depends_on", []))
        if t["kind"] == "review":
            deps += plain if t["reviews"] == "branch" else [t["reviews"]]
        t["depends_on"] = list(dict.fromkeys(deps))
    for t in tasks:
        extra = [r for d in t["depends_on"] for r in reviewers.get(d, [])
                 if r != t["id"] and not (t["kind"] == "review" and t["reviews"] == d)]
        t["depends_on"] = list(dict.fromkeys(t["depends_on"] + extra))

    if strict:
        steps.check_decisions(topic, tasks, errors)
    for t in tasks:
        tid = t["id"]
        for i, row in enumerate(t["rows"] if strict else []):
            check_row(plan, t, i, row, errors)
        check_chain(t, errors)
        if t["kind"] == "review":
            writers = [w for w in tasks if w["writes"] and t["reviews"] in ("branch", w["id"])]
            if writers:
                worst = max(writers, key=lambda w: TIERS.index(w["weight"]))
                family = worst["rows"][0]["family"]
                if any(r["family"] == family for r in t["rows"]) and t.get("independence") != "low":
                    errors.append(f"{tid}: a reviewer row has the writer's vendor of {worst['id']}; pick other vendors "
                                  "or mark independence 'low' and tell the user")

    _anc_memo = {}

    def ancestors(tid, seen=()):
        if tid in seen:
            errors.append(f"dependency cycle through {tid}")
            return set()
        if tid in _anc_memo:
            return _anc_memo[tid]
        out = set()
        for d in by_id.get(tid, {}).get("depends_on", []):
            out |= {d} | ancestors(d, seen + (tid,))
        _anc_memo[tid] = out
        return out

    anc = {i: ancestors(i) for i in by_id}
    writers = [t for t in tasks if repo_writer(t)]
    for i, a in enumerate(writers):
        for b in writers[i + 1:]:
            if a["id"] in anc.get(b["id"], set()) or b["id"] in anc.get(a["id"], set()):
                continue
            pa, pb = a.get("allowed_paths", []), b.get("allowed_paths", [])
            clash = [x for x in pa if path_allowed(x, pb)] + [y for y in pb if path_allowed(y, pa)]
            if clash:
                errors.append(f"{a['id']} and {b['id']} both write {sorted(set(clash))} "
                              "but neither depends on the other")
    if errors:
        raise Refused("plan.json is not valid:\n  - " + "\n  - ".join(sorted(set(errors))))
    return plan


def components(plan):
    """Workspaces: connected components of depends_on among tasks that live in git. A draft step has its own
    folder ('draft') and joins no group, but a dependency that passes through it still links the tasks on both
    sides. A read-only task with no code before it reads the project ('base') and links nothing. A task review
    lives with the task it reviews; the final review belongs to none."""
    tasks = [t for t in plan["tasks"]
             if t["kind"] != "review" and not t.get("draft") and (repo_writer(t) or code_before(plan, t))]
    parent = {t["id"]: t["id"] for t in tasks}

    def find(x):
        while parent[x] != x:
            x = parent[x]
        return x

    drafts = {t["id"]: t for t in plan["tasks"] if t.get("draft")}

    def anchors(task, seen):
        for d in task.get("depends_on", []):
            if d in parent:
                yield d
            elif d in drafts and d not in seen:
                seen.add(d)
                yield from anchors(drafts[d], seen)

    for t in tasks:
        for d in anchors(t, set()):
            parent[find(t["id"])] = find(d)
    names, out = {}, {}
    for t in tasks:
        out[t["id"]] = names.setdefault(find(t["id"]), f"w{len(names) + 1}")
    for t in plan["tasks"]:
        if t.get("draft"):
            out[t["id"]] = "draft"
        elif t["kind"] != "review":
            out.setdefault(t["id"], "base")
    for t in plan["tasks"]:
        if t["kind"] == "review":
            out[t["id"]] = out.get(t["reviews"], "final")
    return out


def waves(plan, strategy):
    """Planned rounds under a strategy, mechanical."""
    comp = components(plan)
    ceiling = machine.policy()["parallel_limit"]
    limit = min(int(plan.get("parallel_limit", ceiling)), ceiling)
    per_model = int(plan.get("per_model_limit", PER_MODEL_LIMIT))
    model = lambda t: (t["rows"][0]["cli"], t["rows"][0]["model"])
    left, done, out = list(plan["tasks"]), set(), []
    while left:
        members = []
        for t in left:
            if not set(t.get("depends_on", [])) <= done:
                continue
            if len(members) >= (1 if strategy == "sequential" else limit):
                break
            if strategy == "parallel" and members and (repo_writer(t) or any(repo_writer(m) for m in members)):
                continue
            if strategy == "worktree" and comp[t["id"]] not in ("draft", "base") \
                    and any(comp[m["id"]] == comp[t["id"]] for m in members):
                continue
            if sum(model(m) == model(t) for m in members) >= per_model:
                continue
            members.append(t)
        if not members:
            raise Refused("cannot schedule: check depends_on and limits")
        out.append(members)
        done |= {m["id"] for m in members}
        left = [t for t in left if t["id"] not in done]
    return out


def totals(plan, rounds):
    return sum(max(budget(plan, t) for t in r) for r in rounds)


def derive(plan, topic):
    """Computed facts per task: workspace, round, concurrency, folder, time budget."""
    strategy = plan.get("strategy")
    comp = components(plan)
    written = sorted({comp[t["id"]] for t in plan["tasks"] if repo_writer(t)})
    root = topic.parent / "worktrees" / topic.name
    info = {}
    for n, members in enumerate(waves(plan, strategy or "sequential"), 1):
        for t in members:
            tid, w = t["id"], comp[t["id"]]
            same = [m for m in members if comp[m["id"]] == w]
            folder = plan["base"]
            if t.get("draft"):
                folder = str(topic / tid / "out")
            elif w == "draft":
                pass  # the review of a draft reads it from the base
            elif uses_worktrees(plan):
                if t["kind"] == "review" and t["reviews"] != "branch":
                    folder = info[t["reviews"]]["folder"]
                elif w == "final":
                    if written:
                        folder = str(root / (written[0] if len(written) == 1 else "final"))
                elif w in written:
                    if not t["writes"] and any(repo_writer(m) for m in same):
                        folder = str(root / f"{w}--ro-{tid}")
                    elif t["writes"] and sum(repo_writer(m) for m in same) > 1:
                        folder = str(root / f"{w}--{tid}")
                    else:
                        folder = str(root / w)
                # a group that writes nothing needs no worktree: it reads the base
            info[tid] = {"workspace": w, "round": n, "with": [m["id"] for m in members if m is not t],
                         "folder": folder, "est": budget(plan, t),
                         "group": f"{w}.G{n}" if strategy else "-"}
    return info


def plan_hash(topic):
    """What the user approved: the plan, and the default flags of its vendors."""
    raw = read_json(topic / "plan.json")
    clis = sorted({r.get("cli") for t in raw.get("tasks", []) for r in t.get("rows", [])} - {None})
    flags = {c: machine.default_flags(c) for c in clis if machine.default_flags(c)}
    body = json.dumps([raw, flags] if flags else raw, sort_keys=True, ensure_ascii=False)
    return sha(body.encode())[:16]


# ---------------------------------------------------------------- tables
def cell(value):
    return str(value).replace("|", "\\|").replace("\n", " ")


def row_text(row):
    mark = f" ({', '.join(row['marks'])})" if row.get("marks") else ""
    return f"{row['cli']} / {row['model']} / {row['effort']} / {row['mode']}{mark}"


def short_row(task, i, slot=True, marks=True):
    row = task["rows"][i]
    if row["cli"] == "self":
        return machine.tr("chatting agent", "AI đang chat", task.get("lang")) + f" ({row['model']})"
    mark = f" ({', '.join(row['marks'])})" if marks and row.get("marks") else ""
    return (f"s{i} " if slot else "") + f"{row['cli']}/{row['model']}/{row['effort']}{mark}"


def method_text(row, vi=True):
    if row["cli"] == "self":
        return "AI đang chat tự review" if vi else "the chatting agent reviews"
    method = method_of(row)
    if method == "builtin":
        return machine.adapters()[row["cli"]]["review"]["name"]
    if method == "manual":
        return "tự review từ đầu theo checklist" if vi else "manual review with the checklist"
    return method


TEXT = {
    "vi": {
        "main": "## Bảng phân công: ai làm, chạy thế nào",
        "head": ["Task", "Việc", "Ai làm", "Đợt", "Sync / Async", "Song song với", "Worktree nhóm", "Nơi chạy", "Phút", "Ai review"],
        "chain": "## Chuỗi dự phòng khi lỗi",
        "rules": ["- 429 · lỗi ngay khi spawn · model không hỗ trợ: s1 (cùng hãng) → khác hãng → hỏi bạn",
                  "- Server 5xx: đợi {w}′, chạy lại đúng model 1 lần → khác hãng → hỏi bạn{route}",
                  "- Hết giờ: dừng, đúng model đó làm tiếp (≤{n} lần) → hỏi bạn",
                  "- Hết quota · lỗi login · bị bác khi review: khác hãng → hỏi bạn",
                  "- Lỗi không rõ loại: chạy lại cùng slot 1 lần → khác hãng → hỏi bạn"],
        "route": " (riêng {f}: thử s1 cùng hãng trước)",
        "chead": ["Task", "s0 (chính)", "s1 cùng hãng, khác model", "s2, s3 khác hãng"],
        "detail": "## Chi tiết task", "dhead": ["Task", "Được sửa", "Phụ thuộc", "Lý do chọn"],
        "ripple": "Ripple", "skills": "Skills",
        "folder": "Thư mục gốc: `{base}`",
        "async": "async", "sync": "sync",
        "mine": "AI tự làm: lỗi thì hỏi bạn", "me": "AI đang chat",
        "ro": "chỉ đọc", "none": "không", "noreview": "— ({w})",
        "nodraft": "không (nháp)", "nobase": "không (thư mục gốc)", "final_ws": "gộp các nhóm",
        "at_base": "thư mục gốc", "at_draft": "nháp {t}/out", "at_ws": "worktree {n}", "at_task": "task worktree {n}",
        "at_ro": "bản chỉ đọc {n}", "at_final": "bản gộp final",
        "limits": "Song song tối đa {p} run, tối đa {m} run cùng một model. Số phút là ước tính (tối đa 65), cũng là giới hạn; bạn sửa được.",
        "lanes": "## Sơ đồ theo đợt (cùng cột = chạy song song)", "lanes_if": "## Sơ đồ theo đợt nếu chọn {x}",
        "lane": "Nơi chạy", "round": "Đợt {n}",
        "lane_ws": "worktree nhóm {n}", "lane_task": "↳ task worktree {n} (song song trong nhóm)", "lane_ro": "↳ bản chỉ đọc {n}",
        "lane_final": "bản gộp final", "lane_base": "thư mục gốc (không worktree)", "lane_draft": "thư mục nháp (không code, không worktree)",
        "par": "## Cái gì song song với cái gì", "phead2": ["Đợt", "Chạy cùng lúc", "Kiểu song song"],
        "nopar": "Không đợt nào chạy song song.",
        "p_ws": "worktree song song ({x})", "p_task": "task worktree song song trong {w}",
        "p_draft": "task nháp song song (không cần worktree)", "p_read": "task chỉ đọc song song", "p_mix": "nháp / chỉ đọc chạy cùng task khác",
        "models": "## Model được phân công", "mhead": ["Hãng : model", "Loại", "Tier"], "flags": "Cờ mặc định",
        "noflags": "Cờ mặc định: không.", "own": "tự làm (hãng {f})",
        "reviews": "## Review (code và không code)", "rhead": ["Review", "Soát", "Ai review (hãng / model / effort)", "Cách review"],
        "needs": "Cần bạn duyệt", "yes": "có", "low": " ⚠ cùng hãng người làm",
        "branch": "toàn bộ (final)",
        "trees": "## Worktree và branch", "thead": ["Thư mục", "Loại", "Branch", "Tách từ", "Task (đợt)", "Dọn khi"],
        "kinds": {"workspace": "worktree nhóm", "task": "task worktree (song song)", "ro": "bản chỉ đọc", "final": "bản gộp để review cuối"},
        "drop": {"workspace": "đã gộp vào base, sạch, bạn đồng ý", "task": "đã merge vào branch nhóm, sạch, bạn đồng ý",
                 "ro": "sạch, bạn đồng ý", "final": "sạch, bạn đồng ý"},
        "notrees": "Không tạo worktree hay branch nào.",
        "drafts": "Bản nháp nằm trong thư mục topic, chỉ vào dự án khi bạn đồng ý (`dta.py publish`).",
        "prop": "## Đề xuất cách chạy", "phead": ["Chọn", "Cách chạy", "Các đợt (cùng đợt = song song)", "Tổng phút", "Tạo gì trong git"],
        "names": ["Tuần tự", "Task song song, không worktree (task ghi vào repo chạy một mình)",
                  "Gom nhóm theo worktree (worktree song song, trong nhóm tuần tự)", "Worktree nhóm và task worktree song song trong nhóm"],
        "git": ["không tạo gì", "không tạo gì", "worktree + branch mỗi nhóm; script commit và merge sau review",
                "worktree mỗi nhóm + task worktree mỗi task ghi song song; script commit và merge sau review"],
        "best": " (đề xuất)", "same": " (không nhanh hơn {x})",
        "norepo": "Không có task nào ghi vào repo nên không cần worktree: chỉ có A và B.",
        "q": "**Bạn chọn {x}?** Sau đó bạn vẫn đổi được người làm, model review, thời gian, task trước khi duyệt.",
        "chosen": "Cách chạy đã chọn: {s}",
        "same_rest": "Chuỗi dự phòng, model, review và chi tiết task: không đổi so với bảng vừa xem (đủ trong assignments.md).",
    },
    "en": {
        "main": "## Assignment table: who does what, how it runs",
        "head": ["Task", "Work", "Done by", "Round", "Sync / Async", "In parallel with", "Workspace worktree", "Runs in", "Min", "Reviewed by"],
        "chain": "## Fallback chain on errors",
        "rules": ["- 429 · dies at spawn · unsupported model: s1 (same vendor) → other vendor → ask you",
                  "- Server 5xx: wait {w}′, same model once → other vendor → ask you{route}",
                  "- At the limit: stop, the same model continues (≤{n}) → ask you",
                  "- Quota · login · rejected in review: other vendor → ask you",
                  "- Unknown error: same slot once → other vendor → ask you"],
        "route": " ({f}: s1 same vendor first)",
        "chead": ["Task", "s0 (primary)", "s1 same vendor, other model", "s2, s3 other vendor"],
        "detail": "## Task details", "dhead": ["Task", "May write", "Depends on", "Why"],
        "ripple": "Ripple", "skills": "Skills",
        "folder": "Base folder: `{base}`",
        "async": "async", "sync": "sync",
        "mine": "own step: any error asks you", "me": "chatting agent",
        "ro": "read-only", "none": "none", "noreview": "— ({w})",
        "nodraft": "none (draft)", "nobase": "none (base folder)", "final_ws": "all groups merged",
        "at_base": "base folder", "at_draft": "draft {t}/out", "at_ws": "worktree {n}", "at_task": "task worktree {n}",
        "at_ro": "read-only copy {n}", "at_final": "merged final copy",
        "limits": "At most {p} runs at once, {m} of one model. Minutes are estimates (at most 65) and also the limits; you can change them.",
        "lanes": "## Rounds (same column = parallel)", "lanes_if": "## Rounds if you pick {x}",
        "lane": "Runs in", "round": "Round {n}",
        "lane_ws": "workspace worktree {n}", "lane_task": "↳ task worktree {n} (parallel inside the group)", "lane_ro": "↳ read-only copy {n}",
        "lane_final": "merged final copy", "lane_base": "base folder (no worktree)", "lane_draft": "draft folders (not code, no worktree)",
        "par": "## What runs in parallel", "phead2": ["Round", "Together", "Kind of parallel"], "nopar": "Nothing runs in parallel.",
        "p_ws": "parallel worktrees ({x})", "p_task": "parallel task worktrees inside {w}", "p_draft": "parallel drafts (no worktree needed)",
        "p_read": "parallel read-only tasks", "p_mix": "drafts / reads beside other tasks",
        "models": "## Models in this plan", "mhead": ["vendor : model", "Type", "Tier"], "flags": "Default flags",
        "noflags": "Default flags: none.", "own": "own work (family {f})",
        "reviews": "## Reviews (code and other work)", "rhead": ["Review", "Of", "Reviewer (vendor / model / effort)", "Method"],
        "needs": "Needs you", "yes": "yes", "low": " ⚠ same vendor as the doer",
        "branch": "whole change (final)",
        "trees": "## Worktrees and branches", "thead": ["Folder", "Kind", "Branch", "Cut from", "Tasks (round)", "Removed when"],
        "kinds": {"workspace": "workspace worktree", "task": "task worktree (parallel)", "ro": "read-only copy", "final": "merged copy for final review"},
        "drop": {"workspace": "merged into base, clean, you agree", "task": "merged into workspace branch, clean, you agree",
                 "ro": "clean, you agree", "final": "clean, you agree"},
        "notrees": "No worktree or branch is created.",
        "drafts": "Drafts stay in the topic folder; they enter the project only on your word (`dta.py publish`).",
        "prop": "## Run strategy proposal", "phead": ["Pick", "Strategy", "Rounds (same round = parallel)", "Total min", "Git changes"],
        "names": ["Sequential", "Parallel tasks, no worktree (a task writing into the repo runs alone)",
                  "Worktree groups (parallel worktrees, sequential inside)", "Worktree groups with parallel task worktrees inside"],
        "git": ["none", "none", "worktree + branch per group; the script commits and merges after review",
                "worktree per group + task worktree per parallel writer; the script commits and merges after review"],
        "best": " (recommended)", "same": " (no faster than {x})",
        "norepo": "No task writes into the repository, so no worktree is needed: only A and B.",
        "q": "**Pick {x}?** You can still change who does what, reviewers, times or tasks before approving.",
        "chosen": "Chosen strategy: {s}",
        "same_rest": "Fallback chain, models, reviews and task details: unchanged from the table you just saw (all in assignments.md).",
    },
}


def table(head, rows):
    return ["| " + " | ".join(head) + " |", "|" + "---|" * len(head)] + \
        ["| " + " | ".join(cell(c) for c in r) + " |" for r in rows]


def offered(plan):
    return STRATEGIES if any(repo_writer(t) for t in plan["tasks"]) else STRATEGIES[:2]


def best_strategy(plan):
    times = [totals(plan, waves(plan, s)) for s in offered(plan)]
    return min(range(len(times)), key=lambda i: (times[i], i))


def proposal(plan, L):
    choices = offered(plan)
    results = [(s, waves(plan, s)) for s in choices]
    times = [totals(plan, r) for _, r in results]
    best = best_strategy(plan)
    rows = []
    for i, (_, rounds) in enumerate(results):
        note = L["best"] if i == best else ""
        if not note:
            faster = [j for j in range(i) if times[j] <= times[i]]
            if faster:
                note = L["same"].format(x="ABCD"[faster[-1]])
        rows.append(["ABCD"[i], L["names"][i] + note,
                     " → ".join(" + ".join(t["id"] for t in r) for r in rounds),
                     times[i], L["git"][i]])
    out = [L["prop"], ""] + table(L["phead"], rows)
    if len(choices) == 2:
        out += ["", L["norepo"]]
    return out


def entry_of(topic, folder):
    """(name, kind, workspace, task) of a folder this skill creates."""
    name = Path(folder).name
    if name == "final":
        return name, "final", None, None
    if "--ro-" in name:
        w, task = name.split("--ro-", 1)
        return name, "ro", w, task
    if "--" in name:
        w, task = name.split("--", 1)
        return name, "task", w, task
    return name, "workspace", name, None


def in_worktree(topic, folder):
    return Path(folder).parent == topic.parent / "worktrees" / topic.name


def place(plan, topic, task, x):
    """(kind, name) of where a task runs."""
    if task.get("draft"):
        return "draft", task["id"]
    if not in_worktree(topic, x["folder"]):
        return "base", ""
    name, kind, _, _ = entry_of(topic, x["folder"])
    return kind, name


def tree_rows(plan, topic, info, L):
    seen = {}
    for t in plan["tasks"]:
        x = info[t["id"]]
        if in_worktree(topic, x["folder"]):
            seen.setdefault(x["folder"], []).append(f"{t['id']} ({x['round']})")
    spaces = {Path(f).name for f in seen}
    for folder in list(seen):
        _, kind, w, _ = entry_of(topic, folder)
        if kind in ("task", "ro") and w != "final" and w not in spaces:
            seen.setdefault(str(Path(folder).parent / w), [])
            spaces.add(w)
    rows = []
    for folder, users in sorted(seen.items(), key=lambda kv: Path(kv[0]).name):
        name, kind, w, _ = entry_of(topic, folder)
        branch = f"diff-agents/{topic.name}/{name}" if kind in ("workspace", "task") else "(detached)"
        source = "base" if kind in ("workspace", "final") or w == "final" else w
        rows.append([name, L["kinds"][kind], branch, source, ", ".join(users) or "-", L["drop"][kind]])
    return rows


def lanes(plan, topic, L):
    """One row per place, one column per round: parallel work is what shares a column."""
    info = derive(plan, topic)
    last = max(x["round"] for x in info.values())
    grid = {}
    for t in plan["tasks"]:
        x = info[t["id"]]
        kind, name = place(plan, topic, t, x)
        if kind == "workspace":
            key, title = (0, name, 0), L["lane_ws"].format(n=name)
        elif kind in ("task", "ro"):
            _, _, w, _ = entry_of(topic, x["folder"])
            key, title = (0, w, 1 if kind == "task" else 2, name), L["lane_" + kind].format(n=name)
            grid.setdefault((0, w, 0), (L["lane_ws"].format(n=w), {}))
        elif kind == "final":
            key, title = (1,), L["lane_final"]
        elif kind == "draft":
            key, title = (3,), L["lane_draft"]
        else:
            key, title = (2,), L["lane_base"]
        grid.setdefault(key, (title, {}))[1].setdefault(x["round"], []).append(t["id"])
    rows = [[title] + [" ‖ ".join(cells.get(n, [])) for n in range(1, last + 1)]
            for _, (title, cells) in sorted(grid.items())]
    return table([L["lane"]] + [L["round"].format(n=n) for n in range(1, last + 1)], rows)


def parallel_rows(plan, topic, L):
    info = derive(plan, topic)
    rounds = {}
    for t in plan["tasks"]:
        rounds.setdefault(info[t["id"]]["round"], []).append(t)
    rows = []
    for n, members in sorted(rounds.items()):
        if len(members) < 2:
            continue
        kinds, spaces, split = [], set(), {}
        for t in members:
            kind, name = place(plan, topic, t, info[t["id"]])
            if kind in ("workspace", "task", "ro"):
                w = entry_of(topic, info[t["id"]]["folder"])[2]
                spaces.add(w)
                if kind == "task":
                    split.setdefault(w, []).append(t["id"])
        if len(spaces) > 1:
            kinds.append(L["p_ws"].format(x=" ‖ ".join(sorted(spaces))))
        some = lambda ids: "" if len(ids) == len(members) else f": {' ‖ '.join(ids)}"
        kinds += [L["p_task"].format(w=w) + some(ids) for w, ids in sorted(split.items()) if len(ids) > 1]
        drafts = [t["id"] for t in members if t.get("draft")]
        if len(drafts) > 1:
            kinds.append(L["p_draft"] + some(drafts))
        if all(not t["writes"] for t in members):
            kinds.append(L["p_read"])
        if not kinds:
            kinds.append(L["p_mix"])
        rows.append([n, " ‖ ".join(t["id"] for t in members), "; ".join(kinds)])
    return table(L["phead2"], rows) if rows else [L["nopar"]]


def chain_rows(plan, L):
    """One line per distinct chain: tasks with the same models share it."""
    grouped = {}
    for t in plan["tasks"]:
        rows = t["rows"]
        if rows[0]["cli"] == "self":
            key = (short_row(t, 0, False, False), L["mine"], "—")
        else:
            part = lambda role, why: "; ".join(f"s{i} " + short_row(t, i, False, False)
                                               for i, r in enumerate(rows) if r.get("role") == role) \
                or f"— ({t.get(why, '?')})"
            key = (short_row(t, 0, False, False), part("sibling", "no_sibling_reason"), part("cross", "no_cross_reason"))
        grouped.setdefault(key, []).append(t["id"])
    return table(L["chead"], [[", ".join(ids), *key] for key, ids in grouped.items()])


def chain_rules(plan, L):
    routed = [f for f, to in plan.get("server_route", {}).items() if to == "sibling"]
    values = {"w": f"{plan.get('server_wait_s', SERVER_WAIT_S) / 60:g}", "n": RESUME_MAX,
              "route": L["route"].format(f=", ".join(routed)) if routed else ""}
    return [line.format(**values) for line in L["rules"]]


def model_rows(plan, L):
    used = list(dict.fromkeys((r["cli"], r["model"]) for t in plan["tasks"] for r in t["rows"]))
    rows, flags = [], []
    for cli, model in used:
        if cli == "self":
            host = machine.registry().get("host", {})
            rows.append([f"{L['me']} : {host.get('model') or host.get('name', '?')}", L["own"].format(f=host.get("family", "?")), "-"])
            flags.append("")
            continue
        m = machine.model_info(f"{cli}:{model}") or {}
        rows.append([f"{cli} : {model}", machine.model_type(m.get("caps", {}), m.get("status"), plan["lang"])[0],
                     m.get("tier", "Small")])
        default = machine.default_flags(cli)
        flags.append(f"⚠ {' '.join(default)}" if default else "")
    if any(flags):
        return table(L["mhead"] + [L["flags"]], [r + [f or L["none"]] for r, f in zip(rows, flags)])
    return table(L["mhead"], rows) + ["", L["noflags"]]


def review_rows(plan, L, vi):
    by_id = {t["id"]: t for t in plan["tasks"]}
    out, tastes = [], []
    for t in (t for t in plan["tasks"] if t["kind"] == "review"):
        rows = t["rows"]
        whole = t["reviews"] == "branch"
        targets = [w for w in plan["tasks"] if w["id"] == t["reviews"] or (whole and w["writes"])]
        target = (L["branch"] if whole else t["reviews"]) + f" ({', '.join(steps.label(w, vi) for w in t['target_works'])})"
        method = method_text(rows[0], vi)
        method += "".join(f"; s{i}: {method_text(r, vi)}" for i, r in enumerate(rows) if i and method_text(r, vi) != method_text(rows[0], vi))
        if not whole and any(r["family"] == by_id[t["reviews"]]["rows"][0]["family"] for r in rows):
            method += L["low"]
        out.append([t["id"], target, " / ".join(str(rows[0][k]) for k in ("cli", "model", "effort")), method])
        tastes.append(any(steps.WORK[w["work"]].get("taste") for w in targets))
    if any(tastes):
        return table(L["rhead"] + [L["needs"]], [r + [L["yes"] if x else "—"] for r, x in zip(out, tastes)])
    return table(L["rhead"], out) if out else []


def detail_rows(plan, L):
    """Producing tasks only; reviews are read-only and listed above. Ripple and skills columns only when used."""
    tasks = [t for t in plan["tasks"] if t["kind"] != "review"]
    ripple = any(t.get("ripple_classes") for t in tasks)
    skills = any(t.get("skills") or t.get("no_skill_reason") for t in tasks)
    head = L["dhead"][:2] + ([L["ripple"]] if ripple else []) + ([L["skills"]] if skills else []) + L["dhead"][2:]
    rows = []
    for t in tasks:
        may = ", ".join(t.get("allowed_paths", [])) if repo_writer(t) else \
            (L["at_draft"].format(t=t["id"]) if t.get("draft") else L["ro"])
        row = [t["id"], may]
        if ripple:
            row.append("; ".join(t.get("ripple_classes", [])) or L["none"])
        if skills:
            row.append(", ".join(t.get("skills", [])) or (f"{L['none']}: {t['no_skill_reason']}"
                                                          if t.get("no_skill_reason") else L["none"]))
        rows.append(row + [", ".join(t.get("depends_on", [])) or "-", t.get("why", "-")])
    return table(head, rows)


def main_rows(plan, topic, L, vi):
    info = derive(plan, topic)
    strategy = plan.get("strategy")
    by_review = {}
    for t in plan["tasks"]:
        if t["kind"] == "review":
            by_review.setdefault(t["reviews"], []).append(t)
    out = []
    for t in plan["tasks"]:
        x = info[t["id"]]
        if t["kind"] == "review":
            what, reviewer = f"{t['title']} ({t['weight']})", "—"
        else:
            what = f"{t['title']} ({work_name(t, vi)}, {t['weight']})"
            if t["id"] in by_review:
                reviewer = "; ".join(f"{r['id']}: " + "/".join(str(r['rows'][0][k]) for k in ("cli", "model", "effort"))
                                     for r in by_review[t["id"]])
            else:
                reviewer = L["noreview"].format(w=t.get("no_review_reason", "final" if "branch" in by_review else "?"))
        run = []
        if strategy:
            kind, name = place(plan, topic, t, x)
            group = (L["nodraft"] if kind == "draft" else L["final_ws"] if kind == "final"
                     else entry_of(topic, x["folder"])[2] if kind != "base" else L["nobase"])
            run = [x["round"], L["async"] if x["with"] else L["sync"], ", ".join(x["with"]) or "—", group,
                   L["at_" + ("ws" if kind == "workspace" else kind)].format(n=name, t=name)]
        out.append([t["id"], what, short_row(t, 0, False), *run, x["est"], reviewer])
    head = L["head"] if strategy else L["head"][:3] + L["head"][8:]
    return table(head, out)


def render_tables(plan, topic):
    """Static part (chain, models, reviews, details) comes last so that 'choose' can leave it out when unchanged."""
    L = TEXT[plan["lang"]]
    vi = plan["lang"] == "vi"
    strategy = plan.get("strategy")
    out = [PLAN_START, L["main"], ""] + main_rows(plan, topic, L, vi)
    if strategy:
        info = derive(plan, topic)
        out += ["", L["lanes"], ""] + lanes(plan, topic, L)
        out += ["", L["par"], ""] + parallel_rows(plan, topic, L)
        out += ["", L["trees"], ""]
        trees = tree_rows(plan, topic, info, L) if uses_worktrees(plan) else []
        out += table(L["thead"], trees) if trees else [L["notrees"]]
        if any(t.get("draft") for t in plan["tasks"]):
            out += ["", L["drafts"]]
        out += ["", L["chosen"].format(s=f"{'ABCD'[STRATEGIES.index(strategy)]}. {L['names'][STRATEGIES.index(strategy)]}")]
    else:
        pick = best_strategy(plan)
        out += [""] + proposal(plan, L)
        out += ["", L["lanes_if"].format(x="ABCD"[pick]), ""] + lanes({**plan, "strategy": offered(plan)[pick]}, topic, L)
        letters = "A, B, C hay D" if vi else "A, B, C or D"
        if len(offered(plan)) < 4:
            letters = "A hay B" if vi else "A or B"
        out += ["", L["q"].format(x=letters)]
    out += [STATIC_START, L["chain"], ""] + chain_rules(plan, L) + [""] + chain_rows(plan, L)
    out += ["", L["limits"].format(p=plan.get("parallel_limit", 3), m=plan.get("per_model_limit", PER_MODEL_LIMIT))]
    out += ["", L["models"], ""] + model_rows(plan, L)
    reviews = review_rows(plan, L, vi)
    if reviews:
        out += ["", L["reviews"], ""] + reviews
    out += ["", L["detail"], ""] + detail_rows(plan, L) + ["", L["folder"].format(base=plan["base"])]
    if plan.get("skill_resolution"):
        out += ["", "## Skill resolution", ""] + table(
            ["skill", "real path", "root", "combined hash"],
            [[s.get(k, "") for k in ("name", "real_path", "root", "hash")] for s in plan["skill_resolution"]])
    if plan.get("delivery"):
        out += ["", "## Delivery table", ""] + table(
            ["worker", "skill", "mode", "proof", "confidence"],
            [[d.get(k, "") for k in ("worker", "skill", "mode", "proof", "confidence")] for d in plan["delivery"]])
    out.append(PLAN_END)
    return "\n".join(out)


def static_part(block):
    found = re.search(re.escape(STATIC_START) + r"(.*?)" + re.escape(PLAN_END), block, flags=re.S)
    return found.group(1) if found else None


def write_assignments(topic, status, next_step, plan, approval=None):
    path = topic / "assignments.md"
    old = path.read_text(encoding="utf-8") if path.exists() else ""
    keep = re.sub(re.escape(PLAN_START) + r".*?" + re.escape(PLAN_END), "", old, flags=re.S)
    keep = "\n".join(l for l in keep.split("\n") if not re.match(r"(Status|Next step|Approval):", l)).strip()
    if not keep:
        keep = "## Intake\n\n## Parallel groups\n\n## Allocation record\n\n## Final review"
    head = [f"Status: {status}", f"Next step: {next_step}"]
    if approval:
        head.append(approval)
    block = render_tables(plan, topic)
    write_text(path, "\n".join(head) + "\n\n" + block + "\n\n" + keep + "\n")
    return block


def approval_state(topic):
    path = topic / "assignments.md"
    text = path.read_text(encoding="utf-8") if path.exists() else ""
    if not re.search(r"^Status: approved\b", text, re.M):
        return "draft" if text else "missing"
    m = re.search(r"^Approval: \S+ plan=([0-9a-f]+) ", text, re.M)
    raw = read_json(topic / "plan.json")
    if "time_budget" in raw or any("time_limit_min" in t for t in raw.get("tasks", [])):
        return "changed"  # the older time model: the table has to be shown and approved again
    return "approved" if m and m.group(1) == plan_hash(topic) else "changed"


def approved_plan(topic):
    plan = load_plan(topic)
    state = approval_state(topic)
    if state in ("draft", "missing"):
        raise Refused("assignments.md is not 'Status: approved'. Show the table and wait for the user.")
    if state == "changed":
        raise Refused("plan.json or the default flags changed after approval (or approval line missing). "
                      "Run 'render', show the table again, then 'approve' with the user's new words.")
    return plan


# ---------------------------------------------------------------- ledger
def ledger_path(topic, task):
    return topic / task / "ledger.json"


def ledger(topic, task):
    return read_json(ledger_path(topic, task), default={"runs": []})


def last_run(topic, task):
    return (ledger(topic, task)["runs"] or [{}])[-1]


def all_runs(root):
    for led in Path(root).glob("*/*/ledger.json"):
        data = read_json(led, default={"runs": []})
        # Older topics saved the ledger as a bare list of runs.
        for run in (data if isinstance(data, list) else data.get("runs", [])):
            yield led.parent, run


def is_active(folder, run):
    # "pending" only appears in ledgers of the older format; such a run counts only if it was launched.
    launched = run.get("status") == "running" or (run.get("status") == "pending" and run.get("launched_at"))
    return bool(launched) and not (folder / "done").exists()


class Lock:
    def __init__(self, root):
        self.path = Path(root) / ".dta.lock"

    def __enter__(self):
        for _ in range(100):
            try:
                os.close(os.open(self.path, os.O_CREAT | os.O_EXCL | os.O_WRONLY))
                return self
            except FileExistsError:
                time.sleep(0.1)
        raise Refused(f"lock held: {self.path}. If no dta command is running, ask the user to delete it.")

    def __exit__(self, *exc):
        self.path.unlink(missing_ok=True)


# ---------------------------------------------------------------- worktrees
def ws_path(topic):
    return topic / "workspaces.json"


def ws_load(topic):
    return read_json(ws_path(topic), default={"base_branch": None, "entries": {}})


def ws_save(topic, data):
    write_json(ws_path(topic), data)


def default_branch(base):
    out = subprocess.run(["git", "-C", base, "symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
                         capture_output=True, text=True)
    if out.returncode == 0:
        return [out.stdout.strip().split("/", 1)[1]]
    return ["main", "master"]


def ws_ensure(plan, topic, folder):
    """Create the worktree a task runs in (and its workspace first), if it does not exist yet."""
    base = plan["base"]
    if os.path.realpath(folder) == os.path.realpath(base):
        return
    name, kind, w, _ = entry_of(topic, folder)
    data = ws_load(topic)
    have = data["entries"].get(name)
    if have and have["state"] != "cleaned" and Path(folder).is_dir() and kind != "final":
        return
    if not git_ok(base, "check-ignore", "-q", str(topic.parent)):
        raise Refused(f"{topic.parent} is not ignored by git: ask the user to add it to .gitignore")
    if not data["base_branch"]:
        data["base_branch"] = git_text(base, "branch", "--show-current")
        if not data["base_branch"]:
            raise Refused("the base is on a detached HEAD: ask the user which branch")
    ref = lambda n: f"diff-agents/{topic.name}/{n}"
    if kind in ("task", "ro") and w != "final":
        ws_ensure(plan, topic, str(Path(folder).parent / w))
        data = ws_load(topic) if ws_path(topic).exists() else data
    if kind == "workspace" and dirty(base):
        raise Refused(f"the base has uncommitted files {dirty(base)[:5]}: ask the user to commit or stash first")
    Path(folder).parent.mkdir(parents=True, exist_ok=True)
    entry = {"path": folder, "kind": kind, "state": "planned", "branch": None, "parent": None}
    if kind == "workspace":
        entry.update(branch=ref(name), parent="base")
        start = data["base_branch"]
    elif kind == "task":
        entry.update(branch=ref(name), parent=w)
        start = ref(w)
    else:
        entry.update(parent="base" if kind == "final" or w == "final" else w)
        start = data["base_branch"] if entry["parent"] == "base" else ref(w)
    if kind == "final" and Path(folder).is_dir():
        if dirty(folder):
            raise Refused(f"{folder} has changes: ask the user")
        git(base, "worktree", "remove", folder)
    data["entries"][name] = entry
    data.setdefault("base_branch", start)
    ws_save(topic, data)
    if entry["branch"] and git_ok(base, "rev-parse", "--verify", "-q", "refs/heads/" + entry["branch"]):
        git(base, "worktree", "add", folder, entry["branch"])
    elif entry["branch"]:
        git(base, "worktree", "add", "-b", entry["branch"], folder, start)
    else:
        git(base, "worktree", "add", "--detach", folder, start)
    if kind == "final":
        for other, e in data["entries"].items():
            if e["kind"] == "workspace" and e["state"] != "cleaned":
                if not git_ok(folder, "merge", "--no-ff", "--no-edit", e["branch"]):
                    subprocess.run(["git", "-C", folder, "merge", "--abort"], capture_output=True)
                    raise Refused(f"workspaces conflict at {other}: ask the user to resolve before the final review")
    if plan.get("setup_command"):
        # Through the platform shell (/bin/sh on macOS and Linux, cmd.exe via COMSPEC on Windows): a plain split
        # runs "cd x && npm ci" as a cd program, which does nothing and exits 0.
        out = subprocess.run(plan["setup_command"], shell=True, cwd=folder, capture_output=True, text=True)
        if out.returncode:
            raise Refused(f"setup command failed in {folder}: {out.stderr.strip()[-500:]}")
        print(f"setup command ran in {folder}: {(out.stdout.strip().splitlines() or ['(no output)'])[-1]}")
    entry["state"] = "created"
    ws_save(topic, data)
    print(f"created {kind} {folder}" + (f" on {entry['branch']}" if entry["branch"] else " (detached)"))


def merge_into(folder, branch, title):
    if dirty(folder):
        raise Refused(f"{folder} is not clean: {dirty(folder)[:5]}")
    if not git_ok(folder, "merge", "--no-ff", "-m", title, branch):
        subprocess.run(["git", "-C", folder, "merge", "--abort"], capture_output=True)
        raise Refused(f"merge conflict: {branch} into {folder}. Aborted. Record both branches and ask the user.")
    return git_text(folder, "rev-parse", "HEAD")


def cmd_integrate(a):
    """Commit a reviewed task in its worktree (allowed paths only) and merge a task worktree back."""
    plan = approved_plan(a.topic)
    task = find_task(plan, a.task)
    run = last_run(a.topic, a.task)
    if not uses_worktrees(plan):
        raise Refused("strategy A or B makes no commits: the user commits")
    if not task["writes"]:
        raise Refused(f"{a.task} writes nothing")
    if task.get("draft"):
        raise Refused(f"{a.task} is a draft: it is not committed; after review use 'publish'")
    if run.get("review") != "passed":
        raise Refused("not reviewed: nothing is committed")
    if run.get("merged"):
        raise Refused("already integrated")
    folder = run["working_folder"]
    name, kind, w, _ = entry_of(a.topic, folder)
    data = ws_load(a.topic)
    if git_text(folder, "branch", "--show-current") != data["entries"][name]["branch"]:
        raise Refused(f"{folder} is not on its recorded branch: ask the user")
    files = dirty(folder)
    outside = [f for f in files if not path_allowed(f, task["allowed_paths"])]
    if outside:
        raise Refused(f"files outside the allowed paths in {folder}: {outside}. Ask the user.")
    if files:
        git(folder, "add", "--", *files)
        git(folder, "commit", "-m", a.message)
    head = git_text(folder, "rev-parse", "HEAD")
    if kind == "task":
        space = data["entries"][w]
        busy = [f.name for f, r in all_runs(a.topic.parent)
                if is_active(f, r) and r.get("working_folder") == os.path.realpath(space["path"])]
        if busy:
            raise Refused(f"{busy[0]} is running in the workspace folder: integrate after it")
        try:
            head = merge_into(space["path"], data["entries"][name]["branch"], f"merge {a.task}: {a.message}")
        except Refused:
            data["entries"][w]["state"] = "stopped (merge conflict)"
            ws_save(a.topic, data)
            raise
        data["entries"][name]["state"] = "merged"
    else:
        data["entries"][name]["state"] = "committed"
    ws_save(a.topic, data)
    update_last(a.topic, a.task, merged=head)
    print(f"{a.task}: committed {len(files)} file(s)" + (f", merged into {w}" if kind == "task" else "") + f" ({head[:10]})")


def task_complete(plan, topic, t):
    run = last_run(topic, t["id"])
    if t["kind"] == "review":
        if run.get("status") != "done" or run.get("compliance") != "passed":
            return False
        return t["reviews"] == "branch" or run.get("reviews_run") == last_run(topic, t["reviews"]).get("run_id")
    if run.get("review") != "passed":
        return False
    return not (repo_writer(t) and uses_worktrees(plan) and not run.get("merged"))


def inspect_entries(plan, topic, abandon=False):
    """Every worktree and branch of this topic with the reason it can or cannot be removed."""
    base, data = plan["base"], ws_load(topic)
    folders = derive(plan, topic)
    active = {r.get("working_folder") for f, r in all_runs(topic.parent) if is_active(f, r)}
    prefix = f"diff-agents/{topic.name}/"
    order = {"task": 0, "ro": 1, "final": 2, "workspace": 3}
    out = []
    for name, e in sorted(data["entries"].items(), key=lambda kv: (order[kv[1]["kind"]], kv[0])):
        if e["state"] == "cleaned":
            continue
        exists = Path(e["path"]).is_dir()
        parent = base if e["parent"] == "base" else data["entries"][e["parent"]]["path"]
        why = None
        unfinished = [t["id"] for t in plan["tasks"]
                      if folders[t["id"]]["folder"] == e["path"] and not task_complete(plan, topic, t)]
        if unfinished and not abandon:
            why = machine.tr("unfinished tasks: ", "task chưa xong: ", plan["lang"]) + ", ".join(unfinished)
        elif os.path.realpath(e["path"]) in active:
            why = machine.tr("a run is active", "đang có run", plan["lang"])
        elif exists and dirty(e["path"]):
            why = machine.tr("uncommitted files", "còn file chưa commit", plan["lang"])
        elif e["branch"] and git_ok(base, "rev-parse", "--verify", "-q", "refs/heads/" + e["branch"]):
            target = "HEAD"
            if not git_ok(parent, "merge-base", "--is-ancestor", e["branch"], target):
                why = machine.tr("not merged into ", "chưa merge vào ", plan["lang"]) + ("base" if e["parent"] == "base" else e["parent"])
        out.append({"name": name, "entry": e, "parent": parent, "exists": exists, "keep": why})
    listed = {e["branch"] for e in data["entries"].values() if e["state"] != "cleaned"}
    branches = git_text(base, "for-each-ref", "--format=%(refname:short)", f"refs/heads/{prefix}").split()
    orphans = [{"branch": b, "merged": git_ok(base, "merge-base", "--is-ancestor", b, "HEAD")}
               for b in branches if b not in listed]
    return out, orphans


def cmd_wrapup(a):
    """Dry run by default. --merge: workspace branches into the base. --clean: remove unused worktrees and branches."""
    plan = approved_plan(a.topic)
    base, data = plan["base"], ws_load(a.topic)
    if not data["entries"]:
        print("This topic created no worktree or branch: nothing to clean.")
        return
    open_tasks = [t["id"] for t in plan["tasks"] if not task_complete(plan, a.topic, t)]
    spaces = {n: e for n, e in data["entries"].items() if e["kind"] == "workspace" and e["state"] != "cleaned"}
    branch = git_text(base, "branch", "--show-current")
    if a.merge or a.clean or a.keep:
        if not a.quote or len(a.quote.strip()) < 2:
            raise Refused("--quote must be the user's own words")
    if a.merge:
        if open_tasks:
            raise Refused(f"tasks not finished: {open_tasks}")
        if branch != data["base_branch"]:
            raise Refused(f"the base is on '{branch}', not '{data['base_branch']}'")
        if branch in default_branch(base):
            raise Refused(f"'{branch}' is the default branch: the user merges it himself")
        for n, e in spaces.items():
            if not git_ok(base, "merge-base", "--is-ancestor", e["branch"], "HEAD"):
                merge_into(base, e["branch"], f"merge workspace {n} of {a.topic.name}")
                print(f"merged {e['branch']} into {branch}")
            data["entries"][n]["state"] = "merged"
        data["merge_quote"] = a.quote
        ws_save(a.topic, data)
    if a.clean:
        entries, _ = inspect_entries(plan, a.topic, a.abandon)
        for item in entries:
            e, name = item["entry"], item["name"]
            keep = inspect_one(plan, a.topic, name, a.abandon)
            if keep:
                data = ws_load(a.topic)
                data["entries"][name]["state"] = f"kept ({keep})"
                ws_save(a.topic, data)
                print(f"kept {name}: {keep}")
                continue
            if Path(e["path"]).is_dir():
                git(base, "worktree", "remove", e["path"])
            if e["branch"] and git_ok(base, "rev-parse", "--verify", "-q", "refs/heads/" + e["branch"]):
                git(item["parent"] if Path(item["parent"]).is_dir() else base, "branch", "-d", e["branch"])
            data = ws_load(a.topic)
            data["entries"][name]["state"] = "cleaned"
            ws_save(a.topic, data)
            print(f"removed {name}" + (f" and branch {e['branch']}" if e["branch"] else ""))
        for orphan in inspect_entries(plan, a.topic)[1]:
            if orphan["merged"] and git_ok(base, "branch", "-d", orphan["branch"]):
                print(f"removed leftover branch {orphan['branch']}")
        git(base, "worktree", "prune")
    if a.keep:
        data = ws_load(a.topic)
        for name in a.keep.split(","):
            if name not in data["entries"] or data["entries"][name]["state"] == "cleaned":
                raise Refused(f"no worktree '{name}' to keep")
            data["entries"][name].update(state="kept-by-user", keep_quote=a.quote)
        ws_save(a.topic, data)
    data = ws_load(a.topic)
    entries, orphans = inspect_entries(plan, a.topic)
    tr = lambda en, vi: machine.tr(en, vi, plan["lang"])
    rows = [[i["name"], i["entry"]["kind"], i["entry"]["branch"] or "(detached)", data["entries"][i["name"]]["state"],
             tr("keep: ", "giữ: ") + i["keep"] if i["keep"] else tr("removable", "xoá được")] for i in entries]
    rows += [["—", tr("leftover branch", "branch thừa"), o["branch"], tr("not recorded", "không có trong sổ"),
              tr("removable (merged)", "xoá được (đã merge)") if o["merged"] else tr("keep: not merged", "giữ: chưa merge")]
             for o in orphans]
    print(tr("\n## Worktrees and branches left\n", "\n## Worktree và branch còn lại\n"))
    print("\n".join(table(tr(["Name", "Kind", "Branch", "State", "On cleanup"], ["Tên", "Loại", "Branch", "Trạng thái", "Khi dọn"]), rows))
          if rows else tr("(nothing left: clean)", "(không còn gì: đã sạch)"))
    if rows and not (a.merge or a.clean):
        unmerged = [n for n, e in spaces.items() if not git_ok(base, "merge-base", "--is-ancestor", e["branch"], "HEAD")]
        print("\nASK, in the user's language, one question after the other, default no to both:")
        if unmerged:
            print(f"1. Merge {', '.join(unmerged)} into '{data['base_branch']}'? -> wrapup --merge --quote \"<their words>\"")
        print("2. Remove what is removable? -> wrapup --clean --quote \"<their words>\"")
        print("Keep some: wrapup --keep <name,name> --quote \"<their words>\". Drop an unfinished topic: add --abandon.")
        if open_tasks:
            print(f"Unfinished: {', '.join(open_tasks)}")


def inspect_one(plan, topic, name, abandon):
    for item in inspect_entries(plan, topic, abandon)[0]:
        if item["name"] == name:
            return item["keep"]
    return None


# ---------------------------------------------------------------- routing
def rules_blocks():
    text = (SKILL_DIR / "references" / "worker-rules.md").read_text(encoding="utf-8")
    return [b.strip() for b in re.findall(r"^```text\n(.*?)^```", text, flags=re.S | re.M)]


def trailing(runs, slot, reasons):
    n = 0
    for r in reversed(runs):
        if r.get("slot") != slot or r.get("reason") not in reasons or r.get("review") == "failed":
            break
        n += 1
    return n


def find_task(plan, tid):
    task = next((t for t in plan["tasks"] if t["id"] == tid), None)
    if not task:
        raise Refused(f"task {tid} is not in the plan")
    return task


def route(plan, topic, task, runs):
    """Which approved slot comes next, decided from the ledger. Returns (slot or None, why)."""
    rows = task["rows"]
    gone = {i for i, r in enumerate(rows)
            if (machine.model_info(f"{r['cli']}:{r['model']}") or {}).get("status") == "unsupported"}
    if not runs:
        first = next((i for i in range(len(rows)) if i not in gone), None)
        if first == 0:
            return 0, "first run"
        return first, "s0 is no longer served by its vendor -> next approved row" if first is not None \
            else "no approved model is served any more: ask the user"
    last = runs[-1]
    slot = last.get("slot", 0)
    if last.get("compliance") == "pending":
        return None, "the previous run has not been through 'check'"
    if last.get("compliance") == "failed":
        return None, "the previous run violated the rules: ask the user"
    if task["kind"] == "review" and last.get("status") == "done":
        if task["reviews"] != "branch" and last.get("reviews_run") != last_run(topic, task["reviews"]).get("run_id"):
            return slot, f"{task['reviews']} has a newer run: review it again"
        return None, "review finished: read its findings, then record your decision on the reviewed task"
    if last.get("review") == "passed":
        return None, "already passed review; a new change needs a new task"
    if last.get("review") == "correction":
        return slot, "small correction on the same row"
    if last.get("review") == "failed":
        reason = "rejected"
    elif last.get("status") == "failed":
        reason = last.get("reason") or "error"
    else:
        return None, "the previous run waits for your review"
    tried = {r.get("slot") for r in runs}
    dead = {rows[r["slot"]]["family"] for r in runs if r.get("reason") in ("quota", "auth")}

    def pick(*roles):
        for role in roles:
            for i, r in enumerate(rows):
                if i not in tried | gone and r.get("role") == role and r["family"] not in dead:
                    return i, f"{reason} -> {'same-vendor other model' if role == 'sibling' else 'other vendor'}"
        return None, f"{reason}: no approved row left: ask the user"

    if reason in timing.STOPPED:
        if trailing(runs, slot, timing.STOPPED) <= RESUME_MAX:
            return slot, f"{reason} -> same vendor, same model: continue the remaining work"
        return None, (f"stopped {RESUME_MAX + 1} times on one row: ask the user (continue once more, change the "
                      "estimate, split the task or use another model)")
    if reason in ("rate-limit", "launch", "model"):
        return pick("sibling", "cross") if rows[slot].get("role", "primary") != "cross" else pick("cross")
    if reason == "server":
        if trailing(runs, slot, ("server",)) == 1:
            return slot, "server error -> same row once more after the wait"
        if plan.get("server_route", {}).get(rows[slot]["family"]) == "sibling":
            return pick("sibling", "cross")
        return pick("cross")
    if reason == "error" and trailing(runs, slot, ("error",)) == 1:
        return slot, "unclassified error -> same row once more"
    return pick("cross")


def classify(folder, run, code, changed):
    if (folder / "timeout").exists() or code == 124:
        return "timeout"
    if code == 0:
        return None
    log = folder / "run.log"
    found = machine.classify_text(log.read_text(encoding="utf-8", errors="replace")) if log.exists() else None
    if found:
        return found
    ran = (folder / "done").stat().st_mtime - dt.datetime.fromisoformat(run["launched_at"]).timestamp()
    return "launch" if ran < LAUNCH_FAIL_S and not changed else "error"


# ---------------------------------------------------------------- launch
def code_before(plan, task):
    """Ids of the project-writing tasks this one depends on, directly or through others."""
    by_id = {t["id"]: t for t in plan["tasks"]}
    seen, todo = set(), list(task.get("depends_on", []))
    while todo:
        d = todo.pop()
        if d in by_id and d not in seen:
            seen.add(d)
            todo += by_id[d].get("depends_on", [])
    return sorted(d for d in seen if repo_writer(by_id[d]))


def unmerged_code(plan, topic, drafts):
    """Under C and D, reviewed code sits in workspace folders, not in the project a draft step reads."""
    if not uses_worktrees(plan):
        return []
    comp, root = components(plan), topic.parent / "worktrees" / topic.name
    found = {}
    for t in drafts:
        for d in code_before(plan, t):
            found.setdefault(comp[d], set()).add(d)
    return [f"EARLIER CODE of step {', '.join(sorted(ids))} is not in the project folder yet: read it in {root / w} "
            "(read only)." for w, ids in sorted(found.items())]


def context(plan, topic, task):
    """What the script adds to the brief: the checklist of this kind of work and where drafts live."""
    out = []
    by_id = {t["id"]: t for t in plan["tasks"]}
    if task["kind"] == "review":
        out += [steps.rubric(w) for w in task.get("target_works", [])]
        targets = [t for t in plan["tasks"] if t.get("draft") and task["reviews"] in ("branch", t["id"])]
        out += [f"UNDER REVIEW: the files in {topic / t['id'] / 'out'} (step {t['id']}, not a git diff)." for t in targets]
        if task["reviews"] != "branch":
            out += unmerged_code(plan, topic, targets)
    else:
        out.append("Your work will be reviewed against this checklist.\n" + steps.rubric(task["work"]))
        if task.get("draft"):
            out.append(f"OUTPUT FOLDER: your current folder. Write every output file here and nowhere else; any file "
                       f"name inside it is allowed. The project, which you only read, is at {plan['base']}")
        inputs = [by_id[d] for d in task.get("depends_on", []) if by_id.get(d, {}).get("draft")]
        out += [f"INPUT from step {t['id']} (read only): {topic / t['id'] / 'out'}" for t in inputs]
        if task.get("draft"):
            out += unmerged_code(plan, topic, [task])
    return "\n\n".join(out)


def limit_for(task, previous, slot=None):
    """Minutes of the next run: the estimate, or less when it continues a stopped run of the same row."""
    last = previous[-1] if previous else {}
    if last.get("reason") in timing.STOPPED and last.get("limit_min") and slot in (None, last.get("slot")):
        return timing.next_limit(last["limit_min"])
    return timing.estimate(task)


def compose(plan, topic, task, previous, limit=None):
    """The worker prompt: rules, checklist, brief, what the previous run left, and its time."""
    brief = topic / task["id"] / "brief.md"
    if not brief.exists():
        raise Refused(f"no brief.md in {brief.parent}")
    text = brief.read_text(encoding="utf-8").strip()
    blocks = rules_blocks()
    head = [blocks[0]]
    if task["writes"] and task.get("writes_code", True):
        head.append(blocks[1])
    if task["kind"] == "review":
        head.append(blocks[2])
    parts = [b for b in head if b not in text] + [context(plan, topic, task), text]
    last = previous[-1] if previous else {}
    resume = topic / task["id"] / "resume.md"
    if last and (last.get("status") == "failed" or last.get("review") == "failed") and resume.exists():
        parts.append(resume.read_text(encoding="utf-8").strip())
    if last.get("review") == "correction":
        if last.get("brief_sha") == sha(text.encode()):
            raise Refused("correction: first write what to fix into brief.md")
    parts.append(timing.deadline_block(limit or limit_for(task, previous), now()))
    return "\n\n".join(p for p in parts if p) + "\n", sha(text.encode())


def worker_command(plan, topic, task, slot, prompt, info):
    row = task["rows"][slot]
    if row["cli"] in ("host", "self"):
        return None
    if task["kind"] == "review":
        method = method_of(row)
        if method == "builtin":
            base = None
            if task["reviews"] == "branch" and uses_worktrees(plan):
                base = ws_load(topic)["base_branch"]
            return machine.build_review(row["cli"], row["model"], row["effort"], base=base)
        if method.startswith("skill:"):
            prompt = f"Use your skill '{method[6:]}' to perform this review.\n\n{prompt}"
    run = "run" in needs(task) or "run_read" in needs(task) or task["kind"] == "review"
    return machine.build(row["cli"], row["model"], row["effort"], row["mode"], prompt, run=run,
                         web="web" in needs(task))


def preflight(topic, plan, args, host=None):
    task = find_task(plan, args.task)
    task_id = task["id"]
    previous = ledger(topic, task_id)["runs"]
    violation = getattr(args, "after_violation", None)
    override = getattr(args, "user_says", None)
    want_slot, why = route(plan, topic, task, previous)
    slot = args.slot if args.slot is not None else want_slot
    if previous and previous[-1].get("compliance") == "pending":
        raise Refused(f"{task_id}: {why}")
    if previous and previous[-1].get("compliance") == "failed" and not violation:
        raise Refused(f"{task_id}: {why}; pass --after-violation with their words only if they say to run again")
    if previous and previous[-1].get("review") == "passed":
        raise Refused(f"{task_id}: {why}")
    if violation or override:
        if slot is None:
            raise Refused("give --slot together with the user's words")
    elif want_slot is None:
        raise Refused(f"{task_id}: {why}. Only the user can decide (--slot N --user-says \"<their words>\").")
    elif slot != want_slot:
        raise Refused(f"{task_id}: wrong slot {slot}. {why}: use slot {want_slot} "
                      f"({row_text(task['rows'][want_slot])}).")
    if not 0 <= slot < len(task["rows"]):
        raise Refused(f"slot {slot} is not in the approved chain of {task_id}. End of chain = ask the user.")
    row = task["rows"][slot]
    unfit = []
    check_row(plan, task, slot, row, unfit)
    expected = row["cli"] if row["cli"] in ("host", "self") else "cli"
    if expected != (host or "cli"):
        how = {"host": "a host subagent: use host-start", "self": "done by you: use self-start", "cli": "a CLI: use launch"}
        raise Refused(f"slot {slot} is {how[expected]}")
    last = previous[-1] if previous else {}
    if last.get("reason") == "server" and last.get("slot") == slot and not override:
        wait = plan.get("server_wait_s", SERVER_WAIT_S)
        left = wait - (time.time() - last.get("finished_ts", 0))
        if left > 0:
            raise Refused(f"server error: wait {left:.0f}s more before retrying the same row")
    problem = None if row["cli"] == "self" else machine.quick(row["cli"], f"{row['cli']}:{row['model']}")
    if problem:
        raise Refused(f"quick check before launch: {problem}. Tell the user.")
    if unfit:
        raise Refused("this row can no longer run: " + "; ".join(unfit))
    for s in plan.get("skill_resolution", []):
        if s["name"] in task.get("skills", []):
            if skill_hash(s["real_path"])["hash"] != s["hash"]:
                raise Refused(f"skill '{s['name']}' changed since approval. Tell the user.")
    for dep in task.get("depends_on", []):
        dep_task, done = find_task(plan, dep), last_run(topic, dep)
        light = dep_task["kind"] == "review" or task.get("reviews") == dep
        if light:
            if done.get("compliance") != "passed" or done.get("status") != "done":
                raise Refused(f"dependency {dep} has not finished and passed compliance")
            continue
        if done.get("review") != "passed":
            raise Refused(f"dependency {dep} has not passed compliance and review")
        if repo_writer(dep_task) and uses_worktrees(plan) and not done.get("merged"):
            raise Refused(f"dependency {dep} is not integrated (use 'integrate')")
    info = derive(plan, topic)
    want = info[task_id]["folder"]
    cwd = args.cwd or want
    if os.path.realpath(want) != os.path.realpath(cwd):
        raise Refused(f"working folder {cwd} is not the approved one: {want}")
    active = [(f, r) for f, r in all_runs(topic.parent) if is_active(f, r)]
    if any(f == topic / task_id for f, _ in active):
        raise Refused(f"{task_id} already has an unresolved run. Resolve it before launching again.")
    mine = [(f, r) for f, r in active if f.parent == topic]
    strategy = plan.get("strategy")
    if strategy == "sequential" and mine:
        raise Refused(f"strategy is sequential: wait for {mine[0][0].name}")
    if strategy == "parallel" and mine and (repo_writer(task) or any(r.get("writes_repo") for _, r in mine)):
        raise Refused("strategy 'parallel' without worktrees: a writing task runs alone")
    if strategy == "worktree":
        comp = components(plan)
        busy = [f.name for f, _ in mine
                if comp.get(f.name) == comp.get(task_id) and comp.get(task_id) not in ("draft", "base")]
        if busy:
            raise Refused(f"strategy 'worktree': tasks of one group run one at a time; wait for {busy[0]}")
    if len(active) >= int(plan.get("parallel_limit", 3)):
        raise Refused(f"parallel limit reached ({len(active)} active)")
    per_model = int(plan.get("per_model_limit", PER_MODEL_LIMIT))
    if sum(r.get("cli") == row["cli"] and r.get("model") == row["model"] for _, r in active) >= per_model:
        raise Refused(f"{per_model} runs of {row['cli']}/{row['model']} are already active (429 protection): wait")
    if task["kind"] != "review" and "pilot" in row.get("marks", []):
        for f, r in all_runs(topic.parent):
            same = (r.get("cli"), r.get("model"), r.get("effort"), r.get("kind")) == \
                (row["cli"], row["model"], row["effort"], task["kind"])
            if same and f.name != task_id and r.get("compliance") != "failed" \
                    and r.get("review") == "pending" and r.get("status") != "failed":
                raise Refused(f"pilot: {row['model']}/{row['effort']} has not passed a review of this kind of work yet; "
                              f"{f.name} is its pilot. Wait for that review.")
    real = os.path.realpath(cwd)
    for f, r in active:
        if r.get("working_folder") == real and (task["writes"] or r.get("writes")):
            raise Refused(f"folder {real} is shared with active run {f.name} and one of them writes")
    return task, row, slot, info[task_id], cwd, previous


def rotate(folder, runs):
    if not runs:
        return
    dest = folder / runs[-1]["run_id"]
    for name in ("done", "exit.code", "launch.pid", "run.log", "result.md", "timeout", "prompt.txt", "command.json",
                 "handoff.md"):
        if (folder / name).exists():
            dest.mkdir(exist_ok=True)
            os.replace(folder / name, dest / name)


def register(topic, plan, args, host_task_id=None, caller=None):
    """caller: None for a CLI worker, 'host' for a host subagent, 'self' when the chatting agent does the step."""
    with Lock(topic.parent):
        task, row, slot, info, cwd, previous = preflight(topic, plan, args, caller)
        limit = limit_for(task, previous, slot)
        prompt, brief_sha = compose(plan, topic, task, previous, limit)
        extra = {}
        if task.get("draft"):
            if not git_ok(plan["base"], "check-ignore", "-q", str(topic.parent)):
                raise Refused(f"{topic.parent} is not ignored by git: ask the user to add it to .gitignore")
            Path(cwd).mkdir(parents=True, exist_ok=True)
            extra = {"draft": True, "out_before": tree(cwd)}
        elif uses_worktrees(plan) and in_worktree(topic, cwd):
            ws_ensure(plan, topic, cwd)
        argv = None if caller else worker_command(plan, topic, task, slot, prompt, info)
        folder = topic / task["id"]
        led = ledger(topic, task["id"])
        rotate(folder, led["runs"])
        write_text(folder / "prompt.txt", prompt)
        if argv:
            write_json(folder / "command.json", [a if a != prompt else "<prompt.txt>" for a in argv])
        target = task.get("reviews") if task["kind"] == "review" and task.get("reviews") != "branch" else None
        entry = {
            "task": task["id"], "run_id": f"run-{len(led['runs']) + 1}", "worker": row_text(row),
            "cli": row["cli"], "model": row["model"],
            "kind": task["kind"], "work": task["work"], "effort": row["effort"], "mode": row["mode"], "slot": slot,
            "writes": task["writes"], "writes_repo": repo_writer(task), "status": "running", "compliance": "pending",
            "review": "pending", "reason": None, "after_violation": getattr(args, "after_violation", None),
            "user_says": getattr(args, "user_says", None), "launched_at": now(), "process_id": None,
            "host_task_id": host_task_id, "estimate_min": info["est"], "limit_min": limit,
            "working_folder": os.path.realpath(cwd), "brief_sha": brief_sha,
            "reviews_run": last_run(topic, target).get("run_id") if target else None,
            "baseline": snapshot(plan["base"] if task.get("draft") else cwd),
            "log": str(folder / "run.log"), "done_marker": str(folder / "done"), **extra,
        }
        led["runs"].append(entry)
        write_json(ledger_path(topic, task["id"]), led)
    return folder, entry, argv


def update_last(topic, task, **fields):
    led = ledger(topic, task)
    if not led["runs"]:
        raise Refused(f"{task} has no run")
    led["runs"][-1].update(fields)
    write_json(ledger_path(topic, task), led)
    return led["runs"][-1]


def kill_tree(proc):
    if os.name == "nt":
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True)
    else:
        for sig, grace in ((signal.SIGTERM, 5), (signal.SIGKILL, 5)):
            try:
                os.killpg(proc.pid, sig)
                proc.wait(timeout=grace)
            except ProcessLookupError:
                return
            except subprocess.TimeoutExpired:
                continue


def stop_signal(signum, frame):
    raise SystemExit(128 + signum)


def execute(folder, cwd, argv, limit_s):
    """Run the worker. Past limit_s (the approved estimate) it is stopped and the run is a timeout."""
    code = 127
    try:
        with open(folder / "run.log", "wb") as log:
            try:
                proc = subprocess.Popen(argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                                        start_new_session=os.name != "nt")
            except OSError as exc:
                log.write(f"launch failed: {exc}\n".encode())
            else:
                (folder / "launch.pid").write_text(str(proc.pid))
                signal.signal(signal.SIGTERM, stop_signal)
                try:
                    code = proc.wait(timeout=limit_s)
                except subprocess.TimeoutExpired:
                    (folder / "timeout").write_text(now())
                    kill_tree(proc)
                    code = 124
                except BaseException:
                    code = 143
                    kill_tree(proc)
                    raise
    finally:
        (folder / "exit.code").write_text(str(code))
        (folder / "done").write_text("")  # always last
    return code


# ---------------------------------------------------------------- commands
def cmd_hash(a):
    print(json.dumps(skill_hash(a.skill_dir), indent=2))


def needs_pick(topic):
    """True while this delegation has not asked the user for vendors and models."""
    if (topic / ".choices").exists():
        return False
    data = machine.registry()
    return bool(data.get("need_select") or data.get("pick_used") not in (None, str(topic)))


def asked_for(topic):
    """Every new delegation asks the user for vendors and models again."""
    marker = topic / ".choices"
    if marker.exists():
        return
    data = machine.registry()
    if data.get("need_select") or data.get("pick_used") not in (None, str(topic)):
        raise Refused("new delegation: ask the user again which vendors and models to use (machine.py scan, vendors, "
                      "models, select; ⭐ = tested ok, and tested models are not probed again)")
    write_text(marker, json.dumps({"vendors": data["picked"], "quote": data.get("picked_quote")}, ensure_ascii=False) + "\n")


def show(a, block, plan_id):
    print(block)
    print(f"\n[draft saved, plan={plan_id}] Paste everything above into your reply UNCHANGED "
          "(every table, every column), then end your turn.")


def cmd_render(a):
    asked_for(a.topic)
    plan = load_plan(a.topic, strict=True)
    waiting = "waiting for the user to approve the table" if plan.get("strategy") else \
        "waiting for the user to pick a run strategy A/B/C/D"
    block = write_assignments(a.topic, "draft", a.next or waiting, plan)
    show(a, block, plan_hash(a.topic))


def cmd_choose(a):
    asked_for(a.topic)
    path = a.topic / "assignments.md"
    if not path.exists():
        raise Refused("run 'render' and show the table and the proposal first")
    quote = a.quote.strip()
    if len(quote) < 1:
        raise Refused("--quote must be the user's own words")
    raw = read_json(a.topic / "plan.json")
    if a.strategy not in offered(load_plan(a.topic, strict=False)):
        raise Refused("no task writes into the repository: there is nothing to put in a worktree; offer A or B")
    seen = static_part(path.read_text(encoding="utf-8"))
    raw.update(strategy=a.strategy, strategy_quote=quote)
    write_json(a.topic / "plan.json", raw)
    plan = load_plan(a.topic, strict=True)
    block = write_assignments(a.topic, "draft", a.next or "waiting for the user to approve the table", plan)
    if seen and static_part(block) == seen:
        L = TEXT[plan["lang"]]
        block = block[:block.index(STATIC_START)] + L["same_rest"] + "\n" + PLAN_END
    show(a, block, plan_hash(a.topic))


def cmd_approve(a):
    plan = load_plan(a.topic, strict=True)
    if not plan.get("strategy"):
        raise Refused("the user has not picked a run strategy: show the proposal (render), then 'choose'")
    quote = a.quote.strip()
    if len(quote) < 2:
        raise Refused("--quote must be the user's own words approving this table")
    line = f"Approval: {dt.date.today().isoformat()} plan={plan_hash(a.topic)} quote={json.dumps(quote, ensure_ascii=False)}"
    write_assignments(a.topic, "approved", a.next or "dta.py step", plan, line)
    data = machine.registry()
    data["pick_used"] = str(a.topic)
    machine.save_data("machine.json", data)
    print("approved:", line)


def cmd_next(a):
    plan = load_plan(a.topic)
    task = find_task(plan, a.task)
    slot, why = route(plan, a.topic, task, ledger(a.topic, a.task)["runs"])
    if slot is None:
        print(f"{a.task}: no automatic next run. {why}")
        return
    info = derive(plan, a.topic)[a.task]
    print(f"{a.task}: slot {slot} = {row_text(task['rows'][slot])}\n  why: {why}\n  folder: {info['folder']}"
          f"\n  limit: {info['est']} min")


def next_obligation(plan, topic, task, runs):
    run, vi = runs[-1], plan["lang"] == "vi"
    folder = topic / task["id"]
    if run.get("status") in ("pending", "running"):
        if not (folder / "done").exists():
            age = (dt.datetime.now().astimezone() - dt.datetime.fromisoformat(run["launched_at"])).total_seconds() / 60
            if age > run.get("limit_min", 15):
                return "PAST ITS LIMIT, no 'done' -> references/gate4-run.md"
            return "đang chạy" if vi else "running"
        return "run 'check'"
    if run.get("compliance") == "pending":
        return "run 'check'"
    if run.get("compliance") == "failed":
        return "VIOLATION -> ask the user"
    if task["kind"] == "review" and run.get("status") == "done":
        if task_complete(plan, topic, task):
            target = task["reviews"]
            if target != "branch" and last_run(topic, target).get("review") == "pending":
                return f"đọc findings, rồi review --task {target}" if vi else f"read findings, then review --task {target}"
            return "xong" if vi else "complete"
    if task["kind"] != "review" and run.get("review") == "pending" and run.get("status") == "done":
        waiting = [t["id"] for t in plan["tasks"] if t.get("reviews") == task["id"] and not task_complete(plan, topic, t)]
        if waiting:
            return f"chờ review {', '.join(waiting)}" if vi else f"waits for review {', '.join(waiting)}"
        return "review it (references/gate56-accept.md)"
    if run.get("review") == "passed":
        done = "xong" if vi else "complete"
        return "integrate" if repo_writer(task) and uses_worktrees(plan) and not run.get("merged") else done
    slot, why = route(plan, topic, task, runs)
    return why if slot is None else f"slot {slot}: {why}"


def board(topic):
    plan = load_plan(topic)
    info = derive(plan, topic)
    vi = plan["lang"] == "vi"
    L = TEXT[plan["lang"]]
    head = (["Task", "Chạy", "Trạng thái", "Worker hiện tại", "Phút: đã chạy / giới hạn", "Việc kế tiếp"] if vi else
            ["Task", "Run", "State", "Current worker", "Min: spent / limit", "Next"])
    rows = []
    for t in plan["tasks"]:
        x, runs = info[t["id"]], ledger(topic, t["id"])["runs"]
        number = L["round"].format(n=x["round"])
        run = (f"{number}, {L['async']} ({', '.join(x['with'])})" if x["with"] else f"{number}, {L['sync']}") \
            if plan.get("strategy") else "-"
        if not runs:
            blocked = [d for d in t.get("depends_on", []) if not ready(plan, topic, t, d)]
            wait_for = (("chờ " if vi else "waits for ") + ", ".join(blocked)) if blocked else ("sẵn sàng" if vi else "ready")
            rows.append([t["id"], run, "chưa chạy" if vi else "not started", short_row(t, 0),
                         f"0 / {x['est']}", wait_for])
            continue
        r, folder = runs[-1], topic / t["id"]
        start = dt.datetime.fromisoformat(r["launched_at"]).timestamp()
        end = (folder / "done").stat().st_mtime if (folder / "done").exists() else time.time()
        state = r["status"] + (f" ({r['reason']})" if r.get("reason") else "")
        if r["status"] == "done" and t["kind"] != "review":
            state += f", review {r['review']}"
        rows.append([t["id"], run, f"{r['run_id']}: {state}", short_row(t, r["slot"]),
                     f"{(end - start) / 60:.0f} / {r.get('limit_min', x['est'])}", next_obligation(plan, topic, t, runs)])
    return "\n".join(table(head, rows))


def ready(plan, topic, task, dep):
    dep_task, done = find_task(plan, dep), last_run(topic, dep)
    if dep_task["kind"] == "review" or task.get("reviews") == dep:
        return done.get("compliance") == "passed" and done.get("status") == "done"
    return task_complete(plan, topic, dep_task)


def cmd_board(a):
    print(board(a.topic))


def cmd_prompt(a):
    plan = load_plan(a.topic)
    task = find_task(plan, a.task)
    print(compose(plan, a.topic, task, ledger(a.topic, a.task)["runs"])[0])


def cmd_launch(a):
    plan = approved_plan(a.topic)
    folder, entry, argv = register(a.topic, plan, a)
    limit_s = entry["limit_min"] * timing.minute_s()
    where = entry["working_folder"]
    if a.detach:
        helper = [sys.executable, str(ME), "_exec", str(folder), where, str(limit_s), "--", *argv]
        subprocess.Popen(helper, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
        for _ in range(50):
            if (folder / "launch.pid").exists() or (folder / "done").exists():
                break
            time.sleep(0.1)
        pid = (folder / "launch.pid").read_text() if (folder / "launch.pid").exists() else None
        update_last(a.topic, a.task, process_id=pid)
        print(f"launched {a.task} {entry['run_id']} slot={entry['slot']} pid={pid}, stops itself at "
              f"{entry['limit_min']} min.")
        print(session_check(entry))
    else:
        print(f"running {a.task} {entry['run_id']} slot={entry['slot']} (use this form only as the host's "
              "background task)", flush=True)
        print(session_check(entry), flush=True)
        code = execute(folder, where, argv, limit_s)
        print(f"{a.task} finished, exit.code={code}. Now run: check --task {a.task}")
    print(board(a.topic))


def session_check(entry):
    command = machine.adapters().get(entry["cli"], {}).get("sessions")
    if command:
        return f"SESSION CHECK: `{command}` in {entry['working_folder']}: confirm the new session and tell the user how to open it."
    return (f"SESSION CHECK: no session-list command is recorded for {entry['cli']}: ask the user to confirm they can "
            "see this run in that CLI.")


def cmd_exec(a):
    execute(Path(a.folder), a.cwd, a.command[1:] if a.command[:1] == ["--"] else a.command, a.limit)


def cmd_host_start(a):
    plan = approved_plan(a.topic)
    folder, entry, _ = register(a.topic, plan, a, host_task_id=a.host_task_id, caller="host")
    print(f"registered host run {a.task} {entry['run_id']} ({entry['model']}, effort {entry['effort']})\n"
          f"Give the subagent exactly the contents of {folder / 'prompt.txt'}, working folder {entry['working_folder']}.")


def cmd_host_done(a):
    folder = a.topic / a.task
    if a.log:
        (folder / "run.log").write_bytes(Path(a.log).read_bytes())
    (folder / "exit.code").write_text(str(a.exit))
    (folder / "done").write_text("")
    print(f"host run of {a.task} marked done, exit.code={a.exit}")


def cmd_self_start(a):
    plan = approved_plan(a.topic)
    folder, entry, _ = register(a.topic, plan, a, caller="self")
    print(f"you are doing {a.task} yourself ({entry['run_id']}). Instructions and checklist: {folder / 'prompt.txt'}\n"
          f"Work in {entry['working_folder']}.\nNEXT: when finished: dta.py self-done --topic {a.topic} --task {a.task}, "
          "then check, then launch its reviewer. You never approve your own work without that review.")


def cmd_self_done(a):
    if last_run(a.topic, a.task).get("cli") != "self":
        raise Refused(f"{a.task} is not a step you are doing")
    folder = a.topic / a.task
    (folder / "run.log").write_text("done by the chatting agent\n")
    (folder / "exit.code").write_text("0")
    (folder / "done").write_text("")
    print(f"{a.task} marked done. NEXT: dta.py check --topic {a.topic} --task {a.task}")


def write_handoff(folder, said, changed):
    """handoff.md: what the stopped worker reported, or what the script can see when it reported nothing."""
    if said:
        lines = ["# Handoff (from the worker)", *(f"{label}: {said[k] or 'none'}" for k, label in timing.FIELDS.items())]
    else:
        log = folder / "run.log"
        tail = log.read_text(encoding="utf-8", errors="replace").splitlines()[-20:] if log.exists() else []
        lines = ["# Handoff (built by the script: the worker was stopped without writing one)",
                 f"Files changed: {', '.join(changed) or 'none'}", "Not done: unknown, check the brief against the files",
                 "Last log lines:", "~~~", *tail, "~~~"]
    write_text(folder / "handoff.md", "\n".join(lines) + "\n")


def write_resume(folder, run, reason, changed):
    log = folder / "run.log"
    tail = log.read_text(encoding="utf-8", errors="replace").splitlines()[-20:] if log.exists() else []
    handoff = folder / "handoff.md"
    said = [handoff.read_text(encoding="utf-8").strip()] if handoff.exists() else []
    batches = sorted(p.name for p in (folder / "results").glob("*")) if (folder / "results").is_dir() else []
    write_text(folder / "resume.md", "\n".join([
        f"# Resume after {run['run_id']} ({reason})",
        "Continue the remaining work. Do not redo what is already done. Inspect partial changes first.", *said,
        f"Worker before: {run['worker']}", f"Folder: {run['working_folder']}",
        f"Files changed by that run: {changed or 'none'}",
        f"Result batches present: {batches or 'none'}", "Last log lines:", "~~~", *tail, "~~~", ""]))


def mark_machine(run, reason):
    """A model the vendor no longer serves, or a lost login, is remembered for the next plan."""
    data = machine.registry()
    if reason == "model":
        m = data["models"].get(f"{run['cli']}:{run['model']}")
        if m:
            m.update(status="unsupported", confirmed=False, detail="refused by the vendor during a task")
    elif reason == "auth" and run["cli"] in data["scan"]:
        data["scan"][run["cli"]]["login"] = "no"
    else:
        return
    machine.save_data("machine.json", data)


def silent_failure(folder, code, changed):
    """Some CLIs exit 0 on a login or limit error. Only a very short log with no change counts."""
    log = folder / "run.log"
    if code != 0 or changed or not log.exists():
        return None
    text = log.read_text(encoding="utf-8", errors="replace").strip()
    return machine.classify_text(text) if len(text) < 400 else None


def cmd_check(a):
    plan = approved_or_loaded(a.topic)
    task = find_task(plan, a.task)
    folder = a.topic / a.task
    led = ledger(a.topic, a.task)
    if not led["runs"]:
        raise Refused(f"no run for {a.task}")
    run = led["runs"][-1]
    if run.get("compliance") != "pending":
        raise Refused(f"{a.task} {run['run_id']} was already checked: compliance={run['compliance']}")
    if not (folder / "done").exists():
        raise Refused("no 'done' marker: the run is not finished. Do not read its result.")
    try:
        code = int((folder / "exit.code").read_text().strip())
    except (OSError, ValueError):
        code = None
    draft = run.get("draft")
    before, after = run["baseline"], snapshot(plan["base"] if draft else run["working_folder"])
    problems = []
    if after["head"] != before["head"]:
        problems.append("HEAD moved (a commit, checkout or reset happened)")
    if after["branch"] != before["branch"]:
        problems.append(f"branch changed: {before['branch']} -> {after['branch']}")
    changed = changed_paths(before, after)
    files = None
    if draft:
        if changed:
            problems.append(f"a draft step changed the project: {changed}")
        files = tree(run["working_folder"])
        top = os.path.realpath(run["working_folder"]) + os.sep
        links = [n for n, d in files.items() if d.startswith("link:")
                 and not os.path.realpath(os.path.join(top, n)).startswith(top)]
        if links:
            problems.append(f"links pointing outside the draft folder: {links}")
        changed = sorted(n for n in set(files) | set(run["out_before"]) if files.get(n) != run["out_before"].get(n))
    elif not task["writes"] and changed:
        problems.append(f"read-only run changed files: {changed}")
    elif task["writes"]:
        outside = [n for n in changed if not path_allowed(n, task["allowed_paths"])]
        if outside:
            problems.append(f"changes outside allowed paths: {outside}")
    verdict = "failed" if problems else "passed"
    auto = classify(folder, run, code, changed)
    hidden = silent_failure(folder, code, changed)
    auto = auto or hidden
    reason = a.reason or auto
    if a.reason and auto not in (None, "error", "launch", a.reason) and not a.evidence:
        raise Refused(f"the log says '{auto}', not '{a.reason}'. Add --evidence \"<what you saw>\" to override.")
    status = "done" if code == 0 and not a.reason and not hidden else "failed"
    log = folder / "run.log"
    said = timing.parse_handoff(log.read_text(encoding="utf-8", errors="replace") if log.exists() else "")
    if status == "done" and timing.work_left(said):
        status, reason = "failed", "handoff"
    if reason in timing.STOPPED:
        write_handoff(folder, said, changed)
    if hidden and not a.reason:
        print(f"exit 0, but the short log is an error message ({hidden}): not counted as done.")
    if status == "done" and task["writes"] and not changed and not a.allow_empty:
        status, reason = "failed", "error"
        print("exit 0 but nothing changed (a denied tool can still exit 0). If nothing needed to change: --allow-empty.")
    update_last(a.topic, a.task, exit_code=code, compliance=verdict, status=status, reason=reason, reason_auto=auto,
                evidence=a.evidence, changed=changed, finished_ts=(folder / "done").stat().st_mtime,
                digest=tree_digest(files) if files is not None else None)
    print(f"exit.code={code}  changed={changed}  compliance={verdict}  failure={reason or 'none'}")
    for p in problems:
        print("VIOLATION:", p)
    if problems:
        raise Refused("stop, show the user, undo nothing without their agreement")
    if reason:
        mark_machine(run, reason)
        write_resume(folder, run, reason, changed)
        try:
            slot, why = route(plan, a.topic, task, ledger(a.topic, a.task)["runs"])
        except Refused as exc:
            slot, why = None, str(exc)
        nxt = f"NEXT: {why}" + ("" if slot is None else f" -> slot {slot} = {row_text(task['rows'][slot])}")
        if reason == "handoff" and slot is not None:
            print(f"the worker handed off with work left. {nxt}")
            return
        raise Refused(f"the run failed. Tell the user, then follow references/recover.md. {nxt}")


def approved_or_loaded(topic):
    """Finished runs can be checked even if a model was just marked unusable."""
    try:
        return load_plan(topic)
    except Refused as refused:
        raw = read_json(topic / "plan.json")
        for t in raw["tasks"]:
            t.setdefault("kind", steps.WORK.get(t.get("work"), {}).get("kind"))
            t.setdefault("work", t["kind"])
            if not t["kind"] or not t.get("rows"):
                raise refused
            t["writes"] = t["kind"] == "write"
            for r in t["rows"]:
                r.setdefault("effort", "-")
                r["family"] = family_of(r["cli"])
                r["mode"] = "write" if t["writes"] else "read"
            if t["kind"] == "review":
                t.setdefault("weight", "Small")
        return raw


def cmd_review(a):
    plan = approved_or_loaded(a.topic)
    task = find_task(plan, a.task)
    if task["kind"] == "review":
        raise Refused("a review task has no review of its own: record your decision on the task it reviewed")
    run = update_last(a.topic, a.task)
    if run.get("review") == "passed":
        raise Refused("this run is already reviewed")
    if run.get("compliance") == "pending":
        raise Refused("run 'check' before the review")
    if a.result == "passed":
        if run.get("compliance") != "passed":
            raise Refused("compliance has not passed; review cannot pass")
        if run.get("status") != "done":
            raise Refused("the run did not finish with exit 0")
        if run.get("draft") and tree_digest(tree(run["working_folder"])) != run.get("digest"):
            raise Refused("the draft changed after the checked run: only a run's output can be reviewed; "
                          "record 'correction' and run again")
        if steps.WORK[task["work"]].get("taste") and len((a.user_accepts or "").strip()) < 2:
            raise Refused(f"{task['work']} is judged by the user: show them the result and quote them in --user-accepts")
        for r in plan["tasks"]:
            if r.get("reviews") == a.task:
                seen = last_run(a.topic, r["id"])
                ok = seen.get("status") == "done" and seen.get("compliance") == "passed" \
                    and seen.get("reviews_run") == run["run_id"]
                if not ok and not a.user_says:
                    raise Refused(f"reviewer {r['id']} has not finished a review of {run['run_id']}: launch it first. "
                                  "Only the user can waive it (--user-says).")
    update_last(a.topic, a.task, review=a.result, review_note=a.note, reviewed_at=now(), review_waived=a.user_says,
                user_accepts=a.user_accepts)
    if run["cli"] != "self" and a.result in ("passed", "failed"):
        earlier = ledger(a.topic, a.task)["runs"][:-1]
        fixed = any(r.get("review") == "correction" and (r.get("cli"), r.get("model")) == (run["cli"], run["model"])
                    for r in earlier)
        steps.record_score(f"{run['cli']}:{run['model']}", task["work"],
                           "rejected" if a.result == "failed" else "fixed" if fixed else "first")
    if a.result == "passed":
        data = machine.registry()
        m = data["models"].get(f"{run['cli']}:{run['model']}")
        if m is not None:
            m["passed"] = list(dict.fromkeys(m.get("passed", []) + [f"{run['effort']}/{task['kind']}"]))
            machine.save_data("machine.json", data)
    if a.result == "failed":
        write_resume(a.topic / a.task, run, "rejected: " + a.note, run.get("changed"))
    print(f"{a.task}: review={a.result}")


def project_of(topic):
    """The git folder a topic belongs to; creates the topic folder if its handoff root is ignored by git."""
    if not re.match(r"\d{4}-\d\d-\d\d-[a-z0-9-]+$", topic.name):
        raise Refused("a topic folder is named YYYY-MM-DD-<lowercase-topic>")
    probe = topic
    while not probe.is_dir():
        probe = probe.parent
    base = git_text(probe, "rev-parse", "--show-toplevel")
    if not git_ok(base, "check-ignore", "-q", str(topic.parent) + "/x"):
        raise Refused(f"{topic.parent} is not ignored by git: ask the user to add it to .gitignore")
    topic.mkdir(parents=True, exist_ok=True)
    return base


def option_rows(base, work, weight):
    """Who could do a step: recommended model, one of another vendor, the chatting agent, both models."""
    first, other = steps.two(steps.candidates(base, work, weight))
    own = steps.self_row()
    own_family = family_of("self") if own else None
    review = lambda family: (r := steps.reviewer_for(base, weight, family)) and r["key"] \
        or machine.tr("no other-vendor model yet", "chưa có model hãng khác")
    return first, other, own, own_family, review


def cmd_ask(a):
    """Print the question 'who does this step' with a recommendation built from facts on this machine."""
    base = project_of(a.topic)
    if a.lang:
        machine.set_lang(a.lang)
    tr = machine.tr
    vi = machine.lang() == "vi"
    here = f"python3 {ME} decide --topic {a.topic}"
    if a.work:
        if a.work not in steps.WORK or a.work == "review":
            raise Refused(f"--work must be one of {[w for w in steps.WORK if w != 'review']}")
        task = {"id": a.task or "", "work": a.work}
        done = steps.decision_for(a.topic, task)
        if done and not a.again:
            print(f"ALREADY DECIDED for {a.work}: {done['by']} {' '.join(done['models'])} (user: \"{done['quote']}\"). "
                  "Do not ask again; if the user wants to change it, --again.")
            return
        weight = a.weight
        first, other, own, own_family, review = option_rows(base, a.work, weight)
        out = steps.WORK[a.work]["output"]
        where = {"repo": tr("writes into the project", "ghi vào dự án"),
                 "draft": tr("draft folder (no worktree)", "thư mục nháp (không worktree)"),
                 None: tr("writes no file", "không ghi file")}[out]
        print(tr("## Who does this step?", "## Ai làm step này?") + f"\n\nStep: **{a.title or a.work}** · "
              + tr("kind: ", "loại việc: ") + steps.label(a.work, vi) + tr(" · weight: ", " · độ nặng: ") + f"{weight} · {where}\n")
        rows, n = [], 0
        for c, name in ((first, tr("Delegate (recommended)", "Giao (đề xuất)")), (other, tr("Delegate, other model", "Giao model khác"))):
            if c:
                n += 1
                rows.append([n, name, c["key"], c["why"], review(c["family"])])
        n += 1
        rows.append([n, tr("The chatting agent does it", "AI đang chat tự làm") + ("" if first else tr(" (recommended)", " (đề xuất)")),
                     own["model"] if own else "?",
                     tr("no worker quota; still reviewed by another vendor", "không tốn quota worker; vẫn có review của hãng khác") if own
                     else tr("register first: machine.py host", "đăng ký trước: machine.py host"),
                     review(own_family) if own else "-"])
        if first and other and (out == "draft" or a.work == "research"):
            rows.append([n + 1, tr("Compare 2 models, you pick", "So 2 model, bạn chọn bản hơn"), f"{first['key']} + {other['key']}",
                         tr("double cost; your pick is saved as a preference", "tốn gấp đôi; lựa chọn của bạn được lưu thành ưu tiên"),
                         review(first["family"])])
        print("\n".join(table(tr(["#", "Choice", "Model", "Why", "Suggested reviewer"],
                                 ["#", "Lựa chọn", "Model", "Vì sao", "Review đề xuất"]), rows)))
        if not first:
            print("\n" + tr("No model tested on this machine has the abilities and tier for this step.",
                            "Không model nào đã thử trên máy này đủ khả năng và tier cho step này."))
        elif not first["proven"]:
            print("\n" + tr("No review result or preference for this kind of work yet: the suggestion rests only on proven abilities "
                            "and tier. It does NOT say which model writes or designs better.",
                            "Chưa có kết quả review hay ưu tiên nào cho loại việc này trên máy bạn: đề xuất chỉ dựa trên khả năng "
                            "đã thử và tier, KHÔNG nói model nào viết hay thiết kế giỏi hơn."))
        scope = f"--task {a.task}" if a.task else f"--work {a.work}"
        print(f"\nASK: paste the table; ask with exactly these choices (question tool, at most 4) and whether the answer covers "
              f"every '{a.work}' step of this topic or only this one. Then STOP.\n"
              f"NEXT: {here} {scope} --by delegate --model <cli:model> --quote \"<their words>\"   "
              "(self: --by self; compare: --by compare --model A --model B; one step only: --task <id>)")
        return
    raw = read_json(a.topic / "plan.json")
    pending = [t for t in raw.get("tasks", []) if t.get("work") != "review" and t.get("kind") != "review"
               and not steps.decision_for(a.topic, {"id": t.get("id"), "work": t.get("work", "code")})]
    if not pending:
        print(f"Every step of the plan has an answer. NEXT: dta.py split --topic {a.topic}")
        return
    plan, problems = steps.split(a.topic, raw, base, ask_first=False)
    print(tr("## Who does these steps?\n", "## Ai làm các step này?\n"))
    print_split(plan, problems)
    if needs_pick(a.topic):
        print("\n" + tr("Preview only: vendors and models are not picked for this delegation yet "
                        "(machine.py scan, vendors, models, select).",
                        "Mới là bản xem trước: đợt này bạn chưa chọn hãng và model "
                        "(machine.py scan, vendors, models, select)."))
    print(f"\nASK: paste the table; ask: delegate all as split here, one model for everything, or which steps should you "
          f"do or compare? Then STOP.\n"
          f"NEXT: {here} --work all --by delegate --quote \"<their words>\"   (one model for all: add --model cli:model; "
          f"per kind: --work <kind> --by ...); then dta.py split --topic {a.topic}")


def print_split(plan, problems):
    """One line per producing task (writer and reviewer), the final review, the load per model and the rules."""
    tr = machine.tr
    vi = machine.lang() == "vi"
    tasks = plan["tasks"]
    reviews = {t.get("reviews"): t for t in tasks if t.get("work") == "review"}

    def who(t):
        if t is None:
            return "-"
        if t.get("by") == "self":
            return tr("the chatting agent", "AI đang chat")
        if not t.get("rows"):
            return tr("nobody: ", "không ai: ") + problems.get(t["id"], "?")
        r = t["rows"][0]
        return f"{r['cli']}:{r['model']}" + ("" if r["effort"] == "-" else f" / {r['effort']}")

    rows = [[t["id"], t.get("title", ""), steps.label(t["work"], vi), t.get("weight", ""), who(t), who(reviews.get(t["id"]))]
            for t in tasks if t.get("work") != "review"]
    if "branch" in reviews:
        rows.append(["RF", tr("final review of the branch", "review cuối cả nhánh"), "review",
                     reviews["branch"].get("weight", ""), "-", who(reviews["branch"])])
    print("\n".join(table(tr(["Task", "Title", "Kind", "Weight", "Does it", "Reviews it"],
                             ["Task", "Tên", "Loại", "Độ nặng", "Giao cho", "Review"]), rows)))
    load = {}
    for t in tasks:
        if t.get("rows") and t.get("by") != "self":
            key = f"{t['rows'][0]['cli']}:{t['rows'][0]['model']}"
            load.setdefault(key, [0, 0])[t.get("work") == "review"] += 1
    print("\n" + "\n".join(table(tr(["Model", "Writes", "Reviews"], ["Model", "Số task làm", "Số lần review"]),
                                  [[k, *v] for k, v in load.items()])))
    print("\n" + steps.policy_line())


def cmd_split(a):
    """Write the rows of plan.json: who does and who reviews each task."""
    base = project_of(a.topic)
    asked_for(a.topic)
    path = a.topic / "plan.json"
    plan, problems = steps.split(a.topic, read_json(path), base, again=a.again)
    write_json(path, plan)
    print_split(plan, problems)
    if problems:
        print("\nSTOP: " + "; ".join(f"{k}: {v}" for k, v in problems.items())
              + ". Tell the user; do not write these rows by hand without their words.")
        return
    print(f"\nNEXT: dta.py render --topic {a.topic}   (rows are in plan.json; --again splits from scratch)")


def cmd_decide(a):
    project_of(a.topic)
    if len(a.quote.strip()) < 2:
        raise Refused("--quote must be the user's own words")
    if not (a.task or a.work):
        raise Refused("give --work <kind or all> or --task <id>")
    if a.work and a.work != "all" and a.work not in steps.WORK:
        raise Refused(f"--work must be 'all' or one of {list(steps.WORK)}")
    models = a.model or []
    unknown = [m for m in models if m not in machine.registry()["models"]]
    if unknown:
        raise Refused(f"not in the machine registry: {unknown}")
    if a.by == "self":
        if models:
            raise Refused("--by self takes no --model")
        if not steps.self_row():
            raise Refused("register the chatting agent first: machine.py host --name ... --family <vendor>")
    if a.no_review and a.by != "self":
        raise Refused("--no-review goes with --by self only: delegated work is reviewed through the plan")
    if a.by == "compare":
        work = a.work
        if len(set(models)) != 2 or not work or work == "all" \
                or not (steps.WORK[work]["output"] == "draft" or work == "research"):
            raise Refused("compare needs --work (a draft kind or research) and two different --model")
    data = steps.decisions(a.topic)
    entry = {"by": a.by, "models": models, "quote": a.quote.strip(), "at": now()}
    if a.no_review:
        entry["no_review"] = True
    if a.task:
        data["task"][a.task] = entry
    else:
        if a.work == "all":
            data = {"work": {}, "task": data["task"]}
        data["work"]["*" if a.work == "all" else a.work] = entry
    write_json(a.topic / "decisions.json", data)
    print(f"recorded: {a.task or a.work} -> {a.by} {' '.join(models)}")
    planned = (a.topic / "plan.json").exists()
    if a.by == "self" and not planned:
        if a.no_review:
            print("NEXT: do the step yourself: no worker, no review. When you report it, say nobody reviewed it.")
        else:
            print("ASK: should another vendor's model review your own work? (recommended: yes)\n"
                  f"NEXT: yes -> write {a.topic}/plan.json (task \"by\": \"self\" + its review task), then dta.py render --topic {a.topic}\n"
                  f"      no -> dta.py decide --topic {a.topic} {'--task ' + a.task if a.task else '--work ' + a.work} "
                  "--by self --no-review --quote \"<their words>\"")
        return
    after = {"self": "set \"by\": \"self\" on that task in plan.json (no rows); its reviewer is another vendor",
             "delegate": "if this delegation has no vendor and model pick yet, do it (machine.py scan, vendors, models, select); "
                         "then dta.py split --topic <topic> writes the rows",
             "compare": "write 2 tasks with the same \"variant_of\", one per model; after review ask the user to pick: dta.py prefer"}
    print(f"NEXT: {after[a.by]}; then dta.py render --topic {a.topic}")


def cmd_prefer(a):
    if len(a.quote.strip()) < 2:
        raise Refused("--quote must be the user's own words")
    steps.add_preference(a.work, a.model)
    print(f"preference for {a.work} on this machine: {a.model}")


def cmd_publish(a):
    """Copy a reviewed draft into the project, or record that it stays a draft. Only on the user's words."""
    plan = approved_plan(a.topic)
    task = find_task(plan, a.task)
    if not task.get("draft"):
        raise Refused(f"{a.task} is not a draft step")
    if len(a.quote.strip()) < 2:
        raise Refused("--quote must be the user's own words")
    run = last_run(a.topic, a.task)
    if run.get("review") != "passed":
        raise Refused(f"{a.task} has not passed review: nothing leaves the draft folder")
    out = Path(run["working_folder"])
    files = tree(out)
    if tree_digest(files) != run.get("digest"):
        raise Refused("the draft changed after it was reviewed: run and review it again")
    if a.keep:
        update_last(a.topic, a.task, published="kept as draft")
        print(f"{a.task}: kept as a draft in {out}")
        return
    if not a.to:
        raise Refused("give --to <path inside the project> or --keep")
    active = [f.name for f, r in all_runs(a.topic.parent) if is_active(f, r)]
    if active:
        raise Refused(f"runs are active ({', '.join(active)}): publishing now would look like their change")
    base = Path(os.path.realpath(plan["base"]))
    dest = Path(os.path.realpath(base / a.to))
    inside = lambda p, root: p == root or root in p.parents
    if not inside(dest, base) or dest == base or inside(dest, base / ".git") or inside(dest, Path(os.path.realpath(a.topic.parent))):
        raise Refused(f"--to must be a path inside the project, outside .git and the handoff root: {a.to}")
    if any(d.startswith("link:") for d in files.values()):
        raise Refused("the draft contains links: ask the user")
    single = len(files) == 1 and not a.to.endswith("/") and not dest.is_dir()
    pairs = [(out / n, dest if single else dest / n) for n in files]
    if any(not inside(Path(os.path.realpath(t)), base) for _, t in pairs):
        raise Refused("a target path leaves the project through a link")
    clash = [str(t.relative_to(base)) for f, t in pairs if t.exists() and t.read_bytes() != f.read_bytes()]
    if clash and not a.overwrite:
        raise Refused(f"these files exist and differ: {clash}. Show the user; --overwrite only if they say so.")
    for f, t in pairs:
        t.parent.mkdir(parents=True, exist_ok=True)
        t.write_bytes(f.read_bytes())
    update_last(a.topic, a.task, published=a.to, publish_quote=a.quote.strip())
    print(f"{a.task}: copied {len(pairs)} file(s) into the project (not committed):\n  " +
          "\n  ".join(str(t.relative_to(base)) for _, t in pairs))


def topics(root):
    return sorted(p for p in Path(root).glob("????-??-??-*") if p.is_dir())


def self_only(topic):
    """The user kept every step of this topic in the chat, without review: no model is needed."""
    if (topic / "plan.json").exists():
        return False
    data = steps.decisions(topic)
    said = list(data["work"].values()) + list(data["task"].values())
    return bool(said) and all(d["by"] == "self" and d.get("no_review") for d in said)


def topic_next(topic):
    """(settled, [actions]) of one topic."""
    here = f"--topic {topic}"
    if not (topic / "plan.json").exists():
        if self_only(topic):
            return True, []
        return False, [f"write {topic}/plan.json (references/gate2-plan.md)"]
    state = approval_state(topic)
    try:
        plan = load_plan(topic)
    except Refused as exc:
        return False, [f"fix the plan or the machine, then render:\n{exc}"]
    if state == "missing":
        return False, [f"dta.py render {here}  (references/gate2-plan.md step 9)"]
    if state == "draft":
        if not plan.get("strategy"):
            return False, [f"ASK the user to pick A/B/C/D under the table, then: dta.py choose {here}"]
        return False, [f"ASK the user to approve the table, then: dta.py approve {here} --quote \"<their words>\""]
    if state == "changed":
        return False, [f"the plan changed after approval: dta.py render {here}, show it, ask again"]
    actions, waiting = [], []
    for t in plan["tasks"]:
        tid, runs = t["id"], ledger(topic, t["id"])["runs"]
        cmd = {"host": "host-start", "self": "self-start"}.get(t["rows"][0]["cli"], "launch")
        if not runs:
            if all(ready(plan, topic, t, d) for d in t["depends_on"]):
                actions.append(f"dta.py {cmd} {here} --task {tid}   (references/gate4-run.md)")
            continue
        if task_complete(plan, topic, t):
            continue
        run = runs[-1]
        if is_active(topic / tid, run) and run.get("cli") == "self":
            actions.insert(0, f"dta.py self-done {here} --task {tid}   (when you have finished this step)")
        elif is_active(topic / tid, run):
            waiting.append(f"{tid} is running: wait, do not read its result")
        elif run.get("compliance") == "pending":
            actions.insert(0, f"dta.py check {here} --task {tid}   (references/gate56-accept.md)")
        elif run.get("compliance") == "failed":
            actions.insert(0, f"{tid} violated the rules: show the user and ask")
        elif run.get("review") == "passed" and repo_writer(t):
            actions.append(f"dta.py integrate {here} --task {tid} --message \"<commit message>\"")
        elif run.get("status") == "done" and run.get("review") == "pending" and t["kind"] != "review":
            pending_reviews = [r for r in plan["tasks"] if r.get("reviews") == tid and not task_complete(plan, topic, r)]
            if not pending_reviews:
                actions.append(f"review {tid} yourself (reviewer findings included), then: dta.py review {here} "
                               f"--task {tid} --result passed|correction|failed --note \"...\"")
        else:
            slot, why = route(plan, topic, t, runs)
            if slot is not None:
                actions.append(f"dta.py {cmd} {here} --task {tid}   (slot {slot}: {why})")
            elif t["kind"] != "review":
                actions.append(f"{tid}: {why}")
    actions = list(dict.fromkeys(actions))
    if actions or waiting:
        return False, actions + waiting
    if all(task_complete(plan, topic, t) for t in plan["tasks"]):
        data = ws_load(topic)
        left = [n for n, e in data["entries"].items() if e["state"] not in ("cleaned", "kept-by-user")]
        if left:
            return False, [f"record the final review, then: dta.py wrapup {here}  (shows merge and cleanup questions)"]
        drafts = [t["id"] for t in plan["tasks"] if t.get("draft") and not last_run(topic, t["id"]).get("published")]
        if drafts:
            return False, [f"ASK the user: put draft {d} into the project? dta.py publish {here} --task {d} "
                           "--to <path> --quote \"...\"  (or --keep)" for d in drafts]
        return True, []
    return False, ["some tasks wait for their dependencies: dta.py board " + here]


def cmd_step(a):
    """The one next action, from files only."""
    me = f"python3 {ME.parent}/"
    data = machine.registry()

    def say(action, gate):
        print(f"NEXT: {action}\nREAD: {SKILL_DIR / 'references' / gate}")

    found = topics(a.root) if Path(a.root).is_dir() else []
    if any(self_only(t) for t in found) and all(self_only(t) or topic_next(t.resolve())[0] for t in found):
        return say(f"no open topic: do the step you were given yourself. Before the next producing step: "
                   f"python3 {ME} ask --topic <topic> --work <kind> --title \"...\". "
                   f"If the user delegates: {me}machine.py scan first", "intake.md")
    if not data["scan"]:
        return say(f"{me}machine.py scan --lang <vi|en: the language the user writes>   (own subagents: machine.py host first)", "gate1-machine.md")
    if not data["picked"]:
        return say(f"ask the user to pick vendors from the scan table, then {me}machine.py vendors --pick ... --quote ...", "gate1-machine.md")
    selected = [m for k, m in data["models"].items() if m.get("selected") and k.split(":")[0] in data["picked"]]
    if any(p not in data["listed"] for p in data["picked"]):
        return say(f"{me}machine.py models   (a picked vendor has no model list yet)", "gate1-machine.md")
    root = Path(a.root)
    if data.get("need_select") and selected:
        return say(f"{me}machine.py models, ask the user to pick models for this delegation (⭐ = tested ok), then machine.py select", "gate1-machine.md")
    if not selected:
        if all(p in data["listed"] for p in data["picked"]) and not data.get("need_select"):
            return say(f"ask the user to pick models from the tables, then {me}machine.py select --pick ... --quote ...", "gate1-machine.md")
        return say(f"{me}machine.py models", "gate1-machine.md")
    for cli in data["picked"]:
        if cli != "host":
            _, after, stale = machine.refresh(data, cli)
            print(f"quick check: {cli} {after['version']} login={after['login']}" + (" ⚠ version changed" if stale else ""))
            if after["login"] == "no":
                print(f"  ⚠ {cli} not usable: {machine.adapter(cli).get('login_hint')}")
    machine.save_data("machine.json", data)
    todo = machine.pending(data)
    host_todo = [k for k in todo if k.startswith("host:") and data["models"][k]["status"] in ("untested", "stale")]
    todo = [k for k in todo if not k.startswith("host:")]
    if host_todo:
        return say(f"{me}machine.py host-probe --model {host_todo[0][5:]}", "gate1-machine.md")
    if todo and not any(m["status"] == "usable" for m in selected) or any(data["models"][k]["status"] in ("untested", "stale") for k in todo):
        return say(f"get the user's consent, then {me}machine.py probe --quote ...   (to probe: {', '.join(todo)})", "gate1-machine.md")
    if any(m["status"] == "usable" and not m.get("confirmed") for m in selected):
        return say(f"{me}machine.py report, ask what to change or add, then machine.py confirm", "gate1-machine.md")
    if todo:
        print(f"note: could not re-probe {', '.join(todo)} (temporary error or auth)")
    open_topics = []
    for topic in topics(root) if root.is_dir() else []:
        settled, actions = topic_next(topic.resolve())
        if not settled:
            open_topics.append((topic.resolve(), actions))
    if not open_topics:
        if data.get("pick_used"):
            return say(f"no open topic. Before any producing step: python3 {ME} ask --topic <new topic> "
                       f"--work <kind> --title \"...\". If the user delegates: {me}machine.py scan, ask vendors and models again "
                       "(⭐ = tested ok; tested models are not probed again)", "intake.md")
        return say(f"machine ready, no open topic. Before any producing step: python3 {ME} ask "
                   "--topic <topic> --work <kind> --title \"...\"; several tasks: write a plan.", "intake.md")
    topic, actions = open_topics[-1]
    full = lambda text: text.replace("dta.py ", f"python3 {ME} ")
    if len(open_topics) > 1:
        print(f"{len(open_topics) - 1} other open topic(s): {', '.join(t.name for t, _ in open_topics[:-1])}")
    if (topic / "plan.json").exists() and any(topic.glob("*/ledger.json")):
        try:
            print(board(topic))
        except Refused as exc:
            print("WARNING:", exc)
    print(f"NEXT: {full(actions[0])}")
    for extra in actions[1:]:
        print(f"THEN: {full(extra)}")
    first = actions[0].split("   ")[0]
    gate = next((g for key, g in (("dta.py launch", "gate4-run.md"), ("dta.py host-start", "gate4-run.md"),
                                  ("dta.py self-", "gate4-run.md"), ("publish", "gate56-accept.md"),
                                  ("dta.py check", "gate56-accept.md"), ("dta.py integrate", "workspaces.md"),
                                  ("wrapup", "workspaces.md"), ("violated", "recover.md"), ("is running", "gate4-run.md"),
                                  ("review ", "gate56-accept.md")) if key in first), "gate2-plan.md")
    print(f"READ: {SKILL_DIR / 'references' / gate}")


def cmd_status(a):
    if not Path(a.root).is_dir():
        print(f"no handoff root at {a.root}: nothing to resume")
        return
    for topic in topics(a.root):
        topic = topic.resolve()
        am = topic / "assignments.md"
        text = am.read_text(encoding="utf-8") if am.exists() else ""
        head = [l for l in text.split("\n") if re.match(r"(Status|Next step):", l)]
        print(f"== {topic.name}")
        print("  " + ("\n  ".join(head) if head else "no assignments.md / no Status line: treat as draft"))
        if not (topic / "plan.json").exists():
            print("  no plan.json (older topic): rebuild plan.json from assignments.md and get approval again")
            continue
        try:
            if approval_state(topic) == "changed":
                print("  WARNING: plan or default flags changed after approval")
            if any(topic.glob("*/ledger.json")):
                print(board(topic))
        except Refused as exc:
            print("  WARNING:", exc)


def cmd_reset_check(a):
    blockers = [f"{f}: run {r.get('run_id')} {r.get('status')}" for f, r in all_runs(a.root) if is_active(f, r)]
    for topic in topics(a.root) if Path(a.root).is_dir() else []:
        for name, e in ws_load(topic)["entries"].items():
            if e["state"] not in ("cleaned", "kept-by-user"):
                blockers.append(f"{topic.name}: worktree '{name}' is {e['state']}")
    if blockers:
        raise Refused("reset is blocked:\n  - " + "\n  - ".join(blockers))
    print("no blocker in this project. Other projects are not checked: ask the user.")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest="cmd", required=True)

    def add(name, fn, *specs):
        p = sub.add_parser(name)
        for flags, kw in specs:
            p.add_argument(*flags, **kw)
        p.set_defaults(fn=fn)

    topic = (["--topic"], {"type": lambda s: Path(s).resolve(), "required": True})
    task = (["--task"], {"required": True})
    slot = (["--slot"], {"type": int})
    cwd = (["--cwd"], {})
    nxt = (["--next"], {})
    root = (["--root"], {"default": ".superpowers/diff-agents"})
    quote = (["--quote"], {"required": True})
    says = [(["--after-violation"], {}), (["--user-says"], {})]
    add("step", cmd_step, root)
    add("hash", cmd_hash, (["skill_dir"], {}))
    add("ask", cmd_ask, topic, (["--work"], {}), (["--task"], {}), (["--title"], {}),
        (["--weight"], {"choices": TIERS, "default": "Medium"}), (["--again"], {"action": "store_true"}), (["--lang"], {"choices": ["vi", "en"]}))
    add("decide", cmd_decide, topic, (["--work"], {}), (["--task"], {}), (["--by"], {"choices": steps.DECIDERS, "required": True}),
        (["--model"], {"action": "append"}),
        (["--no-review"], {"action": "store_true"}), quote)
    add("split", cmd_split, topic, (["--again"], {"action": "store_true"}))
    add("prefer", cmd_prefer, (["--work"], {"required": True}), (["--model"], {"required": True}), quote)
    add("publish", cmd_publish, topic, task, (["--to"], {}), (["--keep"], {"action": "store_true"}),
        (["--overwrite"], {"action": "store_true"}), quote)
    add("self-start", cmd_self_start, topic, task, slot, cwd, *says)
    add("self-done", cmd_self_done, topic, task)
    add("render", cmd_render, topic, nxt)
    add("choose", cmd_choose, topic, nxt, (["--strategy"], {"choices": STRATEGIES, "required": True}), quote)
    add("approve", cmd_approve, topic, nxt, quote)
    add("next", cmd_next, topic, task)
    add("prompt", cmd_prompt, topic, task)
    add("board", cmd_board, topic)
    add("launch", cmd_launch, topic, task, slot, cwd, (["--detach"], {"action": "store_true"}), *says)
    add("_exec", cmd_exec, (["folder"], {}), (["cwd"], {}), (["limit"], {"type": float}), (["command"], {"nargs": argparse.REMAINDER}))
    add("host-start", cmd_host_start, topic, task, slot, cwd, (["--host-task-id"], {"required": True}), *says)
    add("host-done", cmd_host_done, topic, task, (["--exit"], {"type": int, "required": True}), (["--log"], {}))
    add("check", cmd_check, topic, task, (["--reason"], {"choices": REASONS}), (["--evidence"], {}),
        (["--allow-empty"], {"action": "store_true"}))
    add("review", cmd_review, topic, task, (["--result"], {"choices": ["passed", "failed", "correction"], "required": True}),
        (["--note"], {"required": True}), (["--user-says"], {}), (["--user-accepts"], {}))
    add("integrate", cmd_integrate, topic, task, (["--message"], {"required": True}))
    add("wrapup", cmd_wrapup, topic, (["--merge"], {"action": "store_true"}), (["--clean"], {"action": "store_true"}),
        (["--abandon"], {"action": "store_true"}), (["--keep"], {}), (["--quote"], {}))
    add("status", cmd_status, root)
    add("reset-check", cmd_reset_check, root)
    args = ap.parse_args()
    try:
        args.fn(args)
    except Refused as exc:
        print(f"REFUSED: {exc}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
