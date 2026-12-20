#!/usr/bin/env python3
"""penjing plugin: global pnpm packages, `pnpm add -g` (contract: PLUGINS.md).
pnpm refuses its global commands while its global bin folder is not on PATH ("pnpm setup" was not run, or the
shell's PATH did not reach Penjing), so each command gets that folder (`pnpm bin -g`) added to PATH.
The waiting period (plugins/update-wait): a package is offered at its newest version that is old enough, and pnpm
installs it with minimum-release-age, so its dependencies wait too. pnpm itself updates in its own way
(`pnpm self-update`, corepack or the distribution), not here."""
import json, os, re, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common_dev import main, run, wait_days, wait_pending

_env = None


def env():
    """The environment with pnpm's global bin folder on PATH."""
    global _env
    if _env is None:
        _env = dict(os.environ)
        r = run(["pnpm", "bin", "-g"], timeout=60)
        folder = r.stdout.strip().splitlines()[-1] if r.stdout.strip() else ""
        # Not on PATH: `pnpm bin -g` fails, and names the folder in its error.
        m = re.search(r'global bin directory "([^"]+)"', r.stderr)
        if not folder.startswith("/") and m:
            folder = m.group(1)
        if folder.startswith("/"):
            _env["PATH"] = folder + os.pathsep + _env.get("PATH", "")
    return _env


def pnpm(*args, **kw):
    return run(["pnpm", *args], env=env(), timeout=1800, **kw)


def deps():
    """{name: {"version", "resolved"...}} of the global packages."""
    r = pnpm("ls", "-g", "--depth", "0", "--json")
    if r.returncode != 0:
        raise RuntimeError((r.stderr.strip() or r.stdout.strip() or "pnpm ls -g failed").splitlines()[-1])
    out = {}
    for proj in json.loads(r.stdout or "[]") or []:
        out.update(proj.get("dependencies") or {})
    return out


def installed():
    return {n: d.get("version", "") for n, d in deps().items()}


def pending():
    if not deps():
        return {}
    r = pnpm("outdated", "-g", "--format", "json")   # exit 1 when something is outdated
    if r.returncode not in (0, 1):
        raise RuntimeError((r.stderr.strip() or "pnpm outdated -g failed").splitlines()[-1])
    try:
        data = json.loads(r.stdout or "{}") or {}
    except ValueError:
        raise RuntimeError("pnpm could not look: " + (r.stderr.strip() or r.stdout.strip() or "no answer").splitlines()[-1]) from None
    return wait_pending({n: (d.get("current"), d.get("latest")) for n, d in data.items()
                         if d.get("latest") and d.get("current") != d.get("latest")})


def aged_flags():
    days = wait_days()
    return [f"--config.minimum-release-age={days * 1440}"] if days else []


def upgrade(ids):
    want = pending()
    specs = [f"{i}@{want[i][1]}" for i in ids if i in want]
    if not specs:   # no name given: nothing to do (review 20.12.2026)
        return []
    r = pnpm("add", "-g", *aged_flags(), *specs)
    print(r.stdout + r.stderr, file=sys.stderr)
    return []


def snapshot():
    """From the registry only: a linked, file or git package would install something else by name."""
    out = []
    for n, d in deps().items():
        where = str(d.get("resolved") or d.get("path") or "")
        if re.match(r"^(file:|link:|git|https?://(?!registry\.))", where):
            print(f"pnpm: {n} comes from {where}; not recorded", file=sys.stderr)
            continue
        out.append(n)
    return out


def install(ids):
    r = pnpm("add", "-g", "--", *ids)
    print(r.stdout + r.stderr, file=sys.stderr)
    return []


main("pnpm", installed, pending, upgrade, None, snapshot, install)
