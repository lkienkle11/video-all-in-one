#!/usr/bin/env python3
"""Optional Claude Code PreToolUse hook for the orchestrator's own Bash calls.

deny: flags that bypass approvals or the sandbox, unless the user granted that flag to this repository.
ask:  granting such a flag, git actions the user must always decide, worker CLIs started around dta.py.
Install only if the user wants it (see README.md). Other hosts ignore this file.
"""
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

DENY = r"(--dangerously[\w-]*|--yolo\b|--skip-permissions|--bypass[\w-]*|--no-sandbox|danger-full-access|bypassPermissions)"
DIRECT = (r"(^|[;&|]\s*)(claude\s+([^;&|]*\s)?(-p|--print)\b|codex\s+([^;&|]*\s)?(exec|review)\b|"
          r"(gemini|agy)\s+([^;&|]*\s)?(-p|--print|--prompt)\b)")
ASK = r"\bgit\b[^;&|]*\b(push|merge(?!-base)|reset\s+--hard|rebase|branch\s+-D|worktree\s+remove[^;&|]*--force|clean\s+-\w*f)"
GRANT = r"\bmachine\.py\b[^;&|]*\sgrant(\s|$)"


def answer(decision, reason):
    print(json.dumps({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": decision,
        "permissionDecisionReason": reason}}))
    sys.exit(0)


def allowed_here(cwd):
    """Flags the user granted to the repository of cwd. Any problem reading them means: none."""
    try:
        import machine
        grants = machine.project(cwd).get("grants", {})
        out = set()
        for g in grants.values():
            for flag in g.get("flags", []):
                out |= {flag, *flag.split("=", 1)}
        return out
    except Exception:
        return set()


def main():
    try:
        data = json.load(sys.stdin)
    except json.JSONDecodeError:
        sys.exit(0)
    if data.get("tool_name") != "Bash":
        sys.exit(0)
    command = data.get("tool_input", {}).get("command", "")
    if re.search(GRANT, command):
        answer("ask", "diff-type-subagents: this allows a safety-bypass flag for this repository. Only you decide.")
    hits = [m.group(1) for m in re.finditer(DENY, command)]
    if hits:
        allowed = allowed_here(data.get("cwd") or ".")
        bad = [h for h in hits if h not in allowed]
        if bad:
            answer("deny", f"diff-type-subagents: '{bad[0]}' bypasses approvals or the sandbox.")
    if "dta.py" not in command and re.search(DIRECT, command):
        answer("ask", "diff-type-subagents: a worker CLI is being started without dta.py launch.")
    hit = re.search(ASK, command)
    if hit:
        answer("ask", f"diff-type-subagents: 'git {hit.group(1)}' needs your decision.")
    sys.exit(0)


if __name__ == "__main__":
    main()
