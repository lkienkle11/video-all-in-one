import json
import unittest

from . import helpers


def registry(p):
    return json.loads((p.home / "machine.json").read_text())


def outdate(p, key, **entry):
    data = registry(p)
    data["models"][key].update(confirmed=False, **entry)
    p.save("machine.json", data)


class Setup(unittest.TestCase):
    def test_fresh_machine_registers_scans_and_asks_vendors_in_english(self):
        with helpers.Project(ready=False, lang="vi") as p:
            out = p.orch()
            self.assertIn("BLOCK: DO", out)
            self.assertIn("orchestrate.py", out)
            p.orch("host", "--name", "test host", "--family", "hostfam")
            out = p.orch()
            self.assertIn("BLOCK: ASK", out)
            self.assertIn("SPEAK: vi", out)
            self.assertIn("AI tools on this machine", out)
            self.assertEqual(p.pending()["id"], "vendors")

    def test_answer_without_a_question_or_outside_the_choices_is_refused(self):
        with helpers.Project(ready=False) as p:
            self.assertIn("REFUSED", p.orch("answer", "--quote", "yes"))
            p.orch("host", "--name", "h", "--family", "hostfam")
            p.orch()
            self.assertIn("REFUSED", p.orch("answer", "--choice", "nosuchvendor", "--quote", "x"))
            self.assertEqual(p.pending()["id"], "vendors")

    def test_vendors_then_models_probe_and_confirm_are_asked(self):
        with helpers.Project(ready=False) as p:
            p.orch("host", "--name", "h", "--family", "hostfam")
            p.orch()
            p.orch("answer", "--choice", "fake,fake2", "--quote", "both")
            self.assertEqual(p.pending()["id"], "models")
            p.orch("answer", "--model", "fake:m1", "--model", "fake2:m2", "--quote", "these two")
            self.assertEqual(p.pending()["id"], "probe")


class Untested(unittest.TestCase):
    """The user vouches for models and skips the test."""

    def test_updated_cli_models_can_be_used_without_a_test_on_the_users_word(self):
        with helpers.Project() as p:
            outdate(p, "fake:m1", status="stale", version="fake 0.9.0", confirm_quote="ok", tested_at="then")
            out = p.orch()
            self.assertEqual(p.pending()["id"], "probe")
            self.assertIn("skip", out)
            p.orch("answer", "--choice", "skip", "--quote", "I vouch for it")
            model = registry(p)["models"]["fake:m1"]
            self.assertEqual((model["status"], model["version"], model["confirmed"]), ("usable", "fake 1.0.0", True))
            self.assertEqual(model["vouched"]["quote"], "I vouch for it")
            self.assertEqual(model["tested_at"], "then")            # nothing was tested
            self.assertNotIn("Models to test", p.orch())
            self.assertIn("not tested", p.must("machine.py", "report"))

    def test_a_never_tested_model_is_assumed_able_and_is_still_confirmed_by_the_user(self):
        with helpers.Project() as p:
            outdate(p, "fake:m1", status="untested", caps={}, tier="Small")
            p.orch()
            p.orch("answer", "--choice", "skip", "--quote", "trust me")
            model = registry(p)["models"]["fake:m1"]
            self.assertEqual({model["caps"][k] for k in ("read", "write", "run", "run_read")}, {"yes"})
            self.assertEqual(model["caps"]["web"], "untested")
            self.assertFalse(model["confirmed"])
            p.orch()
            self.assertEqual(p.pending()["id"], "confirm")

    def test_skipping_holds_for_the_topic_it_was_said_in_and_no_longer(self):
        with helpers.Project() as p:
            p.orch("new", "--topic", "2026-01-01-a")
            p.orch("host", "--name", "h", "--family", "hostfam")
            outdate(p, "fake:m1", status="stale", version="fake 0.9.0", confirm_quote="ok")
            p.orch()
            p.orch("answer", "--choice", "skip", "--quote", "only for this one")
            self.assertNotIn("Models to test", p.orch())
            self.assertEqual(registry(p)["models"]["fake:m1"]["status"], "usable")
            p.orch("new", "--topic", "2026-01-02-b")
            p.orch("host", "--name", "h", "--family", "hostfam")
            self.assertIn("Models to test", p.orch())
            model = registry(p)["models"]["fake:m1"]
            self.assertEqual((model["status"], model["version"], model["confirmed"]), ("stale", "fake 0.9.0", False))
            self.assertNotIn("vouched", model)

    def test_skipping_before_any_topic_goes_to_the_first_topic_only(self):
        with helpers.Project() as p:
            outdate(p, "fake:m1", status="untested", caps={}, tier="Small")
            p.orch()
            p.orch("answer", "--choice", "skip", "--quote", "trust me")
            p.orch("new", "--topic", "2026-01-01-a")
            p.orch("host", "--name", "h", "--family", "hostfam")
            self.assertNotIn("Models to test", p.orch())
            p.orch("new", "--topic", "2026-01-02-b")
            p.orch("host", "--name", "h", "--family", "hostfam")
            self.assertIn("Models to test", p.orch())
            self.assertEqual(registry(p)["models"]["fake:m1"]["status"], "untested")

    def test_refusing_the_test_names_the_skip_choice(self):
        with helpers.Project() as p:
            outdate(p, "fake:m1", status="stale")
            p.orch()
            out = p.orch("answer", "--choice", "no", "--quote", "no")
            self.assertIn("REFUSED", out)
            self.assertIn("skip", out)


class Intake(unittest.TestCase):
    def test_ready_machine_without_topic_asks_for_a_task_list(self):
        with helpers.Project() as p:
            out = p.orch()
            self.assertIn("BLOCK: DO", out)
            self.assertIn("orchestrate.py", out)
            self.assertIn(" host --name", p.orch("new", "--topic", "2026-01-01-x"))
            self.assertIn("tasks.json", p.orch("host", "--name", "test host", "--family", "hostfam"))

    def test_task_list_leads_to_who_then_split(self):
        with helpers.Project() as p:
            topic = p.task_list()
            out = p.orch()
            self.assertEqual(p.pending()["id"], "who")
            out += p.orch("answer", "--choice", "delegate", "--quote", "delegate everything")
            self.assertTrue(all(t.get("rows") for t in p.plan_json(topic)["tasks"]))
            self.assertNotIn("dta.py", out)
            self.assertNotIn("machine.py", out)

    def test_bad_task_list_is_a_do_block(self):
        with helpers.Project() as p:
            p.task_list("2026-01-01-test", {"id": "T1", "title": "x", "work": "code"})
            out = p.orch()
            self.assertIn("BLOCK: DO", out)
            self.assertIn("writes", out)
