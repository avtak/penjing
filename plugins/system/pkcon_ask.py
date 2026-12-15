#!/usr/bin/env python3
"""Run pkcon so polkit may show the password dialog, and answer its question.

`pkcon -y` means --noninteractive: it skips "Proceed with changes? [N/y]" and also tells polkit never to ask,
so where an update needs a password (Ubuntu, a local RPM on Fedora) polkit refuses at once ("Failed to obtain
authentication", KDE VM, 17.11.2026). Without -y pkcon reads the answer only from a terminal, and only after
asking. So: run it in a pseudo-terminal, pass its output through, answer "y" to that one question and "n" to
any other [N/y] question (never agree to something unplanned). Exit code: pkcon's.
Usage: pkcon_ask.py ARGS...   (as for `pkcon -p ARGS...`)"""
import os, pty, sys

PROCEED = b"Proceed with changes? [N/y]"
# A question about unsigned or untrusted packages: "yes" only when the caller chose --allow-untrusted itself
# (penjing does that for a checksum-verified download, or a file the user picked).
UNTRUSTED = (b"untrusted", b"unsigned", b"not signed")
# A plan that also removes, obsoletes (replaces and removes) or downgrades packages is refused: apt can remove a
# conflicting package to install another (chrony would remove systemd-timesyncd; phase 6's review, 17.11.2026).
# Penjing never removes by surprise. pkcon runs in English (LC_ALL=C below), so these are pkcon's own words.
REFUSED = (b"have to be removed", b"have to be obsoleted", b"have to be downgraded")


def main(args):
    allow_untrusted = "--allow-untrusted" in args
    pid, fd = pty.fork()
    if pid == 0:
        # English, whatever the session's language: the question and the plan are matched by their words. In
        # German pkcon asks "Mit Änderungen fortfahren?" and the answer would always be "n" (review, 17.11.2026).
        os.environ["LC_ALL"] = "C.UTF-8"
        os.environ.pop("LANGUAGE", None)
        os.execvp("pkcon", ["pkcon", "-p", *args])
    buf = b""
    tail = b""     # the last bytes, so a header split across two reads is still seen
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
        buf = (buf + data)[-400:]
        # Remembered once seen: a long plan cannot push the header out of a window. The whole read is searched
        # first; only then is a short tail kept, for a header split across two reads (review, 15.12.2026).
        seen = tail + data
        refused = refused or any(r in seen for r in REFUSED)
        tail = seen[-200:]
        if b"[N/y]" in buf:
            low = buf.lower()
            yes = PROCEED in buf or (allow_untrusted and any(u in low for u in UNTRUSTED))
            if PROCEED in buf and refused:
                yes = False
                sys.stdout.write("\npenjing: not done: this would also remove, replace or downgrade the packages listed above. "
                                 "Do it in your package manager if you want that.\n")
            os.write(fd, b"y\n" if yes else b"n\n")
            buf = b""
    _, status = os.waitpid(pid, 0)
    return os.waitstatus_to_exitcode(status)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
