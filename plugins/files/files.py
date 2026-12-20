#!/usr/bin/env python3
"""penjing plugin: big files, duplicate files, and old downloads and screenshots in your home folder (contract: PLUGINS.md, "Care plugins").

  scan          {"big": [{path, bytes, modified}], "dups": [{bytes, paths: [{path, modified}]}], "files", "seconds",
                "old": [{"id": "downloads"|"screenshots", "folder", "days", "count", "bytes", "until", "items": [...]}]}
  trash PATH... move them to the Trash (gio trash), so they can be restored; {"trashed": [...], "failed": [...]}
  trash-old ID UNTIL  the same for a whole "old" group, only what is no newer than UNTIL (the group's "until")

Only the user's own files: hidden folders (app data, caches, the Trash) and build folders are skipped, since a file
moved out of them breaks an app. Duplicates: same size, then the same first 64 KB, then the same whole-file hash;
files are read in chunks, so memory stays small. PENJING_FILES_ROOT points it at another folder (tests).
"""
import hashlib, json, os, re, stat, subprocess, sys, time, urllib.parse
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import emit, mounts_within  # noqa: E402

ROOT = Path(os.environ.get("PENJING_FILES_ROOT", Path.home())).resolve()
SKIP = {"node_modules", "target", "__pycache__", "venv", "site-packages", "dist-packages", "build"}
BIG = 100 * 1024 * 1024
DUP_MIN = 1024 * 1024
SHOW = 30
OLD_DAYS = 30
OLD_SHOW = {"downloads": 200, "screenshots": 30}
HOME = os.path.realpath(os.path.expanduser("~"))
SHOT_DIRS = {"screenshots", "bildschirmfotos", "captures d’écran", "captures d'écran", "capturas de pantalla", "capturas de tela",
             "schermate", "schermafdrukken"}
SHOT_NAME = re.compile(r"(screen ?shot|bildschirmfoto|capture d.écran|captura de (pantalla|tela)|schermata|schermafdruk)", re.I)
PICTURE = (".png", ".jpg", ".jpeg", ".webp")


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
    emit({
        "root": str(ROOT),
        "files": len(files),
        "seconds": round(time.time() - t0, 1),
        "big": [{**show(f), "bytes": f[1]} for f in big],
        "dups": [{"bytes": g[0][1], "paths": [show(f) for f in sorted(g, key=lambda f: f[2])]} for g in dups[:SHOW]],
        "old": old(),
    })


# ---- old downloads and screenshots ------------------------------------------------------------------------------
# Age is when a file arrived or last changed, whichever is later (mtime, ctime). When it was last opened cannot be
# told: reading counts for every program, so a search or this plugin's own duplicate scan makes all files look used
# (19.12.2026: 81 of 81 downloads older than a month were "read" within three days).

def user_dir(name):
    """An XDG folder (DOWNLOAD, PICTURES): a real folder of the user's under the scanned one, not home itself."""
    try:
        r = subprocess.run(["xdg-user-dir", name], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=20)
        d = r.stdout.strip()
        if r.returncode != 0 or not os.path.isabs(d):
            return None
        real = os.path.realpath(d)
        st = os.stat(real)
    except (OSError, subprocess.SubprocessError):
        return None
    ok = stat.S_ISDIR(st.st_mode) and st.st_uid == os.getuid() and real != HOME and ROOT in Path(real).parents
    return real if ok and not any(x.startswith(".") for x in Path(real).relative_to(ROOT).parts) else None


def children(d):
    """(entry, lstat) of the user's own files and folders in d: no links, nothing hidden."""
    out = []
    try:
        for e in os.scandir(d):
            st = e.stat(follow_symlinks=False)
            if not e.name.startswith(".") and st.st_uid == os.getuid() and (stat.S_ISREG(st.st_mode) or stat.S_ISDIR(st.st_mode)):
                out.append((e, st))
    except OSError:
        pass
    return out


def arrived(st):
    return int(max(st.st_mtime, st.st_ctime))


def folder_of(path, dev):
    """(bytes, newest change) of a folder with all in it. None for one to leave alone: a project (.git), another disk
    inside, or a part that cannot be read."""
    size, newest, stack = 0, 0, [path]
    while stack:
        d = stack.pop()
        try:
            st = os.lstat(d)
            if st.st_dev != dev:
                return None
            newest = max(newest, arrived(st))
            for e in os.scandir(d):
                if e.name == ".git":
                    return None
                if e.is_dir(follow_symlinks=False):
                    stack.append(e.path)
                else:
                    st = e.stat(follow_symlinks=False)
                    size += st.st_size
                    newest = max(newest, arrived(st))
        except OSError:
            return None
    return size, newest


def pointers():
    """What the user's menu entries, commands, start files, services and desktop settings (the wallpaper) say, as one
    text: a program kept and run in Downloads never changes, and is not old."""
    cfg, share = os.path.join(HOME, ".config"), os.path.join(HOME, ".local/share")
    files = [os.path.join(HOME, f) for f in (".bashrc", ".bash_aliases", ".bash_profile", ".profile", ".zshrc")]
    files += [os.path.join(cfg, f) for f in ("dconf/user", "fish/config.fish", "plasma-org.kde.plasma.desktop-appletsrc")]
    out = []
    for d in (f"{share}/applications", f"{cfg}/autostart", f"{cfg}/systemd/user", f"{HOME}/.local/bin", f"{HOME}/bin"):
        try:
            files += [e.path for e in os.scandir(d)]
        except OSError:
            pass
    for f in files:
        try:
            if os.path.islink(f):
                out.append(os.path.realpath(f).encode("utf-8", "surrogateescape"))
            elif os.path.isfile(f) and os.path.getsize(f) < 4 << 20:
                with open(f, "rb") as h:
                    out.append(h.read())
        except OSError:
            pass
    return b"\n".join(out)


def pointed_at(path, text):
    """Whether the text names the path or something in it: whole, from ~ or $HOME, or as a link's address."""
    rel = os.path.relpath(path, HOME)
    b = path.encode("utf-8", "surrogateescape")
    if not any(n in text for n in (os.path.basename(b), urllib.parse.quote(os.path.basename(b)).encode())):
        return False   # the quick answer, for a folder with hundreds of screenshots
    forms = {b, urllib.parse.quote(b).encode()} | {(h + rel).encode("utf-8", "surrogateescape") for h in ("~/", "$HOME/", "${HOME}/", "%h/")}
    return any(re.search(re.escape(f) + rb"(?![\w.-])", text) for f in forms)


def old_items(group):
    """(folder, [(path, bytes, arrived, is a folder)]) of a group, oldest first."""
    # PENJING_FILES_NOW: a pretended time, for tests (a file's ctime cannot be set back).
    limit = float(os.environ.get("PENJING_FILES_NOW") or time.time()) - OLD_DAYS * 86400
    items = []
    if group == "downloads":
        top = user_dir("DOWNLOAD")
        for e, st in children(top) if top else []:
            if stat.S_ISREG(st.st_mode):
                items.append((e.path, st.st_size, arrived(st), False))
            elif (f := folder_of(e.path, st.st_dev)):
                items.append((e.path, f[0], f[1], True))
    elif group == "screenshots":
        top = user_dir("PICTURES")
        for e, st in children(top) if top else []:
            if stat.S_ISDIR(st.st_mode) and e.name.lower() in SHOT_DIRS:
                items += [(x.path, s.st_size, arrived(s), False) for x, s in children(e.path)
                          if stat.S_ISREG(s.st_mode) and x.name.lower().endswith(PICTURE)]
            elif stat.S_ISREG(st.st_mode) and SHOT_NAME.match(e.name) and e.name.lower().endswith(PICTURE):
                items.append((e.path, st.st_size, arrived(st), False))
    else:
        raise SystemExit(f"files plugin: no group {group}")
    items = [i for i in items if i[2] < limit]
    if items:
        text = pointers()
        items = [i for i in items if not pointed_at(i[0], text)]
    return top, sorted(items, key=lambda i: (i[2], i[0]))


def old():
    out = []
    for g in OLD_SHOW:
        top, items = old_items(g)
        if items:
            out.append({"id": g, "folder": top, "days": OLD_DAYS, "count": len(items), "bytes": sum(i[1] for i in items),
                        "until": items[-1][2],
                        "items": [{"path": p, "bytes": b, "modified": m, "folder": d} for p, b, m, d in items[:OLD_SHOW[g]]]})
    return out


def trash_old(group, until):
    """Moves what the list showed: nothing that came or changed later than its newest item can be among them."""
    paths = [i[0] for i in old_items(group)[1] if i[2] <= int(until)]
    done, failed = [], []
    for n in range(0, len(paths), 50):
        part = paths[n:n + 50]
        r = subprocess.run(["gio", "trash", "--", *part], capture_output=True, text=True, errors="replace")
        for p in part:
            if os.path.lexists(p):
                failed.append({"path": p, "error": (r.stderr.strip().splitlines() or ["gio trash failed"])[0]})
            else:
                done.append(p)
    emit({"trashed": done, "failed": failed})


def trash(paths):
    done, failed = [], []
    folders = None
    for p in paths:
        q = Path(p)
        # A folder only when it is, right now, one the "old downloads" list shows (its own checks, judged again).
        if q.is_dir() and not q.is_symlink():
            if folders is None:
                folders = {i[0] for i in old_items("downloads")[1] if i[3]}
            if str(q) in folders:
                if mounts_within(str(q)):  # gio trash moves or copies what is mounted inside, and an empty Trash deletes it
                    failed.append({"path": p, "error": "a disk or folder is mounted inside it; left alone"})
                    continue
                r = subprocess.run(["gio", "trash", "--", str(q)], capture_output=True, text=True)
                if r.returncode == 0 and not os.path.lexists(q):
                    done.append(p)
                else:
                    failed.append({"path": p, "error": r.stderr.strip() or "gio trash failed"})
                continue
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
    emit({"trashed": done, "failed": failed})


if __name__ == "__main__":
    sub = sys.argv[1] if len(sys.argv) > 1 else ""
    if sub == "scan":
        scan()
    elif sub == "trash" and len(sys.argv) > 2:
        trash(sys.argv[2:])
    elif sub == "trash-old" and len(sys.argv) == 4 and sys.argv[3].isdigit():
        trash_old(sys.argv[2], sys.argv[3])
    else:
        print(f"files plugin: unknown subcommand {sub}", file=sys.stderr)
        sys.exit(2)
