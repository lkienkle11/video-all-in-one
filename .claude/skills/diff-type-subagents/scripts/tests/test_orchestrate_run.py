import re
import time
import unittest

from . import helpers
from .drive import briefs, drive
from .test_modes import approved
from .test_orchestrate_plan import TWO
import store

ONE = ({"id": "T1", "title": "one", "work": "code", "writes": ["src/a.txt"]},)


def running(p, mode="2", entries=ONE):
    topic, _ = approved(p, *entries)
    out = p.orch("answer", "--choice", mode, "--quote", mode)
    return topic, out


def native(p):
    topic = p.task_list("2026-01-01-test", *ONE)
    p.orch()
    p.orch("answer", "--choice", "self-no-review", "--quote", "you do it, no review")
    briefs(topic, p.plan_json(topic))
    return topic, p.orch()


class Run(unittest.TestCase):
    def test_missing_brief_is_a_do_block_then_background_with_timeout(self):
        with helpers.Project() as p:
            topic, out = running(p)
            self.assertIn("BLOCK: DO", out)
            self.assertIn("brief.md", out)
            briefs(topic, p.plan_json(topic))
            out = p.orch()
            self.assertIn("BLOCK: BACKGROUND", out)
            self.assertIn(" run --topic", out)
            self.assertIn("timeout: 13 min", out)

    def test_finished_worker_is_checked_without_being_asked(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            briefs(topic, p.plan_json(topic))
            p.orch("run", "--topic", topic, "--task", "T1")
            p.orch()
            self.assertEqual(p.runs(topic)[-1]["compliance"], "passed")
            self.assertTrue(store.history("task", str(p.base)))

    def test_native_task_gets_a_timer_and_a_late_done_is_refused(self):
        with helpers.Project() as p:
            topic, out = native(p)
            self.assertIn("BLOCK: DO", out)
            self.assertIn(" timer --topic", out)
            time.sleep(0.3)
            late = p.orch("done", "--topic", topic, "--task", "T1", env={"DTA_MINUTE_S": "0.01"})
            self.assertIn("handoff", late)
            self.assertIn("REFUSED", late)

    def test_native_handoff_with_work_left_is_continued(self):
        with helpers.Project() as p:
            topic, _ = native(p)
            (p.base / "src" / "a.txt").write_text("half\n")
            report = p.temp / "handoff.txt"
            report.write_text("HANDOFF-BEGIN\nDone: half\nNot done: the rest\nHANDOFF-END\n")
            out = p.orch("handoff", "--topic", topic, "--task", "T1", "--file", report)
            self.assertIn(" timer --topic", out)
            self.assertEqual(p.runs(topic)[-1]["limit_min"], 8)

    def test_whole_topic_in_mode_2_ends_after_the_user_decides_what_is_next(self):
        with helpers.Project() as p:
            topic, _ = running(p, entries=TWO)
            seen = drive(p, topic)
            self.assertIn("BLOCK: DONE", seen[-1])
            self.assertTrue(store.topic_state(topic)["closed"])

    def test_mode_1_stops_after_each_task(self):
        with helpers.Project() as p:
            topic, _ = running(p, mode="1", entries=TWO)
            drive(p, topic, mode="1", stop_at="continue")
            self.assertEqual(p.pending()["id"], "continue")
            self.assertEqual(p.runs(topic, "T2"), [])

    def test_mode_3_asks_the_version_before_releasing(self):
        with helpers.Project() as p:
            topic, _ = running(p, mode="3")
            drive(p, topic, mode="3", stop_at="version")
            self.assertEqual(p.pending()["id"], "version")

    def test_mode_2_decides_a_failure_without_a_next_slot_itself(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            briefs(topic, p.plan_json(topic))
            (topic / "T1" / "brief.md").write_text("FAKE: exit 3\n")
            for _ in range(6):
                out = p.orch()
                if "BLOCK: BACKGROUND" not in out:
                    break
                p.orch("run", "--topic", topic, "--task", "T1")
            self.assertIn("BLOCK: DO", out)
            self.assertIn(" settle --topic", out)
            p.orch("settle", "--topic", topic, "--task", "T1", "--choice", "once-more", "--why", "retry")
            self.assertTrue(store.topic_state(topic)["mode"]["decided"])

    def test_a_switched_model_is_announced_with_both_efforts(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            briefs(topic, p.plan_json(topic))
            p.orch("run", "--topic", topic, "--task", "T1")
            p.orch()
            p.orch("review", "--topic", topic, "--task", "T1", "--result", "correction", "--note", "again")
            out = p.orch("user", "slot", "--task", "T1", "--choice", "1", "--quote", "use the other one")
            if "BACKGROUND" not in out:
                out = p.orch()
            rows = p.plan_json(topic)["tasks"][0]["rows"]
            self.assertIn("Tell the user first: T1 switches from", out)
            for row in rows[:2]:
                self.assertIn(f"{row['model']} / {row['effort']}", out)

    def test_background_worker_comes_with_a_session_check(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            briefs(topic, p.plan_json(topic))
            self.assertIn("SESSION CHECK", p.orch())

    def test_final_review_findings_are_verified_before_the_end(self):
        with helpers.Project() as p:
            topic, _ = running(p, entries=TWO)
            seen = drive(p, topic)
            self.assertTrue([o for o in seen if " final-review --topic" in o and "RF" in o])

    def test_compare_writes_two_versions_and_remembers_the_winner(self):
        with helpers.Project() as p:
            topic = p.task_list("2026-01-01-test", {"id": "W1", "title": "text", "work": "writing"})
            p.orch()
            out = p.orch("answer", "--choice", "compare", "--model", "fake:m1", "--model", "fake2:m2",
                         "--quote", "compare them")
            self.assertNotIn("REFUSED", out)
            rows = {t["id"]: t["rows"][0]["cli"] for t in p.plan_json(topic)["tasks"] if t.get("variant_of")}
            self.assertEqual(sorted(rows.values()), ["fake", "fake2"])
            store.save_topic(topic, {**store.topic_state(topic), "mode": {
                "n": 2, "quote": "2", "passed": [], "decided": [], "checkpoints": []}})
            first = sorted(rows)[0]
            import stages_run
            stages_run.remember_winner(p.plan_json(topic), first)
            self.assertEqual(p.policy()["prefer"]["writing"][0].split(":")[0], rows[first])
