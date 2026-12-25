#!/usr/bin/env python3
"""The system packages the user went back from: "Update all" leaves those versions alone until a newer one is out.

left.py mark               a check's answer on stdin, and out again with "unsure" and "left" on such updates (PLUGINS.md)
left.py names              the names on stdin (one a line) without those whose waiting version was left: NAME<TAB>VERSION in
left.py add NAME=VERSION.. the user went back from these
left.py settle PM          after an update: prints the names that are on a version left before, and forgets them
In ~/.local/state/penjing/system-left.json, {NAME: [VERSION]}. No file, or one that cannot be read: nothing was left."""
import json, os, subprocess, sys, tempfile


def state_file():
    base = os.environ.get("XDG_STATE_HOME") or ""
    return os.path.join(base if os.path.isabs(base) else os.path.expanduser("~/.local/state"), "penjing", "system-left.json")


def read():
    try:
        with open(state_file()) as f:
            d = json.load(f)
        return {k: [x for x in v if isinstance(x, str)] for k, v in d.items() if isinstance(v, list)} if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}


def write(left):
    f = state_file()
    os.makedirs(os.path.dirname(f), exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(f), prefix="system-left.", suffix=".tmp")
    with os.fdopen(fd, "w") as h:
        json.dump(left, h)
    os.replace(tmp, f)


def is_left(left, name, version):
    # One list says "0:1.2-3" where another says "1.2-3".
    return str(version or "").removeprefix("0:") in [v.removeprefix("0:") for v in left.get(name, [])]


def main(argv):
    what, rest = argv[1], argv[2:]
    left = read()
    if what == "mark":
        text = sys.stdin.read()
        try:
            a = json.loads(text)
            for u in a["updates"] if left else []:
                if is_left(left, u["id"], u["available"]):
                    u["unsure"] = u["left"] = True
            text = json.dumps(a)
        except (ValueError, KeyError, TypeError):
            pass   # as it came: this must not cost the check its answer
        print(text.rstrip("\n"))
    elif what == "names":
        for ln in sys.stdin:
            name, _, version = ln.rstrip("\n").partition("\t")
            if name and not is_left(left, name, version):
                print(name)
    elif what == "add":
        for n, _, v in (r.partition("=") for r in rest):
            if v and v not in left.setdefault(n, []):
                left[n].append(v)
        write(left)
    elif what == "settle" and left and rest[0] in ("dnf", "apt"):
        older = os.path.join(os.path.dirname(os.path.abspath(__file__)), "older.py")
        r = subprocess.run([sys.executable, "-I", older, rest[0], "installed", *left], capture_output=True, text=True)
        now = json.loads(r.stdout)["installed"] if r.returncode == 0 else {}
        again = [n for n in left if is_left(left, n, now.get(n))]
        if again:
            write({n: v for n, v in left.items() if n not in again})
            print(*again, sep="\n")


if __name__ == "__main__":
    main(sys.argv)
