import json
import unittest

from . import helpers
import graph
import machine


def t(tid, **fields):
    return {"id": tid, "title": tid, "work": "code", "writes": [], "reads": [], "produces": [], "consumes": [],
            "shared": [], "after": [], **fields}


def pairs(tasks):
    return [(e["task"], e["after"]) for e in graph.edges(tasks)]


class Weight(unittest.TestCase):
    def test_rules(self):
        self.assertEqual(graph.weight(t("a", writes=["x", "y"])), "Small")
        self.assertEqual(graph.weight(t("a", writes=["x", "y", "z"])), "Medium")
        self.assertEqual(graph.weight(t("a", writes=[str(i) for i in range(9)])), "Heavy")
        self.assertEqual(graph.weight(t("a", writes=["src/"])), "Medium")
        self.assertEqual(graph.weight(t("a", writes=["x"], sensitive=True)), "Heavy")
        self.assertEqual(graph.weight(t("a", writes=["x"], exact_steps=False)), "Medium")
        self.assertEqual(graph.weight(t("a", needs_design="no API yet")), "Very heavy")
        self.assertEqual(graph.weight(t("a", writes=["x"]), failures=2), "Very heavy")


class Effort(unittest.TestCase):
    def test_task_effort_is_carried_and_checked(self):
        self.assertEqual(graph.planned(t("a", work="research", effort="high"))["effort"], "high")
        self.assertNotIn("effort", graph.planned(t("a", work="research")))
        with self.assertRaises(graph.Refused):
            graph.planned(t("a", work="research", effort="turbo"))

    def test_final_review_effort_is_declared_and_checked(self):
        doc = {"tasks": [t("a", work="research")], "final_review_effort": "high"}
        self.assertEqual(graph.build_plan(doc, None, "base")["final_review_effort"], "high")
        with self.assertRaises(graph.Refused):
            graph.build_plan({**doc, "final_review_effort": "turbo"}, None, "base")


class ReviewSettings(unittest.TestCase):
    def doc(self, **top):
        task = {"id": "T1", "title": "t", "work": "code", "writes": ["a"]}
        return {"tasks": [task], **top}

    def reviews(self, plan):
        return [x["id"] for x in plan["tasks"] if x.get("work") == "review"]

    def old(self):
        plan = graph.build_plan(self.doc(), None, "base")
        plan["tasks"] += [{"id": "RT1", "work": "review", "reviews": "T1", "rows": [1]},
                          {"id": "CR", "work": "review", "reviews": "branch", "rows": [1]},
                          {"id": "RF", "work": "review", "reviews": "branch", "rows": [1], "depends_on": ["CR"]}]
        return plan

    def test_unchanged_reviews_are_kept(self):
        self.assertEqual(self.reviews(graph.build_plan(self.doc(), self.old(), "base")), ["RT1", "CR", "RF"])

    def test_a_changed_review_time_or_effort_is_assigned_again(self):
        for key, value in (("review_min", 15), ("review_effort", "xhigh")):
            doc = self.doc()
            doc["tasks"][0][key] = value
            self.assertEqual(self.reviews(graph.build_plan(doc, self.old(), "base")), ["CR", "RF"], key)

    def test_a_changed_final_review_is_assigned_again(self):
        for top in ({"final_review_min": 20}, {"final_review_model": "c:m"}):
            self.assertEqual(self.reviews(graph.build_plan(self.doc(**top), self.old(), "base")), ["RT1"], top)
        plan = graph.build_plan(self.doc(code_review_min=10), self.old(), "base")
        self.assertEqual(self.reviews(plan), ["RT1", "RF"])      # only the code review is assigned again

    def test_a_changed_task_effort_drops_its_rows(self):
        old = self.old()
        old["tasks"][0]["rows"] = [1]
        doc = self.doc()
        doc["tasks"][0]["effort"] = "low"
        self.assertNotIn("rows", graph.build_plan(doc, old, "base")["tasks"][0])

    def test_a_task_effort_reaches_the_first_model_only(self):
        import steps
        info, policy = steps.machine.model_info, steps.machine.policy
        steps.machine.model_info = lambda key: {"efforts": ["low", "medium", "high", "xhigh"]}
        steps.machine.policy = lambda: {"banned_efforts": []}
        try:
            pool = [{"key": k, "family": k.split(":")[0], "rank": (0, 0, 0)} for k in ("a:one", "a:two", "b:one")]
            task = {"effort": "xhigh"}
            steps.set_chain(task, pool[0], pool, "Medium")
        finally:
            steps.machine.model_info, steps.machine.policy = info, policy
        self.assertEqual([r["effort"] for r in task["rows"]], ["xhigh", "medium", "medium"])

    def test_minutes_are_checked(self):
        for top in ({"final_review_min": 90}, {"code_review_min": "10"}, {"final_review_model": 3}):
            with self.assertRaises(graph.Refused, msg=top):
                graph.build_plan(self.doc(**top), None, "base")
        doc = self.doc()
        doc["tasks"][0]["review_min"] = 2
        with self.assertRaises(graph.Refused):
            graph.build_plan(doc, None, "base")

    def test_split_adds_code_review_before_the_final_review(self):
        import steps
        base = {"tasks": [{"id": "T1", "title": "t", "work": "code", "weight": "Heavy", "allowed_paths": ["a"],
                           "review_min": 15, "by": "self", "rows": []}],
                "code_review_min": 10, "final_review_min": 20, "final_review_effort": "high"}
        plan = json.loads(json.dumps(base))
        made = {r["id"]: r for r in steps.wanted_reviews(plan, plan["tasks"])}
        self.assertEqual(list(made), ["RT1", "CR", "RF"])
        self.assertEqual((made["RT1"]["estimate_min"], made["CR"]["estimate_min"], made["RF"]["estimate_min"]),
                         (15, 10, 20))
        self.assertEqual(made["RF"]["depends_on"], ["CR"])


    def test_dropped_reviews_are_reported_missing(self):
        import steps
        doc = self.doc(final_review_min=20)
        plan = graph.build_plan(doc, self.old(), "base")
        self.assertEqual([r["id"] for r in steps.missing_reviews(plan)], ["CR", "RF"])


    def test_a_task_assigned_again_drops_the_reviews_of_the_whole_change(self):
        doc = self.doc()
        doc["tasks"][0]["writes"] = ["b"]
        self.assertEqual(self.reviews(graph.build_plan(doc, self.old(), "base")), [])


class Edges(unittest.TestCase):
    def test_independent_files_have_no_edge(self):
        self.assertEqual(pairs([t("a", writes=["x"]), t("b", writes=["y"])]), [])

    def test_directory_overlap_orders_the_pair(self):
        self.assertEqual(pairs([t("a", writes=["src/"]), t("b", writes=["src/m.py"])]), [("b", "a")])

    def test_mutual_reads_give_one_edge(self):
        found = pairs([t("a", writes=["x"], reads=["y"]), t("b", writes=["y"], reads=["x"])])
        self.assertEqual(found, [("b", "a")])

    def test_producer_first_even_when_listed_later(self):
        found = pairs([t("a", consumes=["api"]), t("b", produces=[{"name": "api", "fixed": False}])])
        self.assertEqual(found, [("a", "b")])

    def test_file_edge_follows_a_hard_order_instead_of_making_a_cycle(self):
        found = pairs([t("a", writes=["x"], consumes=["api"]),
                       t("b", writes=["x"], produces=[{"name": "api", "fixed": False}])])
        self.assertEqual(found, [("a", "b")])

    def test_fixed_product_does_not_order(self):
        self.assertEqual(pairs([t("a", writes=["a"], produces=[{"name": "api", "fixed": True}]),
                                t("b", writes=["b"], consumes=["api"])]), [])

    def test_shared_resource_says_why(self):
        found = graph.edges([t("a", shared=["prod db"]), t("b", shared=["prod db"])])
        self.assertIn("prod db", found[0]["why"])

    def test_after_needs_a_reason_and_a_cycle_is_refused(self):
        with self.assertRaises(machine.Refused):
            graph.edges([t("a"), t("b", after=[{"task": "a", "reason": ""}])])
        with self.assertRaises(machine.Refused):
            graph.edges([t("a", after=[{"task": "b", "reason": "r"}]), t("b", after=[{"task": "a", "reason": "r"}])])


class Build(unittest.TestCase):
    def test_plan_shape(self):
        plan = graph.build_plan({"tasks": [t("a", writes=["x"]), t("b", writes=["x"])]}, None, "/tmp")
        a, b = plan["tasks"]
        self.assertEqual((a["allowed_paths"], a["weight"], a["estimate_min"]), (["x"], "Small", 10))
        self.assertEqual(b["depends_on"], ["a"])
        self.assertIn("x", plan["edges"][0]["why"])

    def test_rows_of_an_unchanged_task_are_kept(self):
        doc = {"tasks": [t("a", writes=["x"])]}
        old = graph.build_plan(doc, None, "/tmp")
        old["tasks"][0]["rows"] = [{"cli": "c", "model": "m", "effort": "-"}]
        old["strategy"], old["strategy_quote"] = "sequential", "A"
        new = graph.build_plan(doc, old, "/tmp")
        self.assertEqual(new["tasks"][0]["rows"], old["tasks"][0]["rows"])
        self.assertEqual(new["strategy"], "sequential")
        changed = graph.build_plan({"tasks": [t("a", writes=["y"])]}, old, "/tmp")
        self.assertNotIn("rows", changed["tasks"][0])

    def test_over_65_is_refused_with_split_advice(self):
        with self.assertRaisesRegex(machine.Refused, "split"):
            graph.build_plan({"tasks": [t("a", writes=["x"], estimate_min=66)]}, None, "/tmp")

    def test_a_writing_task_without_files_is_refused(self):
        with self.assertRaisesRegex(machine.Refused, "writes"):
            graph.build_plan({"tasks": [t("a")]}, None, "/tmp")


class Carried(unittest.TestCase):
    def test_skill_delivery_in_the_task_list_reaches_the_plan(self):
        import graph
        plan = graph.build_plan({"tasks": [{"id": "T1", "title": "t", "work": "research"}],
                                 "skill_resolution": [{"name": "s"}], "delivery": [{"skill": "s"}],
                                 "setup_command": "make deps"}, None, "/tmp")
        self.assertEqual((plan["skill_resolution"], plan["setup_command"]), ([{"name": "s"}], "make deps"))
