#!/usr/bin/env python3
"""Run PackageKit's command so polkit may show the password dialog, and answer its question.

`pkcon -y` means --noninteractive: it skips "Proceed with changes? [N/y]" and also tells polkit never to ask,
so where an update needs a password (Ubuntu, a local RPM on Fedora) polkit refuses at once ("Failed to obtain
authentication", KDE VM, 17.11.2026). Without -y pkcon reads the answer only from a terminal, and only after
asking. So: run it in a pseudo-terminal, pass its output through, answer "y" to that one question and "n" to
any other [N/y] question (never agree to something unplanned). Exit code: the command's.
PackageKit 1.3 and later bring pkgcli, and some distributions ship only that (Ubuntu 26.04, Arch). It prints the same
plan and asks the same question (both from packagekit-glib2's pk-task-text.c), so it is driven the same way.
Usage: pkcon_ask.py [--plan] ARGS...   (as for `pkcon -p ARGS...`: refresh, update, install, install-local, remove)
  --may-downgrade NAME,NAME (first): these may go back to an older version, as the user was shown.
  --plan: answer "n" to everything, to read the plan. Only for something the user asked for already: when PackageKit
  has nothing to add to what was asked, it does not ask, it does it (pk-task.c, pk_task_simulate_ready_cb).
Exit code: the command's, or 3 when penjing answered "n" to a question (a refused plan, a package choice, an untrusted
package): then nothing was done, whatever the command said (review 20.12.2026). --plan never exits 3."""
import os, pty, re, shutil, subprocess, sys, time

# pkcon where it exists, else pkgcli.
TOOL = "pkcon" if shutil.which("pkcon") else "pkgcli"
PROCEED = b"Proceed with changes? [N/y]"
# For a name that fits several packages both want a number, and would wait for one for ever. "None of them" is 0 for
# pkgcli. pkcon asks again after a 0, so there it is the end of input (pk_console_get_number).
CHOOSE = b"Please choose the correct package:"
NONE = b"\x04" if TOOL == "pkcon" else b"0\n"
# The question is printed before the terminal is set up, and that drops what was typed until then
# (pk_readline_unbuffered: tcsetattr with TCSAFLUSH). So never answer at once.
PAUSE = 0.3
# A question about unsigned or untrusted packages: "yes" only when the caller chose --allow-untrusted itself
# (penjing does that for a checksum-verified download, or a file the user picked).
UNTRUSTED = (b"untrusted", b"unsigned", b"not signed")
# A plan that also removes, obsoletes (replaces and removes) or downgrades packages is refused: apt can remove a
# conflicting package to install another (chrony would remove systemd-timesyncd; phase 6's review, 17.11.2026).
# Penjing never removes by surprise. The command runs in English (LC_ALL=C below), so these are its own words.
# Two exceptions: an update that takes the oldest kernel away for the new one (oldest_kernels()), and the packages the
# user puts back to an older version (only_downgrades()).
REFUSED = (b"have to be removed", b"have to be obsoleted", b"have to be downgraded")
ESC = re.compile(rb"\x1b\[[0-9;?]*[A-Za-z]")  # pkgcli's colours and progress bars
BAR = re.compile(rb"\[(?:[= ]|\xe2\x96[\x80-\x9f]){10}")  # "[====", or the same in block characters


def command(args, tool=None):
    """The command line: pkcon's words, or the same for pkgcli."""
    tool = tool or TOOL
    if tool == "pkcon":
        return ["pkcon", "-p", *args]
    sub, rest = (args[0], list(args[1:])) if args else ("", [])
    if sub in ("install", "install-local"):
        # pkgcli installs a file through "install" too. And it removes unused packages unless told not to: never here.
        return ["pkgcli", "--no-color", "install", "--no-autoremove", *rest]
    if sub == "remove":
        return ["pkgcli", "--no-color", "remove", "--no-autoremove", *rest]
    return ["pkgcli", "--no-color", *args]


def said(*cmd):
    """What a command prints, or "" when it is not there or fails."""
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=30, env={**os.environ, "LC_ALL": "C.UTF-8"}).stdout
    except (OSError, subprocess.SubprocessError):
        return ""


def newer(a, b):
    """RPM's own word on whether version a is newer than b."""
    if not all(re.fullmatch(r"[\w.+~^:-]+", v, re.A) for v in (a, b)):
        return False
    return said("rpm", "--eval", f'%{{lua: print(rpm.vercmp("{a}", "{b}"))}}').strip() == "1"


def choice(text, names):
    """The number to answer when a name fits several packages: the asked-for name, for this computer's processor, in the
    version the package manager itself would take. A repository can hold one package for every processor, and as a source
    package (Sublime Text on Ubuntu and Debian, Penjing on COPR, 20.12.2026). None of them unless exactly one fits."""
    # By the package manager, as system.sh: a Fedora can have dpkg too, and an Ubuntu rpm.
    apt = not any(shutil.which(t) for t in ("dnf5", "dnf", "zypper"))
    arch = said("dpkg", "--print-architecture").strip() if apt else os.uname().machine
    # pkgcli: "2. sublime-text_4215.amd64 [sublime_text-apt/stable-]"; pkcon: "2. sublime-text-4215.amd64 [...]"
    fit = [(n, name, ver) for name in names
           for n, ver, a in re.findall(rf"^(\d+)\. {re.escape(name)}[-_](\d\S*)\.(\w+) \[", text, re.M)
           if a in (arch, "all", "noarch")]
    if len(fit) > 1 and apt:
        want = {name: re.search(r"Candidate: (\S+)", said("apt-cache", "policy", "--", name)) for _, name, _ in fit}
        fit = [f for f in fit if want[f[1]] and want[f[1]].group(1) == f[2]]
    elif len(fit) > 1:
        fit = [f for f in fit if not any(newer(o[2], f[2]) for o in fit if o[1] == f[1])]
    return fit[0][0].encode() + b"\n" if len(fit) == 1 else NONE


HEADER = re.compile(r"The following packages have to be (\w+):")
PRINTED = re.compile(r"(.+)[-_](?:\d+:)?(\d[^-_:]*-[^-]+)\.(\w+)", re.A)  # "kernel_7.3.8-300.fc45.x86_64", or with a "-"


def sections(plan):
    """The plan's lists, {"removed": [(name, version, arch)], "updated": ...}, or None when a line in one cannot be read: it
    may hide a package."""
    lists, on = {}, None
    for ln in ESC.sub(b"", plan).decode(errors="replace").replace("\r", "").split("\n"):
        head = HEADER.fullmatch(ln.rstrip())
        if head:
            on = lists.setdefault(head.group(1), [])
        elif ln.startswith("Proceed with changes?"):
            on = None
        elif on is not None and ln.strip():
            m = PRINTED.fullmatch(ln.split()[0])
            if not m or ln[0] not in " \t":
                return None
            on.append(m.groups())
    return lists


def refusals(plan):
    """How often the words that refuse a plan stand in it."""
    return sum(plan.count(r) for r in REFUSED)


def only_downgrades(plan, may):
    """Whether all this plan does beside installing is to put packages back that the user was shown (`--may-downgrade`)."""
    lists = sections(plan)
    if not may or lists is None or not lists.get("downgraded") or refusals(plan) != 1:
        return False
    return all(name in may for name, _, _ in lists["downgraded"]) and not any(
        name not in may for k in ("installed", "updated") for name, _, _ in lists.get(k, []))


def oldest_kernels(plan):
    """Whether all this plan removes is the oldest kernel, making room for the new one. Fedora keeps three
    (installonly_limit), so from the fourth on every kernel update removes one, and refusing that held up all system
    updates (Fedora, 25.12.2026). True only when the plan is read whole and each package that goes is one the system keeps
    in several versions, has its newer version among those installed, and is not of the running kernel; or is a driver
    built for exactly a kernel that goes (akmods: kmod-nvidia-7.3.8-300.fc45.x86_64)."""
    lists = sections(plan)
    gone = (lists or {}).get("removed", [])
    # Each of the words that refuse a plan stands in it once at most: as the header read above.
    if not gone or refusals(plan) != 1:
        return False
    kernels = [(n, v, a) for n, v, a in gone
               if any(n == i and a == k and newer(w, v) for i, w, k in lists.get("installed", []))
               and "installonlypkg(" in said("rpm", "-q", "--provides", "--", f"{n}-{v}.{a}")
               and not os.uname().release.startswith(f"{v}.{a}")]
    built_for = tuple(f"-{v}.{a}" for _, v, a in kernels)
    return bool(kernels) and all(p in kernels or (p[0].startswith("kmod-") and p[0].endswith(built_for)) for p in gone)


class Lines:
    """What goes to the log: pkcon's output as it is; pkgcli's without its bars, which it redraws in place."""

    def __init__(self, plain):
        self.plain, self.rest = plain, b""

    def feed(self, data, end=False):
        if self.plain:
            self.out(data)
            return
        self.rest = ESC.sub(b"", self.rest + data)
        *lines, self.rest = self.rest.split(b"\n")
        for ln in lines:
            self.line(ln + b"\n")
        if self.rest and (end or b"[N/y]" in self.rest or CHOOSE in self.rest):
            self.line(self.rest + b"\n")
            self.rest = b""

    def line(self, ln):
        ln = ln.rstrip(b"\r\n").split(b"\r")[-1]
        if not BAR.search(ln):
            self.out(ln + b"\n")

    @staticmethod
    def out(data):
        sys.stdout.buffer.write(data)
        sys.stdout.flush()


def main(args):
    plan_only = args[:1] == ["--plan"]
    args = args[1:] if plan_only else args
    may = set()
    if args[:1] == ["--may-downgrade"]:
        may, args = set(args[1].split(",")), args[2:]
    allow_untrusted = "--allow-untrusted" in args
    pid, fd = pty.fork()
    if pid == 0:
        # English, whatever the session's language: the question and the plan are matched by their words. In
        # German pkcon asks "Mit Änderungen fortfahren?" and the answer would always be "n" (review, 17.11.2026).
        os.environ["LC_ALL"] = "C.UTF-8"
        os.environ.pop("LANGUAGE", None)
        cmd = command(args)
        try:
            os.execvp(cmd[0], cmd)
        except OSError as e:
            print(f"fatal error: {cmd[0]}: {e.strerror}", flush=True)
            os._exit(127)
    log = Lines(TOOL == "pkcon")
    buf = b""
    listed = b""   # since the last question: the packages pkgcli lets one choose from
    plan = b""     # since the last question, whole: what oldest_kernels() reads
    tail = b""     # the last bytes, so a header split across two reads is still seen
    refused = False
    declined = False   # a question was answered "n" (not in --plan): the caller must see that nothing was done
    while True:
        try:
            data = os.read(fd, 4096)
        except OSError:
            break
        if not data:
            break
        log.feed(data)
        buf = (buf + data)[-400:]
        listed = (listed + data)[-200000:]   # VS Code's repository holds hundreds of versions
        plan += data
        # Remembered once seen: a long plan cannot push the header out of a window. The whole read is searched
        # first; only then is a short tail kept, for a header split across two reads (review, 15.12.2026).
        seen = tail + data
        refused = refused or any(r in seen for r in REFUSED)
        tail = seen[-200:]
        if b"[N/y]" in buf:
            low = buf.lower()
            yes = PROCEED in buf or (allow_untrusted and any(u in low for u in UNTRUSTED))
            if plan_only:
                yes = False
            elif PROCEED in buf and refused and not (
                    args[:1] == ["update"] and oldest_kernels(plan) or only_downgrades(plan, may)):
                yes = False
                sys.stdout.write("\npenjing: not done: this would also remove, replace or downgrade the packages listed above. "
                                 "Do it in your package manager if you want that.\n")
            if not yes and not plan_only:
                declined = True
                if not refused:
                    sys.stdout.write("\npenjing: not done: PackageKit asked a question Penjing does not answer yes to.\n")
            time.sleep(PAUSE)
            os.write(fd, b"y\n" if yes else b"n\n")
            buf = listed = plan = b""
        elif CHOOSE in buf:
            # Not for a plan: with nothing to add to the choice, PackageKit would go on and install.
            number = NONE if plan_only else choice(ESC.sub(b"", listed).decode(errors="replace").replace("\r", ""), args[1:])
            if number == NONE and not plan_only:
                declined = True
                sys.stdout.write("penjing: not done: the name above fits more than one package.\n")
            time.sleep(PAUSE)
            os.write(fd, number)
            buf = listed = plan = b""
    log.feed(b"", end=True)
    _, status = os.waitpid(pid, 0)
    code = os.waitstatus_to_exitcode(status)
    return 3 if declined else code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
