"""Shared by the cleanup plugins build-output, tool-caches and old-versions: what runs where, what points where, mount
points, sizes, the Trash, JSON out. Nothing here changes anything except `trash()`."""
import json, os, re, subprocess, time

HOME = os.path.expanduser("~")
DAY = 86400


def run(cmd, cwd=None, timeout=300, env=None):
    """A command's result; a missing program or a timeout is a failed result (returncode 127 / 124), not an error.
    Output that is not UTF-8 (a file name) is kept byte for byte (surrogateescape), never a crash."""
    try:
        return subprocess.run(cmd, capture_output=True, text=True, errors="surrogateescape", stdin=subprocess.DEVNULL,
                              cwd=cwd or HOME, timeout=timeout, env=env)
    except FileNotFoundError:
        return subprocess.CompletedProcess(cmd, 127, "", f"{cmd[0]}: not found")
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(cmd, 124, "", f"{cmd[0]}: no answer in {timeout} s")


# Every repository under home is read, and any of them may come from someone else (an archive unpacked in
# Downloads). A repository's own config and hooks can name programs that git starts even for a command that only
# reads, so listing a cleanup would run them. These switches turn each of them off for every git call here (git
# passes -c on to the git programs it starts itself):
# - core.fsmonitor: started by ls-files, check-ignore and status;
# - hooks: core.hooksPath=/dev/null stops the hook files in .git/hooks, but git 2.54 and later also run hooks that a
#   config names (hook.<name>.command, from any scope or an include). Every event git knows is switched off with
#   hook.<event>.enabled, and every hook name the repository defines by config with hook.<name>.enabled, by git_filters()
#   (older gits ignore these keys);
# - log.showSignature: git log would start gpg.program;
# - the pager (--no-pager, pager.<command>);
# - every transport (protocol.*.allow=never, GIT_NO_LAZY_FETCH): a partial clone fetches a missing object by itself,
#   through core.sshCommand or a remote's uploadpack;
# - the clean filters a repository defines itself (filter.<name>.clean, .process), which status runs on changed
#   files: emptied per repository by git_filters(). The user's own global or system filters (git-lfs) stay.
# No call here makes git show a diff, so diff.external and textconv are never started.
# Every hook event git 2.56 knows (git help githooks). A newer git may know more: git_filters() covers the names.
GIT_HOOK_EVENTS = (
    "applypatch-msg", "pre-applypatch", "post-applypatch", "pre-commit", "pre-merge-commit", "prepare-commit-msg",
    "commit-msg", "post-commit", "pre-rebase", "post-checkout", "post-merge", "pre-push", "pre-receive", "update",
    "proc-receive", "post-receive", "post-update", "reference-transaction", "push-to-checkout", "pre-auto-gc",
    "post-rewrite", "sendemail-validate", "fsmonitor-watchman", "post-index-change")
GIT_SAFE = ["--no-pager", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null", "-c", "log.showSignature=false",
            "-c", "gc.auto=0", "-c", "maintenance.auto=false", "-c", "protocol.allow=never",
            *[x for p in ("file", "git", "ssh", "http", "https", "ext") for x in ("-c", f"protocol.{p}.allow=never")],
            *[x for e in GIT_HOOK_EVENTS for x in ("-c", f"hook.{e}.enabled=false")]]
GIT_ENV = {"GIT_NO_LAZY_FETCH": "1", "GIT_TERMINAL_PROMPT": "0", "GIT_OPTIONAL_LOCKS": "0", "LC_ALL": "C"}
_git_filters = {}


def _config_names(repo, pattern, env):
    """(scope, key) of the repository's config keys matching pattern, from the repository's own config and any file it
    includes; None when git cannot list them."""
    cmd = ["git", *GIT_SAFE, "-C", repo, "config", "-z", "--show-scope", "--get-regexp", pattern]
    r = run(cmd, timeout=30, env=env)
    scoped = r.returncode in (0, 1)  # 1: no such key at all
    if not scoped:  # git before 2.26 has no --show-scope: every key counts, the user's own too
        r = run([c for c in cmd if c != "--show-scope"], timeout=30, env=env)
    if r.returncode not in (0, 1):
        return None
    parts = [p for p in r.stdout.split("\0") if p]
    entries = zip(parts[0::2], parts[1::2]) if scoped else (("local", p) for p in parts)
    return [(scope, entry.split("\n", 1)[0]) for scope, entry in entries]


def git_filters(repo):
    """The -c switches that empty every filter, and switch off every config hook, the repository's own config (or a
    file it includes) defines, or None when they cannot be listed or carried safely: then git is not run there at all."""
    if repo in _git_filters:
        return _git_filters[repo]
    env = {**os.environ, **GIT_ENV}
    filters = _config_names(repo, r"^filter\.", env)
    hooks = _config_names(repo, r"^hook\..+\.(command|event)$", env)
    out = None
    if filters is not None and hooks is not None:
        # A hook may have any name: its own switch goes in, whatever the event (the event switches are in GIT_SAFE).
        names = {k[len("filter."):].rsplit(".", 1)[0] for scope, k in filters if scope not in ("global", "system")}
        hook_names = {k[len("hook."):].rsplit(".", 1)[0] for _scope, k in hooks}
        if all("=" not in n and "\n" not in n for n in names | hook_names):
            out = [x for n in sorted(names) for v in ("clean=", "smudge=", "process=", "required=false")
                   for x in ("-c", f"filter.{n}.{v}")]
            out += [x for n in sorted(hook_names) for x in ("-c", f"hook.{n}.enabled=false")]
    _git_filters[repo] = out
    return out


def git(repo, *args, timeout=120):
    """git in repo, without any program the repository's own config or hooks name (GIT_SAFE). Paths given to
    ls-files are taken literally (a folder named `p[1]` is not a pattern); check-ignore takes path names, not
    patterns, and refuses that switch. A repository whose filters cannot be turned off is a failed result."""
    flt = git_filters(repo)
    if flt is None:
        return subprocess.CompletedProcess(args, 1, "", f"{repo}: its git config cannot be read safely")
    lit = [] if args[:1] == ("check-ignore",) else ["--literal-pathspecs"]
    return run(["git", *GIT_SAFE, *flt, *lit, "-C", repo, *args], timeout=timeout, env={**os.environ, **GIT_ENV})


def readable(s):
    """Text safe for JSON readers that refuse lone surrogates (serde): undecodable bytes become U+FFFD."""
    return s.encode("utf-8", "surrogateescape").decode("utf-8", "replace") if isinstance(s, str) else s


def emit(obj):
    def fix(o):
        if isinstance(o, dict):
            return {readable(k): fix(v) for k, v in o.items()}
        if isinstance(o, list):
            return [fix(v) for v in o]
        return readable(o)
    print(json.dumps(fix(obj)))


def size(path):
    """Bytes under path (du, no links followed, one file system), or None."""
    r = run(["du", "-sbx", "--", path], timeout=600)
    try:
        return int(r.stdout.split()[0])
    except (IndexError, ValueError):
        return None


def human(n):
    if n is None:
        return "?"
    for unit in ("B", "KB", "MB"):
        if n < 1024:
            return f"{n:.1f} MB" if unit == "MB" else f"{n:.0f} {unit}"
        n /= 1024
    return f"{n:.1f} GB"


def tilde(path):
    return "~" + path[len(HOME):] if path == HOME or path.startswith(HOME + "/") else path


def day(ts):
    return time.strftime("%d.%m.%Y", time.localtime(ts))


def short(text, n=80):
    """text cut to n characters at a word, with an ellipsis: the one-line `summary` of a cleanup item."""
    return text if len(text) <= n else text[:n - 3].rsplit(" ", 1)[0].rstrip(",;:") + "..."


def inside(path, folder):
    """path is folder or under it (both already real paths)."""
    return path == folder or path.startswith(folder.rstrip("/") + "/")


def newest_mtime(folder, depth=1):
    """The newest modification time of folder and its entries, `depth` levels down (links not followed)."""
    newest = 0
    try:
        newest = os.lstat(folder).st_mtime
        if depth > 0 and os.path.isdir(folder) and not os.path.islink(folder):
            for e in os.scandir(folder):
                newest = max(newest, newest_mtime(e.path, depth - 1) if e.is_dir(follow_symlinks=False) else e.stat(follow_symlinks=False).st_mtime)
    except OSError:
        pass
    return newest


# In a Toolbox, a Distrobox or a build container the home folder may be the computer's, but the programs, packages and
# snaps are the container's own: nothing there proves that something of the computer's is gone. The variable is for the
# tests, which also run inside containers.
IN_CONTAINER = os.environ.get("PENJING_IN_CONTAINER", "1" if os.path.exists("/run/.containerenv") or os.path.exists("/.dockerenv") else "0") == "1"


def mounts_within(path):
    """Mount points at or below path, from the kernel's own table. A bind mount of a folder on the same disk has the
    same device number, so du -x, find -xdev and rm --one-file-system cannot see it; this does."""
    real = os.path.realpath(path)
    found = []
    try:
        for line in open("/proc/self/mountinfo", errors="surrogateescape"):
            parts = line.split()
            if len(parts) > 4:
                mp = re.sub(r"\\([0-7]{3})", lambda m: chr(int(m.group(1), 8)), parts[4])
                if inside(mp, real):
                    found.append(mp)
    except OSError:
        found.append("(the mount table could not be read)")
    return found


def real_parent(path):
    """path with its folder resolved (links in it followed) and its last part kept as it is."""
    path = os.path.normpath(path)
    return os.path.join(os.path.realpath(os.path.dirname(path)), os.path.basename(path))


class Processes:
    """One look at the processes: each one's name, working folder, program, arguments, mapped and open files. The
    plugin itself is left out. Other users' processes (root services) show only their arguments."""

    def __init__(self):
        self.rows = []
        me = os.getpid()
        for pid in os.listdir("/proc"):
            if not pid.isdigit() or int(pid) == me:
                continue
            row = {"pid": int(pid), "comm": "", "cwd": "", "exe": "", "args": [], "maps": set(), "paths": [], "start": None}
            try:
                row["comm"] = open(f"/proc/{pid}/comm", errors="surrogateescape").read().strip()
                raw = open(f"/proc/{pid}/cmdline", "rb").read()
                row["args"] = [a for a in raw.decode(errors="surrogateescape").split("\0") if a]
            except OSError:
                continue
            for key in ("cwd", "exe"):
                try:
                    row[key] = os.path.realpath(os.readlink(f"/proc/{pid}/{key}"))
                except OSError:
                    pass
            try:
                for line in open(f"/proc/{pid}/maps", errors="surrogateescape"):
                    parts = line.split(None, 5)
                    if len(parts) == 6 and parts[5].startswith("/"):
                        row["maps"].add(parts[5].strip().removesuffix(" (deleted)"))
            except OSError:
                pass
            try:
                fds = os.listdir(f"/proc/{pid}/fd")
            except OSError:
                fds = []
            for fd in fds:
                try:
                    t = os.readlink(f"/proc/{pid}/fd/{fd}")
                except OSError:
                    continue  # closed meanwhile: the others still count
                if t.startswith("/"):
                    row["maps"].add(t.removesuffix(" (deleted)"))
            # Arguments that are paths, resolved once: absolute ones, and relative ones against the process's own
            # folder (`dev/a/.venv/bin/python` started from home).
            # Only the folder part is resolved: a venv's bin/python is a link out of the venv, and it is the venv
            # that is in use.
            for a in row["args"]:
                if a.startswith("/"):
                    row["paths"].append(real_parent(a))
                elif "/" in a and row["cwd"] and not a.startswith("-") and "://" not in a:
                    row["paths"].append(real_parent(os.path.join(row["cwd"], a.split("=", 1)[-1])))
            row["start"] = start_time(pid)
            self.rows.append(row)

    def users(self, folder, cwd=True):
        """Names of processes that work in folder (their folder, program, a mapped or open file, or an argument that
        is a path in it)."""
        real = os.path.realpath(folder)
        names = set()
        for r in self.rows:
            hit = (cwd and r["cwd"] and inside(r["cwd"], real)) or (r["exe"] and inside(r["exe"], real)) \
                or any(inside(m, real) for m in r["maps"]) or any(inside(a, real) for a in r["paths"])
            if hit:
                names.add(r["comm"] or str(r["pid"]))
        return names

    def why_busy(self, folder, cwd=True):
        users = self.users(folder, cwd)
        if not users:
            return None
        if users & {"claude", "disclaimer"}:
            return "a Claude Code session is open in it"
        return "in use by " + ", ".join(sorted(users)[:3])

    def running(self, *names):
        """Processes running one of these programs: by name (a node tool sets its title to `npm install x`), a script
        of that name run by node or python, or `python -m NAME`."""
        found = []
        strip = lambda w: re.sub(r"(-cli)?\.(c?js|mjs|py)$", "", os.path.basename(w))
        for r in self.rows:
            words = [r["comm"].split()[0] if r["comm"].split() else ""]
            if r["args"]:
                words.append(r["args"][0].split()[0] if r["args"][0].split() else "")
                words += r["args"][1:2]
            words = [strip(w) for w in words]
            for i, a in enumerate(r["args"][:-1]):
                if a == "-m":
                    words.append(r["args"][i + 1])
            if any(w in names for w in words):
                found.append(r)
        return found


_BOOT = None


def start_time(pid):
    """When a process started (seconds since the epoch), or None."""
    global _BOOT
    try:
        if _BOOT is None:
            _BOOT = next(int(l.split()[1]) for l in open("/proc/stat") if l.startswith("btime "))
        stat = open(f"/proc/{pid}/stat", errors="surrogateescape").read()
        ticks = int(stat.rsplit(")", 1)[1].split()[19])
        return _BOOT + ticks / os.sysconf("SC_CLK_TCK")
    except (OSError, ValueError, IndexError, StopIteration):
        return None


# Where something the user starts can point into a project: commands (and every folder on PATH), launchers,
# autostart, user and system services, global node packages of npm, nvm, fnm, volta, mise and bun, Jupyter kernels,
# browser native-messaging hosts, GNOME extensions, the desktop, shell start files, git's config, the crontab, Claude's
# MCP servers and hooks, the config files under ~/.config, and running containers' mounts.
LINK_DIRS = ["~/.local/bin", "~/bin", "/usr/local/bin", "~/.local/share/applications", "~/.config/autostart",
             "~/.config/systemd/user", "/etc/systemd/system", "/etc/systemd/user", "~/.local/lib/node_modules",
             "/usr/local/lib/node_modules", "/usr/lib/node_modules", "~/.npm-global/lib/node_modules",
             "~/.npm-global/bin", "~/.bun/install/global/node_modules", "~/.bun/bin", "~/.local/share/pnpm",
             "~/.cargo/bin", "~/.bashrc.d", "~/.config/fish/conf.d", "~/.config/fish/functions",
             "~/.config/environment.d", "~/.mozilla/native-messaging-hosts",
             "~/.config/google-chrome/NativeMessagingHosts", "~/.config/chromium/NativeMessagingHosts",
             "~/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts", "~/.local/share/gnome-shell/extensions",
             "~/Desktop", "~/.volta/bin"]
LINK_GLOBS = ["~/.local/share/jupyter/kernels/*", "/usr/share/jupyter/kernels/*", "~/.nvm/versions/node/*/lib/node_modules",
              "~/.nvm/versions/node/*/bin", "~/.local/share/fnm/node-versions/*/installation/lib/node_modules",
              "~/.local/share/mise/installs/node/*/lib/node_modules", "~/.volta/tools/image/packages/*"]
SHELL_FILES = ["~/.bashrc", "~/.bash_profile", "~/.bash_aliases", "~/.profile", "~/.zshrc", "~/.zshenv",
               "~/.zprofile", "~/.zlogin", "~/.config/fish/config.fish", "~/.gitconfig", "~/.config/git/config",
               "~/.xprofile", "~/.xinitrc"]
# Under ~/.config: these folders hold history and recently opened folders (an editor's list of every project), not
# what runs; reading them would keep every project ever opened. Their run settings are read elsewhere.
CONFIG_SKIP = {"Code", "Code - OSS", "Cursor", "VSCodium", "Windsurf", "google-chrome", "chromium", "BraveSoftware",
               "microsoft-edge", "JetBrains", "Claude", "Slack", "discord", "Signal", "obsidian", "libreoffice",
               "pulse", "dconf", "ibus", "evolution", "session", "gtk-3.0", "gtk-4.0", "nautilus", "Trolltech.conf"}
CONFIG_SKIP_FILE = re.compile(r"(recent|history|bookmark|session|state|logs?$|cache|\.xbel$|\.log$|\.jsonl$|\.lock$)", re.I)
CLAUDE_FILES = ["~/.claude.json", "~/.claude/settings.json", "~/.claude/settings.local.json",
                "~/.config/Claude/claude_desktop_config.json"]


class References:
    """Everything above that points into a folder: a link that resolves there, or a text that names the path."""

    def __init__(self):
        self.links, self.texts = [], []  # (where, real target), (where, text)
        dirs = [os.path.expanduser(d) for d in LINK_DIRS]
        for g in LINK_GLOBS:
            dirs += __import__("glob").glob(os.path.expanduser(g))
        dirs += [d for d in os.environ.get("PATH", "").split(":") if d.startswith("/")]
        r = run(["npm", "prefix", "-g"], timeout=20)
        if r.returncode == 0 and r.stdout.strip().startswith("/"):
            dirs += [os.path.join(r.stdout.strip(), "lib", "node_modules"), os.path.join(r.stdout.strip(), "bin")]
        for d in dict.fromkeys(dirs):
            for path in self._entries(d):
                self._add(path)
        for f in SHELL_FILES:
            self._add(os.path.expanduser(f))
        self._config()
        self._claude()
        self._containers()
        r = run(["crontab", "-l"], timeout=10)
        if r.returncode == 0:
            self.texts.append(("your crontab", r.stdout))

    @staticmethod
    def _entries(d):
        try:
            names = os.listdir(d)
        except OSError:
            return []
        out = []
        for n in names:
            p = os.path.join(d, n)
            out.append(p)
            # One level more: @scope folders of node packages, *.wants folders of units, a kernel's folder.
            if (n.startswith("@") or n.endswith(".wants") or n == "kernel.json") and os.path.isdir(p) and not os.path.islink(p):
                out += [os.path.join(p, m) for m in os.listdir(p)]
        return out

    def _add(self, path):
        try:
            if os.path.islink(path):
                self.links.append((path, os.path.realpath(path)))
            elif os.path.isfile(path) and os.path.getsize(path) <= 256 * 1024:
                with open(path, "rb") as f:
                    head = f.read()
                if b"\0" not in head[:4096]:
                    self.texts.append((path, head.decode(errors="surrogateescape")))
        except OSError:
            pass

    def _config(self):
        base = os.path.join(HOME, ".config")
        seen = 0
        for root, dirs, files in os.walk(base):
            depth = root[len(base):].count(os.sep)
            dirs[:] = [d for d in dirs if d not in CONFIG_SKIP and not CONFIG_SKIP_FILE.search(d) and depth < 4]
            for f in files:
                if seen > 5000:
                    return
                if not CONFIG_SKIP_FILE.search(f):
                    seen += 1
                    self._add(os.path.join(root, f))

    def _claude(self):
        """Claude Code's and Claude Desktop's MCP servers, hooks and status line: commands that run from a project.
        Their lists of projects opened are left out."""
        def strings(o):
            if isinstance(o, str):
                yield o
            elif isinstance(o, dict):
                for v in o.values():
                    yield from strings(v)
            elif isinstance(o, list):
                for v in o:
                    yield from strings(v)

        def runnable(o):
            if isinstance(o, dict):
                for k, v in o.items():
                    if k in ("mcpServers", "hooks", "statusLine"):
                        yield from strings(v)
                    else:
                        yield from runnable(v)
            elif isinstance(o, list):
                for v in o:
                    yield from runnable(v)

        for f in CLAUDE_FILES:
            f = os.path.expanduser(f)
            try:
                data = json.load(open(f, errors="surrogateescape"))
            except (OSError, ValueError):
                continue
            self.texts.append((f, "\n".join(runnable(data))))

    def _containers(self):
        for tool in ("podman", "docker"):
            r = run([tool, "ps", "-q"], timeout=15)
            ids = r.stdout.split() if r.returncode == 0 else []
            if not ids:
                continue
            r = run([tool, "inspect", "--format", "{{range .Mounts}}{{.Source}}\n{{end}}", *ids], timeout=30)
            for src in r.stdout.split("\n") if r.returncode == 0 else []:
                if src.startswith("/"):
                    self.links.append((f"a running {tool} container", os.path.realpath(src)))

    def pointing_into(self, folder):
        """Where the first reference to folder is (a path with ~), or None."""
        real = os.path.realpath(folder)
        for where, target in self.links:
            if inside(target, real) or (where.startswith("a running") and inside(real, target)):
                return tilde(where)
        forms = {folder, real}
        for f in list(forms):
            if f.startswith(HOME + "/"):
                rel = f[len(HOME):]
                forms |= {"~" + rel, "$HOME" + rel, "${HOME}" + rel}
        pat = re.compile("(" + "|".join(re.escape(f) for f in sorted(forms, key=len, reverse=True)) + r")(?=[/\s\"'`:;)=,]|$)")
        for where, text in self.texts:
            if pat.search(text):
                return tilde(where)
        return None


def trash(path):
    """Move to the Trash with gio (restorable); (ok, error). Checked: the path must be gone after."""
    if mounts_within(path):
        return False, "a mount point is inside it"
    r = run(["gio", "trash", "--", path], timeout=600)
    if r.returncode != 0:
        return False, r.stderr.strip() or "gio trash failed"
    if os.path.lexists(path):
        return False, "still there after gio trash"
    return True, None
