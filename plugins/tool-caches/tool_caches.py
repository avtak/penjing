#!/usr/bin/env python3
"""Caches of developer tools, pruned by the tool's own command so what projects still use stays. Only tools that are
installed, and never while that tool runs. Sizes are measured before and after.
- pnpm: `pnpm store prune` removes packages no project of yours references (pnpm keeps the list in its store).
- Gradle (unticked): version folders older than the newest Gradle a project's wrapper names, named by none, not
  the version of a gradle command or an sdkman install, and not used in the last 30 days (their folders and the
  daemon's logs): `~/.gradle/caches/<version>` and `~/.gradle/wrapper/dists/gradle-<version>-*`. The search for
  wrappers starts at home and follows linked folders (not into the system's own); the shared dependency caches stay.
- pip: `pip cache purge` and npm: `npm cache clean --force` (unticked: neither has a prune, so each empties the whole
  cache; `npm cache verify` frees almost nothing, so it is not offered).
- Go: `go clean -cache` (unticked: the build cache goes whole; the module cache stays).
Gradle's folders are deleted, not moved to the Trash, so that item is marked permanent (a project that needs one
downloads it again, online); the rest is what the tools' commands remove, fetched or built again when needed.

clean --dry-run   {"items": [...]}       clean ID...   {"cleaned": [...], "failed": [...]}"""
import hashlib, os, re, shutil, sys, time

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import HOME, DAY, Processes, emit, human, mounts_within, newest_mtime, run, size, start_time, tilde  # noqa: E402

# Folders never searched for Gradle wrappers (copies and caches, not the user's projects).
SKIP = {"node_modules", ".cache", ".var", ".cargo", ".rustup", ".npm", ".mozilla", ".steam", ".gradle", ".pub-cache",
        ".git", ".m2", ".Trash", "Trash", "site-packages"}
WRAPPER_DEPTH = 8
RECENT_DAYS = 30
SYSTEM = ("/proc", "/sys", "/dev", "/run", "/usr", "/etc", "/boot", "/var/lib", "/var/cache", "/snap", "/nix")
VERSION = re.compile(r"^\d+(\.\d+)+(-[0-9A-Za-z.\-]+)?$")


def item(iid, name, bytes_, detail, default=True, permanent=False, summary=None, modified=None, holds=None):
    out = {"id": iid, "name": name, "bytes": bytes_, "detail": detail, "root": False, "permanent": permanent, "default": default}
    if holds is not None:
        out["holds"] = int(holds)
    if summary:
        out["summary"] = summary
    if modified:
        out["modified"] = int(modified)
    out.update(PLAIN.get("cache-gradle" if "gradle" in iid else iid, {}))
    return out


def plain(tool, advice, lose, back):
    return {"advice": advice, "from": f"{tool} kept it on this computer.", "lose": lose, "back": back}


PLAIN = {
    "cache-pnpm": plain("pnpm, a JavaScript tool,", "Clean it.", "Only downloads no project uses. Your projects stay.", "pnpm downloads them again when needed."),
    "cache-npm": plain("npm, a JavaScript tool,", "Fine to remove. The next install is slower.", "Only downloads. Your projects stay.", "npm downloads them again when needed."),
    "cache-pip": plain("pip, a Python tool,", "Fine to remove. The next install is slower.", "Only downloads. Your projects stay.", "pip downloads or builds them again when needed."),
    "cache-go": plain("Go, a programming language,", "Fine to remove. The next build is slower.", "Only build files. Your code stays.", "Go makes them again at the next build."),
    "cache-gradle": plain("Gradle, a tool that builds Android and Java apps,", "Fine to remove. The next build may be slower.",
                          "Only old versions of the tool. Your projects stay.", "Gradle downloads a version again when a project needs it."),
}


# One plain line each for the caches (no date: a cache has no age worth showing).
SUMMARIES = {"cache-pnpm": "Packages no project uses; pnpm downloads them again",
             "cache-npm": "Downloaded npm packages; npm fetches them again",
             "cache-pip": "Downloaded and built Python packages; pip makes them again",
             "cache-go": "Go's build cache; the next build compiles again, slower once"}


# --- pnpm, npm, pip, go: one command each -------------------------------------------------------------------------

def pnpm_store():
    if not shutil.which("pnpm"):
        return None
    r = run(["pnpm", "store", "path"], timeout=60)
    path = r.stdout.strip().splitlines()[-1].strip() if r.returncode == 0 and r.stdout.strip() else ""
    return path if path.startswith("/") and os.path.isdir(path) else None


def npm_cache():
    if not shutil.which("npm"):
        return None
    r = run(["npm", "config", "get", "cache"], timeout=60)
    path = os.path.join(r.stdout.strip(), "_cacache") if r.returncode == 0 else ""
    return path if path.startswith("/") and os.path.isdir(path) else None


def pip_cache():
    py = shutil.which("python3")
    if not py or run([py, "-m", "pip", "--version"], timeout=60).returncode != 0:
        return None
    r = run([py, "-m", "pip", "cache", "dir"], timeout=60)
    path = r.stdout.strip()
    return path if r.returncode == 0 and path.startswith("/") and os.path.isdir(path) else None


def go_cache():
    if not shutil.which("go"):
        return None
    r = run(["go", "env", "GOCACHE"], timeout=60)
    path = r.stdout.strip()
    return path if r.returncode == 0 and path.startswith("/") and os.path.isdir(path) else None


SIMPLE = {
    # id: (find the folder, program names that must not run, command, item name, default, detail(path, bytes))
    "cache-pnpm": (pnpm_store, ("pnpm", "pnpx"), ["pnpm", "store", "prune"], "pnpm store: unused packages", True,
                   lambda p, b: f"pnpm's store ({tilde(p)}) holds {human(b)}. `pnpm store prune` removes only packages "
                                "no project of yours references (pnpm keeps the list of projects in the store); how much "
                                "that is shows after. Installed projects keep working; a removed package is downloaded "
                                "again when a project needs it."),
    "cache-npm": (npm_cache, ("npm", "npx"), ["npm", "cache", "clean", "--force"], "npm cache: empty it", False,
                  lambda p, b: f"npm's download cache ({tilde(p)}): {human(b)}. npm has no command that removes only "
                               "what no project uses, so `npm cache clean --force` empties it all, and npm downloads a "
                               "package again the next time a project installs it. Not ticked: the next installs are "
                               "slower, and need the network."),
    "cache-pip": (pip_cache, ("pip", "pip3"), None, "pip cache: empty it", False,
                  lambda p, b: f"pip's cache ({tilde(p)}): downloaded and built wheels. pip has no prune, so "
                               "`pip cache purge` empties it all, and pip downloads or builds a package again the "
                               "next time one is installed. Not ticked: rebuilding wheels can take long."),
    "cache-go": (go_cache, ("go",), ["go", "clean", "-cache"], "Go build cache: empty it", False,
                 lambda p, b: f"Go's build cache ({tilde(p)}). `go clean -cache` empties it; the next build compiles "
                              "everything again. The module cache (downloaded sources) stays. Not ticked: the first "
                              "builds afterwards are slow."),
}


def children(pid):
    try:
        with open(f"/proc/{pid}/task/{pid}/children") as f:
            return f.read().split()
    except OSError:
        return []


def busy(procs, progs):
    """Processes that may use the cache now. Not an `npm exec` (npx) that has run its program for over ten minutes: it
    has long finished downloading and only waits for it (the tool servers AI agents keep open all day are started so,
    and the cache could then never be emptied, 19.12.2026)."""
    out = []
    for r in procs.running(*progs):
        words = " ".join(r["args"][:2]).split()
        start = start_time(r["pid"])
        waits = (words[:1] and os.path.basename(words[0]) in ("npm", "npx") and (words[1:2] == ["exec"] or os.path.basename(words[0]) == "npx")
                 and start and time.time() - start > 600 and children(r["pid"]))
        if not waits:
            out.append(r)
    return out


def simple_items(procs):
    items = []
    for iid, (find, _progs, _cmd, name, default, detail) in SIMPLE.items():
        path = find()
        if not path:
            continue
        b = size(path)
        if not b:
            continue
        # pnpm has no dry run and decides itself how much goes, so `bytes` stays unknown; `holds` is the folder's
        # size, the most a clean can free (the window shows "up to ..."). The others empty the whole folder.
        exact = iid != "cache-pnpm"
        summary = SUMMARIES.get(iid)
        items.append(item(iid, name, b if exact else None, detail(path, b), default, summary=summary,
                          holds=None if exact else b))
        if busy(procs, SIMPLE[iid][1]):   # said on the row, before it is ticked: cleaning it now would be refused
            items[-1].update(status=f"{SIMPLE[iid][1][0]} is running", status_tone="warn")
    return items


def clean_simple(iid, procs):
    find, progs, cmd, _name, _default, _detail = SIMPLE[iid]
    path = find()
    if not path:
        return "not installed, or no cache now"
    now = busy(procs, progs)
    if now:
        return f"{progs[0]} is running now (process {now[0]['pid']}); try again when it has finished"
    if iid == "cache-pip":
        cmd = [shutil.which("python3"), "-m", "pip", "cache", "purge"]
    before = size(path)
    r = run(cmd, timeout=3600)
    after = size(path) if os.path.isdir(path) else 0
    if r.returncode != 0:
        return (r.stderr.strip() or r.stdout.strip() or f"{' '.join(cmd[-3:])} failed").splitlines()[-1]
    if iid != "cache-pnpm" and before and after is not None and after >= before:
        return f"still {human(after)} after {' '.join(cmd[-3:])}"
    shown = "pip cache purge" if iid == "cache-pip" else " ".join(cmd)
    print(f"-> {shown}: {tilde(path)} {human(before)} -> {human(after)}", file=sys.stderr)
    return None


# --- Gradle --------------------------------------------------------------------------------------------------------

def gradle_home():
    return os.environ.get("GRADLE_USER_HOME") or os.path.join(HOME, ".gradle")


def version_key(v):
    m = re.match(r"(\d+(?:\.\d+)*)(.*)", v)
    nums = tuple(int(x) for x in m.group(1).split("."))
    nums += (0,) * (4 - len(nums))
    return nums, 0 if m.group(2) else 1, m.group(2)  # 8.11-rc-1 comes before 8.11


def wrapper_versions():
    """{version: [projects]} from every gradle/wrapper/gradle-wrapper.properties under home."""
    found, seen = {}, set()
    home_dev = os.stat(HOME).st_dev
    for root, dirs, files in os.walk(HOME, followlinks=True):
        real = os.path.realpath(root)
        try:
            # Another disk (a network share, a NAS, a cloud folder mounted in home) is not walked: it can take minutes.
            other = os.stat(real).st_dev != home_dev
        except OSError:
            other = True
        if real in seen or real.startswith(SYSTEM) or other:  # seen already (a loop), a link into the system's folders
            dirs[:] = []
            continue
        seen.add(real)
        depth = root[len(HOME):].count(os.sep)
        if "gradle-wrapper.properties" in files and root.endswith(os.sep + os.path.join("gradle", "wrapper")):
            try:
                text = open(os.path.join(root, "gradle-wrapper.properties"), errors="replace").read()
            except OSError:
                text = ""
            m = re.search(r"distributionUrl\s*[=:].*?gradle-([0-9][^/]*?)-(?:bin|all)\.zip", text)
            if m:
                found.setdefault(m.group(1), []).append(os.path.dirname(os.path.dirname(root)))
        dirs[:] = [d for d in dirs if d not in SKIP and depth < WRAPPER_DEPTH]
    return found


def gradle_running(procs):
    """Versions of Gradle processes running now (daemons, wrappers), and whether one could not be told."""
    versions, unknown = set(), False
    for r in procs.rows:
        args = " ".join(r["args"])
        if "org.gradle." not in args and "gradle-launcher" not in args and "GradleWrapperMain" not in args:
            continue
        vs = set(re.findall(r"gradle-(?:launcher-)?(\d+(?:\.\d+)+(?:-[0-9A-Za-z.]+)?)(?:-(?:bin|all))?[/.]", args))
        versions |= vs
        unknown |= not vs
    return versions, unknown


def gradle_plan(procs):
    """(id, [(version, [folders])], newest in use, {version: projects}) or None."""
    gh = gradle_home()
    caches, dists = os.path.join(gh, "caches"), os.path.join(gh, "wrapper", "dists")
    if not os.path.isdir(caches) and not os.path.isdir(dists):
        return None
    used = wrapper_versions()
    if not used:
        return None  # no wrapper found: no way to tell what is still in use
    keep = set(used)
    running, _unknown = gradle_running(procs)
    keep |= running
    if shutil.which("gradle"):
        r = run(["gradle", "--version", "--quiet"], timeout=120)
        m = re.search(r"Gradle (\d[^\s]*)", r.stdout)
        if m:
            keep.add(m.group(1))
    sdkman = os.path.join(os.environ.get("SDKMAN_DIR") or os.path.join(HOME, ".sdkman"), "candidates", "gradle")
    keep |= set(os.listdir(sdkman)) if os.path.isdir(sdkman) else set()
    try:
        newest = max((v for v in used if VERSION.match(v)), key=version_key)
    except ValueError:
        return None
    old = {}
    for d in sorted(os.listdir(caches)) if os.path.isdir(caches) else []:
        p = os.path.join(caches, d)
        if VERSION.match(d) and os.path.isdir(p) and not os.path.islink(p):
            old.setdefault(d, []).append(p)
    for d in sorted(os.listdir(dists)) if os.path.isdir(dists) else []:
        m = re.fullmatch(r"gradle-(.+)-(bin|all)", d)
        p = os.path.join(dists, d)
        if m and VERSION.match(m.group(1)) and os.path.isdir(p) and not os.path.islink(p):
            old.setdefault(m.group(1), []).append(p)
    # Used lately (a build wrote into its folders, or its daemon logged): kept, whatever the wrappers say.
    recent = time.time() - RECENT_DAYS * DAY
    used_lately = lambda v, ps: max([newest_mtime(p, 2) for p in ps] + [newest_mtime(os.path.join(gh, "daemon", v), 1)]) > recent
    plan = [(v, ps) for v, ps in sorted(old.items(), key=lambda kv: version_key(kv[0]))
            if v not in keep and version_key(v) < version_key(newest) and not used_lately(v, ps)
            and not any(mounts_within(p) for p in ps)]
    if not plan:
        return None
    iid = "gradle-" + hashlib.sha256("\0".join(p for _v, ps in plan for p in ps).encode()).hexdigest()[:10]
    return iid, plan, newest, used


def gradle_item(procs):
    got = gradle_plan(procs)
    if not got:
        return None
    iid, plan, newest, used = got
    total = sum(size(p) or 0 for _v, ps in plan for p in ps)
    users = ", ".join(tilde(p) for p in used[newest][:2]) + (" ..." if len(used[newest]) > 2 else "")
    named = ", ".join(sorted(used, key=version_key))
    detail = (f"Gradle {', '.join(v for v, _ in plan)}: their folders in {tilde(gradle_home())}/caches and "
              f"wrapper/dists. No project's gradle-wrapper.properties under your home names them (they name {named}), "
              f"and the newest in use is {newest} ({users}). A project that still needs one downloads it again. "
              f"None was used in the last {RECENT_DAYS} days. The shared dependency caches (modules-2, jars, "
              "transforms) stay. Not ticked: a project outside your home, or one that has no wrapper, may still use "
              "one, and it is downloaded again (online) when it does.")
    return item(iid, "Gradle: older versions", total, detail + " Deleted for good, not moved to the Trash.", default=False, permanent=True,
                summary="Old Gradle versions no project asks for; downloaded again if needed",
                modified=max(newest_mtime(p, 0) for _v, ps in plan for p in ps))


def clean_gradle(iid, procs):
    got = gradle_plan(procs)
    if not got or got[0] != iid:
        return "nothing to remove there now (it changed since the list)"
    _running, unknown = gradle_running(procs)
    if _running or unknown:
        return "Gradle is running now (a daemon or a build); stop it with ./gradlew --stop, then try again"
    errors = []
    for v, ps in got[1]:
        for p in ps:
            if mounts_within(p):
                errors.append(f"{tilde(p)}: a mount point is inside it")
                continue
            r = run(["rm", "-rf", "--one-file-system", "--", p], timeout=1800)
            if os.path.lexists(p):
                errors.append(f"{tilde(p)}: {r.stderr.strip() or 'still there'}")
            else:
                print(f"-> deleted {tilde(p)}", file=sys.stderr)
    return "; ".join(errors) or None


# --- the contract ----------------------------------------------------------------------------------------------------

def dry_run():
    procs = Processes()
    items = simple_items(procs)
    g = gradle_item(procs)
    if g:
        items.insert(2 if len(items) >= 2 else len(items), g)
    return {"items": items}


def clean(ids):
    if not ids:  # what `penjing clean` without names takes: the ticked ones
        ids = [i["id"] for i in dry_run()["items"] if i["default"]]
    procs = Processes()
    cleaned, failed = [], []
    for iid in ids:
        if iid in SIMPLE:
            err = clean_simple(iid, procs)
        elif iid.startswith("gradle-"):
            err = clean_gradle(iid, procs)
        else:
            err = "unknown item"
        (failed.append({"id": iid, "error": err}) if err else cleaned.append(iid))
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"tool-caches: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
