import subprocess
import sys
import time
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


TWO_FILES = ({"id": "T1", "title": "a", "work": "code", "writes": ["src/a.txt"]},
             {"id": "T2", "title": "b", "work": "code", "writes": ["src/b.txt"]},
             {"id": "T3", "title": "c", "work": "code", "writes": ["src/c.txt"], "reads": ["src/a.txt", "src/b.txt"]})


class OneFolderOneUnreviewedWriter(unittest.TestCase):
    def test_the_next_writer_waits_and_every_strategy_finishes(self):
        for letter in "ACD":
            with helpers.Project() as p:
                topic, _ = to_strategy(p, *TWO_FILES)
                p.orch("answer", "--choice", letter, "--quote", letter)
                p.orch("answer", "--choice", "approve", "--quote", "approved")
                seen = drive.drive(p, topic, mode="2", stop_at="next")
                starts = [x for out in seen for x in out.split() if x in ("T2", "RT1")]
                if letter != "D":                                  # D gives each writer its own folder
                    self.assertLess(starts.index("RT1"), starts.index("T2"), letter)

    def test_a_refused_merge_is_said(self):
        with helpers.Project() as p:
            topic, _ = to_strategy(p, *TWO_FILES)
            p.orch("answer", "--choice", "C", "--quote", "C")
            p.orch("answer", "--choice", "approve", "--quote", "approved")
            drive.drive(p, topic, mode="2", stop_at="next")
            out = p.orch("answer", "--choice", "merge", "--quote", "merge please")
            self.assertIn("Not merged:", out)
            self.assertIn("default branch", out)


class SideBySide(unittest.TestCase):
    def test_while_one_worker_runs_the_next_is_handed_out(self):
        for letter, expected in (("A", "BLOCK: WAIT"), ("D", "BLOCK: BACKGROUND")):
            with helpers.Project() as p:
                topic, _ = to_strategy(p, *TWO_FILES)
                p.orch("answer", "--choice", letter, "--quote", letter)
                p.orch("answer", "--choice", "approve", "--quote", "approved")
                p.orch("answer", "--choice", "2", "--quote", "2")
                asked = p.orch()                                    # every brief that is due, in one go
                self.assertIn(str(topic / "T2" / "brief.md"), asked)
                drive.briefs(topic, p.plan_json(topic))
                (topic / "T1" / "brief.md").write_text("FAKE: sleep 8\nFAKE: write src/a.txt\n")
                first = p.orch()
                self.assertIn("run the orchestrator again right away", first)
                worker = subprocess.Popen([sys.executable, "-B", str(helpers.SCRIPTS / "orchestrate.py"), "--root",
                                           str(p.root), "run", "--topic", str(topic), "--task", "T1"], cwd=p.base,
                                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                try:
                    for _ in range(50):
                        if p.runs(topic, "T1"):
                            break
                        time.sleep(0.1)
                    out = p.orch()
                    self.assertTrue(out.startswith(expected), f"{letter}: {out}")
                finally:
                    worker.wait(timeout=60)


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
