#!/usr/bin/env python3
"""PreToolUse hook for the orchestrator's own shell and file calls: Claude Code, Codex, Antigravity, Gemini, goose.

deny: any change while a question to the user is open; flags that bypass approvals or the sandbox (dta.py adds a vendor's default flags itself; nobody types them);
      creating a spec or plan under docs/superpowers/ before the user said who writes it (dta.py decide).
ask:  git actions the user must always decide, downloads and installs, worker CLIs started around the scripts.
Claude Code takes it from the SKILL.md header; the others from the project file the orchestrator writes.
"""
import json
import re
import shlex
import sys
import time
from pathlib import Path

DENY = r"(--dangerously[\w-]*|--yolo\b|--skip-permissions|--bypass[\w-]*|--no-sandbox|danger-full-access|bypassPermissions)"
DIRECT = (r"(^|[;&|]\s*)(claude\s+([^;&|]*\s)?(-p|--print)\b|codex\s+([^;&|]*\s)?(exec|review)\b|"
          r"(gemini|agy)\s+([^;&|]*\s)?(-p|--print|--prompt)\b)")
FETCH = (r"(^|[;&|]\s*)(?:sudo\s+)?((?:brew|apt|apt-get|pip|pip3|npm|pnpm|yarn|cargo|gem|go)\s+install\b|npm\s+i\b|"
         r"wget\b|curl\b[^;&|]*\s(?:-[a-zA-Z]*[oO]\b|--output\b|--remote-name\b))")
ASK = r"\bgit\b[^;&|]*\b(push|merge(?!-base)|reset\s+--hard|rebase|branch\s+-D|worktree\s+remove[^;&|]*--force|clean\s+-\w*f)"


PLAIN = ""                      # set for hosts that answer {"decision": ...}: the word that blocks
NAMES = {"run_command": "Bash", "run_shell_command": "Bash", "shell": "Bash", "write_file": "Write", "write": "Write",
         "edit_file": "Edit", "edit": "Edit", "replace": "Edit"}
READS = {"cd", "ls", "cat", "head", "tail", "rg", "grep", "nl", "wc", "pwd", "which", "echo", "true"}
GIT_READS = {"status", "diff", "log", "show", "hash-object", "ls-files", "rev-parse"}
OPEN = ("diff-type-subagents: a question to the user is open, so nothing may be changed. Ask and end your turn. To "
        "leave the skill they say 'dừng skill' or 'stop the skill': orchestrate.py user stop --quote \"<their words>\"")


def answer(decision, reason):
    if PLAIN == "block" and decision == "ask":          # Gemini and goose cannot ask: their own rules apply
        passed()
    print(json.dumps({"decision": PLAIN if decision == "deny" else decision, "reason": reason} if PLAIN else
                     {"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": decision,
        "permissionDecisionReason": reason}}))
    sys.exit(0)


def passed():
    if PLAIN:
        print(json.dumps({"decision": "allow"}))      # still subject to the host's own permission rules
    sys.exit(0)


def open_question(cwd):
    here = Path(cwd).resolve()
    for folder in (here, *here.parents):
        state = folder / ".superpowers" / "diff-agents" / "orchestrate.json"
        if state.exists():
            try:                                      # a question left for half a day no longer holds the project
                return time.time() - state.stat().st_mtime < 43200 and bool(json.loads(state.read_text()).get("pending"))
            except (OSError, json.JSONDecodeError):
                return False
    return False


def changes(command):
    """Could this shell command change something? Anything not known to only read counts."""
    if "$(" in command or "`" in command:
        return True
    lex = shlex.shlex(command.replace("\n", " ; "), posix=True, punctuation_chars=True)
    lex.whitespace_split = True
    try:
        tokens = list(lex)
    except ValueError:
        return True
    parts, part = [], []
    for i, token in enumerate(tokens):
        if token in (";", "&&", "||", "|", "&"):
            parts, part = parts + [part], []
            continue
        if token.startswith("<<") or (">" in token and set(token) <= set("<>&|")
                                       and (tokens[i + 1:i + 2] or [""])[0] not in ("/dev/null", "1", "2")):
            return True
        part.append(token)
    for part in parts + [part]:
        while part and (part[0] in ("rtk", "proxy") or "=" in part[0].split("/")[0]):
            part = part[1:]
        if not part:
            continue
        name, rest = part[0].rsplit("/", 1)[-1], part[1:]
        if name in ("sh", "bash", "zsh") and len(rest) > 1 and rest[0] in ("-c", "-lc"):
            if changes(rest[1]):
                return True
        elif not (name in READS or name == "git" and rest[:1] and rest[0] in GIT_READS
                  or name == "sed" and "-n" in rest and not any(x.startswith("-i") for x in rest)
                  or name == "find" and not {"-delete", "-exec"} & set(rest)
                  or name.startswith("python") and any(x.endswith("orchestrate.py") for x in rest[:3])):
            return True
    return False


DOC = r"docs/superpowers/(specs|plans)/(\d{4}-\d\d-\d\d)-[^/\s'\"]*\.md"
REDIRECT = r"(?:>>?|\btee(?:\s+-a)?)\s*['\"]?([^\s'\"<>|;&]*" + DOC + ")"


def unasked(path, cwd):
    """The reason to stop, when `path` is a new spec or plan and no topic of that day has the user's answer."""
    full = Path(cwd, path)
    found = re.search(DOC + "$", full.as_posix())
    if not found or full.exists():
        return None
    kind, date = found.group(1)[:-1], found.group(2)
    root = Path(full.as_posix()[:found.start()])
    for record in root.glob(f".superpowers/diff-agents/{date}-*/decisions.json"):
        try:
            work = json.loads(record.read_text(encoding="utf-8")).get("work", {})
        except (OSError, json.JSONDecodeError):
            continue
        if kind in work or "*" in work:
            return None
    return (f"diff-type-subagents: the user has not said who writes this {kind}. Ask first and stop: "
            f"orchestrate.py new --topic {date}-<topic>, a tasks.json with a '{kind}' task, then orchestrate.py.")


def main():
    try:
        data = json.load(sys.stdin)
    except json.JSONDecodeError:
        sys.exit(0)
    global PLAIN
    tool, given = data.get("tool_name"), data.get("tool_input") or {}
    cwd = data.get("cwd") or data.get("working_dir") or "."
    call = data.get("toolCall")
    if call:                                          # Antigravity: same rules, its own names
        PLAIN, tool, args = "deny", call.get("name"), call.get("args") or {}
        given = {"command": args.get("CommandLine", ""), "file_path": args.get("Path", "")}
    elif data.get("hook_event_name") == "BeforeTool" or "working_dir" in data:      # Gemini, goose
        PLAIN = "block"
    if PLAIN:
        tool = NAMES.get(tool)
        given = {**given, "file_path": given.get("file_path") or given.get("path", "")}
    command = given.get("command", "")
    command = command[-1] if isinstance(command, list) and command else command or ""
    if tool in ("Write", "Edit", "MultiEdit", "NotebookEdit", "apply_patch") and open_question(cwd):
        paths = [given["file_path"]] if given.get("file_path") else re.findall(r"\*\*\* \w+ File: (.+)", command)
        if not paths or any(".superpowers" not in p for p in paths):
            answer("deny", OPEN)
    if tool == "Bash" and open_question(cwd) and changes(command):
        answer("deny", OPEN)
    if tool in ("Write", "Edit"):
        reason = unasked(given.get("file_path", ""), cwd)
        if reason:
            answer("deny", reason)
    if tool != "Bash":
        passed()
    for target in re.findall(REDIRECT, command):
        reason = unasked(target[0], cwd)
        if reason:
            answer("deny", reason)
    hits = [m.group(1) for m in re.finditer(DENY, command)]
    if hits:
        answer("deny", f"diff-type-subagents: '{hits[0]}' bypasses approvals or the sandbox.")
    if "orchestrate.py" not in command and "dta.py" not in command and re.search(DIRECT, command):
        answer("ask", "diff-type-subagents: a worker CLI is being started without the orchestrator.")
    fetch = re.search(FETCH, command)
    if fetch:
        answer("ask", f"diff-type-subagents: '{fetch.group(2).strip()}' downloads or installs: needs your decision.")
    hit = re.search(ASK, command)
    if hit:
        answer("ask", f"diff-type-subagents: 'git {hit.group(1)}' needs your decision.")
    passed()


if __name__ == "__main__":
    main()
