#!/usr/bin/env python3
"""Settings, data and cache folders of apps that are no longer installed, offered ONLY when that is proven. This
deletes user data, so when in doubt nothing is offered. Everything goes to the Trash (`gio trash`), never deleted.

Candidates: folders directly in ~/.cache, ~/.config, ~/.local/share (XDG_CACHE_HOME, XDG_CONFIG_HOME, XDG_DATA_HOME
honoured), ~/snap/<name>, and ~/.X in home only when app-data's KNOWN table names the app. ~/.var/app is the
flatpak-leftovers plugin's. A candidate is offered only when ALL hold:
  1 its owner is named with certainty: (a) Penjing's own history says it uninstalled an app whose package, Flatpak ID
    or snap name equals the folder name (any case; or the KNOWN table's program name for it); (b) the package manager's
    log says a package of exactly that name was removed: dnf (`dnf history info`), /var/log/dpkg.log*, /var/log/pacman.log
    (what is readable without root; the rest is skipped); (c) for ~/snap/<name>, the snap is not installed;
  2 it is installed under no source now: not an rpm/deb/pacman package of that name, not a Flatpak ID, not a snap, no
    desktop entry with that id or naming it in Exec, no command of that name on PATH. When a package list cannot be read,
    nothing is offered;
  3 no process has a file or its folder open inside it;
  4 nothing inside changed for 90 days (and nothing since the app was removed): bounded walk, newest mtime;
  5 the name is not on the denylist of shared and system names (DENY below);
  6 it is a real folder: no symlink, no mount point, no .git inside, and the walk was not cut off.
Cache folders come ticked, settings and data unticked ("look first"). Folders that qualify except that the owner cannot
be named are not listed one by one: one information row (no checkbox) when they add up to over 100 MB.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}   (every rule again)

Test hooks (env): PENJING_LEFTOVERS_HISTORY = a file with `penjing history --json` output (default: asks penjing, then
reads ~/.local/state/penjing/history*.jsonl); PENJING_LEFTOVERS_LOGS = a folder with dpkg.log*, pacman.log and
dnf-history.txt (output of `dnf history info`) used INSTEAD of /var/log and dnf. What is installed comes from rpm,
dpkg-query, pacman, flatpak and snap on PATH."""
import ast, glob, gzip, json, os, re, stat, subprocess, sys, time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import care_common as cc

HOME = os.path.realpath(os.path.expanduser("~"))
DAY = 86400
QUIET_DAYS = 90
INFO_MIN = 100 * 1024 * 1024
WALK_LIMIT = 300000
WALK_SECONDS = 20
PREFIX = "app-leftover:"
IN_CONTAINER = os.path.exists("/run/.containerenv") or os.path.exists("/.dockerenv")

# Shared or system names, never offered (lowercase; a trailing * is a prefix).
DENY = ["autostart", "systemd", "dconf", "gtk-*", "fontconfig", "pulse*", "pipewire*", "wireplumber", "mime",
        "applications", "icons", "fonts", "trash", "keyrings", "recently-used*", "gnome-*", "kde*", "user-dirs*",
        "flatpak", "containers", "nautilus", "evolution", "penjing*",
        # more: desktop services and data every session shares, secrets, search indexes, shader caches
        "menus", "mimeapps*", "session", "sound*", "backgrounds", "desktop-directories", "themes", "color*", "icc",
        "dbus*", "gvfs*", "goa-1.0", "folks", "glycin", "ibus*", "enchant", "procps", "cups", "alsa*", "fcitx*",
        "xdg*", "tracker*", "localsearch*", "thumbnails", "mesa*", "nvidia", "gstreamer*", "qt*", "ksycoca*",
        "gnupg", "ssh", "pki", "password-store", "keepassxc", "gcr", "evince", "appstream", "libdnf5", "dnf*",
        "snapd*", "snap", "xorg", "wayland*", "gdm", "mutter", "ostree", "toolbox", "distrobox", "bash*", "zsh*", "fish",
        "environment.d", "git", "pip", "uv", "npm", "pnpm", "cargo", "rustup", "go-build", "ccache", "sccache"]
DENY_RE = re.compile("^(" + "|".join(re.escape(d[:-1]) + ".*" if d.endswith("*") else re.escape(d) for d in DENY) + ")$")
KNOWN_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "app-data", "app_data.py")


def say(msg):
    print(f"app-leftovers: {msg}", file=sys.stderr)


def run(cmd, timeout=120):
    return cc.run(cmd, timeout=timeout, env={**os.environ, "LC_ALL": "C"})


def known_table():
    """app-data's KNOWN table, read as data (never run): {folder name lowercase: (app name, [process names])}."""
    try:
        tree = ast.parse(open(KNOWN_FILE, encoding="utf-8").read())
        for node in tree.body:
            if isinstance(node, ast.Assign) and any(getattr(t, "id", "") == "KNOWN" for t in node.targets):
                return ast.literal_eval(node.value)
    except (OSError, SyntaxError, ValueError):
        pass
    return {}


def xdg(var, default):
    v = os.environ.get(var, "")
    return os.path.realpath(v) if v.startswith("/") else os.path.join(HOME, default)


def denied(name):
    low = name.lower().lstrip(".")
    return bool(DENY_RE.match(low)) or low.startswith("penjing")


# ---------------------------------------------------------------- what is installed

def installed_names():
    """(lowercase names of everything installed, text of the fuzzy matching set) or None when a list cannot be read.
    Every package manager on PATH must answer; at least one must exist."""
    names, loose, asked = set(), set(), 0
    plan = [("rpm", ["rpm", "-qa", "--qf", "%{NAME}\\n"], lambda t: t.split()),
            ("dpkg-query", ["dpkg-query", "-W", "-f", "${Package}\\n"], lambda t: [x.split(":")[0] for x in t.split()]),
            ("pacman", ["pacman", "-Qq"], lambda t: t.split())]
    for tool, cmd, parse in plan:
        if not on_path(tool):
            continue
        r = run(cmd, 120)
        if r.returncode != 0:
            say(f"{tool} failed, nothing offered: {r.stderr.strip()[:200]}")
            return None
        asked += 1
        names |= {x.lower() for x in parse(r.stdout)}
    if not asked:
        say("no package manager (rpm, dpkg, pacman) answers, nothing offered")
        return None
    if on_path("flatpak"):
        r = run(["flatpak", "list", "--app", "--columns=application"])
        if r.returncode != 0:
            say(f"flatpak list failed, nothing offered: {r.stderr.strip()[:200]}")
            return None
        names |= {x.strip().lower() for x in r.stdout.splitlines() if x.strip()}
    if on_path("snap"):
        r = run(["snap", "list"])
        if r.returncode != 0:
            say(f"snap list failed, nothing offered: {r.stderr.strip()[:200]}")
            return None
        names |= {l.split()[0].lower() for l in r.stdout.splitlines()[1:] if l.split()}
    for d in glob.glob("/snap/*") + glob.glob("/var/lib/snapd/snap/*"):
        names.add(os.path.basename(d).lower())
    # Desktop entries: their id, and every word of Exec; Name, Icon and StartupWMClass only for the fuzzy check.
    dirs = [os.path.join(xdg("XDG_DATA_HOME", ".local/share"), "applications"),
            os.path.join(HOME, ".local/share/applications"), os.path.join(HOME, ".local/share/flatpak/exports/share/applications"),
            "/var/lib/flatpak/exports/share/applications"]
    dirs += [os.path.join(p, "applications") for p in os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(":") if p]
    for d in dict.fromkeys(dirs):
        for f in glob.glob(os.path.join(d, "**", "*.desktop"), recursive=True):
            names.add(os.path.basename(f)[:-8].lower())
            try:
                for line in open(f, errors="replace"):
                    if line.startswith("Exec="):
                        for w in line[5:].split():
                            if not w.startswith(("%", "-")) and "=" not in w:
                                names.add(os.path.basename(w).lower())
                    elif line.startswith(("Name=", "Icon=", "StartupWMClass=")):
                        loose.add(os.path.basename(line.split("=", 1)[1].strip()).lower())
            except OSError:
                pass
    # Commands on PATH, and what Penjing itself installed.
    for d in os.environ.get("PATH", "").split(":"):
        try:
            names |= {n.lower() for n in os.listdir(d or ".")}
        except OSError:
            pass
    # The same folders the engine reads (src/apps.rs search_path): PENJING_APPS_PATH (colon separated), the user's
    # own ~/.config/penjing/apps, and the built-in catalogue beside this plugin.
    apps = [d for d in os.environ.get("PENJING_APPS_PATH", "").split(":") if d]
    apps += [os.path.join(xdg("XDG_CONFIG_HOME", ".config"), "penjing", "apps"),
             os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "..", "apps")]
    for d in apps:
        try:
            names |= {n.lower().rsplit(".", 1)[0] for n in os.listdir(d)}
        except OSError:
            pass
    return names, loose | names


def on_path(tool):
    return any(os.access(os.path.join(d, tool), os.X_OK) for d in os.environ.get("PATH", "").split(":") if d)


# ---------------------------------------------------------------- proof that the app was removed

def penjing_history():
    """{lowercase package / app id / snap name: (unix time, "Penjing uninstalled system:foo")} of what Penjing removed."""
    text = None
    p = os.environ.get("PENJING_LEFTOVERS_HISTORY")
    if p:
        try:
            text = open(p, errors="replace").read()
        except OSError:
            return {}
    else:
        r = run(["penjing", "history", "1000", "--json"], 60)
        if r.returncode == 0:
            text = r.stdout
        else:
            state = os.environ.get("XDG_STATE_HOME") or os.path.join(HOME, ".local/state")
            rows = []
            for f in sorted(glob.glob(os.path.join(state, "penjing", "history*.jsonl"))):
                try:
                    rows += [json.loads(l) for l in open(f, errors="replace") if l.strip().startswith("{")]
                except (OSError, ValueError):
                    pass
            text = json.dumps({"history": rows})
    try:
        rows = json.loads(text).get("history", [])
    except (ValueError, AttributeError):
        return {}
    out = {}
    for row in rows:
        if row.get("result") != "done":
            continue
        for n in row.get("notes", []):
            m = re.match(r"uninstall ([a-z-]+:)?(\S+): removed", n)
            if m:
                t = int(row.get("unix") or 0)
                key = m.group(2).lower()
                if key not in out or t > out[key][0]:
                    out[key] = (t, f"Penjing uninstalled {(m.group(1) or '') + m.group(2)}")
    return out


def package_log_removals():
    """{lowercase package: (unix time or None, "dnf removed foo")} from the logs a user can read."""
    out = {}

    def put(name, t, how):
        name = name.lower()
        if name not in out or (t or 0) > (out[name][0] or 0):
            out[name] = (t, how)

    fake = os.environ.get("PENJING_LEFTOVERS_LOGS")
    logdir = fake or "/var/log"
    # dnf: one call for the whole history.
    text = None
    if fake:
        try:
            text = open(os.path.join(fake, "dnf-history.txt"), errors="replace").read()
        except OSError:
            pass
    elif on_path("dnf"):
        r = run(["nice", "-n", "19", "dnf", "history", "list"], 120)
        ids = [int(l.split()[0]) for l in r.stdout.splitlines() if l.strip()[:1].isdigit()] if r.returncode == 0 else []
        if ids:
            r = run(["nice", "-n", "19", "dnf", "history", "info", f"{min(ids)}..{max(ids)}"], 300)
            text = r.stdout if r.returncode == 0 else None
        if text is None:
            say("dnf history cannot be read here; dnf removals are not used as proof")
    if text:
        when = None
        for line in text.splitlines():
            m = re.match(r"\s*Begin time\s*:\s*(.+)", line)
            if m:
                when = parse_time(m.group(1))
                continue
            m = re.match(r"\s+(?:Remove|Removed|Erase)\s+(\S+)", line)
            if m:
                n = re.match(r"^(.+)-(?:\d+:)?[^-]+-[^-]+\.[A-Za-z0-9_]+$", m.group(1))
                if n:
                    put(n.group(1), when, f"dnf removed {n.group(1)}")
    for f in sorted(glob.glob(os.path.join(logdir, "dpkg.log*"))):
        try:
            opener = gzip.open if f.endswith(".gz") else open
            for line in opener(f, "rt", errors="replace"):
                m = re.match(r"^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d) (?:remove|purge) (\S+?)(?::\w+)? ", line)
                if m:
                    put(m.group(2), parse_time(m.group(1)), f"dpkg removed {m.group(2)}")
        except OSError:
            pass
    try:
        for line in open(os.path.join(logdir, "pacman.log"), errors="replace"):
            m = re.match(r"^\[(\d{4}-\d\d-\d\d)[T ](\d\d:\d\d)[^\]]*\] \[ALPM\] removed (\S+) ", line)
            if m:
                put(m.group(3), parse_time(f"{m.group(1)} {m.group(2)}:00"), f"pacman removed {m.group(3)}")
    except OSError:
        pass
    return out


def parse_time(s):
    s = s.strip()
    for fmt in ("%Y-%m-%d %H:%M:%S", "%a %b %d %H:%M:%S %Y", "%a %d %b %Y %H:%M:%S"):
        try:
            return int(time.mktime(time.strptime(s, fmt)))
        except ValueError:
            pass
    return None


# ---------------------------------------------------------------- the folders

def candidates(known):
    """[(id, kind, folder name, path)]"""
    out = []
    if IN_CONTAINER:  # the home is shared, but the packages and snaps are the container's: nothing here is proven gone
        return out
    for kind, base in (("cache", xdg("XDG_CACHE_HOME", ".cache")), ("config", xdg("XDG_CONFIG_HOME", ".config")),
                       ("share", xdg("XDG_DATA_HOME", ".local/share")), ("snap", os.path.join(HOME, "snap"))):
        try:
            names = sorted(os.listdir(base))
        except OSError:
            continue
        for n in names:
            out.append((f"{PREFIX}{kind}/{n}", kind, n, os.path.join(base, n)))
    try:
        for n in sorted(os.listdir(HOME)):
            if n.startswith(".") and n[1:].lower() in known:
                out.append((f"{PREFIX}home/{n}", "home", n, os.path.join(HOME, n)))
    except OSError:
        pass
    return out


def scan(path, cutoff):
    """Walk path (bounded, links not followed): ("ok", newest mtime) or (reason it must be left alone, None)."""
    newest = 0
    count, start, stack = 0, time.monotonic(), [path]
    while stack:
        d = stack.pop()
        try:
            newest = max(newest, os.lstat(d).st_mtime)
            if newest >= cutoff:
                return "changed within 90 days", None
            with os.scandir(d) as it:
                for e in it:
                    count += 1
                    if count > WALK_LIMIT or time.monotonic() - start > WALK_SECONDS:
                        return "too big to look through", None
                    if e.name == ".git":
                        return "holds a git repository", None
                    st = e.stat(follow_symlinks=False)
                    newest = max(newest, st.st_mtime)
                    if newest >= cutoff:
                        return "changed within 90 days", None
                    if stat.S_ISDIR(st.st_mode):
                        stack.append(e.path)
        except OSError:
            return "cannot be read", None
    return "ok", int(newest)


def owners(name, known):
    """The package names the folder name stands for: itself, and the KNOWN table's program for it."""
    low = name.lower().lstrip(".")
    out = {low}
    k = known.get(low)
    if k:
        app, procs = k
        if procs:
            out.add(procs[0].lower())
        if re.fullmatch(r"[A-Za-z0-9._-]+", app):
            out.add(app.lower())
    return out


def evaluate():
    """(proven, unknown): proven = {id: info dict}; unknown = [(bytes, name, path)] qualifying but not provable.
    None when what is installed cannot be told."""
    inst = installed_names()
    if inst is None:
        return None
    have, loose = inst
    known = known_table()
    hist, logs = penjing_history(), package_log_removals()
    cutoff = time.time() - QUIET_DAYS * DAY
    procs = None
    proven, unknown = {}, []
    for iid, kind, name, path in candidates(known):
        try:
            st = os.lstat(path)
        except OSError:
            continue
        if not stat.S_ISDIR(st.st_mode):  # also: a symlink is not a directory by lstat
            continue
        if denied(name):
            continue
        low = name.lower().lstrip(".")
        if low in have or any(o in have for o in owners(name, known)):
            continue
        # The owner.
        proof = None
        for o in sorted(owners(name, known)):
            if o in hist:
                t, how = hist[o]
                proof = (t, how)
                break
            if o in logs:
                t, how = logs[o]
                proof = (t, how)
                break
        if kind == "snap":
            proof = proof or (None, f"snap {name} is not installed")
        verdict, newest = scan(path, cutoff)
        if verdict != "ok":
            if proof:
                say(f"{cc.tilde(path)} kept: {verdict}")
            continue
        if cc.mounts_within(path) or os.path.ismount(path):
            say(f"{cc.tilde(path)} kept: a mount point")
            continue
        if proof and proof[0] and newest > proof[0] + DAY:
            say(f"{cc.tilde(path)} kept: changed after {proof[1]}")
            continue
        if procs is None:
            procs = cc.Processes()
        busy = procs.users(path)
        if busy:
            say(f"{cc.tilde(path)} kept: in use by {', '.join(sorted(busy)[:3])}")
            continue
        b = cc.size(path)
        if proof:
            proven[iid] = {"kind": kind, "name": name, "path": path, "proof": proof, "newest": newest, "bytes": b,
                           "ino": (st.st_dev, st.st_ino)}
        elif not any(len(low) >= 4 and (low in x or (len(x) >= 4 and x in low)) for x in loose):
            unknown.append((b or 0, name, path))
    return proven, unknown


def ago(t):
    d = int((time.time() - t) // DAY)
    if d < 60:
        return f"{max(d, 0)} days ago"
    return f"{d // 30} months ago" if d < 700 else f"{d // 365} years ago"


def dry_run():
    r = evaluate()
    if r is None:
        return {"items": []}
    proven, unknown = r
    items = []
    for iid, p in sorted(proven.items()):
        t, how = p["proof"]
        label = os.path.basename(p["path"]).lstrip(".")
        what = {"cache": "Cache", "config": "Settings", "share": "Data", "snap": "Data", "home": "Settings and data"}[p["kind"]]
        when = f"{how} on {cc.day(t)}" if t else how
        tail = "A cache: it is made again if the app comes back." if p["kind"] == "cache" else \
            "Settings and data go to the Trash and can be restored; look first."
        summ = f"{what} of {label}, removed {ago(t)}" if t else f"{what} of {label}, app removed"
        items.append({"id": iid, "name": f"{what} of {label}", "bytes": p["bytes"],
                      "detail": f"{cc.tilde(p['path'])}: {when}. Not installed under any source, not in use, untouched "
                                f"for {QUIET_DAYS} days. {tail}",
                      "root": False, "permanent": False, "default": p["kind"] == "cache",
                      "summary": cc.short(summ), "modified": p["newest"],
                      "advice": ("Clean it." if p["kind"] == "cache" else
                                 f"Fine to remove if you don't plan to use {label} again."),
                      "from": f"{label}, an app that is no longer installed.",
                      "lose": ("Only temporary files." if p["kind"] == "cache" else
                               f"What {label} saved for you: settings, and maybe files or logins."),
                      "back": "From the Trash, until it is emptied.",
                      "status": "App removed", "status_tone": "ok"})
    total = sum(b for b, _, _ in unknown)
    if total > INFO_MIN:
        top = sorted(unknown, reverse=True)[:5]
        items.append({"id": PREFIX + "unknown", "name": "Folders of apps Penjing cannot name", "bytes": total,
                      "detail": f"{len(unknown)} folders, {cc.human(total)} in all, untouched for {QUIET_DAYS} days, "
                                "whose app Penjing cannot prove is gone. Biggest: " +
                                "; ".join(f"{cc.tilde(p)} ({cc.human(b)})" for b, _, p in top) + ". Shown for information only.",
                      "root": False, "permanent": False, "info": True,
                      "advice": "Leave these, unless you know the app and it is gone.",
                      "from": "Apps Penjing doesn't know.",
                      "lose": "Penjing can't tell.",
                      "back": "Nothing is removed: Penjing only shows them.",
                      "summary": cc.short(f"{len(unknown)} folders whose app Penjing cannot name, {cc.human(total)} in all")})
    return {"items": items}


def clean(ids):
    r = evaluate()  # every rule again: the app may be back, the folder in use or touched since the list
    cleaned, failed = [], []
    for iid in ids:
        if r is None:
            failed.append({"id": iid, "error": "cannot tell what is installed; left alone"})
            continue
        p = r[0].get(iid)
        if not p:
            failed.append({"id": iid, "error": "no longer proven: the app is back, the folder is in use or was touched, or it is gone"})
            continue
        path = p["path"]
        try:
            now = os.lstat(path)
        except OSError:
            failed.append({"id": iid, "error": "no longer there"})
            continue
        if not stat.S_ISDIR(now.st_mode) or (now.st_dev, now.st_ino) != p["ino"]:
            failed.append({"id": iid, "error": "changed since it was looked at; left alone"})
            continue
        ok, err = cc.trash(path)
        if not ok:
            failed.append({"id": iid, "error": err})
            continue
        say(f"moved to the Trash: {path}")
        cleaned.append(iid)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        cc.emit(dry_run())
    elif sub == "clean":
        cc.emit(clean(argv[2:]))
    else:
        print(f"app-leftovers: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
