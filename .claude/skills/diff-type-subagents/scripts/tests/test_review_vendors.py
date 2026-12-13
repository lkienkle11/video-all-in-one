"""The code review step and the final review can use different vendors."""
import subprocess
import unittest

from . import helpers
import dta
import graph
import steps


class Settings(unittest.TestCase):
    def test_code_review_and_final_review_are_set_apart(self):
        plan = {"code_review_min": 10, "code_review_model": "a:x", "code_review_effort": "low",
                "final_review_model": "b:y", "final_review_effort": "high"}
        cr, rf = (steps.review_settings(plan, rid, "branch", {}) for rid in ("CR", "RF"))
        self.assertEqual((cr["review_model"], cr["effort"]), ("a:x", "low"))
        self.assertEqual((rf["review_model"], rf["effort"]), ("b:y", "high"))

    def test_code_review_falls_back_to_the_final_review_values(self):
        plan = {"code_review_min": 10, "final_review_model": "b:y", "final_review_effort": "high"}
        cr = steps.review_settings(plan, "CR", "branch", {})
        self.assertEqual((cr["review_model"], cr["effort"]), ("b:y", "high"))

    def test_the_new_keys_are_declared_and_checked(self):
        task = {"id": "T1", "title": "t", "work": "research"}
        plan = graph.build_plan({"tasks": [task], "code_review_model": "a:x", "code_review_effort": "low"}, None, "b")
        self.assertEqual((plan["code_review_model"], plan["code_review_effort"]), ("a:x", "low"))
        for top in ({"code_review_model": 3}, {"code_review_effort": "turbo"}):
            with self.assertRaises(graph.Refused, msg=top):
                graph.build_plan({"tasks": [task], **top}, None, "b")


class BuiltinOnly(unittest.TestCase):
    def test_a_code_review_nobody_can_run_is_reported_not_downgraded(self):
        with helpers.Project() as p:
            topic = p.task_list()
            doc = (topic / "tasks.json").read_text().rstrip()[:-1] + ', "code_review_min": 10}'
            (topic / "tasks.json").write_text(doc)
            p.orch()
            out = p.orch("answer", "--choice", "delegate", "--quote", "delegate")
            self.assertIn("No model can take CR", out)


class CodexBase(unittest.TestCase):
    """codex exec review reads either the uncommitted files or the commits since a base, not both."""

    def choose(self, commit, dirty):
        with helpers.Project() as p:
            start = dta.git_text(p.base, "rev-parse", "HEAD")
            if commit:
                (p.base / "src" / "new.txt").write_text("new\n")
                for args in (["add", "-A"], ["commit", "-q", "-m", "work"]):
                    subprocess.run(["git", "-C", str(p.base), *args], check=True, capture_output=True)
            if dirty:
                (p.base / "src" / "loose.txt").write_text("loose\n")
            builtin, base = dta.review_target({"base": str(p.base), "start": start}, "codex")
            return builtin, base == start if base else None

    def test_cases(self):
        self.assertEqual(self.choose(commit=False, dirty=True), (True, None))
        self.assertEqual(self.choose(commit=True, dirty=False), (True, True))
        self.assertEqual(self.choose(commit=True, dirty=True), (False, None))


if __name__ == "__main__":
    unittest.main()
