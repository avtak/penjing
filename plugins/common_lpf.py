"""Shared by the lpf and lpf-menu plugins: which apps lpf builds on this computer, and lpf's own icons in the app menu.

lpf puts three icons in the menu and one for each builder, all for what Penjing's Build button does. Penjing hides them with
a copy of the entry in the user's own folder that says NoDisplay, the desktop's own way to hide one: lpf's files are not
touched. Only a file with the mark below is Penjing's, and only such a file is removed again."""
import os, re

DATA = os.path.join(os.environ.get("LPF_DATA") or "/usr/share/lpf", "packages")   # lpf's own variable, and its default
NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9+._-]*$")
MARK = "X-Penjing-Hidden=true"
OWN = ("lpf", "lpf-gui", "lpf-notify")
HOW_BACK = "lpf's own icons are hidden from your app menu, as Penjing has the Build button. Preferences brings them back."


def names():
    try:
        return sorted(n for n in os.listdir(DATA) if NAME.match(n) and os.path.isfile(os.path.join(DATA, n, n + ".spec")))
    except OSError:
        return []


def base(variable, default):
    p = os.environ.get(variable) or ""
    return p if os.path.isabs(p) else os.path.join(os.path.expanduser("~"), default)


def wants_them():
    """The file that says that the user wants lpf's icons."""
    return os.path.join(base("XDG_CONFIG_HOME", ".config"), "penjing", "lpf-icons")


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return None


def entries():
    """[(lpf's entry, the user's file of that name)] of those that are there."""
    system = (os.environ.get("PENJING_MENU_SYSTEM_DIRS") or "/usr/share/applications").split(":")[0]
    mine = os.path.join(base("XDG_DATA_HOME", ".local/share"), "applications")
    files = [n + ".desktop" for n in (*OWN, *("lpf-" + n for n in names()))]
    return [(os.path.join(system, f), os.path.join(mine, f)) for f in files if os.path.isfile(os.path.join(system, f))]


def hidden():
    """Whether none of them shows."""
    return all(re.search(r"^(NoDisplay|Hidden)\s*=\s*true\s*$", read(m) or "", re.M) for _, m in entries())


def hide():
    """Hides each that the user has no file of their own for. True: at least one is hidden now that was not."""
    done = False
    for theirs, mine in entries():
        lines = (read(theirs) or "").splitlines()
        if os.path.lexists(mine) or "[Desktop Entry]" not in lines:
            continue
        at = lines.index("[Desktop Entry]") + 1
        rest = [ln for ln in lines[at:] if not ln.startswith("NoDisplay")]
        os.makedirs(os.path.dirname(mine), exist_ok=True)
        with open(mine, "x", encoding="utf-8") as f:
            f.write("\n".join([*lines[:at], "NoDisplay=true", MARK, *rest]) + "\n")
        done = True
    return done


def hide_new():
    """After a builder came, or built: hides what is new, unless the user wants the icons. What to say about it."""
    return [HOW_BACK] if not os.path.exists(wants_them()) and hide() else []


def show():
    for _, mine in entries():
        if MARK in (read(mine) or "").splitlines():
            os.remove(mine)
