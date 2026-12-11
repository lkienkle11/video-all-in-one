#!/usr/bin/env python3
"""Claude Code PreToolUse hook for the orchestrator's own Bash, Write and Edit calls.

deny: flags that bypass approvals or the sandbox (dta.py adds a vendor's default flags itself; nobody types them);
      creating a spec or plan under docs/superpowers/ before the user said who writes it (dta.py decide).
ask:  git actions the user must always decide, downloads and installs, worker CLIs started around the scripts.
Declared in the SKILL.md header: active once the skill is loaded. Other hosts ignore this file.
"""
import json
import re
import sys
from pathlib import Path

DENY = r"(--dangerously[\w-]*|--yolo\b|--skip-permissions|--bypass[\w-]*|--no-sandbox|danger-full-access|bypassPermissions)"
DIRECT = (r"(^|[;&|]\s*)(claude\s+([^;&|]*\s)?(-p|--print)\b|codex\s+([^;&|]*\s)?(exec|review)\b|"
          r"(gemini|agy)\s+([^;&|]*\s)?(-p|--print|--prompt)\b)")
FETCH = (r"(^|[;&|]\s*)(?:sudo\s+)?((?:brew|apt|apt-get|pip|pip3|npm|pnpm|yarn|cargo|gem|go)\s+install\b|npm\s+i\b|"
         r"wget\b|curl\b[^;&|]*\s(?:-[a-zA-Z]*[oO]\b|--output\b|--remote-name\b))")
ASK = r"\bgit\b[^;&|]*\b(push|merge(?!-base)|reset\s+--hard|rebase|branch\s+-D|worktree\s+remove[^;&|]*--force|clean\s+-\w*f)"


def answer(decision, reason):
    print(json.dumps({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": decision,
        "permissionDecisionReason": reason}}))
    sys.exit(0)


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
    tool, given, cwd = data.get("tool_name"), data.get("tool_input", {}), data.get("cwd") or "."
    if tool in ("Write", "Edit"):
        reason = unasked(given.get("file_path", ""), cwd)
        if reason:
            answer("deny", reason)
    if tool != "Bash":
        sys.exit(0)
    command = given.get("command", "")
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
    sys.exit(0)


if __name__ == "__main__":
    main()
