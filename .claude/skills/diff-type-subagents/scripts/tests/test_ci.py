import datetime as dt
import json
import unittest

from . import helpers
import ci


def ago(minutes):
    return (dt.datetime.now(dt.timezone.utc) - dt.timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%SZ")


def job(step=None, status="in_progress"):
    steps = [{"name": step, "status": "in_progress", "conclusion": ""}] if step else []
    return {"name": "linux", "status": status, "conclusion": "", "steps": steps}


class Gh:
    def __init__(self, p, jobs, minutes=20, status="in_progress", conclusion=""):
        self.folder = p.temp / "gh"
        self.folder.mkdir(exist_ok=True)
        (self.folder / "view.json").write_text(json.dumps(
            {"status": status, "conclusion": conclusion, "startedAt": ago(minutes), "jobs": jobs}))
        self.env = {"DTA_GH": str(helpers.SCRIPTS / "tests" / "fake_gh.py"), "FAKE_GH": str(self.folder)}

    def log(self):
        path = self.folder / "log.txt"
        return path.read_text() if path.exists() else ""


def workflows(p):
    folder = p.base / ".github" / "workflows"
    folder.mkdir(parents=True)
    (folder / "ci.yml").write_text("on:\n  pull_request:\n  push:\n    branches: [main]\njobs: {}\n")
    (folder / "release.yml").write_text('on:\n  push:\n    tags:\n      - "v*"\njobs: {}\n')


def limits(p, choice="branch=15,merge=15,release=15"):
    p.orch("ci-limits")
    return p.orch("answer", "--choice", choice, "--quote", choice)


class Stages(unittest.TestCase):
    def test_found_from_the_workflows(self):
        with helpers.Project() as p:
            workflows(p)
            self.assertEqual(ci.stages(p.base), ["branch", "merge", "release"])

    def test_where_the_time_went(self):
        self.assertEqual(ci.where(job(status="queued")), "waiting")
        self.assertEqual(ci.where(job("Install FFmpeg")), "setup")
        self.assertEqual(ci.where(job("Set up job")), "setup")
        self.assertEqual(ci.where(job("Test the workspace")), "build")
        self.assertEqual(ci.where(job("Frobnicate")), "unknown")


class Watch(unittest.TestCase):
    def test_refuses_without_a_chosen_limit(self):
        with helpers.Project() as p:
            workflows(p)
            self.assertIn("REFUSED", p.orch("ci", "--run", "1", "--stage", "branch"))

    def test_all_stages_are_asked_in_one_round(self):
        with helpers.Project() as p:
            workflows(p)
            out = p.orch("ci-limits")
            self.assertEqual(p.pending()["id"], "ci-limits")
            for stage in ("branch", "merge", "release"):
                self.assertIn(f"- {stage}:", out)
            self.assertIn("REFUSED", p.orch("answer", "--choice", "branch=15", "--quote", "15"))

    def test_cancels_at_the_limit_counting_the_wait_and_reruns_once(self):
        with helpers.Project() as p:
            workflows(p)
            limits(p)
            gh = Gh(p, [job(status="queued")])
            out = p.orch("ci", "--run", "1", "--stage", "branch", env=gh.env)
            self.assertIn("run cancel 1", gh.log())
            self.assertIn("waiting", out)
            self.assertEqual(gh.log().count("run rerun 1"), 1)
            out = p.orch("ci", "--run", "1", "--stage", "branch", env=gh.env)
            self.assertEqual(p.pending()["id"], "ci-raise")
            self.assertEqual(gh.log().count("run rerun 1"), 1)

    def test_a_build_or_unknown_stall_is_not_rerun_blindly(self):
        for step in ("Run tests", "Frobnicate"):
            with helpers.Project() as p:
                workflows(p)
                limits(p)
                gh = Gh(p, [job(step)])
                out = p.orch("ci", "--run", "1", "--stage", "branch", env=gh.env)
                self.assertIn("BLOCK: DO", out)
                self.assertNotIn("rerun", gh.log())

    def test_cancelled_release_reports_what_exists_before_rerun(self):
        with helpers.Project() as p:
            workflows(p)
            limits(p)
            gh = Gh(p, [job("Install tools")])
            out = p.orch("ci", "--run", "1", "--stage", "release", "--tag", "v1.0.0", env=gh.env)
            log = gh.log()
            self.assertLess(log.index("release view v1.0.0"), log.index("run rerun"))
            self.assertIn("assets: 2", out)

    def test_success_is_recorded_for_the_next_proposal(self):
        with helpers.Project() as p:
            workflows(p)
            limits(p)
            gh = Gh(p, [], minutes=8, status="completed", conclusion="success")
            self.assertIn("success", p.orch("ci", "--run", "1", "--stage", "branch", env=gh.env))
            p.save("ci-limits.json", {})
            self.assertIn("plus 30%", p.orch("ci-limits"))

    def test_no_gh_or_unknown_run_says_it_cannot_watch(self):
        with helpers.Project() as p:
            self.assertEqual(ci.watch("1", 15, gh="/nonexistent")["result"], "cannot-watch")
            gh = Gh(p, [])
            (gh.folder / "view.json").unlink()
            workflows(p)
            limits(p)
            out = p.orch("ci", "--run", "9", "--stage", "branch", env=gh.env)
            self.assertIn("cannot watch", out)
            self.assertNotIn("success", out)
