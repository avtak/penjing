#!/usr/bin/env python3
"""Disks of virtual machines under home, one cleanup item each, never ticked by default:
- GNOME Boxes (~/.local/share/gnome-boxes/images, and the Flatpak's ~/.var/app/org.gnome.Boxes/data/gnome-boxes/images)
  and libvirt's user session (~/.local/share/libvirt/images): every disk file there (ISOs left out);
- anywhere else under home up to 4 folders deep: *.qcow2 files, and *.qcow / *.img files whose header is qcow2.
  Caches, the Trash, container storage, build output and other mounted disks are not searched.
Each item says the format, the space it takes on disk (allocated) and its apparent size (and, for qcow2, how big it
may grow), when it last changed, which VM uses it where libvirt can say (virsh for the user session and, read only,
the system's VMs; the domain files of libvirt's user session and of Flatpak Boxes), the disk it is built on, and its
internal snapshots.

Kept (not listed, named on stderr): a disk another disk is built on (a qcow2 backing file: the other disk would stop
working). That is looked for wider than the list: qcow2 headers of any owner up to 8 folders deep, caches included,
under the usual disk names and extension-less names (backing strings as a path, file:PATH or json:{"filename"}), and
libvirt's <backingStore>; a json: string that cannot be read keeps every qcow2 disk; a disk a process of the user's has open or mapped, or any process locks (/proc/locks: QEMU locks its
disks, also when it runs as another user, whose open files cannot be read); a disk of a VM libvirt says runs.
Everything is judged again right before acting. Cleaning moves the file to the Trash with `gio trash` (never deleted
outright: a VM that turns out to need it gets it back by restoring it), then checks the file is gone from its place
and that the Trash holds it. The space comes back when the Trash is emptied.

Compaction (qemu-img convert to a fresh qcow2) is not offered: qemu-img is not on every machine, and the swap could
not be tested where this was written. Not done either: a disk built on one of these from deeper than 8 folders,
from outside home, or under another name cannot be told; each item says so, and the Trash makes it recoverable.

clean --dry-run   {"items": [...]}       clean [ID...]   {"cleaned": [...], "failed": [...]}"""
import datetime, hashlib, json, os, re, shutil, struct, subprocess, sys, urllib.parse

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import emit  # noqa: E402
import xml.etree.ElementTree as ET

HOME = os.path.realpath(os.path.expanduser("~"))
DATA = os.path.realpath(os.environ.get("XDG_DATA_HOME") or os.path.join(HOME, ".local/share"))
CONFIG = os.path.realpath(os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config"))
BOXES_FLATPAK = os.path.join(HOME, ".var/app/org.gnome.Boxes")
KNOWN = [os.path.join(DATA, "gnome-boxes/images"), os.path.join(BOXES_FLATPAK, "data/gnome-boxes/images"),
         os.path.join(DATA, "libvirt/images")]
DOMAIN_DIRS = [os.path.join(CONFIG, "libvirt/qemu"), os.path.join(BOXES_FLATPAK, "config/libvirt/qemu")]
DEPTH = 4
# Never searched: caches, the Trash, container and package storage, build output, version control.
SKIP_NAMES = {".cache", "cache", "Cache", "node_modules", "target", ".git", ".cargo", ".rustup", ".npm", ".m2",
              ".gradle", ".steam", ".mozilla", "__pycache__", ".venv", "venv"}
SKIP_PATHS = {os.path.join(DATA, "Trash"), os.path.join(DATA, "containers"), os.path.join(HOME, ".var"),
              os.path.join(HOME, "snap")}
QCOW2 = b"QFI\xfb"
MIN_BYTES = 1 << 20  # smaller files in the VM folders are not disks worth a line


def human(n):
    for unit in ("B", "KB", "MB", "GB", "TB"):  # as the engine shows sizes: steps of 1024 from 1000 on
        if n < 1000 or unit == "TB":
            return f"{n:.0f} {unit}" if unit == "B" else f"{n:.1f} {unit}"
        n /= 1024


def tilde(p):
    return "~" + p[len(HOME):] if p == HOME or p.startswith(HOME + "/") else p


def mounts_under_home():
    """Mount points below home (another disk, a network share, a FUSE folder): not searched."""
    out = set()
    try:
        with open("/proc/self/mountinfo") as f:
            for line in f:
                mp = re.sub(r"\\([0-7]{3})", lambda m: chr(int(m.group(1), 8)), line.split()[4])
                if mp.startswith(HOME + "/"):
                    out.add(mp)
    except OSError:
        pass
    return out


def header(path):
    """(format, virtual size or None, backing file or None, internal snapshots) from the file's first bytes."""
    try:
        with open(path, "rb") as f:
            h = f.read(72)
            if len(h) < 72 or h[:4] != QCOW2:
                return "raw", None, None, 0
            version, b_off, b_len = struct.unpack(">IQI", h[4:20])
            virtual = struct.unpack(">Q", h[24:32])[0]
            snaps = struct.unpack(">I", h[60:64])[0]
            backing = None
            if b_off and 0 < b_len < 4096:
                f.seek(b_off)
                backing = f.read(b_len).decode("utf-8", "replace")
            return f"qcow2 (version {version})", virtual, backing, snaps
    except OSError:
        return None, None, None, 0


def candidate(path, anywhere):
    """A disk to list: a regular file of the user's own (no link). Outside the VM folders only qcow2 by name and
    header."""
    try:
        st = os.lstat(path)
    except OSError:
        return None
    if not os.path.isfile(path) or os.path.islink(path) or st.st_uid != os.getuid():
        return None
    name = path.lower()
    if anywhere:
        if not name.endswith((".qcow2", ".qcow", ".img")):
            return None
        fmt = header(path)[0]
        if not fmt or (not name.endswith(".qcow2") and not fmt.startswith("qcow2")):
            return None
    elif name.endswith(".iso") or st.st_size < MIN_BYTES:
        return None
    return st


def find_disks():
    """{real path: stat} of every disk found."""
    found = {}
    for d in KNOWN:
        try:
            entries = list(os.scandir(d))
        except OSError:
            continue
        for e in entries:
            st = candidate(e.path, anywhere=False)
            if st:
                found[os.path.realpath(e.path)] = st
    skip = SKIP_PATHS | mounts_under_home() | set(KNOWN)
    for root, dirs, files in os.walk(HOME):
        depth = 0 if root == HOME else root[len(HOME):].count(os.sep)
        for f in files:
            p = os.path.join(root, f)
            if f.lower().endswith((".qcow2", ".qcow", ".img")):
                st = candidate(p, anywhere=True)
                if st:
                    found[os.path.realpath(p)] = st
        dirs[:] = [d for d in dirs if depth < DEPTH and d not in SKIP_NAMES and os.path.join(root, d) not in skip
                   and not os.path.islink(os.path.join(root, d))]
    return found


def virsh(uri, *args):
    if not shutil.which("virsh"):
        return None
    ro = ["-r"] if uri == "qemu:///system" else []  # the system's VMs, read only: no password asked
    try:
        r = subprocess.run(["virsh", *ro, "-c", uri, *args], capture_output=True, text=True,
                           stdin=subprocess.DEVNULL, timeout=30, env=dict(os.environ, LC_ALL="C"))
    except (subprocess.TimeoutExpired, OSError):
        return None
    return r.stdout if r.returncode == 0 else None


def domains():
    """{real disk path: [(VM name, state or None)]}, and the backing files domains name (<backingStore>): from
    virsh where it answers (the user session, and the system's VMs read only, virt-manager's default), and from the
    domain files of libvirt's user session and of Flatpak Boxes (virsh cannot see the Flatpak's)."""
    uses, backing = {}, set()

    def add(path, name, state):
        real = os.path.realpath(path)
        if (name, state) not in uses.setdefault(real, []):
            uses[real] = [u for u in uses[real] if u[0] != name or state is None] + [(name, state)]

    for uri, where in (("qemu:///session", ""), ("qemu:///system", " (system)")):
        names = virsh(uri, "list", "--all", "--name")
        for name in [n.strip() for n in (names or "").splitlines() if n.strip()]:
            state = (virsh(uri, "domstate", "--domain", name) or "").strip() or None
            for line in (virsh(uri, "domblklist", "--domain", name, "--details") or "").splitlines():
                parts = line.split(None, 3)
                if len(parts) == 4 and parts[0] == "file" and parts[3].startswith("/"):
                    add(parts[3], name + where, state)
            xml = virsh(uri, "dumpxml", "--domain", name)
            try:
                dom = ET.fromstring(xml) if xml else None
            except ET.ParseError:
                dom = None
            for src in dom.iterfind(".//backingStore//source") if dom is not None else []:
                if src.get("file"):
                    backing.add(os.path.realpath(src.get("file")))
    for d in DOMAIN_DIRS:
        try:
            files = [os.path.join(d, f) for f in os.listdir(d) if f.endswith(".xml")]
        except OSError:
            continue
        for f in files:
            try:
                dom = ET.parse(f).getroot()
            except (ET.ParseError, OSError):
                continue
            name = dom.findtext("title") or dom.findtext("name") or os.path.basename(f)[:-4]
            for src in dom.iterfind(".//backingStore//source"):
                if src.get("file"):
                    backing.add(os.path.realpath(src.get("file")))
            for src in dom.iterfind("./devices/disk/source"):
                if src.get("file"):
                    known = [u for u in uses.get(os.path.realpath(src.get("file")), []) if u[0] == name]
                    if not known:
                        add(src.get("file"), name, None)
    return uses, backing


def lock_inodes():
    """Inode numbers any process locks (/proc/locks shows every process's locks, its own user's or not)."""
    out = set()
    try:
        with open("/proc/locks") as f:
            for line in f:
                for field in line.split():
                    m = re.fullmatch(r"[0-9a-f]+:[0-9a-f]+:(\d+)", field)
                    if m:
                        out.add(int(m.group(1)))  # the device part is left out: btrfs shows another one than stat
    except OSError:
        pass
    return out


def holders(paths):
    """{real path: set of process names} for processes of the user's that have the file open or mapped."""
    want = set(paths)
    out = {}
    me, uid = os.getpid(), os.getuid()
    for pid in os.listdir("/proc"):
        if not pid.isdigit() or int(pid) == me:
            continue
        d = f"/proc/{pid}"
        try:
            if os.stat(d).st_uid != uid:
                continue
            comm = open(f"{d}/comm").read().strip()
        except OSError:
            continue
        seen = set()
        try:
            for fd in os.scandir(f"{d}/fd"):
                try:
                    seen.add(os.readlink(fd.path))
                except OSError:
                    continue
        except OSError:
            pass
        try:
            with open(f"{d}/maps", errors="replace") as f:
                for x in f:
                    parts = x.split(None, 5)
                    if len(parts) == 6:
                        seen.add(parts[5].strip())
        except OSError:
            pass
        for p in seen & want:
            out.setdefault(p, set()).add(comm)
    return out


def running(state):
    return state is not None and state.lower() not in ("shut off", "shutoff", "crashed")


def item_id(path):
    return "vmdisk-" + hashlib.sha256(path.encode()).hexdigest()[:12]


REF_DEPTH = 8
REF_MIN = 64 << 10  # a qcow2 file is never smaller (header, tables)


def backing_file(path, backing):
    """The real path a backing string names: a path (relative to the disk's folder), file:PATH, or json:{...} with
    a "filename"; None for a network or other source; "?" when it cannot be read."""
    if backing.startswith("json:"):
        try:
            spec = json.loads(backing[5:])
        except ValueError:
            return "?"
        found = []

        def walk(v):
            if isinstance(v, dict):
                if isinstance(v.get("filename"), str):
                    found.append(v["filename"])
                for x in v.values():
                    walk(x)
            elif isinstance(v, list):
                for x in v:
                    walk(x)
        walk(spec)
        return os.path.realpath(os.path.join(os.path.dirname(path), found[0])) if found else None
    if backing.startswith("file:"):
        backing = backing[5:]
    elif re.match(r"^[a-z+]+:", backing):
        return None  # nbd:, http: and the like: not a file here
    return os.path.realpath(os.path.join(os.path.dirname(path), backing))


# Names a disk built on another may have. Reading the header of every file under home takes a minute (a million
# files here); these names, and extension-less files (Boxes names disks so) outside ~/.cache, ~/.config and folders
# called cache, cover the usual ones.
REF_EXT = (".qcow2", ".qcow", ".img", ".raw", ".disk", ".overlay", ".cow", ".hdd", ".vm", ".qcow2c", ".bak", ".old")


def built_on():
    """{real path of a backing file: [disks built on it]}, from the qcow2 headers under home REF_DEPTH folders deep:
    any owner, wider than the list, so an overlay that is not listed still protects its base. A json: spec that
    cannot be read gives the key "?"."""
    refs = {}
    skip = {os.path.join(DATA, "Trash"), os.path.join(DATA, "containers")} | mounts_under_home()
    noext_skip = (os.path.join(HOME, ".cache") + "/", os.path.join(CONFIG, "") )
    for root, dirs, files in os.walk(HOME):
        depth = 0 if root == HOME else root[len(HOME):].count(os.sep)
        noext = not (root + "/").startswith(noext_skip) and "cache" not in root[len(HOME):].lower()
        for f in files:
            low = f.lower()
            dot = low.rfind(".")
            if not (low.endswith(REF_EXT) or (noext and dot <= 0)):
                continue
            p = os.path.join(root, f)
            try:
                st = os.lstat(p)
                if not os.path.isfile(p) or os.path.islink(p) or st.st_size < REF_MIN:
                    continue
                with open(p, "rb") as fh:
                    if fh.read(4) != QCOW2:
                        continue
            except OSError:
                continue
            backing = header(p)[2]
            base = backing_file(p, backing) if backing else None
            if base:
                refs.setdefault(base, []).append(os.path.realpath(p))
        dirs[:] = [d for d in dirs if depth < REF_DEPTH and d not in {"node_modules", ".git", "target", ".cargo", ".rustup"}
                   and os.path.join(root, d) not in skip and not os.path.islink(os.path.join(root, d))]
    return refs


def survey():
    """{id: (path, stat, info)} for disks that can go, and [(path, why)] for those kept."""
    disks = find_disks()
    info = {p: header(p) for p in disks}
    bases = built_on()
    for p, (_fmt, _v, backing, _s) in info.items():  # the listed disks themselves, also deeper than the scan
        base = backing_file(p, backing) if backing else None
        if base and p not in bases.get(base, []):
            bases.setdefault(base, []).append(p)
    uses, domain_bases = domains()
    locked = lock_inodes()
    held = holders(list(disks))
    go, keep = {}, []
    for p, st in sorted(disks.items()):
        if p in bases:
            keep.append((p, "the disk " + ", ".join(tilde(o) for o in bases[p][:2]) + " is built on it"))
        elif p in domain_bases:
            keep.append((p, "a VM's disk is built on it (libvirt <backingStore>)"))
        elif "?" in bases and header(p)[0] and header(p)[0].startswith("qcow2"):
            keep.append((p, "a disk under home names its backing file in a way that cannot be read; it may be this one"))
        elif p in held:
            keep.append((p, "open in " + ", ".join(sorted(held[p])[:3])))
        elif st.st_ino in locked:
            keep.append((p, "locked by a running program (a VM?)"))
        elif any(running(s) for _n, s in uses.get(p, [])):
            keep.append((p, "its VM " + ", ".join(n for n, s in uses[p] if running(s)) + " runs"))
        else:
            go[item_id(p)] = (p, st, info[p], uses.get(p, []))
    return go, keep


def when(mtime):
    t = datetime.datetime.fromtimestamp(mtime)
    days = (datetime.date.today() - t.date()).days
    rel = ("today" if days < 1 else "yesterday" if days == 1 else f"{days} days ago" if days < 60
           else f"{days // 30} months ago")
    return f"{t:%d.%m.%Y} ({rel})"


def dry_run():
    go, keep = survey()
    for p, why in keep:
        print(f"vm-disks: kept {tilde(p)}: {why}", file=sys.stderr)
    items = []
    for iid, (p, st, (fmt, virtual, backing, snaps), users) in sorted(go.items(), key=lambda kv: -kv[1][1].st_blocks):
        alloc = st.st_blocks * 512
        size = f"{human(alloc)} on disk, {human(st.st_size)} apparent"
        if virtual:
            size += f", may grow to {human(virtual)}"
        if users:
            vms = ", ".join(n for n, _s in users[:3])
            who = f"The VM {vms} uses it and will not start without it: to clean up fully, remove the VM in Boxes or virt-manager."
        else:
            who = ("No VM in libvirt" + (" (user session and system)" if shutil.which("virsh") else " or GNOME Boxes")
                   + " uses it, as far as it can be read; a VM started by hand may.")
        extra = " A disk deeper than 8 folders, or outside home, built on it would stop working until it is restored."
        if backing:
            extra += f" Built on {backing}, which stays."
        if snaps:
            extra += f" Its {snaps} internal snapshot{'s' if snaps != 1 else ''} go with it."
        items.append({
            "id": iid, "name": f"VM disk {tilde(p)}", "bytes": alloc,
            "detail": (f"{(fmt or 'unknown').split(' ')[0]} disk, {size}; last changed {when(st.st_mtime)}. {who}{extra} "
                       f"Moved to the Trash, not deleted: restore it from there if a VM needs it. The space comes back when "
                       f"the Trash is emptied."),
            "root": False, "permanent": False, "default": False,
            "summary": ("A virtual machine's disk file; a VM still uses it" if users
                        else "A virtual machine disk that no VM uses; goes to the Trash"),
            "advice": ("Keep it while you use that virtual machine." if users else
                       "Leave it, unless you know which virtual machine it was for."),
            "from": (f"The virtual machine {users[0][0]}." if users else
                     f"The folder {tilde(os.path.dirname(p))}. Penjing can't tell what made it."),
            "lose": "Everything saved inside that virtual machine.",
            "back": "From the Trash, until it is emptied.",
            "modified": int(st.st_mtime)})
    return {"items": items}


def trash_dirs(path):
    """[(info folder, top of mount or None)] gio may use for path: home's Trash (absolute Path=), and the Trash at
    the top of the file's mount (.Trash/UID, .Trash-UID; Path= relative to that top)."""
    dirs = [(os.path.join(DATA, "Trash/info"), None)]
    top = os.path.dirname(path)
    try:
        dev = os.stat(top).st_dev
        while top != "/" and os.stat(os.path.dirname(top)).st_dev == dev:
            top = os.path.dirname(top)
    except OSError:
        return dirs
    uid = os.getuid()
    return dirs + [(os.path.join(top, f".Trash/{uid}/info"), top), (os.path.join(top, f".Trash-{uid}/info"), top)]


def trash_entries(path):
    """{.trashinfo path} of the Trash entries whose Path= is path."""
    out = set()
    for d, top in trash_dirs(path):
        try:
            names = [n for n in os.listdir(d) if n.endswith(".trashinfo")]
        except OSError:
            continue
        for n in names:
            try:
                with open(os.path.join(d, n), encoding="utf-8", errors="replace") as f:
                    for line in f:
                        if line.startswith("Path="):
                            q = urllib.parse.unquote(line[5:].strip())
                            if os.path.join(top or "/", q) == path:
                                out.add(os.path.join(d, n))
                            break
            except OSError:
                continue
    return out


def clean(ids):
    go, keep = survey()  # judged again: a VM may have started since the dry run
    kept = {item_id(p): why for p, why in keep}
    cleaned, failed = [], []
    for iid in ids:  # never without names: every disk is the user's choice
        if iid not in go:
            why = kept.get(iid)
            failed.append({"id": iid, "error": f"kept: {why}" if why else "not there now (it changed since the list)"})
            continue
        p, st, _info, _users = go[iid]
        try:
            now = os.lstat(p)
        except OSError:
            failed.append({"id": iid, "error": "not there now"})
            continue
        if (now.st_ino, now.st_dev) != (st.st_ino, st.st_dev) or os.path.islink(p):
            failed.append({"id": iid, "error": "another file is there now: left alone"})
            continue
        if now.st_ino in lock_inodes() or holders([p]):
            failed.append({"id": iid, "error": "in use now: left alone"})
            continue
        before = trash_entries(p)
        r = subprocess.run(["gio", "trash", "--", p], capture_output=True, text=True, stdin=subprocess.DEVNULL)
        if r.returncode != 0 or os.path.lexists(p) or not (trash_entries(p) - before):
            failed.append({"id": iid, "error": r.stderr.strip() or ("still there" if os.path.lexists(p) else "not found in the Trash afterwards")})
            continue
        print(f"-> {tilde(p)} is in the Trash ({human(now.st_blocks * 512)}); empty the Trash to free the space", file=sys.stderr)
        cleaned.append(iid)
    return {"cleaned": cleaned, "failed": failed}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        emit(dry_run())
    elif sub == "clean":
        emit(clean(argv[2:]))
    else:
        print(f"vm-disks: unknown subcommand {sub!r}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
