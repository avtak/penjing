#!/usr/bin/env python3
"""Installers left in the download folder (`xdg-user-dir DOWNLOAD`) once their app is installed, and installer
images. Only the folder's own files are looked at (not its subfolders, not links, not hidden files, only the user's).

An installer counts only when its package is installed at the same or a newer version, read from the package's own
metadata, never from the file name (no code in the file runs, only its header is read):
- .rpm: `rpm -qp` (header only) against `rpm -q`, same name and architecture (or noarch), rpm's own version order;
- .deb: `dpkg-deb -f` against `dpkg-query` (installed, "ii"), `dpkg --compare-versions`;
- .flatpak bundle: the ref and commit inside it (GLib reads the bundle; nothing is installed) against
  `flatpak info` in the user and system installations: the same commit, or an installed commit at least as new;
- .AppImage: only when one of penjing's own app manifests (kind "appimage") installs that very app elsewhere and
  the installed file is byte for byte this one. An AppImage carries no version penjing can read without running it,
  so an older or newer download of the same app is left alone.
All of these are one item, ticked. ISO images (by their content, "CD001") are one item each, never ticked.
Everything goes to the Trash (`gio trash`), never deleted, and each file is checked to be gone afterwards.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import hashlib, json, os, re, shutil, stat, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import emit  # noqa: E402
from pathlib import Path

HOME = os.path.realpath(os.path.expanduser("~"))
ENV = {**os.environ, "LC_ALL": "C"}
NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._+-]*$")      # a package name as rpm and dpkg allow it
EVR_RE = re.compile(r"^[A-Za-z0-9._+~^:-]+$")              # a version, release or epoch
FLATPAK_ID_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_-]*(\.[A-Za-z0-9_-]+)+$")
ARCH_BRANCH_RE = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*")             # a ref's arch and branch: never an option
INSTALLERS = "installers-"   # + a hash of exactly the files listed, so clean moves only what the dry run showed


def run(cmd, timeout=60, fds=()):
    # errors="replace": a file name or package field that is not UTF-8 must not stop the whole plugin (review).
    try:
        return subprocess.run(cmd, capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL, env=ENV,
                              timeout=timeout, pass_fds=fds)
    except (OSError, subprocess.TimeoutExpired) as e:
        return subprocess.CompletedProcess(cmd, 127, "", str(e))


def safe(s):
    """s with any undecodable bytes as U+FFFD, so the JSON stays valid."""
    return s.encode("utf-8", "surrogateescape").decode("utf-8", "replace")


def human(b):
    for u in ("B", "KB", "MB", "GB"):
        if b < 1024 or u == "GB":
            return f"{b:.0f} {u}" if u == "B" else f"{b:.1f} {u}"
        b /= 1024


def download_dir():
    """The XDG download folder: a real folder of the user's, not home itself (where xdg-user-dir points when the
    folder is not set: then nothing is looked at)."""
    r = run(["xdg-user-dir", "DOWNLOAD"])
    d = r.stdout.strip()
    if r.returncode != 0 or not d or not os.path.isabs(d):
        return None
    real = os.path.realpath(d)
    try:
        st = os.stat(real)
    except OSError:
        return None
    if real in (HOME, "/") or not stat.S_ISDIR(st.st_mode) or st.st_uid != os.getuid():
        return None
    return real


def files(folder):
    """(path, lstat) of the folder's own regular files: not hidden, not links, the user's own."""
    out = []
    try:
        entries = list(os.scandir(folder))
    except OSError:
        return out
    for e in entries:
        if e.name.startswith("."):
            continue
        try:
            st = os.lstat(e.path)
        except OSError:
            continue
        if stat.S_ISREG(st.st_mode) and st.st_uid == os.getuid():
            out.append((e.path, st))
    return sorted(out)


def head(path, n=0x8006):
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError:
        return b""
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            return b""
        return os.pread(fd, n, 0)
    except OSError:
        return b""
    finally:
        os.close(fd)


def kind(path, h):
    """What the file is, by its content: rpm, deb, appimage, iso; a Flatpak bundle has no magic, so its name and
    then its content (a ref inside) decide."""
    if h[:4] == b"\xed\xab\xee\xdb":
        return "rpm"
    if h[:8] == b"!<arch>\n" and h[8:21] == b"debian-binary":
        return "deb"
    if h[:4] == b"\x7fELF" and h[8:11] == b"AI\x02":
        return "appimage"
    if h[0x8001:0x8006] == b"CD001":
        return "iso"
    if path.endswith(".flatpak"):
        return "flatpak"
    return None


# ---- rpm -------------------------------------------------------------------------------------------------------

def rpm_vercmp(a, b):
    """rpm's own order of two (epoch, version, release): -1, 0, 1; None when it cannot say."""
    try:
        import rpm  # python3-rpm, on every Fedora
        return rpm.labelCompare(a, b)
    except ImportError:
        pass
    if not all(EVR_RE.fullmatch(x) for x in (*a, *b)):
        return None
    ea, eb = f"{a[0]}:{a[1]}-{a[2]}", f"{b[0]}:{b[1]}-{b[2]}"
    r = run(["rpm", "--eval", f'%{{lua: print(rpm.vercmp("{ea}", "{eb}"))}}'])
    try:
        return int(r.stdout.strip())
    except ValueError:
        return None


QF = "%{NAME}\\t%{EPOCHNUM}\\t%{VERSION}\\t%{RELEASE}\\t%{ARCH}\\t%{SOURCEPACKAGE}\\n"


class Opened:
    """The surveyed file, opened without following links and checked to be the same file (device, inode), as
    /proc/self/fd/N for tools: rpm expands * ? [ ] in a path itself (`data[1].rpm` read `data1.rpm`; review), and a
    file swapped after the survey is not read."""
    def __init__(self, path, st):
        self.fd = None
        try:
            fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        except OSError:
            return
        now = os.fstat(fd)
        if stat.S_ISREG(now.st_mode) and (now.st_dev, now.st_ino) == (st.st_dev, st.st_ino):
            self.fd = fd
        else:
            os.close(fd)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.fd is not None:
            os.close(self.fd)

    @property
    def path(self):
        return f"/proc/self/fd/{self.fd}"


def rpm_match(path, st):
    """'name V-R (installed: V-R)' when the package in the file is installed at the same or a newer version."""
    with Opened(path, st) as f:
        if f.fd is None:
            return None
        r = run(["rpm", "-qp", "--nosignature", "--nodigest", "--qf", QF, f.path], fds=(f.fd,))
    lines = r.stdout.splitlines()
    if r.returncode != 0 or len(lines) != 1:
        return None
    f = lines[0].split("\t")
    if len(f) != 6 or f[5] not in ("", "(none)") or not NAME_RE.fullmatch(f[0]):   # a source package installs nothing
        return None
    name, fevr, farch = f[0], (f[1], f[2], f[3]), f[4]
    r = run(["rpm", "-q", "--qf", QF, name])
    if r.returncode != 0:
        return None
    for line in r.stdout.splitlines():
        g = line.split("\t")
        if len(g) != 6 or g[0] != name:
            continue
        if not (g[4] == farch or "noarch" in (g[4], farch)):
            continue
        c = rpm_vercmp((g[1], g[2], g[3]), fevr)
        if c is not None and c >= 0:
            return f"{name} {g[2]}-{g[3]} is installed" + (" (newer)" if c > 0 else "")
    return None


# ---- deb -------------------------------------------------------------------------------------------------------

def deb_match(path, st):
    if not (shutil.which("dpkg-deb") and shutil.which("dpkg-query")):
        return None
    with Opened(path, st) as f:
        if f.fd is None:
            return None
        r = run(["dpkg-deb", "-f", f.path, "Package", "Version", "Architecture"], fds=(f.fd,))
    if r.returncode != 0:
        return None
    fields = dict(l.split(": ", 1) for l in r.stdout.splitlines() if ": " in l)
    name, ver, arch = fields.get("Package", ""), fields.get("Version", ""), fields.get("Architecture", "")
    if not NAME_RE.fullmatch(name) or not EVR_RE.fullmatch(ver):
        return None
    r = run(["dpkg-query", "-W", "-f", "${db:Status-Abbrev}\\t${Version}\\t${Architecture}\\n", name])
    if r.returncode != 0:
        return None
    for line in r.stdout.splitlines():
        g = line.split("\t")
        if len(g) != 3 or not g[0].startswith("ii") or not EVR_RE.fullmatch(g[1]):
            continue
        if not (g[2] == arch or "all" in (g[2], arch)):
            continue
        if run(["dpkg", "--compare-versions", g[1], "ge", ver]).returncode == 0:
            newer = run(["dpkg", "--compare-versions", g[1], "gt", ver]).returncode == 0
            return f"{name} {g[1]} is installed" + (" (newer)" if newer else "")
    return None


# ---- Flatpak bundles -------------------------------------------------------------------------------------------

BUNDLE = "(a{sv}tayay(a{sv}aya(say)sstayay)aya(uayttay)a(yaytt))"   # ostree's static delta superblock
COMMIT = "(a{sv}aya(say)sstayay)"


def be64(n):
    """ostree keeps a commit's time big-endian."""
    return int.from_bytes(n.to_bytes(8, "little"), "big")


def bundle_info(path):
    """(ref, commit hex, commit time) from a Flatpak bundle, read by GLib without installing anything."""
    try:
        from gi.repository import GLib
    except ImportError:
        print("downloads: Flatpak bundles need PyGObject (python3-gobject) to be read; skipped", file=sys.stderr)
        return None
    try:
        v = GLib.Variant.new_from_bytes(GLib.VariantType.new(BUNDLE), GLib.MappedFile.new(path, False).get_bytes(), False)
        ref = v.get_child_value(0).lookup_value("ref", GLib.VariantType.new("s"))
        commit = bytes(v.get_child_value(3).get_data_as_bytes().get_data()).hex()
        when = be64(v.get_child_value(4).get_child_value(5).get_uint64())
    except Exception:  # GLib.Error, or not a bundle at all
        return None
    ref = ref.get_string() if ref else ""
    parts = ref.split("/")
    if (len(parts) != 4 or parts[0] != "app" or not FLATPAK_ID_RE.fullmatch(parts[1]) or len(commit) != 64
            or not all(ARCH_BRANCH_RE.fullmatch(x) for x in parts[2:])):
        return None
    return ref, commit, when


def commit_time(location, commit):
    """The time of an installed commit, from its installation's own repository (location is
    BASE/app/ID/ARCH/BRANCH/COMMIT, as `flatpak info -l` prints it)."""
    try:
        from gi.repository import GLib
        p = Path(location)
        if p.parents[3].name != "app" or p.name != commit:
            return None
        obj = p.parents[4] / "repo" / "objects" / commit[:2] / f"{commit[2:]}.commit"
        v = GLib.Variant.new_from_bytes(GLib.VariantType.new(COMMIT), GLib.Bytes.new(obj.read_bytes()), False)
        return be64(v.get_child_value(5).get_uint64())
    except Exception:
        return None


def flatpak_match(path):
    if not shutil.which("flatpak"):
        return None
    info = bundle_info(path)
    if not info:
        return None
    ref, commit, when = info
    _, app, arch, branch = ref.split("/")
    for where in ("--user", "--system"):
        r = run(["flatpak", "info", where, f"--arch={arch}", "-r", "-c", "-l", "--", app, branch])
        f = r.stdout.split(maxsplit=2)
        if r.returncode != 0 or len(f) != 3 or f[0] != ref:
            continue
        if f[1] == commit:
            return f"{app} is installed ({where[2:]}), the same build"
        t = commit_time(f[2].strip(), f[1])
        if t is not None and t >= when:
            return f"{app} is installed ({where[2:]}), a newer build"
    return None


# ---- AppImages -------------------------------------------------------------------------------------------------

def manifests():
    """penjing's own app manifests, in its order (first id wins): $PENJING_APPS_PATH, ~/.config/penjing/apps,
    /usr/share/penjing/apps, and apps/ in this checkout."""
    import tomllib
    dirs = [d for d in os.environ.get("PENJING_APPS_PATH", "").split(":") if d]
    dirs += [os.path.join(HOME, ".config/penjing/apps"), "/usr/share/penjing/apps",
             str(Path(__file__).resolve().parents[2] / "apps")]
    seen = {}
    for d in dirs:
        try:
            names = sorted(os.listdir(d))
        except OSError:
            continue
        for n in names:
            if not n.endswith(".toml"):
                continue
            try:
                with open(os.path.join(d, n), "rb") as f:
                    m = tomllib.load(f)
            except (OSError, ValueError):
                continue
            if isinstance(m.get("id"), str) and m["id"] not in seen:
                seen[m["id"]] = m
    return list(seen.values())


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def appimage_match(path, st, apps):
    for m in apps:
        inst = m.get("install") or {}
        p = inst.get("path")
        if inst.get("kind") != "appimage" or not isinstance(p, str):
            continue
        p = os.path.join(HOME, p[2:]) if p.startswith("~/") else p
        try:
            ist = os.stat(p)
        except OSError:
            continue
        if (ist.st_dev, ist.st_ino) == (st.st_dev, st.st_ino) or ist.st_size != st.st_size:
            continue
        try:
            same = sha256(p) == sha256(path)
        except OSError:
            continue  # a file that cannot be read is no proof: the installer stays
        if same:
            return f"{m.get('name') or m['id']} is installed at {p.replace(HOME, '~', 1)}, the very same file"
    return None


# ---- the survey ------------------------------------------------------------------------------------------------

def iso_id(path):
    return "iso-" + hashlib.sha256(path.encode("utf-8", "surrogateescape")).hexdigest()[:12]


def survey():
    """(folder, [(path, lstat, why)] installers that can go, {iso id: (path, lstat)})."""
    folder = download_dir()
    if not folder:
        return None, [], {}
    go, isos, apps = [], {}, None
    for path, st in files(folder):
        k = kind(path, head(path))
        why = None
        if k == "rpm" and shutil.which("rpm"):
            why = rpm_match(path, st)
        elif k == "deb":
            why = deb_match(path, st)
        elif k == "flatpak":
            why = flatpak_match(path)
        elif k == "appimage":
            apps = manifests() if apps is None else apps
            why = appimage_match(path, st, apps)
        elif k == "iso":
            isos[iso_id(path)] = (path, st)
        if why:
            go.append((path, st, why))
    return folder, go, isos


def installers_id(go):
    key = "\0".join(f"{p}\0{st.st_dev}:{st.st_ino}:{st.st_size}:{st.st_mtime_ns}" for p, st, _w in go)
    return INSTALLERS + hashlib.sha256(key.encode("utf-8", "surrogateescape")).hexdigest()[:12]


def dry_run():
    folder, go, isos = survey()
    items = []
    if go:
        shown = "; ".join(f"{os.path.basename(p)} ({why})" for p, _st, why in go)   # every one: all of them go
        items.append({"id": installers_id(go), "name": "Installers already installed", "bytes": sum(st.st_size for _p, st, _w in go),
                      "detail": safe(f"{len(go)} file(s) in {folder.replace(HOME, '~', 1)} whose app is installed at the same "
                                     f"or a newer version, read from the package itself: {shown}. "
                                     "Moved to the Trash, so you can restore them."),
                      "root": False, "permanent": False, "default": True,
                      "summary": "Installer files for apps you have installed already",
                      "advice": "Clean it. The apps are installed already.",
                      "from": f"Your downloads, {folder.replace(HOME, '~', 1)}.",
                      "lose": "Only the installer files. The apps stay.",
                      "back": "From the Trash, or download them again.",
                      "modified": int(max(st.st_mtime for _p, st, _w in go))})
    for iid, (p, st) in sorted(isos.items(), key=lambda kv: kv[1][0]):
        items.append({"id": iid, "name": safe(f"Installer image {os.path.basename(p)}"), "bytes": st.st_size,
                      "detail": safe(f"{p.replace(HOME, '~', 1)}, {human(st.st_size)}: a disc image, usually an installer; "
                                     "keep it if you still need it. Moved to the Trash."),
                      "root": False, "permanent": False, "default": False,
                      "summary": "A disc image, usually an installer you may not need",
                      "advice": "Fine to remove if you have finished installing from it.",
                      "from": f"Your downloads, {folder.replace(HOME, '~', 1)}.",
                      "lose": "This one file. Systems installed from it stay.",
                      "back": "From the Trash, or download it again.",
                      "modified": int(st.st_mtime)})
    return {"items": items}


def trash(path, st):
    """Move one file to the Trash, if it is still the file the survey saw; then check it is gone. None, or why not."""
    try:
        now = os.lstat(path)
    except OSError:
        return "no longer there"
    if not stat.S_ISREG(now.st_mode) or (now.st_dev, now.st_ino, now.st_size) != (st.st_dev, st.st_ino, st.st_size):
        return "changed since it was looked at; left alone"
    r = run(["gio", "trash", "--", path])
    if os.path.lexists(path):
        return (r.stderr.strip() or "gio trash did not move it").splitlines()[-1]
    print(f"-> moved to the Trash: {path}", file=sys.stderr)
    return None


def clean(ids):
    _folder, go, isos = survey()  # judged again: something may have changed since the dry run
    if not ids:  # no names: what the dry run ticks
        ids = [i["id"] for i in dry_run()["items"] if i.get("default", True) and not i.get("permanent")]
    cleaned, failed = [], []
    for iid in ids:
        if go and iid == installers_id(go):
            errs = [f"{os.path.basename(p)}: {e}" for p, st, _w in go if (e := trash(p, st))]
            if errs:
                failed.append({"id": iid, "error": safe("; ".join(errs))})
            else:
                cleaned.append(iid)
        elif iid in isos:
            e = trash(*isos[iid])
            if e:
                failed.append({"id": iid, "error": safe(e)})
            else:
                cleaned.append(iid)
        else:
            failed.append({"id": iid, "error": "the list changed since you looked (a file came, went or changed); look again"})
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"downloads: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
