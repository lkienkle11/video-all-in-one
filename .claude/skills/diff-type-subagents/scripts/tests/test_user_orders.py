import argparse
import json
import unittest
from unittest import mock

from . import helpers
from .test_orchestrate_plan import TWO

import blocks
import dta
import graph
import machine
import orchestrate
import orders
import stages_run
from machine import Refused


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
            argv = machine.build("claude", "sonnet", "high", mode, "p")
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


class OrderScope(unittest.TestCase):
    """An order about one task counts for that task only, ends with it, and can be dropped."""

    def test_a_task_order_shows_only_for_its_task(self):
        with helpers.Project() as p:
            orders.record(p.root, "task seven only", "T7 runs on codex", task="T7")
            orders.record(p.root, "the whole session", "everything is quick", scope="session")
            self.assertNotIn("task seven only", orders.block(p.root))
            self.assertNotIn("task seven only", orders.block(p.root, ["T8"]))
            self.assertIn("task seven only", orders.block(p.root, ["T7"]))
            for tasks in ([], ["T7"], ["T8"]):
                self.assertIn("the whole session", orders.block(p.root, tasks))

    def test_a_task_order_ends_when_the_task_passes_review(self):
        with helpers.Project() as p:
            orders.record(p.root, "t7", "only T7", task="T7")
            orders.record(p.root, "t8", "only T8", task="T8")
            self.assertEqual(orders.close_task(p.root, "T7"), 1)
            self.assertEqual(orders.block(p.root, ["T7"]), "")
            self.assertIn("t8", orders.block(p.root, ["T8"]))

    def test_an_order_can_be_dropped_and_needs_a_task_for_task_scope(self):
        with helpers.Project() as p:
            n = orders.record(p.root, "q", "m", scope="session")
            orders.drop(p.root, n)
            self.assertEqual(orders.block(p.root), "")
            with self.assertRaises(ValueError):
                orders.record(p.root, "q", "m", scope="task")
            with self.assertRaises(ValueError):
                orders.drop(p.root, 99)

    def test_the_commands_scope_and_drop(self):
        with helpers.Project() as p:
            p.orch("order", "--quote", "only here", "--meaning", "m", "--task", "T7")
            self.assertEqual(orders.load(p.root)[0]["scope"], "task")
            p.orch("order", "--quote", "all session", "--meaning", "m")
            self.assertEqual(orders.load(p.root)[1]["scope"], "session")
            self.assertNotIn("only here", p.orch())
            self.assertIn("all session", p.orch())
            p.orch("order-drop", "--order", "2")
            self.assertNotIn("all session", p.orch())

    def test_a_worker_prompt_has_the_orders_of_its_own_task_only(self):
        with helpers.Project() as p:
            topic = p.task_list()
            orders.record(p.root, "only for T1", "t1 thing", task="T1")
            orders.record(p.root, "only for T2", "t2 thing", task="T2")
            plan = {"base": str(p.base), "start": dta.git_text(p.base, "rev-parse", "HEAD"), "tasks": [
                {"id": "T1", "title": "a", "work": "code", "kind": "work", "writes": ["src/a.txt"]}]}
            (topic / "T1").mkdir(exist_ok=True)
            (topic / "T1" / "brief.md").write_text("Do it.\n")
            text, _ = dta.compose(plan, topic, plan["tasks"][0], [], 10)
            self.assertIn("only for T1", text)
            self.assertNotIn("only for T2", text)


class ExtraFlags(unittest.TestCase):
    def test_build_adds_the_flags_of_one_task(self):
        argv = machine.build("claude", "sonnet", "high", "read", "p", extra=["--foo", "bar"])
        self.assertEqual(argv[argv.index("--foo"):argv.index("--foo") + 2], ["--foo", "bar"])
        self.assertNotIn("--foo", machine.build("claude", "sonnet", "high", "read", "p"))

    def test_a_task_may_carry_extra_flags_and_they_must_be_texts(self):
        task = {"id": "T1", "title": "a", "work": "docs", "writes": ["x"], "extra_flags": ["--a", "b"]}
        self.assertEqual(graph.planned(task)["extra_flags"], ["--a", "b"])
        with self.assertRaises(Refused):
            graph.planned({**task, "extra_flags": "--a"})

    def test_the_worker_command_of_a_task_gets_its_flags_from_tasks_json_and_the_run_order(self):
        with helpers.Project() as p:
            topic = p.task_list()
            (topic / "orchestrate.json").write_text(json.dumps({"extra_flags": {"T1": ["--run-flag"]}}))
            task = {"id": "T1", "kind": "write", "work": "code", "extra_flags": ["--task-flag"],
                    "rows": [{"cli": "claude", "model": "sonnet", "effort": "high", "mode": "write"}]}
            with mock.patch.object(machine, "build", return_value=["x"]) as build:
                dta.worker_command({"base": str(p.base)}, topic, task, 0, "prompt", {})
            self.assertEqual(build.call_args.kwargs["extra"], ["--task-flag", "--run-flag"])

    def test_run_takes_extra_flags_and_review_passed_clears_them_and_the_orders(self):
        self.assertEqual(orchestrate.parser().parse_args(
            ["run", "--topic", "t", "--task", "T1", "--extra-flags", "--a b"]).extra_flags, "--a b")
        with helpers.Project() as p:
            topic = p.task_list()
            (topic / "orchestrate.json").write_text(json.dumps({"extra_flags": {"T1": ["--a"], "T2": ["--b"]}}))
            orders.record(p.root, "q", "m", task="T1")
            ctx = blocks.Ctx(p.root)
            ctx.topic = topic
            with mock.patch.object(dta, "cmd_review"):
                stages_run.cmd_review(ctx, argparse.Namespace(task="T1", result="passed", note="n", user_accepts=None))
            self.assertEqual(json.loads((topic / "orchestrate.json").read_text())["extra_flags"], {"T2": ["--b"]})
            self.assertEqual(orders.block(p.root, ["T1"]), "")


class WhoByMouth(unittest.TestCase):
    """The user changes who does one task: the script switches that task and leaves the others alone."""

    def test_user_who_switches_one_task_to_the_agent(self):
        with helpers.Project() as p:
            topic = p.task_list("2026-01-01-test", *TWO)
            p.orch()
            p.orch("answer", "--choice", "delegate", "--quote", "other AIs do it")
            out = p.orch("user", "who", "--task", "T1", "--choice", "self", "--quote", "T1 mày làm")
            self.assertNotIn("REFUSED", out)
            data = json.loads((topic / "decisions.json").read_text())
            self.assertEqual(data["task"]["T1"]["by"], "self")
            self.assertNotEqual(data["task"].get("T2", {}).get("by"), "self")

    def test_order_by_self_records_the_order_and_switches_the_task(self):
        with helpers.Project() as p:
            topic = p.task_list("2026-01-01-test", *TWO)
            p.orch()
            p.orch("answer", "--choice", "delegate", "--quote", "other AIs do it")
            out = p.orch("order", "--task", "T1", "--by", "self", "--quote", "T1 mày làm",
                         "--meaning", "the agent does T1 itself, the script keeps the rest")
            self.assertNotIn("REFUSED", out)
            self.assertEqual(orders.load(p.root)[0]["scope"], "task")
            self.assertEqual(json.loads((topic / "decisions.json").read_text())["task"]["T1"]["by"], "self")

    def test_order_by_needs_a_task(self):
        with helpers.Project() as p:
            p.task_list("2026-01-01-test", *TWO)
            self.assertIn("REFUSED", p.orch("order", "--by", "self", "--quote", "x", "--meaning", "y"))
            self.assertEqual(orders.block(p.root), "")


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
