import unittest

from . import helpers
import dta
import timing

REPORT = "\n".join(f"FAKE: print {line}" for line in
                   ("HANDOFF-BEGIN", "Done: the file", "In progress: none", "Not done: tests",
                    "Next step: write the tests", "Files: src/a.txt", "HANDOFF-END"))


def launch(p, topic, env=None):
    p.must("dta.py", "launch", "--topic", topic, "--task", "T1", env=env)
    return p.run("dta.py", "check", "--topic", topic, "--task", "T1")


class Continuation(unittest.TestCase):
    def test_three_quarters_with_floor(self):
        with helpers.Project():
            self.assertEqual([timing.next_limit(n) for n in (20, 15, 6, 5)], [15, 11, 5, 5])

    def test_handoff_with_work_left_continues_on_the_same_row(self):
        with helpers.Project() as p:
            topic = p.approved_topic(brief="FAKE: write src/a.txt\n" + REPORT)
            checked = launch(p, topic)
            self.assertEqual(checked.returncode, 0, checked.stderr)
            self.assertEqual(p.runs(topic)[-1]["reason"], "handoff")
            plan = dta.load_plan(topic)
            slot, _ = dta.route(plan, topic, plan["tasks"][0], p.runs(topic))
            self.assertEqual(slot, 0)
            launch(p, topic)
            self.assertEqual(p.runs(topic)[-1]["limit_min"], 15)
            self.assertIn("Not done: tests", (topic / "T1" / "prompt.txt").read_text())

    def test_a_limit_with_no_next_step_is_finished(self):
        said = {"not_done": "callers not read", "in_progress": "none", "next_step": "none"}
        self.assertFalse(timing.work_left(said))

    def test_no_handoff_gets_a_built_one(self):
        with helpers.Project() as p:
            topic = p.approved_topic(brief="FAKE: write src/a.txt\nFAKE: sleep 20")
            launch(p, topic, env={"DTA_MINUTE_S": "0.05"})
            self.assertEqual(p.runs(topic)[-1]["reason"], "timeout")
            text = (topic / "T1" / "handoff.md").read_text()
            self.assertIn("built by the script", text)
            self.assertIn("src/a.txt", text)

    def test_template_echoed_in_the_log_is_not_a_handoff(self):
        self.assertIsNone(timing.parse_handoff(timing.deadline_block(20, "now")))

    def test_third_stop_asks(self):
        with helpers.Project() as p:
            topic = p.approved_topic()
            plan = dta.load_plan(topic)
            stopped = {"slot": 0, "reason": "timeout", "status": "failed", "compliance": "passed"}
            slot, why = dta.route(plan, topic, plan["tasks"][0], [dict(stopped)] * 3)
            self.assertIsNone(slot)
            self.assertIn("ask the user", why)

    def test_prompt_names_the_handoff_time(self):
        with helpers.Project() as p:
            topic = p.approved_topic()
            p.must("dta.py", "launch", "--topic", topic, "--task", "T1")
            self.assertIn("hand off after 19 minutes", (topic / "T1" / "prompt.txt").read_text())
