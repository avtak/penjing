#!/usr/bin/env python3
"""Moves the dead locks of common_locks.py to the Trash, one item for each app. Its login and settings stay.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import os, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import emit, short, tilde, trash  # noqa: E402
from common_locks import HOME, dead_locks  # noqa: E402


def ident(lock):
    return "lock:" + os.path.relpath(lock["profile"], HOME)


def items():
    return [{"id": ident(x), "name": f"{x['app']} cannot start", "bytes": 0, "root": False, "permanent": False, "modified": x["since"],
             "status": "Blocks the app", "status_tone": "warn",
             "summary": short(f"An old lock from when this computer was called {x['computer']}"),
             "detail": f"{', '.join(os.path.basename(p) for p in x['links'])} in {tilde(x['profile'])}",
             "advice": "Clean it, then start the app again.", "from": "The app, when it was closed hard and the computer's name changed later.",
             "lose": "Nothing. Your login and settings stay.", "back": "From the Trash. The app makes new ones by itself."}
            for x in dead_locks()]


def clean(ids):
    there = {ident(x): x for x in dead_locks()}
    done, failed = [], [{"id": i, "error": "it is gone already, or the app runs"} for i in ids if i not in there]
    for i in [i for i in ids if i in there] if ids else list(there):
        why = next((e for ok, e in map(trash, there[i]["links"]) if not ok), None)
        if why:
            failed.append({"id": i, "error": why})
        else:
            done.append(i)
    return {"cleaned": done, "failed": failed}


if __name__ == "__main__":
    args = sys.argv[1:]
    if args[:1] != ["clean"]:
        print(f"app-locks: unknown subcommand {' '.join(args)}", file=sys.stderr)
        sys.exit(2)
    emit({"items": items()} if args[1:2] == ["--dry-run"] else clean(args[1:]))
