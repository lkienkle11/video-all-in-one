"""Duties of the old reference files that the user must still see and decide."""
import unittest

from . import helpers, drive
from .test_orchestrate_plan import to_strategy

ONE = {"id": "T1", "title": "write a", "work": "code", "writes": ["src/a.txt"]}


def to_approve(p, *entries, **extra):
    topic, _ = to_strategy(p, *(entries or ({**ONE, **extra},)))
    return topic, p.orch("answer", "--choice", "A", "--quote", "A")


class Approval(unittest.TestCase):
    def test_shows_backups_ripple_skills_and_what_cannot_be_undone(self):
        with helpers.Project() as p:
            _, out = to_approve(p, irreversible="drops the old table", ripple_classes=["tests of a"])
            self.assertIn("| Backup |", out)
            self.assertIn("fake2", out)
            self.assertIn("may also edit without asking: tests of a", out)
            self.assertIn("CANNOT BE UNDONE: T1: drops the old table", out)

    def test_warns_before_writing_on_the_default_branch_or_over_unsaved_work(self):
        with helpers.Project() as p:
            (p.base / "src" / "seed.txt").write_text("not committed\n")
            _, out = to_approve(p)
            self.assertIn("default branch 'main'", out)
            self.assertIn("uncommitted", out)

    def test_a_run_mode_does_not_approve_irreversible_work(self):
        with helpers.Project() as p:
            topic, _ = to_approve(p)
            p.orch("answer", "--choice", "approve", "--quote", "approved")
            p.orch("answer", "--choice", "2", "--quote", "2")
            p.task_list(topic.name, ONE, {"id": "T2", "title": "wipe", "work": "code", "writes": ["src/b.txt"],
                                          "irreversible": "deletes data"})
            p.orch()
            self.assertEqual(p.pending().get("id"), "approve")


class AfterwardsTheUserIsTold(unittest.TestCase):
    def test_a_switch_to_a_backup_is_announced(self):
        with helpers.Project() as p:
            topic, _ = to_approve(p)
            p.orch("answer", "--choice", "approve", "--quote", "approved")
            out = p.orch("answer", "--choice", "2", "--quote", "2")
            drive.briefs(topic, p.plan_json(topic))
            (topic / "T1" / "brief.md").write_text("FAKE: print 429 rate limit\nFAKE: exit 1\n")
            p.orch("run", "--topic", topic, "--task", "T1")
            out = p.orch()
            self.assertIn("Tell the user first", out)
            self.assertIn("rate-limit", out)

    def test_keeping_worktrees_does_not_block_setup_later(self):
        with helpers.Project() as p:
            topic, _ = to_strategy(p, ONE)
            p.orch("answer", "--choice", "C", "--quote", "C")
            p.orch("answer", "--choice", "approve", "--quote", "approved")
            drive.ANSWERS.update(cleanup="keep", merge="no")
            try:
                drive.drive(p, topic, mode="1")
            finally:
                drive.ANSWERS.update(cleanup="clean", merge="merge")
            self.assertNotIn("REFUSED", p.orch("user", "setup", "--quote", "set up again"))


if __name__ == "__main__":
    unittest.main()
