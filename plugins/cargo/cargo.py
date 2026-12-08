#!/usr/bin/env python3
"""penjing plugin: Rust tools installed with `cargo install` from crates.io (contract: PLUGINS.md).
The newest version comes from crates.io's sparse index (no login, one small file per crate): yanked
releases and pre-releases are skipped. Tools from git or a local path are listed, never checked.
An update builds from source (`cargo install --locked`), which can take minutes per tool."""
import json, re, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common_dev import main, run, unknown


def crates():
    """{name: (version, from_crates_io)} from `cargo install --list`: "names v0.13.0:" or "x v1.0.0 (git+...):"."""
    r = run(["cargo", "install", "--list"])
    out = {}
    for line in r.stdout.splitlines():
        m = re.match(r"^(\S+) v(\S+?)(?: \((.+)\))?:$", line)
        if m:
            out[m.group(1)] = (m.group(2), m.group(3) is None)
    return out


def installed():
    return {n: v for n, (v, _) in crates().items()}


def key(v):
    return tuple(int(x) for x in re.findall(r"\d+", v.split("+")[0])[:3])


def newest(name):
    n = name.lower()
    path = {1: f"1/{n}", 2: f"2/{n}", 3: f"3/{n[0]}/{n}"}.get(len(n), f"{n[:2]}/{n[2:4]}/{n}")
    r = run(["curl", "--proto", "=https", "-fsSL", "-m", "20", f"https://index.crates.io/{path}"])
    if r.returncode != 0:
        return None
    vers = [json.loads(l) for l in r.stdout.splitlines() if l.strip()]
    ok = [v["vers"] for v in vers if not v.get("yanked") and "-" not in v["vers"]]
    return max(ok, key=key) if ok else None


def pending():
    out = {}
    for name, (have, registry) in crates().items():
        if not registry:
            continue
        new = newest(name)
        if new is None:
            unknown(name, "crates.io could not be read")
            continue
        if new and key(new) > key(have):
            out[name] = (have, new)
    return out


def upgrade(ids):
    print(f"Building {', '.join(ids)} from source; this can take a few minutes.", file=sys.stderr)
    for i in ids:
        r = run(["cargo", "install", "--locked", i])
        print(r.stderr[-2000:], file=sys.stderr)
    return []


def snapshot():
    """crates.io tools only: one from git or a path would build something else by name."""
    out = []
    for n, (_, registry) in crates().items():
        if registry:
            out.append(n)
        else:
            print(f"cargo: {n} is from git or a local path; not recorded", file=sys.stderr)
    return out


def install(ids):
    print(f"Building {', '.join(ids)} from source; this can take a few minutes.", file=sys.stderr)
    for i in ids:
        r = run(["cargo", "install", "--locked", "--", i])
        print(r.stderr[-2000:], file=sys.stderr)
    return []


main("cargo", installed, pending, upgrade, None, snapshot, install)
