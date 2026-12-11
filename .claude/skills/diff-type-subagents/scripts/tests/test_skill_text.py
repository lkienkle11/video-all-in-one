import json
import unittest

from . import helpers
import dta
import graph

SKILL = helpers.SCRIPTS.parent


class Text(unittest.TestCase):
    def test_skill_names_only_the_orchestrator(self):
        text = (SKILL / "SKILL.md").read_text()
        self.assertNotRegex(text, r"\bdta\.py [a-z]")
        self.assertNotRegex(text, r"\bmachine\.py [a-z]")
        self.assertLess(len(text.splitlines()), 70)

    def test_no_text_sends_the_agent_to_a_guarded_command(self):
        guarded = "|".join(sorted(dta.GUARDED | dta.machine.GUARDED))
        for f in SKILL.rglob("*.md"):
            self.assertNotRegex(f.read_text(), rf"\b(dta\.py|machine\.py|M) ({guarded})\b", f.name)

    def test_no_text_mentions_max_minutes(self):
        for f in SKILL.rglob("*.md"):
            self.assertNotRegex(f.read_text(), r"Est / Max|time_limit_min|Past Max", f.name)

    def test_references_that_are_linked_exist(self):
        dta.covered_files(SKILL)          # raises on a missing file
        for f in (SKILL / "references").glob("*.md"):
            for name in __import__("re").findall(r"\]\(([^)#:]+\.(?:md|json))\)", f.read_text()):
                self.assertTrue((f.parent / name).exists(), f"{f.name} links {name}")

    def test_tasks_template_builds_a_plan(self):
        graph.build_plan(json.loads((SKILL / "references/templates/tasks.json").read_text()), None, "/tmp")
