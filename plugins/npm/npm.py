#!/usr/bin/env python3
"""penjing plugin: global npm packages, `npm install -g` (contract: PLUGINS.md).
If npm's global folder belongs to root (/usr/local on most distributions), penjing does not run npm as root:
the update says how to move the folder into your home instead.
The waiting period (plugins/update-wait): a package is offered at its newest version that is old enough, and npm
installs it with --min-release-age, so its dependencies wait too."""
import json, os, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common_dev import main, run, wait_days, wait_pending


def installed():
    r = run(["npm", "ls", "-g", "--depth=0", "--json"])
    deps = json.loads(r.stdout or "{}").get("dependencies", {})
    return {n: d.get("version", "") for n, d in deps.items()}


def pending():
    r = run(["npm", "outdated", "-g", "--json"])   # exit 1 when something is outdated
    if r.returncode not in (0, 1):
        raise RuntimeError(r.stderr.strip() or "npm outdated failed")
    data = json.loads(r.stdout or "{}")
    err = data.get("error")
    if isinstance(err, dict) and ("code" in err or "summary" in err):  # no network, a registry that refuses
        raise RuntimeError("npm could not look: " + str(err.get("summary") or err.get("code")))
    return wait_pending({n: (d.get("current"), d.get("latest")) for n, d in data.items()
                         if d.get("latest") and d.get("current") != d.get("latest")})


def aged_flags():
    days = wait_days()
    return [f"--min-release-age={days}"] if days else []


def writable():
    prefix = run(["npm", "prefix", "-g"]).stdout.strip()
    # A folder that is not there yet is made by npm: then the one it goes into counts. (Penjing's own advice below names
    # such a folder, and said of it too that it belongs to root; seen on a fresh Fedora, 22.12.2026.)
    place = Path(prefix) / "lib" / "node_modules"
    while not place.exists() and place != place.parent:
        place = place.parent
    if not os.access(place, os.W_OK):
        raise RuntimeError(f"npm's global folder {prefix} belongs to root, and penjing does not run npm as root. "
                           "Move it into your home once: npm config set prefix ~/.npm-global, add ~/.npm-global/bin to PATH, "
                           "and install the packages again.")


def snapshot():
    """From the registry only: a linked or git package (resolved file:, git) would install something else by name.
    npm and corepack come with Node itself."""
    r = run(["npm", "ls", "-g", "--depth=0", "--json", "--long"])
    if not r.stdout.strip():
        raise RuntimeError(r.stderr.strip() or "npm ls failed")
    deps = json.loads(r.stdout).get("dependencies", {})
    out = []
    for n, d in deps.items():
        res = d.get("resolved") or ""
        if n in ("npm", "corepack"):
            continue
        if res.startswith(("file:", "git", "link:")) or d.get("link"):
            print(f"npm: {n} is linked or from git ({res}); not recorded", file=sys.stderr)
            continue
        out.append(n)
    return out


def install(ids):
    writable()
    r = run(["npm", "install", "-g", "--", *ids])
    print(r.stdout + r.stderr, file=sys.stderr)
    return []


def upgrade(ids):
    writable()
    want = pending()
    specs = [f"{i}@{want[i][1]}" for i in ids if i in want]
    # No name at all would install the folder npm runs in, globally: nothing to do means nothing run (review 20.12.2026).
    if not specs:
        return []
    r = run(["npm", "install", "-g", *aged_flags(), *specs])
    print(r.stdout + r.stderr, file=sys.stderr)
    return []


main("npm", installed, pending, upgrade, None, snapshot, install)
