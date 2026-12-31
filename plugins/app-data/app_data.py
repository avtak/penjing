#!/usr/bin/env python3
"""penjing plugin: what the hidden folders in home hold, per app (contract: PLUGINS.md, "Care plugins").

  sizes      {"root", "seconds", "folders", "total", "apps": [{"id", "name", "bytes", "clearable", "about", "icon_name",
              "folders": [{"id", "path", "bytes", "kind", "clear", "hint"}]}]}
  clear ID   move one cache folder to the Trash; {"ok": true, "notes": [...]}

Sized: the folders in ~/.cache, ~/.config and ~/.local/share, each Flatpak app's folders in ~/.var/app/<id>, and every
other hidden folder in home (~/.claude, ~/.cargo). One `du` call under nice and idle I/O sizes them all, never
following links and staying on home's filesystem; a line "N of M folders: X so far" goes to stderr as it goes.
Folders are named by app: Flatpak ids and .desktop files, then a short list of known ones.

Clear is for caches only: a folder in ~/.cache, or the cache folder of a Flatpak app. It goes to the Trash (gio trash),
never deleted, and is refused while the app (or anything else) uses it. Settings (~/.config) and data (~/.local/share,
the rest) are shown, never offered: removing the app is the way to free those.
PENJING_APPDATA_ROOT points it at another home (tests).
"""
import json, os, re, shutil, subprocess, sys, time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import mounts_within  # noqa: E402

ROOT = Path(os.environ.get("PENJING_APPDATA_ROOT", Path.home())).absolute()
REAL = os.path.realpath(ROOT)  # what /proc and /proc/self/mounts show when home is reached through a link (/home -> /var/home)
SHOW = 100 * 1024 * 1024     # an app below this is not worth a row
FOLDER_MIN = 1024 * 1024     # inside an app, folders below this are left out
DATA = [Path.home() / ".local/share", *[Path(p) for p in os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(":") if p],
        Path.home() / ".local/share/flatpak/exports/share", Path("/var/lib/flatpak/exports/share")]

# Folder name (lowercase, no leading dot) -> (app name, process names). Where .desktop files do not say.
KNOWN = {
    "mozilla": ("Firefox", ["firefox"]),
    "ibus": ("Input method (IBus)", ["ibus-daemon", "ibus"]),
    "evolution": ("Evolution (mail, calendar)", ["evolution"]),
    "cargo": ("Rust (cargo)", ["cargo", "rustc"]),
    "rustup": ("Rust toolchains (rustup)", ["rustup", "cargo", "rustc"]),
    "npm": ("npm", ["npm", "node"]),
    "node-gyp": ("npm", ["npm", "node"]),
    "yarn": ("Yarn", ["yarn", "node"]),
    "pnpm": ("pnpm", ["pnpm", "node"]),
    "bun": ("Bun", ["bun"]),
    "deno": ("Deno", ["deno"]),
    "homebrew": ("Homebrew", ["brew", "ruby"]),
    "pip": ("pip (Python)", ["pip", "pip3"]),
    "uv": ("uv (Python)", ["uv"]),
    "pypoetry": ("Poetry (Python)", ["poetry"]),
    "huggingface": ("Hugging Face models", []),
    "torch": ("PyTorch models", []),
    "ollama": ("Ollama", ["ollama"]),
    "go-build": ("Go build cache", ["go"]),
    "gradle": ("Gradle", ["java", "gradle"]),
    "m2": ("Maven", ["java", "mvn"]),
    "android": ("Android SDK", ["adb", "java", "studio"]),
    "jetbrains": ("JetBrains IDEs", ["java"]),
    "vscode": ("Visual Studio Code", ["code"]),
    "code": ("Visual Studio Code", ["code"]),
    "vscode-shared": ("Visual Studio Code", ["code"]),
    "ms-playwright": ("Playwright browsers", []),
    "electron": ("Electron", []),
    "thumbnails": ("Thumbnails", []),
    "fontconfig": ("Font cache", []),
    "mesa_shader_cache": ("Graphics shader cache", []),
    "mesa_shader_cache_db": ("Graphics shader cache", []),
    "nvidia": ("NVIDIA shader cache", []),
    "tracker3": ("Search index (Tracker)", []),
    "localsearch": ("Search index", []),
    "gnome-software": ("Software", ["gnome-software"]),
    "steam": ("Steam", ["steam"]),
    "containers": ("Podman containers", ["podman", "conmon"]),
    "docker": ("Docker", ["docker"]),
    "gnome-boxes": ("Boxes", ["gnome-boxes"]),
    "libvirt": ("Virtual machines (libvirt)", ["qemu-system-x86_64", "virt-manager"]),
    "google-chrome": ("Google Chrome", ["chrome"]),
    "chromium": ("Chromium", ["chromium", "chrome"]),
    "brave-software": ("Brave", ["brave"]),
    "gemini": ("Gemini CLI", ["gemini"]),
    "codex": ("Codex", ["codex"]),
    "copilot": ("GitHub Copilot", []),
    "dotnet": (".NET", ["dotnet"]),
    "pub-cache": ("Dart packages (pub)", ["dart", "flutter"]),
    "dartserver": ("Dart analysis server", ["dart"]),
    "dart-tool": ("Dart", ["dart"]),
    "java": ("Java", ["java"]),
    "jdk": ("Java (JDK)", ["java"]),
    "flutter": ("Flutter", ["flutter", "dart"]),
    "gnupg": ("GnuPG keys", ["gpg-agent"]),
    "ssh": ("SSH keys", []),
    "penjing": ("Penjing", []),
}
# By path from home, before KNOWN: a name that means different apps in different places (~/.config/Claude is the
# desktop app, ~/.claude is Claude Code).
KNOWN_PATHS = {
    ".claude": ("Claude Code", ["claude"]),
    ".local/share/claude": ("Claude Code", ["claude"]),
    ".cache/claude": ("Claude Code", ["claude"]),
    ".cache/claude-cli-nodejs": ("Claude Code", ["claude"]),
    ".local/bin": ("Your own commands (~/.local/bin)", []),
    ".local/state": ("App state (~/.local/state)", []),
}
# A whole place, by path from home.
PLACES = {
    ".local/share/Trash": ("Trash", "Empty it under Cleanup to free this."),
    ".local/share/flatpak": ("Flatpak apps and runtimes (yours)", "Remove Flatpak apps you no longer use to free this."),
}


# What a thing is, in one sentence, by the name shown. An app with a menu entry says it itself (its Comment).
ABOUT = {
    "Hugging Face models": "AI models and datasets that programs downloaded from Hugging Face.",
    "PyTorch models": "AI models that PyTorch programs downloaded.",
    "Gradle": "Builds Android and Java projects. Keeps the libraries and Gradle versions your projects downloaded.",
    "Maven": "Builds Java projects. Keeps the libraries they downloaded.",
    "npm": "Installs JavaScript packages. Keeps what it downloaded.",
    "pnpm": "Installs JavaScript packages. Keeps one copy of each for all your projects.",
    "Yarn": "Installs JavaScript packages. Keeps what it downloaded.",
    "Bun": "Runs JavaScript and installs its packages.",
    "Deno": "Runs JavaScript and TypeScript.",
    "uv (Python)": "Installs Python, Python tools and packages.",
    "pip (Python)": "Installs Python packages. Keeps what it downloaded.",
    "Poetry (Python)": "Manages Python projects and their environments.",
    "Rust (cargo)": "Builds Rust programs. Keeps the libraries they downloaded, and the tools you installed.",
    "Rust toolchains (rustup)": "The Rust compilers installed here.",
    "Go build cache": "Parts of Go programs, kept so the next build is faster.",
    "Electron": "Copies of Electron, downloaded to build desktop apps.",
    "Playwright browsers": "Browsers that test programs and AI agents drive. Not the browser you use.",
    "Android SDK": "Tools and virtual phones to build and test Android apps.",
    "Dart packages (pub)": "Libraries that Flutter and Dart projects downloaded.",
    "Dart analysis server": "What your code editor keeps to check Dart code.",
    "Flutter": "Builds phone and desktop apps from one project.",
    "Java (JDK)": "Java, for building and running Java programs.",
    "Podman containers": "Small Linux systems and their images. See what can go under Cleanup.",
    "Docker": "Small Linux systems and their images.",
    "Virtual machines (libvirt)": "Whole computers that run inside this one.",
    "Flatpak apps and runtimes (yours)": "The Flatpak apps installed for you, and what they need to run.",
    "Your own commands (~/.local/bin)": "Programs you start by name in a terminal.",
    "Claude Code": "Your Claude Code chats, its settings and its installed versions.",
    "Gemini CLI": "Google's AI helper for the terminal, with its history.",
    "Codex": "OpenAI's coding helper, with its history.",
    "Search index (Tracker)": "What your desktop's search knows about your files.",
    "Search index": "What your desktop's search knows about your files.",
    "Software": "Pictures and descriptions of the apps in Software.",
    "Thumbnails": "Small previews of your pictures and videos.",
    "Graphics shader cache": "Prepared graphics, so games and apps start smoothly.",
    "NVIDIA shader cache": "Prepared graphics, so games and apps start smoothly.",
    "Font cache": "A list of your fonts, so apps start faster.",
    "Trash": "Files you deleted. They can still be restored.",
}
# A copy penjing (or the user) set aside beside an install: NAME.bak-VERSION-YYYYMMDD-HHMMSS.
BACKUP = re.compile(r"^(?P<app>.+)\.bak-(?P<ver>.+)-(?P<day>\d{8})-\d{6}$")


def tilde(p):
    return "~/" + str(Path(p).relative_to(ROOT))


def mounts():
    """Mount points under home (FUSE, gvfs, a second disk): never looked into, and never stat'ed (a dead one hangs)."""
    out = set()
    try:
        for line in Path("/proc/self/mounts").read_text().splitlines():
            m = re.sub(r"\\([0-7]{3})", lambda x: chr(int(x.group(1), 8)), line.split()[1])  # \040 is a space
            for base in {str(ROOT), REAL}:
                if m.startswith(base + "/"):
                    out.add(str(ROOT) + m[len(base):])
    except (OSError, IndexError):
        pass
    return out


def children(d, skip):
    """The entries of folder d that are real folders or files: no links, no mount points."""
    if str(d) in skip:
        return []
    try:
        st = os.lstat(d)
        if not os.path.isdir(d) or os.path.islink(d):
            return []
        entries = sorted(os.scandir(d), key=lambda e: e.name)
    except OSError:
        return []
    out = []
    for e in entries:
        if e.path in skip or e.is_symlink():
            continue
        try:
            if e.stat(follow_symlinks=False).st_dev == st.st_dev:
                out.append(Path(e.path))
        except OSError:
            continue
    return out


def targets():
    """[(path, kind)], siblings only, so du counts nothing twice. kind: cache, settings, data."""
    skip = mounts()
    out = []
    for p in children(ROOT / ".cache", skip):
        out.append((p, "cache"))
    for p in children(ROOT / ".config", skip):
        out.append((p, "settings"))
    for p in children(ROOT / ".local", skip):
        if p.name == "share":
            out += [(q, "data") for q in children(p, skip)]
        else:
            out.append((p, "data"))  # ~/.local/state, lib, bin
    for p in children(ROOT / ".var", skip):
        if p.name == "app" and p.is_dir():
            for app in children(p, skip):
                for q in children(app, skip):
                    out.append((q, "cache" if q.name == "cache" else "data"))
        else:
            out.append((p, "data"))
    for p in children(ROOT, skip):
        if p.name.startswith(".") and p.name not in (".cache", ".config", ".local", ".var") and p.is_dir():
            out.append((p, "data"))
    return out


def du(paths, quiet=False):
    """{path: bytes on disk}. One du for all, under nice and idle I/O; prints a running total to stderr unless quiet."""
    if not paths:  # du with no path sizes the current folder
        return {}
    cmd = ["du", "-s", "-x", "-P", "-B1", "-0", "--", *map(str, paths)]
    if shutil.which("ionice"):
        cmd = ["ionice", "-c3", *cmd]
    sizes, buf, total, last = {}, b"", 0, 0.0
    tty = sys.stderr.isatty()
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL) as proc:
        while True:
            chunk = proc.stdout.read1(65536)
            if not chunk:
                break
            buf += chunk
            *done, buf = buf.split(b"\0")
            for rec in done:
                size, _, path = rec.partition(b"\t")
                try:
                    sizes[os.fsdecode(path)] = int(size)
                    total += int(size)
                except ValueError:
                    continue
            now = time.time()
            if not quiet and now - last > 0.3:
                last = now
                print(f"{len(sizes)} of {len(paths)} folders: {human(total)} so far", end="\r" if tty else "\n", file=sys.stderr, flush=True)
    if tty and not quiet:
        print(" " * 60, end="\r", file=sys.stderr)
    return sizes


def human(b):
    for u in ("B", "KB", "MB", "GB", "TB"):
        if b < 1000 or u == "TB":
            return f"{b:.0f} {u}" if u in ("B", "KB") else f"{b:.1f} {u}"
        b /= 1024


def desktop_index():
    """{key: (name, desktop id, [process names])} from every .desktop file: its id, the id's last part,
    StartupWMClass and the command it runs, all lowercase."""
    idx, tiers = {}, [[], [], []]
    for d in DATA:
        apps = d / "applications"
        try:
            files = sorted(apps.glob("*.desktop"))
        except OSError:
            continue
        for f in files:
            try:
                text = f.read_text(errors="replace")
            except OSError:
                continue
            vals, group = {}, False
            for line in text.splitlines():
                if line.startswith("["):
                    group = line.strip() == "[Desktop Entry]"
                elif group and "=" in line:
                    k, v = line.split("=", 1)
                    vals.setdefault(k.strip(), v.strip())
            if "Name" not in vals:
                continue
            stem = f.name[:-len(".desktop")]
            exe = None
            words = vals.get("Exec", "").split()
            if words and words[0] == "env":
                words = [w for w in words[1:] if "=" not in w]
            if words and Path(words[0]).name == "flatpak" and "run" in words:
                exe = None  # a Flatpak: its id says enough
            elif words:
                exe = Path(words[0].strip('"')).name.lower()
            procs = [exe] if exe else []
            entry = (vals["Name"], stem, procs, vals.get("Comment", ""), vals.get("Icon", ""))
            hidden = vals.get("NoDisplay", "").lower() == "true"  # a link handler, not the app
            strong = [stem.lower(), stem.lower().rsplit(".", 1)[-1], vals.get("StartupWMClass", "").lower()]
            tiers[2 if hidden else 0] += [(k, entry) for k in strong]
            tiers[2 if hidden else 1] += [(exe or "", entry)]
    # The app's id and window class name a folder better than the command it runs.
    for k, entry in tiers[0] + tiers[1] + tiers[2]:
        if k and k not in idx:
            idx[k] = entry
    return idx


def name_of(path, kind, idx):
    """(group key, app name, process names, desktop id or None) for one folder."""
    rel = str(path.relative_to(ROOT))
    for place, (name, _) in PLACES.items():
        if rel == place:
            return name.lower(), name, [], None
    if rel in KNOWN_PATHS:
        name, procs = KNOWN_PATHS[rel]
        return name.lower(), name, procs, None
    parts = Path(rel).parts
    if parts[:2] == (".var", "app") and len(parts) >= 3:
        fid = parts[2]
        e = idx.get(fid.lower())
        return fid.lower(), (e[0] if e else fid), [], fid
    base = path.name
    if m := BACKUP.match(base):
        e = idx.get(m["app"].lower())
        return base.lower(), f"{e[0] if e else m['app']} {m['ver']}, the version before", [], None
    key = base.lower().lstrip(".")
    if key.endswith(".json") or key.endswith(".toml"):
        key = key.rsplit(".", 1)[0]
    if key in KNOWN:
        name, procs = KNOWN[key]
        e = idx.get(key) or next((idx[n] for n in procs if n in idx), None)  # mozilla: firefox.desktop
        return name.lower(), name, procs + (e[2] if e else []), (e[1] if e else None)
    e = idx.get(key)
    if e:
        return e[0].lower(), e[0], e[2] + [key], e[1]
    return key, base.lstrip(".") or base, [key], None


def entry_of(path, name, idx):
    """The menu entry of the app a folder belongs to, or None."""
    if m := BACKUP.match(path.name):
        return idx.get(m["app"].lower())
    if name == "Claude Code":   # no entry of its own: its maker's app
        return idx.get("claude")
    parts = path.relative_to(ROOT).parts
    key = (parts[2] if parts[:2] == (".var", "app") and len(parts) >= 3 else path.name.lstrip(".")).lower()
    procs = KNOWN.get(key, ("", []))[1]
    e = idx.get(key) or next((x for x in idx.values() if x[0] == name), None)
    # A known tool is drawn by a known sign: "java" may run any program, so only an app of that very name counts.
    return e or (next((idx[n] for n in procs if n in idx and idx[n][0] == name), None))


def about(path, name, idx):
    """One sentence on what this is, or ""."""
    if m := BACKUP.match(path.name):
        d = m["day"]
        return f"Kept from before the update on {d[6:]}.{d[4:6]}.{d[:4]}, as the way back. Cleanup offers it once it is safe to remove."
    if name in ABOUT:
        return ABOUT[name]
    e = entry_of(path, name, idx)
    return e[3] if e else ""


def hint(rel, kind):
    if rel in PLACES:
        return PLACES[rel][1]
    if kind == "cache":
        return "A cache: the app makes it again when needed. Clear moves it to the Trash."
    if kind == "settings":
        return "Settings and saved data: remove the app to free this."
    return "The app's own data: remove the app to free this."


def sizes():
    os.nice(19)  # stay out of the way of whatever else runs
    t0 = time.time()
    found = targets()
    got = du([p for p, _ in found])
    idx = desktop_index()
    apps = {}
    for p, kind in found:
        b = got.get(str(p))
        if b is None:
            continue
        key, name, _, _ = name_of(p, kind, idx)
        rel = str(p.relative_to(ROOT))
        a = apps.setdefault(key, {"id": key, "name": name, "bytes": 0, "clearable": 0, "about": safe(about(p, name, idx)), "folders": []})
        if not a.get("icon_name") and (e := entry_of(p, name, idx)):
            a["icon_name"] = safe(e[4])
        a["bytes"] += b
        # A name that is not UTF-8 is shown with a replacement character and never offered: its id would not round-trip.
        shown_rel = safe(rel)
        clear = clearable(rel) and shown_rel == rel and b > 0 and p.is_dir()
        if clear:
            a["clearable"] += b
        a["name"] = safe(a["name"])
        a["folders"].append({"id": shown_rel, "path": safe(str(p)), "bytes": b, "kind": kind, "clear": clear, "hint": hint(rel, kind)})
    shown = []
    for a in sorted(apps.values(), key=lambda a: -a["bytes"]):
        if a["bytes"] < SHOW:
            continue
        a["folders"] = sorted((f for f in a["folders"] if f["bytes"] >= FOLDER_MIN), key=lambda f: -f["bytes"])
        shown.append(a)
    print(json.dumps({
        "root": safe(str(ROOT)),
        "seconds": round(time.time() - t0, 1),
        "folders": len(got),
        "total": sum(got.values()),
        "apps": shown,
    }))


def safe(s):
    """s with any undecodable bytes (surrogate escapes) as U+FFFD, so the JSON stays valid."""
    return s.encode("utf-8", "surrogateescape").decode("utf-8", "replace")


def clearable(rel):
    """True only for a cache: ~/.cache/<name>, or ~/.var/app/<id>/cache. rel is a path from home."""
    parts = Path(rel).parts
    if not parts or any(x in ("", ".", "..") for x in parts) or "\0" in rel or rel != str(Path(*parts)):
        return False
    return (len(parts) == 2 and parts[0] == ".cache") or (len(parts) == 4 and parts[:2] == (".var", "app") and parts[3] == "cache")


def no_links(path):
    """Every part of path below ROOT is a real folder or file, on home's filesystem: a link could send the Trash elsewhere."""
    dev = os.lstat(ROOT).st_dev
    p = ROOT
    for part in path.relative_to(ROOT).parts:
        p = p / part
        st = os.lstat(p)
        if os.path.islink(p) or st.st_dev != dev:
            return False
    return True


def own_pids():
    me, uid = os.getpid(), os.getuid()
    for d in Path("/proc").iterdir():
        if d.name.isdigit() and int(d.name) != me:
            try:
                if d.stat().st_uid == uid:
                    yield d
            except OSError:
                continue


def proc_name(d):
    try:
        return (d / "comm").read_text().strip()
    except OSError:
        return "?"


def users(path, procs, desktop_id):
    """Why path is in use, or None: a process of yours with a file or its working folder in it, a process
    of the app by name, or the app's own scope (the desktop starts each app in one, as plugins/memory reads)."""
    real = os.path.realpath(path)  # /proc shows real paths
    inside = real + "/"
    names = {n.lower() for n in procs if n}
    for d in own_pids():
        links = []
        try:
            links.append(os.readlink(d / "cwd"))
        except OSError:
            pass
        try:
            for fd in os.scandir(d / "fd"):
                try:
                    links.append(os.readlink(fd.path))
                except OSError:
                    continue
        except OSError:
            pass
        try:  # files mapped into memory: a font or shader cache, a loaded library
            with open(d / "maps", errors="replace") as f:
                for x in f:
                    parts = x.split(None, 5)
                    if len(parts) == 6:
                        links.append(parts[5].strip())
        except OSError:
            pass
        if any(l == real or l.startswith(inside) for l in links):
            return f"{proc_name(d)} (process {d.name}) has files open in it"
        comm = proc_name(d).lower()
        try:
            argv0 = Path((d / "cmdline").read_bytes().split(b"\0")[0].decode(errors="replace")).name.lower()
        except OSError:
            argv0 = ""
        try:
            exe = Path(os.readlink(d / "exe")).name.lower()
        except OSError:
            exe = ""
        # The name itself or a helper of it (evolution-calendar-factory, firefox-bin); comm is cut at 15 characters.
        hit = next((n for n in names for x in (comm, argv0, exe) if x and (x == n or x.startswith(n + "-") or (len(x) == 15 and n.startswith(x)))), None)
        if hit:
            return f"{hit} is running (process {d.name})"
    if desktop_id:
        uid = os.getuid()
        slice_ = Path(f"/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/app.slice")
        esc = re.sub(r"[^A-Za-z0-9_.]", lambda m: "\\x%02x" % ord(m.group()), desktop_id)
        try:
            for cg in slice_.iterdir():
                if re.fullmatch(rf"app-(?:gnome-|flatpak-|kde-)?{re.escape(esc)}-\d+\.scope", cg.name) and scope_busy(cg):
                    return f"{desktop_id} is running"
        except OSError:
            pass
        if shutil.which("flatpak"):
            r = subprocess.run(["flatpak", "ps", "--columns=application"], capture_output=True, text=True)
            if desktop_id in r.stdout.split():
                return f"{desktop_id} is running"
    return None


def scope_busy(cg):
    """Any process in the scope or below it: Chrome keeps none in the scope itself, all in sub-cgroups."""
    for f in [cg / "cgroup.procs", *cg.rglob("cgroup.procs")]:
        try:
            if f.read_text().split():
                return True
        except OSError:
            continue
    return False


def fail(msg):
    print(msg, file=sys.stderr)  # the last line the window shows: no prefix
    sys.exit(1)


def clear(rel):
    if not clearable(rel):
        fail(f"{rel} is not a cache. Only folders in ~/.cache and a Flatpak app's cache folder can be cleared; "
             "settings and data go when the app is removed.")
    path = ROOT / rel
    try:
        if not no_links(path):
            fail(f"~/{rel} is a link or on another disk: left alone.")
    except OSError:
        fail(f"~/{rel} is not there.")
    if not path.is_dir():
        fail(f"~/{rel} is a file, not a cache folder: left alone.")
    if mounts_within(str(path)):  # gio trash moves or copies what is mounted inside, and an empty Trash deletes it
        fail(f"~/{rel} has a disk or folder mounted inside it: left alone.")
    _, name, procs, desktop_id = name_of(path, "cache", desktop_index())
    size = du([path], quiet=True).get(str(path), 0)  # before the check, so the app has no time to start in between
    why = users(path, procs, desktop_id)
    if why:
        fail(f"{name} is in use: {why}. Close it first.")
    r = subprocess.run(["gio", "trash", "--", str(path)], capture_output=True, text=True)
    if r.returncode != 0 or os.path.lexists(path):
        fail(r.stderr.strip() or f"gio trash could not move ~/{rel}")
    print(json.dumps({"ok": True, "notes": [
        f"~/{rel} ({human(size)}) is in the Trash. Empty the Trash to free the space."]}))


if __name__ == "__main__":
    sub = sys.argv[1] if len(sys.argv) > 1 else ""
    if sub == "sizes":
        sizes()
    elif sub == "clear" and len(sys.argv) == 3:
        clear(sys.argv[2])
    else:
        print(f"app-data plugin: unknown subcommand {sub}", file=sys.stderr)
        sys.exit(2)
