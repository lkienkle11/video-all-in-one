import json
import subprocess
import sys
import unittest

from . import helpers
from .test_live_findings import to_who


def hook(p, event):
    out = subprocess.run([sys.executable, "-B", str(helpers.SCRIPTS / "guard_hook.py")], capture_output=True,
                         text=True, input=json.dumps(event))
    return json.loads(out.stdout) if out.stdout.strip() else {}


def claude(p, tool, **given):
    seen = hook(p, {"tool_name": tool, "tool_input": given, "cwd": str(p.base)})
    return seen.get("hookSpecificOutput", {}).get("permissionDecision", "pass")


def agy(p, tool, **args):
    return hook(p, {"toolCall": {"name": tool, "args": args}, "cwd": str(p.base)})["decision"]


SHELL_WRITES = ("echo x > bill.py", "sed -i s/a/b/ bill.py", "python3 - <<'X'\nopen('bill.py','w')\nX",
                "apply_patch <<'X'", "echo $(rm bill.py)", "cat `rm bill.py`", "git checkout -- bill.py", "cat a >> bill.py")
SHELL_READS = ("cat bill.py", "rtk git diff HEAD", "grep -n total bill.py 2>/dev/null", "ls && git status")


class OpenQuestion(unittest.TestCase):
    def test_nothing_is_changed_while_the_question_is_open(self):
        with helpers.Project() as p:
            to_who(p)
            for tool in ("Write", "Edit", "apply_patch"):
                self.assertEqual(claude(p, tool, file_path=str(p.base / "bill.py")), "deny", tool)
            for tool in ("write_file", "edit_file"):
                self.assertEqual(agy(p, tool, Path=str(p.base / "bill.py")), "deny", tool)
            for command in SHELL_WRITES:
                self.assertEqual(claude(p, "Bash", command=command), "deny", command)
                self.assertEqual(agy(p, "run_command", CommandLine=command), "deny", command)
            for command in SHELL_READS + (f"python3 {helpers.SCRIPTS}/orchestrate.py answer --quote 'a > b'",):
                self.assertEqual(claude(p, "Bash", command=command), "pass", command)
                self.assertEqual(agy(p, "run_command", CommandLine=command), "allow", command)

    def test_free_again_once_answered_or_stopped(self):
        with helpers.Project() as p:
            to_who(p)
            self.assertIn("REFUSED", p.orch("user", "stop", "--quote", "khỏi hỏi, sửa luôn đi"))
            self.assertEqual(claude(p, "Edit", file_path=str(p.base / "bill.py")), "deny")
            p.orch("user", "stop", "--quote", "dừng skill")
            self.assertEqual(claude(p, "Edit", file_path=str(p.base / "bill.py")), "pass")
            self.assertEqual(agy(p, "edit_file", Path=str(p.base / "bill.py")), "allow")

    def test_hosts_without_the_skill_header_get_a_project_hook(self):
        for family, path, word in (("openai", ".codex/hooks.json", "/hooks"), ("google", ".agents/hooks.json", "")):
            with helpers.Project() as p:
                p.orch("new", "--topic", "2026-01-01-test")
                out = p.orch("host", "--name", "h", "--family", family)
                self.assertIn("guard_hook.py", (p.base / path).read_text())
                self.assertIn(path, (p.base / ".git/info/exclude").read_text())
                self.assertIn(word, out)

    def test_gemini_and_goose_calls_are_blocked_in_their_own_format(self):
        with helpers.Project() as p:
            to_who(p)
            for event in ({"hook_event_name": "BeforeTool", "tool_name": "replace",
                           "tool_input": {"file_path": "bill.py"}, "cwd": str(p.base)},
                          {"hook_event_name": "BeforeTool", "tool_name": "run_shell_command",
                           "tool_input": {"command": "rm bill.py"}, "cwd": str(p.base)},
                          {"event": "PreToolUse", "tool_name": "edit", "tool_input": {"path": "bill.py"},
                           "working_dir": str(p.base)}):
                self.assertEqual(hook(p, event)["decision"], "block", event)

    def test_gemini_and_goose_get_their_own_project_files(self):
        for name, family, path in (("Gemini CLI", "google", ".gemini/settings.json"),
                                   ("goose", "anthropic", ".agents/plugins/diff-type-subagents/hooks/hooks.json")):
            with helpers.Project() as p:
                p.orch("new", "--topic", "2026-01-01-test")
                p.orch("host", "--name", name, "--family", family)
                self.assertIn("guard_hook.py", (p.base / path).read_text())

    def test_a_host_that_may_not_write_the_file_is_told(self):
        with helpers.Project() as p:
            (p.base / ".codex").write_text("")
            p.orch("new", "--topic", "2026-01-01-test")
            self.assertIn("could not write", p.orch("host", "--name", "Codex", "--family", "openai"))

    def test_an_existing_hook_file_is_left_alone(self):
        with helpers.Project() as p:
            (p.base / ".codex").mkdir()
            (p.base / ".codex/hooks.json").write_text("{}")
            p.orch("new", "--topic", "2026-01-01-test")
            self.assertIn("not blocked", p.orch("host", "--name", "h", "--family", "openai"))
            self.assertEqual((p.base / ".codex/hooks.json").read_text(), "{}")
