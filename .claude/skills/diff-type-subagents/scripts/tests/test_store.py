import unittest

from . import helpers
import store


class State(unittest.TestCase):
    def test_topic_and_root_state_round_trip(self):
        with helpers.Project() as p:
            topic = p.topic()
            self.assertEqual(store.topic_state(topic), {})
            store.save_topic(topic, {"mode": {"n": 2}})
            store.save_root(p.root, {"pending": {"id": "x"}})
            self.assertEqual(store.topic_state(topic)["mode"]["n"], 2)
            self.assertEqual(store.root_state(p.root)["pending"]["id"], "x")

    def test_history_lives_outside_the_project(self):
        with helpers.Project() as p:
            store.record("ci-branch", str(p.base), {"minutes": 8})
            self.assertEqual(store.history("ci-branch", str(p.base)), [{"minutes": 8}])
            self.assertTrue((p.home / "history.json").is_file())
            self.assertEqual(list(p.base.rglob("history.json")), [])

    def test_proposal_names_its_evidence(self):
        with helpers.Project() as p:
            self.assertEqual(store.propose_minutes("ci-branch", str(p.base)), (None, "no history yet"))
            for minutes in (8, 10, 9):
                store.record("ci-branch", str(p.base), {"minutes": minutes})
            number, why = store.propose_minutes("ci-branch", str(p.base))
            self.assertEqual(number, 13)
            self.assertIn("10", why)
