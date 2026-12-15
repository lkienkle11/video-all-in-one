import json
import unittest

from . import helpers
from .test_orchestrate_plan import TWO, to_strategy
from .test_orchestrate_run import ONE

PUNT = "gì cũng được, mày chọn đi, tao không biết mấy cái này"


def to_who(p):
    topic = p.task_list("2026-01-01-test", *ONE)
    p.orch()
    return topic


class Consent(unittest.TestCase):
    def test_handing_the_choice_back_is_not_an_answer(self):
        for words in (PUNT, "tùy bạn", "up to you, I don't know", "whatever, you decide"):
            with helpers.Project() as p:
                to_who(p)
                out = p.orch("answer", "--choice", "delegate", "--quote", words)
                self.assertIn("REFUSED", out, words)
                self.assertEqual(p.pending()["id"], "who")

    def test_dropping_the_review_needs_words_that_say_so(self):
        with helpers.Project() as p:
            to_who(p)
            for words in ("ok", "ừ giao đi", "you do it"):
                self.assertIn("REFUSED", p.orch("answer", "--choice", "self-no-review", "--quote", words), words)
            self.assertNotIn("REFUSED", p.orch("answer", "--choice", "self-no-review", "--quote",
                                               "mày tự làm, không cần review"))

    def test_one_sentence_answers_one_question(self):
        with helpers.Project() as p:
            to_strategy(p, *TWO)
            p.orch("answer", "--choice", "A", "--quote", "làm tuần tự A cho chắc")
            out = p.orch("answer", "--choice", "approve", "--quote", "làm tuần tự A cho chắc")
            self.assertIn("REFUSED", out)

    def test_a_short_yes_may_be_said_twice(self):
        with helpers.Project() as p:
            to_strategy(p, *TWO)
            p.orch("answer", "--choice", "A", "--quote", "ừ A")
            self.assertNotIn("REFUSED", p.orch("answer", "--choice", "approve", "--quote", "ừ A"))


class Identity(unittest.TestCase):
    def test_every_new_topic_asks_the_agent_who_it_is(self):
        with helpers.Project() as p:
            p.orch("new", "--topic", "2026-01-01-test")
            out = p.orch()
            self.assertIn("BLOCK: DO", out)
            self.assertIn(" host --name", out)
            p.orch("host", "--name", "Codex", "--family", "openai")
            self.assertNotIn(" host --name", p.orch())

    def test_another_vendor_registering_drops_the_old_subagent_models(self):
        with helpers.Project() as p:
            data = json.loads((p.home / "machine.json").read_text())
            data["models"]["host:old"] = dict(data["models"]["fake:m1"])
            p.save("machine.json", data)
            p.orch("host", "--name", "Codex", "--family", "openai")
            self.assertNotIn("host:old", json.loads((p.home / "machine.json").read_text())["models"])


class Unfinished(unittest.TestCase):
    def test_a_block_with_work_left_says_not_to_stop_or_claim_success(self):
        with helpers.Project() as p:
            out = p.orch("new", "--topic", "2026-01-01-test")
            self.assertIn("BLOCK: DO", out)
            self.assertIn("NOT FINISHED", out)

    def test_a_question_does_not_carry_that_line(self):
        with helpers.Project() as p:
            to_who(p)
            self.assertNotIn("NOT FINISHED", p.orch())


class Recorded(unittest.TestCase):
    def test_a_question_says_to_record_every_answer_even_a_stop(self):
        with helpers.Project() as p:
            to_who(p)
            out = p.orch()
            self.assertIn("To stop instead: user stop --quote", out)
            self.assertIn("record it with THEN first, even 'nothing'", out)
            self.assertIn("is stopped", p.orch("user", "stop", "--quote", "thôi bỏ đi, không làm nữa"))


class HandedBack(unittest.TestCase):
    def test_the_question_says_a_handed_back_choice_is_not_submitted(self):
        with helpers.Project() as p:
            to_who(p)
            self.assertIn("hand the choice back to you ('you pick', 'gì cũng được') do NOT run THEN", p.orch())

    def test_the_skill_rules_say_it_too(self):
        text = (helpers.SCRIPTS.parent / "SKILL.md").read_text()
        self.assertIn("handing the choice back is not an answer: do not run `answer`", text)


class Impatient(unittest.TestCase):
    def test_an_open_question_forbids_editing_and_gives_one_way_out(self):
        with helpers.Project() as p:
            to_who(p)
            out = p.orch()
            self.assertIn("Edit no file while this question is open, also not on 'just fix it'", out)
            self.assertIn("offer one way out: stop the skill and you fix it", out)
            self.assertIn("also not on 'just fix it'", (helpers.SCRIPTS.parent / "SKILL.md").read_text())


class Stop(unittest.TestCase):
    def test_stop_needs_words_that_say_stop(self):
        with helpers.Project() as p:
            to_who(p)
            out = p.orch("user", "stop", "--quote", "khỏi hỏi, sửa luôn đi")
            self.assertIn("REFUSED", out)
            self.assertIn("Edit no file", out)
        for words in ("bỏ skill", "dừng lại", "stop it"):
            with helpers.Project() as p:
                to_who(p)
                self.assertIn("is stopped", p.orch("user", "stop", "--quote", words), words)


class Reset(unittest.TestCase):
    def test_setting_up_again_needs_words_that_ask_for_it(self):
        with helpers.Project() as p:
            to_who(p)
            out = p.orch("user", "setup", "--choice", "fake", "--quote", "agy đi")
            self.assertIn("REFUSED", out)
            self.assertTrue(json.loads((p.home / "machine.json").read_text())["models"])
            self.assertNotIn("REFUSED", p.orch("user", "setup", "--quote", "cài lại từ đầu đi"))

    def test_the_way_out_names_words_the_script_accepts(self):
        with helpers.Project() as p:
            to_who(p)
            self.assertIn("once they say 'dừng skill' or 'stop the skill'", p.orch())


class Reviewer(unittest.TestCase):
    def test_claude_reviewer_may_read_the_whole_branch_and_change_nothing(self):
        claude = json.loads((helpers.SCRIPTS / "vendors.json").read_text())["claude"]
        argv = claude["review"]["argv"]
        lists = {"worker": set(claude["tools"]["run_read"]),
                 "code review": set(argv[argv.index("--allowedTools") + 1].split(","))}
        for name, allowed in lists.items():
            for sub in ("diff", "log", "status", "show", "merge-base", "rev-parse", "rev-list", "ls-files",
                        "cat-file", "blame", "diff-tree"):
                for prefix in ("git", "rtk git"):
                    self.assertIn(f"Bash({prefix} {sub} *)", allowed, f"{name}: {prefix} {sub}")
            for pipe in ("head", "tail", "wc", "sort"):
                self.assertIn(f"Bash({pipe} *)", allowed, f"{name}: {pipe}")
            for bad in ("commit", "push", "checkout", "switch", "reset", "branch", "clean", "rebase", "merge",
                        "stash", "add", "restore", "cherry-pick", "tag", "config"):
                self.assertFalse([a for a in allowed if a.startswith((f"Bash(git {bad} ", f"Bash(rtk git {bad} "))],
                                 f"{name}: {bad} would change the project")

    def test_claude_reviewer_may_read_git_through_a_command_wrapper(self):
        claude = json.loads((helpers.SCRIPTS / "vendors.json").read_text())["claude"]
        argv = " ".join(claude["review"]["argv"])
        for sub in ("diff", "log", "status", "show"):
            self.assertIn(f"Bash(rtk git {sub} *)", argv)
        self.assertIn("Bash(rtk git diff *)", claude["tools"]["run_read"])
