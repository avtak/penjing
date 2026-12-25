#!/usr/bin/env python3
"""Package sources that are gone: their server says "not found", so what came from them gets no updates any more.

dnf leaves such a source out without a word (skip_if_unavailable), and apt says it in a warning nobody sees: a COPR
project was deleted, and its app stayed on its last version for good (Fedora, 25.12.2026). This asks each enabled source
the user added for its list of packages, as the package manager does. The distribution's own are left out.

A source is named only when that is certain enough:
- "not found" (HTTP 404 or 410), or a server name that does not exist while other servers answer. A server that is slow,
  down or wants a password is not gone.
- For DAYS days, with no good answer in between. COPR can say at once that a project does not exist.
One that answered is asked again after a day (AGAIN). Nothing is changed, and nothing about this computer is sent.

Usage: dead_sources.py dnf|apt|zypper
Prints {"sources": [{"id", "name", "url", "since", "reason", "packages": [NAME], "off": bool}]}: `off`, whether Penjing
can turn it off here (`system.sh source-off ID`). Always exits 0: no answer here must not fail the check."""
import concurrent.futures, configparser, json, os, re, socket, subprocess, sys, tempfile, time
import urllib.error, urllib.request
import xml.etree.ElementTree as ET
from urllib.parse import quote, urlsplit

DAYS = 3
AGAIN = 20 * 3600
TIMEOUT = 10
OWN_HOSTS = ("ubuntu.com", "debian.org", "opensuse.org")
COPR = re.compile(r"https://(?:download\.)?copr(?:-be)?\.fedorainfracloud\.org/results/([^/]+)/([^/]+)/")
COPR_API = "https://copr.fedorainfracloud.org/api_3/project"


def said(*cmd):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60,
                           env={**os.environ, "LC_ALL": "C.UTF-8"})
        return r.stdout if r.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return ""


def plain(url):
    """An address that can be asked as it stands: with a name, a password or a token in it, its "no" says nothing."""
    try:
        p = urlsplit(url)
        return p.scheme in ("http", "https") and bool(p.hostname) and "@" not in p.netloc
    except ValueError:
        return False


def own_host(url):
    host = urlsplit(url).hostname or ""
    return any(host == h or host.endswith("." + h) for h in OWN_HOSTS)


def of_dnf():
    dnf = "dnf5" if said("dnf5", "--version") else "dnf"
    try:
        rows = json.loads(said(dnf, "-C", "-q", "repo", "info", "--enabled", "--json"))
    except ValueError:
        return []   # dnf 4 has no such answer
    out = []
    for r in rows:
        f = r.get("repo_file_path") or ""
        if f and said("rpm", "-qf", "--qf", "%{name}", f).startswith("fedora-repos"):
            continue
        base = [u for u in r.get("base_url") or [] if u]
        listed = r.get("metalink") or r.get("mirrorlist")
        urls = [listed] if listed else [u.rstrip("/") + "/repodata/repomd.xml" for u in base]
        out.append({"id": r.get("id") or "", "name": r.get("name") or r.get("id") or "", "url": listed or (base or [""])[0],
                    "ask": urls, "off": True})
    return out


def of_zypper():
    try:
        root = ET.fromstring(said("zypper", "-n", "--no-refresh", "-x", "lr", "-u") or "<none/>")
    except ET.ParseError:
        return []
    out = []
    for r in root.iter("repo"):
        url = (r.findtext("url") or "").strip()
        if r.get("enabled") == "1" and r.get("type") in ("rpm-md", "rpm", None):
            out.append({"id": r.get("alias") or "", "name": r.get("name") or "", "url": url,
                        "ask": [url.rstrip("/") + "/repodata/repomd.xml"], "off": False})
    return out


def of_apt():
    seen = {}
    for ln in said("apt-get", "indextargets", "--format", "$(BASE_URI)\t$(SITE)\t$(SUITE)").splitlines():
        base, _, rest = ln.partition("\t")
        site, _, suite = rest.partition("\t")
        base = base.rstrip("/")
        if base:
            # One list of the two is enough, so both must be missing.
            seen[base + "/"] = {"id": base, "name": f"{site} {suite}".strip(), "url": site or base,
                                "ask": [f"{base}/InRelease", f"{base}/Release"], "off": False}
    return list(seen.values())


def ask(url):
    """"ok", "gone" (the server says not found), "nowhere" (no server of that name), or None: no telling."""
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "penjing"})
        with urllib.request.urlopen(req, timeout=TIMEOUT):
            return "ok"
    except urllib.error.HTTPError as e:
        return "gone" if e.code in (404, 410) else None
    except urllib.error.URLError as e:
        no_name = isinstance(e.reason, socket.gaierror) and e.reason.errno in (socket.EAI_NONAME, getattr(socket, "EAI_NODATA", -5))
        return "nowhere" if no_name else None
    except (OSError, ValueError):
        return None


def ask_source(src):
    """All its addresses: one that answers is enough, and each must say no for a no."""
    got = []
    for u in src["ask"]:
        got.append(ask(u))
        if got[-1] == "ok":
            return "ok"
    if not got or None in got:
        return None
    return "gone" if "gone" in got else "nowhere"


def copr_has_none(url):
    """COPR's own word that this project does not exist: then there is nothing to wait for."""
    m = COPR.match(url)
    if not m:
        return False
    try:
        with urllib.request.urlopen(f"{COPR_API}?ownername={quote(m[1])}&projectname={quote(m[2])}", timeout=TIMEOUT):
            return False
    except urllib.error.HTTPError as e:
        try:
            return e.code == 404 and "does not exist" in json.load(e).get("error", "")
        except (ValueError, AttributeError, OSError):
            return False
    except (OSError, ValueError):
        return False


def state_file():
    base = os.environ.get("XDG_STATE_HOME") or ""
    return os.path.join(base if os.path.isabs(base) else os.path.expanduser("~/.local/state"), "penjing", "sources.json")


def remembered():
    try:
        with open(state_file()) as f:
            d = json.load(f)
        return {k: v for k, v in d.items() if isinstance(v, dict)} if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}


def remember(state):
    f = state_file()
    try:
        os.makedirs(os.path.dirname(f), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(f), prefix="sources.", suffix=".tmp")
        with os.fdopen(fd, "w") as h:
            json.dump(state, h)
        os.replace(tmp, f)
    except OSError:
        pass


def packages(pm, src):
    """What is installed from it, as far as the package manager knows (dnf keeps it with each package)."""
    if pm != "dnf":
        return []
    dnf = "dnf5" if said("dnf5", "--version") else "dnf"
    rows = said(dnf, "-C", "-q", "repoquery", "--installed", "--qf", "%{name}|%{from_repo}\n").splitlines()
    return sorted({n for n, _, r in (x.partition("|") for x in rows) if r == src["id"]})


def number(v):
    return v if isinstance(v, (int, float)) and not isinstance(v, bool) else 0


def dead(pm, now):
    sources = [s for s in {"dnf": of_dnf, "apt": of_apt, "zypper": of_zypper}[pm]()
               if s["id"] and s["ask"] and all(plain(u) for u in s["ask"]) and not own_host(s["url"])]
    old = remembered()
    # The address is part of it: a source that was corrected starts anew.
    key = {s["id"]: f"{s['id']} {s['ask'][0]}" for s in sources}
    due = [s for s in sources if not 0 <= now - number(old.get(key[s["id"]], {}).get("ok")) < AGAIN]
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        got = dict(zip((s["id"] for s in due), pool.map(ask_source, due)))
        online = any(g in ("ok", "gone") for g in got.values())
        if not online and "nowhere" in got.values():
            # No server answered. Is it this one, or the network? The others know.
            online = any(g in ("ok", "gone") for g in pool.map(ask_source, [s for s in sources if s["id"] not in got][:3]))
    state, out = {}, []
    for s in sources:
        k, g = key[s["id"]], got.get(s["id"])
        was = old.get(k, {})
        if g == "ok":
            state[k] = {"ok": now}
            continue
        if g == "gone" or (g == "nowhere" and online):
            since = number(was.get("since")) or now
            state[k] = {"since": min(since, now)}
            none = copr_has_none(s["url"])
            if none or now - since >= DAYS * 86400:
                m = COPR.match(s["url"])
                out.append({"id": s["id"], "name": s["name"], "url": s["url"], "since": int(since), "off": s["off"],
                            "reason": f"COPR has no project {m[1]}/{m[2]} any more" if none
                            else "its server says there is nothing at its address" if g == "gone"
                            else "its server does not exist any more",
                            "packages": packages(pm, s)})
        elif was:
            state[k] = was   # no telling: what was known stays
    if state != old:
        remember(state)
    return out


if __name__ == "__main__":
    try:
        found = dead(sys.argv[1], int(time.time()))
    except Exception as e:   # noqa: BLE001 - the check of updates must not fail for this
        print(f"dead_sources: {e}", file=sys.stderr)
        found = []
    print(json.dumps({"sources": found}))
