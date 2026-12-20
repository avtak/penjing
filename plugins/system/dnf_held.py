#!/usr/bin/env python3
"""Updates dnf knows of that cannot be installed yet, and why: held back.

PackageKit's update list leaves out an upgrade whose dependencies no repository has yet (RPM Fusion's ffmpeg
9.0.2-4 needed liboapv.so.11 before Fedora shipped it, 18.11.2026), while GNOME Software still shows it. Here
dnf5daemon (the service GNOME Software uses; read-only questions need no password) lists the upgrades, and for
those not in PackageKit's list (names given as arguments) it plans their upgrade and reads the problems. The plan
is thrown away with the session: nothing is installed.

Usage: dnf_held.py NAME...   (the names PackageKit offers as updates)
Prints {"held": [{"id", "name", "installed", "available", "repo", "reason"}]}; {"held": []} when dnf5daemon
is not there or answers nothing in time. Always exits 0: a missing answer here must not fail the check."""
import json, re, subprocess, sys

D = "org.rpm.dnf.v0"


def installed_evr(name):
    r = subprocess.run(["rpm", "-q", "--qf", "%{EVR}\n", name], capture_output=True, text=True)
    return r.stdout.split("\n")[-2] if r.returncode == 0 and r.stdout.strip() else None


def reason_for(name, problems):
    """The cause for one package, in plain words, from dnf's problem text."""
    blocks = [b for b in re.split(r"\n?Problem \d+: ", problems) if b.strip()]
    mine = [b for b in blocks if re.search(rf"\b{re.escape(name)}-\d", b)] or blocks
    text = "\n".join(mine)
    m = re.search(r"nothing provides (\S+) needed by", text)
    if m:
        what = m.group(1)
        lib = re.match(r"([^()]+\.so[.\d]*)", what)
        return f"it needs {lib.group(1) if lib else what}, which no repository has yet"
    m = re.search(r"conflicts with (\S+)", text)
    if m:
        return f"it conflicts with {m.group(1)}"
    m = re.search(r"is filtered out by (\w+)", text)
    if m:
        return f"it is held back by {m.group(1)} (a version lock or exclude)"
    return "its dependencies cannot be installed yet"


def main(offered):
    try:
        from gi.repository import Gio, GLib
        bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)
        # The locale: the regexes below read dnf's English reasons ("conflicts with", "filtered out by").
        sess = bus.call_sync(D, "/org/rpm/dnf/v0", "org.rpm.dnf.v0.SessionManager", "open_session",
                             GLib.Variant("(a{sv})", ({"locale": GLib.Variant("s", "C.UTF-8")},)), GLib.VariantType("(o)"), 0, 120000, None).unpack()[0]
    except Exception:
        return []
    held = []
    try:
        opts = {"scope": GLib.Variant("s", "upgrades"), "package_attrs": GLib.Variant("as", ["name", "evr", "arch", "repo_id"]),
                "latest-limit": GLib.Variant("i", 1)}
        ups = bus.call_sync(D, sess, "org.rpm.dnf.v0.rpm.Rpm", "list", GLib.Variant("(a{sv})", (opts,)), None, 0, 300000, None).unpack()[0]
        missing = {}
        for p in ups:
            n = p.get("name")
            if n and n not in offered and n not in missing:
                missing[n] = p
        if not missing:
            return []
        # Plan only these upgrades; the session's goal is never run (no do_transaction).
        bus.call_sync(D, sess, "org.rpm.dnf.v0.rpm.Rpm", "upgrade", GLib.Variant("(asa{sv})", (sorted(missing), {})), None, 0, 120000, None)
        bus.call_sync(D, sess, "org.rpm.dnf.v0.Goal", "resolve", GLib.Variant("(a{sv})", ({},)), None, 0, 300000, None)
        problems = "\n".join(bus.call_sync(D, sess, "org.rpm.dnf.v0.Goal", "get_transaction_problems_string", None, None, 0, 60000, None).unpack()[0])
        for n, p in sorted(missing.items()):
            held.append({"id": n, "name": n, "installed": installed_evr(n), "available": p.get("evr"), "repo": p.get("repo_id"),
                         "reason": reason_for(n, problems) if problems.strip() else "PackageKit does not offer it (dnf does)"})
    except Exception:
        return held
    finally:
        try:
            bus.call_sync(D, "/org/rpm/dnf/v0", "org.rpm.dnf.v0.SessionManager", "close_session", GLib.Variant("(o)", (sess,)), None, 0, 30000, None)
        except Exception:
            pass
    return held


if __name__ == "__main__":
    print(json.dumps({"held": main(set(sys.argv[1:]))}))
