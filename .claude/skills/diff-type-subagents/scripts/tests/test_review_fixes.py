"""One test per finding of the whole-branch review, plus the brief limit and the journal."""
import json
import os
import signal
import subprocess
import sys
import time
import unittest

from . import helpers
from .drive import briefs, drive
from .test_ci import Gh, job, limits, workflows
from .test_modes import approved
from .test_orchestrate_plan import TWO, to_strategy
from .test_orchestrate_run import ONE, running
import dta
import store


def background(p, topic, brief="FAKE: sleep 120\n"):
    briefs(topic, p.plan_json(topic))
    (topic / "T1" / "brief.md").write_text(brief)
    p.orch()
    proc = subprocess.Popen([sys.executable, "-B", str(helpers.SCRIPTS / "orchestrate.py"), "--root", str(p.root),
                             "run", "--topic", str(topic), "--task", "T1"], cwd=p.base,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    for _ in range(100):
        if (topic / "T1" / "launch.pid").exists():
            return proc
        time.sleep(0.1)
    raise AssertionError("worker did not start")


def gone(pid):
    for _ in range(100):
        try:
            os.kill(pid, 0)
        except OSError:
            return True
        time.sleep(0.1)
    return False


def finished(topic):
    for _ in range(150):
        if (topic / "T1" / "done").exists():
            return
        time.sleep(0.1)
    raise AssertionError("no done marker")


class Stop(unittest.TestCase):
    def test_old_format_topic_is_approved_once(self):
        with helpers.Project() as p:
            topic, _ = approved(p, *TWO)
            plan = p.plan_json(topic)
            plan["time_budget"] = {"Small": [5, 15]}
            plan["tasks"][0]["time_limit_min"] = 40
            (topic / "plan.json").write_text(json.dumps(plan))
            p.orch()
            self.assertEqual(p.pending()["id"], "approve")
            p.orch("answer", "--choice", "approve", "--quote", "approved")
            self.assertEqual(p.pending()["id"], "mode")

    def test_a_worker_the_user_stopped_is_not_started_again(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            proc = background(p, topic)
            p.orch("user", "stop", "--task", "T1", "--quote", "stop it")
            proc.wait(timeout=30)
            finished(topic)
            out = p.orch()
            self.assertNotIn("BLOCK: BACKGROUND", out)
            self.assertEqual(p.pending()["id"], "stopped")

    def test_stopping_the_topic_stops_its_workers(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            proc = background(p, topic)
            worker = int((topic / "T1" / "launch.pid").read_text())
            p.orch("user", "stop", "--quote", "stop everything")
            proc.wait(timeout=30)
            self.assertTrue(gone(worker))

    def test_a_killed_runner_does_not_leave_the_task_waiting(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            proc = background(p, topic)
            worker = int((topic / "T1" / "launch.pid").read_text())
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()
            out = p.orch()
            self.assertNotIn("BLOCK: WAIT", out)
            self.assertTrue(gone(worker))
            self.assertEqual(p.runs(topic, "T1")[0]["reason"], "timeout")

    def test_background_timeout_leaves_the_script_time_to_stop_the_worker(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            briefs(topic, p.plan_json(topic))
            self.assertIn("timeout: 13 min", p.orch())

    def test_a_terminated_worker_counts_as_a_timeout(self):
        with helpers.Project() as p:
            self.assertEqual(dta.classify(p.temp, {}, 143, []), "timeout")

    def test_the_host_timer_reports_a_timeout(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            store_run = {"run_id": "r1", "cli": "host", "limit_min": 1, "launched_at": dta.now(), "status": "running"}
            (topic / "T1").mkdir(exist_ok=True)
            (topic / "T1" / "ledger.json").write_text(json.dumps({"runs": [store_run]}))
            out = p.orch("timer", "--topic", topic, "--task", "T1", env={"DTA_MINUTE_S": "0.01"})
            self.assertIn("--exit 124", out)


class Replan(unittest.TestCase):
    def third_stop(self, p):
        topic, _ = running(p)
        briefs(topic, p.plan_json(topic))
        (topic / "T1" / "brief.md").write_text("FAKE: write src/a.txt\nFAKE: exit 124\n")
        for _ in range(6):
            out = p.orch()
            if "BLOCK: BACKGROUND" not in out:
                return topic, out
            p.orch("run", "--topic", topic, "--task", "T1")
        raise AssertionError(out)

    def test_a_new_estimate_reaches_the_next_run(self):
        with helpers.Project() as p:
            topic, _ = self.third_stop(p)
            p.orch("settle", "--topic", topic, "--task", "T1", "--choice", "estimate", "--why", "needs longer")
            p.task_list(topic.name, {**ONE[0], "estimate_min": 30})
            out = p.orch()
            self.assertIn("timeout: 33 min", out)

    def test_a_split_may_narrow_a_task_that_did_not_pass(self):
        with helpers.Project() as p:
            topic, _ = running(p, entries=({**ONE[0], "writes": ["src/a.txt", "src/b.txt"]},))
            briefs(topic, p.plan_json(topic))
            (topic / "T1" / "brief.md").write_text("FAKE: write src/a.txt\nFAKE: exit 124\n")
            for _ in range(6):
                if "BLOCK: BACKGROUND" not in p.orch():
                    break
                p.orch("run", "--topic", topic, "--task", "T1")
            p.orch("settle", "--topic", topic, "--task", "T1", "--choice", "split", "--why", "too big")
            p.task_list(topic.name, ONE[0], {"id": "T2", "title": "rest", "work": "code", "writes": ["src/b.txt"]})
            out = p.orch()
            self.assertNotIn("cannot be removed", out)
            self.assertEqual(p.plan_json(topic)["tasks"][0]["allowed_paths"], ["src/a.txt"])

    def test_final_review_runs_again_after_a_fix_task(self):
        with helpers.Project() as p:
            topic, _ = running(p, entries=TWO)
            drive(p, topic, stop_at="next")
            first = p.runs(topic, "RF")
            self.assertTrue(first)
            p.task_list(topic.name, *TWO, {"id": "T9", "title": "fix", "work": "code", "writes": ["src/fix.txt"]})
            p.orch()
            self.assertEqual(p.runs(topic, "RF"), [])

    def test_a_plan_change_that_is_not_a_task_change_is_asked_even_in_mode_2(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            plan = p.plan_json(topic)
            plan["per_model_limit"] = 1
            (topic / "plan.json").write_text(json.dumps(plan))
            p.orch()
            self.assertEqual(p.pending()["id"], "approve")


class Input(unittest.TestCase):
    def test_wrong_shapes_in_tasks_json_are_refused_without_a_traceback(self):
        base = {"id": "T1", "title": "t", "work": "code", "writes": ["a"]}
        with helpers.Project() as p:
            topic = p.task_list("2026-01-01-test", base)
            for doc in ([base], {"tasks": [{**base, "writes": "src/a.txt"}]}, {"tasks": [{**base, "produces": ["x"]}]},
                        {"tasks": [{**base, "after": ["T0"]}]}, {"tasks": ["T1"]}):
                (topic / "tasks.json").write_text(json.dumps(doc))
                self.assertIn("BLOCK: DO", p.orch(), doc)

    def test_the_strategy_letter_may_be_lower_case(self):
        with helpers.Project() as p:
            to_strategy(p, *TWO)
            self.assertNotIn("REFUSED", p.orch("answer", "--choice", "A", "--quote", "chọn a đi"))

    def test_a_missing_log_file_is_refused(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            out = p.orch("host-done", "--topic", topic, "--task", "T1", "--exit", "0", "--log", p.temp / "no")
            self.assertIn("REFUSED", out)

    def test_a_long_brief_is_sent_back(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            briefs(topic, p.plan_json(topic))
            (topic / "T1" / "brief.md").write_text("line\n" * 31)
            out = p.orch()
            self.assertIn("BLOCK: DO", out)
            self.assertIn("30 lines", out)

    def test_every_call_is_written_to_the_journal(self):
        with helpers.Project() as p:
            topic, _ = running(p)
            p.orch("answer", "--choice", "9", "--quote", "x")
            lines = [json.loads(x) for x in (p.root / "journal.jsonl").read_text().splitlines()]
            self.assertEqual(lines[-1]["block"], "REFUSED")
            asked = [x for x in lines if x.get("question") == "strategy"]
            self.assertTrue(asked and asked[0]["lines"] > 0)


class Ci(unittest.TestCase):
    def test_limits_are_asked_again_for_the_next_release(self):
        with helpers.Project() as p:
            workflows(p)
            limits(p)
            self.assertIn("Every stage", p.orch("ci-limits"))
            p.task_list("2026-01-02-next", *ONE)
            p.orch("ci-limits")
            self.assertEqual(p.pending()["id"], "ci-limits")

    def test_the_raise_question_is_not_lost(self):
        with helpers.Project() as p:
            workflows(p)
            limits(p)
            gh = Gh(p, [job(status="queued")])
            for _ in range(2):
                p.orch("ci", "--run", "1", "--stage", "branch", env=gh.env)
            p.orch()
            self.assertEqual(p.pending()["id"], "ci-raise")

    def test_a_run_without_jobs_only_waited(self):
        with helpers.Project() as p:
            workflows(p)
            limits(p)
            gh = Gh(p, [])
            p.orch("ci", "--run", "1", "--stage", "branch", env=gh.env)
            self.assertIn("run rerun 1", gh.log())

    def test_a_failed_cancel_is_not_reported_as_cancelled(self):
        with helpers.Project() as p:
            workflows(p)
            limits(p)
            gh = Gh(p, [job(status="queued")])
            out = p.orch("ci", "--run", "1", "--stage", "branch", env={**gh.env, "FAKE_GH_NO_CANCEL": "1"})
            self.assertIn("could not be cancelled", out)
            self.assertNotIn("run rerun", gh.log())
