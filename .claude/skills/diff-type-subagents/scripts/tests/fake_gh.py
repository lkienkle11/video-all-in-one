#!/usr/bin/env python3
"""A pretend gh for the tests. FAKE_GH names a folder holding view.json; every call is written to log.txt there."""
import os
import sys
from pathlib import Path

folder = Path(os.environ["FAKE_GH"])
args = sys.argv[1:]
with (folder / "log.txt").open("a") as log:
    log.write(" ".join(args) + "\n")
if args[:2] == ["run", "view"]:
    view = folder / "view.json"
    if not view.exists():
        sys.exit("could not find any run")
    print(view.read_text())
elif args[:2] == ["run", "cancel"] and os.environ.get("FAKE_GH_NO_CANCEL"):
    sys.exit("cannot cancel")
elif args[:2] == ["release", "view"]:
    print("assets: 2")
