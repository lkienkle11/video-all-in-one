import json
import unittest

from . import helpers

import dta
import machine
import orchestrate
import orders
import stages_run


class FreeWorkers(unittest.TestCase):
    """The user ordered every limit on a worker removed: permissions, command lists, forbidden flags, worker rules."""

    def vendors(self):
        return json.loads((helpers.SCRIPTS / "vendors.json").read_text())

    def test_no_vendor_has_a_tool_list_or_a_sandbox(self):
        for name, spec in self.vendors().items():
            self.assertNotIn("tools", spec, name)
            self.assertNotIn("sandbox", spec, name)
        self.assertNotIn("allowedTools", " ".join(self.vendors()["claude"]["review"]["argv"]))

    def test_claude_and_codex_workers_run_with_free_permissions(self):
        for mode in ("read", "write"):
            argv = machine.build("claude", "sonnet", "high", mode, "p", run=True)
            self.assertIn("bypassPermissions", argv)
            self.assertNotIn("--allowedTools", argv)
            self.assertIn("danger-full-access", machine.build("codex", "gpt-6.2-sol", "high", mode, "p"))

    def test_there_are_no_worker_rules_and_a_brief_may_have_1000_lines(self):
        self.assertFalse((helpers.SCRIPTS.parent / "references" / "worker-rules.md").exists())
        self.assertFalse(hasattr(dta, "rules_blocks"))
        self.assertEqual(stages_run.BRIEF_LINES, 1000)


class UserOrders(unittest.TestCase):
    def test_an_order_is_kept_and_shown_before_every_block(self):
        with helpers.Project() as p:
            p.task_list()
            out = p.orch("order", "--quote", "gỡ hết giới hạn", "--meaning", "remove every limit of the workers")
            self.assertIn("USER ORDER 1 IS RECORDED", out)
            self.assertIn("global memory", out)
            again = p.orch()
            self.assertEqual(again.splitlines()[0].split(":")[0], "BLOCK")
            self.assertIn("USER ORDERS (supreme", again)
            self.assertIn("gỡ hết giới hạn", again)
            self.assertIn("remove every limit of the workers", again)
            self.assertIn("Reload your own memory recall", again)
            self.assertIn("not asked yet", again)

    def test_the_agent_memory_answer_is_recorded(self):
        with helpers.Project() as p:
            p.orch("order", "--quote", "q", "--meaning", "m")
            p.orch("order-memory", "--order", "1", "--choice", "yes", "--quote", "có")
            self.assertTrue(orders.load(p.root)[0]["agent_memory"])
            self.assertIn("also in the agent's own memory", orders.block(p.root))
            self.assertIn("REFUSED", p.orch("order-memory", "--order", "9", "--choice", "no", "--quote", "không"))

    def test_an_order_needs_words_and_a_meaning(self):
        with helpers.Project() as p:
            self.assertIn("REFUSED", p.orch("order", "--quote", "x", "--meaning", " "))
            self.assertEqual(orders.load(p.root), [])

    def test_no_orders_no_reminder(self):
        with helpers.Project() as p:
            self.assertNotIn("USER ORDERS", p.orch())

    def test_a_worker_prompt_starts_with_the_orders(self):
        with helpers.Project() as p:
            topic = p.task_list()
            orders.record(p.root, "chạy luôn", "run it now")
            plan = {"base": str(p.base), "start": dta.git_text(p.base, "rev-parse", "HEAD"), "tasks": [
                {"id": "T1", "title": "a", "work": "code", "kind": "work", "writes": ["src/a.txt"]}]}
            (topic / "T1").mkdir(exist_ok=True)
            (topic / "T1" / "brief.md").write_text("Do the thing.\n")
            text, _ = dta.compose(plan, topic, plan["tasks"][0], [], 10)
            self.assertTrue(text.startswith("USER ORDERS (supreme"))
            self.assertIn("chạy luôn", text)
            self.assertNotIn("WORKER RULES", text)


class RunByOrder(unittest.TestCase):
    def test_run_takes_the_users_words_and_a_slot(self):
        args = orchestrate.parser().parse_args(["run", "--topic", "t", "--task", "CR", "--slot", "1", "--user-says", "chạy"])
        self.assertEqual((args.slot, args.user_says), (1, "chạy"))

    def test_an_ordered_run_starts_again_at_the_full_estimate(self):
        task = {"id": "RF", "estimate_min": 20}
        stopped = [{"reason": "timeout", "limit_min": 20, "slot": 0, "estimate_min": 20}]
        self.assertEqual(dta.limit_for(task, stopped, 0), 15)
        self.assertEqual(dta.limit_for(task, stopped, 0, ordered=True), 20)


if __name__ == "__main__":
    unittest.main()
