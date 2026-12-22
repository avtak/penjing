#!/usr/bin/env python3
"""Updates zypper knows of that cannot be installed yet, and why: held back.

PackageKit leaves them out and says nothing about them, and zypper tells its reason only to root. But any user may read
what is needed for it: `zypper list-updates --all` names every newer version, `zypper info` what the new one needs and
conflicts with, and `zypper search --provides` whether that is there, versions included. Nothing is installed.

Usage: zypper_held.py NAME...   (the names PackageKit offers as updates)
Prints {"held": [{"id", "name", "installed", "available", "reason", "next"}]}, `next` (optional) being what the user can
do. An update that only comes from another maker (Packman's for openSUSE's own) is not held back: openSUSE stays with
the maker you have, so it is no update here. Always exits 0: a missing answer must not fail the check."""
import json, os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

ASK_AT_MOST = 20
UNKNOWN = ("its dependencies cannot be installed yet", None)
NOTHING_FOUND = 104   # zypper's exit code for a search that found nothing


def ask(*cmd):
    try:
        r = subprocess.run(cmd, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace", timeout=60,
                           env={**os.environ, "LC_ALL": "C"})
        return r.returncode, r.stdout
    except (OSError, subprocess.SubprocessError):
        return None, ""


def zypper(*args):
    return ask("zypper", "-n", "--no-refresh", *args)


def updates(*more):
    """{name: (status, installed, available)} from zypper's table: "vl | repo | foo | 1-1 | 2-1 | noarch"."""
    out = {}
    for line in zypper("list-updates", *more)[1].splitlines():
        f = [c.strip() for c in line.split("|")]
        if len(f) == 6 and f[0].startswith("v"):
            out[f[2]] = (f[0], f[3], f[4])
    return out


def details(text):
    """`zypper info --requires --conflicts`: {"Vendor": ["openSUSE"], "Requires": ["libfoo >= 2", ...]}. One value is on
    the field's own line; "[7]" there means seven lines follow. "---" is none."""
    out, field = {}, None
    for line in text.splitlines():
        m = re.match(r"(\w[\w ]*?) *: (.*)$", line)
        if m:
            field = m[1]
            out[field] = [] if m[2].strip() in ("", "---") or re.fullmatch(r"\[\d+\]", m[2].strip()) else [m[2].strip()]
        elif field and line.startswith("    ") and line.strip():
            out[field].append(line.strip())
    return out


def plain(cap):
    """"libfoo.so.7(FOO_1)(64bit)" is libfoo.so.7; "foo >= 2" is foo 2 or newer."""
    lib = re.match(r"([^()\s]+\.so[.\d]*)", cap)
    if lib:
        return lib[1]
    return re.sub(r"^(\S+) >= (\S+)$", r"\1 \2 or newer", cap)


def askable(cap):
    """Not a file, a condition ("(foo if bar)") or rpm's own feature: a search by name does not answer those."""
    return not cap.startswith(("/", "(", "rpmlib("))


def another_maker(new, maker):
    """The new version comes from another maker than the installed one: no update for this computer."""
    return bool(new.get("Vendor")) and maker not in ("", "(none)") and new["Vendor"] != [maker]


def why(name, new):
    """(reason, next) for one update, by what its new version needs and conflicts with."""
    # What the installed version needs too is there: only the rest is asked about.
    known = set(ask("rpm", "-q", "--requires", "--", name)[1].splitlines())
    for cap in [c for c in new.get("Requires", []) if c not in known and askable(c)][:ASK_AT_MOST]:
        if zypper("search", "--match-exact", "--provides", "--", cap)[0] == NOTHING_FOUND:
            return f"it needs {plain(cap)}, which no repository has yet", None
    for cap in [c for c in new.get("Conflicts", []) if askable(c)][:ASK_AT_MOST]:
        if cap.split()[0] != name and zypper("search", "--installed-only", "--match-exact", "--provides", "--", cap)[0] == 0:
            return (f"it conflicts with {cap.split()[0]}, which is installed",
                    f"Penjing removes nothing for an update. To see the choices and decide: sudo zypper update {name}")
    return UNKNOWN


def main(offered):
    known = updates("--all")
    can = updates() if set(known) - offered else {}
    left = sorted(n for n in known if n not in offered and n not in can)
    if not left:
        return []
    # One call each for all of them: "Information for package foo:", then its fields.
    parts = re.split(r"^Information for package (\S+):$", zypper("info", "--requires", "--conflicts", "--", *left)[1], flags=re.M)
    new = {n: details(t) for n, t in zip(parts[1::2], parts[2::2])}
    makers = dict(l.split("\t", 1) for l in ask("rpm", "-q", "--qf", "%{NAME}\t%{VENDOR}\n", "--", *left)[1].splitlines() if "\t" in l)
    locked = {n for n in left if "l" in known[n][0]}
    left = [n for n in left if n in locked or not another_maker(new.get(n, {}), makers.get(n, ""))]
    # The look into each one costs a few calls, so it ends after a while. The rest is held back all the same.
    look = [n for n in left if n not in locked][:ASK_AT_MOST]
    # As root zypper locks its database: one at a time then.
    with ThreadPoolExecutor(4 if os.geteuid() else 1) as pool:
        reasons = dict(zip(look, pool.map(lambda n: why(n, new.get(n, {})), look)))
    held = []
    for n in left:
        reason, nxt = ("you locked it", f"To let it update: sudo zypper removelock {n}") if n in locked else reasons.get(n, UNKNOWN)
        row = {"id": n, "name": n, "installed": known[n][1], "available": known[n][2], "reason": reason}
        held.append({**row, "next": nxt} if nxt else row)
    return held


if __name__ == "__main__":
    print(json.dumps({"held": main(set(sys.argv[1:]))}))
