"""Stages before the plan: the chatting agent, vendors and models, the task list, who does it."""
import shlex

import blocks
import dta
import graph
import machine
import steps
import store
from blocks import Block, ask, call
from machine import Refused

PROBE = {"quote": None, "only": None, "retest": False, "timeout": 180, "web_url": None, "web_question": None,
         "web_expect": None}


def current_topic(root):
    """The newest topic that is not finished or closed, or None."""
    for topic in reversed(dta.topics(root) if root.is_dir() else []):
        topic = topic.resolve()
        if store.topic_state(topic).get("closed"):
            continue
        if (topic / "tasks.json").exists() or not dta.topic_next(topic)[0]:
            return topic
    return None


def selectable(data):
    out = [c for c, seen in data["scan"].items() if c != "host" and seen["installed"] and seen["login"] != "no"]
    return out + (["host"] if data["listed"].get("host", {}).get("models") else [])


def machine_stage(ctx):
    if ctx.topic:
        machine.expire_vouched(str(ctx.topic))
    data = machine.registry()
    if not data.get("host") or ctx.topic and not store.topic_state(ctx.topic).get("host"):
        return Block("DO", "Register yourself, the chatting agent (family: the vendor of your model, such as "
                           "anthropic, openai or google).",
                     ctx.cmd("host", "--name \"<your product>\"", "--family <vendor>"))
    scan = {"lang": None, "keep_host": False}
    if not any(c != "host" for c in data["scan"]):
        call(machine.cmd_scan, **scan)
        data = machine.registry()
    new_delegation = ctx.topic and data.get("pick_used") not in (None, str(ctx.topic))
    if not data["picked"] or new_delegation:
        table = call(machine.cmd_scan, **scan)
        return ask(ctx, "vendors", table + "\n\nWhich tools may work on this? Type names or numbers.", selectable(machine.registry()),
                   hint="--choice <vendor,vendor>")
    selected = [k for k, m in data["models"].items() if m.get("selected") and k.split(":")[0] in data["picked"]]
    if data.get("need_select") or not selected or any(p not in data["listed"] for p in data["picked"]):
        return ask(ctx, "models", call(machine.cmd_models, all=False) + "\n\nWhich models? Type their numbers.", hint="--model <cli:model> (repeat)")
    todo = machine.pending(data)
    host = [k for k in todo if k.startswith("host:") and data["models"][k]["status"] in ("untested", "stale")]
    if host:
        return Block("DO", f"Probe your own subagent model {host[0][5:]}: run the command, follow its instruction.",
                     ctx.cmd("host-probe", "--model", host[0][5:]))
    todo = [k for k in todo if not k.startswith("host:")]
    fresh = [k for k in todo if data["models"][k]["status"] in ("untested", "stale")]
    if fresh or (todo and not any(data["models"][k]["status"] == "usable" for k in selected)):
        return ask(ctx, "probe", f"Models to test: {', '.join(todo)}. Testing costs 2 short calls per model "
                                 "(1 more with a web check). May I test them? (skip = use them without a test, on "
                                 "your responsibility, for this topic only)", ["yes", "no", "skip"])
    if any(data["models"][k]["status"] == "usable" and not data["models"][k].get("confirmed") for k in selected):
        return ask(ctx, "confirm", call(machine.cmd_report) + "\n\nUse these as shown (Strength: Small, Medium, Heavy or Very heavy), or change something?", hint="--model <cli:model=Tier> (repeat)")
    return None


def task_list_block(ctx, problem=""):
    template = dta.SKILL_DIR / "references" / "templates" / "tasks.json"
    body = (problem + "\n" if problem else "") + (
        f"Write {ctx.topic / 'tasks.json'} (shape: {template}): per task what it writes, reads, produces and "
        f"consumes. Read {dta.SKILL_DIR / 'references' / 'tasks.md'} first. The script decides order, weight and who.")
    return Block("DO", body, ctx.cmd())


def redo_final_review(topic):
    """Tasks changed after the whole change was reviewed: set that run aside so it happens again."""
    for t in dta.read_json(topic / "plan.json")["tasks"]:
        folder = topic / t["id"]
        if t.get("reviews") != "branch" or not (folder / "ledger.json").exists():
            continue
        old = topic / "_old" / f"{t['id']}-{len(list((topic / '_old').glob('*'))) + 1}"
        old.parent.mkdir(exist_ok=True)
        folder.rename(old)
        folder.mkdir()
        if (old / "brief.md").exists():
            (folder / "brief.md").write_bytes((old / "brief.md").read_bytes())


def topic_stage(ctx):
    if not ctx.topic:
        if dta.topics(ctx.root) if ctx.root.is_dir() else []:
            return Block("DONE", "Nothing is open. A new request starts with the command below.",
                         ctx.cmd("new", "--topic <YYYY-MM-DD-name>"))
        return Block("DO", "No topic yet. For a request that produces something, open one (then write its "
                           "tasks.json); otherwise just answer.", ctx.cmd("new", "--topic <YYYY-MM-DD-name>"))
    source = ctx.topic / "tasks.json"
    if not source.exists():
        return None if (ctx.topic / "plan.json").exists() else task_list_block(ctx)
    state = store.topic_state(ctx.topic)
    digest = dta.sha(source.read_bytes())
    if state.get("tasks_sha") != digest or not (ctx.topic / "plan.json").exists():
        try:
            graph.apply(ctx.topic)
        except Refused as exc:
            return task_list_block(ctx, str(exc))
        state["tasks_sha"] = digest
        if state.pop("final_review", None):
            redo_final_review(ctx.topic)
        store.save_topic(ctx.topic, state)
    return None


def producing(plan):
    return [t for t in plan["tasks"] if t.get("work") != "review" and t.get("kind") != "review"]


def who_stage(ctx):
    plan = dta.read_json(ctx.topic / "plan.json")
    open_ = [t for t in producing(plan) if not steps.decision_for(ctx.topic, {"id": t["id"], "work": t.get("work", "code")})]
    if open_:
        table = call(dta.cmd_ask, topic=ctx.topic, work=None, task=None, title=None, weight="Medium", again=False,
                     lang=None)
        kinds = {t.get("work") for t in open_}
        compare = len(kinds) == 1 and (steps.WORK[next(iter(kinds))]["output"] == "draft" or kinds == {"research"})
        return ask(ctx, "who", table + "\n\nWho does the work? delegate = other AIs, as in the table · self = this chat, another AI checks · "
                   "self-no-review = this chat, nobody checks",
                   ["delegate", "self", "self-no-review"] + (["compare"] if compare else []),
                   data={"kinds": sorted(kinds)}, hint="--choice <one> [--task <id>] [--model <cli:model>]")
    said = [steps.decision_for(ctx.topic, {"id": t["id"], "work": t.get("work", "code")}) for t in producing(plan)]
    if all(d["by"] == "self" and d.get("no_review") for d in said) and not plan.get("no_final_review_reason"):
        plan["no_final_review_reason"] = said[0]["quote"]          # the user dropped every review
        plan["tasks"] = producing(plan)
        dta.write_json(ctx.topic / "plan.json", plan)
    if any(not t.get("rows") and t.get("by") != "self" for t in producing(plan)) \
            or any(not t.get("rows") for t in plan["tasks"] if t.get("work") == "review") \
            or steps.missing_reviews(plan):
        table = call(dta.cmd_split, topic=ctx.topic, again=False)
        missing = [t["id"] for t in dta.read_json(ctx.topic / "plan.json")["tasks"]
                   if not t.get("rows") and t.get("by") != "self"]
        if missing:
            return ask(ctx, "no-model", table + f"\n\nNo model can take {', '.join(missing)}. Pick more models, or "
                       "change those tasks?", ["models", "change"])
    return None


def answer_vendors(ctx, q, a):
    call(machine.cmd_vendors, pick=a.choice, quote=a.quote)


def answer_models(ctx, q, a):
    picks = a.model or (a.choice or "").split(",")
    call(machine.cmd_select, pick=",".join(picks), add=False, quote=a.quote)


def answer_probe(ctx, q, a):
    if a.choice == "skip":
        call(machine.cmd_vouch, quote=a.quote, topic=str(ctx.topic) if ctx.topic else None)
        return
    if a.choice != "yes":
        raise Refused("without a test no new model can be used: ask the user to pick other models, or to answer "
                      "skip and take responsibility")
    call(machine.cmd_probe, **{**PROBE, "quote": a.quote})


def answer_confirm(ctx, q, a):
    call(machine.cmd_confirm, tier=a.model, quote=a.quote)


def add_variants(ctx):
    """Compare: every draft task gets a second version of itself in tasks.json."""
    doc = dta.read_json(ctx.topic / "tasks.json")
    taken = {t["id"] for t in doc["tasks"]}
    for entry in list(doc["tasks"]):
        twin = f"{entry['id']}b"
        if not entry.get("variant_of") and twin not in taken:
            entry["variant_of"] = entry["id"]
            doc["tasks"].append({**entry, "id": twin})
    dta.write_json(ctx.topic / "tasks.json", doc)


def answer_who(ctx, q, a):
    by = "self" if a.choice.startswith("self") else a.choice
    kinds = q["data"]["kinds"]
    call(dta.cmd_decide, topic=ctx.topic, task=a.task, by=by, model=a.model, quote=a.quote,
         work=None if a.task else kinds[0] if by == "compare" else "all", no_review=a.choice == "self-no-review")
    if by == "compare":
        add_variants(ctx)


def answer_no_model(ctx, q, a):
    if a.choice == "models":
        data = machine.registry()
        data["need_select"] = True
        machine.save_data("machine.json", data)
    else:
        state = store.topic_state(ctx.topic)
        state["change_requested"] = {"quote": a.quote, "tasks_sha": state.get("tasks_sha")}
        store.save_topic(ctx.topic, state)


HANDLERS = {"vendors": answer_vendors, "models": answer_models, "probe": answer_probe, "confirm": answer_confirm,
            "who": answer_who, "no-model": answer_no_model}
