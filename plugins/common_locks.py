"""Dead locks that keep an app from starting (used by the health and app-locks plugins). Reads only.

Chrome and every app built on it (Spotify, Discord, VS Code) keep three links in their profile while they run:
`SingletonLock` -> "COMPUTER-PID", `SingletonSocket` -> a socket in /tmp, and `SingletonCookie`. After a crash the next start
sees that the process is gone and takes over. Not when the computer's name changed since: then the lock seems to be another
computer's, Chrome asks in a window, and an app like Spotify closes at once and says nothing (Daniel, 31.12.2026: a router
had named the laptop "fedora.fritz.box" for a while)."""
import glob, os, socket, subprocess

HOME = os.path.expanduser("~")
LINKS = ("SingletonLock", "SingletonCookie", "SingletonSocket")
PLACES = ("~/.config/*", "~/.config/*/*", "~/.var/app/*/config/*", "~/.var/app/*/config/*/*", "~/.var/app/*/cache/*",
          "~/snap/*/common/.config/*", "~/snap/*/current/.config/*", "~/snap/*/common/.cache/*")
NAMES = {"google-chrome": "Google Chrome", "microsoft-edge": "Microsoft Edge", "code": "Visual Studio Code", "chromium": "Chromium",
         "brave-browser": "Brave", "vivaldi": "Vivaldi", "discord": "Discord"}
# A home folder that several computers share: there the lock may be a real one of another computer.
SHARED = {"nfs", "nfs4", "cifs", "smb3", "smbfs", "fuse.sshfs", "9p", "afs", "ceph", "glusterfs", "fuse.glusterfs"}


def shared_home():
    try:
        r = subprocess.run(["findmnt", "-n", "-o", "FSTYPE", "-T", HOME], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        return True  # not known: nothing is offered
    return r.returncode != 0 or r.stdout.strip().splitlines()[-1:] == [] or r.stdout.strip().splitlines()[-1] in SHARED


def app_name(profile):
    """"Spotify" for ~/.var/app/com.spotify.Client/cache/spotify, "Google Chrome" for ~/.config/google-chrome."""
    folder = os.path.basename(profile)
    parts = os.path.relpath(profile, HOME).split(os.sep)
    if folder.lower() in NAMES:
        return NAMES[folder.lower()]
    if parts[:2] == [".var", "app"]:
        words = [w for w in parts[2].split(".") if w.lower() not in ("client", "desktop", "app")]
        folder = words[-1] if words else parts[2]
    return folder[:1].upper() + folder[1:]


def answers(sock):
    """Something listens at the lock's socket: an app that runs."""
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(1)
    try:
        s.connect(sock)
        return True
    except OSError:
        return False
    finally:
        s.close()


def dead_locks():
    """[{"app", "profile", "computer", "links", "since"}]: locks made under another computer name, with nothing behind them."""
    if shared_home():
        return []
    here, out, seen = os.uname().nodename, [], set()
    for lock in (p for place in PLACES for p in glob.glob(os.path.join(os.path.expanduser(place), LINKS[0]))):
        profile = os.path.dirname(lock)
        real = os.path.realpath(profile)
        try:
            computer, _, pid = os.readlink(lock).rpartition("-")
            since = int(os.lstat(lock).st_mtime)
        except OSError:
            continue
        if real in seen or not computer or not pid.isdigit() or computer == here:
            continue
        seen.add(real)
        sock = os.path.join(profile, LINKS[2])
        if os.path.exists(sock) and answers(sock):
            continue
        links = [p for p in (os.path.join(profile, n) for n in LINKS) if os.path.islink(p)]
        out.append({"app": app_name(profile), "profile": profile, "computer": computer, "links": links, "since": since})
    return out
