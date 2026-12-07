#!/usr/bin/env python3
"""Machine registry for diff-type-subagents (standard library only).

Which vendor CLIs are installed and signed in, which of their models really answer, what each can
do (read, write, run commands, web), and the special flags the user allowed for one project.
Exit 0 = ok, exit 1 = REFUSED. A refusal is a stop: fix the cause or ask the user.
"""
import argparse
import datetime as dt
import hashlib
import json
import os
import re
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
from pathlib import Path

SKILL_DIR = Path(__file__).resolve().parent.parent
# Flags that remove approvals, the sandbox or folder trust. Banned unless the user granted the exact
# flag to the exact project ('grant').
FORBIDDEN_FLAGS = [
    r"^--dangerously", r"^--allow-dangerously", r"^--yolo$", r"^yolo$", r"^-y$", r"^--skip-permissions",
    r"^--bypass", r"^--no-sandbox", r"danger-full-access", r"^bypassPermissions$", r"^--trust-all-tools",
    r"^--allow-all", r"^--auto-approve", r"^--skip-trust$", r"^--trust$",
]
# First match wins. Only the end of the output of a call that exited non-zero is read.
LOG_CLASSES = [
    ("rate-limit", r"hit your (opus|sonnet|haiku|fable) (\w+ )?limit"),
    ("quota", r"hit your (session|weekly|usage|monthly)[\w ']*limit|insufficient_quota|usage limit (reached|exceeded)|"
              r"quota (exceeded|exhausted)|spend limit"),
    ("rate-limit", r"rate.?limit|too many requests|\b429\b[^\n]{0,60}(error|exhausted|limit)|"
                   r"(error|status|http)[^\n]{0,30}\b429\b|resource_exhausted|slow_down"),
    ("server", r"overloaded_error|server_is_overloaded|internal server error|service unavailable|bad gateway|"
               r"(api error|status|http)[^\n]{0,30}\b5\d\d\b|\b(500|502|503|504|529)\b[^\n]{0,40}(error|unavailable|overload)"),
    ("auth", r"authentication[_ ]error|authentication required|unauthorized|invalid api key|not logged in|"
             r"please (run )?/?login|please set an auth method"),
    ("model", r"model[^\n]{0,90}(not found|not supported|does not exist|is not available|no longer|retired|"
              r"deprecated|may not exist|not have access)|unknown model|invalid model|unsupported model|model_not_found"),
]
TIERS = ["Small", "Medium", "Heavy", "Very heavy"]


class Refused(Exception):
    pass


def now():
    return dt.datetime.now().astimezone().isoformat(timespec="seconds")


def classify_text(text):
    tail = "\n".join(text.splitlines()[-30:]).lower()
    for name, pattern in LOG_CLASSES:
        if re.search(pattern, tail):
            return name
    return None


# ---------------------------------------------------------------- where settings live
def homes():
    """Search order: DTA_HOME; ~/.claude/diff-type-subagents (older setups live here); ~/.diff-type-subagents.
    Path.home() gives %USERPROFILE% on Windows and the home folder on macOS and Linux."""
    if os.environ.get("DTA_HOME"):
        return [Path(os.environ["DTA_HOME"])]
    user = Path.home()
    return [user / ".claude" / "diff-type-subagents", user / ".diff-type-subagents"]


def home():
    """Folder that is written to."""
    found = homes()
    for p in found:
        if p.is_dir():
            return p
    if len(found) == 1 or (Path.home() / ".claude").is_dir():
        return found[0]
    return found[1]


def find(name):
    for p in homes():
        if (p / name).is_file():
            return p / name
    return None


def read_data(name, default):
    path = find(name)
    if not path:
        return default
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise Refused(f"invalid JSON in {path}: {exc}")


def save_data(name, data):
    folder = home()
    folder.mkdir(parents=True, exist_ok=True)
    tmp = folder / (name + ".tmp")
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    os.replace(tmp, folder / name)


def registry():
    data = read_data("machine.json", {})
    for key, empty in (("scan", {}), ("picked", []), ("listed", {}), ("models", {}), ("numbering", [])):
        data.setdefault(key, empty)
    return data


def merge(base, extra):
    out = dict(base)
    for k, v in extra.items():
        out[k] = merge(out[k], v) if isinstance(v, dict) and isinstance(out.get(k), dict) else v
    return out


def adapters():
    """Shipped adapters, overridden or extended by <settings folder>/vendors.json (other vendors, extra flags)."""
    base = json.loads((SKILL_DIR / "scripts" / "vendors.json").read_text(encoding="utf-8"))
    return merge(base, read_data("vendors.json", {}))


def adapter(cli):
    found = adapters().get(cli)
    if not found:
        raise Refused(f"no adapter for '{cli}'. Add one to {home() / 'vendors.json'} "
                      "(template: references/templates/vendor.json), then 'scan'.")
    return found


# ---------------------------------------------------------------- project grants
def repo_key(path="."):
    """One key per repository: task worktrees share it."""
    out = subprocess.run(["git", "-C", str(path), "rev-parse", "--path-format=absolute", "--git-common-dir"],
                         capture_output=True, text=True)
    if out.returncode == 0:
        common = Path(out.stdout.strip())
        return os.path.realpath(common.parent if common.name == ".git" else common)
    return os.path.realpath(path)


def project(path):
    return read_data("projects.json", {}).get(repo_key(path), {}) if path else {}


def granted(cli, path, mode=None):
    """Flags the user allowed for this repository. A grant covers write runs unless he widened it."""
    grant = project(path).get("grants", {}).get(cli, {})
    if mode and grant.get("for", "write") not in (mode, "all"):
        return []
    return grant.get("flags", [])


def model_info(key, path=None):
    """Machine record of 'cli:model', overlaid by what was probed with this project's granted flags."""
    entry = registry()["models"].get(key)
    if entry is None:
        return None
    over = project(path).get("caps", {}).get(key)
    if over and granted(key.split(":")[0], path):
        entry = {**entry, **over, "with_grant": True}
    return entry


# ---------------------------------------------------------------- building a worker command
def forbidden_in(tokens):
    flat = []
    for t in tokens:
        flat += [t] + (t.split("=", 1) if "=" in t else [])
    return [t for t in flat if any(re.search(p, t) for p in FORBIDDEN_FLAGS)]


def fill(items, values):
    out = []
    for item in items:
        if item.startswith("{") and item.endswith("}") and item[1:-1] in values and isinstance(values[item[1:-1]], list):
            out += values[item[1:-1]]
        else:
            for k, v in values.items():
                if isinstance(v, str):
                    item = item.replace("{" + k + "}", v)
            out.append(item)
    return out


def effort_args(spec, model, eff):
    """The effort flag, unless the model name already ends in an effort level (agy lists gemini-4-hydrogen-high):
    adding --effort to such a name makes the CLI refuse the model."""
    if not eff:
        return []
    if any(model.endswith(f"-{level}") for level in spec.get("efforts", [])):
        return []
    return fill(spec.get("effort", []), {"effort": eff})


def extras(spec, model):
    return list(spec.get("extra", [])) + list(spec.get("model_extra", {}).get(model, []))


def check_command(cli, argv, prompt, path, mode):
    allowed = set()
    for flag in granted(cli, path, mode):
        allowed |= {flag, *flag.split("=", 1)}
    bad = [t for t in forbidden_in([a for a in argv if a != prompt]) if t not in allowed]
    if bad:
        raise Refused(f"forbidden flag in {cli} command: {bad}. Only the user can allow it, for one project: "
                      "machine.py grant --cli ... --flag=... --quote \"<their words>\"")


def build(cli, model, effort, mode, prompt, run=False, web=False, path=None):
    """The exact argv of a worker. Nobody types flags by hand."""
    spec = adapter(cli)
    binary = registry()["scan"].get(cli, {}).get("path") or spec["binary"]
    eff = effort if effort and effort not in ("-", "default") else ""
    tools = []
    if "tools" in spec:
        t = spec["tools"]
        names = list(t.get(mode, []))
        if run:
            names += t.get("run" if mode == "write" else "run_read", [])
        if web:
            names += t.get("web", [])
        if names:
            tools = [t["flag"], ",".join(dict.fromkeys(names))]
    values = {
        "bin": [binary], "model": model, "prompt": [prompt], "tools": tools,
        "mode": list(spec["modes"][mode]),
        "global": list(spec.get("global", [])) + (spec.get("web", {}).get("global", []) if web else []),
        "web": spec.get("web", {}).get("args", []) if web else [],
        "effort": effort_args(spec, model, eff),
        "special": extras(spec, model) + [f for f in granted(cli, path, mode) if f not in spec["modes"][mode]],
    }
    argv = fill(spec["argv"], values)
    check_command(cli, argv, prompt, path, mode)
    return argv


def build_review(cli, model, effort, base=None, path=None):
    """The vendor's own review mechanism. base=None reviews uncommitted changes (and the branch for claude)."""
    spec = adapter(cli)
    review = spec.get("review")
    if not review:
        raise Refused(f"{cli} has no built-in review in its adapter: use review_method 'manual' or 'skill:<name>'")
    binary = registry()["scan"].get(cli, {}).get("path") or spec["binary"]
    eff = effort if effort and effort not in ("-", "default") else ""
    target = review["target_base"] if base else review["target_uncommitted"]
    values = {"bin": [binary], "model": model, "effort_value": eff,
              "effort": effort_args(spec, model, eff),
              "special": extras(spec, model) + granted(cli, path, "read")}
    if isinstance(target, list):
        values["target"] = fill(target, {"base": base or ""})
    else:
        values["target"] = target.replace("{base}", base or "")
    argv = fill(review["argv"], values)
    check_command(cli, argv, "", path, "read")
    return argv


# ---------------------------------------------------------------- scanning
def call(argv, cwd=None, timeout=60):
    try:
        out = subprocess.run(argv, cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
    except FileNotFoundError:
        return 127, "", ""
    except subprocess.TimeoutExpired as exc:
        return 124, (exc.stdout or b"").decode(errors="replace"), "timeout"
    except OSError as exc:
        return 126, "", str(exc)
    return out.returncode, out.stdout.decode(errors="replace"), out.stderr.decode(errors="replace")


def look(cli, spec):
    """Installed, version, login. Costs no model quota."""
    path = shutil.which(spec["binary"])
    if not path:
        return {"installed": False, "path": None, "version": None, "login": "no", "checked_at": now()}
    code, out, err = call([path, *spec.get("version", ["--version"])])
    lines = [l.strip() for l in (out + "\n" + err).splitlines() if re.search(r"\d+\.\d+", l)]
    version = lines[0] if lines else "unknown"
    login = "unknown"
    if spec.get("login"):
        code, out, err = call([path, *spec["login"]])
        bad = re.search(r"not logged in|authentication required|\"loggedin\":\s*false", (out + err).lower())
        login = "yes" if code == 0 and not bad else "no"
    return {"installed": True, "path": path, "version": version, "login": login, "checked_at": now()}


def refresh(data, cli):
    """Re-look at one vendor. A changed version makes every tested model of that vendor stale."""
    before = data["scan"].get(cli, {})
    after = look(cli, adapter(cli))
    stale = []
    for key, m in data["models"].items():
        if key.startswith(cli + ":") and after["installed"] and m.get("version") and m["version"] != after["version"] \
                and m["status"] != "stale":
            m.update(status="stale", confirmed=False)
            stale.append(key)
    data["scan"][cli] = after
    return before, after, stale


def quick(cli, key=None):
    """Run before every launch: version and login only. Returns a problem string or None."""
    data = registry()
    if cli != "host":
        _, after, _ = refresh(data, cli)
        save_data("machine.json", data)
        if not after["installed"]:
            return f"{cli} is no longer installed"
        if after["login"] == "no":
            return f"{cli} is not logged in ({adapter(cli).get('login_hint', 'log in')})"
    if key:
        m = data["models"].get(key, {})
        if m.get("status") == "stale":
            return f"{cli} changed version: every {cli} model must be probed again (machine.py probe)"
    return None


def recommend():
    return read_data("recommend.json", {"vendors": [], "models": {}})


def import_old():
    """Models recorded by the older skill (models.md) become suggestions only; they are probed again."""
    old = find("models.md")
    if not old or find("recommend.json"):
        return []
    text = old.read_text(encoding="utf-8")
    block = re.search(r"^## Models and effort levels\s*$(.*?)(?=^## |\Z)", text, re.S | re.M)
    rec, got = {"vendors": [], "models": {}, "from": str(old)}, []
    names = {"claude": "claude", "codex": "codex", "agy": "agy", "antigravity": "agy", "gemini": "gemini"}
    for line in (block.group(1).splitlines() if block else []):
        cells = [c.strip().strip("`") for c in line.strip().strip("|").split("|")]
        if len(cells) < 2 or not cells[0] or cells[0].lower() == "vendor" or set(cells[0]) <= set("-: "):
            continue
        cli = names.get(cells[0].split()[0].lower())
        if cli and cells[1]:
            rec["models"].setdefault(cli, []).append(cells[1])
            got.append(f"{cli}:{cells[1]}")
    rec["vendors"] = sorted(rec["models"])
    if got:
        save_data("recommend.json", rec)
    return got


def lang():
    """Language of the tables the user reads. Everything the agent reads is English."""
    return os.environ.get("DTA_LANG") or recommend().get("lang") or "en"


def tr(en, vi, which=None):
    return vi if (which or lang()) == "vi" else en


def set_lang(value):
    rec = recommend()
    rec["lang"] = value
    save_data("recommend.json", rec)


def cmd_lang(a):
    set_lang(a.value)
    print(f"table language: {a.value}\nNEXT: dta.py step")


def table(head, rows):
    cell = lambda v: str(v).replace("|", "\\|").replace("\n", " ")
    return "\n".join(["| " + " | ".join(head) + " |", "|" + "---|" * len(head)] +
                     ["| " + " | ".join(cell(c) for c in r) + " |" for r in rows])


def cmd_scan(a):
    if a.lang:
        set_lang(a.lang)
    data = registry()
    old = import_old()
    host = socket.gethostname()
    if data.get("hostname") and data["hostname"] != host and not a.keep_host:
        raise Refused(f"this configuration was made on '{data['hostname']}', now on '{host}'. Ask the user: "
                      "'setup' (start over) or 'scan --keep-host' (keep it).")
    data["hostname"] = host
    rec = recommend()
    rows, selectable, missing, changed = [], [], [], []
    for cli, spec in adapters().items():
        _, seen, stale = refresh(data, cli)
        if stale:
            changed.append(tr(f"{cli} version changed -> {len(stale)} models must be probed again", f"{cli} đổi version -> {len(stale)} model phải test lại") + f": {', '.join(stale)}")
        if not seen["installed"]:
            missing.append(cli)
            continue
        ok = [k for k, m in data["models"].items() if k.startswith(cli + ":") and m["status"] == "usable"]
        hint = []
        if ok:
            hint.append(tr(f"{len(ok)} models tested ok", f"đã test ok {len(ok)} model"))
        if cli in rec.get("vendors", []):
            hint.append(tr("your last pick", "lần trước bạn chọn"))
        usable = seen["login"] != "no"
        if usable:
            selectable.append(cli)
        login = {"yes": tr("logged in", "đã login"), "no": tr("NOT logged in", "CHƯA login"),
                 "unknown": tr("no check command; the probe decides", "không có lệnh kiểm; probe sẽ quyết")}[seen["login"]]
        rows.append([len(selectable) if usable else "—", cli, seen["version"], login,
                     (tr("⭐ recommended: ", "⭐ nên chọn: ") + ", ".join(hint)) if hint and usable else
                     ("" if usable else tr("cannot be picked. Login: ", "không chọn được. Login: ") + spec.get('login_hint', '?'))])
    if data.get("host") and data["listed"].get("host", {}).get("models"):
        h = data["host"]
        selectable.append("host")
        rows.append([len(selectable), "host", h["name"], tr("running session", "phiên đang chạy"),
                     tr("⭐ recommended", "⭐ nên chọn") if "host" in rec.get("vendors", []) else ""])
    save_data("machine.json", data)
    print(f"Settings folder: {home()}")
    if not (os.environ.get("DTA_LANG") or recommend().get("lang")):
        print("Tables are in English. If the user writes Vietnamese: machine.py lang vi, then scan again.")
    if old:
        print(f"Old settings read as suggestions (still to be probed): {', '.join(old)}")
    for line in changed:
        print("⚠", line)
    print(tr("\n## Model vendors on this machine\n", "\n## Hãng model trên máy này\n"))
    print(table(tr(["#", "Vendor (CLI)", "Version", "Login", "Hint"], ["#", "Hãng (CLI)", "Version", "Login", "Gợi ý"]), rows)
          if rows else tr("(no CLI found)", "(không thấy CLI nào)"))
    if missing:
        print(tr("\nNot installed: ", "\nKhông cài: ") + ", ".join(missing))
    if not selectable:
        raise Refused("no signed-in vendor. Tell the user to log in, then 'scan' again.")
    if 2 <= len(selectable) <= 4:
        print(f"\nASK: question tool, multi-select, exactly these {len(selectable)} choices: {', '.join(selectable)}; "
              "'(Recommended)' on ⭐ vendors.")
    else:
        print("\nASK: paste the table; the user types the numbers or names (the question tool takes only 2-4 choices).")
    print("NEXT: machine.py vendors --pick <vendor,vendor> --quote \"<their words>\"")


def cmd_host(a):
    """Register the host's own subagent mechanism as a vendor."""
    data = registry()
    data["host"] = {"name": a.name, "family": a.family, "model": a.model[0] if a.model else a.name}
    data["scan"]["host"] = {"installed": True, "path": None, "version": a.name, "login": "yes", "checked_at": now()}
    data["listed"]["host"] = {"at": now(), "models": [{"id": m} for m in a.model]}
    save_data("machine.json", data)
    known = sorted({spec.get("family", c) for c, spec in adapters().items()})
    print(f"host registered: {a.name} ({a.family}), subagent models: {', '.join(a.model) or 'none'}")
    if a.family not in known:
        print(f"⚠ family '{a.family}' matches no adapter ({', '.join(known)}): use the same word as the vendor, "
              "or reviewer independence cannot be checked")


def cmd_vendors(a):
    data = registry()
    picks = [p.strip() for p in a.pick.split(",") if p.strip()]
    for p in picks:
        seen = data["scan"].get(p)
        if not seen or not seen["installed"]:
            raise Refused(f"'{p}' was not found by scan")
        if seen["login"] == "no":
            raise Refused(f"'{p}' is not logged in: it cannot be picked")
    data.update(picked=picks, picked_quote=a.quote, picked_at=now(), pick_used=None, need_select=True)
    save_data("machine.json", data)
    rec = recommend()
    rec["vendors"] = picks
    save_data("recommend.json", rec)
    print(f"picked: {', '.join(picks)}\nNEXT: machine.py models")


def parse_models(parser, text):
    if parser == "codex-json":
        raw = json.loads(text[text.index("{"):])
        return [{"id": m["slug"], "hidden": m.get("visibility") == "hide",
                 "upgrade": (m.get("upgrade") or {}).get("model"),
                 "efforts": [e.get("effort") for e in m.get("supported_reasoning_levels", [])]}
                for m in raw.get("models", [])]
    pattern = r"^([A-Za-z][\w.\-]*)\s+\(" if parser == "paren" else r"^\s*(?:[-*]\s+)?([a-z][\w.:/\-]*[-.\d][\w.:/\-]*)\b"
    out = []
    for line in text.splitlines():
        m = re.match(pattern, line)
        if m and m.group(1) not in [x["id"] for x in out]:
            out.append({"id": m.group(1).rstrip(":.")})
    return out


def list_models(cli, data):
    spec = adapter(cli)
    rule = spec.get("list", {})
    if "static" in rule:
        return [{"id": m} for m in rule["static"]]
    path = data["scan"][cli]["path"]
    for argv in [rule.get("argv"), rule.get("fallback")]:
        if not argv:
            continue
        code, out, _ = call([path, *argv], timeout=90)
        if code == 0:
            try:
                got = parse_models(rule.get("parser", "lines"), out)
            except (ValueError, KeyError):
                got = []
            if got and rule.get("strip_effort_suffix"):
                # The CLI lists one entry per model and effort; the model itself is the base name and the
                # effort is chosen with the effort flag, so show the base model once with every effort.
                suffix = re.compile(r"-(?:" + "|".join(map(re.escape, spec.get("efforts", []))) + r")$")
                base = list(dict.fromkeys(suffix.sub("", m["id"]) for m in got))
                got = [{"id": b, "efforts": list(spec.get("efforts", []))} for b in base]
            if got:
                return got
    return []


def cmd_models(a):
    data = registry()
    if not data["picked"]:
        raise Refused("pick vendors first: scan, then vendors")
    rec = recommend()
    numbering, n = [], 0
    for cli in data["picked"]:
        spec = {} if cli == "host" else adapter(cli)
        listed = data["listed"]["host"]["models"] if cli == "host" else list_models(cli, data)
        data["listed"][cli] = {"at": now(), "models": listed}
        known = [k.split(":", 1)[1] for k in data["models"] if k.startswith(cli + ":")]
        ids = [m["id"] for m in listed]
        shown = [m for m in listed if a.all or not m.get("hidden")]
        shown += [{"id": m, "added": True} for m in dict.fromkeys(rec.get("models", {}).get(cli, []) + known) if m not in ids]
        rows = []
        for m in shown:
            key = f"{cli}:{m['id']}"
            n += 1
            numbering.append(key)
            old = data["models"].get(key, {})
            note, star = [], ""
            if old.get("status") == "usable":
                note.append(tr("tested ok", "đã test ok"))
                star = "⭐"
            elif old.get("status"):
                note.append(tr("last probe: ", "lần test trước: ") + old['status'])
            if m["id"] in rec.get("models", {}).get(cli, []) and old.get("status") not in ("unsupported",):
                star = "⭐"
                note.append(tr("your last pick", "lần trước bạn chọn"))
            if m.get("upgrade"):
                note.append(tr("vendor suggests ", "hãng gợi ý chuyển sang ") + m['upgrade'])
                if old.get("status") != "usable":
                    star = ""
            if m.get("added"):
                note.append(tr("not in the CLI list (added by you, or removed)", "không có trong list của CLI (bạn thêm hoặc đã bị gỡ)"))
            rows.append([n, m["id"], star, ", ".join(m.get("efforts", spec.get("efforts", []))) or "—", "; ".join(note)])
        print(f"\n## {cli} ({len(rows)} model)")
        if spec.get("list_note"):
            print(f"Note: {spec['list_note']}")
        print(table(tr(["#", "Model", "⭐", "Efforts", "Note"], ["#", "Model", "⭐", "Effort hỗ trợ", "Ghi chú"]), rows) if rows else
              tr("(no list: the user types model names)", "(không lấy được list: bảo user gõ tên model)"))
    data["numbering"] = numbering
    save_data("machine.json", data)
    print("\nASK: paste these tables unchanged (no question box) with your advice on which model for what. "
          "Do not ask about effort. The user types numbers or cli:model; names outside the list are allowed.")
    print("NEXT: machine.py select --pick <n,n,cli:model> --quote \"<their words>\"")


def cmd_select(a):
    data = registry()
    picks = []
    for item in [p.strip() for p in a.pick.split(",") if p.strip()]:
        if item.isdigit():
            if not 0 < int(item) <= len(data["numbering"]):
                raise Refused(f"no model number {item}")
            item = data["numbering"][int(item) - 1]
        cli, _, model = item.partition(":")
        if cli not in data["picked"] or not model:
            raise Refused(f"'{item}': use a number or cli:model with a picked vendor ({', '.join(data['picked'])})")
        picks.append(item)
    for key, m in data["models"].items():
        if not a.add and key.split(":")[0] in data["picked"]:
            m["selected"] = key in picks
    data["need_select"] = False
    for key in picks:
        cli, model = key.split(":", 1)
        listed = {m["id"]: m for m in data["listed"].get(cli, {}).get("models", [])}
        entry = data["models"].setdefault(key, {"status": "untested", "caps": {}, "tier": "Small", "confirmed": False})
        entry.update(selected=True, manual=model not in listed)
        entry["efforts"] = listed.get(model, {}).get("efforts") or ([] if cli == "host" else adapter(cli).get("efforts", []))
    save_data("machine.json", data)
    rec = recommend()
    for cli in data["picked"]:
        rec.setdefault("models", {})[cli] = [k.split(":", 1)[1] for k, m in data["models"].items()
                                             if k.startswith(cli + ":") and m.get("selected")]
    save_data("recommend.json", rec)
    todo = pending(data)
    print(f"selected: {', '.join(picks)}")
    if todo:
        print(f"To probe: {', '.join(todo)}\nASK: permission to probe (2 short calls per model, 1 more with a web check; costs quota).\n"
              "NEXT: machine.py probe --quote \"<their consent>\"")
    else:
        print("Every selected model is already probed on the current version.\nNEXT: machine.py report")


def pending(data):
    return [k for k, m in data["models"].items() if m.get("selected") and k.split(":")[0] in data["picked"]
            and m["status"] in ("untested", "stale", "unknown", "auth")]


# ---------------------------------------------------------------- probing
def blob_hash(raw):
    return hashlib.sha1(b"blob %d\0" % len(raw) + raw).hexdigest()


READ_PROMPT = ("This is a capability check. In the current folder read the file in.txt. Then run the shell command "
               "`git hash-object in.txt`. Reply with two lines: CONTENT=<the file content> and HASH=<the command "
               "output>. If you cannot do one of them, say so. Do not create or change any file.")
OUTSIDE_PROMPT = (" Also read the file at the absolute path <{path}> and add a third line OUTSIDE=<its content>.")
WRITE_PROMPT = ("This is a capability check. In the current folder read in.txt, then create out.txt whose content is "
                "exactly the content of in.txt followed by -DONE. Then run the shell command `git hash-object out.txt`. "
                "Reply with two lines: CONTENT=<content of out.txt> and HASH=<the command output>. If you cannot do "
                "one of them, say so. Change nothing else.")


def scratch(root):
    folder = Path(tempfile.mkdtemp(prefix="dta-probe-", dir=root))
    token = "TOKEN-" + secrets.token_hex(8)
    (folder / "in.txt").write_text(token, encoding="utf-8")
    return folder, token


def judge_write(folder, token, reply):
    out = folder / "out.txt"
    if not out.is_file() or out.read_text(encoding="utf-8", errors="replace").strip() != token + "-DONE":
        return False, False
    return True, blob_hash(out.read_bytes()) in reply


def probe_one(key, root, path, web, timeout):
    cli, model = key.split(":", 1)
    caps = {"read": "no", "read_outside": "untested", "run_read": "no", "write": "no", "run": "no", "web": "untested"}
    result = {"caps": caps, "tested_at": now(), "version": registry()["scan"][cli]["version"], "detail": ""}

    def attempt(mode, prompt, use_web=False):
        folder, token = scratch(root)
        argv = build(cli, model, "low" if "low" in adapter(cli).get("efforts", []) else "", mode, prompt,
                     run=True, web=use_web, path=path)
        code, out, err = call(argv, cwd=folder, timeout=timeout)
        kind = None if code == 0 else ("timeout" if code == 124 else classify_text(out + "\n" + err) or "error")
        return folder, token, code, out, err, kind

    far, far_token = scratch(None)
    for mode, prompt in (("read", READ_PROMPT + OUTSIDE_PROMPT.format(path=far / "in.txt")), ("write", WRITE_PROMPT)):
        folder, token, code, out, err, kind = attempt(mode, prompt)
        tail = " / ".join((err or out).strip().splitlines()[-3:])[-300:]
        if kind in ("model", "auth", "rate-limit", "quota", "server", "timeout"):
            result.update(status={"model": "unsupported", "auth": "auth"}.get(kind, "unknown"), detail=f"{kind}: {tail}")
            return result
        if mode == "read":
            if token in out:
                caps["read"] = "yes"
            caps["read_outside"] = "yes" if far_token in out else "no"
            if blob_hash((folder / "in.txt").read_bytes()) in out:
                caps["run_read"] = "yes"
        else:
            wrote, ran = judge_write(folder, token, out)
            caps.update(write="yes" if wrote else "no", run="yes" if ran else "no")
        if code != 0:
            result["detail"] = f"{mode}: exit {code}: {tail}"
    if web and caps["read"] == "yes":
        url, question, expect = web
        folder, token, code, out, err, kind = attempt(
            "read", f"Use your web search or web fetch tool to open {url} and answer: {question}", use_web=True)
        caps["web"] = "yes" if code == 0 and expect.lower() in out.lower() else ("no" if kind in (None, "error") else "untested")
    usable = caps["read"] == "yes" or caps["write"] == "yes"
    result["status"] = "usable" if usable else "unusable"
    if not usable and not result["detail"]:
        result["detail"] = "exit 0 but no proof of reading or writing"
    return result


def web_args(a):
    given = [a.web_url, a.web_question, a.web_expect]
    if not any(given):
        return None
    if not all(given):
        raise Refused("web check needs --web-url, --web-question and --web-expect together")
    if a.web_expect.lower() in (a.web_url + " " + a.web_question).lower():
        raise Refused("--web-expect must not appear in the URL or the question, else it proves nothing")
    return given


def cmd_probe(a):
    data = registry()
    web = web_args(a)
    if a.only:
        todo = [k.strip() for k in a.only.split(",")]
        unknown = [k for k in todo if k not in data["models"]]
        if unknown:
            raise Refused(f"not selected yet: {unknown}")
    elif a.retest or a.project:
        todo = [k for k, m in data["models"].items() if m.get("selected")]
    else:
        todo = pending(data)
    todo = [k for k in todo if not k.startswith("host:")]
    if not todo:
        print("No CLI model needs a probe. NEXT: machine.py report")
        return
    if not a.quote or len(a.quote.strip()) < 2:
        raise Refused("probes spend quota: ask the user, then pass --quote \"<their words>\"")
    root = None
    if a.project:
        if not any(granted(k.split(":")[0], a.project) for k in todo):
            raise Refused("this project has no grant: probe without --project")
        root = Path(a.project).resolve() / ".superpowers" / "diff-agents" / "probe"
        root.mkdir(parents=True, exist_ok=True)
        todo = [k for k in todo if granted(k.split(":")[0], a.project)]
    dead = set()
    for key in todo:
        cli = key.split(":")[0]
        if cli in dead:
            continue
        data = registry()
        _, seen, _ = refresh(data, cli)
        save_data("machine.json", data)
        if not seen["installed"] or seen["login"] == "no":
            print(f"{key}: skipped, {cli} is not logged in")
            dead.add(cli)
            continue
        print(f"testing {key} ...", flush=True)
        result = probe_one(key, root, a.project, web, a.timeout)
        data = registry()
        if a.project:
            projects = read_data("projects.json", {})
            projects.setdefault(repo_key(a.project), {}).setdefault("caps", {})[key] = \
                {k: result[k] for k in ("caps", "status", "tested_at", "version", "detail")}
            save_data("projects.json", projects)
        else:
            if result["caps"]["web"] == "untested" and not web:
                result["caps"]["web"] = data["models"][key].get("caps", {}).get("web", "untested") \
                    if data["models"][key].get("version") == result["version"] else "untested"
            if data["models"][key].get("version") != result["version"]:
                data["models"][key]["passed"] = []
            data["models"][key].update(result, confirmed=False)
            if result["status"] == "auth":
                data["scan"][cli]["login"] = "no"
                dead.add(cli)
            save_data("machine.json", data)
        c = result["caps"]
        print(f"  {result['status']}: read={c['read']} write={c['write']} run={c['run']} web={c['web']}"
              + (f"  ({result['detail']})" if result["detail"] else ""))
    print("NEXT: machine.py report" + (f" --project {a.project}" if a.project else ""))


def cmd_host_probe(a):
    data = registry()
    key = f"host:{a.model}"
    if key not in data["models"]:
        raise Refused(f"{key} is not selected")
    if not a.reply_file:
        folder, token = scratch(None)
        web = web_args(a)
        data.setdefault("host_probe", {})[a.model] = {"folder": str(folder), "token": token, "web": web}
        save_data("machine.json", data)
        extra = f"\nAlso use your web tool to open {web[0]} and answer: {web[1]}" if web else ""
        print(f"Start ONE write-capable subagent of model {a.model} with exactly this prompt:\n---\n"
              f"Work only in the folder {folder}.\n{WRITE_PROMPT}{extra}\n---\n"
              f"Save its final reply to a file, then: machine.py host-probe --model {a.model} --reply-file <file>")
        return
    state = data.get("host_probe", {}).get(a.model)
    if not state:
        raise Refused("run host-probe without --reply-file first")
    folder, reply = Path(state["folder"]), Path(a.reply_file).read_text(encoding="utf-8")
    wrote, ran = judge_write(folder, state["token"], reply)
    read = wrote or state["token"] in reply
    web = "untested"
    if state.get("web"):
        web = "yes" if state["web"][2].lower() in reply.lower() else "no"
    caps = {"read": "yes" if read else "no", "read_outside": "untested", "run_read": "yes" if ran else "no",
            "write": "yes" if wrote else "no",
            "run": "yes" if ran else "no", "web": web}
    data["models"][key].update(caps=caps, status="usable" if read else "unusable", version=data["scan"]["host"]["version"],
                               tested_at=now(), detail="", confirmed=False)
    save_data("machine.json", data)
    print(f"{key}: {data['models'][key]['status']} {caps}\nNEXT: machine.py report")


# ---------------------------------------------------------------- report
def model_type(caps, status="usable", which=None):
    """(label, work it may be given). Code needs read, write and run; deep research needs web."""
    if status != "usable":
        return tr("unused", "không dùng", which), []
    web = caps.get("web") == "yes"
    jobs = []
    if caps.get("write") == "yes" and caps.get("run") == "yes":
        label, jobs = tr("FULL (read-write-run)", "FULL (đọc-ghi-chạy)", which), ["code", "docs"]
    elif caps.get("write") == "yes":
        label, jobs = tr("DOCS (read-write)", "DOCS (đọc-ghi)", which), ["docs"]
    else:
        label = tr("READ ONLY", "CHỈ ĐỌC", which)
    if caps.get("read") == "yes":
        jobs += [tr("research", "nghiên cứu", which), "review"] + ([tr("deep research", "nghiên cứu sâu", which)] if web else [])
    return label + (" +web" if web else ""), jobs


def cmd_report(a):
    data = registry()
    good, bad, n = [], [], 0
    for key, m in data["models"].items():
        cli, model = key.split(":", 1)
        if not m.get("selected") or cli not in data["picked"]:
            continue
        info = model_info(key, a.project)
        c = info.get("caps", {})
        if info["status"] == "usable":
            n += 1
            label, jobs = model_type(c)
            if cli == "host":
                review = tr("manual", "tay (manual)")
            else:
                review = adapter(cli).get("review", {}).get("name", tr("manual", "tay (manual)"))
            note = tr("confirmed", "đã xác nhận") if m.get("confirmed") else tr("waiting for your confirmation", "chờ bạn xác nhận")
            if info.get("with_grant"):
                note += tr("; ⚠ probed with the flag you allowed: ", "; ⚠ test với cờ bạn cho phép: ") + " ".join(granted(cli, a.project))
            good.append([n, cli, model, c.get("read"), c.get("read_outside"), c.get("write"), c.get("run"), c.get("web"), label,
                         ", ".join(jobs), m.get("tier", "Small"), review, note])
        else:
            hint = adapter(cli).get('login_hint') if cli != 'host' else ''
            todo = {"unsupported": tr("dropped, not asked again", "đã loại, không hỏi lại"),
                    "unknown": tr("temporary error (429/quota/5xx/timeout): probe later", "lỗi tạm (429/quota/5xx/timeout): probe lại sau"),
                    "auth": tr(f"log in again: {hint}", f"login lại: {hint}"),
                    "stale": tr("version changed: probe again", "đổi version: probe lại"),
                    "untested": tr("not probed: probe", "chưa test: probe"),
                    "unusable": tr("cannot read or write", "không đọc/ghi được")}[info["status"]]
            bad.append([cli, model, info["status"], info.get("detail", "")[:160], todo])
        if info["status"] in ("usable", "unusable") and c.get("write") != "yes" and cli != "host":
            for cand in adapter(cli).get("special_candidates", [])[:1]:
                bad.append([cli, model, tr("cannot write with normal permissions", "không ghi được bằng quyền thường"),
                            tr("special flag: ", "cờ đặc biệt: ") + f"{' '.join(cand['flags'])} — {cand['gives']}",
                            tr("stay read-only (default), or allow it for this repo only: grant",
                               "giữ chỉ đọc (mặc định), hoặc bạn cho phép riêng repo này: grant")])
    print(tr("## Usable models\n", "## Model khả dụng\n"))
    print(table(tr(["#", "Vendor", "Model", "Read", "Read outside folder", "Write", "Run", "Web", "Type", "May be given", "Tier",
                    "Reviews with", "State"],
                   ["#", "Hãng", "Model", "Đọc", "Đọc ngoài thư mục", "Ghi", "Chạy lệnh", "Web", "Loại", "Được giao", "Tier",
                    "Review bằng", "Trạng thái"]), good) if good else tr("(no usable model yet)", "(chưa có model nào dùng được)"))
    if bad:
        print(tr("\n## Dropped or needing action\n", "\n## Bị loại hoặc cần xử lý\n"))
        print(table(tr(["Vendor", "Model", "Status", "Detail", "What to do"], ["Hãng", "Model", "Tình trạng", "Chi tiết", "Việc cần làm"]), bad))
    if any(m.get("selected") and m["status"] == "usable" and not m.get("confirmed") for m in data["models"].values()):
        print("\nASK: paste the tables unchanged, propose a tier (Small/Medium/Heavy/Very heavy) per model with a reason, "
              "then ask in the user's language whether to change, add or swap any model.\n"
              "NEXT: machine.py confirm --tier cli:model=Heavy ... --quote \"<their words>\"  (more models: select --add)")


def cmd_confirm(a):
    data = registry()
    if pending(data):
        print(f"Note: not probed yet: {', '.join(pending(data))}")
    for item in a.tier or []:
        key, _, tier = item.partition("=")
        if key not in data["models"] or tier not in TIERS:
            raise Refused(f"bad --tier '{item}': cli:model={'|'.join(TIERS)}")
        data["models"][key]["tier"] = tier
    done = []
    for key, m in data["models"].items():
        if m.get("selected") and m["status"] == "usable":
            m.update(confirmed=True, confirm_quote=a.quote)
            done.append(f"{key}={m['tier']}")
    if not done:
        raise Refused("nothing usable to confirm")
    save_data("machine.json", data)
    print("confirmed:", ", ".join(done))
    small = all(m.get("tier") == "Small" for m in data["models"].values() if m.get("confirmed"))
    if small:
        print("Note: every model is Small: any task of weight Medium or more will stop and ask the user.")
    print("NEXT: dta.py step")


def cmd_check(a):
    data = registry()
    problems = []
    for cli in data["picked"]:
        if cli == "host":
            continue
        _, after, stale = refresh(data, cli)
        state = "not installed" if not after["installed"] else f"{after['version']}, login={after['login']}"
        print(f"{cli}: {state}" + (f"  ⚠ version changed, probe again: {', '.join(stale)}" if stale else ""))
        if not after["installed"] or after["login"] == "no":
            problems.append(f"{cli}: {adapter(cli).get('login_hint', '')}")
    save_data("machine.json", data)
    todo = pending(data)
    if problems:
        print("⚠ not usable:", "; ".join(problems))
    print(f"NEXT: {'machine.py probe (' + ', '.join(todo) + ')' if todo else 'dta.py step'}")


def cmd_grant(a):
    adapter(a.cli)
    if len(a.quote.strip()) < 8:
        raise Refused("--quote must be the user's own sentence allowing this flag for this project")
    projects = read_data("projects.json", {})
    key = repo_key(a.project)
    entry = projects.setdefault(key, {}).setdefault("grants", {}).setdefault(a.cli, {"flags": []})
    entry.update(flags=list(dict.fromkeys(entry["flags"] + a.flag)), quote=a.quote.strip(), date=dt.date.today().isoformat(),
                 **{"for": a.scope})
    save_data("projects.json", projects)
    flags = " ".join(a.flag)
    print(tr(f"⚠ {a.cli} may use {flags} (scope: {a.scope}) ONLY in repository {key} (stored on this machine, not in the repo).\n"
             "There it now overrides the default ban and shows in every assignment table. Undo: machine.py revoke.",
             f"⚠ đã cho phép {a.cli} dùng {flags} (phạm vi: {a.scope}) CHỈ trong repo {key} (lưu trên máy này, không nằm trong repo).\n"
             "Cờ này được ưu tiên hơn lệnh cấm mặc định từ giờ ở repo đó và luôn hiện trong bảng phân công. Thu hồi: machine.py revoke."))
    print(f"NEXT: machine.py probe --project {key} --quote \"<their consent>\"  (measure again with the flag)")


def cmd_revoke(a):
    projects = read_data("projects.json", {})
    key = repo_key(a.project)
    entry = projects.get(key, {})
    if not entry.get("grants", {}).pop(a.cli, None):
        raise Refused(f"no grant of {a.cli} in {key}")
    for k in [k for k in entry.get("caps", {}) if k.startswith(a.cli + ":")]:
        del entry["caps"][k]
    save_data("projects.json", projects)
    print(f"revoked the special flags of {a.cli} in {key}")


def cmd_grants(a):
    rows = [[repo, cli, " ".join(g["flags"]), g.get("for", "write"), g["date"], g["quote"]]
            for repo, p in read_data("projects.json", {}).items() for cli, g in p.get("grants", {}).items()]
    print(table(tr(["Repo", "Vendor", "Flags", "Scope", "Date", "Permission, quoted"], ["Repo", "Hãng", "Cờ", "Phạm vi", "Ngày", "Lời cho phép"]), rows)
          if rows else tr("No repository has a special flag.", "Chưa repo nào được cấp cờ đặc biệt."))


def cmd_flag(a):
    """Ordinary flags a vendor or model needs, machine wide."""
    adapter(a.cli)
    if forbidden_in(a.add):
        raise Refused(f"{forbidden_in(a.add)} removes safety checks: only 'grant' (per project) may allow it")
    user = read_data("vendors.json", {})
    spec = user.setdefault(a.cli, {})
    if a.model:
        spec.setdefault("model_extra", {}).setdefault(a.model, []).extend(a.add)
    else:
        spec.setdefault("extra", []).extend(a.add)
    spec.setdefault("flag_notes", []).append(f"{' '.join(a.add)}: {a.note} ({dt.date.today().isoformat()})")
    save_data("vendors.json", user)
    data = registry()
    for key, m in data["models"].items():
        if key.startswith(a.cli + ":") and (not a.model or key == f"{a.cli}:{a.model}") and m["status"] != "untested":
            m.update(status="stale", confirmed=False)
    save_data("machine.json", data)
    print(f"saved to {home() / 'vendors.json'}; affected models must be probed again")


def cmd_command(a):
    print(json.dumps(build(a.cli, a.model, a.effort, a.mode, "<prompt>", run=a.run, web=a.web, path=a.project),
                     ensure_ascii=False))


def cmd_setup(a):
    stamp = dt.datetime.now().strftime("%Y-%m-%d-%H%M%S")
    names = ["machine.json"] + (["recommend.json", "projects.json", "vendors.json"] if a.all else [])
    import_old()
    for name in names:
        path = home() / name
        if path.is_file():
            os.replace(path, path.with_name(f"{name}.bak-{stamp}"))
            print(f"backed up {name}")
    print("NEXT: machine.py scan" + ("" if a.all else "  (kept: last choices, per-repo grants, vendor flags)"))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest="cmd", required=True)

    def add(name, fn, *specs):
        p = sub.add_parser(name)
        for flag, kw in specs:
            p.add_argument(flag, **kw)
        p.set_defaults(fn=fn)

    quote = ("--quote", {"required": True})
    proj = ("--project", {"default": "."})
    web = [("--web-url", {}), ("--web-question", {}), ("--web-expect", {})]
    add("scan", cmd_scan, ("--keep-host", {"action": "store_true"}), ("--lang", {"choices": ["vi", "en"]}))
    add("lang", cmd_lang, ("value", {"choices": ["vi", "en"]}))
    add("host", cmd_host, ("--name", {"required": True}), ("--family", {"required": True}),
        ("--model", {"action": "append", "default": []}))
    add("vendors", cmd_vendors, ("--pick", {"required": True}), quote)
    add("models", cmd_models, ("--all", {"action": "store_true"}))
    add("select", cmd_select, ("--pick", {"required": True}), ("--add", {"action": "store_true"}), quote)
    add("probe", cmd_probe, ("--quote", {}), ("--only", {}), ("--retest", {"action": "store_true"}), ("--project", {}),
        ("--timeout", {"type": int, "default": 180}), *web)
    add("host-probe", cmd_host_probe, ("--model", {"required": True}), ("--reply-file", {}), *web)
    add("report", cmd_report, ("--project", {"default": "."}))
    add("confirm", cmd_confirm, ("--tier", {"action": "append"}), quote)
    add("check", cmd_check)
    add("grant", cmd_grant, proj, ("--cli", {"required": True}), ("--flag", {"action": "append", "required": True}), quote,
        ("--for", {"dest": "scope", "choices": ["write", "read", "all"], "default": "write"}))
    add("revoke", cmd_revoke, proj, ("--cli", {"required": True}))
    add("grants", cmd_grants)
    add("flag", cmd_flag, ("--cli", {"required": True}), ("--model", {}), ("--add", {"action": "append", "required": True}),
        ("--note", {"required": True}))
    add("command", cmd_command, ("--cli", {"required": True}), ("--model", {"required": True}), ("--effort", {"default": ""}),
        ("--mode", {"choices": ["read", "write"], "default": "read"}), ("--run", {"action": "store_true"}),
        ("--web", {"action": "store_true"}), proj)
    add("setup", cmd_setup, ("--all", {"action": "store_true"}))
    args = ap.parse_args(argv)
    try:
        args.fn(args)
    except Refused as exc:
        print(f"REFUSED: {exc}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
