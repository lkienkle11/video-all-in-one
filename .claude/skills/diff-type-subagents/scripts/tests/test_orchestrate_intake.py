import unittest

from . import helpers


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
            self.assertIn("Model vendors on this machine", out)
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
