"""The code review step and the final review can use different vendors."""
import json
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


class CodeReviewForEveryAgent(unittest.TestCase):
    """The code review always runs: the vendor's own command when one exists, a manual read of the whole change otherwise."""

    def test_the_code_review_is_planned_without_being_declared(self):
        task = {"id": "T1", "title": "t", "work": "code", "weight": "Heavy", "allowed_paths": ["a"],
                "review_min": 15, "by": "self", "rows": []}
        made = {r["id"]: r for r in steps.wanted_reviews({"final_review_min": 20}, [task])}
        self.assertEqual(list(made), ["RT1", "CR", "RF"])
        self.assertEqual(made["CR"]["estimate_min"], 20)
        self.assertEqual(made["RF"]["depends_on"], ["CR"])

    def test_a_vendor_without_a_review_command_still_runs_the_code_review(self):
        with helpers.Project() as p:
            topic = p.task_list()
            p.orch()
            out = p.orch("answer", "--choice", "delegate", "--quote", "delegate")
            self.assertNotIn("No model can take CR", out)
            cr = next(t for t in p.plan_json(topic)["tasks"] if t["id"] == "CR")
            self.assertTrue(cr["rows"])
            self.assertEqual(dta.method_of(cr["rows"][0]), "manual")


class FinalReviewThatRan(unittest.TestCase):
    def test_it_takes_the_new_settings_and_waits_for_the_code_review(self):
        with helpers.Project() as p:
            topic = p.task_list()
            old = graph.build_plan(json.loads((topic / "tasks.json").read_text()), None, str(p.base))
            old["tasks"].append({"id": "RF", "work": "review", "kind": "review", "reviews": "branch",
                                 "review_model": "codex:old", "rows": [{"cli": "codex", "model": "old"}]})
            (topic / "plan.json").write_text(json.dumps(old))
            real = dta.ledger
            dta.ledger = lambda t, tid: {"runs": [{}]} if tid == "RF" else real(t, tid)
            try:
                graph.apply(topic)
            finally:
                dta.ledger = real
            plan = json.loads((topic / "plan.json").read_text())
            rf = next(t for t in plan["tasks"] if t["id"] == "RF")
            self.assertEqual(rf["depends_on"], ["CR"])
            self.assertNotIn("review_model", rf)
            self.assertNotIn("rows", rf)


class ChangeFiles(unittest.TestCase):
    """A review of the whole change reads it from files the script wrote, so no vendor needs a shell or git."""

    def test_the_script_writes_the_whole_change_for_any_reviewer(self):
        with helpers.Project() as p:
            topic = p.task_list()
            first = dta.git_text(p.base, "rev-parse", "HEAD")
            (p.base / "src" / "feature.txt").write_text("brand new line\n")
            (p.base / ".claude").mkdir()
            (p.base / ".claude" / "skip.txt").write_text("skill noise\n")
            for args in (["add", "-A"], ["commit", "-q", "-m", "add the feature"]):
                subprocess.run(["git", "-C", str(p.base), *args], check=True, capture_output=True)
            task = {"id": "RF", "kind": "review", "work": "review", "reviews": "branch"}
            plan = {"base": str(p.base), "start": dta.git_text(p.base, "rev-parse", "HEAD"), "review_from": first,
                    "tasks": [task]}
            text = dta.context(plan, topic, task)
            folder = topic / "RF"
            self.assertIn("feature.txt", (folder / "change.stat").read_text())
            self.assertIn("add the feature", (folder / "change.log").read_text())
            patch = (folder / "change.patch").read_text()
            self.assertIn("+brand new line", patch)
            self.assertNotIn("skill noise", patch)
            for name in ("change.stat", "change.log", "change.patch"):
                self.assertIn(str(folder / name), text)
            self.assertIn("no shell", text)

    def test_a_review_of_one_task_gets_no_change_files(self):
        with helpers.Project() as p:
            topic = p.task_list()
            task = {"id": "RT1", "kind": "review", "work": "review", "reviews": "T1"}
            plan = {"base": str(p.base), "start": dta.git_text(p.base, "rev-parse", "HEAD"), "tasks": [task]}
            self.assertNotIn("change.patch", dta.context(plan, topic, task))
            self.assertFalse((topic / "RT1" / "change.patch").exists())


class ReviewFrom(unittest.TestCase):
    """review_from names where the whole change began: the code review and the final review read from there."""

    def commit(self, p):
        (p.base / "src" / "more.txt").write_text("more\n")
        for args in (["add", "-A"], ["commit", "-q", "-m", "more"]):
            subprocess.run(["git", "-C", str(p.base), *args], check=True, capture_output=True)

    def test_codex_reads_from_review_from_not_from_the_start_of_this_run(self):
        with helpers.Project() as p:
            first = dta.git_text(p.base, "rev-parse", "HEAD")
            self.commit(p)
            start = dta.git_text(p.base, "rev-parse", "HEAD")
            plan = {"base": str(p.base), "start": start, "review_from": first}
            self.assertEqual(dta.review_target(plan, "codex"), (True, first))
            self.assertEqual(dta.review_target({"base": str(p.base), "start": start}, "codex"), (True, None))

    def test_every_vendor_with_its_own_review_command_reads_from_review_from(self):
        with helpers.Project() as p:
            first = dta.git_text(p.base, "rev-parse", "HEAD")
            self.commit(p)
            plan = {"base": str(p.base), "start": dta.git_text(p.base, "rev-parse", "HEAD"), "review_from": first}
            for cli in ("codex", "claude"):
                self.assertEqual(dta.review_target(plan, cli), (True, first), cli)
            self.assertEqual(dta.review_target(plan, "agy"), (True, None))      # no review command of its own
            (p.base / "src" / "loose.txt").write_text("loose\n")
            for cli in ("codex", "claude"):      # a base cannot be combined with the loose files: read the brief instead
                self.assertEqual(dta.review_target(plan, cli), (False, None), cli)

    def test_review_from_is_declared_and_must_be_a_commit(self):
        with helpers.Project() as p:
            task = {"id": "T1", "title": "t", "work": "research"}
            head = dta.git_text(p.base, "rev-parse", "HEAD")
            plan = graph.build_plan({"tasks": [task], "review_from": head}, None, str(p.base))
            self.assertEqual(plan["review_from"], head)
            for bad in ("no-such-ref", 3, ""):
                with self.assertRaises(graph.Refused, msg=bad):
                    graph.build_plan({"tasks": [task], "review_from": bad}, None, str(p.base))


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
