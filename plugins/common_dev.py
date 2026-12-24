"""Shared by the pipx, npm, bun and cargo plugins: one place for the JSON contract (PLUGINS.md).
Each plugin gives `pending()` -> {id: (installed, newest)} and `upgrade(ids)`; this file does the rest,
including the check afterwards: an id asked for that is still pending failed, whatever the tool said."""
import datetime, json, os, re, shutil, subprocess, sys, time, urllib.parse, urllib.request


def run(args, **kw):
    """The program's result. A program that does not finish, or is not installed, is a failed result, not a crash
    (review 20.12.2026): the callers read its exit code."""
    try:
        return subprocess.run(args, capture_output=True, text=True, stdin=subprocess.DEVNULL, **kw)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(args, 124, "", f"{args[0]} did not finish in time")
    except OSError as e:
        return subprocess.CompletedProcess(args, 127, "", f"{args[0]}: {e.strerror or e}")


# --- The waiting period (plugins/update-wait): new versions are installed only once they are this many days old. --
DEFAULT_WAIT = 3


def WAIT_FILE():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
    return os.path.join(base if os.path.isabs(base) else os.path.join(os.path.expanduser("~"), ".config"),
                        "penjing", "update-wait")


def wait_days():
    """Days a new version must be out; 0 is off. PENJING_WAIT_DAYS wins (tests), then the setting, then 3."""
    for raw in (os.environ.get("PENJING_WAIT_DAYS"), _read(WAIT_FILE())):
        try:
            if raw is not None and raw.strip() != "":
                return max(0, min(30, int(raw.strip())))
        except ValueError:
            pass
    return DEFAULT_WAIT


def _read(path):
    try:
        with open(path) as f:
            return f.read()
    except OSError:
        return None


# What the last pending() could not look up: {id: why}. `check` lists it under "errors".
ERRORS = {}


def unknown(i, why):
    why = " ".join(str(why).split())[-200:] or "its newest version could not be read"
    ERRORS[i] = why
    print(f"{i}: {why}", file=sys.stderr)


def _vkey(v):
    """A version's sort key: x, y, z, and 0 for a pre-release (1.2.0-beta.4 comes before 1.2.0), 1 for a stable one.
    None for a version that is not x.y.z."""
    m = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?", v or "")
    return (int(m[1]), int(m[2]), int(m[3]), 0 if m[4] else 1) if m else None


def aged_version(times, current, latest, days, now=None):
    """The newest stable version, not above `latest` (the registry's latest tag), newer than `current`, published at
    least `days` days ago; None when there is none, or when one of the two cannot be read, as an older version must
    never pass for an update. `times`: {version: ISO time} from the npm registry."""
    now = now if now is not None else time.time()
    top, have = _vkey(latest), _vkey(current)
    if top is None or not top[3] or (current and have is None):
        return None
    best = None
    for v, t in times.items():
        k = _vkey(v)
        if k is None or not k[3] or k > top or (have is not None and k <= have):
            continue
        try:
            at = datetime.datetime.fromisoformat(t.replace("Z", "+00:00")).timestamp()
        except (AttributeError, ValueError):
            continue
        if now - at >= days * 86400 and (best is None or k > _vkey(best)):
            best = v
    return best


def ahead(have, latest):
    """The installed version is newer than the registry's latest tag (a beta, or a tag moved back)."""
    here, top = _vkey(have), _vkey(latest)
    return here is not None and top is not None and here > top


def npm_times(name):
    """{version: publish time} of an npm package, from `npm view` (the user's registry), else registry.npmjs.org."""
    if shutil.which("npm"):
        r = run(["npm", "view", name, "time", "--json"], timeout=60)
        if r.returncode == 0 and r.stdout.strip():
            try:
                return json.loads(r.stdout)
            except ValueError:
                pass
    try:
        url = "https://registry.npmjs.org/" + urllib.parse.quote(name, safe="@")
        with urllib.request.urlopen(url, timeout=30) as f:
            return json.loads(f.read()).get("time", {})
    except (OSError, ValueError):
        return {}


def wait_pending(found, days=None):
    """{id: (installed, latest)} -> {id: (installed, version to install)}: each package's newest version that has
    waited long enough. A package whose newer versions are all too new is left out until one is old enough, and one that
    is ahead of the registry's latest has no update."""
    days = wait_days() if days is None else days
    found = {i: (have, latest) for i, (have, latest) in found.items() if not ahead(have, latest)}
    if not days:
        return dict(found)
    out = {}
    for i, (have, latest) in found.items():
        times = npm_times(i)
        if not times:
            unknown(i, "the npm registry did not say when its versions came out")
            continue
        v = aged_version(times, have, latest, days)
        if v:
            out[i] = (have, v)
        else:
            print(f"{i}: {latest} is newer than {days} days; it is offered once it is that old", file=sys.stderr)
    return out


# A registry name, or npm's @scope/name. Nothing else with a "/": npm and bun read user/repo as GitHub,
# pipx reads it as a path.
NAME = re.compile(r"^(@[a-z0-9][a-z0-9._-]*/)?[A-Za-z0-9][A-Za-z0-9._-]*$")


def attempt(change, ids):
    """change(ids): (its notes, why it did not start). The reason goes into the answer, for the end of the run and the
    window, not only into the log."""
    if not ids:
        return [], None
    try:
        return change(ids), None
    except RuntimeError as e:
        print(e, file=sys.stderr)
        return [], str(e)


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
            print(json.dumps({"updates": [{"id": i, "name": i, "installed": h, "available": n} for i, (h, n) in sorted(pending().items())],
                              "errors": [{"id": i, "name": i, "error": e} for i, e in sorted(ERRORS.items())]}))
        elif sub == "update":
            before = pending()
            want = sys.argv[2:] or list(before)
            go = [i for i in want if i in before]
            failed = [{"id": i, "error": "no update is waiting for it"} for i in want if i not in before]
            notes, stopped = attempt(upgrade, go)
            ERRORS.clear()
            after = pending()
            lost = [i for i in go if i in ERRORS]
            failed += [{"id": i, "error": f"could not be checked after the update: {ERRORS[i]}"} for i in lost]
            failed += [{"id": i, "error": stopped or "still waiting after the update; see the log"} for i in go if i in after]
            print(json.dumps({"updated": [i for i in go if i not in after and i not in lost], "failed": failed, "notes": notes or []}))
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
            notes, stopped = attempt(install, go)
            after = has()
            print(json.dumps({"installed": [i for i in go if i in after], "have": [i for i in ids if i in now],
                              "failed": [{"id": i, "error": stopped or "not installed afterwards; see the log"} for i in go if i not in after],
                              "notes": notes or []}))
        else:
            print(f"{name} plugin: unknown subcommand {sub}", file=sys.stderr)
            sys.exit(2)
    except RuntimeError as e:
        print(f"{name}: {e}", file=sys.stderr)
        sys.exit(1)
