"""Plays the agent against the orchestrator with fake workers."""
import json
import re

ANSWERS = {"who": "delegate", "approve": "approve", "continue": "continue", "merge": "merge", "cleanup": "clean",
           "delete": "clean", "next": "nothing", "publish": "keep"}


def briefs(topic, plan):
    for task in plan["tasks"]:
        folder = topic / task["id"]
        folder.mkdir(exist_ok=True)
        lines = [f"FAKE: write {p}" for p in task.get("allowed_paths", [])] or ["FAKE: print no findings"]
        (folder / "brief.md").write_text("\n".join(lines) + "\n")


def drive(p, topic, mode="2", stop_at=None, steps=60):
    answers = {**ANSWERS, "mode": mode, "strategy": "A", "splitter": "script"}
    seen = []
    for _ in range(steps):
        out = p.orch()
        seen.append(out)
        kind = out.split("\n", 1)[0].removeprefix("BLOCK: ")
        if kind == "ASK":
            qid = p.pending()["id"]
            if qid == stop_at:
                return seen
            choice = "0.2.0" if qid == "version" else answers[qid]
            said = p.orch("answer", "--choice", choice, "--quote", f"{choice} please")
            if "REFUSED" in said:
                raise AssertionError(said)
        elif kind == "BACKGROUND":
            task = re.search(r" run --topic \S+ --task (\S+)", out).group(1)
            p.orch("run", "--topic", topic, "--task", task)
        elif kind == "DO":
            if " final-review --topic" in out:
                p.orch("final-review", "--topic", topic, "--note", "findings checked")
            elif "brief.md" in out and " review --topic" not in out:
                briefs(topic, p.plan_json(topic))
            elif " review --topic" in out:
                task = re.search(r" review --topic \S+ --task (\S+)", out).group(1)
                p.orch("review", "--topic", topic, "--task", task, "--result", "passed", "--note", "ok")
            elif " commit --topic" in out:
                task = re.search(r" commit --topic \S+ --task (\S+)", out).group(1)
                p.orch("commit", "--topic", topic, "--task", task, "--message", f"feat: {task}")
            elif "propose-version" in out:
                p.orch("propose-version", "--topic", topic, "--version", "0.2.0", "--evidence", "one feature")
            elif " released --topic" in out:
                p.orch("released", "--topic", topic)
            else:
                raise AssertionError("unexpected DO:\n" + out)
        elif kind == "DONE":
            return seen
        else:
            raise AssertionError(out)
    raise AssertionError("did not finish:\n" + seen[-1])
