import unittest

from . import helpers
import graph
import stages_plan
import store
from .test_orchestrate_plan import TWO, to_strategy


def approved(p, *entries):
    topic, _ = to_strategy(p, *entries)
    p.orch("answer", "--choice", "A", "--quote", "A")
    out = p.orch("answer", "--choice", "approve", "--quote", "approved")
    return topic, out


class Modes(unittest.TestCase):
    def test_asked_after_approval_without_recommendation(self):
        with helpers.Project() as p:
            _, out = approved(p, *TWO)
            self.assertEqual(p.pending()["id"], "mode")
            self.assertNotIn("recommend", out.lower())
            for number in "1234":
                self.assertIn(f"{number}. ", out)

    def test_checkpoint_grouping(self):
        rounds = [[("T1", 20)], [("T2", 30)], [("T3", 20)], [("T4", 10)]]
        self.assertEqual(graph.checkpoints(rounds), ["T3"])
        self.assertEqual(graph.checkpoints([[(f"T{i}", 5)] for i in range(1, 9)]), ["T5"])
        self.assertEqual(graph.checkpoints([[("T1", 60)]]), [])

    def test_what_each_mode_asks(self):
        for mode in (1, 2, 3, 4):
            for q in ("install", "danger", "violation", "taste"):
                self.assertTrue(stages_plan.may_ask(mode, q))
        self.assertTrue(stages_plan.may_ask(1, "continue"))
        for q in ("continue", "no-next-slot", "merge", "cleanup"):
            self.assertFalse(stages_plan.may_ask(2, q))
        for q in ("ci-limits", "version", "delete"):
            self.assertTrue(stages_plan.may_ask(3, q))
        self.assertFalse(stages_plan.may_ask(3, "merge"))

    def test_mode_4_proposes_checkpoints_the_user_may_change(self):
        with helpers.Project() as p:
            topic, _ = approved(p, *TWO)
            p.orch("answer", "--choice", "4", "--quote", "4")
            self.assertEqual(p.pending()["id"], "checkpoints")
            p.orch("answer", "--choice", "T1", "--quote", "stop after T1")
            self.assertEqual(store.topic_state(topic)["mode"]["checkpoints"], ["T1"])
