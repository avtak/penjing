#!/usr/bin/env python3
"""Asks Flathub whether every app in repos/catalogue.toml may still be there: it has the "verified" mark (its own maker
publishes it), is not given up, and runs on the processors the list says. Reads only. Run it before a release:

    tools/catalogue.py

Prints what no longer fits and exits 1 then. Needs the network and Python 3.11.
"""
import concurrent.futures, json, os, sys, tomllib, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
API = "https://flathub.org/api/v2"


def get(path):
    req = urllib.request.Request(f"{API}/{path}", headers={"User-Agent": "penjing-catalogue-check"})
    with urllib.request.urlopen(req, timeout=20) as r:
        return json.load(r)


def faults(app):
    ref = app["flatpak"]
    try:
        verified = get(f"verification/{ref}/status").get("verified")
        arches = get(f"summary/{ref}").get("arches") or []
        gone = get(f"eol/rebase/{ref}") or get(f"eol/message/{ref}")
    except (OSError, ValueError) as e:
        return [f"{app['id']}: could not ask about {ref}: {e}"]
    out = []
    if verified is not True:
        out.append(f"{app['id']}: {ref} has no verified mark any more: take it out")
    if "x86_64" not in arches:
        out.append(f"{app['id']}: {ref} has nothing for PCs: take it out")
    if ("aarch64" not in arches) != app.get("pc_only", False):
        out.append(f"{app['id']}: pc_only is wrong, Flathub has {', '.join(arches)}")
    if gone:
        out.append(f"{app['id']}: {ref} is given up: {gone}")
    return out


def no_logo(app):
    """A logo's address that gives no picture any more: the project moved its file."""
    link = app.get("logo") or f"https://dl.flathub.org/repo/appstream/x86_64/icons/128x128/{app['flatpak']}.png"
    try:
        with urllib.request.urlopen(link, timeout=20) as r:
            head = r.read(4096)
    except (OSError, ValueError) as e:
        return [f"{app['id']}: its logo cannot be fetched: {e}"]
    return [] if head.startswith(b"\x89PNG") or b"<svg" in head else [f"{app['id']}: its logo is no PNG or SVG"]


def main():
    with open(os.path.join(ROOT, "repos", "catalogue.toml"), "rb") as f:
        everything = tomllib.load(f)["app"]
    apps = [a for a in everything if "flatpak" in a]
    logos = [a for a in everything if "logo" in a or "flatpak" in a]
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        bad = [line for lines in pool.map(faults, apps) for line in lines]
        bad += [line for lines in pool.map(no_logo, logos) for line in lines]
    print("\n".join(bad) if bad else f"all {len(apps)} apps from Flathub are verified, all {len(logos)} logos are there")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
