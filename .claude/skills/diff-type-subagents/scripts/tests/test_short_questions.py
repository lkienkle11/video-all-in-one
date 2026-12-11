import json
import unittest

from . import helpers
from .test_orchestrate_plan import TWO, to_strategy

NOTE = "Give no advice on which to pick"


def body(out):
    return [x for x in out.split("CHOICES:")[0].splitlines() if x.strip()]


class Short(unittest.TestCase):
    """Found by the live run: 65 to 70 lines to approve a one-line fix, and the agent advised a choice."""

    def test_strategy_question_is_short_and_takes_no_advice(self):
        with helpers.Project() as p:
            _, out = to_strategy(p, *TWO)
            self.assertLessEqual(len(body(out)), 25, out)
            for needed in ("| A |", "T1", "src/a.txt", "assignments.md", NOTE):
                self.assertIn(needed, out)
            self.assertNotIn("Fallback chain", out)

    def test_approve_and_mode_questions(self):
        with helpers.Project() as p:
            to_strategy(p, *TWO)
            out = p.orch("answer", "--choice", "A", "--quote", "A")
            self.assertLessEqual(len(body(out)), 20, out)
            for needed in ("T2", "src/a.txt", "Sequential"):
                self.assertIn(needed, out)
            self.assertIn(NOTE, p.orch("answer", "--choice", "approve", "--quote", "approved"))

    def test_setup_questions_carry_no_jargon(self):
        with helpers.Project() as p:
            p.task_list()
            who = p.orch()
            for jargon in ("policy.json", "spread", "| Writes |", "Weight"):
                self.assertNotIn(jargon, who)
            p.orch("user", "vendors", "--choice", "fake", "--quote", "fake")
            out = p.orch()
            for jargon in ("Version", "Settings folder", "Efforts", "xhigh", "Not installed"):
                self.assertNotIn(jargon, out)

    def test_the_model_confirmation_is_a_small_table(self):
        with helpers.Project() as p:
            data = json.loads((p.home / "machine.json").read_text())
            for m in data["models"].values():
                m["confirmed"] = False
            p.save("machine.json", data)
            p.task_list()
            out = p.orch()
            self.assertIn("| Model | Can do | Strength | Note |", out)
            for jargon in ("Read outside folder", "Reviews with", "FULL"):
                self.assertNotIn(jargon, out)
