import json
import unittest

from . import helpers
import dta
import graph
import machine


def entry(tid, path):
    return {"id": tid, "title": f"write {path}", "work": "code", "writes": [path], "exact_steps": False}


def tasks_file(topic, *entries):
    (topic / "tasks.json").write_text(json.dumps({"tasks": list(entries)}))


class Change(unittest.TestCase):
    def test_added_task_returns_the_plan_to_draft(self):
        with helpers.Project() as p:
            topic = p.approved_topic()
            tasks_file(topic, entry("T1", "src/a.txt"), entry("T2", "src/b.txt"))
            self.assertEqual(graph.apply(topic), ["T2"])
            self.assertEqual(dta.approval_state(topic), "changed")
            plan = json.loads((topic / "plan.json").read_text())
            self.assertEqual(plan["strategy"], "sequential")
            self.assertTrue(plan["tasks"][0]["rows"])

    def test_a_task_that_ran_cannot_be_removed_or_narrowed(self):
        with helpers.Project() as p:
            topic = p.approved_topic()
            p.must("dta.py", "launch", "--topic", topic, "--task", "T1")
            for entries in ([entry("T2", "src/b.txt")], [entry("T1", "src/other.txt")]):
                tasks_file(topic, *entries)
                with self.assertRaisesRegex(machine.Refused, "already ran"):
                    graph.apply(topic)

    def test_invalid_plan_is_a_refusal_not_a_crash(self):
        with helpers.Project() as p:
            topic = p.topic()
            plan = json.loads((topic / "plan.json").read_text())
            del plan["tasks"][0]["rows"]
            (topic / "plan.json").write_text(json.dumps(plan))
            done = p.run("dta.py", "check", "--topic", topic, "--task", "T1")
            self.assertIn("REFUSED", done.stderr)
            self.assertNotIn("Traceback", done.stderr)
