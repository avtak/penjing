#!/usr/bin/env python3
"""What updaters leave behind:
- Older app backups Penjing's github-release plugin made in ~/.local/opt and ~/.local/share (`<app>.bak-<version>-<YYYYMMDD>-<HHMMSS>`,
  src/apps.rs). The newest backup of each app always stays: it is the way back if the current version fails. An
  older one is offered when the current version has started since that newest backup was made (a process runs from
  the current install, started after it; each sighting is remembered in Penjing's state folder), or when it is older
  than 7 days. Only for apps a Penjing manifest installs there (its [install] path), never while the app's current
  install is missing, and never one a process runs from. To the Trash, one item each.
- Playwright browsers in ~/.cache/ms-playwright (or $PLAYWRIGHT_BROWSERS_PATH) that a newer, completely installed
  revision of the same browser replaced (only Playwright's own browser names: chromium, firefox, webkit ...; a
  profile folder such as playwright-mcp's is never touched), and that no Playwright still needs: every revision a
  playwright-core in the store's `.links` list or under home (node_modules, a venv's playwright) names stays. Without
  `.links` nothing is offered. To the Trash, one item for all.
- Pythons uv installed (`uv python list --only-installed`) that nothing uses: no uv tool, pipx or other venv under
  home (their pyvenv.cfg and bin/python; linked folders followed, 7 deep), no link in ~/.local/bin, no
  `.python-version` that pins its version, no running process. Unticked and marked for good (a venv outside home or
  deeper is not seen); removed with `uv python uninstall`, which does not use the Trash, and `uv python install`
  downloads one again.

clean --dry-run   {"items": [...]}       clean ID...   {"cleaned": [...], "failed": [...]}"""
import glob, hashlib, json, os, re, shutil, sys, time, tomllib

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import HOME, DAY, Processes, day, emit, human, inside, mounts_within, newest_mtime, run, short, size, tilde, trash  # noqa: E402

BACKUP_DAYS = 7
SHARE = os.path.join(HOME, ".local", "share")
# Where a Penjing manifest puts an app from an archive: ~/.local/opt since 0.3.7, ~/.local/share before.
PLACES = (os.path.join(HOME, ".local", "opt"), SHARE)


# --- app backups ---------------------------------------------------------------------------------------------------

def penjing_apps():
    """{folder in PLACES that a Penjing app manifest installs to: the app's id} (src/apps.rs search_path)."""
    cfg = os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config")
    dirs = [d for d in os.environ.get("PENJING_APPS_PATH", "").split(":") if d]
    dirs += [os.path.join(cfg, "penjing", "apps"),
             os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "apps")]
    found = {}
    for d in dirs:
        for f in glob.glob(os.path.join(glob.escape(d), "*.toml")):
            try:
                m = tomllib.load(open(f, "rb"))
                path, ident = m.get("install", {}).get("path", ""), m.get("id", "")
            except (OSError, tomllib.TOMLDecodeError, AttributeError):
                continue
            path = os.path.expanduser(path).rstrip("/") if isinstance(path, str) else ""
            if path and os.path.dirname(path) in PLACES:
                found.setdefault(path, ident if isinstance(ident, str) else "")
    return found


def state_dir():
    """This plugin's folder in Penjing's state folder: Penjing names it, and it is found the same way without."""
    base = os.environ.get("XDG_STATE_HOME") or ""
    base = base if os.path.isabs(base) else os.path.join(HOME, ".local", "state")
    return os.environ.get("PENJING_STATE") or os.path.join(base, "penjing", "old-versions")


def left_versions(ident):
    """The versions the user went back from, one a line (src/apps/back.rs): their copies are no way back."""
    try:
        if ident and "/" not in ident:
            return set(open(os.path.join(os.path.dirname(state_dir()), "github-release", ident + ".left")).read().split())
    except (OSError, UnicodeDecodeError):
        pass
    return set()


def seen_key(current):
    """An app's name in the state file: its folder's name in ~/.local/share, as always, else the whole path."""
    return os.path.basename(current) if os.path.dirname(current) == SHARE else current


def backup_stamp(name):
    """(app folder name, version, time made) for a name Penjing gives a backup, else None (src/apps.rs backup_stamp)."""
    m = re.fullmatch(r"(.+?)\.bak-(.+)-(\d{8})-(\d{6})", name)
    if not m or "/" in m.group(2) or not m.group(2):
        return None
    try:
        made = time.mktime(time.strptime(m.group(3) + m.group(4), "%Y%m%d%H%M%S"))
    except ValueError:
        return None
    return m.group(1), m.group(2), made


def state_file():
    return os.path.join(state_dir(), "seen-running.json")


def seen_running(procs, apps):
    """{seen_key: latest start of a process running from its current install}: what runs now, merged with what earlier
    looks saw (kept in Penjing's state folder, so closing the app between the list and Clean changes nothing). A
    later update makes a newer backup, so an older sighting no longer counts."""
    try:
        seen = {k: float(v) for k, v in json.load(open(state_file())).items()}
    except (OSError, ValueError, TypeError, AttributeError):
        seen = {}
    changed = False
    for current in apps:
        app = seen_key(current)
        if not os.path.isdir(current) or os.path.islink(current):
            continue
        real = os.path.realpath(current)
        starts = [r["start"] for r in procs.rows if r["exe"] and inside(r["exe"], real) and r["start"]]
        if starts and max(starts) > seen.get(app, 0):
            seen[app], changed = max(starts), True
    if changed:
        try:
            os.makedirs(os.path.dirname(state_file()), exist_ok=True)
            tmp = state_file() + ".tmp"
            json.dump(seen, open(tmp, "w"))
            os.replace(tmp, state_file())
        except OSError:
            pass
    return seen


def backups(procs, now):
    """[(path, app, version, made, why it may go)] for backups that can go, [(path, why kept)] for the rest."""
    by_app, ours = {}, penjing_apps()
    for place in PLACES:
        for p in glob.glob(os.path.join(glob.escape(place), "*.bak-*")):
            got = backup_stamp(os.path.basename(p))
            current = os.path.join(place, got[0]) if got else None
            if current in ours and os.path.isdir(p) and not os.path.islink(p):
                by_app.setdefault(current, []).append((got[2], p, got[1]))
    go, keep = [], []
    seen = seen_running(procs, by_app)
    for current, baks in sorted(by_app.items()):
        baks.sort()  # oldest first
        app = os.path.basename(current)
        newest_made = baks[-1][0]
        # The way back `penjing go-back` takes: the newest copy that is not a version the user went back from, nor one
        # whose version nobody knew ("old"). What is newer than it stays too. With no such copy, the newest stays.
        left = left_versions(ours[current])
        ways = [i for i, (_m, _p, v) in enumerate(baks) if v != "old" and v not in left]
        back = ways[-1] if ways else len(baks) - 1
        for i, (_m, p, v) in enumerate(baks[back:]):
            keep.append((p, "the newest backup: the way back if the current version fails" if i == 0 else
                         "the version you went back from" if v in left else "a newer backup than the way back"))
        baks = baks[:back + 1]
        if not os.path.isdir(current) or os.path.islink(current):
            keep += [(p, f"no current install at {tilde(current)}") for _m, p, _v in baks[:-1]]
            continue
        started = seen.get(seen_key(current), 0) > newest_made
        for made, p, ver in baks[:-1]:
            busy = procs.why_busy(p)
            if busy:
                keep.append((p, busy))
            elif started:
                go.append((p, app, ver, made, f"the current version has run since {day(newest_made)}"))
            elif now - made > BACKUP_DAYS * DAY:
                go.append((p, app, ver, made, f"made on {day(made)}, more than {BACKUP_DAYS} days ago"))
            else:
                keep.append((p, f"made on {day(made)}; offered after {BACKUP_DAYS} days or once the current version has run"))
    return go, keep


def backup_id(path):
    return "bak-" + hashlib.sha256(os.path.realpath(path).encode()).hexdigest()[:12]


# --- one look through home: venvs, .python-version pins, Playwright installs -----------------------------------------

SCAN_SKIP = {".git", "target", ".rustup", ".npm", ".gradle", ".m2", ".mozilla", ".steam", "Trash", ".Trash",
             "ms-playwright", ".dart_tool", ".pub-cache", ".var"}
SCAN_DEPTH = 7
SYSTEM = ("/proc", "/sys", "/dev", "/run", "/usr", "/etc", "/boot", "/var/lib", "/var/cache", "/snap", "/nix")
_SCAN = None


def scan_home():
    """{"venvs": {real Python path: [venvs]}, "pins": [files], "playwrights": [browsers.json], "unreadable": n}.
    Linked folders are followed (each real folder once, never into the system's); uv's cache and its Pythons are left
    out (uv makes those environments again)."""
    global _SCAN
    if _SCAN is not None:
        return _SCAN
    uv_cache = os.path.realpath(run(["uv", "cache", "dir"], timeout=30).stdout.strip() or os.path.join(HOME, ".cache", "uv"))
    uv_pythons = os.path.realpath(run(["uv", "python", "dir"], timeout=30).stdout.strip() or os.path.join(SHARE, "uv", "python"))
    out = {"venvs": {}, "pins": [], "playwrights": [], "unreadable": 0}
    seen = set()

    def other_disk(p, dev):
        try:
            other = os.stat(p).st_dev != dev
        except OSError:
            other = True
        if other:
            out["unreadable"] += 1  # said in the detail: "n could not be read"
        return other

    def error(_e):
        out["unreadable"] += 1

    home_dev = os.stat(HOME).st_dev
    for root, dirs, files in os.walk(HOME, followlinks=True, onerror=error):
        real = os.path.realpath(root)
        # Another disk (a network share, a NAS, a cloud folder mounted in home) is not walked: it can take minutes.
        if real in seen or real.startswith(SYSTEM) or inside(real, uv_cache) or inside(real, uv_pythons) or other_disk(real, home_dev):
            dirs[:] = []
            continue
        seen.add(real)
        if ".python-version" in files and root != HOME:
            out["pins"].append(os.path.join(root, ".python-version"))
        if "pyvenv.cfg" in files:
            homes = set()
            try:
                for line in open(os.path.join(root, "pyvenv.cfg"), errors="replace"):
                    k, _, v = line.partition("=")
                    if k.strip() in ("home", "executable", "base-executable") and v.strip():
                        homes.add(os.path.realpath(v.strip()))
            except OSError:
                out["unreadable"] += 1
            for exe in ("python", "python3"):
                p = os.path.join(root, "bin", exe)
                if os.path.lexists(p):
                    homes.add(os.path.realpath(p))
            for h in homes:
                out["venvs"].setdefault(h, []).append(root)
            out["playwrights"] += glob.glob(os.path.join(glob.escape(root), "lib*", "python*", "site-packages",
                                                         "playwright", "driver", "package", "browsers.json"))
            dirs[:] = []  # a venv's insides hold no other venv
            continue
        if os.path.basename(root) == "node_modules":
            nm = glob.escape(root)
            out["playwrights"] += glob.glob(os.path.join(nm, "playwright-core", "browsers.json"))
            out["playwrights"] += glob.glob(os.path.join(nm, ".pnpm", "playwright-core@*", "node_modules", "playwright-core", "browsers.json"))
            dirs[:] = []
            continue
        depth = root[len(HOME):].count(os.sep)
        dirs[:] = [d for d in dirs if d not in SCAN_SKIP and depth < SCAN_DEPTH]
    _SCAN = out
    return out


# --- Playwright ----------------------------------------------------------------------------------------------------

# Playwright's own browser folder names (registry/index.ts); anything else in the store is not a browser.
PW_BROWSERS = {"chromium", "chromium_headless_shell", "chromium_tip_of_tree", "chromium_tip_of_tree_headless_shell",
               "firefox", "firefox_beta", "webkit", "ffmpeg", "android", "winldd"}


def playwright_dir():
    d = os.environ.get("PLAYWRIGHT_BROWSERS_PATH") or os.path.join(HOME, ".cache", "ms-playwright")
    return d if d not in ("0",) and os.path.isdir(d) else None


def browsers_json(path, needed):
    data = json.load(open(path))
    for b in data.get("browsers", []):
        name = str(b.get("name", "")).replace("-", "_")
        revs = {str(b.get("revision", ""))} | {str(v) for v in (b.get("revisionOverrides") or {}).values()}
        needed |= {(name, r) for r in revs if r}


def playwright_needed(store):
    """{(browser, revision)} every Playwright still needs, or None when that cannot be told (then nothing goes):
    those in the store's .links list (one file per playwright-core that installed browsers) and those found in
    projects and venvs under home that never ran `playwright install`."""
    links = os.path.join(store, ".links")
    if not os.path.isdir(links):
        return None
    needed = set()
    for f in sorted(os.listdir(links)):
        try:
            pkg = open(os.path.join(links, f), errors="replace").read().strip()
        except OSError:
            return None
        if not pkg or not os.path.exists(pkg):
            continue  # that Playwright is gone: Playwright itself forgets it on its next install
        try:
            browsers_json(os.path.join(pkg, "browsers.json"), needed)
        except (OSError, ValueError, AttributeError):
            return None
    for path in scan_home()["playwrights"]:
        try:
            browsers_json(path, needed)
        except (OSError, ValueError, AttributeError):
            return None
    return needed


def playwright(procs):
    """(store, [(path, browser, rev)] that can go, [(path, why kept)], [newest folder of each browser]) or None."""
    store = playwright_dir()
    if not store:
        return None
    revs = {}
    for d in sorted(os.listdir(store)):
        m = re.fullmatch(r"([a-z][a-z0-9_\-]*?)-(\d+)", d)
        p = os.path.join(store, d)
        if m and m.group(1).replace("-", "_") in PW_BROWSERS and os.path.isdir(p) and not os.path.islink(p):
            revs.setdefault(m.group(1).replace("-", "_"), []).append((int(m.group(2)), p))
    needed = playwright_needed(store)
    if needed is None:
        return store, [], [(store, "which revisions the installed Playwrights need could not be told")], []
    complete = lambda p: os.path.isfile(os.path.join(p, "INSTALLATION_COMPLETE"))
    go, keep, newest = [], [], []
    for name, rs in revs.items():
        rs.sort()
        newest.append(rs[-1][1])
        for rev, p in rs[:-1]:
            busy = procs.why_busy(p)
            if (name, str(rev)) in needed:
                keep.append((p, "a Playwright needs it"))
            elif not complete(rs[-1][1]):
                keep.append((p, f"the newer {os.path.basename(rs[-1][1])} is not completely installed"))
            elif busy:
                keep.append((p, busy))
            elif mounts_within(p):
                keep.append((p, "a mount point is inside it"))
            else:
                go.append((p, name, rev))
    return store, go, keep, newest


def playwright_id(paths):
    return "playwright-" + hashlib.sha256("\0".join(sorted(paths)).encode()).hexdigest()[:8]


# --- uv Pythons ----------------------------------------------------------------------------------------------------

def venv_pythons():
    return scan_home()["venvs"]


def pins():
    """{version text: [files]} from .python-version files: uv's global one, home's, and each one under home."""
    out = {}
    files = [os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config"), "uv", ".python-version"),
             os.path.join(HOME, ".python-version")] + scan_home()["pins"]
    for f in files:
        try:
            for line in open(f, errors="replace"):
                v = line.split("#")[0].strip()
                if v:
                    out.setdefault(v, []).append(f)
        except OSError:
            pass
    return out


def pinned(pin, version, key):
    """A .python-version line asks for this Python: `3.12`, `3.12.14`, `cpython-3.12`, `cpython@3.12`, the key ..."""
    pin = pin.lower().strip()
    if pin == key.lower():  # the full key uv prints (cpython-3.12.1-linux-x86_64-gnu) is compared whole
        return True
    pin = pin.removeprefix("cpython").lstrip("-@")
    return version == pin or version.startswith(pin + ".")


def uv_pythons(procs):
    """[(key, version, folder)] that can go, [(key, why kept)]."""
    if not shutil.which("uv"):
        return [], []
    r = run(["uv", "python", "list", "--only-installed", "--output-format", "json"], timeout=60)
    base = os.path.realpath(run(["uv", "python", "dir"], timeout=30).stdout.strip() or "/nonexistent")
    try:
        rows = json.loads(r.stdout) if r.returncode == 0 else []
    except ValueError:
        rows = []
    managed = {}
    for row in rows:
        key = row.get("key", "")
        folder = os.path.join(base, key)
        if key and os.path.isdir(folder) and not os.path.islink(folder):
            managed[key] = (row.get("version", ""), os.path.realpath(folder))
    if not managed:
        return [], []
    venvs, pinned_files = venv_pythons(), pins()
    bin_links = []
    for d in (os.path.join(HOME, ".local", "bin"), os.path.join(HOME, "bin")):
        for n in os.listdir(d) if os.path.isdir(d) else []:
            p = os.path.join(d, n)
            if os.path.islink(p):
                bin_links.append((p, os.path.realpath(p)))
    go, keep = [], []
    for key, (version, folder) in sorted(managed.items()):
        users = sorted({v for h, vs in venvs.items() if inside(h, folder) for v in vs})
        links = [p for p, t in bin_links if inside(t, folder)]
        pins_ = [f for pin, fs in pinned_files.items() if pinned(pin, version, key) for f in fs]
        busy = procs.why_busy(folder, cwd=False)
        if users:
            keep.append((key, f"used by {len(users)} environment(s), e.g. {tilde(users[0])}"))
        elif links:
            keep.append((key, f"{tilde(links[0])} points to it"))
        elif pins_:
            keep.append((key, f"{tilde(pins_[0])} asks for it"))
        elif busy:
            keep.append((key, busy))
        else:
            go.append((key, version, folder))
    return go, keep


def uv_id(key):
    return "uv-python-" + re.sub(r"[^A-Za-z0-9._+-]", "_", key)


# --- the contract ----------------------------------------------------------------------------------------------------

def dry_run():
    procs, now = Processes(), time.time()
    items = []
    can_trash = bool(shutil.which("gio"))
    go, keep = backups(procs, now)
    for p, app, ver, made, why in go if can_trash else []:
        others = [k for k in keep if os.path.basename(k[0]).startswith(app + ".bak-")]
        detail = (f"The {app} install of version {ver}, set aside on {day(made)} when Penjing updated it. Offered "
                  f"because {why}. To the Trash, so it can be restored.")
        if others:
            detail += " Kept: " + "; ".join(f"{os.path.basename(k[0])} ({k[1]})" for k in others) + "."
        items.append({"id": backup_id(p), "name": f"Old {app} {ver} ({tilde(p)})", "bytes": size(p), "detail": detail,
                      "root": False, "permanent": False, "default": True,
                      "summary": short(f"Backup of {app} from before an update; the new one has run since"),
                      "advice": ("Clean it. You have used the newer version since." if why.startswith("the current version has run")
                                 else "Clean it, if the app still opens."),
                      "from": f"Penjing kept it when it updated {app} on {day(made)}.",
                      "lose": "Only this old version of the app. Your files and settings stay.",
                      "back": "From the Trash, until it is emptied.",
                      "modified": int(made)})
    pw = playwright(procs) if can_trash else None
    if pw and pw[1]:
        store, pgo, pkeep, newest = pw
        names = ", ".join(os.path.basename(p) for p, _n, _r in pgo)
        detail = (f"Browsers in {tilde(store)} that a newer revision replaced and no installed Playwright needs any "
                  f"more: {names}. Each browser's newest revision stays ({', '.join(os.path.basename(p) for p in sorted(newest))})" +
                  "".join(f", and {os.path.basename(p)} ({w})" for p, w in pkeep) +
                  ". To the Trash; `npx playwright install` fetches one again if a project asks for it.")
        items.append({"id": playwright_id([p for p, _n, _r in pgo]), "name": "Older Playwright browsers",
                      "bytes": sum(size(p) or 0 for p, _n, _r in pgo), "detail": detail, "root": False,
                      "permanent": False, "default": True,
                      "summary": "Playwright browsers that a newer revision replaced",
                      "advice": "Clean it. Newer ones are installed.",
                      "from": "Playwright, a tool that tests websites. These are not your own browsers.",
                      "lose": "Only old test browsers.",
                      "back": "From the Trash, or: npx playwright install",
                      "modified": int(max(newest_mtime(p, 0) for p, _n, _r in pgo))})
    ugo, ukeep = uv_pythons(procs)
    for key, version, folder in ugo:
        detail = (f"Python {version} that uv installed ({tilde(folder)}). No uv tool, pipx or other environment under "
                  "your home uses it, no link in ~/.local/bin points to it, and no .python-version asks for it. "
                  f"Removed for good with `uv python uninstall {key}` (not moved to the Trash); `uv python install "
                  f"{version}` downloads it again. Not ticked: a script or environment elsewhere may still use it.")
        n = scan_home()["unreadable"]
        detail += " Searched: folders under your home 7 deep, linked ones followed" + (f"; {n} could not be read" if n else "") + "."
        if ukeep:
            detail += " Kept: " + "; ".join(f"{k} ({w})" for k, w in ukeep) + "."
        items.append({"id": uv_id(key), "name": f"uv Python {version}", "bytes": size(folder), "detail": detail,
                      "root": False, "permanent": True, "default": False,
                      "summary": "A Python version that no project Penjing found uses",
                      "advice": "Fine to remove. If something misses it, install it again.",
                      "from": "uv, the Python tool, downloaded it.",
                      "lose": "Only this Python version. Your projects stay.",
                      "back": f"Run: uv python install {version}",
                      "modified": int(newest_mtime(folder, 0))})
    return {"items": items}


def clean(ids):
    procs, now = Processes(), time.time()
    if not ids:  # what `penjing clean` without names takes: the ticked ones
        ids = [i["id"] for i in dry_run()["items"] if i["default"]]
    cleaned, failed = [], []
    go_b = {backup_id(p): p for p, *_ in backups(procs, now)[0]}
    pw = playwright(procs)
    go_pw = {playwright_id([p for p, _n, _r in pw[1]]): [p for p, _n, _r in pw[1]]} if pw and pw[1] else {}
    go_uv = None
    for iid in ids:
        err = None
        if iid in go_b or iid in go_pw:
            if not shutil.which("gio"):
                err = "gio is missing, so nothing can go to the Trash"
            else:
                for p in [go_b[iid]] if iid in go_b else go_pw[iid]:
                    ok, e = trash(p)
                    if ok:
                        print(f"-> moved {tilde(p)} to the Trash", file=sys.stderr)
                    else:
                        err = f"{tilde(p)}: {e}"
                        break
        elif iid.startswith("uv-python-"):
            if go_uv is None:
                go_uv = {uv_id(k): (k, f) for k, _v, f in uv_pythons(procs)[0]}
            if iid not in go_uv:
                err = "nothing to remove there now (it is in use, or changed since the list)"
            else:
                key, folder = go_uv[iid]
                r = run(["uv", "python", "uninstall", key], timeout=600)
                listed = run(["uv", "python", "list", "--only-installed", "--output-format", "json"], timeout=60)
                try:
                    rows = json.loads(listed.stdout)
                except ValueError:
                    rows = []
                # Still installed: its folder, or a row of that key in uv's own folder (a system Python may share the key).
                still = os.path.isdir(folder) or any(
                    row.get("key") == key and inside(os.path.realpath(str(row.get("path", ""))), os.path.dirname(folder)) for row in rows)
                if r.returncode != 0 or still:
                    err = (r.stderr.strip().splitlines() or ["still installed"])[-1]
                else:
                    print(f"-> uv python uninstall {key}", file=sys.stderr)
        else:
            err = "nothing to remove there now (it changed since the list, or it is kept)"
        (failed.append({"id": iid, "error": err}) if err else cleaned.append(iid))
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"old-versions: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
