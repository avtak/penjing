#!/usr/bin/env python3
"""penjing plugin: Homebrew, formulae and casks (contract: PLUGINS.md).

An ID is a formula's name ("jq", "user/tap/tool") or "cask:NAME". brew is looked for in its usual folders too: its setup
line goes into a shell's start file, so an app opened from the menu does not have it on PATH.

An upgrade keeps the old version (HOMEBREW_NO_INSTALL_CLEANUP): removing is Cleanup's job, after a look. A pinned formula
is shown with the reason and never upgraded. Tried with Homebrew 7.0.25 on Ubuntu 24.04 (31.12.2026)."""
import json, os, re, shutil, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from common_dev import run  # noqa: E402

PLACES = ("/home/linuxbrew/.linuxbrew/bin/brew", "~/.linuxbrew/bin/brew", "/opt/homebrew/bin/brew", "/usr/local/bin/brew")
QUIET = os.environ.get("PENJING_NO_PROMPT") == "1"
NAME = re.compile(r"^[a-z0-9][a-z0-9+._@-]*$")
UNITS = {"B": 1, "KB": 1024, "MB": 1024**2, "GB": 1024**3, "TB": 1024**4}


def ours(brew):
    """Another user's Homebrew can be run but not used: brew writes locks even to list (a test machine, 31.12.2026)."""
    top = os.path.dirname(os.path.dirname(brew))
    return all(os.access(p, os.W_OK) for p in (os.path.join(top, d) for d in ("bin", "Cellar", "var/homebrew/locks")) if os.path.exists(p))


def find_brew():
    for p in (shutil.which("brew"), *map(os.path.expanduser, PLACES)):
        if p and os.access(p, os.X_OK) and ours(p):
            return p
    return None


BREW = find_brew()
ENV = dict(os.environ, HOMEBREW_NO_ANALYTICS="1", HOMEBREW_NO_AUTO_UPDATE="1", HOMEBREW_NO_INSTALL_CLEANUP="1",
           HOMEBREW_NO_AUTOREMOVE="1",  # else `cleanup` also takes packages nothing needs, unasked
           HOMEBREW_NO_ENV_HINTS="1", HOMEBREW_NO_COLOR="1", HOMEBREW_NO_EMOJI="1", NONINTERACTIVE="1")
if BREW:
    ENV["PATH"] = os.path.dirname(BREW) + os.pathsep + ENV.get("PATH", "")


def brew(*args, timeout=300):
    return run([BREW, *args], env=ENV, timeout=timeout)


def loud(*args):
    """Runs brew with its output in the log. An upgrade may take long, so it has no time limit."""
    return subprocess.run([BREW, *args], env=ENV, stdin=subprocess.DEVNULL, stdout=sys.stderr).returncode == 0


def last_line(r):
    lines = [x.strip() for x in (r.stderr or r.stdout or "").splitlines() if x.strip()]
    return lines[-1][:200] if lines else "brew gave no reason"


def has_casks():
    """`brew list --cask` fails where no cask was ever installed."""
    return os.path.isdir(os.path.join(os.path.dirname(os.path.dirname(BREW)), "Caskroom"))


def installed():
    """{id: version}; of several kept versions the last, which is the newest."""
    out = {}
    for kind in ("formula", "cask") if has_casks() else ("formula",):
        r = brew("list", "--versions", f"--{kind}")
        if r.returncode != 0:
            raise RuntimeError(f"brew could not list what is installed: {last_line(r)}")
        for line in r.stdout.splitlines():
            name, *versions = line.split()
            if versions:
                out[("cask:" if kind == "cask" else "") + name] = versions[-1]
    return out


def pending():
    """(updates {id: (installed, newest)}, held rows)"""
    r = brew("outdated", "--json=v2")
    # Its exit code is 1 when something is outdated in some versions: the answer decides.
    try:
        found = json.loads(r.stdout)
    except ValueError:
        raise RuntimeError(f"brew could not say what is outdated: {last_line(r)}") from None
    updates, held = {}, []
    for kind, prefix in (("formulae", ""), ("casks", "cask:")):
        for p in found.get(kind, []):
            have = p.get("installed_versions") or []
            have = have[-1] if isinstance(have, list) and have else str(have or "") or None
            i = prefix + p["name"]
            if p.get("pinned"):
                held.append({"id": i, "name": p["name"], "installed": p.get("pinned_version") or have,
                             "available": p["current_version"], "reason": "You pinned it in Homebrew, so it stays at this version.",
                             "next": f"To let it update again: brew unpin {p['name']}"})
            else:
                updates[i] = (have, p["current_version"])
    return updates, held


def plain(i):
    return i.removeprefix("cask:")


def check():
    errors = []
    # The list of versions, fetched as `apt update` does it. The quiet check of the reminder uses what is known.
    if not QUIET:
        r = brew("update", "--quiet")
        if r.returncode != 0:
            errors.append({"id": "brew", "name": "Homebrew", "error": f"its list of versions could not be fetched: {last_line(r)}"})
    updates, held = pending()
    return {"updates": [{"id": i, "name": plain(i), "installed": h, "available": n} for i, (h, n) in sorted(updates.items())],
            "held": held, "errors": errors}


def update(ids):
    before, held = pending()
    pinned = {h["id"] for h in held}
    go = [i for i in ids if i in before] if ids else list(before)
    failed = [{"id": i, "error": "it is pinned in Homebrew" if i in pinned else "no update is waiting for it"}
              for i in ids if i not in before]
    for flag, some in (("--formula", [i for i in go if not i.startswith("cask:")]),
                       ("--cask", [plain(i) for i in go if i.startswith("cask:")])):
        if some:
            loud("upgrade", flag, "--", *some)
    # Not brew's word for it: what still waits did not work.
    after, _ = pending()
    failed += [{"id": i, "error": "still waiting after the update; see the log"} for i in go if i in after]
    return {"updated": [i for i in go if i not in after], "failed": failed, "notes": []}


def old_versions():
    """Bytes that `brew cleanup` would free, None when there is nothing."""
    r = brew("cleanup", "--dry-run")
    m = re.search(r"free approximately ([\d.]+)\s*([KMGT]?B)", r.stdout)
    return int(float(m[1]) * UNITS[m[2]]) if m else None


def unneeded():
    r = brew("autoremove", "--dry-run")
    names = [x.strip() for x in r.stdout.splitlines() if NAME.match(x.strip())]
    return names if "autoremove" in r.stdout.lower() else []


def tree_bytes(path):
    total = 0
    for d, _, files in os.walk(path):
        for f in files:
            try:
                total += os.lstat(os.path.join(d, f)).st_size
            except OSError:
                pass
    return total


def leftovers():
    items = []
    size = old_versions()
    if size:
        items.append({"id": "brew-old", "name": "Old Homebrew versions and downloads", "bytes": size, "root": False, "permanent": False,
                      "detail": "brew cleanup: versions an update replaced, and downloads it no longer needs",
                      "summary": "Versions that updates replaced; the ones you use stay", "advice": "Clean it.",
                      "from": "Homebrew updates.", "lose": "Only old versions and downloads. Your programs stay.",
                      "back": "Homebrew downloads a version again when it is asked for one."})
    names = unneeded()
    if names:
        cellar = os.path.join(os.path.dirname(os.path.dirname(BREW)), "Cellar")
        items.append({"id": "brew-unused", "name": "Homebrew packages nothing needs", "root": False, "permanent": False, "default": False,
                      "bytes": sum(tree_bytes(os.path.join(cellar, n)) for n in names),
                      "detail": f"brew autoremove: {len(names)} package(s): {', '.join(names[:12])}{' ...' if len(names) > 12 else ''}",
                      "summary": "They came with programs that are gone now", "advice": "Look at the names first.",
                      "from": "Programs you removed from Homebrew.", "lose": "These packages. You may use one of them yourself.",
                      "back": "Install one again with: brew install NAME"})
    return items


def clean(ids):
    there = {i["id"] for i in leftovers()}
    go = [i for i in ids if i in there] if ids else sorted(there)
    failed = [{"id": i, "error": "nothing there to clean any more"} for i in ids if i not in there]
    if "brew-old" in go:
        loud("cleanup")
    if "brew-unused" in go:
        loud("autoremove")
    left = {i["id"] for i in leftovers()} if go else set()
    failed += [{"id": i, "error": "still there afterwards; see the log"} for i in go if i in left]
    return {"cleaned": [i for i in go if i not in left], "failed": failed}


def snapshot():
    """What the user asked for, not what came along. From Homebrew's own lists only: a restore must not add someone's tap."""
    r = brew("leaves", "--installed-on-request")
    if r.returncode != 0:
        raise RuntimeError(f"brew could not list what you installed: {last_line(r)}")
    items = [x.strip() for x in r.stdout.splitlines() if x.strip()]
    if has_casks():
        items += ["cask:" + x.strip() for x in brew("list", "--cask", "-1").stdout.splitlines() if x.strip()]
    for i in items:
        if "/" in i:
            print(f"brew: {i} comes from a tap of its own; not recorded", file=sys.stderr)
    return {"items": sorted(i for i in items if NAME.match(plain(i)))}


def restore(args):
    dry = args[:1] == ["--dry-run"]
    ids = args[1:] if dry else args
    good = [i for i in ids if NAME.match(plain(i))]
    now = installed()
    have, go = [i for i in good if i in now], [i for i in good if i not in now]
    if dry:
        return {"install": go, "have": have, "skipped": [{"id": i, "reason": "not a Homebrew name"} for i in ids if i not in good]}
    for flag, some in (("--formula", [i for i in go if not i.startswith("cask:")]),
                       ("--cask", [plain(i) for i in go if i.startswith("cask:")])):
        if some:
            loud("install", flag, "--", *some)
    after = installed() if go else now
    return {"installed": [i for i in go if i in after], "have": have, "notes": [],
            "failed": [{"id": i, "error": "not installed afterwards; see the log"} for i in go if i not in after]}


def main():
    sub, args = (sys.argv[1] if len(sys.argv) > 1 else ""), sys.argv[2:]
    if sub == "detect":
        return {"present": BREW is not None}
    if not BREW:
        raise RuntimeError("Homebrew is not installed")
    if sub == "list":
        return {"items": [{"id": i, "name": plain(i), "version": v} for i, v in sorted(installed().items())]}
    if sub == "check":
        return check()
    if sub == "update":
        return update(args)
    if sub == "clean":
        return {"items": leftovers()} if args[:1] == ["--dry-run"] else clean(args)
    if sub == "snapshot":
        return snapshot()
    if sub == "restore":
        return restore(args)
    print(f"brew plugin: unknown subcommand {sub}", file=sys.stderr)
    sys.exit(2)


if __name__ == "__main__":
    try:
        print(json.dumps(main()))
    except RuntimeError as e:
        print(f"brew: {e}", file=sys.stderr)
        sys.exit(1)
