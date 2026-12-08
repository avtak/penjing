#!/usr/bin/env python3
"""The waiting period: how many days a new version of a developer package must be out before Penjing installs it.
A bad release is usually pulled or fixed within a day or two, and a supply-chain attack is often found in that
time too. It applies to uv tools and npm, pnpm and Bun global packages (uv, npm and pnpm: their dependencies too). System packages,
Flatpaks and firmware are tested by the distribution first, so they do not wait. Stored in
~/.config/penjing/update-wait (a number of days; 0 is off); the source plugins read it (common_dev.wait_days).

status   {"group", "description", "settings": [{"id": "wait", "value", "options"}]}
set wait VALUE"""
import json, os, sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from common_dev import WAIT_FILE, wait_days  # noqa: E402

OPTIONS = {"Off": 0, "1 day": 1, "3 days": 3, "7 days": 7}


def label(days):
    for k, v in OPTIONS.items():
        if v == days:
            return k
    return f"{days} days"


def status():
    days = wait_days()
    opts = list(OPTIONS) if label(days) in OPTIONS else [*OPTIONS, label(days)]
    note = ("New versions of uv tools and of npm, pnpm and Bun global packages are installed only once they are "
            "this old; uv, npm and pnpm hold back what they depend on too. Everything else does not "
            "wait: system packages, Flatpaks, firmware, pipx, cargo, GitHub apps, Claude Code, Bun itself.")
    return {"group": "Updates", "description": "A bad release is often pulled or fixed within days; waiting skips it.",
            "settings": [{"id": "wait", "name": "Wait before installing new versions", "value": label(days),
                          "options": opts, "note": note}]}


def main(argv):
    sub = argv[1] if len(argv) > 1 else ""
    if sub == "status":
        print(json.dumps(status()))
    elif sub == "set" and len(argv) == 4 and argv[2] == "wait":
        v = argv[3].strip()
        days = OPTIONS.get(v)
        if days is None:
            try:
                days = int(v.split()[0])
            except (ValueError, IndexError):
                days = -1
        if not 0 <= days <= 30:
            print(f"update-wait: {v!r} is not a waiting period (Off, 1 day, 3 days, 7 days, or 0 to 30)", file=sys.stderr)
            sys.exit(2)
        path = WAIT_FILE()
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(f"{days}\n")
        print(json.dumps({"notes": [f"New versions now wait {label(days).lower()}." if days else
                                    "New versions are installed as soon as they are out."]}))
    else:
        print(f"update-wait: unknown subcommand {' '.join(argv[1:])}", file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main(sys.argv)
