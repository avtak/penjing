#!/usr/bin/env python3
"""Build output in your projects: folders the build tools make again from the project's own files. One cleanup item
per repository (main checkouts under home, at most 4 folders deep; worktrees are the worktrees plugin's), never
ticked by default. A folder is offered only when all of these hold:
- it is what a tool generates, beside that tool's file: `target` with Cargo.toml (cargo's CACHEDIR.TAG inside),
  `node_modules` with package.json and a lockfile, `.dart_tool` and Flutter's `build` with pubspec.yaml, `.venv` or
  `venv` (a pyvenv.cfg inside) with a lockfile, pyproject.toml or requirements*.txt, and `__pycache__` (only .pyc);
- it holds only what the tool writes: in `target` only cargo's folders (profiles, target triples, doc, package ...)
  and in each profile only binaries, libraries, .d files and cargo's own folders (not criterion's baselines, not a
  database a program wrote next to itself); in a venv only files some installed package's RECORD lists, compiled
  .pyc and the venv's own scaffolding, with `bin/activate` unchanged since the venv was made (not an app's var/
  folder, not an exported secret);
- git ignores it in that repository (`git check-ignore`), and git tracks no file inside it;
- it is a real folder: not a link, no mount point at or below it (from the kernel's mount table, so a bind mount on
  the same disk counts), no git repository inside it or between it and the repository;
- the repository has not changed for 14 days: no tracked or untracked file modified or deleted, no commit, checkout
  or index change, no build into the folder itself, no activity in any of its linked worktrees, and no worktree
  links into the folder;
- nothing works in the repository: no process's folder, program, mapped or open file, or path argument (relative
  ones resolved against its folder) is in it, and no command (PATH), launcher, service, global node package, Jupyter
  kernel, shell or git config, Claude MCP server or hook, config file under ~/.config, running container's mount or
  crontab line points into it (Penjing itself runs from ~/dev/penjing/target: that is kept).
Cleaning judges everything again, looks at processes and references again right before each repository, re-checks
each folder (`git check-ignore`, mounts, contents) right before it, and removes only the folders the dry run listed
(the item's ID is made from them: if the list changed, nothing is removed). Folders are deleted (`rm -rf
--one-file-system`), not moved to the Trash, which would only hold the gigabytes: items are permanent.

clean --dry-run   {"items": [...]}       clean ID...   {"cleaned": [...], "failed": [...]}"""
import csv, hashlib, os, re, sys, time

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import (HOME, DAY, Processes, References, day, emit, git, human, inside, mounts_within,  # noqa: E402
                         newest_mtime, run, short, size, tilde)

SKIP = {"node_modules", "target", ".cache", ".local", ".var", ".cargo", ".rustup", ".npm", ".mozilla", ".steam",
        ".gradle", ".pub-cache", ".venv", "venv", "__pycache__", ".dart_tool", ".Trash", ".claude"}
DEPTH = 4
QUIET_DAYS = 14
MIN_BYTES = 10 * 1024 * 1024  # smaller items (a few __pycache__ folders) are not worth a line
VENV_MAX_FILES = 300_000
NAMES = {"target", "node_modules", ".dart_tool", "build", ".venv", "venv", "__pycache__"}
NODE_LOCKS = [("package-lock.json", "npm ci"), ("npm-shrinkwrap.json", "npm ci"),
              ("pnpm-lock.yaml", "pnpm install --frozen-lockfile"), ("yarn.lock", "yarn install --frozen-lockfile"),
              ("bun.lock", "bun install --frozen-lockfile"), ("bun.lockb", "bun install --frozen-lockfile")]
PY_LOCKS = [("uv.lock", "uv sync"), ("poetry.lock", "poetry install"), ("pdm.lock", "pdm install"),
            ("Pipfile.lock", "pipenv install")]
# cargo's own entries at the top of target/, and inside a profile folder (debug, release, a custom profile).
TARGET_TOP = {"CACHEDIR.TAG", ".rustc_info.json", ".future-incompat-report.json", ".package-cache",
              ".package-cache-mutate", "debug", "release", "doc", "package", "tmp", "nextest", "llvm-cov-target",
              "rust-analyzer", "sqlx-prepare-check", "flycheck0"}
PROFILE_DIRS = {"build", "deps", "examples", "incremental", ".fingerprint", "native"}
PROFILE_FILE = re.compile(r"(\.d|\.rlib|\.rmeta|\.so|\.a|\.dylib|\.dll|\.pdb|\.wasm|\.exe|\.lib|\.js|\.cargo-[a-z-]*lock|\.lock)$")
VENV_SCAFFOLD = {"pyvenv.cfg", ".gitignore", "CACHEDIR.TAG", ".lock", "lib64"}


def repositories():
    """Main checkouts (a .git folder) under home, not home itself, at most DEPTH folders deep."""
    found = []
    for root, dirs, _files in os.walk(HOME):
        depth = root[len(HOME):].count(os.sep)
        if root != HOME and ".git" in dirs and os.path.isdir(os.path.join(root, ".git")):
            found.append(root)
        dirs[:] = [d for d in dirs if d not in SKIP and d != ".git" and depth < DEPTH
                   and not os.path.islink(os.path.join(root, d))]
    return sorted(found)


def rebuild(folder, name):
    """(the command that makes the folder again, a caution or ""), or None when it is not that tool's output."""
    parent = os.path.dirname(folder)
    has = lambda f: os.path.isfile(os.path.join(parent, f))
    inner = lambda f: os.path.exists(os.path.join(folder, f))
    if name == "target":
        return ("cargo build", "") if has("Cargo.toml") and (inner("CACHEDIR.TAG") or inner(".rustc_info.json")) else None
    if name == "node_modules":
        if not has("package.json"):
            return None
        cmd = next((cmd for lock, cmd in NODE_LOCKS if has(lock)), None)
        return (cmd, "") if cmd else None
    if name in (".dart_tool", "build"):
        if not has("pubspec.yaml"):
            return None
        try:
            flutter = re.search(r"^\s*(sdk:\s*flutter|flutter:)", open(os.path.join(parent, "pubspec.yaml"), errors="replace").read(), re.M)
        except OSError:
            return None
        if name == ".dart_tool":
            return ("flutter pub get" if flutter else "dart pub get", "")
        # build: only Flutter's, and only when it looks like it (a generic `build` folder may be anything).
        flutter_marks = (".last_build_id", "flutter_assets", "native_assets", "app", "web", "linux", "unit_test_assets", "flutter_build")
        if flutter and any(inner(m) for m in flutter_marks):
            return ("flutter build", "built apps (APK, bundles) in it are built again too")
        return None
    if name in (".venv", "venv"):
        if not inner("pyvenv.cfg"):
            return None
        for lock, cmd in PY_LOCKS:
            if has(lock):
                # uv makes .venv; another folder name needs saying.
                return (cmd if name == ".venv" or cmd != "uv sync" else f"UV_PROJECT_ENVIRONMENT={name} uv sync", "")
        caution = "no lockfile, so the versions installed again may differ from these"
        if has("pyproject.toml"):
            return ("uv sync" if name == ".venv" else f"UV_PROJECT_ENVIRONMENT={name} uv sync", caution)
        reqs = sorted((f for f in os.listdir(parent) if re.fullmatch(r"requirements.*\.txt", f)),
                      key=lambda f: (f != "requirements.txt", f))
        if reqs:
            return (f"python3 -m venv {name} && {name}/bin/pip install -r {reqs[0]}", caution)
        return None
    if name == "__pycache__":
        try:
            entries = os.listdir(folder)
        except OSError:
            return None
        ok = all(e.endswith((".pyc", ".pyo")) and os.path.isfile(os.path.join(folder, e)) for e in entries)
        return ("made again when Python runs", "") if ok else None
    return None


def foreign_in_target(folder):
    """Something in target/ that cargo did not write, or None."""
    def profile_problem(p, rel):
        for e in os.scandir(p):
            if e.is_dir(follow_symlinks=False):
                if e.name not in PROFILE_DIRS and not (e.name == "bundle" and os.path.basename(p) == "release"):
                    return f"{rel}/{e.name}/"
            elif e.is_file(follow_symlinks=False):
                if not PROFILE_FILE.search(e.name) and not (e.stat().st_mode & 0o111):
                    return f"{rel}/{e.name}"
        return None

    def is_profile(p):
        return any(os.path.isdir(os.path.join(p, d)) for d in (".fingerprint", "deps", "incremental"))

    try:
        for e in os.scandir(folder):
            if e.name in ("debug", "release") or (e.is_dir(follow_symlinks=False) and is_profile(e.path)):
                bad = profile_problem(e.path, e.name)
            elif e.name in TARGET_TOP or re.fullmatch(r"flycheck\d+", e.name):
                bad = None
            elif e.is_dir(follow_symlinks=False) and any(is_profile(s.path) for s in os.scandir(e.path) if s.is_dir(follow_symlinks=False)):
                # A target triple (x86_64-unknown-linux-gnu/release ...).
                bad = next((b for s in os.scandir(e.path) if s.is_dir(follow_symlinks=False)
                            for b in [profile_problem(s.path, f"{e.name}/{s.name}") if is_profile(s.path) else f"{e.name}/{s.name}/"] if b), None)
            else:
                bad = e.name + ("/" if e.is_dir(follow_symlinks=False) else "")
            if bad:
                why = " (criterion's benchmark baselines)" if bad.startswith("criterion") else ""
                return f"target/{bad}{why} is not cargo's output"
    except OSError as err:
        return f"could not look inside it ({err.strerror})"
    return None


def foreign_in_venv(folder):
    """Something in a venv no installed package put there, or None."""
    try:
        cfg_time = os.lstat(os.path.join(folder, "pyvenv.cfg")).st_mtime
        for a in ("activate", "activate.fish", "activate.csh", "activate.nu", "activate.ps1", "Activate.ps1"):
            p = os.path.join(folder, "bin", a)
            if os.path.lexists(p) and os.lstat(p).st_mtime > cfg_time + 120:
                return f"bin/{a} was changed after the venv was made"
    except OSError as err:
        return f"could not look inside it ({err.strerror})"
    recorded = set()
    for sp in __import__("glob").glob(os.path.join(__import__("glob").escape(folder), "lib*", "python*", "site-packages")):
        for d in os.listdir(sp):
            rec = None
            if d.endswith(".dist-info"):
                rec = os.path.join(sp, d, "RECORD")
            elif d.endswith(".egg-info"):
                rec = os.path.join(sp, d, "installed-files.txt")
            if not rec or not os.path.isfile(rec):
                continue
            base = sp if rec.endswith("RECORD") else os.path.join(sp, d)
            try:
                with open(rec, newline="", errors="surrogateescape") as f:
                    for row in csv.reader(f):
                        if row:
                            recorded.add(os.path.normpath(os.path.join(base, row[0])))
            except (OSError, csv.Error):
                return f"{tilde(rec)} could not be read"
    count = 0
    for root, dirs, files in os.walk(folder):
        rel_root = os.path.relpath(root, folder)
        dirs[:] = [d for d in dirs if not d.endswith((".dist-info", ".egg-info"))]
        for f in files + [d for d in dirs if os.path.islink(os.path.join(root, d))]:
            count += 1
            if count > VENV_MAX_FILES:
                return "too many files to check one by one"
            p = os.path.join(root, f)
            rel = os.path.normpath(os.path.join(rel_root, f))
            if rel in VENV_SCAFFOLD or p in recorded or f.endswith((".pyc", ".pyo")) and os.path.basename(root) == "__pycache__":
                continue
            if rel_root == "bin" and f.startswith(("python", "activate", "Activate", "deactivate", "pip", "pydoc")):
                continue
            if f in ("_virtualenv.py", "_virtualenv.pth", "distutils-precedence.pth") or (f.endswith(".pth") and f.startswith("_")):
                continue
            return f"{rel} was not installed by any package in it"
    return None


def last_change(repo, cands=()):
    """The newest of: a tracked or untracked (not ignored) file's modification (a deleted tracked file is a change
    now), the last commit, the last move of HEAD, the index, a build into a candidate folder, and the same in each
    linked worktree. None when git cannot tell."""
    now = time.time()
    newest = 0
    for args in (["ls-files", "-z"], ["ls-files", "-z", "-o", "--exclude-standard"]):
        r = git(repo, *args)
        if r.returncode != 0:
            return None
        for rel in r.stdout.split("\0"):
            if rel:
                try:
                    newest = max(newest, os.lstat(os.path.join(repo, rel)).st_mtime)
                except OSError:
                    return now  # a tracked file is gone: someone is working on it
    for wt in [repo] + linked_worktrees(repo):
        r = git(wt, "log", "-1", "--format=%ct")
        if r.stdout.strip().isdigit():
            newest = max(newest, int(r.stdout.strip()))
        r = git(wt, "reflog", "-1", "--date=unix", "--format=%gd")
        m = re.search(r"@\{(\d+)\}", r.stdout)
        if m:
            newest = max(newest, int(m.group(1)))
        gd = git(wt, "rev-parse", "--absolute-git-dir").stdout.strip()
        if gd:
            newest = max(newest, newest_mtime(os.path.join(gd, "index"), 0))
        if wt != repo:
            newest = max(newest, newest_mtime(wt, 1))
    for rel in cands:
        newest = max(newest, newest_mtime(os.path.join(repo, rel), 2))
    return newest


def linked_worktrees(repo):
    r = git(repo, "worktree", "list", "--porcelain")
    paths = [l[9:] for l in r.stdout.splitlines() if l.startswith("worktree ")]
    return [p for p in paths if os.path.realpath(p) != os.path.realpath(repo) and os.path.isdir(p)]


def worktree_link_into(repo, folder):
    """A link in a linked worktree (two levels deep) that points into folder: a worktree sharing node_modules."""
    real = os.path.realpath(folder)
    for wt in linked_worktrees(repo):
        for root, dirs, files in os.walk(wt):
            depth = root[len(wt):].count(os.sep)
            for n in dirs + files:
                p = os.path.join(root, n)
                if os.path.islink(p) and inside(os.path.realpath(p), real):
                    return tilde(p)
            dirs[:] = [d for d in dirs if depth < 1 and d != ".git" and not os.path.islink(os.path.join(root, d))]
    return None


def ignored_folders(repo):
    """Folders git reports as wholly ignored (`ls-files -o -i --directory`), relative, without the slash."""
    r = git(repo, "ls-files", "-z", "-o", "-i", "--exclude-standard", "--directory")
    if r.returncode != 0:
        return []
    return [e.rstrip("/") for e in r.stdout.split("\0") if e.endswith("/")]


def folder_problem(repo, rel):
    """Why a candidate folder is not removed, or None. Repeated right before removing it."""
    path = os.path.join(repo, rel)
    name = os.path.basename(rel)
    if os.path.islink(path) or not os.path.isdir(path):
        return "not a plain folder"
    if os.stat(path).st_dev != os.stat(repo).st_dev or mounts_within(path):
        return "a mount point is in it, or it is on another disk"
    # A repository between it and this one (a worktree, a nested project): not this repository's to judge.
    up = os.path.dirname(path)
    while up != repo and up.startswith(repo + "/"):
        if os.path.lexists(os.path.join(up, ".git")):
            return "inside another git repository"
        up = os.path.dirname(up)
    if git(repo, "check-ignore", "-q", "--", rel).returncode != 0:
        return "git does not ignore it"
    r = git(repo, "ls-files", "-z", "--", rel)
    if r.returncode != 0:
        return "git cannot list it"
    if r.stdout.strip("\0"):
        return "git tracks files inside it"
    r = run(["find", path, "-xdev", "-name", ".git", "-print", "-quit"], timeout=600)
    if r.returncode != 0 or r.stdout.strip():
        return f"holds a git repository ({tilde(os.path.dirname(r.stdout.strip()))})" if r.stdout.strip() else "could not look inside it"
    bad = foreign_in_target(path) if name == "target" else foreign_in_venv(path) if name in (".venv", "venv") else None
    if bad:
        return bad
    link = worktree_link_into(repo, path)
    if link:
        return f"{link} points into it"
    return None


def judge(repo, procs, refs, now):
    """(folders [(rel, command, caution)], why the repository is kept or None, [(rel, why)] folders kept)."""
    busy = procs.why_busy(repo)
    if busy:
        return [], busy, []
    where = refs.pointing_into(repo)
    if where:
        return [], f"{where} points into it", []
    cands = []
    for rel in ignored_folders(repo):
        name = os.path.basename(rel)
        if name not in NAMES:
            continue
        got = rebuild(os.path.join(repo, rel), name)
        if got:
            cands.append((rel, *got))
    if not cands:
        return [], None, []
    changed = last_change(repo, [c[0] for c in cands])
    if changed is None:
        return [], "git cannot read it", []
    if now - changed < QUIET_DAYS * DAY:
        return [], f"changed on {day(changed)}, less than {QUIET_DAYS} days ago", []
    go, kept = [], []
    for c in cands:
        why = folder_problem(repo, c[0])
        (kept.append((c[0], why)) if why else go.append(c))
    return go, None, kept


def item_id(repo, rels):
    key = os.path.realpath(repo) + "\0" + "\0".join(sorted(rels))
    return "build-" + hashlib.sha256(key.encode("utf-8", "surrogateescape")).hexdigest()[:12]


def survey():
    """{id: (repo, [(rel, command, caution)], [(rel, why)])}, and [(repo, why)] for repositories kept with build
    output in them."""
    procs, refs, now = Processes(), References(), time.time()
    go, keep = {}, []
    for repo in repositories():
        folders, why, kept = judge(repo, procs, refs, now)
        if folders:
            go[item_id(repo, [f[0] for f in folders])] = (repo, folders, kept)
        elif why and any(os.path.basename(r) in NAMES for r in ignored_folders(repo)):
            keep.append((repo, why))
        elif kept:
            keep.append((repo, "; ".join(f"{r}: {w}" for r, w in kept)))
    return go, keep


def dry_run():
    go, keep = survey()
    items = []
    for iid, (repo, folders, kept) in sorted(go.items(), key=lambda kv: kv[1][0]):
        total, parts = 0, []
        for rel, cmd, caution in folders:
            b = size(os.path.join(repo, rel))
            total += b or 0
            parts.append(f"{rel} ({human(b)}; {cmd}" + (f"; {caution}" if caution else "") + ")")
        if total < MIN_BYTES:
            continue
        changed = last_change(repo, [f[0] for f in folders])
        detail = (f"Build output in {tilde(repo)}, which has not changed since {day(changed)}: " + ", ".join(parts) +
                  ". git ignores each of these folders and tracks nothing in them, they hold only what their tool "
                  "writes, and the command after each one makes it again. Deleted for good, not to the Trash. A change "
                  "made by hand inside an installed package goes with them.")
        if kept:
            detail += " Kept here: " + "; ".join(f"{r} ({w})" for r, w in kept[:4]) + ("" if len(kept) <= 4 else " and more") + "."
        cmds = list(dict.fromkeys(c for _rel, c, _caution in folders if not c.startswith("made again")))
        items.append({"id": iid, "name": f"Build output in {tilde(repo)}", "bytes": total, "detail": detail,
                      "root": False, "permanent": True, "default": False,
                      "summary": short(", ".join(dict.fromkeys(os.path.basename(f[0]) for f in folders)) + ", made again by the build tool"),
                      "advice": "Fine to remove if you are not working on this project now.",
                      "from": f"Your project {tilde(repo)}, not changed since {day(changed)}.",
                      "lose": "Files a tool made from your code. Your code stays.",
                      "back": ("Build the project again: " + ", ".join(cmds[:3]) + "." if cmds
                               else "It comes back by itself when the project runs."),
                      "modified": int(changed)})
    if keep:
        print("build-output: kept: " + "; ".join(f"{tilde(r)} ({w})" for r, w in keep), file=sys.stderr)
    return {"items": items}


def clean(ids):
    if not ids:  # never everything at once: these items are permanent and go only when named
        return {"cleaned": [], "failed": []}
    go, _keep = survey()  # judged again: something may have changed since the dry run
    cleaned, failed = [], []
    for iid in ids:
        if iid not in go:
            failed.append({"id": iid, "error": "nothing to remove there now: the project or its folders changed since the list, or it is in use"})
            continue
        repo, folders, _kept = go[iid]
        # Deleting an earlier repository's gigabytes takes time: look at processes and references again now.
        why = Processes().why_busy(repo) or (lambda w: w and f"{w} points into it")(References().pointing_into(repo))
        if why:
            failed.append({"id": iid, "error": f"kept: {why}"})
            continue
        errors = []
        for rel, _cmd, _caution in folders:
            path = os.path.join(repo, rel)
            why = folder_problem(repo, rel)  # git check-ignore, mounts and contents again, right before
            if why:
                errors.append(f"{rel} kept: {why}")
                continue
            r = run(["rm", "-rf", "--one-file-system", "--", path], timeout=3600)
            if os.path.lexists(path):
                errors.append(f"{rel}: {r.stderr.strip() or 'still there'}")
            else:
                print(f"-> deleted {tilde(path)}", file=sys.stderr)
        if errors:
            failed.append({"id": iid, "error": "; ".join(errors)})
        else:
            cleaned.append(iid)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"build-output: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
