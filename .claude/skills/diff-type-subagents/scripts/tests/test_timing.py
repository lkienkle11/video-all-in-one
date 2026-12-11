import json
import unittest

from . import helpers
import dta
import machine
import timing


class Estimate(unittest.TestCase):
    def test_defaults_by_weight(self):
        for weight, minutes in {"Small": 10, "Medium": 20, "Heavy": 30, "Very heavy": 40}.items():
            self.assertEqual(timing.estimate({"weight": weight}), minutes)

    def test_limits(self):
        self.assertEqual(timing.estimate({"weight": "Small", "estimate_min": 65}), 65)
        for bad in (4, 66, "ten"):
            with self.assertRaises(machine.Refused):
                timing.estimate({"id": "T1", "weight": "Small", "estimate_min": bad})


class Ledger(unittest.TestCase):
    def test_launch_uses_the_estimate_as_its_limit(self):
        with helpers.Project() as p:
            topic = p.approved_topic(estimate_min=7)
            p.must("dta.py", "launch", "--topic", topic, "--task", "T1")
            run = p.runs(topic)[-1]
            self.assertEqual((run["estimate_min"], run["limit_min"]), (7, 7))

    def test_estimate_over_65_is_refused(self):
        with helpers.Project() as p:
            topic = p.topic(tasks=[p.task(estimate_min=70)])
            done = p.run("dta.py", "render", "--topic", topic)
            self.assertEqual(done.returncode, 1)
            self.assertIn("65", done.stderr)

    def test_old_plan_with_time_limit_goes_back_to_draft(self):
        with helpers.Project() as p:
            topic = p.approved_topic()
            raw = json.loads((topic / "plan.json").read_text())
            raw["time_budget"] = {"Medium": [10, 20]}
            raw["tasks"][0]["time_limit_min"] = 90
            (topic / "plan.json").write_text(json.dumps(raw))
            text = (topic / "assignments.md").read_text()
            (topic / "assignments.md").write_text(
                text.replace(text.split("plan=")[1].split()[0], dta.plan_hash(topic)))
            done = p.run("dta.py", "board", "--topic", topic)
            self.assertNotIn("Traceback", done.stderr)
            self.assertEqual(dta.approval_state(topic), "changed")
