"""Shared by the pipx, npm, bun and cargo plugins: one place for the JSON contract (PLUGINS.md).
Each plugin gives `pending()` -> {id: (installed, newest)} and `upgrade(ids)`; this file does the rest,
including the check afterwards: an id asked for that is still pending failed, whatever the tool said."""
import json, re, subprocess, sys


def run(args, **kw):
    return subprocess.run(args, capture_output=True, text=True, stdin=subprocess.DEVNULL, **kw)


# A registry name, or npm's @scope/name. Nothing else with a "/": npm and bun read user/repo as GitHub,
# pipx reads it as a path (Fable review, 17.11.2026).
NAME = re.compile(r"^(@[a-z0-9][a-z0-9._-]*/)?[A-Za-z0-9][A-Za-z0-9._-]*$")


def main(name, installed, pending, upgrade, covers=None, snapshot=None, install=None, has=None):
    """covers: optional () -> {id: [paths]}, the commands a tool put on PATH, so `penjing coverage`
    does not name them as unknown (pipx links `http` for the tool httpie).
    snapshot: optional () -> [ids] a restore can install again (`penjing setup save`); install(ids)
    installs them; has: optional () -> set of ids installed now (default: installed()'s keys)."""
    has = has or (lambda: set(installed()))
    sub = sys.argv[1] if len(sys.argv) > 1 else ""
    try:
        if sub == "list":
            cov = covers() if covers else {}
            print(json.dumps({"items": [{"id": i, "name": i, "version": v, "covers": cov.get(i, [])} for i, v in sorted(installed().items())]}))
        elif sub == "check":
            print(json.dumps({"updates": [{"id": i, "name": i, "installed": h, "available": n} for i, (h, n) in sorted(pending().items())]}))
        elif sub == "update":
            before = pending()
            want = sys.argv[2:] or list(before)
            go = [i for i in want if i in before]
            failed = [{"id": i, "error": "no update is waiting for it"} for i in want if i not in before]
            notes = upgrade(go) if go else []
            after = pending()
            failed += [{"id": i, "error": "still waiting after the update; see the log"} for i in go if i in after]
            print(json.dumps({"updated": [i for i in go if i not in after], "failed": failed, "notes": notes or []}))
        elif sub == "snapshot" and snapshot:
            print(json.dumps({"items": sorted(snapshot())}))
        elif sub == "restore" and install:
            args = sys.argv[2:]
            dry = args[:1] == ["--dry-run"]
            ids = args[1:] if dry else args
            bad = [i for i in ids if not NAME.match(i) or ".." in i]
            ids = [i for i in ids if i not in bad]
            now = has()
            go = [i for i in ids if i not in now]
            if dry:
                print(json.dumps({"install": go, "have": [i for i in ids if i in now],
                                  "skipped": [{"id": i, "reason": "not a package name"} for i in bad]}))
                return
            notes = install(go) if go else []
            after = has()
            print(json.dumps({"installed": [i for i in go if i in after],
                              "failed": [{"id": i, "error": "not installed afterwards; see the log"} for i in go if i not in after],
                              "notes": notes or []}))
        else:
            print(f"{name} plugin: unknown subcommand {sub}", file=sys.stderr)
            sys.exit(2)
    except RuntimeError as e:
        print(f"{name}: {e}", file=sys.stderr)
        sys.exit(1)
