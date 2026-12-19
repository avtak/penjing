#!/usr/bin/env python3
"""penjing plugin: memory per app, and a Stop for each (contract: PLUGINS.md, "Care plugins").

Desktops start every app in its own systemd scope (app-gnome-<id>-<pid>.scope, app-flatpak-..., app-<id>-...),
so the kernel already counts memory per app: memory.stat of that cgroup. "Memory" here is anon + shmem, the
RAM the app holds; file cache is left out, since the kernel drops it whenever RAM is needed.
Terminal tabs (ptyxis-spawn-*, vte-spawn-*) are named by what runs in them. The user's own services
(~/.config/systemd/user) are listed too. Stop is `systemctl --user stop`: the app gets SIGTERM, as on logout.
"""
import json, os, re, subprocess, sys
from pathlib import Path

UID = os.getuid()
APP_SLICE = Path(f"/sys/fs/cgroup/user.slice/user-{UID}.slice/user@{UID}.service/app.slice")
UNIT_DIR = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "systemd" / "user"
MIN_BYTES = 20 * 1024 * 1024  # smaller ones are not worth a row
DATA = [Path.home() / ".local/share", *[Path(p) for p in os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(":")],
        Path.home() / ".local/share/flatpak/exports/share", Path("/var/lib/flatpak/exports/share")]


def unescape(s):
    return re.sub(r"\\x([0-9a-f]{2})", lambda m: chr(int(m.group(1), 16)), s)


def stat(cg):
    vals = {}
    try:
        for line in (cg / "memory.stat").read_text().splitlines():
            k, v = line.split()
            vals[k] = int(v)
    except OSError:
        return 0
    return vals.get("anon", 0) + vals.get("shmem", 0)


def procs(cg):
    """Every process in the cgroup and its children: Chrome puts each tab in a sub-cgroup of its scope."""
    out = []
    for d in [cg, *[x for x in cg.rglob("*") if x.is_dir()]]:
        try:
            out += [int(p) for p in (d / "cgroup.procs").read_text().split()]
        except OSError:
            pass
    return out


def comm(pid):
    try:
        return Path(f"/proc/{pid}/comm").read_text().strip()
    except OSError:
        return ""


def desktop_name(app_id):
    """Name= from <app_id>.desktop, or None."""
    for d in DATA:
        f = d / "applications" / f"{app_id}.desktop"
        if f.is_file():
            group = False
            for line in f.read_text(errors="replace").splitlines():
                if line.startswith("["):
                    group = line == "[Desktop Entry]"
                elif group and line.startswith("Name="):
                    return line[5:].strip()
    return None


_windows = None


def window_name(app_id):
    """The app whose menu entry gives this as its window's name (StartupWMClass): a scope the app made itself is called
    so (antigravity-app beside Antigravity: one app shown twice, 19.12.2026)."""
    global _windows
    if _windows is None:
        _windows = {}
        for d in DATA:
            try:
                files = sorted((d / "applications").glob("*.desktop"))
            except OSError:
                continue
            for f in files:
                try:
                    main = f.read_text(errors="replace").split("[Desktop Entry]", 1)[-1].split("\n[", 1)[0]
                except OSError:
                    continue
                got = dict(l.split("=", 1) for l in main.splitlines() if "=" in l)
                if got.get("StartupWMClass") and got.get("Name"):
                    _windows.setdefault(got["StartupWMClass"].strip().lower(), got["Name"].strip())
    return _windows.get(app_id.lower())


def own_scope():
    """The scope this plugin runs in (the penjing window's), so it is never offered for stopping."""
    try:
        return Path(Path("/proc/self/cgroup").read_text().split("::", 1)[1].strip()).name
    except (OSError, IndexError):
        return ""


def apps():
    """{id: {"name", "units", "bytes", "detail"}}"""
    found, me = {}, own_scope()
    own_services = {f.name for f in UNIT_DIR.glob("*.service")} if UNIT_DIR.is_dir() else set()
    for cg in sorted(APP_SLICE.iterdir()) if APP_SLICE.is_dir() else []:
        unit = cg.name
        pids = procs(cg)
        if not pids or unit == me:
            continue
        m = re.fullmatch(r"app-(?:gnome-|flatpak-|kde-)?(.+?)-\d+\.scope", unit)
        if m:
            app_id = unescape(m.group(1))
            name = desktop_name(app_id) or window_name(app_id) or app_id
            key, detail = f"app:{name}", None
        elif re.fullmatch(r"(?:ptyxis|vte|kgx)-spawn-.+\.scope", unit):
            # A terminal tab: name it by what runs in it, the shell left out when something else runs.
            names = [c for c in dict.fromkeys(comm(p) for p in pids) if c]
            shown = [c for c in names if c not in ("bash", "zsh", "fish", "sh")] or names
            name, key, detail = f"Terminal: {', '.join(shown[:3])}", f"tab:{unit}", None
        elif unit in own_services:
            name = subprocess.run(["systemctl", "--user", "show", "-p", "Description", "--value", unit],
                                  capture_output=True, text=True).stdout.strip() or unit
            key, detail = f"svc:{unit}", f"Your background service ({unit})"
        else:
            continue  # the desktop's own parts: portals, keyring, calendar server
        a = found.setdefault(key, {"name": name, "units": [], "bytes": 0, "pids": 0, "detail": detail})
        a["units"].append(unit)
        a["bytes"] += stat(cg)
        a["pids"] += len(pids)
    return found


def human(b):
    for u in ("B", "KB", "MB", "GB"):
        if b < 1024 or u == "GB":
            return f"{b:.0f} {u}" if u in ("B", "KB") else f"{b:.1f} {u}"
        b /= 1024


def status():
    rows = []
    for key, a in sorted(apps().items(), key=lambda kv: -kv[1]["bytes"]):
        if a["bytes"] < MIN_BYTES:
            continue
        detail = a["detail"] or f"{a['pids']} process{'es' if a['pids'] != 1 else ''}"
        rows.append({"id": key, "name": a["name"], "bytes": a["bytes"], "detail": detail, "stop": True})
    try:
        mem = dict(l.split(":", 1) for l in Path("/proc/meminfo").read_text().splitlines())
        total = int(mem["MemTotal"].split()[0]) * 1024
        avail = int(mem["MemAvailable"].split()[0]) * 1024
        desc = f"{human(total - avail)} of {human(total)} in use. Apps over 20 MB, biggest first; file cache not counted."
    except (OSError, KeyError, ValueError):
        desc = "Apps over 20 MB, biggest first; file cache not counted."
    print(json.dumps({"group": "Memory", "description": desc, "items": rows}))


def stop(key):
    a = apps().get(key)
    if not a:
        print(f"memory: {key} is not running (or not one of yours)", file=sys.stderr)
        sys.exit(1)
    r = subprocess.run(["systemctl", "--user", "stop", *a["units"]], capture_output=True, text=True)
    if r.returncode != 0:
        print(r.stderr.strip(), file=sys.stderr)
        sys.exit(1)
    still = [u for u in a["units"] if (APP_SLICE / u).is_dir() and procs(APP_SLICE / u)]
    if still:
        print(f"memory: {a['name']} is still running ({', '.join(still)})", file=sys.stderr)
        sys.exit(1)
    note = f"{a['name']} stopped; {human(a['bytes'])} free again."
    if key.startswith("svc:"):
        note += " It starts again at the next login if it is switched on under Apps at startup."
    print(json.dumps({"ok": True, "notes": [note]}))


if __name__ == "__main__":
    sub = sys.argv[1] if len(sys.argv) > 1 else ""
    if sub == "status":
        status()
    elif sub == "stop" and len(sys.argv) == 3:
        stop(sys.argv[2])
    else:
        print(f"memory plugin: unknown subcommand {sub}", file=sys.stderr)
        sys.exit(2)
