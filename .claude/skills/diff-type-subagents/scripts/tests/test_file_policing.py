"""The script records what a worker changed; judging it belongs to the review."""
import unittest

from . import helpers
import dta
from .test_handoff import launch

OLD = "\n".join(("HANDOFF-BEGIN", "Done: half", "In progress: x", "Not done: the rest", "Next step: go on",
                 "HANDOFF-END"))


class RecordsInsteadOfBlocking(unittest.TestCase):
    def test_a_file_outside_the_declared_paths_is_noted_not_blocked(self):
        with helpers.Project() as p:
            topic = p.approved_topic(brief="FAKE: write src/a.txt\nFAKE: write src/b.txt")
            checked = launch(p, topic)
            self.assertEqual(checked.returncode, 0, checked.stdout + checked.stderr)
            run = p.runs(topic)[-1]
            self.assertEqual((run["status"], run["compliance"]), ("done", "passed"))
            self.assertEqual(run["outside"], ["src/b.txt"])
            plan = dta.load_plan(topic)
            review = {"id": "RT1", "kind": "review", "reviews": "T1"}
            self.assertIn("src/b.txt", dta.context(plan, topic, review))

    def test_a_run_that_changes_nothing_is_left_to_the_review(self):
        with helpers.Project() as p:
            topic = p.approved_topic(brief="FAKE: print all done already")
            checked = launch(p, topic)
            self.assertEqual(checked.returncode, 0, checked.stdout + checked.stderr)
            self.assertEqual(p.runs(topic)[-1]["status"], "done")

    def test_a_handoff_echoed_with_the_prompt_is_not_this_workers(self):
        with helpers.Project() as p:
            topic = p.approved_topic(brief=f"{OLD}\nFAKE: echo -\nFAKE: write src/a.txt")
            checked = launch(p, topic)
            self.assertEqual(checked.returncode, 0, checked.stdout + checked.stderr)
            self.assertEqual(p.runs(topic)[-1]["status"], "done")

    def test_the_workers_own_handoff_still_counts_after_an_echo(self):
        with helpers.Project() as p:
            said = "\n".join(f"FAKE: print {line}" for line in OLD.splitlines())
            topic = p.approved_topic(brief=f"FAKE: echo -\nFAKE: write src/a.txt\n{said}")
            launch(p, topic)
            self.assertEqual(p.runs(topic)[-1]["reason"], "handoff")


if __name__ == "__main__":
    unittest.main()
