#!/usr/bin/env python3
"""Leftover git worktrees (agent sessions leave many: .claude/worktrees). One cleanup item per worktree, never
ticked by default, only when nothing in it can be lost:
- its HEAD is in the main branch, and every commit its own history (reflog, its last 500 moves) pointed at is
  kept by a branch, tag or remote (removing the worktree loses its reflog, not those);
- no submodules (git status would run git in them under their own config; git's own remove refuses them);
- nothing uncommitted or untracked, no files hidden from git (assume-unchanged, skip-worktree);
- no ignored files beyond what a build tool made again from the project's own files, shown by a mark the tool left
  (cargo's CACHEDIR.TAG beside a Cargo.toml, node_modules beside a package.json and its lockfile, a venv's pyvenv.cfg
  ... the same rules as plugins/build-output, a cache folder's CACHEDIR.TAG), or a byte-for-byte copy of the same
  file in the main checkout. A folder called `out` or `build`, a `.log`: no tool vouches for it, it may hold the
  only copy of a thesis, so such a worktree is kept, with the reason. A .env or a local database is ignored too, and
  git's remove would delete it;
- its folder is where git expects it (a folder that was moved, or sits on a disk not mounted, is kept);
- not locked, and no process works inside it.
Removing runs git's own `git worktree remove` (no --force) and `git branch -d` (never main, master or origin's
default). The folder is deleted, not moved to the Trash, so items are marked permanent.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import filecmp, glob, hashlib, json, os, subprocess, sys, time

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import Processes, emit, git, mounts_within  # noqa: E402  (git without the programs a repository's own config names)

HOME = os.path.expanduser("~")
# Folders never searched for repositories: caches and build output hold copies, not the user's repositories.
SKIP = {"node_modules", "target", ".cache", ".local", ".var", ".cargo", ".rustup", ".npm", ".mozilla", ".steam"}
DEPTH = 4
# What an ignored folder must prove before removing it loses nothing: see tool_made(). Names alone prove nothing.
# Branches never deleted, whatever git says about them.
PROTECTED = {"main", "master"}


def repositories():
    """Main checkouts (a .git folder, not a worktree's .git file) under home, at most DEPTH folders deep."""
    found = []
    for root, dirs, _files in os.walk(HOME):
        depth = root[len(HOME):].count(os.sep)
        if ".git" in dirs and os.path.isdir(os.path.join(root, ".git")):
            found.append(root)
        dirs[:] = [d for d in dirs if d not in SKIP and d != ".git" and depth < DEPTH and not os.path.islink(os.path.join(root, d))]
    return sorted(found)


def worktrees(repo):
    """git's own list, without the main checkout: [{path, head, branch, locked, prunable}]."""
    r = git(repo, "worktree", "list", "--porcelain")
    if r.returncode != 0:
        return []
    out, cur = [], None
    for line in r.stdout.splitlines() + [""]:
        if line.startswith("worktree "):
            cur = {"path": line[9:], "head": "", "branch": "", "locked": False, "prunable": False, "detached": False}
        elif cur is None:
            continue
        elif line.startswith("HEAD "):
            cur["head"] = line[5:]
        elif line.startswith("branch "):
            cur["branch"] = line[7:]
        elif line == "detached":
            cur["detached"] = True
        elif line.startswith("locked"):
            cur["locked"] = True
        elif line.startswith("prunable"):
            cur["prunable"] = True
        elif line == "" and cur:
            out.append(cur)
            cur = None
    return [w for w in out if os.path.realpath(w["path"]) != os.path.realpath(repo)]


def main_branch(repo):
    """(ref to compare with, its local branch name): origin's default (origin/main, main), else a local main or
    master."""
    r = git(repo, "symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD")
    if r.returncode == 0 and r.stdout.strip():
        ref = r.stdout.strip()
        return ref, ref.split("/", 1)[1] if "/" in ref else ref
    for b in ("main", "master"):
        if git(repo, "rev-parse", "--verify", "--quiet", f"refs/heads/{b}").returncode == 0:
            return b, b
    return None, None


def in_use(path):
    """What works inside it: None, or a name for the reason (a shell, an editor, an agent session). A process counts
    by its folder, its program, a file it has open or maps, and a path it was started with (care_common.Processes)."""
    why = Processes().why_busy(path)
    # Claude's desktop app keeps each session's Claude Code running in its folder while the session is listed.
    return why + "; archive the session to free it" if why and "Claude Code" in why else why


def size(path):
    try:
        r = subprocess.run(["du", "-sb", "--", path], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=120)
        return int(r.stdout.split()[0])
    except (IndexError, ValueError, subprocess.TimeoutExpired):
        return None


def build_output():
    """plugins/build-output's own tests for what a tool made (rebuild, foreign_in_target, foreign_in_venv), or None
    when that plugin is not installed beside this one: then nothing but copies of the main checkout goes."""
    here = os.path.dirname(os.path.abspath(__file__))
    f = os.path.join(os.path.dirname(here), "build-output", "build_output.py")
    if not os.path.isfile(f):
        return None
    try:
        import importlib.util
        spec = importlib.util.spec_from_file_location("penjing_build_output", f)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        return mod
    except Exception:
        return None


CACHEDIR_SIGNATURE = "Signature: 8a477f597d28d172789f06886806bc55"


def cache_dir_tag(folder):
    """A cache folder by the CACHEDIR.TAG standard (cargo, pytest, mypy, ruff and others write one)."""
    try:
        with open(os.path.join(folder, "CACHEDIR.TAG"), "rb") as f:
            return f.read(len(CACHEDIR_SIGNATURE)).decode("latin-1") == CACHEDIR_SIGNATURE
    except OSError:
        return False


def tool_made(folder, bo):
    """True when the folder carries the mark of the tool that makes it again (and nothing a tool did not write)."""
    if os.path.islink(folder) or not os.path.isdir(folder):
        return False
    name = os.path.basename(folder)
    if bo is not None and bo.rebuild(folder, name) is not None:
        if name == "target" and bo.foreign_in_target(folder):
            return False
        if name in (".venv", "venv") and bo.foreign_in_venv(folder):
            return False
        return True
    if cache_dir_tag(folder):
        return True
    if name.endswith(".egg-info"):
        return all(os.path.isfile(os.path.join(folder, f)) for f in ("PKG-INFO", "SOURCES.txt"))
    return False


def disposable(path, rel, bo):
    """An ignored path (as git status shows it, relative to the worktree) that a build tool made again: itself or one
    of the folders above it carries the tool's mark. Compiled Python files count only inside __pycache__."""
    parts = rel.rstrip("/").split("/")
    if parts[-1].endswith((".pyc", ".pyo")) and len(parts) > 1 and parts[-2] == "__pycache__":
        return True
    for i in range(len(parts), 0, -1):
        if tool_made(os.path.join(path, *parts[:i]), bo):
            return True
    return False


# Keys Flutter and the Android tools write into android/local.properties on every build. A file with only these is
# rebuilt; one with anything else (a keystore password, say) is kept.
GENERATED_PROPERTIES = {"sdk.dir", "ndk.dir", "flutter.sdk", "flutter.buildMode", "flutter.versionName",
                        "flutter.versionCode", "flutter.minSdkVersion", "flutter.targetSdkVersion", "flutter.compileSdkVersion"}


def generated(path, rel):
    """An ignored file the build tools write by themselves (android/local.properties with only their keys)."""
    f = os.path.join(path, rel)
    if os.path.basename(rel) != "local.properties" or not os.path.isfile(f) or os.path.islink(f):
        return False
    try:
        lines = [l.strip() for l in open(f, encoding="utf-8", errors="replace") if l.strip() and not l.lstrip().startswith("#")]
    except OSError:
        return False
    return all("=" in l and l.split("=", 1)[0].strip() in GENERATED_PROPERTIES for l in lines)


def copy_of_main(repo, path, rel):
    """An ignored file or folder in the worktree that the main checkout has too, byte for byte: a copy (agent
    sessions copy .env and their settings into each worktree), so removing it loses nothing. The main checkout's
    copy must be a real file or folder: a link there may point into the worktree, where the only real copy is."""
    mine, theirs = os.path.join(path, rel.rstrip("/")), os.path.join(repo, rel.rstrip("/"))
    same_link = lambda a, b: os.path.islink(a) and os.path.islink(b) and os.readlink(a) == os.readlink(b)
    home = os.path.realpath(path) + os.sep
    # A file of its own, at the end of every link on the way to it.
    own = lambda p: not (os.path.realpath(p) + os.sep).startswith(home)
    if os.path.islink(mine) or os.path.islink(theirs):
        return same_link(mine, theirs)
    if os.path.isfile(mine):
        return os.path.isfile(theirs) and own(theirs) and filecmp.cmp(mine, theirs, shallow=False)
    if not (os.path.isdir(mine) and os.path.isdir(theirs)):
        return False
    seen, unreadable = 0, []
    for root, dirs, files in os.walk(mine, onerror=unreadable.append):
        if unreadable:
            return False  # a folder that cannot be listed was not compared: kept
        rest = lambda name: os.path.join(theirs, os.path.relpath(os.path.join(root, name), mine))
        if any(os.path.islink(os.path.join(root, d)) and not same_link(os.path.join(root, d), rest(d)) for d in dirs):
            return False
        for f in files:
            seen += 1
            if seen > 2000:
                return False  # too big to compare here: kept, to be safe
            a = os.path.join(root, f)
            b = os.path.join(theirs, os.path.relpath(a, mine))
            if os.path.islink(a) or not os.path.isfile(b) or not own(b) or not filecmp.cmp(a, b, shallow=False):
                return False
    return not unreadable


def unmerged_history(repo, path, main):
    """Commits the worktree's own HEAD history (reflog) pointed at that no branch, tag or remote holds: work
    that would be lost with the worktree. At most a few, for the reason."""
    r = git(path, "log", "-g", "--format=%H", "-n", "500", "HEAD")
    if r.returncode != 0:  # cannot read its history: not known to be safe
        return ["?"]
    commits = sorted(set(r.stdout.split()))
    if not commits:
        return []
    r = git(repo, "rev-list", "-n", "5", *commits, "--not", "--branches", "--tags", "--remotes")
    return r.stdout.split() if r.returncode == 0 else ["?"]


def judge(repo, main, w):
    """(removable, why kept) for one worktree. `main` is the ref compared with (origin/main or main)."""
    if w["prunable"] or not os.path.isdir(w["path"]):
        return False, "its folder is not where git expects it (moved, or on a disk not mounted); git worktree repair finds it again"
    # git's remove deletes what is under the folder, through a mount too: a disk or share mounted inside is not ours to lose.
    if mounts_within(w["path"]):
        return False, "a disk or folder is mounted inside it"
    if w["locked"]:
        return False, "locked"
    if not w["head"] or not main:
        return False, "no main branch to compare with"
    if git(repo, "merge-base", "--is-ancestor", w["head"], main).returncode != 0:
        n = git(repo, "rev-list", "--count", f"{main}..{w['head']}").stdout.strip() or "?"
        return False, f"{n} commit{'s' if n != '1' else ''} not in {main}"
    if unmerged_history(repo, w["path"], main):
        return False, "its history holds commits no branch has"
    # status would run git in each submodule, under the submodule's own config; git's own remove refuses them anyway.
    ls = git(w["path"], "ls-files", "-s", "-z")
    if ls.returncode != 0 or any(e.startswith("160000 ") for e in ls.stdout.split("\0")):
        return False, "it holds submodules" if ls.returncode == 0 else "git cannot read it"
    st = git(w["path"], "status", "--porcelain", "--untracked-files=normal", "--ignored=matching")
    if st.returncode != 0:
        return False, "git cannot read it"
    changed = [l for l in st.stdout.splitlines() if not l.startswith("!! ")]
    if changed:
        return False, "uncommitted changes"
    bo = build_output()
    kept_ignored = [l[3:] for l in st.stdout.splitlines()
                    if l.startswith("!! ") and not disposable(w["path"], l[3:], bo) and not generated(w["path"], l[3:])
                    and not copy_of_main(repo, w["path"], l[3:])]
    if kept_ignored:
        shown = ", ".join(kept_ignored[:3]) + (" ..." if len(kept_ignored) > 3 else "")
        return False, f"ignored files no build tool vouches for ({shown})"
    lv = git(w["path"], "ls-files", "-v")
    if lv.returncode != 0:
        return False, "git cannot read it"
    hidden = [l for l in lv.stdout.splitlines() if l[:1].islower() or l[:1] == "S"]
    if hidden:
        return False, "files git is told not to look at (assume-unchanged or skip-worktree)"
    user = in_use(w["path"])
    if user:
        return False, user
    return True, None


def item_id(path):
    return "worktree-" + hashlib.sha256(os.path.realpath(path).encode()).hexdigest()[:12]


def survey():
    """{id: (repo, (main ref, main name), worktree)} for worktrees that can go, and [(repo, worktree, why)] kept."""
    go, keep = {}, []
    for repo in repositories():
        wts = worktrees(repo)
        if not wts:
            continue
        main = main_branch(repo)
        for w in wts:
            ok, why = judge(repo, main[0], w)
            if ok:
                go[item_id(w["path"])] = (repo, main, w)
            else:
                keep.append((repo, w, why))
    return go, keep


SESSIONS = os.path.join(HOME, ".config", "Claude", "claude-code-sessions", "*", "*", "local_*.json")
MAX_SESSION_FILE = 2 * 1024 * 1024


def sessions():
    """{real cwd: [(title, isArchived, lastActivityAt in seconds)]} from the Claude desktop app's session files.
    Best effort: a missing folder, a big file or bad JSON is skipped, never an error."""
    out = {}
    for f in glob.glob(SESSIONS):
        try:
            if os.path.getsize(f) > MAX_SESSION_FILE:
                continue
            with open(f, encoding="utf-8") as fh:
                d = json.load(fh)
            cwd, last = d["cwd"], d.get("lastActivityAt")
            if not isinstance(cwd, str) or not cwd:
                continue
            out.setdefault(os.path.realpath(cwd), []).append(
                (d.get("title") if isinstance(d.get("title"), str) else "", d.get("isArchived") is True,
                 last / 1000 if isinstance(last, (int, float)) and not isinstance(last, bool) else None))
        except (OSError, ValueError, KeyError, TypeError, AttributeError):
            continue
    return out


def newest_change(path):
    """The newest modification time in the worktree's own folder and its entries one level down (not .git's insides)."""
    try:
        newest = os.lstat(path).st_mtime
        for e in os.scandir(path):
            newest = max(newest, e.stat(follow_symlinks=False).st_mtime)
        return newest
    except OSError:
        return None


def dry_run():
    go, keep = survey()
    sess = sessions()
    items = []
    for iid, (repo, (ref, _name), w) in sorted(go.items(), key=lambda kv: kv[1][2]["path"]):
        branch = w["branch"].removeprefix("refs/heads/")
        what = f"branch {branch}" if branch else "a detached HEAD"
        detail = (f"{w['path'].replace(HOME, '~', 1)}: a worktree of {repo.replace(HOME, '~', 1)} on {what}. All its work is in {ref}, nothing is uncommitted, "
                  f"and its ignored files are made again by build tools or are copies of the main checkout's. git removes the folder for good (not to the Trash), and the branch "
                  f"only when merged.")
        others = [k for k in keep if k[0] == repo]
        if others:
            kept = "; ".join(f"{os.path.basename(k[1]['path'].rstrip('/'))} ({k[2]})" for k in others[:3])
            detail += f" Kept in this repository: {kept}{' and more' if len(others) > 3 else ''}."
        item = {"id": iid, "name": f"Worktree {os.path.basename(w['path'].rstrip('/'))} in {repo.replace(HOME, '~', 1)}", "bytes": size(w["path"]),
                "summary": f"A second copy of your project; its work is all in {ref}", "root": False, "permanent": True, "default": False,
                "advice": "Fine to remove once you have finished that task.",
                "from": f"Your project {repo.replace(HOME, '~', 1)}. An AI agent or you made this copy to work in.",
                "lose": f"Only the copy. All its saved work is in {ref}, and nothing in it is unsaved.",
                "back": f"The work is in {ref}. The folder itself does not come back."}
        times = [t for t in (newest_change(w["path"]),) if t]
        mine = sess.get(os.path.realpath(w["path"]))
        if mine:
            open_ = any(not a for _t, a, _l in mine)
            item["status"] = "Session open" if open_ else "Session archived"
            item["status_tone"] = "warn" if open_ else "ok"
            latest = max(mine, key=lambda m: m[2] or 0)
            when = f" on {time.strftime('%d.%m.%Y', time.localtime(latest[2]))}" if latest[2] else ""
            title = f' "{latest[0][:60]}"' if latest[0] else ""
            detail += f" Claude desktop session{title}, last active{when}." if latest[2] else f" Claude desktop session{title}."
            times += [m[2] for m in mine if m[2]]
        item["detail"] = detail
        if times:
            item["modified"] = int(max(times))
        items.append(item)
    return {"items": items}


def clean(ids):
    if not ids:
        return {"cleaned": [], "failed": []}  # nothing named, nothing removed: never "every worktree that was judged safe"
    go, _keep = survey()  # judged again: something may have changed since the dry run
    cleaned, failed = [], []
    for iid in ids:
        if iid not in go:
            failed.append({"id": iid, "error": "nothing to remove there now (it changed since the list, or it is kept)"})
            continue
        repo, (ref, name), w = go[iid]
        if mounts_within(w["path"]):  # judged again just now, but a mount made since then is kept too
            failed.append({"id": iid, "error": "a disk or folder is mounted inside it now: left alone"})
            continue
        r = git(repo, "worktree", "remove", w["path"])
        if r.returncode != 0 or os.path.exists(w["path"]):
            failed.append({"id": iid, "error": r.stderr.strip() or "still there"})
            continue
        print(f"-> removed {w['path']}", file=sys.stderr)
        b = w["branch"].removeprefix("refs/heads/")
        if b and b not in PROTECTED | {name}:
            if git(repo, "branch", "-d", b).returncode == 0:  # -d, never -D: git refuses a branch not merged
                print(f"-> deleted branch {b} (merged into {ref})", file=sys.stderr)
        cleaned.append(iid)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"worktrees: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
