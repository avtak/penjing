#!/usr/bin/env python3
"""The system's packages, for the window's list: what is installed, and what the repositories have. Reads only.

packages.py PM list           {"older": bool, "packages": [{"name", "version", "bytes", "source", "chosen", "orphan", "installed", "summary"}]}
packages.py PM search TEXT    {"found": [{"name", "version", "source", "bytes", "summary", "have"}], "more": bool}
PM: dnf, apt or zypper. "chosen": the user installed it, not something that needs it. "orphan": no source that is on has
it, so nothing updates it. "source", "bytes" and "installed" (Unix seconds) are null where the package manager does not
keep them. "have": the version installed here. The lists the package manager has are used as they are: nothing is
refreshed. Exit 1 with a word on stderr when a list cannot be read: an empty one would say that nothing is installed."""
import json, os, re, shutil, subprocess, sys

MOST = 60   # results of a search


def said(*cmd, must=True):
    r = subprocess.run(cmd, capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL, timeout=120,
                       env={**os.environ, "LC_ALL": "C.UTF-8", "LANGUAGE": ""})
    if must and r.returncode != 0:
        raise RuntimeError((r.stderr.strip().splitlines() or [f"{cmd[0]} failed"])[-1])
    return r.stdout if r.returncode == 0 else ""


def rows(text, n):
    return [f for f in (ln.split("\t", n - 1) for ln in text.splitlines()) if len(f) == n]


def number(v):
    return int(v) if v.strip().isdigit() else None


def package(name, version, size=None, source=None, chosen=False, orphan=False, installed=None, summary=""):
    return {"name": name, "version": version, "bytes": size, "source": source or None, "chosen": chosen, "orphan": orphan,
            "installed": installed, "summary": summary.strip()}


def once(packages):
    """One row for each name. Several versions beside each other (kernels) or processors: the last, and how many."""
    out = {}
    for p in packages:
        if p["name"] in out:
            p["also"] = out[p["name"]].get("also", 0) + 1
            p["chosen"] = p["chosen"] or out[p["name"]]["chosen"]
        out[p["name"]] = p
    return sorted(out.values(), key=lambda p: p["name"].lower())


# ---- dnf ---------------------------------------------------------------------------------------------------

def dnf(*args, must=True):
    return said("dnf5" if shutil.which("dnf5") else "dnf", "-C", "-q", *args, must=must)


def dnf_list():
    # A source that is on, but that dnf cannot read as a user (its own signature), still updates its packages.
    on = {ln.split()[0] for ln in dnf("repolist", "--enabled", must=False).splitlines()[1:] if ln.split()}
    # Built on this computer by lpf (plugins/lpf): in no repository, and still updated.
    here = os.path.join(os.environ.get("LPF_DATA") or "/usr/share/lpf", "packages")
    built = set(os.listdir(here)) if os.path.isdir(here) else set()
    extras = set(dnf("repoquery", "--extras", "--qf", "%{name}\\n", must=False).split())
    out = []
    for n, v, size, repo, why, when, text in rows(dnf(
            "repoquery", "--installed", "--qf",
            "%{name}\\t%{evr}\\t%{installsize}\\t%{from_repo}\\t%{reason}\\t%{installtime}\\t%{summary}\\n"), 7):
        if n == "gpg-pubkey":
            continue
        shown = "this computer" if n in built else "a file" if repo == "@commandline" else None if re.fullmatch(r"[0-9a-f]{32}", repo) else repo
        out.append(package(n, v, number(size), shown, why in ("User", "External User", "user"), n in extras and repo not in on and n not in built,
                           number(when), text))
    return out


def dnf_search(words):
    arch, have = os.uname().machine, {}
    for n, v in rows(said("rpm", "-qa", "--qf", "%{name}\\t%{evr}\\n"), 2):
        have[n] = v
    found = rows(dnf("repoquery", "--available", "--latest-limit=1", "--qf",
                     "%{name}\\t%{evr}\\t%{arch}\\t%{repoid}\\t%{downloadsize}\\t%{summary}\\n"), 6)
    return [{"name": n, "version": v, "source": r, "bytes": number(size), "summary": text.strip(), "have": have.get(n)}
            for n, v, a, r, size, text in found if a in (arch, "noarch") and fits(words, n, text)]


# ---- apt ---------------------------------------------------------------------------------------------------

def apt_list():
    chosen = set(said("apt-mark", "showmanual").split())
    local = {ln.split("/")[0] for ln in said("apt", "list", "--installed", must=False).splitlines()
             if ln.endswith("[installed,local]")}
    fmt = "${db:Status-Abbrev}\\t${binary:Package}\\t${Version}\\t${Installed-Size}\\t${binary:Summary}\\n"
    out = []
    for state, n, v, size, text in rows(said("dpkg-query", "-W", "-f", fmt), 5):
        if state.startswith("ii"):
            bare = n.split(":")[0]
            kb = number(size)
            out.append(package(n, v, kb * 1024 if kb else None, None, n in chosen or bare in chosen, bare in local, None, text))
    return out


def apt_search(words):
    have = {n: v for n, v in rows(said("dpkg-query", "-W", "-f", "${Package}\\t${Version}\\n", must=False), 2)}
    names = [(n, text) for n, _, text in (ln.partition(" - ") for ln in said("apt-cache", "search", "--", *words).splitlines())]
    names = ranked(words, [{"name": n, "summary": t} for n, t in names if fits(words, n, t)])[: MOST + 1]
    shown = {}
    if names:
        for block in said("apt-cache", "show", "--no-all-versions", "--", *(p["name"] for p in names), must=False).split("\n\n"):
            f = dict(re.findall(r"^(Package|Version|Size): (.*)$", block, re.M))
            shown.setdefault(f.get("Package"), f)
    # Without a version it is only a name that others provide: nothing to install by itself.
    return [{"name": p["name"], "version": shown[p["name"]]["Version"], "source": None, "summary": p["summary"].strip(),
             "bytes": number(shown[p["name"]].get("Size", "")), "have": have.get(p["name"])}
            for p in names if "Version" in shown.get(p["name"], {})]


# ---- zypper ------------------------------------------------------------------------------------------------

def zypper_table(*args):
    """zypper's tables: "i+ | name | ...", the first line the headings. Exit 104 is its "nothing found"."""
    r = subprocess.run(["zypper", "-n", "--no-refresh", "-q", *args], capture_output=True, text=True, errors="replace",
                       stdin=subprocess.DEVNULL, timeout=120, env={**os.environ, "LC_ALL": "C.UTF-8", "LANGUAGE": ""})
    if r.returncode not in (0, 104):
        raise RuntimeError(((r.stderr or r.stdout).strip().splitlines() or ["zypper failed"])[0])
    lines = [[c.strip() for c in ln.split("|")] for ln in r.stdout.splitlines() if "|" in ln]
    return [dict(zip(lines[0], r)) for r in lines[1:] if len(r) == len(lines[0])] if lines else []


def zypper_list():
    chosen = {r.get("Name") for r in zypper_table("se", "-i", "-t", "package") if r.get("S", "").startswith("i+")}
    orphans = {r.get("Name") for r in zypper_table("packages", "--orphaned")}
    fmt = "%{name}\\t%{evr}\\t%{size}\\t%{installtime}\\t%{summary}\\n"
    return [package(n, v, number(size), None, n in chosen, n in orphans, number(when), text)
            for n, v, size, when, text in rows(said("rpm", "-qa", "--qf", fmt), 5) if n != "gpg-pubkey"]


def zypper_search(words):
    # Several words find what has any of them; fits() keeps what has all.
    have = {n: v for n, v in rows(said("rpm", "-qa", "--qf", "%{name}\\t%{evr}\\n"), 2)}
    return [{"name": r["Name"], "version": None, "source": None, "bytes": None, "summary": r.get("Summary", ""), "have": have.get(r["Name"])}
            for r in zypper_table("se", "-d", "-t", "package", "--", *words)
            if r.get("Name") and fits(words, r["Name"], r.get("Summary", ""))]


# ------------------------------------------------------------------------------------------------------------

def fits(words, name, summary):
    text = f"{name} {summary}".lower()
    return all(w in text for w in words)


def ranked(words, found):
    """The name itself first, then names that begin with it, names that hold it, and what only says it."""
    one = "-".join(words)

    def place(p):
        n = p["name"].lower()
        return (n != one, not n.startswith(one), not all(w in n for w in words), len(n), n)
    return sorted(found, key=place)


def main(argv):
    pm, what = argv[1], argv[2]
    if what == "list":
        got = {"dnf": dnf_list, "apt": apt_list, "zypper": zypper_list}[pm]()
        if not got:
            raise RuntimeError("the package manager named no installed package")
        return {"packages": once(got), "older": pm in ("dnf", "apt")}   # older.py knows those two
    # Never an option, and nothing a package manager reads as a pattern.
    words = [w for w in re.split(r"[^\w.+-]+", argv[3].lower()) if w and not w.startswith("-")]
    if sum(map(len, words)) < 2:
        raise RuntimeError("write at least two letters")
    seen, out = set(), []
    for p in ranked(words, {"dnf": dnf_search, "apt": apt_search, "zypper": zypper_search}[pm](words)):
        if p["name"] not in seen:
            seen.add(p["name"])
            out.append(p)
    return {"found": out[:MOST], "more": len(out) > MOST}


if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv)))
    except (RuntimeError, OSError, subprocess.SubprocessError, KeyError, IndexError) as e:
        print(f"packages: {e}", file=sys.stderr)
        sys.exit(1)
