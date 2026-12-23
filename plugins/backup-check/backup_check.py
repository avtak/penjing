#!/usr/bin/env python3
"""Backup check: read-only. Says what penjing looked at and what it found, never that you are safe.

status   {"group", "description", "checks": [{"id", "name", "state": ok|warn|unknown, "detail"}]}

- tools: a backup tool that runs: timers (the system's and yours) and your crontab whose command names restic,
  borg, borgmatic, duplicity, deja-dup, kopia, rsnapshot, rsync, rclone, btrbk, snapper or timeshift; Déjà Dup's own
  schedule; Timeshift, Snapper and btrbk configuration; Pika Backup and Vorta. A timer of your own with "backup" in
  its name is named, but penjing cannot tell what it copies. Snapshots on the same disk are named as such: they do
  not survive the disk.
- no-remote, unpushed: git repositories under your home folder (4 folders deep; caches and build output skipped)
  with no remote, or with commits no remote has.
- ignored-data: git-ignored files and folders of 500 MB or more inside those repositories that are not build output
  or caches (data sets, models): git does not carry them anywhere.
- backup-ignore: ~/.config/penjing/backup-ignore (or under XDG_CONFIG_HOME), one entry per line, # comments. A folder
  (~/scratch): repositories and ignored data at or under it are not checked. FOLDER:BRANCH-GLOB (~/dev/x:br/*): those
  local branches of that repository are not counted as unpushed. A check the list shortened says so.
A check without findings is "ok" for what it looked at, and its words say what that was."""
import glob, json, os, re, shutil, subprocess, sys
from datetime import datetime

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from care_common import emit, git as safe_git  # noqa: E402  (git without the programs a repository's own config names)

HOME = os.path.expanduser("~")
SKIP = {"node_modules", "target", ".cache", ".local", ".var", ".cargo", ".rustup", ".npm", ".mozilla", ".steam",
        ".git", "worktrees", "Trash"}
DEPTH = 4
BIG = int(os.environ.get("PENJING_BACKUP_BIG_MB", "500")) * 1024 * 1024  # the override is for tests
# Ignored folders and files that are rebuilt or fetched again (as plugins/worktrees).
DISPOSABLE = {"node_modules", "target", "dist", "build", "out", ".venv", "venv", "env", "__pycache__", ".pytest_cache",
              ".mypy_cache", ".ruff_cache", ".next", ".nuxt", ".turbo", ".gradle", ".parcel-cache", ".svelte-kit",
              ".cache", "coverage", ".tox", ".eggs", "zig-cache", ".zig-cache", "bin", "obj", ".dart_tool", ".idea",
              ".vscode", ".ipynb_checkpoints"}
# Coding agents' folder in a repository: its worktrees (checkouts of the same repository) and settings.
AGENTS = ".claude"
DISPOSABLE_SUFFIX = (".pyc", ".pyo", ".o", ".egg-info", ".log")
TOOLS = ("restic", "borg", "borgmatic", "duplicity", "deja-dup", "duplicati", "kopia", "rsnapshot", "rsync", "rclone",
         "btrbk", "snapper", "timeshift", "pika-backup", "vorta", "rdiff-backup", "bupstash", "bup")
SNAPSHOT_ONLY = {"snapper", "btrbk", "timeshift"}
COPY_ONLY = {"rsync", "rclone"}  # copy tools: a timer running one may back up, or deploy, or sync a website
STALE_DAYS = 14  # same-disk snapshots, unless configured to send elsewhere


def run(*cmd, timeout=30, cwd=None):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=timeout, cwd=cwd,
                           env={**os.environ, "LC_ALL": "C", "SYSTEMD_COLORS": "0", "SYSTEMD_PAGER": "",
                                "GIT_OPTIONAL_LOCKS": "0"})
        return r.returncode, r.stdout, r.stderr
    except (OSError, subprocess.TimeoutExpired) as e:
        return 127, "", str(e)


def check(cid, name, state, detail):
    return {"id": cid, "name": name, "state": state, "detail": detail}


def human(b):
    v, units, i = float(b), ["B", "KB", "MB", "GB", "TB"], 0
    while v >= 1000 and i < len(units) - 1:
        v /= 1024
        i += 1
    return f"{int(v)} B" if i == 0 else f"{v:.1f} {units[i]}"


def tilde(p):
    return "~" + p[len(HOME):] if p == HOME or p.startswith(HOME + "/") else p


def ignore_file():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config")
    return os.path.join(base, "penjing/backup-ignore")


def read_ignore():
    """(folders, {folder: [branch globs]}) from the backup-ignore file; empty when there is none."""
    folders, branches = [], {}
    try:
        lines = open(ignore_file(), errors="replace").read().splitlines()
    except OSError:
        return folders, branches
    for line in lines:
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        folder, glob_ = line.rsplit(":", 1) if ":" in line else (line, "")
        folder = os.path.normpath(os.path.expanduser(folder.strip())) if folder.strip() else ""
        if not folder:
            continue
        if glob_.strip():
            branches.setdefault(folder, []).append(glob_.strip())
        else:
            folders.append(folder)
    return folders, branches


def under(path, folder):
    return path == folder or path.startswith(folder.rstrip("/") + "/")


HINT = " To stop warning about a folder or branch, add it to ~/.config/penjing/backup-ignore."


def listing(names, n=3):
    return ", ".join(names[:n]) + (f" and {len(names) - n} more" if len(names) > n else "")


# ---- backup tools ------------------------------------------------------------------------------------------

def tool_in(text):
    """The first backup tool a command line names, by program name."""
    for word in re.split(r"[\s;|&'\"=()]+", text):
        base = os.path.basename(word)
        if base in TOOLS:
            return base
    return None


def timers(user):
    """[(timer, its command, when it last fired, the service's last result)] for the timers that are on."""
    scope = ["--user"] if user else []
    rc, out, _ = run("systemctl", *scope, "list-timers", "--no-legend", "--plain", "--no-pager")
    if rc != 0:
        return []
    found = []
    for line in out.splitlines():
        words = line.split()
        if len(words) < 2 or not words[-1].endswith(".service") or not words[-2].endswith(".timer"):
            continue
        timer, service = words[-2], words[-1]
        _, show, _ = run("systemctl", *scope, "show", "-p", "ExecStart", "-p", "Result", "--", service)
        props = dict(l.split("=", 1) for l in show.splitlines() if "=" in l)
        _, last, _ = run("systemctl", *scope, "show", "-p", "LastTriggerUSec", "--value", "--", timer)
        m = re.search(r"argv\[\]=([^;]*)", props.get("ExecStart", ""))
        found.append((timer, (m.group(1) if m else props.get("ExecStart", "")).strip(), last.strip(), props.get("Result", "")))
    return found


def when(stamp):
    """'Mon 2026-11-17 11:10:08 CET' or '2026-11-17T10:00:00Z' -> a date, None when it never ran."""
    m = re.search(r"(\d{4}-\d{2}-\d{2})", stamp or "")
    return datetime.strptime(m.group(1), "%Y-%m-%d") if m else None


def ran(stamp, result=""):
    """(words, fresh): ', last ran 15 November 2026' and whether that is a success in the last STALE_DAYS days."""
    d = when(stamp)
    if not d:
        return ", has not run yet", False
    failed = result not in ("", "success")
    words = f", last ran {d.strftime('%-d %B %Y')}" + (" and failed" if failed else "")
    return words, not failed and (datetime.now() - d).days <= STALE_DAYS


def gsetting(schema, key):
    if not shutil.which("gsettings"):
        return None
    rc, out, _ = run("gsettings", "get", schema, key, timeout=5)
    return out.strip() if rc == 0 else None


def flatpak_apps():
    if not shutil.which("flatpak"):
        return set()
    rc, out, _ = run("flatpak", "list", "--app", "--columns=application", timeout=20)
    return set(out.split()) if rc == 0 else set()


def tools():
    """found: backup tools that ran successfully lately; stale: set up but failed, never ran or not lately; own: things
    that may be backups that Penjing cannot judge; snapshots: same-disk snapshots."""
    found, stale, own, snapshots, looked = [], [], [], [], []
    for user in (False, True):
        for timer, cmd, last, result in timers(user):
            t = tool_in(cmd)
            words, fresh = ran(last, result)
            mine = " (yours)" if user else ""
            if t in SNAPSHOT_ONLY:
                snapshots.append(f"{timer}{mine} ({t}){words}")
            elif t in COPY_ONLY:
                own.append(f"{timer}{mine} runs {t}{words}")
            elif t:
                (found if fresh else stale).append(f"{timer}{mine} runs {t}{words}")
            elif "backup" in timer.lower():
                own.append(f"{timer}{mine}, named like a backup, runs {tilde(cmd.split()[0]) if cmd else 'a command'}{words}")
    looked.append("timers")
    if shutil.which("crontab"):
        looked.append("your crontab")
    rc, out, _ = run("crontab", "-l", timeout=5)
    crons = [("your crontab", out if rc == 0 else "")]
    for f in glob.glob("/etc/cron.d/*") + glob.glob("/etc/cron.daily/*") + glob.glob("/etc/cron.hourly/*"):
        try:
            crons.append((f, open(f, errors="replace").read()))
        except OSError:
            continue
    looked.append("/etc/cron.*")
    for where, text in crons:
        for line in text.splitlines():
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            t = tool_in(line)
            if t:
                # A cron entry leaves no record of its last run that penjing can read.
                (snapshots if t in SNAPSHOT_ONLY else own).append(f"{where} runs {t} (when it last ran is not recorded)")
                break
    apps = flatpak_apps()
    periodic = gsetting("org.gnome.DejaDup", "periodic")
    if periodic is not None or shutil.which("deja-dup") or "org.gnome.DejaDup" in apps:
        if periodic == "true":
            last = (gsetting("org.gnome.DejaDup", "last-backup") or "").strip("'")
            words, fresh = ran(last)
            (found if fresh else stale).append(f"Déjà Dup, on its own schedule{words}")
        elif periodic == "false":
            own.append("Déjà Dup is installed, but its automatic backups are off")
        else:
            own.append("Déjà Dup is installed; whether it backs up on its own could not be read")
    looked.append("Déjà Dup")
    if "org.gnome.World.PikaBackup" in apps or shutil.which("pika-backup"):
        own.append("Pika Backup is installed (Penjing cannot read its schedule or last run)")
    if "com.borgbase.Vorta" in apps or shutil.which("vorta"):
        own.append("Vorta is installed (Penjing cannot read its schedule or last run)")
    looked.append("Pika Backup, Vorta")
    if os.path.isdir("/etc/snapper/configs"):
        try:
            configs = sorted(os.listdir("/etc/snapper/configs"))  # root only on openSUSE: then say so, do not crash
        except OSError:
            configs = ["its configs need root to list"]
        if configs:
            snapshots.append("Snapper (" + ", ".join(configs) + ")")
    if os.path.exists("/etc/timeshift/timeshift.json") or os.path.exists("/etc/timeshift.json"):
        snapshots.append("Timeshift is set up")
    if os.path.exists("/etc/btrbk/btrbk.conf") or os.path.exists("/etc/btrbk.conf"):
        snapshots.append("btrbk is set up")
    looked.append("Snapper, Timeshift, btrbk")

    notes = []
    if stale and found:
        notes.append(f"Not running well: {listing(stale)}.")
    if own:
        notes.append(f"{'Also' if found or stale else 'Found'}: {listing(own)}; Penjing cannot tell what "
                     f"{'it copies' if len(own) == 1 else 'they copy'}.")
    if snapshots:
        notes.append(f"Snapshots: {listing(snapshots)}; snapshots on the same disk do not survive the disk.")
    tail = (" " + " ".join(notes)) if notes else ""
    if found:
        return check("tools", "Backup tools", "ok",
                     f"Ran lately: {listing(found)}. Penjing does not check what it covers or whether a restore works.{tail}")
    if stale:
        return check("tools", "Backup tools", "warn",
                     f"Set up, but not run successfully in the last {STALE_DAYS} days: {listing(stale)}.{tail}")
    lead = "No backup tool Penjing knows runs on its own" if own else "No backup tool found that runs on its own"
    return check("tools", "Backup tools", "warn", f"{lead}. Looked at: {', '.join(looked)}.{tail}")


# ---- git repositories --------------------------------------------------------------------------------------

def repositories():
    """Main checkouts (a .git folder) under home, at most DEPTH folders deep, links not followed."""
    found = []
    for root, dirs, _files in os.walk(HOME):
        depth = root[len(HOME):].count(os.sep)
        if ".git" in dirs and os.path.isdir(os.path.join(root, ".git")):
            found.append(root)
        dirs[:] = [d for d in dirs if d not in SKIP and depth < DEPTH and not os.path.islink(os.path.join(root, d))]
    return sorted(found)


def disposable(rel):
    parts = rel.rstrip("/").split("/")
    return any(p in DISPOSABLE for p in parts) or parts[-1].endswith(DISPOSABLE_SUFFIX)


def disk_bytes(path):
    try:
        r = subprocess.run(["du", "-sx", "-B1", "--", path], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=120)
        return int(r.stdout.split()[0])
    except (IndexError, ValueError, subprocess.TimeoutExpired, OSError):
        return None


def local_url(url):
    """A remote on this computer: a path or file:// address (another folder on the same disk is not elsewhere)."""
    return url.startswith(("/", "~", ".", "file://")) or (":" not in url and "@" not in url)


def look_at(repo, globs=()):
    """{remotes, local (every remote is on this computer), unpushed (commits on local branches no remote-tracking
    branch has), ignored [(path, bytes)]}. Raises RuntimeError when git cannot read the repository."""
    def git(*a):
        r = safe_git(repo, *a, timeout=60)
        return r.returncode, r.stdout, r.stderr
    rc, out, err = git("remote", "-v")
    if rc != 0:
        raise RuntimeError(err.strip().splitlines()[-1] if err.strip() else "git remote failed")
    urls = {l.split()[1] for l in out.splitlines() if len(l.split()) >= 2}
    remotes = sorted({l.split()[0] for l in out.splitlines() if l.split()})
    unpushed = skipped = 0
    if remotes:
        counts = []
        for ex in ([f"--exclude={g}" for g in globs], []) if globs else ([],):
            rc, out, err = git("rev-list", "--count", *ex, "--branches", "--not", "--remotes")
            if rc != 0 or not out.strip().isdigit():
                raise RuntimeError(err.strip().splitlines()[-1] if err.strip() else "git rev-list failed")
            counts.append(int(out.strip()))
        unpushed = counts[0]
        skipped = counts[-1] - counts[0]
    rc, out, _ = git("ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z")
    sizes = {}
    if rc == 0:
        for rel in (r.rstrip("/") for r in out.split("\0") if r):
            if disposable(rel) or AGENTS in rel.split("/"):
                continue  # build output; an agent's folder (its worktrees are git's own)
            p = os.path.join(repo, rel)
            if os.path.islink(p) or os.path.exists(os.path.join(p, ".git")):
                continue  # a link, or a checkout of its own
            size = os.lstat(p).st_blocks * 512 if os.path.isfile(p) else disk_bytes(p)
            # Summed per top folder: many ignored files beside tracked ones add up (*.csv in data/).
            top = rel.split("/")[0]
            sizes[top] = sizes.get(top, 0) + (size or 0)
    ignored = [(os.path.join(repo, top), b) for top, b in sizes.items() if b >= BIG]
    return {"remotes": remotes, "local": bool(urls) and all(local_url(u) for u in urls), "unpushed": unpushed, "skipped": skipped, "ignored": ignored}


def grouped(paths):
    """Repositories in one folder two levels under home counted together: '~/scratch/models (96 repositories)'."""
    groups = {}
    for p in paths:
        rel = p[len(HOME) + 1:].split("/") if p.startswith(HOME + "/") else [p]
        groups.setdefault("/".join(rel[:2]), []).append(p)
    out = []
    for key, ps in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0])):
        if len(ps) > 2:
            out.append(f"{tilde(os.path.join(HOME, key))} ({len(ps)} repositories)")
        else:
            out += [tilde(x) for x in ps]
    return out


def repo_checks():
    repos = repositories()
    ign_folders, ign_branches = read_ignore()
    skipped_repos = [r for r in repos if any(under(r, f) for f in ign_folders)]
    repos = [r for r in repos if r not in skipped_repos]
    used_folders = {f for f in ign_folders if any(under(r, f) for r in skipped_repos)}
    skipped_commits = skipped_data = 0
    seen = f"{len(repos)} git repositor{'ies' if len(repos) != 1 else 'y'} under your home folder"
    no_remote, local, unpushed, ignored, unread = [], [], [], [], []
    for r in repos:
        try:
            info = look_at(r, ign_branches.get(r, ()))
        except (OSError, RuntimeError) as e:
            unread.append(f"{tilde(r)} ({e})")
            continue
        if not info["remotes"]:
            no_remote.append(r)
        elif info["local"]:
            local.append(r)
        if info["remotes"] and info["unpushed"]:
            unpushed.append(f"{tilde(r)} ({info['unpushed']} commit{'s' if info['unpushed'] != 1 else ''})")
        skipped_commits += info["skipped"]
        keep = [(p, b) for p, b in info["ignored"] if not any(under(p, f) for f in ign_folders)]
        skipped_data += len(info["ignored"]) - len(keep)
        ignored += keep
    out = []
    n_folders = len(used_folders)
    plural = lambda n, w: f"{n} {w}" if n == 1 else f"{n} {w}s"
    note_repos = (f" ({plural(len(skipped_repos), 'repository').replace('repositorys', 'repositories')} in "
                  f"{plural(n_folders, 'ignored folder')} not counted, backup-ignore.)") if skipped_repos else ""
    note_commits = (f" ({plural(skipped_commits, 'commit')} on ignored branches not counted, backup-ignore.)"
                    if skipped_commits else "")
    note_data = (f" ({plural(len(ign_folders), 'ignored folder')} not "
                 f"checked, backup-ignore.)" if skipped_repos or skipped_data else "")
    unread_text = f" Git could not read {len(unread)}: {listing(unread, 3)}." if unread else ""
    with_remote = len(repos) - len(no_remote) - len(unread)
    local_text = (f" {len(local)} more {'has' if len(local) == 1 else 'have'} only a remote on this computer (a folder, "
                  f"not elsewhere): {listing(grouped(local), 3)}.") if local else ""
    if no_remote or local:
        n = f"{len(no_remote)} of {seen} exist only here" if no_remote else f"Of {seen}, none lacks a remote"
        shown = f": {listing(grouped(no_remote), 5)}" if no_remote else ""
        out.append(check("no-remote", "Repositories with no remote", "warn",
                         f"{n}{shown}.{local_text} Add a remote elsewhere and push, or make sure a backup covers them.{unread_text}{note_repos}{HINT}"))
    else:
        state = "unknown" if unread and not with_remote else "ok"
        out.append(check("no-remote", "Repositories with no remote", state,
                         (f"Each of the {with_remote} readable of {seen} has a remote.{unread_text}" if unread else
                          f"Each of the {seen} has a remote.") + note_repos))
    scope = (f"In the {with_remote} repositor{'ies' if with_remote != 1 else 'y'} with a remote"
             if with_remote != len(repos) else "In all of them")
    if unpushed:
        out.append(check("unpushed", "Commits not pushed", "warn",
                         f"Commits no remote has, in {listing(unpushed, 5)}. git push sends them. Uncommitted changes "
                         "and stashes are not looked at." + note_commits + HINT))
    elif with_remote:
        out.append(check("unpushed", "Commits not pushed", "ok",
                         f"{scope}, every commit on a branch is on a remote too, as far as git last heard from it. "
                         "Uncommitted changes and stashes are not looked at." + note_commits))
    else:
        out.append(check("unpushed", "Commits not pushed", "unknown", "No repository with a remote to compare with."))
    if ignored:
        ignored.sort(key=lambda x: -x[1])
        total = sum(b for _, b in ignored)
        shown = [f"{tilde(p)} ({human(b)})" for p, b in ignored]
        out.append(check("ignored-data", "Data git leaves out", "warn",
                         f"{human(total)} that git ignores, so no push carries it: {listing(shown, 4)}. "
                         "It exists only here unless a backup covers it." + note_data + HINT))
    else:
        out.append(check("ignored-data", "Data git leaves out", "ok",
                         f"No ignored file or folder of {human(BIG)} or more in them, besides build output and caches." + note_data))
    return out


def status():
    checks = [tools(), *repo_checks()]
    return {"group": "What else is backed up",
            "description": "What Penjing can see from here. It does not mean the rest is safe: files outside git "
                           "repositories, and anything a check did not look at, are not judged.",
            "checks": checks}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "status":
        emit(status())
        return 0
    print(f"backup-check: unknown subcommand {sub!r}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
