#!/usr/bin/env python3
"""Older versions of a system package: which ones the repositories still have, and what going back to one would change.
Reads and simulates only; system.sh `go-older` does it, through PackageKit.

older.py PM list NAME           {"name", "installed", "versions": [{"version", "source"}]}: older than the installed one,
                                newest first, at most MOST
older.py PM plan NAME VERSION   {"changes": [{"name", "arch", "from", "to", "source"}], "refused": null or why}: the packages
                                that go back together (git takes git-core along). Refused when the package manager would
                                also remove, install or update something, or cannot do it.
older.py PM installed NAME...   {"installed": {NAME: VERSION}}
PM: dnf or apt. zypper simulates only as root, and Tumbleweed keeps no older versions.

The versions gone back from ("left") are in ~/.local/state/penjing/system-left.json, {NAME: [VERSION]}: "Update all" leaves
those alone until a newer one is out (left.py)."""
import json, os, re, shutil, subprocess, sys

MOST = 12
NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9+._:-]*", re.A)
VERSION = re.compile(r"[A-Za-z0-9][\w.+~^:-]*", re.A)


def run(*cmd):
    r = subprocess.run(cmd, capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL, timeout=180,
                       env={**os.environ, "LC_ALL": "C.UTF-8", "LANGUAGE": ""})
    return r.returncode, r.stdout, r.stderr


def dnf(*args):
    return run("dnf5" if shutil.which("dnf5") else "dnf", *args)


def bare(version):
    """PackageKit and rpm's %{evr} leave out an epoch of 0; dnf's tables write it."""
    return version.removeprefix("0:")


def newest_first(versions):
    """By RPM's own comparison, all in one call: VS Code's repository has hundreds."""
    good = [v for v in versions if VERSION.fullmatch(v)]
    listed = ",".join(f'"{v}"' for v in good)
    _, out, _ = run("rpm", "--eval", "%{lua: local t={" + listed + "}; "
                    "table.sort(t, function(a,b) return rpm.vercmp(a,b) > 0 end); print(table.concat(t, '\\n'))}")
    got = out.split()
    if sorted(got) != sorted(good):
        raise RuntimeError("rpm could not compare the versions")
    return got


def dnf_installed(name):
    """[(version, arch)]: more than one for what is kept several times (kernels) or for two processors."""
    rc, out, _ = run("rpm", "-q", "--qf", "%{evr}\t%{arch}\n", "--", name)
    return [tuple(ln.split("\t")) for ln in out.splitlines()] if rc == 0 else []


def dnf_list(name):
    have, arch = dnf_installed(name)[0]
    _, out, _ = dnf("-C", "-q", "repoquery", "--available", "--qf", "%{name}\t%{evr}\t%{arch}\t%{repoid}\n", name)
    there = {}
    for n, v, a, repo in (f for f in (ln.split("\t") for ln in out.splitlines()) if len(f) == 4):
        if n == name and a == arch:
            there.setdefault(bare(v), repo)
    order = newest_first({have, *there})
    return [(v, there[v]) for v in order[order.index(have) + 1:]]


def dnf_plan(name, version):
    rc, out, err = dnf("downgrade", "--assumeno", f"{name}-{version}")
    return read_dnf(out + "\n" + err)


def read_dnf(text):
    """dnf5's table: "Downgrading:", then " NAME ARCH VERSION REPO SIZE" with "   replacing NAME ARCH VERSION ..." below.
    Any other section is something Penjing does not do here."""
    changes, section, problem, table = [], None, None, False
    for ln in text.splitlines():
        if re.match(r"Package\s+Arch\s+Version", ln):
            table = True   # before it: the repositories being loaded
        elif not ln.startswith(" "):
            # "Downgrading:" is a section; " Downgrading:  1 package" in the summary begins with a space.
            section = ln.rstrip()[:-1] if table and re.fullmatch(r"[A-Z][A-Za-z ]+:", ln.rstrip()) else None
            if section == "Transaction Summary":
                break
            if problem is None and re.match(r"Problem|Failed to resolve|No match|Error|.*protected", ln):
                problem = ln.strip().rstrip(":")
        elif section and re.match(r" \S", ln):
            f = ln.split()
            if section != "Downgrading":
                return [], f"it would also change {f[0]} ({section.lower()})"
            if len(f) < 4:
                return [], "its plan could not be read"
            changes.append({"name": f[0], "arch": f[1], "from": None, "to": bare(f[2]), "source": f[3]})
        elif section == "Downgrading" and changes and re.match(r" {3}replacing \S", ln):
            f = ln.split()
            if f[1] != changes[-1]["name"] or changes[-1]["from"]:
                return [], f"it would also replace {f[1]}"
            changes[-1]["from"] = bare(f[3])
        elif not table and problem and re.match(r"\s*- ", ln):
            return [], ln.strip().removeprefix("- ")   # the first detail says it best
    if not changes:
        return [], problem or "the package manager has no plan for it"
    if any(c["from"] is None for c in changes):
        return [], "its plan could not be read"
    return changes, None


def apt_installed(name):
    rc, out, _ = run("dpkg-query", "-W", "-f", "${db:Status-Abbrev}\t${Version}\t${Architecture}\n", "--", name)
    rows = [ln.split("\t") for ln in out.splitlines()] if rc == 0 else []
    return [(v, a) for s, v, a in rows if s.startswith("ii")]


def apt_list(name):
    have, _ = apt_installed(name)[0]
    _, out, _ = run("apt-cache", "madison", "--", name)
    there = {}
    for f in ([c.strip() for c in ln.split("|")] for ln in out.splitlines()):
        if len(f) == 3 and VERSION.fullmatch(f[1]) and "Sources" not in f[2].split():
            there.setdefault(f[1], (f[2].split() + ["", ""])[1])
    # apt lists the newest first.
    return [(v, s) for v, s in there.items() if run("dpkg", "--compare-versions", v, "lt", have)[0] == 0]


def apt_plan(name, version):
    # --allow-downgrades: where apt is set to assume yes, it refuses them otherwise, also in a simulation (-s).
    _, out, err = run("apt-get", "-s", "--allow-downgrades", "install", "--no-install-recommends", "--", f"{name}={version}")
    return read_apt(out, err)


def read_apt(out, err):
    """"Inst NAME [OLD] (NEW SOURCE [ARCH])", "Remv NAME [OLD]"."""
    changes = []
    for ln in out.splitlines():
        if ln.startswith("Remv "):
            return [], f"it would remove {ln.split()[1]}"
        if not ln.startswith("Inst "):
            continue
        m = re.match(r"Inst (\S+) \[(\S+)\] \((\S+) (.*?) ?\[(\S+)\]", ln)
        if not m:
            return [], f"it would also install {ln.split()[1]}"
        n, old, new, source, arch = m.groups()
        if run("dpkg", "--compare-versions", new, "lt", old)[0] != 0:
            return [], f"it would also update {n}"
        changes.append({"name": n, "arch": arch, "from": old, "to": new, "source": source})
    if changes:
        return changes, None
    needs = re.search(r"^ (\S+) : (Depends|Breaks|Conflicts): (.+?)(?: but .*)?$", out, re.M)
    if needs:
        return [], f"{needs[1]} would not fit any more ({needs[2].lower()} {needs[3].strip()})"
    said = re.search(r"^E: (.+)$", err, re.M)
    return [], said[1] if said else "the package manager has no plan for it"


def main(argv):
    pm, what, names = argv[1], argv[2], argv[3:]
    if pm not in ("dnf", "apt"):
        raise RuntimeError("Penjing cannot go back to older system packages with this package manager")
    installed = {"dnf": dnf_installed, "apt": apt_installed}[pm]
    if not all(NAME.fullmatch(n) for n in names[:1 if what == "plan" else None]):
        raise RuntimeError("not a package name")
    if what == "installed":
        return {"installed": {n: got[0][0] for n in names if (got := installed(n))}}
    name = names[0]
    have = installed(name)
    if not have:
        raise RuntimeError(f"{name} is not installed")
    if len(have) > 1:
        raise RuntimeError(f"{name} is installed in several versions beside each other: there is nothing to go back to")
    older = {"dnf": dnf_list, "apt": apt_list}[pm](name)
    if what == "list":
        return {"name": name, "installed": have[0][0],
                "versions": [{"version": v, "source": s or None} for v, s in older[:MOST]]}
    if names[1] not in [v for v, _ in older]:
        raise RuntimeError(f"no source has {name} {names[1]} as an older version")
    changes, refused = {"dnf": dnf_plan, "apt": apt_plan}[pm](name, names[1])
    if not refused and not any(c["name"].split(":")[0] == name.split(":")[0] and c["to"] == names[1] for c in changes):
        changes, refused = [], "the package manager's plan is for another version"
    return {"changes": changes, "refused": refused}


if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv)))
    except (RuntimeError, OSError, subprocess.SubprocessError, KeyError, IndexError, ValueError) as e:
        print(f"older: {e}", file=sys.stderr)
        sys.exit(1)
