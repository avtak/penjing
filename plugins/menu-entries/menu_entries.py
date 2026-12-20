#!/usr/bin/env python3
"""Broken and duplicate app-menu entries in the user's own folders: ~/.local/share/applications and ~/.config/autostart
(XDG_DATA_HOME and XDG_CONFIG_HOME honoured), plus dead links in ~/.local/bin. System folders are only read, never offered.
Three kinds of item, all moved to the Trash (`gio trash`), never deleted:

  Broken     a Type=Application entry whose program does not exist (an absolute Exec path that is gone, a bare name not
             on PATH, or a TryExec that names a missing program). Ticked only on strong proof: a path under /usr, /opt
             or home whose disk is there (no fstab mount point above it unmounted, the nearest folder above it not
             empty), or flatpak saying the app is not installed. A bare name not on PATH, a path elsewhere (/mnt,
             /media, a second disk) or on a disk that may be unmounted is offered unticked. Entries that cannot be
             judged are never offered (sh/bash -c, a path with ~ or $, an unknown relative path, flatpak when flatpak
             cannot say). `flatpak run ID` is broken when `flatpak info ID` fails. The detail says when the file has the
             name of a system entry and so hides or replaces it in the menu.
  Duplicate  two visible entries in the application folders (user and system) that start the same program with the same
             arguments. Only a user file is offered, one per pair, unticked: a penjing-*.desktop file first, else the one
             without an Icon, else the older. Autostart entries are not compared (an app may rightly have both).
  Dead link  a symbolic link in ~/.local/bin whose target is gone. Ticked.

An entry with Hidden=true or NoDisplay=true whose program exists is the user hiding an app on purpose: never offered.
The Exec line is read like the engine does (src/installed.rs exec_program): quotes keep a word whole, `env VAR=x ...` is skipped.

PENJING_MENU_SYSTEM_DIRS (colon separated) replaces the system application folders (/usr/share/applications,
/usr/local/share/applications, Flatpak exports, /var/lib/snapd/desktop/applications); the tests use it.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import json, os, re, shutil, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import HOME, run, emit, human, inside, tilde, short, trash  # noqa: E402

DATA = os.environ.get("XDG_DATA_HOME") or os.path.join(HOME, ".local", "share")
CONF = os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config")
USER_APPS = os.path.join(DATA, "applications")
USER_AUTO = os.path.join(CONF, "autostart")
LOCAL_BIN = os.path.join(HOME, ".local", "bin")
SHELLS = {"sh", "bash", "dash", "zsh", "fish", "ksh"}


def system_dirs():
    env = os.environ.get("PENJING_MENU_SYSTEM_DIRS")
    if env is not None:
        return [d for d in env.split(":") if d]
    return ["/usr/local/share/applications", "/usr/share/applications",
            "/var/lib/flatpak/exports/share/applications", os.path.join(DATA, "flatpak", "exports", "share", "applications"),
            "/var/lib/snapd/desktop/applications"]


def read_entry(path):
    """The [Desktop Entry] keys as a dict (unlocalised), or None when the file is not a readable entry."""
    try:
        text = open(path, encoding="utf-8", errors="replace").read()
    except OSError:
        return None
    keys, inside = {}, False
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("["):
            inside = line == "[Desktop Entry]"
        elif inside and "=" in line and not line.startswith("#"):
            k, v = line.split("=", 1)
            keys.setdefault(k.strip(), v.strip())
    return keys or None


def words(exec_line):
    """The words of an Exec line, a quoted one kept whole (as exec_program in src/installed.rs)."""
    out, rest = [], exec_line.strip()
    while rest:
        if rest.startswith('"'):
            w, _, r = rest[1:].partition('"')
        else:
            parts = rest.split(None, 1)
            w, r = parts[0], parts[1] if len(parts) > 1 else ""
        out.append(w.replace("\\\\", "\\"))
        rest = r.lstrip()
    return out


def command(exec_line):
    """(program, arguments) after an `env VAR=value ...` prefix; ("", []) for an empty line."""
    ws = words(exec_line)
    if ws and (ws[0] == "env" or ws[0].endswith("/env")):
        i = 1
        while i < len(ws):
            if ws[i] in ("-u", "--unset"):
                i += 2
            elif "=" in ws[i] or ws[i].startswith("-"):
                i += 1
            else:
                break
        ws = ws[i:]
    return (ws[0], ws[1:]) if ws else ("", [])


def path_dirs():
    dirs = [d for d in os.environ.get("PATH", "").split(":") if d]
    # a session's PATH often has these although a plugin's may not: judging by the narrower one would offer working entries
    return dirs + [LOCAL_BIN, os.path.join(HOME, "bin"), "/usr/local/bin", "/usr/bin", "/bin", "/usr/local/sbin", "/usr/sbin", "/sbin",
                   "/snap/bin", "/var/lib/flatpak/exports/bin", os.path.join(DATA, "flatpak", "exports", "bin")]


def program_state(prog):
    """'ok', 'missing' or 'unknown' for one program name."""
    if not prog or any(c in prog for c in "$`~%*?"):
        return "unknown"
    if prog.startswith("/"):
        return "ok" if os.path.exists(prog) else "missing"
    if "/" in prog:
        return "unknown"
    return "ok" if any(os.path.exists(os.path.join(d, prog)) for d in path_dirs()) else "missing"


_flatpak = {}
# In a Toolbox or Distrobox the home folder is shared, but the programs and paths are the container's own: nothing
# there proves that a host program is gone.
IN_CONTAINER = os.path.exists("/run/.containerenv") or os.path.exists("/.dockerenv")
FLATPAK_ID = re.compile(r"^[A-Za-z_][A-Za-z0-9_-]*(\.[A-Za-z0-9_-]+){2,}$")
# The flatpak run options that take no value. Any other option, or one given as `--branch stable`, hides the ID.
FLATPAK_FLAGS = {"--devel", "--user", "--system", "--verbose", "-v", "--file-forwarding", "--sandbox", "--die-with-parent"}


def flatpak_app_id(args):
    """The app ID of `flatpak run [OPTIONS] ID [ARGS]`, or None when it cannot be told for sure."""
    if not args or args[0] != "run":
        return None
    for a in args[1:]:
        if a.startswith("-"):
            if "=" in a or a in FLATPAK_FLAGS:
                continue
            return None
        return a if FLATPAK_ID.match(a) else None
    return None


def flatpak_state(app_id):
    if app_id not in _flatpak:
        if IN_CONTAINER:
            _flatpak[app_id] = "unknown"
        elif not shutil.which("flatpak"):
            _flatpak[app_id] = "unknown"
        else:
            r = run(["flatpak", "info", app_id], timeout=60)
            _flatpak[app_id] = "ok" if r.returncode == 0 else ("missing" if r.returncode == 1 else "unknown")
    return _flatpak[app_id]


def judge(keys):
    """(state, missing program) for an entry: 'missing' only with proof."""
    if keys.get("Type") != "Application":
        return "unknown", None
    # A backslash outside quotes is an escape this reader does not know (`/opt/My\ App/run` is two words here).
    if "\\" in keys.get("Exec", "") or "\\" in keys.get("TryExec", ""):
        return "unknown", None
    tryexec = keys.get("TryExec", "")
    if tryexec and program_state(tryexec) == "missing":
        return "missing", tryexec
    prog, args = command(keys.get("Exec", ""))
    if not prog:
        return "unknown", None
    base = os.path.basename(prog)
    if base in SHELLS:
        return "unknown", None
    if base == "flatpak":
        app = flatpak_app_id(args) if program_state(prog) == "ok" else None
        if not app:
            return "unknown", None
        st = flatpak_state(app)
        return (st, app) if st != "ok" else ("ok", None)
    st = program_state(prog)
    return (st, prog) if st != "ok" else ("ok", None)


# Where a missing program is proof enough to tick its entry: the system's own folders and the home folder. Anywhere
# else (/mnt, /media, /run/media, /srv, a second disk) the program may only be on a disk that is not there now.
SURE_ROOTS = ("/usr", "/opt")


def fstab_mount_points():
    points = []
    try:
        for line in open("/etc/fstab", errors="replace"):
            parts = line.split()
            if len(parts) > 2 and not parts[0].startswith("#") and parts[1].startswith("/") and parts[1] != "/":
                points.append(os.path.normpath(re.sub(r"\\([0-7]{3})", lambda m: chr(int(m.group(1), 8)), parts[1])))
    except OSError:
        pass
    return points


def mounted_points():
    points = set()
    try:
        for line in open("/proc/self/mountinfo", errors="surrogateescape"):
            parts = line.split()
            if len(parts) > 4:
                points.add(re.sub(r"\\([0-7]{3})", lambda m: chr(int(m.group(1), 8)), parts[4]))
    except OSError:
        pass
    return points


def mount_absent(prog):
    """The program may be on a disk that is not mounted now: an fstab mount point above it is not mounted, or the
    nearest folder above it that exists is empty (what a mount point looks like with nothing on it)."""
    mounted = mounted_points()
    if any(inside(prog, mp) and mp not in mounted for mp in fstab_mount_points()):
        return True
    up = os.path.dirname(prog)
    while up != "/" and not os.path.isdir(up):
        up = os.path.dirname(up)
    try:
        return up != "/" and not os.listdir(up)
    except OSError:
        return True


def doubt(prog):
    """Why a missing program is not proof enough to tick its entry, or None when it is. A name not on PATH may be on
    the session's own PATH (set in .profile, a version manager's shims), which a plugin does not see."""
    if IN_CONTAINER:
        return "this runs inside a container, whose programs and paths are not the computer's"
    if not prog.startswith("/"):
        return "the command is not on the PATH Penjing sees, and your session may find it elsewhere"
    prog = os.path.normpath(prog)
    if not any(inside(prog, r) for r in (*SURE_ROOTS, os.path.normpath(HOME))):
        return "it is outside /usr, /opt and your home folder, perhaps on a disk that is not connected"
    if mount_absent(prog):
        return "its folder looks like a disk that is not mounted now"
    return None


def hidden(keys):
    return keys.get("NoDisplay", "").lower() == "true" or keys.get("Hidden", "").lower() == "true"


def desktop_files(folder):
    try:
        return sorted(n for n in os.listdir(folder) if n.endswith(".desktop"))
    except OSError:
        return []


def system_entries():
    """{file name: path} of the system entries (first folder wins, as the menu does)."""
    out = {}
    for d in system_dirs():
        for n in desktop_files(d):
            out.setdefault(n, os.path.join(d, n))
    return out


def stat_of(path):
    try:
        return os.lstat(path)
    except OSError:
        return None


def item(iid, name, path, detail, default, summary, status, tone):
    st = stat_of(path)
    return {"id": iid, "name": name, "bytes": st.st_size if st else None, "detail": detail, "root": False, "permanent": False,
            "default": default, "summary": short(summary), "modified": int(st.st_mtime) if st else None,
            "status": status[:24], "status_tone": tone,
            "advice": "Clean it." if default else "Fine to remove if you don't use it to start the app.",
            "from": f"{tilde(path)}, " + ("a shortcut to a command." if iid.startswith("menu-link:") else "an entry in your app menu or startup list."),
            "lose": "Only this shortcut. No app and no file of yours.",
            "back": "From the Trash, until it is emptied."}


def title(keys, fname):
    return short(f"Menu entry {keys.get('Name') or fname.removesuffix('.desktop')} ({fname})", 60)


def scan():
    """{item id: item dict}, everything that qualifies now."""
    items, system = {}, system_entries()
    broken = set()
    for tag, folder in (("apps", USER_APPS), ("autostart", USER_AUTO)):
        for n in desktop_files(folder):
            path = os.path.join(folder, n)
            if os.path.islink(path) and not os.path.exists(path):
                continue
            keys = read_entry(path)
            if not keys:
                continue
            state, prog = judge(keys)
            if state != "missing":
                continue
            broken.add(path)
            what = f"The program {tilde(prog) if prog.startswith('/') else prog} is not there"
            if tag == "apps" and n in system and read_entry(system[n]) is not None:
                shown = (read_entry(system[n]).get("Name") or n)
                what += (f". It hides the system's {shown} entry" if hidden(keys) else f". It replaces the system's {shown} entry")
            # flatpak itself said the app is not installed: proof. Otherwise the program's place decides.
            why = None if os.path.basename(command(keys.get("Exec", ""))[0]) == "flatpak" and not keys.get("TryExec") else doubt(prog)
            detail = f"{tilde(path)}: {what}, so it starts nothing. Moved to the Trash, so you can restore it."
            if why:
                detail += f" Not ticked: {why}."
            items[f"menu-entry:{tag}/{n}"] = item(f"menu-entry:{tag}/{n}", title(keys, n), path, detail, why is None,
                                                   f"Starts a program that is gone: {prog}",
                                                   "Program missing" if why is None else "Program not found", "ok" if why is None else "warn")
    items.update(duplicates(system, broken))
    try:
        links = sorted(os.listdir(LOCAL_BIN))
    except OSError:
        links = []
    for n in links:
        path = os.path.join(LOCAL_BIN, n)
        if os.path.islink(path) and not os.path.exists(path):
            iid = f"menu-link:{n}"
            target = os.path.join(LOCAL_BIN, os.readlink(path))
            # A target on a disk that is not mounted now is not gone: the same doubt as a menu entry's program.
            why = doubt(os.path.normpath(target))
            detail = f"{tilde(path)} points to {os.readlink(path)}, which is gone. Moved to the Trash."
            if why:
                detail += f" Not ticked: {why}."
            items[iid] = item(iid, short(f"Command link {n}", 60), path, detail, why is None,
                              "A command link whose target is gone", "Link dead" if why is None else "Target not found",
                              "ok" if why is None else "warn")
    return items


def duplicates(system, broken):
    """Effective, visible entries of the application folders (a user file replaces a system file of the same name)
    grouped by program and arguments; one user file offered per group."""
    effective = {}
    for n, p in system.items():
        effective[n] = (p, False)
    for n in desktop_files(USER_APPS):
        effective[n] = (os.path.join(USER_APPS, n), True)
    groups = {}
    for n, (path, user) in sorted(effective.items()):
        if path in broken:
            continue
        keys = read_entry(path)
        if not keys or keys.get("Type") != "Application" or hidden(keys):
            continue
        prog, args = command(keys.get("Exec", ""))
        if not prog or os.path.basename(prog) in SHELLS or program_state(prog) != "ok":
            continue
        real = os.path.realpath(prog if prog.startswith("/") else next(
            (os.path.join(d, prog) for d in path_dirs() if os.path.exists(os.path.join(d, prog))), prog))
        args = tuple(a for a in args if not (len(a) == 2 and a[0] == "%"))
        groups.setdefault((real, args), []).append((n, path, user, keys))
    out = {}
    for (real, _), members in groups.items():
        mine = [m for m in members if m[2]]
        if len(members) < 2 or not mine:
            continue
        pen = [m for m in mine if m[0].startswith("penjing-")]
        if pen and len(pen) < len(members):
            pick = pen[0]
        else:
            pick = min(mine, key=lambda m: (bool(m[3].get("Icon")), (stat_of(m[1]).st_mtime if stat_of(m[1]) else 0)))
        stays = next(m for m in members if m is not pick)
        iid = f"menu-entry:apps/{pick[0]}"
        detail = (f"{tilde(pick[1])} starts the same program as {stays[3].get('Name') or stays[0]} ({stays[0]}), which stays. "
                  "Moved to the Trash, so you can restore it.")
        out[iid] = item(iid, title(pick[3], pick[0]), pick[1], detail, False,
                        f"Starts the same program as {stays[3].get('Name') or stays[0]}", "Duplicate", "warn")
    return out


def dry_run():
    return {"items": sorted(scan().values(), key=lambda i: i["id"])}


def path_of(iid):
    if iid.startswith("menu-link:"):
        return os.path.join(LOCAL_BIN, iid[len("menu-link:"):])
    tag, _, n = iid[len("menu-entry:"):].partition("/")
    return os.path.join({"apps": USER_APPS, "autostart": USER_AUTO}.get(tag, "/nonexistent"), n)


def clean(ids):
    found = scan()  # judged again: a program may be back, an entry may have changed
    cleaned, failed = [], []
    for iid in ids:
        if iid not in found:
            failed.append({"id": iid, "error": "no longer qualifies (the program is back, or the file is gone); left alone"})
            continue
        path = path_of(iid)
        ok, err = trash(path)
        if ok:
            print(f"-> moved to the Trash: {path}", file=sys.stderr)
            cleaned.append(iid)
        else:
            failed.append({"id": iid, "error": err or "could not move it to the Trash"})
    if cleaned and shutil.which("update-desktop-database") and os.path.isdir(USER_APPS):
        run(["update-desktop-database", "-q", USER_APPS], timeout=60)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"menu-entries: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
