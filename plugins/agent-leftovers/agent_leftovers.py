#!/usr/bin/env python3
"""Leftovers of AI coding agents, as cleanup items. Agents change their folders between versions, so each rule
acts only on the layout it was written against (checked on this laptop, 18.11.2026) and keeps anything else.

Claude Code background jobs, ~/.claude/jobs/<8 hex>/ (Claude Code 2.1.283 to 2.1.322):
  state.json (the job's state and result), timeline.jsonl (its progress), tmp/ (its working files: Python
  environments, test runs, downloaded papers, but also notes, results and letters it wrote). All the space is in
  tmp/. Offered, never ticked: only tmp/, of a job whose state.json says done or stopped with no tasks in flight, last changed over 30 days ago, with nothing in the job folder newer than that,
  no other files beside those three, not pinned (pins.json), and no process with a file or its working folder in
  it. tmp/ goes to the Trash and an empty tmp/ is put back; the job's record and the conversation
  (~/.claude/projects) stay. Never touched: ~/.claude/projects (transcripts are records), settings, plugins,
  skills, file-history.
Claude Code versions, ~/.local/share/claude/versions/<x.y.z> (the native installer; ~/.local/bin/claude links to
  one): Claude Code keeps its three newest itself (18.11.2026: four became three at its next start). Offered are only
  versions older than those three, not the one the link names, and that no process runs: what is left when Claude
  Code has not pruned for a while. To the Trash; Claude Code downloads any version again.
Claude desktop's virtual machine, ~/.config/Claude/vm_bundles: information only. Its sessiondata.img is the disk
  Cowork sessions work on and rootfs.img changes after it is unpacked, so penjing cannot confirm the app would
  rebuild it.
Others looked for (18.11.2026): Codex (~/.codex absent), OpenCode (~/.local/share/opencode, 24 MB, sessions),
  Gemini/Antigravity (~/.gemini: conversations and brain, records; its cache 13 MB): no clear, sizeable cache.

clean --dry-run   {"items": [...]}       clean [ID...] (no ID: nothing)   {"cleaned": [...], "failed": [...]}"""
import json, os, re, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import mounts_within  # noqa: E402
from datetime import datetime, timezone

HOME = os.path.expanduser("~")
DAYS = 30
JOBS = os.path.join(HOME, ".claude", "jobs")
JOB_ID = re.compile(r"[0-9a-f]{8}")
JOB_FILES = {"state.json", "timeline.jsonl", "tmp"}
FINISHED = {"done", "stopped"}  # the states seen on finished jobs; any other (working, ...) is kept
VERSIONS = os.path.join(HOME, ".local", "share", "claude", "versions")
LAUNCHER = os.path.join(HOME, ".local", "bin", "claude")
SEMVER = re.compile(r"(\d+)\.(\d+)\.(\d+)")
KEEP_VERSIONS = 3  # as Claude Code itself keeps
VM = os.path.join(HOME, ".config", "Claude", "vm_bundles")


def say(s):
    print(s, file=sys.stderr)


def disk_bytes(path):
    """Space really used (sparse files count what they hold), not following links, this filesystem only."""
    try:
        r = subprocess.run(["du", "-sx", "-B1", "--", path], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=300)
        return int(r.stdout.split()[0])
    except (IndexError, ValueError, subprocess.TimeoutExpired, OSError):
        return None


def human(b):
    v, units = float(b), ["B", "KB", "MB", "GB", "TB"]
    i = 0
    while v >= 1000 and i < len(units) - 1:
        v /= 1024
        i += 1
    return f"{int(v)} B" if i == 0 else f"{v:.1f} {units[i]}"


def users(paths):
    """A process of the user's with its working folder, program, an open file or a mapped file in one of paths:
    'name (process N)', else None."""
    reals = [os.path.realpath(p) for p in paths]
    me, uid = os.getpid(), os.getuid()

    def inside(link):
        return any(link == r or link.startswith(r + "/") for r in reals)

    for pid in os.listdir("/proc"):
        if not pid.isdigit() or int(pid) == me:
            continue
        d = f"/proc/{pid}"
        try:
            if os.stat(d).st_uid != uid:
                continue
        except OSError:
            continue
        links = []
        for name in ("cwd", "exe"):
            try:
                links.append(os.readlink(f"{d}/{name}").removesuffix(" (deleted)"))
            except OSError:
                pass
        try:
            for fd in os.scandir(f"{d}/fd"):
                try:
                    links.append(os.readlink(fd.path))
                except OSError:
                    continue
        except OSError:
            pass
        try:
            with open(f"{d}/maps", errors="replace") as f:
                for line in f:
                    parts = line.split(None, 5)
                    if len(parts) == 6:
                        links.append(parts[5].strip().removesuffix(" (deleted)"))
        except OSError:
            pass
        if any(inside(l) for l in links):
            try:
                comm = open(f"{d}/comm").read().strip()
            except OSError:
                comm = "?"
            return f"{comm} (process {pid})"
    return None


def newest_change(path):
    """The latest modification time of path or anything under it (links not followed)."""
    newest = os.lstat(path).st_mtime

    def unreadable(e):
        raise e  # a folder it cannot look into may hold something new: the job is kept

    for root, dirs, files in os.walk(path, onerror=unreadable):
        for n in dirs + files:
            try:
                newest = max(newest, os.lstat(os.path.join(root, n)).st_mtime)
            except OSError:
                continue
    return newest


def parse_time(s):
    try:
        return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()
    except (AttributeError, ValueError):
        return None


def real_dir(p):
    return os.path.isdir(p) and not os.path.islink(p)


KINDS = [("notebook", (".ipynb",)), ("document", (".md", ".txt", ".pdf", ".csv", ".tsv", ".docx", ".odt", ".tex", ".html", ".json")),
         ("script", (".py", ".sh", ".js", ".ts", ".r", ".R")), ("log", (".log",))]


def what_is_in(tmp):
    """'2 Python environments, 3 notebooks, 12 documents, 40 scripts, 9 other files' for the detail: the user should
    see that work (notes, results, letters) can be in there, not only rebuildable environments."""
    envs, counts, other = 0, {k: 0 for k, _ in KINDS}, 0
    for root, dirs, fs in os.walk(tmp):
        keep = []
        for d in dirs:
            if os.path.isfile(os.path.join(root, d, "pyvenv.cfg")):
                envs += 1
            else:
                keep.append(d)
        dirs[:] = keep
        for f in fs:
            kind = next((k for k, ends in KINDS if f.endswith(ends)), None)
            if kind:
                counts[kind] += 1
            else:
                other += 1
    parts = [f"{envs} Python environment{'s' if envs != 1 else ''}"] if envs else []
    parts += [f"{n} {k}{'s' if n != 1 else ''}" for k, n in counts.items() if n]
    if other:
        parts.append(f"{other} other file{'s' if other != 1 else ''}")
    return ", ".join(parts) or "empty folders"


def trash_empties_itself():
    """GNOME's 'remove old trash files' age in days, or None when it is off or cannot be read."""
    try:
        on = subprocess.run(["gsettings", "get", "org.gnome.desktop.privacy", "remove-old-trash-files"],
                            capture_output=True, text=True, timeout=5).stdout.strip()
        days = subprocess.run(["gsettings", "get", "org.gnome.desktop.privacy", "old-files-age"],
                              capture_output=True, text=True, timeout=5).stdout.split()[-1]
        return int(days) if on == "true" else None
    except (OSError, IndexError, ValueError, subprocess.TimeoutExpired):
        return None


def jobs():
    """({id: (job folder, tmp, name, last change, state)}, [why kept])."""
    go, kept = {}, []
    if not real_dir(JOBS):
        return go, kept
    pins = os.path.join(JOBS, "pins.json")
    pinned = ""
    if os.path.lexists(pins):
        try:
            p = json.load(open(pins))
            if not isinstance(p, list):
                raise ValueError
            pinned = json.dumps(p)
        except (OSError, ValueError):
            return go, ["~/.claude/jobs/pins.json is not the list Penjing knows: no job is offered"]
    now = time.time()
    for jid in sorted(os.listdir(JOBS)):
        job = os.path.join(JOBS, jid)
        if not JOB_ID.fullmatch(jid) or not real_dir(job):
            continue
        tmp = os.path.join(job, "tmp")
        try:
            names = set(os.listdir(job))
            empty = not names or (real_dir(tmp) and not os.listdir(tmp))
        except OSError:
            kept.append(f"job {jid}: it cannot be read")
            continue
        if names - JOB_FILES:
            kept.append(f"job {jid}: other files beside its record ({', '.join(sorted(names - JOB_FILES)[:3])})")
            continue
        if empty:
            continue  # nothing to free
        if "state.json" not in names or not real_dir(tmp):
            kept.append(f"job {jid}: no state.json to tell it finished" if "state.json" not in names else f"job {jid}: its tmp is not a folder")
            continue
        try:
            st = json.load(open(os.path.join(job, "state.json")))
        except (OSError, ValueError):
            kept.append(f"job {jid}: its state.json cannot be read")
            continue
        if not isinstance(st, dict) or not all(isinstance(st.get(k), str) for k in ("state", "updatedAt", "cliVersion")):
            kept.append(f"job {jid}: its state.json is not the layout Penjing knows")
            continue
        if st["state"] not in FINISHED:
            kept.append(f"job {jid}: {st['state']}, not finished")
            continue
        flight = st.get("inFlight")
        if isinstance(flight, dict) and any(isinstance(flight.get(k), list) and flight[k] or isinstance(flight.get(k), int) and flight[k] > 0
                                            for k in ("tasks", "queued")):
            kept.append(f"job {jid}: it still lists tasks in flight")
            continue
        if jid in pinned:
            kept.append(f"job {jid}: pinned")
            continue
        updated = parse_time(st["updatedAt"])
        if updated is None or now - updated < DAYS * 86400:
            continue
        try:
            changed = newest_change(job)
        except OSError:
            continue
        if now - changed < DAYS * 86400:
            kept.append(f"job {jid}: something in it changed in the last {DAYS} days")
            continue
        name = st.get("name") if isinstance(st.get("name"), str) else ""
        go[f"claude-job-{jid}"] = (job, tmp, name.strip(), max(updated, changed), st["state"])
    return go, kept


def version_key(v):
    return tuple(int(x) for x in SEMVER.fullmatch(v).groups())


def versions():
    """{id: (path, version, the version in use)}: Claude Code versions older than the three it keeps, or {} when the
    layout is not the one known."""
    if not real_dir(VERSIONS) or not os.path.islink(LAUNCHER):
        return {}
    target = os.path.realpath(LAUNCHER)
    if os.path.dirname(target) != os.path.realpath(VERSIONS):
        return {}
    vs = [v for v in os.listdir(VERSIONS) if SEMVER.fullmatch(v)
          and os.path.isfile(os.path.join(VERSIONS, v)) and not os.path.islink(os.path.join(VERSIONS, v))]
    current = os.path.basename(target)
    if current not in vs:
        return {}
    vs.sort(key=version_key)
    keep = set(vs[-KEEP_VERSIONS:]) | {current} | linked()
    return {f"claude-code-{v}": (os.path.join(VERSIONS, v), v, current) for v in vs if v not in keep}


def linked():
    """Versions a link in ~/.local/bin points at (a wrapper or an alias of the user's own): kept."""
    bin_ = os.path.dirname(LAUNCHER)
    out = set()
    try:
        for e in os.scandir(bin_):
            if e.is_symlink():
                t = os.path.realpath(e.path)
                if os.path.dirname(t) == os.path.realpath(VERSIONS):
                    out.add(os.path.basename(t))
    except OSError:
        pass
    return out


def vm_item():
    bundle = os.path.join(VM, "claudevm.bundle")
    if not real_dir(bundle):
        return None
    size = disk_bytes(VM)
    has = set(os.listdir(bundle))
    parts = []
    if "rootfs.img" in has:
        parts.append("rootfs.img, its system disk, unpacked from the download and changed by the machine as it runs")
    if "sessiondata.img" in has:
        parts.append("sessiondata.img, the disk Cowork sessions work on")
    inside = (": " + "; ".join(parts)) if parts else ""
    return {"id": "claude-desktop-vm", "name": "Claude desktop's virtual machine (~/.config/Claude/vm_bundles)", "bytes": size,
            "detail": f"The Linux machine Claude desktop runs Cowork sessions in{inside}. Penjing cannot confirm the app "
                      "would make all of it again (the sessions' disk is your work), so it is not offered. "
                      "Information only.",
            "root": False, "permanent": False, "default": False, "info": True,
            "summary": "The Linux machine Claude desktop runs Cowork sessions in",
            "advice": "Keep it. Penjing does not clean this.",
            "from": "The Claude desktop app.",
            "lose": "Cowork, and maybe files from your Cowork sessions.",
            "back": "Penjing can't tell whether Claude would make all of it again.",
            "modified": int(newest_change(bundle))}


def tilde(p):
    return "~" + p[len(HOME):] if p.startswith(HOME + "/") else p


def day(t):
    return datetime.fromtimestamp(t).strftime("%-d %B %Y")


def dry_run():
    items = []
    go, kept = jobs()
    auto = trash_empties_itself() if go else None
    later = f" The Trash here empties itself of files older than {auto} days." if auto else ""
    for iid, (job, tmp, name, when, state) in sorted(go.items(), key=lambda kv: kv[1][3]):
        why = users([job])
        if why:
            kept.append(f"{os.path.basename(job)}: {why} uses it")
            continue
        title = f'"{name[:60]}{"..." if len(name) > 60 else ""}"' if name else os.path.basename(job)
        inside = what_is_in(tmp)
        envs = "Environments are made again; " if "Python environment" in inside else ""
        detail = (f"The working folder of a finished Claude Code background job ({tilde(tmp)}), last changed on "
                  f"{day(when)}: {inside}. {envs}{'n' if envs else 'N'}otes, results and documents may be the "
                  f"only copy, so look first. Its record (state.json, timeline) and its conversation stay. The folder "
                  f"goes to the Trash as \"tmp\"; restore it from there into the job's folder.{later}")
        try:
            st = json.load(open(os.path.join(job, "state.json")))
        except (OSError, ValueError):
            st = {}
        cwd = st.get("cwd") if isinstance(st.get("cwd"), str) else ""
        began = parse_time(st["createdAt"]) if isinstance(st.get("createdAt"), str) else None
        # Not ticked: what an agent wrote there can be work.
        items.append({"id": iid, "name": f"Claude Code job {title}: working files", "bytes": disk_bytes(tmp),
                      "detail": detail, "root": False, "permanent": False, "default": False,
                      "summary": "Drafts and test files Claude made while it worked", "modified": int(when),
                      "advice": "Check first. Ask Claude whether your project already has everything in this folder.",
                      "from": "A Claude Code job" + (f" in {tilde(cwd)}" if cwd else "") + (f", started on {day(began)}" if began else "") + ".",
                      "lose": f"{inside[:1].upper()}{inside[1:]}. Penjing can't tell whether your project has a copy.",
                      "back": "From the Trash, until it is emptied" + (f" (files go by themselves after {auto} days)." if auto else "."),
                      "status": "Job finished" if state == "done" else "Job stopped",
                      "status_tone": "ok" if state == "done" else "warn"})
    for iid, (path, v, current) in sorted(versions().items(), key=lambda kv: version_key(kv[1][1])):
        if users([path]):
            continue
        items.append({"id": iid, "name": f"Claude Code {v}, an older version", "bytes": disk_bytes(path),
                      "detail": f"The claude command runs {current}. Claude Code keeps its three newest versions and "
                                f"would remove this one itself at its next update; it downloads any version again when "
                                f"asked. To the Trash.",
                      "root": False, "permanent": False,
                      "summary": "Old Claude Code version, which it downloads again if asked",
                      "advice": "Clean it. Claude Code would remove it by itself soon.",
                      "from": f"Claude Code's own updates. You run {current} now.",
                      "lose": "Only this old version of the program. Your chats and settings stay.",
                      "back": f"From the Trash, or: claude install {v}",
                      "modified": int(os.lstat(path).st_mtime)})
    vm = vm_item()
    if vm:
        items.append(vm)
    for k in kept:
        say(f"agent-leftovers: kept {k}")
    return {"items": items}


def trash(path):
    if mounts_within(path):  # gio trash moves or copies what is mounted inside, and an empty Trash deletes it
        return "a disk or folder is mounted inside it; left alone"
    r = subprocess.run(["gio", "trash", "--", path], capture_output=True, text=True, stdin=subprocess.DEVNULL)
    if r.returncode != 0 or os.path.lexists(path):
        return r.stderr.strip() or "gio trash could not move it"
    return None


def clean(ids):
    go, _ = jobs()  # judged again: something may have changed since the dry run
    vs = versions()
    cleaned, failed = [], []
    for iid in ids:  # only what is named: no IDs cleans nothing, never everything it would offer
        try:
            one(iid, go, vs, cleaned, failed)
        except OSError as e:  # gone or unreadable since it was judged: say so, and go on with the rest
            failed.append({"id": iid, "error": str(e)})
    return {"cleaned": cleaned, "failed": failed}


def one(iid, go, vs, cleaned, failed):
    """Clean one item, judged again just before."""
    if iid in go:
        job, tmp = go[iid][:2]
        why = users([job])
        if why:
            failed.append({"id": iid, "error": f"in use by {why}"})
            return
        mode = os.stat(tmp).st_mode & 0o7777
        err = trash(tmp)
        if err:
            failed.append({"id": iid, "error": err})
            return
        try:
            os.mkdir(tmp, mode)  # the job keeps the layout Claude Code made
        except OSError:
            pass
        say(f"-> moved {tmp} to the Trash")
        cleaned.append(iid)
    elif iid in vs:
        path = vs[iid][0]
        why = users([path])
        if why:
            failed.append({"id": iid, "error": f"running: {why}"})
            return
        err = trash(path)
        if err:
            failed.append({"id": iid, "error": err})
            return
        say(f"-> moved {path} to the Trash")
        cleaned.append(iid)
    else:
        failed.append({"id": iid, "error": "nothing to clean there now (it changed since the list, or it is information only)"})


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "clean" and argv[2:3] == ["--dry-run"]:
        print(json.dumps(dry_run()))
    elif sub == "clean":
        print(json.dumps(clean(argv[2:])))
    else:
        say(f"agent-leftovers: unknown subcommand {sub!r}")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
