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
