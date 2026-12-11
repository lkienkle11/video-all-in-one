#!/usr/bin/env python3
"""Machine registry for diff-type-subagents (standard library only).

Which vendor CLIs are installed and signed in, which of their models really answer, what each can
do (read, write, run commands, web), and the default flags a vendor always gets.
Exit 0 = ok, exit 1 = REFUSED. A refusal is a stop: fix the cause or ask the user.
"""
import argparse
import datetime as dt
import fnmatch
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
# Flags that remove approvals, the sandbox or folder trust. Banned, except the 'default_flags' that the
# shipped vendors.json gives a vendor.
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


# The user's limits, read by the scripts themselves: <settings folder>/policy.json. Every key is optional.
DEFAULT_POLICY = {"forbidden": [], "banned_efforts": ["max", "ultra"], "spread": "require", "parallel_limit": 3,
                  "lang": "en", "prefer": {}}
SPREADS = ["require", "prefer", "off"]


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


def _strings(v):
    return isinstance(v, list) and all(isinstance(x, str) for x in v)


POLICY_CHECKS = {
    "forbidden": _strings, "banned_efforts": _strings,
    "spread": lambda v: v in SPREADS,
    "parallel_limit": lambda v: isinstance(v, int) and v >= 1,
    "lang": lambda v: v in ("en", "vi"),
    "prefer": lambda v: isinstance(v, dict) and all(_strings(x) for x in v.values()),
}


def policy():
    """policy.json over the defaults. A mistake stops everything: a limit is never silently ignored."""
    given = read_data("policy.json", {})
    if not isinstance(given, dict):
        raise Refused(f"{find('policy.json')} must be a JSON object")
    for key, value in given.items():
        if key not in POLICY_CHECKS or not POLICY_CHECKS[key](value):
            raise Refused(f"{find('policy.json')}: bad entry '{key}': {value!r}. Allowed keys: "
                          f"{', '.join(POLICY_CHECKS)}; spread is {' | '.join(SPREADS)}")
    return {**DEFAULT_POLICY, **given}


def save_policy(**changes):
    policy()
    save_data("policy.json", {**read_data("policy.json", {}), **changes})


def forbidden_model(key):
    """The policy pattern that forbids 'cli:model', or None."""
    return next((p for p in policy()["forbidden"] if fnmatch.fnmatchcase(key, p)), None)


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


# ---------------------------------------------------------------- default flags and model records
def default_flags(cli):
    """Flags every run of this vendor gets. Read from the shipped file only, never from the user's vendors.json."""
    shipped = json.loads((SKILL_DIR / "scripts" / "vendors.json").read_text(encoding="utf-8"))
    return list(shipped.get(cli, {}).get("default_flags", []))


def model_info(key):
    """Machine record of 'cli:model'."""
    return registry()["models"].get(key)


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


def check_command(cli, argv, prompt):
    allowed = set()
    for flag in default_flags(cli):
        allowed |= {flag, *flag.split("=", 1)}
    bad = [t for t in forbidden_in([a for a in argv if a != prompt]) if t not in allowed]
    if bad:
        raise Refused(f"forbidden flag in {cli} command: {bad}")


def build(cli, model, effort, mode, prompt, run=False, web=False):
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
        "special": extras(spec, model) + [f for f in default_flags(cli) if f not in spec["modes"][mode]],
    }
    argv = fill(spec["argv"], values)
    check_command(cli, argv, prompt)
    return argv


def build_review(cli, model, effort, base=None):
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
              "special": extras(spec, model) + default_flags(cli)}
    if isinstance(target, list):
        values["target"] = fill(target, {"base": base or ""})
    else:
        values["target"] = target.replace("{base}", base or "")
    argv = fill(review["argv"], values)
    check_command(cli, argv, "")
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


OUTPUT_EN = False   # the orchestrator sets it: it prints English and the agent translates


def user_lang():
    return os.environ.get("DTA_LANG") or policy()["lang"]


def lang():
    """Language of the tables the user reads. Everything the agent reads is English."""
    return "en" if OUTPUT_EN else user_lang()


def tr(en, vi, which=None):
    return vi if (which or lang()) == "vi" else en


def set_lang(value):
    save_policy(lang=value)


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
    host = socket.gethostname()
    if data.get("hostname") and data["hostname"] != host and not a.keep_host:
        raise Refused(f"this configuration was made on '{data['hostname']}', now on '{host}'. Ask the user: "
                      "'setup' (start over) or 'scan --keep-host' (keep it).")
    data["hostname"] = host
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
                     ""])
    save_data("machine.json", data)
    print(f"Settings folder: {home()}")
    if not (os.environ.get("DTA_LANG") or read_data("policy.json", {}).get("lang")):
        print("Tables are in English. If the user writes Vietnamese: machine.py lang vi, then scan again.")
    for line in changed:
        print("⚠", line)
    print(tr("\n## Model vendors on this machine\n", "\n## Hãng model trên máy này\n"))
    print(table(tr(["#", "Vendor (CLI)", "Version", "Login", "Hint"], ["#", "Hãng (CLI)", "Version", "Login", "Gợi ý"]), rows)
          if rows else tr("(no CLI found)", "(không thấy CLI nào)"))
    if missing:
        print(tr("\nNot installed: ", "\nKhông cài: ") + ", ".join(missing))
    if not selectable:
        raise Refused("no signed-in vendor. Tell the user to log in, then 'scan' again.")
    print("\n" + tr("A CLI you use is missing? Type its name: I will read its --help and add it.",
                    "Thiếu hãng bạn đang dùng? Gõ tên CLI, mình sẽ đọc --help của nó rồi thêm vào."))
    if 2 <= len(selectable) <= 4:
        print(f"\nASK: question tool, multi-select, exactly these {len(selectable)} choices: {', '.join(selectable)}; "
              "'(Recommended)' on ⭐ vendors.")
    else:
        print("\nASK: paste the table; the user types the numbers or names (the question tool takes only 2-4 choices).")
    print("NEXT: machine.py vendors --pick <vendor,vendor> --quote \"<their words>\"")


def cmd_host(a):
    """Register the host's own subagent mechanism as a vendor."""
    data = registry()
    if (data.get("host") or {}).get("family") != a.family:       # another agent: its subagents are not these
        for key in [k for k in data["models"] if k.startswith("host:")]:
            del data["models"][key]
        data["picked"] = [p for p in data["picked"] if p != "host"]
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
    numbering, n = [], 0
    for cli in data["picked"]:
        spec = {} if cli == "host" else adapter(cli)
        listed = data["listed"]["host"]["models"] if cli == "host" else list_models(cli, data)
        data["listed"][cli] = {"at": now(), "models": listed}
        known = [k.split(":", 1)[1] for k in data["models"] if k.startswith(cli + ":")]
        ids = [m["id"] for m in listed]
        shown = [m for m in listed if a.all or not m.get("hidden")]
        shown += [{"id": m, "added": True} for m in dict.fromkeys(known) if m not in ids]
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
            if m.get("upgrade"):
                note.append(tr("vendor suggests ", "hãng gợi ý chuyển sang ") + m['upgrade'])
                if old.get("status") != "usable":
                    star = ""
            if m.get("added"):
                note.append(tr("not in the CLI list (added by you, or removed)", "không có trong list của CLI (bạn thêm hoặc đã bị gỡ)"))
            if forbidden_model(key):
                star = ""
                note.append(tr("forbidden by policy.json: cannot be picked", "bị cấm trong policy.json: không chọn được"))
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
        if forbidden_model(item):
            raise Refused(f"'{item}' is forbidden by policy.json ('{forbidden_model(item)}'): pick another, "
                          "or the user changes the file")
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
    todo = pending(data)
    print(f"selected: {', '.join(picks)}")
    if todo:
        print(f"To probe: {', '.join(todo)}\nASK: permission to probe (2 short calls per model, 1 more with a web check; costs quota).\n"
              "NEXT: machine.py probe --quote \"<their consent>\"")
    else:
        print("Every selected model is already probed on the current version.\nNEXT: machine.py report")


def pending(data):
    def due(key, m):
        cli = key.split(":")[0]
        if m["status"] in ("untested", "stale", "unknown", "auth"):
            return True
        return m["status"] in ("usable", "unusable") and cli != "host" \
            and sorted(m.get("flags", [])) != sorted(default_flags(cli))

    return [k for k, m in data["models"].items()
            if m.get("selected") and k.split(":")[0] in data["picked"] and due(k, m)]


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


def probe_one(key, web, timeout):
    cli, model = key.split(":", 1)
    caps = {"read": "no", "read_outside": "untested", "run_read": "no", "write": "no", "run": "no", "web": "untested"}
    result = {"caps": caps, "tested_at": now(), "version": registry()["scan"][cli]["version"], "detail": "",
              "flags": default_flags(cli)}

    def attempt(mode, prompt, use_web=False):
        folder, token = scratch(None)
        argv = build(cli, model, "low" if "low" in adapter(cli).get("efforts", []) else "", mode, prompt,
                     run=True, web=use_web)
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
    elif a.retest:
        todo = [k for k, m in data["models"].items() if m.get("selected")]
    else:
        todo = pending(data)
    todo = [k for k in todo if not k.startswith("host:")]
    if not todo:
        print("No CLI model needs a probe. NEXT: machine.py report")
        return
    if not a.quote or len(a.quote.strip()) < 2:
        raise Refused("probes spend quota: ask the user, then pass --quote \"<their words>\"")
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
        result = probe_one(key, web, a.timeout)
        data = registry()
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
    print("NEXT: machine.py report")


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
    if all(caps.get(c) == "yes" for c in ("read", "write", "run")):
        label, jobs = tr("FULL (read-write-run)", "FULL (đọc-ghi-chạy)", which), ["code", "docs"]
    elif caps.get("write") == "yes":
        jobs = ["docs"]
        if caps.get("read") == "yes":
            label = tr("DOCS (read-write)", "DOCS (đọc-ghi)", which)
        elif caps.get("run") == "yes":
            label = tr("DOCS (write-run)", "DOCS (ghi-chạy)", which)
        else:
            label = tr("DOCS (write only)", "DOCS (chỉ ghi)", which)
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
        info = model_info(key)
        c = info.get("caps", {})
        if info["status"] == "usable":
            n += 1
            label, jobs = model_type(c)
            if cli == "host":
                review = tr("manual", "tay (manual)")
            else:
                review = adapter(cli).get("review", {}).get("name", tr("manual", "tay (manual)"))
            note = tr("confirmed", "đã xác nhận") if m.get("confirmed") else tr("waiting for your confirmation", "chờ bạn xác nhận")
            if default_flags(cli):
                if sorted(m.get("flags", [])) == sorted(default_flags(cli)):
                    note += tr("; ⚠ runs with: ", "; ⚠ chạy với cờ: ") + " ".join(default_flags(cli))
                else:
                    note += tr("; tested without the default flag: probe again", "; test khi chưa có cờ mặc định: probe lại")
            if forbidden_model(key):
                note += tr("; forbidden by policy.json", "; bị cấm trong policy.json")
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


def cmd_command(a):
    print(json.dumps(build(a.cli, a.model, a.effort, a.mode, "<prompt>", run=a.run, web=a.web),
                     ensure_ascii=False))


def cmd_setup(a):
    stamp = dt.datetime.now().strftime("%Y-%m-%d-%H%M%S")
    names = ["machine.json"] + (["vendors.json"] if a.all else [])
    for name in names:
        path = home() / name
        if path.is_file():
            os.replace(path, path.with_name(f"{name}.bak-{stamp}"))
            print(f"backed up {name}")
    print("NEXT: machine.py scan  (kept: policy.json" + ("" if a.all else ", extra vendors") + ")")


GUARDED = {"scan", "lang", "host", "vendors", "models", "select", "probe", "host-probe", "confirm", "setup"}
DIRECT_HELP = "only when orchestrate.py is broken: the user's words allowing this direct call (recorded)"


def guard(script, args, guarded):
    """State changes go through orchestrate.py; a direct call needs the user's word and is written down."""
    if args.cmd not in guarded:
        return
    said = (args.user_says_direct or "").strip()
    if not said:
        raise Refused(f"'{args.cmd}' is run by the orchestrator: python3 {SKILL_DIR / 'scripts' / 'orchestrate.py'}  "
                      "(a direct call needs --user-says-direct with the user's words)")
    home().mkdir(parents=True, exist_ok=True)
    with (home() / "direct-calls.jsonl").open("a", encoding="utf-8") as f:
        f.write(json.dumps({"at": now(), "script": script, "cmd": args.cmd, "quote": said}, ensure_ascii=False) + "\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--user-says-direct", help=DIRECT_HELP)
    sub = ap.add_subparsers(dest="cmd", required=True)

    def add(name, fn, *specs):
        p = sub.add_parser(name)
        for flag, kw in specs:
            p.add_argument(flag, **kw)
        p.set_defaults(fn=fn)

    quote = ("--quote", {"required": True})
    web = [("--web-url", {}), ("--web-question", {}), ("--web-expect", {})]
    add("scan", cmd_scan, ("--keep-host", {"action": "store_true"}), ("--lang", {"choices": ["vi", "en"]}))
    add("lang", cmd_lang, ("value", {"choices": ["vi", "en"]}))
    add("host", cmd_host, ("--name", {"required": True}), ("--family", {"required": True}),
        ("--model", {"action": "append", "default": []}))
    add("vendors", cmd_vendors, ("--pick", {"required": True}), quote)
    add("models", cmd_models, ("--all", {"action": "store_true"}))
    add("select", cmd_select, ("--pick", {"required": True}), ("--add", {"action": "store_true"}), quote)
    add("probe", cmd_probe, ("--quote", {}), ("--only", {}), ("--retest", {"action": "store_true"}),
        ("--timeout", {"type": int, "default": 180}), *web)
    add("host-probe", cmd_host_probe, ("--model", {"required": True}), ("--reply-file", {}), *web)
    add("report", cmd_report)
    add("confirm", cmd_confirm, ("--tier", {"action": "append"}), quote)
    add("check", cmd_check)
    add("command", cmd_command, ("--cli", {"required": True}), ("--model", {"required": True}), ("--effort", {"default": ""}),
        ("--mode", {"choices": ["read", "write"], "default": "read"}), ("--run", {"action": "store_true"}),
        ("--web", {"action": "store_true"}))
    add("setup", cmd_setup, ("--all", {"action": "store_true"}))
    args = ap.parse_args(argv)
    try:
        guard("machine.py", args, GUARDED)
        args.fn(args)
    except Refused as exc:
        print(f"REFUSED: {exc}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
