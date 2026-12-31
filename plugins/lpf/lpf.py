#!/usr/bin/env python3
"""penjing plugin: apps that lpf builds into a package on this computer (contract: PLUGINS.md).

Some apps may not be handed on by a distribution (Spotify, Microsoft's fonts). Their package `lpf-NAME` is only a builder:
lpf fetches the app from its maker and builds the package NAME here. When the builder is updated, NAME must be built again.

What waits is read from lpf's files and from rpm. `lpf` itself is not asked: for a user outside its group even
`lpf state` opens a window. The build is lpf's own, with its windows: Penjing accepts no licence for the user.
How lpf ends says nothing ("Terminated" also after a success, 31.12.2026), so the installed version is looked at.
Tried with lpf 0.3 on Fedora 45."""
import grp, json, os, pwd, re, signal, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from common_dev import run  # noqa: E402

# lpf's own two variables, with its own defaults.
DATA = os.path.join(os.environ.get("LPF_DATA") or "/usr/share/lpf", "packages")
VAR = os.environ.get("LPF_VAR") or "/var/lib/lpf"
GROUP = os.environ.get("PENJING_LPF_GROUP") or "pkg-build"   # the variable is for the tests
NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9+._-]*$")
NOISE = re.compile(r"\(zenity:\d+\): G\w+-WARNING|^Terminated\b")
LOG_OUT = f"log out and back in first: you are in the group {GROUP} now, and that counts from your next login"


def names():
    try:
        return sorted(n for n in os.listdir(DATA) if NAME.match(n) and os.path.isfile(os.path.join(DATA, n, n + ".spec")))
    except OSError:
        return []


def versions(*args):
    """({package: version-release}, rpm's last complaint). A line without a tab is its "not installed"."""
    r = run(["rpm", *args, "--qf", "%{NAME}\\t%{VERSION}-%{RELEASE}\\n"], timeout=60)
    why = [ln.strip() for ln in r.stderr.splitlines() if ln.strip()] or ["rpm gave no reason"]
    return dict(ln.split("\t", 1) for ln in r.stdout.splitlines() if "\t" in ln), why[-1][:200]


def builds(name):
    """What its builder makes now: {package: version}, the app itself first."""
    return versions("--specfile", os.path.join(DATA, name, name + ".spec"), "-q")


def state(name):
    try:
        with open(os.path.join(VAR, "packages", name, "state")) as f:
            return f.read().strip()
    except OSError:
        return "untriaged"


def look():
    """(waiting {name: (installed or None, new)}, installed {name: (version, packages)}, errors)"""
    waiting, there, errors = {}, {}, []
    for n in names():
        new, why = builds(n)
        if not new:
            errors.append({"id": n, "name": n, "error": f"its build file could not be read: {why}"})
            continue
        have, _ = versions("-q", *new)
        first = next(iter(new))
        if have:
            there[n] = (have.get(first) or next(iter(have.values())), list(new))
        # Never built: it waits, unless lpf is done with it: then the user took the app off again, or did not want it.
        if any(v != new[p] for p, v in have.items()) or (not have and state(n) != "OK"):
            waiting[n] = (there[n][0] if have else None, new[first])
    return waiting, there, errors


def lpf(what, name):
    """Runs lpf with its words in the log, without its windows' own complaints. It has a session of its own, to end all of it:
    its progress window stays open after the end, and when what a build needs cannot be installed (no network), lpf 0.3
    starts the same build again without end. That window passes the lines on: unbuffered, they come while it builds."""
    p = subprocess.Popen(["lpf", what, name], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         text=True, errors="replace", start_new_session=True, env=dict(os.environ, PYTHONUNBUFFERED="1"))
    for line in p.stdout:
        if line.strip() and not NOISE.search(line):
            print(line.rstrip(), file=sys.stderr, flush=True)
        said = line.strip()
        if said == f"{name}: exiting" or (said == f"{name}: build errors" and state(name) == "build-wait"):
            os.killpg(p.pid, signal.SIGTERM)
            break
    p.stdout.close()
    p.wait()


def in_group(now):
    """Whether the user is in lpf's group: in this session (`now`), or from the next login on."""
    try:
        g = grp.getgrnam(GROUP)
    except KeyError:
        return False
    if g.gr_gid in (os.getegid(), *os.getgroups()):
        return True
    return not now and pwd.getpwuid(os.getuid()).pw_name in g.gr_mem


def built_already(name, version):
    """A finished package of this very version lies there. One of an older version stays when the builder is updated."""
    try:
        return any(f.endswith(".rpm") and f"-{version}." in f for f in os.listdir(os.path.join(VAR, "rpms", name)))
    except OSError:
        return False


def build(name, version):
    print(f"-> lpf builds {name} now. It opens its own windows: the licence, which package to install, your password. "
          "Press OK in its last one, Update complete.", file=sys.stderr, flush=True)
    if state(name) == "install-wait":
        if built_already(name, version):
            return lpf("install", name)   # `lpf update` says "nothing to update" for one that is only not installed yet
        lpf("reset", name)
    return lpf("update", name)


def why_not(name):
    return {"not-approved": "the licence was not accepted, so it was not built",
            "build-wait": f"what the build needs could not be installed. Is this computer online? Its log: lpf log {name}",
            "failed": f"the build or the install did not work. Its log: lpf log {name}",
            }.get(state(name), "it is not installed: a window of lpf was closed before the end, or see the log")


def update(ids):
    before, _, _ = look()
    out = {"updated": [], "failed": [{"id": i, "error": "nothing waits to be built for it"} for i in ids if i not in before],
           "waiting": [], "notes": []}
    go = [i for i in ids if i in before] if ids else list(before)
    if go and not os.environ.get("DISPLAY"):
        out["failed"] += [{"id": i, "error": f"lpf asks in windows, and there is no display. In a terminal: lpf update {i}"} for i in go]
        return out
    for i in go:
        if not in_group(True):
            if not in_group(False):
                lpf("update", i)   # it only asks to join the group, and ends
            if in_group(False):
                out["waiting"].append({"id": i, "name": i, "reason": LOG_OUT})
            else:
                out["failed"].append({"id": i, "error": f"lpf builds only for members of the group {GROUP}, and you did not join it"})
            continue
        build(i, before[i][1])
        after, there, _ = look()
        if i in there and i not in after:
            out["updated"].append(i)
            if before[i][0]:
                out["notes"].append(f"Restart {i} if it is open: it runs the old version until then.")
        else:
            out["failed"].append({"id": i, "error": why_not(i)})
    return out


def main():
    sub, args = (sys.argv[1] if len(sys.argv) > 1 else ""), sys.argv[2:]
    if sub == "detect":
        return {"present": bool(names())}
    if sub == "list":
        return {"items": [{"id": n, "name": n, "version": v, "covers": c} for n, (v, c) in look()[1].items()]}
    if sub == "check":
        waiting, _, errors = look()
        return {"updates": [{"id": n, "name": n, "installed": h, "available": v} for n, (h, v) in waiting.items()], "errors": errors}
    if sub == "update":
        return update(args)
    print(f"lpf plugin: unknown subcommand {sub}", file=sys.stderr)
    sys.exit(2)


if __name__ == "__main__":
    print(json.dumps(main()))
