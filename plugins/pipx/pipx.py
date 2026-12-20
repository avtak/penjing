#!/usr/bin/env python3
"""penjing plugin: Python tools installed with pipx (contract: PLUGINS.md).
Check: a dry-run upgrade of each tool's main package inside its own environment, so only what
`pipx upgrade` would really change is shown (pipx upgrades the tool, and dependencies only when needed)."""
import json, os, re, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from common_dev import main, run, unknown


def commands():
    """{tool: [links in pipx's bin folder]}: pipx names each tool's apps in its metadata."""
    bin_dir = Path(run(["pipx", "environment", "--value", "PIPX_BIN_DIR"]).stdout.strip())
    data = json.loads(run(["pipx", "list", "--json"]).stdout or "{}").get("venvs", {})
    return {n: [str(bin_dir / a) for a in v["metadata"]["main_package"].get("apps", [])] for n, v in data.items()}


def venvs():
    r = run(["pipx", "list", "--json"])
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip() or "pipx list failed")
    out = {}
    for name, v in json.loads(r.stdout).get("venvs", {}).items():
        mp = v["metadata"]["main_package"]
        out[name] = (mp["package"], mp.get("package_version", ""))
    return out


def installed():
    return {n: ver for n, (_, ver) in venvs().items()}


def indexed():
    """The tools installed by name from the index: pipx records a URL, a path or a PEP 508 "name @ url" otherwise."""
    tools = json.loads(run(["pipx", "list", "--json"]).stdout or "{}").get("venvs", {})
    return {n for n, v in tools.items() if not re.search(r"[:/\\@]|^\.", v["metadata"]["main_package"].get("package_or_url") or "")}


def pending():
    root = Path(run(["pipx", "environment", "--value", "PIPX_LOCAL_VENVS"]).stdout.strip())
    out = {}
    from_index = indexed()
    for name, (pkg, have) in venvs().items():
        # Only what pipx took from the index: a tool from git or a path would be checked against PyPI (review 20.12.2026).
        if name not in from_index:
            continue
        py = root / name / "bin" / "python"
        r = run([str(py), "-m", "pip", "install", "--dry-run", "--quiet", "--upgrade", "--upgrade-strategy", "only-if-needed",
                 "--report", "-", pkg], env={**os.environ, "PIP_DISABLE_PIP_VERSION_CHECK": "1"})
        if r.returncode != 0:
            unknown(name, r.stderr)
            continue
        for i in json.loads(r.stdout or "{}").get("install", []):
            md = i.get("metadata", {})
            if md.get("name", "").lower().replace("_", "-") == pkg.lower().replace("_", "-"):
                out[name] = (have, md.get("version"))
    return out


def upgrade(ids):
    for i in ids:
        r = run(["pipx", "upgrade", i])
        print(r.stdout + r.stderr, file=sys.stderr)
    return []


def norm(n):
    return re.sub(r"[-_.]+", "-", n).lower()


def snapshot():
    """Main packages from the index; a tool from git or a path (package_or_url differs) is left out."""
    r = run(["pipx", "list", "--json"])
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip() or "pipx list failed")
    data = json.loads(r.stdout).get("venvs", {})
    out = []
    for n, v in data.items():
        mp = v["metadata"]["main_package"]
        if norm(mp.get("package_or_url") or "") == norm(mp["package"]):
            out.append(mp["package"])
        else:
            print(f"pipx: {n} comes from {mp.get('package_or_url')}; not recorded", file=sys.stderr)
    return out


def has():
    return {norm(p) for p, _ in venvs().values()} | {p for p, _ in venvs().values()}


def install(ids):
    for i in ids:
        r = run(["pipx", "install", "--", i])
        print(r.stdout + r.stderr, file=sys.stderr)
    return []


main("pipx", installed, pending, upgrade, commands, snapshot, install, has)
