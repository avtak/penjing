#!/usr/bin/env python3
"""penjing plugin: global Bun packages, `bun add -g` (contract: PLUGINS.md).
Bun keeps them in a small project, $BUN_INSTALL/install/global (~/.bun/install/global): `bun outdated` there
lists them. `bun add -g` pins exact versions, so an update is `bun add -g name@latest`, not `bun update`.
Bun itself updates in the self-update plugin (`bun upgrade`). The waiting period (plugins/update-wait) applies to
the packages themselves: each is offered at its newest version that is old enough."""
import json, os, re, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common_dev import main, run, wait_pending

GLOBAL = Path(os.environ.get("BUN_INSTALL", Path.home() / ".bun")) / "install" / "global"


def installed():
    try:
        deps = json.loads((GLOBAL / "package.json").read_text()).get("dependencies", {})
    except (OSError, ValueError):
        return {}
    out = {}
    for n in deps:
        try:
            out[n] = json.loads((GLOBAL / "node_modules" / n / "package.json").read_text()).get("version", "")
        except (OSError, ValueError):
            out[n] = deps[n]
    return out


def pending():
    if not (GLOBAL / "package.json").exists():
        return {}
    r = run(["bun", "outdated"], cwd=GLOBAL)
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip() or "bun outdated failed")
    out = {}
    # | cowsay   | 1.5.0   | 1.5.0  | 1.6.0  |   (Package, Current, Update, Latest)
    for line in r.stdout.splitlines():
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) == 4 and cells[0] not in ("Package", "") and not set(cells[0]) <= set("-"):
            name = re.sub(r"\s*\(dev\)$", "", cells[0])
            if cells[1] != cells[3]:
                out[name] = (cells[1], cells[3])
    return wait_pending(out)


def upgrade(ids):
    want = pending()
    specs = [f"{i}@{want[i][1]}" for i in ids if i in want]
    if not specs:   # no name given: nothing to do (review 20.12.2026)
        return []
    r = run(["bun", "add", "-g", *specs])
    print(r.stdout + r.stderr, file=sys.stderr)
    return []


def snapshot():
    """Packages from the registry: a version, not file:, link:, git or a URL."""
    try:
        deps = json.loads((GLOBAL / "package.json").read_text()).get("dependencies", {})
    except (OSError, ValueError):
        return []
    out = []
    for n, spec in deps.items():
        if re.match(r"^[\^~]?[0-9]", str(spec)) or spec in ("latest", "*"):
            out.append(n)
        else:
            print(f"bun: {n} comes from {spec}; not recorded", file=sys.stderr)
    return out


def install(ids):
    r = run(["bun", "add", "-g", *ids])
    print(r.stdout + r.stderr, file=sys.stderr)
    return []


def has():
    """Installed for real: its package.json in node_modules, not only listed (the check after a restore)."""
    return {n for n in installed() if (GLOBAL / "node_modules" / n / "package.json").is_file()}


main("bun", installed, pending, upgrade, None, snapshot, install, has)
