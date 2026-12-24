#!/usr/bin/env python3
"""apt's upgradable packages, split into what an update installs now and what is held back, with the reason.

`apt list --upgradable` names every newer version, also those apt will not install: on hold, given out step by step
(Ubuntu's phased updates), needing something no repository has, or possible only by removing another package. The last
kind stood in the way of all the others: Penjing refuses a plan that removes something, and Update all was one plan
(seen in Ubuntu 24.04 and Debian 13, 22.12.2026). Here `apt-get -s` answers, a simulation: no root, no lock, nothing
is changed.

Usage: apt_held.py [--no-reasons] < {"updates": [...]}
Prints {"updates": [what installs now], "held": [{"id", "name", "installed", "available", "reason", "next"}]}. `next`
(optional): what the user can do. When apt cannot simulate, every row stays an update, as before: a missing answer
here must not hide one."""
import functools, json, os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

ASK_AT_MOST = 20   # a simulation takes about half a second


def ask(*cmd):
    """(exit code, what it printed), in English; (None, "") when it cannot run."""
    try:
        r = subprocess.run(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                           errors="replace", timeout=60, env={**os.environ, "LC_ALL": "C"})
        return r.returncode, r.stdout
    except (OSError, subprocess.SubprocessError):
        return None, ""


@functools.cache
def native():
    """This computer's own architecture ("amd64"), "" when dpkg does not say."""
    return ask("dpkg", "--print-architecture")[1].strip()


def plain(name):
    """A name as system.sh writes it: libfoo for this computer's own, libfoo:i386 for another architecture's."""
    base, _, arch = name.partition(":")
    return name if arch and native() and arch not in (native(), "all", "any") else base


def planned(out, word):
    """The packages in a simulation's "Inst name [old] (new ...)" or "Remv name [old]" lines."""
    return [plain(m[1]) for m in re.finditer(rf"^{word} (\S+)", out, re.M)]


def section(out, heading):
    """The names in the indented lines under a heading."""
    m = re.search(rf"^{re.escape(heading)}.*:\n((?:[ \t]+.*\n?)+)", out, re.M)
    return {plain(n) for n in m[1].split()} if m else set()


def wanted(version):
    """"(>= 2.1)" in words."""
    m = re.match(r"\((\S+) (\S+)\)$", version or "")
    if not m:
        return ""
    return {">=": f" {m[2]} or newer", "=": f" in exactly version {m[2]}"}.get(m[1], f" {m[1]} {m[2]}")


def reason_from(name, out, holds):
    """Why a simulated install of one package does not work, in plain words: (reason, next)."""
    gone = [n for n in planned(out, "Remv") if n != name]
    if gone:
        more = f" and {len(gone) - 3} more" if len(gone) > 3 else ""
        return (f"installing it would remove {', '.join(gone[:3])}{more}",
                "Penjing removes nothing for an update. To see that plan and decide: sudo apt full-upgrade")
    # " foo : Depends: libbar (>= 2) but 1 is to be installed", more of the same package's lines indented below it.
    m = re.search(rf"^ {re.escape(name)}(?::\w+)? : (.*(?:\n {{3,}}.*)*)", out, re.M)
    for line in (m[1] if m else "").splitlines():
        d = re.search(r"(?:Pre)?Depends: (\S+)(?: (\([^)]*\)))? but (.*)", line)
        if d:
            what, but = d[1].split(":")[0] + wanted(d[2]), d[3]
            if plain(d[1]) in holds:
                return f"it needs {what}, and you put {d[1]} on hold", f"To let that one update: sudo apt-mark unhold {d[1]}"
            have = re.match(r"(\S+) is (?:to be )?installed", but)
            if have:
                return f"it needs {what}, and only {have[1]} can be installed now", None
            if "not installable" in but:
                return f"it needs {what}, which no repository has yet", None
            return f"it needs {what}, which cannot be installed now", None
        c = re.search(r"(?:Conflicts|Breaks): (\S+)", line)
        if c:
            return f"it conflicts with {c[1].split(':')[0]}", None
    return None


PHASED = ("it is given out step by step, and this computer's turn has not come yet",
          "It installs by itself when it is.")


def why(name, holds, phased):
    if name in holds:
        return "you put it on hold", f"To let it update: sudo apt-mark unhold {name}"
    if name in phased:
        return PHASED
    _, out = ask("apt-get", "-s", "install", "--only-upgrade", "--", name)
    found = reason_from(name, out, holds)
    if found:
        return found
    # An apt before 2.5 does not say which ones it leaves for later.
    if re.search(r"\(phased \d+%\)", ask("apt-cache", "policy", "--", name)[1]):
        return PHASED
    return "apt keeps it back for now", "It installs once apt offers it."


def split(rows, reasons=True):
    code, plan = ask("apt-get", "-s", "upgrade", "--with-new-pkgs")
    if code != 0 or not re.search(r"^\d+ upgraded, ", plan, re.M):
        return {"updates": rows, "held": []}
    now = set(planned(plan, "Inst"))
    held = [r for r in rows if r["id"] not in now]
    if held and reasons:
        holds = {plain(n) for n in ask("apt-mark", "showhold")[1].split()}
        phased = section(plan, "The following upgrades have been deferred due to phasing")
        with ThreadPoolExecutor(4) as pool:
            for r, (reason, nxt) in zip(held, pool.map(lambda r: why(r["id"], holds, phased), held[:ASK_AT_MOST])):
                r["reason"] = reason
                if nxt:
                    r["next"] = nxt
        for r in held[ASK_AT_MOST:]:
            r["reason"] = "apt keeps it back for now"
    return {"updates": [r for r in rows if r["id"] in now], "held": held}


if __name__ == "__main__":
    print(json.dumps(split(json.load(sys.stdin)["updates"], "--no-reasons" not in sys.argv[1:])))
