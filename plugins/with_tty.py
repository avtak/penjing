#!/usr/bin/env python3
"""Run a command in a pseudo-terminal and pass its output through. Exit code: the command's.

Some tools allow polkit's password dialog only when they run in a terminal: `snap refresh` said
"access denied (try with sudo)" without one (KDE VM, 17.11.2026), and penjing runs plugins without a terminal.
Usage: with_tty.py COMMAND ARGS...   (pkcon has its own helper, plugins/system/pkcon_ask.py, which also
answers its question)."""
import os, pty, sys


def main(argv):
    pid, fd = pty.fork()
    if pid == 0:
        os.execvp(argv[0], argv)
    while True:
        try:
            data = os.read(fd, 4096)
        except OSError:
            break
        if not data:
            break
        sys.stdout.buffer.write(data)
        sys.stdout.flush()
    _, status = os.waitpid(pid, 0)
    return os.waitstatus_to_exitcode(status)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]) if len(sys.argv) > 1 else 2)
