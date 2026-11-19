#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES: the licence texts of the software inside the two programs (`penjing` and
`penjing-cui`) that is not Penjing's own: CUI and what it embeds (fonts, icons, Unicode data, stb), and the Rust
crates they are built from.

    tools/notices.py            write THIRD-PARTY-NOTICES in the repository's root
    tools/notices.py --check    fail when the file is out of date (CI), without changing it

The crates come from `cargo tree` and `cargo metadata` (the locked versions, no network), and their licence texts
are the files the crates themselves ship. Identical texts are printed once, with the crates they belong to.
Run it again after a change in Cargo.lock or in the vendored CUI.
"""
import hashlib, json, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CUI = os.path.join(ROOT, "ui-cui-rs", "third_party", "cui")
OUT = os.path.join(ROOT, "THIRD-PARTY-NOTICES")
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|unlicense|notice)", re.I)
RULE = "=" * 78

# What CUI embeds, from its THIRD_PARTY.md: (what, where, licence name, licence text file in the vendored CUI).
STATIC = [
    ("CUI, the window's C library", "ui-cui-rs/third_party/cui", "MIT", "LICENSE"),
    ("Inter (Rasmus Andersson): the window's text font, embedded as a subset", "src/cui_font_data.c", "SIL Open Font License 1.1", "assets/fonts/LICENSE-Inter.txt"),
    ("Geist and Geist Mono (Vercel): fonts, embedded as subsets", "src/cui_font_data.c", "SIL Open Font License 1.1", "assets/fonts/LICENSE-Geist.txt"),
    ("Lucide icons: the window's icons, embedded", "include/cui/cui_icons.h", "ISC", "assets/fonts/LICENSE-Lucide.txt"),
    ("Unicode data (Unicode, Inc.): bidi, joining and emoji tables", "src/cui_bidi_data.h, src/cui_joining.h, src/cui_emoji_data.h", "Unicode License V3", "third_party/LICENSE-Unicode.txt"),
]
STB_FILES = ["stb_truetype.h", "stb_image.h", "stb_image_write.h", "stb_rect_pack.h"]


def run(*cmd, cwd=ROOT):
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True).stdout


def crates(cwd):
    """{(name, version): (licence expression, directory)} of every crate the program in cwd is built from."""
    meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--offline", cwd=cwd))
    where = {(p["name"], p["version"]): (os.path.dirname(p["manifest_path"]), p.get("license") or "") for p in meta["packages"]}
    seen = {}
    for line in run("cargo", "tree", "--locked", "--offline", "-e", "normal", "--prefix", "none", "--format", "{p}", cwd=cwd).splitlines():
        m = re.match(r"^(\S+) v(\S+)", line)
        if not m or ROOT in line:   # a crate of this repository, not a third party's
            continue
        d, lic = where[(m.group(1), m.group(2))]
        seen[(m.group(1), m.group(2))] = (lic, d)
    return seen


def licence_texts(d):
    """The licence files a crate ships: [(file name, text)]."""
    out = []
    for f in sorted(os.listdir(d)):
        p = os.path.join(d, f)
        if os.path.isfile(p) and LICENCE_FILE.match(f):
            out.append((f, open(p, encoding="utf-8", errors="replace").read().strip("\n")))
    return out


def stb_mit(path):
    """The MIT alternative at the end of a stb header (they are public domain or MIT, the user's choice)."""
    text = open(path, encoding="utf-8", errors="replace").read()
    a, b = text.rfind("ALTERNATIVE A"), text.rfind("ALTERNATIVE B")
    if a == -1 or b == -1:
        raise SystemExit(f"{path}: no licence block found")
    return text[a:b].strip("-\n ").strip("\n")


def build():
    out = [
        "THIRD-PARTY NOTICES",
        "",
        "Penjing itself is free software under the GPL-3.0-or-later (see LICENSE). The programs `penjing` and",
        "`penjing-cui` also contain the works below, each under its own licence, whose texts follow. Penjing does",
        "not change them, except that the fonts are subsets of the originals and CUI has three small patches",
        "(ui-cui-rs/third_party/patches). This file is written by tools/notices.py.",
        "",
        RULE, "PART 1: CUI and what it embeds", RULE, "",
    ]
    for what, where, lic, f in STATIC:
        out += [what, f"  in: {where}", f"  licence: {lic}", "", open(os.path.join(CUI, f), encoding="utf-8").read().strip("\n"), "", RULE, ""]
    out += ["stb_truetype, stb_image, stb_image_write, stb_rect_pack (Sean Barrett)", "  in: ui-cui-rs/third_party/cui/third_party",
            "  licence: public domain, or MIT as you prefer; the MIT text of each header:", ""]
    for f in STB_FILES:
        out += [f"-- {f}", stb_mit(os.path.join(CUI, "third_party", f)), ""]
    out += [RULE, "PART 2: Rust crates", RULE, ""]
    all_crates = {}
    for sub in (ROOT, os.path.join(ROOT, "ui-cui-rs")):
        all_crates.update(crates(sub))
    out += ["The crates the two programs are built from (the versions in Cargo.lock), with the licence each declares.",
            "Where a crate offers a choice (MIT OR Apache-2.0), Penjing uses it under either.", ""]
    for (name, version), (lic, _) in sorted(all_crates.items()):
        out.append(f"  {name} {version}: {lic}")
    out.append("")
    groups = {}   # text -> the crates whose file it is
    for (name, version), (lic, d) in sorted(all_crates.items()):
        texts = licence_texts(d)
        if not texts:
            raise SystemExit(f"{name} {version}: no licence file found in {d}")
        for f, t in texts:
            groups.setdefault(t, []).append(f"{name} {version} ({f})")
    for t, users in sorted(groups.items(), key=lambda kv: (-len(kv[1]), hashlib.sha256(kv[0].encode()).hexdigest())):
        out += [RULE, "Licence text of: " + "; ".join(users), RULE, "", t, ""]
    return "\n".join(out).rstrip("\n") + "\n"


if __name__ == "__main__":
    text = build()
    if "--check" in sys.argv:
        have = open(OUT, encoding="utf-8").read() if os.path.exists(OUT) else ""
        if have != text:
            sys.exit("THIRD-PARTY-NOTICES is out of date: run tools/notices.py and commit it")
        print("THIRD-PARTY-NOTICES is up to date")
    else:
        open(OUT, "w", encoding="utf-8").write(text)
        print(f"wrote {OUT} ({len(text.splitlines())} lines)")
