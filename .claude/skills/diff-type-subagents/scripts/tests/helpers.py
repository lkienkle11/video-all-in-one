"""A throwaway project and machine settings for the tests."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
SKILL = SCRIPTS.parent
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import machine  # noqa: E402

FAKE = Path(__file__).resolve().parent / "fake_cli.py"
VENDORS = {"fake": "m1", "fake2": "m2"}


def adapter(family):
    return {"family": family, "binary": str(FAKE), "version": ["--version"], "login": ["login"],
            "argv": ["{bin}", "run", "-m", "{model}", "{mode}", "{prompt}"], "efforts": [],
            "modes": {"read": ["--read"], "write": ["--write"]}, "list": {"static": [VENDORS[family]]}}


def model():
    caps = {k: "yes" for k in ("read", "read_outside", "run_read", "write", "run", "web")}
    return {"status": "usable", "confirmed": True, "selected": True, "caps": caps, "tier": "Very heavy",
            "efforts": [], "version": "fake 1.0.0"}


def row(cli, role=None):
    out = {"cli": cli, "model": VENDORS[cli], "effort": "-"}
    return {"role": role, **out} if role else out


class Project:
    def __init__(self, ready=True, lang="en"):
        self.ready, self.lang = ready, lang

    def __enter__(self):
        self.temp = Path(tempfile.mkdtemp(prefix="dta-test-")).resolve()
        self.home, self.base = self.temp / "home", self.temp / "project"
        self.root = self.base / ".superpowers" / "diff-agents"
        self.home.mkdir()
        self.root.mkdir(parents=True)
        self.old = {k: os.environ.get(k) for k in ("DTA_HOME", "DTA_MINUTE_S", "DTA_LANG")}
        os.environ["DTA_HOME"] = str(self.home)
        os.environ.pop("DTA_MINUTE_S", None)
        os.environ.pop("DTA_LANG", None)
        self.save("vendors.json", {c: adapter(c) for c in VENDORS})
        self.save("policy.json", {"lang": self.lang})
        if self.ready:
            self.save("machine.json", {
                "scan": {c: {"installed": True, "path": str(FAKE), "version": "fake 1.0.0", "login": "yes"}
                         for c in VENDORS},
                "picked": list(VENDORS), "listed": {c: [m] for c, m in VENDORS.items()},
                "models": {f"{c}:{m}": model() for c, m in VENDORS.items()}, "numbering": []})
        (self.base / ".gitignore").write_text(".superpowers/\n")
        (self.base / "src").mkdir()
        (self.base / "src" / "seed.txt").write_text("seed\n")
        for args in (["init", "-q", "-b", "main"], ["config", "user.email", "t@example.invalid"],
                     ["config", "user.name", "t"], ["add", "-A"], ["commit", "-q", "-m", "seed"]):
            subprocess.run(["git", "-C", str(self.base), *args], check=True, capture_output=True)
        return self

    def __exit__(self, *exc):
        for key, value in self.old.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value
        shutil.rmtree(self.temp, ignore_errors=True)

    def save(self, name, data):
        (self.home / name).write_text(json.dumps(data), encoding="utf-8")

    def run(self, script, *args, env=None):
        return subprocess.run([sys.executable, "-B", str(SCRIPTS / script), *map(str, args)], cwd=self.base,
                              capture_output=True, text=True, env={**os.environ, **(env or {})}, timeout=120)

    def must(self, script, *args, env=None):
        done = self.run(script, *args, env=env)
        if done.returncode:
            raise AssertionError(f"{script} {args}: {done.stdout}\n{done.stderr}")
        return done.stdout

    # ---- topics
    def task(self, tid="T1", path="src/a.txt", **extra):
        return {"id": tid, "title": f"write {path}", "work": "code", "weight": "Medium", "allowed_paths": [path],
                "why": "test", "no_sibling_reason": "one model", "rows": [row("fake"), row("fake2", "cross")],
                "no_review_reason": "test", **extra}

    def topic(self, name="2026-01-01-test", tasks=None, brief="FAKE: write src/a.txt", **plan):
        topic = self.root / name
        topic.mkdir(parents=True, exist_ok=True)
        tasks = tasks or [self.task()]
        (topic / "plan.json").write_text(json.dumps(
            {"base": str(self.base), "tasks": tasks, "no_final_review_reason": "test", **plan}))
        (topic / "decisions.json").write_text(json.dumps(
            {"work": {"*": {"by": "delegate", "models": [], "quote": "delegate"}}, "task": {}}))
        (topic / ".choices").write_text("{}")
        for t in tasks:
            (topic / t["id"]).mkdir(exist_ok=True)
            (topic / t["id"] / "brief.md").write_text(brief + "\n")
        return topic

    def approved_topic(self, strategy="sequential", brief="FAKE: write src/a.txt", **task):
        topic = self.topic(tasks=[self.task(**task)], brief=brief)
        self.must("dta.py", "render", "--topic", topic)
        self.must("dta.py", "choose", "--topic", topic, "--strategy", strategy, "--quote", strategy)
        self.must("dta.py", "approve", "--topic", topic, "--quote", "approved")
        return topic

    def runs(self, topic, task="T1"):
        path = topic / task / "ledger.json"
        return json.loads(path.read_text())["runs"] if path.exists() else []
