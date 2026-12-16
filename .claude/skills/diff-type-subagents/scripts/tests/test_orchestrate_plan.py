import unittest

from . import helpers

TWO = ({"id": "T1", "title": "one", "work": "code", "writes": ["src/a.txt"]},
       {"id": "T2", "title": "two", "work": "code", "writes": ["src/a.txt"]})


def to_strategy(p, *entries):
    topic = p.task_list("2026-01-01-test", *entries)
    p.orch()
    out = p.orch("answer", "--choice", "delegate", "--quote", "delegate")
    if p.pending().get("id") == "splitter":
        out = p.orch("answer", "--choice", "script", "--quote", "script")
    return topic, out


class Strategy(unittest.TestCase):
    def test_always_asked_with_rounds_minutes_and_reasons(self):
        with helpers.Project() as p:
            _, out = to_strategy(p, *TWO)
            self.assertEqual(p.pending()["id"], "strategy")
            for letter in "ABCD":
                self.assertIn(f"| {letter} |", out)
            self.assertNotIn("recommended", out.lower())
            self.assertNotIn("fastest", out.lower())
            self.assertIn("T2 after T1: both write src/a.txt", out)

    def test_a_named_reviewer_of_the_writers_vendor_is_taken_and_warned_about(self):
        with helpers.Project() as p:
            entry = {**TWO[0], "review_model": "fake:m1"}
            topic = p.task_list("2026-01-01-test", entry)
            p.orch()
            p.orch("answer", "--choice", "delegate", "--task", "T1", "--model", "fake:m1", "--quote", "fake writes")
            if p.pending().get("id") == "who":
                p.orch("answer", "--choice", "delegate", "--quote", "delegate")
            if p.pending().get("id") == "splitter":
                p.orch("answer", "--choice", "script", "--quote", "script")
            out = p.orch("answer", "--choice", "A", "--quote", "A")
            tasks = {t["id"]: t for t in p.plan_json(topic)["tasks"]}
            self.assertEqual(tasks["T1"]["rows"][0]["cli"], "fake")
            self.assertEqual((tasks["RT1"]["rows"][0]["model"], tasks["RT1"]["rows"][0]["cli"]), ("m1", "fake"))
            self.assertIn("SAME VENDOR: RT1", out)

    def test_quote_must_name_the_choice(self):
        with helpers.Project() as p:
            topic, _ = to_strategy(p, *TWO)
            self.assertIn("REFUSED", p.orch("answer", "--choice", "C", "--quote", "ok go on"))
            p.orch("answer", "--choice", "C", "--quote", "chọn C")
            self.assertEqual(p.plan_json(topic)["strategy"], "worktree")
            self.assertEqual(p.pending()["id"], "approve")
            self.assertFalse((topic / "T1" / "ledger.json").exists())

    def test_a_single_read_only_task_is_not_asked(self):
        with helpers.Project() as p:
            topic, _ = to_strategy(p, {"id": "T1", "title": "look", "work": "research"})
            self.assertEqual(p.plan_json(topic)["strategy"], "sequential")
            self.assertEqual(p.pending()["id"], "approve")

    def test_a_native_step_without_review_needs_no_table(self):
        with helpers.Project() as p:
            topic = p.task_list("2026-01-01-test", *TWO[:1])
            p.orch()
            out = p.orch("answer", "--choice", "self-no-review", "--quote", "you do it, no review")
            self.assertNotIn("BLOCK: ASK", out)
            self.assertEqual(p.plan_json(topic)["strategy"], "sequential")
