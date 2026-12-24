#!/usr/bin/env python3
"""Remove packages through PackageKit, so polkit may show the password dialog, and only the planned ones.

`penjing uninstall` plans a removal from the package manager's own simulation and passes the packages that plan
names in --allow, and the same names to remove (the app and the dependencies nothing else uses). No --autoremove:
that is global on apt and would take every orphan of today with it. This runs `pkcon remove` in a pseudo-terminal (as pkcon_ask.py does for updates:
`pkcon -y` would forbid the password dialog), reads PackageKit's own list of what "has to be removed" and answers
"y" to "Proceed with changes? [N/y]" only when at least one package was read from it, every one is exactly a name
in --allow (the longest name the printed package can have that the system's records say is installed), and nothing
but those packages is between the header and the question (planned() says exactly what is read). Anything else, or any other
question, is answered "n". Exit code: pkcon's; 3 when the plan was refused.
PackageKit 1.4 may ship pkgcli instead of pkcon (Arch, 19.11.2026): it prints the same plan and asks the same
question, so it is driven the same way, with --no-autoremove (pkgcli removes unused dependencies by itself otherwise).
Usage: pkcon_remove.py --allow NAME,NAME -- PACKAGE...   (PACKAGE: exactly the names to remove)"""
import os, pty, re, select, shutil, signal, subprocess, sys, time

# pkcon where it exists, else PackageKit 1.4's pkgcli.
TOOL = "pkcon" if shutil.which("pkcon") else "pkgcli"

PROCEED = b"Proceed with changes? [N/y]"
# pkgcli, for a name that fits several packages: it wants a number and would wait for one for ever (pkcon_ask.py).
CHOOSE = b"Please choose the correct package:"
NONE = b"\x04" if TOOL == "pkcon" else b"0\n"  # "none of them": pkcon asks again after a 0
MAX_PLAN = 8 * 1024 * 1024  # bytes of pkcon output between two questions that are still read whole
NOISE = (b"Status:", b"Percentage:", b"Transaction:", b"Package:")
ESC = re.compile(rb"\x1b\[[0-9;?]*[A-Za-z]")  # pkgcli's progress bars, colours and cursor (\x1b[?25l)
# pkcon once stayed waiting after PackageKit had finished the removal (Ubuntu VM, 23.11.2026: removed in 0.3 s, pkcon
# still waiting two hours later), so Uninstall would spin forever. Quiet this long after the answer, with every
# package gone by the system's own records, means it is done: pkcon is stopped. No output at all for HANG means stuck.
QUIET_DONE = int(os.environ.get("PENJING_PKCON_QUIET") or 20)  # seconds; tests shorten it
HANG = int(os.environ.get("PENJING_PKCON_HANG") or 30 * 60)


ARCHES = {"x86_64", "i686", "i586", "i386", "amd64", "aarch64", "arm64", "armhf", "armv7hl", "armv6hl", "ppc64le", "ppc64", "s390x",
          "riscv64", "loong64", "noarch", "all", "any", "src"}
VERSION = re.compile(r"^(\d+:)?\d")  # a version starts with a digit (an epoch first, maybe): the rule of dpkg and rpm


def names_of(printable):
    """The names a printed package can have: 'hello-2.12-1.fc43.x86_64', 'hello-2.10-5.amd64', PackageKit's
    'hello_2.12-1.fc43_x86_64' and openSUSE's 'hello_2.12-1.2.x86_64' -> {'hello', ...}. A name is only what comes
    before a '-' or '_' that a version follows, and a version starts with a digit: 'python3-requests-2.31.all'
    is python3-requests or python3, never python. Which of them is the package, package_of() decides."""
    p = printable.strip().split(";")[0].split("\t")[0].strip()
    if not p:
        return set()
    out = {p}
    for arch in ARCHES:  # the architecture: '.x86_64' or '_x86_64', whatever else it is called
        for sep in (".", "_"):
            if p.endswith(sep + arch):
                p = p[: -len(arch) - 1]
    for i, c in enumerate(p):
        if c in "-_" and i > 0 and VERSION.match(p[i + 1:]):
            out.add(p[:i])
    return out


def installed_names():
    """Every package name the system's own records know (rpm, dpkg, pacman, all that exist), or an empty set.
    More names here can only make a plan's line match a longer name, never a shorter one."""
    names = set()
    for cmd in (["rpm", "-qa", "--qf", "%{NAME}\\n"], ["dpkg-query", "-W", "-f=${Package}\\n"], ["pacman", "-Qq"]):
        if shutil.which(cmd[0]):
            try:
                r = subprocess.run(cmd, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=120)
            except subprocess.TimeoutExpired:
                continue
            if r.returncode == 0:
                names.update(n.strip() for n in r.stdout.splitlines() if n.strip())
    return names


def package_of(printable, installed):
    """The package a printed line names: the longest of its possible names that is installed. 'gcc-13-13.2.0-1.x86_64'
    could be gcc or gcc-13; with gcc-13 installed it is gcc-13, so allowing gcc never lets gcc-13 through. None when
    no possible name is installed (or nothing says what is installed): such a line is not allowed."""
    known = [n for n in names_of(printable) if n in installed]
    return max(known, key=len) if known else None


HEADER = re.compile(r"The following packages have to be (\w+):")
NOISE_TEXT = tuple(n.decode() for n in NOISE)


def planned(buf, allow, installed=None):
    """What is wrong with the plan, as a list; empty when it is fine. buf is everything printed since the last
    question, ending with "Proceed with changes? [N/y]". The plan must read exactly so:
    - a header, a whole line at the start of the line: "The following packages have to be removed:" (any other
      kind of change, "have to be installed", is wrong), with nothing but pkcon's progress lines before it;
    - after it, up to the question, only indented packages, each exactly an allowed name (package_of), blank
      lines, and pkcon's own Status/Percentage/Transaction/Package lines. Any other line is wrong: a list that
      seemed to end, or went on after some text, is not read past;
    - at least one package, and the question alone on the last line.
    Lines end with \n (a terminal's \r\n counts as one); a lone \r after the header is wrong, since a terminal
    would show only what follows it. What cannot be read is not allowed."""
    if installed is None:
        installed = installed_names()
    lines = buf.decode("utf-8", "replace").replace("\r\n", "\n").split("\n")
    bad, header, read = [], False, 0
    if not lines[-1].split("\r")[-1].lstrip().startswith(PROCEED.decode()):
        bad.append("(the question is not on the plan's last line)")
    for line in lines[:-1]:
        if not header:
            line = line.split("\r")[-1]  # what a progress line redrawn with \r left on the screen
        m = HEADER.fullmatch(line.rstrip())
        if m:
            if m.group(1) != "removed":
                bad.append(line.strip())
            header = True
            continue
        if not header:
            continue
        if "\r" in line:
            bad.append(f"(a line with a carriage return: {line.strip()[:80]})")
        elif not line.strip() or line.startswith(NOISE_TEXT):
            continue
        elif line[:1] in (" ", "\t"):
            read += 1
            if package_of(line.split()[0], installed) not in allow:
                bad.append(line.strip())
        else:
            bad.append(f"(a line in the plan that is not a package: {line.strip()[:80]})")
    if not header:
        bad.append("(a plan with no list of what is removed)")
    elif not read:
        bad.append("(a list of what is removed that could not be read)")
    return bad


def wait_until_known(pkgs):
    """PackageKit takes a few seconds to notice a package installed outside it (a dnf install a moment ago):
    until then `pkcon remove` says "Package not found" (Fedora 45 VM, 18.11.2026). Ask until it is listed as
    installed, for up to 30 seconds; if it never is, go on and let pkcon say what it says."""
    env = dict(os.environ, LC_ALL="C.UTF-8")
    env.pop("LANGUAGE", None)
    def known(p):
        if TOOL == "pkcon":
            out = subprocess.run(["pkcon", "-p", "resolve", "--filter", "installed", "--", p], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL).stdout
            return "Installed" in out
        out = subprocess.run(["pkgcli", "--json", "--filter", "installed", "resolve", "--", p], capture_output=True, text=True, env=env, stdin=subprocess.DEVNULL).stdout
        return '"state":"installed"' in out.replace(" ", "")
    for i in range(15):
        if all(known(p) for p in pkgs):
            return
        if i == 2:
            # openSUSE: after a removal of its own, PackageKit missed a package zypper installed later, for good,
            # until its lists were refreshed (VM, 19.11.2026; restarting the daemon did not help). A refresh needs
            # no password and changes nothing on the system.
            try:
                subprocess.run([TOOL, "refresh"], capture_output=True, env=env, stdin=subprocess.DEVNULL, timeout=180)
            except subprocess.TimeoutExpired:
                pass
        time.sleep(2)


def still_installed(p):
    """The system's own package records, not PackageKit's (which a stuck pkcon may be waiting on). Several can be
    here at once (rpm on Debian, for alien): installed if any of them says so, gone only when all say so (review
    20.12.2026). None: no tool."""
    said = []
    for cmd, ok in ((["rpm", "-q", "--", p], lambda r: r.returncode == 0),
                    (["dpkg-query", "-W", "-f=${Status}", "--", p], lambda r: "install ok installed" in r.stdout),
                    (["pacman", "-Q", "--", p], lambda r: r.returncode == 0)):
        if shutil.which(cmd[0]):
            try:
                said.append(ok(subprocess.run(cmd, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=30)))
            except subprocess.TimeoutExpired:
                return True
    return any(said) if said else None


def stop(pid):
    try:
        os.kill(pid, signal.SIGTERM)
        for _ in range(50):
            if os.waitpid(pid, os.WNOHANG)[0]:
                return
            time.sleep(0.1)
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
    except (ProcessLookupError, ChildProcessError):
        pass


def main(argv):
    if "--allow" not in argv or "--" not in argv:
        print("usage: pkcon_remove.py --allow NAME,NAME -- PACKAGE...", file=sys.stderr)
        return 2
    allow = set(filter(None, argv[argv.index("--allow") + 1].split(",")))
    pkgs = argv[argv.index("--") + 1:]
    if not pkgs or not allow:
        return 2
    wait_until_known(pkgs)
    pid, fd = pty.fork()
    if pid == 0:
        # English, whatever the session's language: the plan is read by its words (pkcon_ask.py says why).
        os.environ["LC_ALL"] = "C.UTF-8"
        os.environ.pop("LANGUAGE", None)
        if TOOL == "pkcon":
            os.execvp("pkcon", ["pkcon", "-p", "remove", "--", *pkgs])
        os.execvp("pkgcli", ["pkgcli", "--no-color", "remove", "--no-autoremove", "--", *pkgs])
    seen = b""
    too_long = False
    refused = False
    pending = b""
    answered = False
    last = time.monotonic()
    while True:
        ready, _, _ = select.select([fd], [], [], 5)
        if not ready:
            quiet = time.monotonic() - last
            if answered and not refused and quiet > QUIET_DONE and all(still_installed(p) is False for p in pkgs):
                stop(pid)
                sys.stdout.write("penjing: PackageKit removed it, but pkcon did not finish; stopped pkcon.\n")
                sys.stdout.flush()
                return 0
            if quiet > HANG:
                stop(pid)
                sys.stdout.write(f"penjing: pkcon gave no sign of life for {HANG // 60} minutes; stopped it.\n")
                sys.stdout.flush()
                return 1
            continue
        last = time.monotonic()
        try:
            data = os.read(fd, 4096)
        except OSError:
            break
        if not data:
            break
        # What pkcon prints, without its progress lines (Status, Percentage, Transaction, one Package line per step).
        data = ESC.sub(b"", data)
        pending += data
        *lines, pending = pending.split(b"\n")
        for ln in lines:
            # pkgcli redraws its progress bars with carriage returns: keep what the last one left.
            ln = ln.rstrip(b"\r").split(b"\r")[-1]   # a terminal ends lines with \r\n
            if ln.strip() and not ln.strip().startswith(NOISE) and not re.search(rb"\[(?:[= ]|\xe2\x96[\x80-\x9f]){10}", ln):
                sys.stdout.buffer.write(ln + b"\n")
        if b"[N/y]" in pending:
            sys.stdout.buffer.write(pending)
            pending = b""
        if CHOOSE in pending:
            # It asks which package a name means: no answer is safe, so "none of them" (pkcon_ask.py says how).
            refused = True
            sys.stdout.write("\npenjing: not done: a name fits more than one package. Nothing was removed.\n")
            sys.stdout.flush()
            time.sleep(0.3)
            os.write(fd, NONE)
            answered = True
            pending = b""
        sys.stdout.flush()
        # Everything since the last question: the whole plan is read, never only its end (a long plan whose header
        # had scrolled out of a window passed unchecked). Past MAX_PLAN it cannot be checked, so it is refused.
        seen += data
        if len(seen) > MAX_PLAN:
            too_long = True
            seen = seen[-300:]
        if b"[N/y]" in seen[-300:]:
            if too_long:
                bad = ["(a plan too long to check)"]
            elif PROCEED in seen[-300:]:
                bad = planned(seen, allow)
            else:
                bad = ["a question Penjing did not plan for"]
            if bad:
                refused = True
                sys.stdout.write("\npenjing: not done: PackageKit's plan holds more than penjing planned: " + ", ".join(bad) + ". Nothing was removed.\n")
            time.sleep(0.3)  # an answer that comes at once is dropped (pkcon_ask.py says why)
            os.write(fd, b"n\n" if bad else b"y\n")
            answered = True
            seen = b""
            too_long = False
    _, status = os.waitpid(pid, 0)
    code = os.waitstatus_to_exitcode(status)
    return 3 if refused and code == 0 else code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
