#!/usr/bin/env python3
"""penjing plugin: lpf's own icons in the app menu, hidden or not (contract: PLUGINS.md; how: common_lpf.py).

status                 one switch, only where lpf builds an app
set lpf-icons on|off   on: hidden. off is remembered, so that the next build does not hide them again
set lpf-icons new      a builder was installed: hides what is new, unless the user wants the icons (src/packages.rs)"""
import json, os, sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from common_lpf import entries, hidden, hide, hide_new, names, show, wants_them  # noqa: E402


def status():
    return {"group": "Built on this computer", "description": "Apps such as Spotify, which lpf builds into a package here.",
            "settings": [{"id": "lpf-icons", "name": "Hide lpf's icons in the app menu", "value": hidden(),
                          "note": "Penjing's Build button does what they do. Turn this off before you remove Penjing, if you keep lpf."}]}


def turn(on):
    choice = wants_them()
    if on:
        if os.path.exists(choice):
            os.remove(choice)
        hide()
    else:
        os.makedirs(os.path.dirname(choice), exist_ok=True)
        with open(choice, "w") as f:
            f.write("show\n")
        show()
    if hidden() != on:
        raise RuntimeError("some stay as they are: you have an entry of your own for them in ~/.local/share/applications")
    return {"ok": True, "notes": [f"lpf's icons are {'hidden from' if on else 'back in'} your app menu."]}


def main(argv):
    if argv == ["detect"]:
        return {"present": bool(names() and entries())}
    if argv == ["status"]:
        return status()
    if argv[:2] == ["set", "lpf-icons"] and argv[2:] in (["on"], ["off"]):
        return turn(argv[2] == "on")
    if argv == ["set", "lpf-icons", "new"]:
        return {"ok": True, "notes": hide_new()}
    print(f"lpf-menu: unknown: {' '.join(argv)}", file=sys.stderr)
    sys.exit(2)


if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv[1:])))
    except (RuntimeError, OSError) as e:
        print(f"lpf-menu: {e}", file=sys.stderr)
        sys.exit(1)
