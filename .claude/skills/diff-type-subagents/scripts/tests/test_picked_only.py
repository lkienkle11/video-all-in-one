import unittest

from . import helpers
from .test_orchestrate_plan import TWO, to_strategy


class PickedOnly(unittest.TestCase):
    """Found by the first live run: a model the user did not pick was given work."""

    def used(self, p, topic):
        return {f"{r['cli']}:{r['model']}" for t in p.plan_json(topic)["tasks"] for r in t.get("rows", [])}

    def edit(self, p, change):
        import json
        data = json.loads((p.home / "machine.json").read_text())
        change(data)
        p.save("machine.json", data)

    def test_a_model_that_was_not_picked_gets_no_work(self):
        with helpers.Project() as p:
            self.edit(p, lambda d: d["models"]["fake2:m2"].update(selected=False))
            topic, out = to_strategy(p, *TWO)
            self.assertEqual(self.used(p, topic), {"fake:m1"})

    def test_a_vendor_that_was_not_picked_gets_no_work(self):
        with helpers.Project() as p:
            self.edit(p, lambda d: d.update(picked=["fake"]))
            topic, out = to_strategy(p, *TWO)
            self.assertEqual(self.used(p, topic), {"fake:m1"})
            self.assertNotIn("fake2", out)
