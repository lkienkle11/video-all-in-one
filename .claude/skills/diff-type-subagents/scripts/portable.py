"""What differs between macOS, Linux and Windows: the Python command, shell quoting and the console encoding.
Standard library only."""
import os
import re
import shlex
import shutil
import subprocess
import sys

WINDOWS = os.name == "nt"


def runs(name):
    """Whether the command starts. Windows ships a `python3` that only opens the Store."""
    found = shutil.which(name)
    if not found:
        return False
    try:
        return subprocess.run([found, "-c", ""], capture_output=True, timeout=20).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def python():
    """The Python command to print in a block or a hook."""
    if not WINDOWS:
        return "python3"
    return next((name for name in ("python", "py", "python3") if runs(name)), "python")


def quote(arg):
    """One argument of a printed command. On Windows the agent may use Git Bash, cmd or PowerShell: forward
    slashes and double quotes are read by all three."""
    if not WINDOWS:
        return shlex.quote(str(arg))
    text = str(arg).replace("\\", "/")
    if re.fullmatch(r"[A-Za-z0-9_@%+=:,./-]+", text):
        return text
    return '"' + text.replace('"', '\\"') + '"'


def join(args):
    return " ".join(quote(a) for a in args)


def split(text):
    """Split typed flags into arguments; on Windows a backslash is part of a path, not an escape."""
    return shlex.split(text.replace("\\", "\\\\") if WINDOWS else text)


def utf8(*streams):
    """Write Vietnamese (and every other language) whatever the console's code page is."""
    for stream in streams or (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
