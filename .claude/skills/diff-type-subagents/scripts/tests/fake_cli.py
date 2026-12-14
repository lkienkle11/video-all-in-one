#!/usr/bin/env python3
import sys
import time
from pathlib import Path


def main(argv):
    if argv[:1] == ["--version"]:
        print("fake 1.0.0")
        return 0
    if argv[:1] == ["login"]:
        print("logged in")
        return 0
    prompt = argv[-1]
    for line in prompt.splitlines():
        if not line.startswith("FAKE: "):
            continue
        what, _, value = line[6:].partition(" ")
        if what == "write":
            target = Path(value)
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("a") as f:           # always a real change
                f.write("written\n")
        elif what == "sleep":
            time.sleep(float(value))
        elif what == "echo":                  # some CLIs copy the whole prompt into their log
            print(prompt, flush=True)
        elif what == "print":
            print(value, flush=True)
        elif what == "exit":
            return int(value)
    print("finished")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
