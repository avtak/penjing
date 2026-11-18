#!/usr/bin/env python3
"""Remove packages through PackageKit, so polkit may show the password dialog, and only the planned ones.

`penjing uninstall` plans a removal from the package manager's own simulation and passes the packages that plan
names in --allow. This runs `pkcon remove --autoremove` in a pseudo-terminal (as pkcon_ask.py does for updates:
`pkcon -y` would forbid the password dialog), reads PackageKit's own list of what "has to be removed" and answers
"y" to "Proceed with changes? [N/y]" only when every package on it is in --allow. Anything else, or any other
question, is answered "n". Exit code: pkcon's; 3 when the plan was refused.
Usage: pkcon_remove.py --allow NAME,NAME -- PACKAGE..."""
import os, pty, re, sys

PROCEED = b"Proceed with changes? [N/y]"


def names_of(printable):
    """'hello-2.12-1.fc43.x86_64' -> {'hello'}; 'hello-2.10-5.amd64' -> {'hello'}. Both ways of reading a version."""
    p = printable.strip().split(";")[0].split("\t")[0].strip()
    if not p:
        return set()
    out = {p}
    q = p.rsplit(".", 1)[0] if re.search(r"\.[A-Za-z0-9_]+$", p) else p
    parts = q.split("-")
    for cut in (1, 2):
        if len(parts) > cut:
            out.add("-".join(parts[:-cut]))
    return out


def planned(buf, allow):
    """The packages listed under 'have to be removed:' that are not allowed. The list is indented."""
    bad, on = [], False
    for line in buf.decode("utf-8", "replace").splitlines():
        if re.search(r"have to be (removed|obsoleted|downgraded)", line):
            on = True
            if "removed" not in line:
                bad.append(line.strip())
            continue
        if on and line[:1] in (" ", "\t") and line.strip():
            if not (names_of(line.split()[0]) & allow):
                bad.append(line.strip())
        else:
            on = False
    return bad


def main(argv):
    if "--allow" not in argv or "--" not in argv:
        print("usage: pkcon_remove.py --allow NAME,NAME -- PACKAGE...", file=sys.stderr)
        return 2
    allow = set(filter(None, argv[argv.index("--allow") + 1].split(",")))
    pkgs = argv[argv.index("--") + 1:]
    if not pkgs or not allow:
        return 2
    pid, fd = pty.fork()
    if pid == 0:
        # English, whatever the session's language: the plan is read by its words (pkcon_ask.py says why).
        os.environ["LC_ALL"] = "C.UTF-8"
        os.environ.pop("LANGUAGE", None)
        os.execvp("pkcon", ["pkcon", "-p", "remove", "--autoremove", "--", *pkgs])
    seen = b""
    refused = False
    while True:
        try:
            data = os.read(fd, 4096)
        except OSError:
            break
        if not data:
            break
        sys.stdout.buffer.write(data)
        sys.stdout.flush()
        seen = (seen + data)[-8000:]
        if b"[N/y]" in seen[-300:]:
            bad = planned(seen, allow) if PROCEED in seen[-300:] else ["a question penjing did not plan for"]
            if bad:
                refused = True
                sys.stdout.write("\npenjing: not done: PackageKit's plan also removes " + ", ".join(bad) + ". Nothing was removed.\n")
            os.write(fd, b"n\n" if bad else b"y\n")
            seen = b""
    _, status = os.waitpid(pid, 0)
    code = os.waitstatus_to_exitcode(status)
    return 3 if refused and code == 0 else code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
