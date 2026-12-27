#!/usr/bin/env python3
"""What known programs left in the temporary folder ($TMPDIR, else /tmp). On Fedora, Arch and others that folder is held
in memory, so what lies there takes memory from every program until the next start (3.3 GB of Node's cache, 27.12.2026).
Only the names in KNOWN, each documented or read in the program that makes it; anything else there is left alone and not
shown, as nobody can tell what it is. A row needs all of this:
- a real folder (no link) of this user, with no mount point inside;
- no process works in it or has a file of it open;
- for a build's folder (not a cache): the program that makes it does not run, and nothing in it changed for an hour.
Deleted for good, not moved to the Trash: the Trash would only move it to the disk. So nothing is ticked by itself.

clean --dry-run   {"items": [...]}       clean ID...   {"cleaned": [...], "failed": [...]}"""
import os, re, stat, sys, time

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import Processes, emit, human, mounts_within, newest_mtime, run, size  # noqa: E402

SMALLEST = 10 * 1024 * 1024   # smaller is not worth a row
QUIET = 3600                  # a build's folder: nothing changed in it for this long
UID = str(os.getuid())


def base36(n):
    out = ""
    while n:
        n, r = divmod(n, 36)
        out = "0123456789abcdefghijklmnopqrstuvwxyz"[r] + out
    return out or "0"


# id: (names in the temporary folder, what it is called, who makes it, the programs that must not run; empty for a cache,
#      which any program may lose at any time)
KNOWN = {
    "temp-node": (r"node-compile-cache|v8-compile-cache-" + UID, "Node.js cache", "Node.js, which runs JavaScript programs,", ()),
    "temp-tsx": (r"tsx-" + UID, "tsx cache", "tsx, a tool that runs TypeScript,", ()),
    "temp-jest": (r"jest_" + base36(os.getuid()), "Jest cache", "Jest, a tool that tests JavaScript,", ()),
    "temp-metro": (r"metro-cache", "Metro cache", "Metro, the builder of React Native apps,", ()),
    "temp-pnpm": (r"\.pnpm-store", "pnpm store", "pnpm, a JavaScript tool,", ("pnpm", "pnpx")),
    "temp-go": (r"go-build\d+", "Unfinished Go builds", "Go, a programming language,", ("go",)),
    "temp-cargo": (r"cargo-install[A-Za-z0-9]{6}", "Unfinished Rust builds", "Cargo, Rust's builder,", ("cargo", "rustc")),
}


def temp_folder():
    """The temporary folder, or None when it is not one: TMPDIR may be set to anything, home too."""
    path = os.path.realpath(os.environ.get("TMPDIR") or "/tmp")
    home = os.path.realpath(os.path.expanduser("~"))
    return None if path == "/" or home == path or home.startswith(path + "/") or not os.path.isdir(path) else path


def in_memory(path):
    """The folder is a tmpfs: what lies there is held in memory (or swap)."""
    best, kind = "", ""
    try:
        for line in open("/proc/self/mountinfo", errors="surrogateescape"):
            parts = line.split()
            mount, fstype = parts[4], parts[parts.index("-") + 1]
            if (path == mount or path.startswith(mount.rstrip("/") + "/")) and len(mount) >= len(best):
                best, kind = mount, fstype
    except (OSError, ValueError, IndexError):
        return False
    return kind == "tmpfs"


def mine(path):
    """A real folder of this user."""
    try:
        s = os.lstat(path)
    except OSError:
        return False
    return stat.S_ISDIR(s.st_mode) and s.st_uid == os.getuid()


def folders(tmp, iid):
    """The folders of one row: a known name, a real folder of this user, and nothing mounted inside."""
    pattern = re.compile(KNOWN[iid][0])
    found = [os.path.join(tmp, n) for n in sorted(os.listdir(tmp)) if pattern.fullmatch(n)]
    return [p for p in found if mine(p) and not mounts_within(p)]


def held(iid, paths, procs):
    """Why these folders cannot go now, or None."""
    makers = KNOWN[iid][3]
    if makers and procs.running(*makers):
        return f"{makers[0]} is running"
    for p in paths:
        why = procs.why_busy(p)
        if why:
            return why
    if makers and any(time.time() - newest_mtime(p, 2) < QUIET for p in paths):
        return "used in the last hour"
    return None


def row(iid, tmp, procs, memory):
    paths = folders(tmp, iid)
    total = sum(size(p) or 0 for p in paths)
    if total < SMALLEST:
        return None
    _pattern, name, maker, makers = KNOWN[iid]
    where = "This folder is held in memory, so it takes memory from your programs." if memory else "It takes space until it is cleared."
    again = "It is made again when it is needed." if not makers or iid == "temp-pnpm" else "A build that stopped left it. The next build starts a new one."
    out = {
        "id": iid, "name": f"Temporary: {name}", "bytes": total, "root": False, "permanent": True, "default": False,
        "summary": "Held in memory; made again when needed" if memory else "Left in the temporary folder; made again when needed",
        "detail": f"{', '.join(paths)}: {human(total)}. {where} {again} Deleted for good, not moved to the Trash.",
        "advice": "Clean it. It frees memory." if memory else "Clean it.",
        "from": f"{maker} left it in the temporary folder.",
        "lose": "Nothing of yours. The next start of such a program is a little slower.",
        "back": again, "modified": int(max(newest_mtime(p, 1) for p in paths)),
    }
    why = held(iid, paths, procs)
    if why:   # said on the row, before it is ticked: cleaning it now would be refused
        out.update(status="in use now" if why.startswith("in use") or len(why) > 24 else why, status_tone="warn")
    return out


def dry_run():
    tmp = temp_folder()
    if not tmp:
        return {"items": []}
    procs, memory = Processes(), in_memory(tmp)
    rows = [r for r in (row(i, tmp, procs, memory) for i in KNOWN) if r]
    return {"items": sorted(rows, key=lambda r: -r["bytes"])}


def clean_one(iid, tmp, procs):
    """Why it was not cleaned, or None."""
    paths = folders(tmp, iid)
    if not paths:
        return "nothing to remove there now"
    why = held(iid, paths, procs)
    if why:
        return f"{why}; try again later"
    errors = []
    for p in paths:
        # Looked at once more right before: what is deleted is a real folder of this user, on this file system only.
        if not mine(p) or mounts_within(p):
            errors.append(f"{p}: it changed since the list")
            continue
        r = run(["rm", "-rf", "--one-file-system", "--", p], timeout=1800)
        if os.path.lexists(p):
            errors.append(f"{p}: {(r.stderr.strip().splitlines() or ['still there'])[-1]}")
        else:
            print(f"-> deleted {p}", file=sys.stderr)
    return "; ".join(errors) or None


def clean(ids):
    tmp, cleaned, failed = temp_folder(), [], []
    procs = Processes() if ids else None
    for iid in ids:   # no ids: nothing, as no row is ticked by itself
        err = "unknown item" if iid not in KNOWN or not tmp else clean_one(iid, tmp, procs)
        if err:
            failed.append({"id": iid, "error": err})
        else:
            cleaned.append(iid)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    if argv[1:3] == ["clean", "--dry-run"]:
        emit(dry_run())
    elif argv[1:2] == ["clean"]:
        emit(clean(argv[2:]))
    else:
        print(f"temp-files: unknown subcommand {' '.join(argv[1:2])!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
