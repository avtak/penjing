#!/usr/bin/env python3
"""penjing plugin: big files and duplicate files in your home folder (contract: PLUGINS.md, "Care plugins").

  scan          {"big": [{path, bytes, modified}], "dups": [{bytes, paths: [{path, modified}]}], "files", "seconds"}
  trash PATH... move them to the Trash (gio trash), so they can be restored; {"trashed": [...], "failed": [...]}

Only the user's own files: hidden folders (app data, caches, the Trash) and build folders are skipped, since a file
moved out of them breaks an app. Duplicates: same size, then the same first 64 KB, then the same whole-file hash;
files are read in chunks, so memory stays small. PENJING_FILES_ROOT points it at another folder (tests).
"""
import hashlib, json, os, subprocess, sys, time
from pathlib import Path

ROOT = Path(os.environ.get("PENJING_FILES_ROOT", Path.home())).resolve()
SKIP = {"node_modules", "target", "__pycache__", "venv", "site-packages", "dist-packages", "build"}
BIG = 100 * 1024 * 1024
DUP_MIN = 1024 * 1024
SHOW = 30


def walk():
    """(path, size, mtime) of regular files, not following links, staying on one filesystem."""
    dev = ROOT.stat().st_dev
    stack = [ROOT]
    while stack:
        d = stack.pop()
        try:
            entries = list(os.scandir(d))
        except OSError:
            continue
        for e in entries:
            if e.name.startswith("."):
                continue
            try:
                if e.is_dir(follow_symlinks=False):
                    if e.name not in SKIP and e.stat(follow_symlinks=False).st_dev == dev:
                        stack.append(Path(e.path))
                elif e.is_file(follow_symlinks=False):
                    st = e.stat(follow_symlinks=False)
                    yield e.path, st.st_size, st.st_mtime
            except OSError:
                continue


def tail(path, n=64 * 1024):
    """Hash of the last n bytes: checkpoints of one size differ at the end, so most whole-file reads are skipped."""
    try:
        with open(path, "rb") as f:
            f.seek(max(0, os.path.getsize(path) - n))
            return hashlib.blake2b(f.read(n), digest_size=16).hexdigest()
    except OSError:
        return None


def digest(path, limit=None):
    h = hashlib.blake2b(digest_size=16)
    try:
        with open(path, "rb") as f:
            left = limit
            while True:
                chunk = f.read(1 << 20 if left is None else min(1 << 20, left))
                if not chunk:
                    break
                h.update(chunk)
                if left is not None:
                    left -= len(chunk)
                    if left <= 0:
                        break
    except OSError:
        return None
    return h.hexdigest()


def group(paths, key):
    out = {}
    for p in paths:
        k = key(p)
        if k is not None:
            out.setdefault(k, []).append(p)
    return [g for g in out.values() if len(g) > 1]


def scan():
    os.nice(19)  # stay out of the way of whatever else runs
    t0 = time.time()
    files = list(walk())
    big = sorted((f for f in files if f[1] >= BIG), key=lambda f: -f[1])[:SHOW]
    by_size = group([f for f in files if f[1] >= DUP_MIN], key=lambda f: f[1])
    dups = []
    for same_size in by_size:
        for same_start in group(same_size, key=lambda f: digest(f[0], 64 * 1024)):
            for same_end in group(same_start, key=lambda f: tail(f[0])):
                for same in group(same_end, key=lambda f: digest(f[0])):
                    dups.append(same)
    dups.sort(key=lambda g: -(g[0][1] * (len(g) - 1)))
    def show(f):
        # The project a file sits in (a folder with .git above it): copies there are often on purpose.
        proj, d = None, Path(f[0]).parent
        while d != ROOT and ROOT in d.parents:
            if (d / ".git").exists():
                proj = str(d.relative_to(ROOT))
                break
            d = d.parent
        return {"path": f[0], "modified": int(f[2]), "project": proj}
    print(json.dumps({
        "root": str(ROOT),
        "files": len(files),
        "seconds": round(time.time() - t0, 1),
        "big": [{**show(f), "bytes": f[1]} for f in big],
        "dups": [{"bytes": g[0][1], "paths": [show(f) for f in sorted(g, key=lambda f: f[2])]} for g in dups[:SHOW]],
    }))


def trash(paths):
    done, failed = [], []
    for p in paths:
        q = Path(p)
        # Only a regular file of the user's own, under the scanned folder: never a link, a folder or app data.
        try:
            real = q.resolve(strict=True)
        except OSError:
            failed.append({"path": p, "error": "not found"}); continue
        if q.is_symlink() or not real.is_file() or ROOT not in real.parents or any(x.startswith(".") for x in real.relative_to(ROOT).parts):
            failed.append({"path": p, "error": "not one of your own files under " + str(ROOT)}); continue
        r = subprocess.run(["gio", "trash", "--", str(real)], capture_output=True, text=True)
        if r.returncode == 0 and not real.exists():
            done.append(p)
        else:
            failed.append({"path": p, "error": r.stderr.strip() or "gio trash failed"})
    print(json.dumps({"trashed": done, "failed": failed}))


if __name__ == "__main__":
    sub = sys.argv[1] if len(sys.argv) > 1 else ""
    if sub == "scan":
        scan()
    elif sub == "trash" and len(sys.argv) > 2:
        trash(sys.argv[2:])
    else:
        print(f"files plugin: unknown subcommand {sub}", file=sys.stderr)
        sys.exit(2)
