#!/usr/bin/env python3
"""Settings and data Flatpak apps leave in ~/.var/app/<ID> after they are removed. One cleanup item per folder whose
app ID no installation has (`flatpak list --app`, user and system, read fresh each time), never ticked by default:
reinstalling the app would have used them. Only real folders directly in ~/.var/app with a Flatpak app ID for a name;
links are left alone, and so is a folder a process of the user's has open. When `flatpak list` fails nothing is
offered, since then nothing says the app is gone. To the Trash (`gio trash`), never deleted; checked gone after.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import json, os, re, stat, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import emit, mounts_within  # noqa: E402

HOME = os.path.realpath(os.path.expanduser("~"))
VAR_APP = os.path.join(HOME, ".var", "app")
APP_ID_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_-]*(\.[A-Za-z0-9_-]+)+$")   # flatpak's own rule for an app ID
PREFIX = "flatpak-leftover:"


def run(cmd, timeout=120):
    try:
        return subprocess.run(cmd, capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL,
                              env={**os.environ, "LC_ALL": "C"}, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired) as e:
        return subprocess.CompletedProcess(cmd, 127, "", str(e))


def installed():
    """Every installed app ID (user, system and other system installations), or None when flatpak cannot say.
    Inside a container (toolbox, distrobox) the home is shared but the system installation is not the host's: there
    flatpak cannot say either (review)."""
    if os.path.exists("/run/.containerenv") or os.path.exists("/.dockerenv"):
        print("flatpak-leftovers: inside a container the host's Flatpak apps are not visible; nothing offered", file=sys.stderr)
        return None
    r = run(["flatpak", "list", "--app", "--columns=application"])
    if r.returncode != 0:
        print(f"flatpak-leftovers: flatpak list failed, nothing offered: {r.stderr.strip()}", file=sys.stderr)
        return None
    return {l.strip() for l in r.stdout.splitlines() if l.strip()}


def size(path):
    try:
        r = run(["du", "-sbx", "--", path])
        return int(r.stdout.split()[0])
    except (IndexError, ValueError):
        return None


def in_use(path):
    """A process of the user's working in the folder or with a file open in it: its name, else None."""
    inside = os.path.realpath(path) + os.sep
    uid = os.getuid()
    for pid in os.listdir("/proc"):
        if not pid.isdigit() or int(pid) == os.getpid():
            continue
        d = f"/proc/{pid}"
        try:
            if os.stat(d).st_uid != uid:
                continue
            links = [os.readlink(f"{d}/cwd")]
        except OSError:
            continue
        try:
            fds = os.listdir(f"{d}/fd")
        except OSError:
            fds = []  # it ended meanwhile, or is not ours to look into
        for fd in fds:
            try:
                links.append(os.readlink(f"{d}/fd/{fd}"))  # a descriptor closed meanwhile is no reason to skip the rest
            except OSError:
                pass
        if any((l + os.sep).startswith(inside) for l in links):
            try:
                return open(f"{d}/comm").read().strip() + f" (process {pid})"
            except OSError:
                return f"process {pid}"
    return None


def leftovers():
    """{item id: (app ID, path, lstat)} for folders whose app is not installed; None when flatpak cannot say."""
    have = installed()
    if have is None:
        return None
    out = {}
    try:
        entries = sorted(os.listdir(VAR_APP))
    except OSError:
        return out
    for name in entries:
        if not APP_ID_RE.fullmatch(name) or name in have:
            continue
        path = os.path.join(VAR_APP, name)
        try:
            st = os.lstat(path)
        except OSError:
            continue
        if stat.S_ISDIR(st.st_mode) and st.st_uid == os.getuid():
            out[PREFIX + name] = (name, path, st)
    return out


def changed(path, st):
    """Newest change of the folder or its entries one level down (the folders of an app: data, config, cache)."""
    newest = st.st_mtime
    try:
        for e in os.scandir(path):
            newest = max(newest, e.stat(follow_symlinks=False).st_mtime)
    except OSError:
        pass
    return int(newest)


def dry_run():
    items = []
    for iid, (app, path, st) in sorted((leftovers() or {}).items()):
        b = size(path)
        detail = (f"~/.var/app/{app}: settings and data of {app}, which is no longer installed; reinstalling it "
                  "would have used them. Moved to the Trash, so you can restore them.")
        items.append({"id": iid, "name": f"Leftovers of {app}", "bytes": b, "detail": detail,
                      "root": False, "permanent": False, "default": False,
                      "summary": "Settings and data of a Flatpak app that is no longer installed",
                      "advice": "Fine to remove if you don't plan to use this app again.",
                      "from": f"{app}, an app that is no longer installed.",
                      "lose": "What the app saved for you: settings, and maybe files or logins.",
                      "back": "From the Trash, until it is emptied.",
                      "modified": changed(path, st)})
    return {"items": items}


def clean(ids):
    found = leftovers()  # judged again: the app may have been installed since the dry run
    if found is None:
        return {"cleaned": [], "failed": [{"id": i, "error": "flatpak list failed: cannot tell the app is gone"} for i in ids]}
    cleaned, failed = [], []
    for iid in ids:  # no names: nothing, since every item is unticked by default
        if iid not in found:
            failed.append({"id": iid, "error": "nothing to move there now (the app is installed again, or the folder is gone)"})
            continue
        app, path, st = found[iid]
        user = in_use(path)
        if user:
            failed.append({"id": iid, "error": f"in use by {user}; left alone"})
            continue
        try:
            now = os.lstat(path)
        except OSError:
            failed.append({"id": iid, "error": "no longer there"})
            continue
        if not stat.S_ISDIR(now.st_mode) or (now.st_dev, now.st_ino) != (st.st_dev, st.st_ino):
            failed.append({"id": iid, "error": "changed since it was looked at; left alone"})
            continue
        if mounts_within(path):  # gio trash moves or copies what is mounted inside, and an empty Trash deletes it
            failed.append({"id": iid, "error": "a disk or folder is mounted inside it; left alone"})
            continue
        r = run(["gio", "trash", "--", path])
        if os.path.lexists(path):
            failed.append({"id": iid, "error": (r.stderr.strip() or "gio trash did not move it").splitlines()[-1]})
            continue
        print(f"-> moved to the Trash: {path}", file=sys.stderr)
        cleaned.append(iid)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"flatpak-leftovers: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
