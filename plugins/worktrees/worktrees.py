#!/usr/bin/env python3
"""Leftover git worktrees (agent sessions leave many: .claude/worktrees). One cleanup item per worktree, never
ticked by default, only when nothing in it can be lost:
- its HEAD is in the main branch, and so is every commit its own history (reflog) ever pointed at;
- nothing uncommitted or untracked, no files hidden from git (assume-unchanged, skip-worktree);
- no ignored files beyond build output and caches (node_modules, target, .venv ...): a .env or a local database
  is ignored too, and git's remove would delete it;
- its folder is where git expects it (a folder that was moved, or sits on a disk not mounted, is kept);
- not locked, and no process works inside it.
Removing runs git's own `git worktree remove` (no --force) and `git branch -d` (never main, master or origin's
default). The folder is deleted, not moved to the Trash, so items are marked permanent.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import filecmp, hashlib, json, os, subprocess, sys

HOME = os.path.expanduser("~")
# Folders never searched for repositories: caches and build output hold copies, not the user's repositories.
SKIP = {"node_modules", "target", ".cache", ".local", ".var", ".cargo", ".rustup", ".npm", ".mozilla", ".steam"}
DEPTH = 4
# Ignored folders and files that are rebuilt or fetched again: removing them loses nothing.
DISPOSABLE = {"node_modules", "target", "dist", "build", "out", ".venv", "venv", "__pycache__", ".pytest_cache",
              ".mypy_cache", ".ruff_cache", ".next", ".nuxt", ".turbo", ".gradle", ".parcel-cache", ".svelte-kit",
              ".cache", "coverage", ".tox", ".eggs", "zig-cache", ".zig-cache", "bin", "obj", ".dart_tool",
              ".flutter-plugins", ".flutter-plugins-dependencies", ".packages"}
DISPOSABLE_SUFFIX = (".pyc", ".pyo", ".o", ".egg-info", ".log")
# Branches never deleted, whatever git says about them.
PROTECTED = {"main", "master"}


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, stdin=subprocess.DEVNULL)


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
    """What works inside it: None, or a name for the reason (a shell, an editor, an agent session)."""
    real = os.path.realpath(path) + os.sep
    users = set()
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            cwd = os.path.realpath(os.readlink(f"/proc/{pid}/cwd")) + os.sep
            comm = open(f"/proc/{pid}/comm").read().strip()
        except OSError:
            continue
        if cwd.startswith(real):
            users.add(comm)
    if not users:
        return None
    # Claude's desktop app keeps each session's Claude Code running in its folder while the session is listed.
    if users & {"claude", "disclaimer"}:
        return "a Claude Code session is open in it; archive the session to free it"
    return "in use by " + ", ".join(sorted(users)[:3])


def size(path):
    try:
        r = subprocess.run(["du", "-sb", "--", path], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=120)
        return int(r.stdout.split()[0])
    except (IndexError, ValueError, subprocess.TimeoutExpired):
        return None


def disposable(path):
    """An ignored path that is build output or a cache, by any of its folder names or its ending."""
    parts = path.rstrip("/").split("/")
    return any(p in DISPOSABLE for p in parts) or parts[-1].endswith(DISPOSABLE_SUFFIX)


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
    sessions copy .env and their settings into each worktree), so removing it loses nothing."""
    mine, theirs = os.path.join(path, rel.rstrip("/")), os.path.join(repo, rel.rstrip("/"))
    if os.path.islink(mine):
        return os.path.islink(theirs) and os.readlink(mine) == os.readlink(theirs)
    if os.path.isfile(mine):
        return os.path.isfile(theirs) and filecmp.cmp(mine, theirs, shallow=False)
    if not (os.path.isdir(mine) and os.path.isdir(theirs)):
        return False
    seen = 0
    for root, _dirs, files in os.walk(mine):
        for f in files:
            seen += 1
            if seen > 2000:
                return False  # too big to compare here: kept, to be safe
            a = os.path.join(root, f)
            b = os.path.join(theirs, os.path.relpath(a, mine))
            if os.path.islink(a) or not os.path.isfile(b) or not filecmp.cmp(a, b, shallow=False):
                return False
    return True


def unmerged_history(repo, path, main):
    """Commits the worktree's own HEAD history (reflog) pointed at that no branch, tag or remote holds: work
    that would be lost with the worktree. At most a few, for the reason."""
    r = git(path, "log", "-g", "--format=%H", "-n", "500", "HEAD")
    commits = sorted(set(r.stdout.split())) if r.returncode == 0 else []
    if not commits:
        return []
    r = git(repo, "rev-list", "-n", "5", *commits, "--not", "--branches", "--tags", "--remotes")
    return r.stdout.split() if r.returncode == 0 else ["?"]


def judge(repo, main, w):
    """(removable, why kept) for one worktree. `main` is the ref compared with (origin/main or main)."""
    if w["prunable"] or not os.path.isdir(w["path"]):
        return False, "its folder is not where git expects it (moved, or on a disk not mounted); git worktree repair finds it again"
    if w["locked"]:
        return False, "locked"
    if not w["head"] or not main:
        return False, "no main branch to compare with"
    if git(repo, "merge-base", "--is-ancestor", w["head"], main).returncode != 0:
        n = git(repo, "rev-list", "--count", f"{main}..{w['head']}").stdout.strip() or "?"
        return False, f"{n} commit{'s' if n != '1' else ''} not in {main}"
    if unmerged_history(repo, w["path"], main):
        return False, "its history holds commits no branch has"
    st = git(w["path"], "status", "--porcelain", "--untracked-files=normal", "--ignored=matching")
    if st.returncode != 0:
        return False, "git cannot read it"
    changed = [l for l in st.stdout.splitlines() if not l.startswith("!! ")]
    if changed:
        return False, "uncommitted changes"
    kept_ignored = [l[3:] for l in st.stdout.splitlines()
                    if l.startswith("!! ") and not disposable(l[3:]) and not generated(w["path"], l[3:])
                    and not copy_of_main(repo, w["path"], l[3:])]
    if kept_ignored:
        shown = ", ".join(kept_ignored[:3]) + (" ..." if len(kept_ignored) > 3 else "")
        return False, f"ignored files that are not build output ({shown})"
    hidden = [l for l in git(w["path"], "ls-files", "-v").stdout.splitlines() if l[:1].islower() or l[:1] == "S"]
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


def dry_run():
    go, keep = survey()
    items = []
    for iid, (repo, (ref, _name), w) in sorted(go.items(), key=lambda kv: kv[1][2]["path"]):
        branch = w["branch"].removeprefix("refs/heads/")
        what = f"branch {branch}" if branch else "a detached HEAD"
        detail = (f"A worktree of {repo.replace(HOME, '~', 1)} on {what}. All its work is in {ref}, nothing is uncommitted, "
                  f"and its ignored files are build output or copies of the main checkout's. git removes the folder for good (not to the Trash), and the branch "
                  f"only when merged.")
        others = [k for k in keep if k[0] == repo]
        if others:
            kept = "; ".join(f"{os.path.basename(k[1]['path'].rstrip('/'))} ({k[2]})" for k in others[:3])
            detail += f" Kept in this repository: {kept}{' and more' if len(others) > 3 else ''}."
        items.append({"id": iid, "name": f"Worktree {w['path'].replace(HOME, '~', 1)}", "bytes": size(w["path"]),
                      "detail": detail, "root": False, "permanent": True, "default": False})
    return {"items": items}


def clean(ids):
    go, _keep = survey()  # judged again: something may have changed since the dry run
    cleaned, failed = [], []
    for iid in ids or list(go):
        if iid not in go:
            failed.append({"id": iid, "error": "nothing to remove there now (it changed since the list, or it is kept)"})
            continue
        repo, (ref, name), w = go[iid]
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
        print(json.dumps(dry_run()))
    elif sub == "clean":
        print(json.dumps(clean(argv[2:])))
    else:
        print(f"worktrees: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
