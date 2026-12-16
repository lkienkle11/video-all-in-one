"""How A to D split the tasks, and the split the chatting agent may give instead of the script."""
import json
import unittest

from . import helpers
import dta
import graph
from machine import Refused


def task(tid, paths, after=(), **extra):
    return {"id": tid, "title": tid, "work": "code", "kind": "write", "writes": True, "allowed_paths": list(paths),
            "depends_on": list(after), "estimate_min": 10, "rows": [{"cli": "c" + tid, "model": "m"}], **extra}


def review(tid, target):
    return {"id": tid, "work": "review", "kind": "review", "writes": False, "reviews": target, "estimate_min": 5,
            "depends_on": [target], "rows": [{"cli": "r" + tid, "model": "m"}]}


def plan(*tasks, **extra):
    return {"base": "/x", "tasks": list(tasks), "parallel_limit": 3, **extra}


def ids(rounds):
    return [sorted(t["id"] for t in r) for r in rounds]


class Waves(unittest.TestCase):
    def test_parallel_runs_writers_of_separate_files_together(self):
        p = plan(task("A", ["a/"]), task("B", ["b/"]), task("C", ["a/x"], soft_after=["A"]))
        self.assertEqual(ids(dta.waves(p, "parallel")), [["A", "B"], ["C"]])

    def test_worktree_runs_two_writers_of_one_group(self):
        p = plan(task("R", ["r"]), *[task(n, [n], after=["R"]) for n in "ABC"])
        self.assertEqual(ids(dta.waves(p, "worktree")), [["R"], ["A", "B"], ["C"]])
        self.assertEqual(ids(dta.waves(p, "worktree-parallel")), [["R"], ["A", "B", "C"]])

    def test_the_longest_chain_goes_first(self):
        p = plan(task("A", ["a"]), task("B", ["b"]), task("C", ["c"]), task("D", ["d"], after=["C"]),
                 parallel_limit=2)
        self.assertEqual(ids(dta.waves(p, "worktree-parallel"))[0], ["A", "C"])
        self.assertEqual(ids(dta.waves(p, "sequential"))[0], ["A"])


class AppendOnly(unittest.TestCase):
    def test_a_shared_append_only_file_orders_nothing(self):
        doc = {"tasks": [{"id": n, "title": n, "work": "code", "writes": [n, "i18n/"]} for n in ("T1", "T2")],
               "append_only": ["i18n/"]}
        made = {t["id"]: t for t in graph.build_plan(doc, None, "base")["tasks"]}
        self.assertEqual((made["T2"]["depends_on"], made["T2"]["soft_after"]), ([], ["T1"]))

    def test_without_it_the_file_still_orders(self):
        doc = {"tasks": [{"id": n, "title": n, "work": "code", "writes": [n, "i18n/"]} for n in ("T1", "T2")]}
        made = {t["id"]: t for t in graph.build_plan(doc, None, "base")["tasks"]}
        self.assertEqual((made["T2"]["depends_on"], made["T2"]["file_after"]), (["T1"], ["T1"]))


class AgentSplit(unittest.TestCase):
    def setUp(self):
        self.plan = plan(task("A", ["a/"]), task("B", ["a/x"], after=["A"], file_after=["A"]),
                         task("C", ["c"], after=["A"]), review("RA", "A"), review("RB", "B"), review("RF", "branch"))
        self.good = {"A": [["A"], ["B"], ["C"]], "B": [["A"], ["B", "C"]], "C": [["A"], ["B", "C"]],
                     "D": [["A"], ["B", "C"]]}

    def test_the_rounds_given_are_followed_with_their_reviews(self):
        dta.check_schedule(self.plan, self.good)
        got = ids(dta.waves({**self.plan, "schedule": self.good}, "worktree-parallel"))
        self.assertEqual(got, [["A"], ["RA"], ["B", "C"], ["RB"], ["RF"]])

    def test_a_file_link_may_be_dropped_only_with_worktrees(self):
        together = [["A", "B"], ["C"]]
        dta.check_schedule(self.plan, {**self.good, "D": together})
        for letter in "AB":
            with self.assertRaises(Refused, msg=letter):
                dta.check_schedule(self.plan, {**self.good, letter: together})

    def test_wrong_splits_are_refused(self):
        for bad in ({**self.good, "A": [["A"], ["B"]]},                 # C is missing
                    {**self.good, "D": [["C"], ["A"], ["B"]]},          # C uses what A makes
                    {**self.good, "A": [["A"], ["B", "C"]]},            # sequential takes one
                    {k: v for k, v in self.good.items() if k != "D"}):
            with self.assertRaises(Refused):
                dta.check_schedule(self.plan, bad)


class FollowRounds(unittest.TestCase):
    """A dropped file link must not drop the order two other tasks only had through it."""

    def raw(self):
        stored = [task("A", ["i"]), task("B", ["i", "b"], after=["A"], file_after=["A"]),
                  task("C", ["i", "b"], after=["B"])]
        return {"tasks": [{k: v for k, v in t.items() if k not in ("writes", "kind")} for t in stored]}

    def links(self, raw):
        return {t["id"]: (sorted(t["depends_on"]), sorted(t.get("soft_after", []))) for t in raw["tasks"]}

    def test_the_order_of_the_rounds_replaces_the_broken_chain(self):
        raw = self.raw()
        dta.follow_rounds(raw, [["A", "B"], ["C"]])
        self.assertEqual(self.links(raw), {"A": ([], []), "B": ([], ["A"]), "C": (["A", "B"], [])})

    def test_another_choice_starts_from_the_declared_links_again(self):
        raw = self.raw()
        dta.follow_rounds(raw, [["A", "B"], ["C"]])
        dta.follow_rounds(raw, None)
        self.assertEqual(self.links(raw), {"A": ([], []), "B": (["A"], []), "C": (["B"], [])})


class Asked(unittest.TestCase):
    def start(self, p):
        topic = p.task_list("2026-01-01-test", {"id": "T1", "title": "one", "work": "code", "writes": ["src/a.txt"]},
                            {"id": "T2", "title": "two", "work": "code", "writes": ["src/b.txt"]})
        p.orch()
        return topic, p.orch("answer", "--choice", "delegate", "--quote", "delegate")

    def test_the_user_says_who_splits_before_the_letters(self):
        with helpers.Project() as p:
            _, out = self.start(p)
            self.assertEqual(p.pending()["id"], "splitter")
            self.assertIn("AskUserQuestion", out)
            p.orch("answer", "--choice", "script", "--quote", "script")
            self.assertEqual(p.pending()["id"], "strategy")

    def test_the_agent_splits_and_the_script_shows_it(self):
        with helpers.Project() as p:
            topic, _ = self.start(p)
            out = p.orch("answer", "--choice", "agent", "--quote", "you split it")
            self.assertIn("BLOCK: DO", out)
            self.assertIn("schedule.json", out)
            rounds = [["T2"], ["T1"]]
            (topic / "schedule.json").write_text(json.dumps({k: rounds for k in "ABCD"}))
            out = p.orch()
            self.assertEqual(p.pending()["id"], "strategy")
            self.assertIn("T2 → RT2 → T1", out)
