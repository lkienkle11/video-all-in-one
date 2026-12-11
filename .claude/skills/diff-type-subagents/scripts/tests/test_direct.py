import json
import subprocess
import sys
import unittest

from . import helpers
from .test_modes import approved
from .test_orchestrate_plan import TWO


def hook(command):
    out = subprocess.run([sys.executable, "-B", str(helpers.SCRIPTS / "guard_hook.py")], capture_output=True, text=True,
                         input=json.dumps({"tool_name": "Bash", "tool_input": {"command": command}})).stdout
    return json.loads(out)["hookSpecificOutput"]["permissionDecision"] if out.strip() else None


class Direct(unittest.TestCase):
    def test_state_changing_call_is_refused_and_names_the_orchestrator(self):
        with helpers.Project() as p:
            topic = p.topic()
            for script, args in (("dta.py", ("approve", "--topic", topic, "--quote", "ok")),
                                 ("machine.py", ("vendors", "--pick", "fake", "--quote", "ok"))):
                done = p.run(script, *args, direct=False)
                self.assertEqual(done.returncode, 1)
                self.assertIn("orchestrate.py", done.stderr)
            self.assertEqual(p.run("dta.py", "reset-check", direct=False).returncode, 0)

    def test_a_direct_call_on_the_users_word_is_recorded(self):
        with helpers.Project() as p:
            done = p.run("machine.py", "--user-says-direct", "the orchestrator is broken", "vendors", "--pick", "fake",
                         "--quote", "ok", direct=False)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertIn("the orchestrator is broken", (p.home / "direct-calls.jsonl").read_text())


class Unprompted(unittest.TestCase):
    def test_changing_the_strategy_needs_a_new_approval(self):
        with helpers.Project() as p:
            topic, _ = approved(p, *TWO)
            self.assertIn("REFUSED", p.orch("user", "strategy", "--choice", "B", "--quote", "go faster"))
            p.orch("user", "strategy", "--choice", "B", "--quote", "đổi sang B")
            self.assertEqual(p.plan_json(topic)["strategy"], "parallel")
            self.assertEqual(p.pending()["id"], "approve")

    def test_changing_the_model_of_a_task(self):
        with helpers.Project() as p:
            topic, _ = approved(p, *TWO)
            was = p.plan_json(topic)["tasks"][0]["rows"][0]["cli"]
            other, key = ("fake2", "fake2:m2") if was == "fake" else ("fake", "fake:m1")
            p.orch("user", "model", "--task", "T1", "--choice", key, "--quote", "use the other one")
            self.assertEqual(p.plan_json(topic)["tasks"][0]["rows"][0]["cli"], other)
            self.assertEqual(p.pending()["id"], "approve")

    def test_stopping_the_topic(self):
        with helpers.Project() as p:
            approved(p, *TWO)
            self.assertIn("BLOCK: DONE", p.orch("user", "stop", "--quote", "stop it"))


class Hook(unittest.TestCase):
    def test_asks_before_a_download_or_install(self):
        for command in ("brew install ffmpeg", "pip install x", "npm i left-pad", "curl -L -o a.zip https://x",
                        "cargo install cross", "wget https://x"):
            self.assertEqual(hook(command), "ask", command)
        for command in ("git status", "cargo test", "curl -s https://x", "npm run build"):
            self.assertIsNone(hook(command), command)


class Machine(unittest.TestCase):
    def test_language_rescan_and_web_test_have_a_way_through(self):
        with helpers.Project() as p:
            self.assertNotIn("REFUSED", p.orch("user", "lang", "--choice", "vi", "--quote", "tiếng Việt"))
            self.assertEqual(p.policy()["lang"], "vi")
            self.assertNotIn("REFUSED", p.orch("user", "scan", "--quote", "I installed fake3"))
            out = p.orch("user", "web", "--url", "https://example.org/a", "--question", "which word?",
                         "--expect", "zebra", "--quote", "test the web")
            self.assertNotIn("REFUSED", out)
            self.assertNotIn("invalid choice", out)
