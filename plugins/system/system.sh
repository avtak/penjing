#!/usr/bin/env bash
# penjing plugin: the distribution's own packages through PackageKit (contract: PLUGINS.md).
# Why PackageKit: it runs as root itself and asks through polkit, so no sudo and no stored password, and it
# has a backend for dnf (Fedora), apt (Ubuntu, Debian) and zypper (openSUSE). Each system's own tool only
# reads: versions, what the user installed, whether a reboot is due.
set -uo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
join() { local IFS=,; echo "$*"; }
# PackageKit's command: pkcon, or pkgcli where a distribution ships only that (Ubuntu 26.04).
if command -v pkcon >/dev/null; then PK=pkcon; else PK=pkgcli; fi
# pkcon exit 5 = "nothing useful was done", e.g. no updates. Not a failure. For pkgcli 5 is a failed transaction.
pk() {
  # --quiet: no progress bar, which pkgcli draws on the terminal itself, whatever stdout is.
  if [ "$PK" = pkgcli ]; then pkgcli --quiet --no-color "$@" </dev/null; return; fi
  pkcon -p "$@" </dev/null; local rc=$?; [ "$rc" -eq 0 ] || [ "$rc" -eq 5 ]
}
# pkgcli's lists: one JSON object a line, a package or {"error": ...}. Prints "name<TAB>version<TAB>package id" for
# each package, and fails with the message on an error. The id names that very package, so pkgcli never has to ask.
pk_json() {
  local out rc
  out="$(pkgcli --json "$@" </dev/null)"; rc=$?
  python3 -c 'import json, sys
bad = int(sys.argv[1]) != 0
for l in sys.stdin:
    try:
        p = json.loads(l)
    except ValueError:
        continue
    if not isinstance(p, dict):
        continue
    if "error" in p:
        print(p["error"], file=sys.stderr)
        bad = True
    elif p.get("name") and p.get("state") != "blocked":
        f = [str(p.get(k) or "") for k in ("name", "version", "arch", "repo")]
        print(f[0], f[1], ";".join(f), sep="\t")
sys.exit(bad)' "$rc" <<<"$out"
}
# The lines that say PackageKit itself failed, in both commands' words.
PK_ERROR='fatal error\|failed to contact packagekit\|failed to connect to packagekit\|error calling\|^error:'

if command -v dnf5 >/dev/null || command -v dnf >/dev/null; then PM=dnf; DNF="$(command -v dnf5 || command -v dnf)"
elif command -v apt-get >/dev/null && command -v dpkg-query >/dev/null; then PM=apt
elif command -v zypper >/dev/null; then PM=zypper
else PM=""; fi
if [ "${1:-}" = detect ]; then
  # Arch (pacman) has its own plugin; PackageKit may be installed there too (GNOME Software).
  [ -n "$PM" ] && echo '{"present":true}' || echo '{"present":false}'; exit 0
fi
[ -n "$PM" ] || { echo "system plugin: no dnf, apt or zypper here" >&2; exit 1; }

# Updates from PackageKit's list, for RPM systems (dnf, zypper): "<kind>  name-version-release.arch (repo)".
rpm_updates() {
  local out rc rows=() words w name new have
  if [ "$PK" = pkgcli ]; then
    out="$(pk_json list-updates)" || return 1
    while IFS=$'\t' read -r name new _; do
      [ -n "$name" ] || continue
      have="$(rpm -q --qf '%{evr}\n' "$name" 2>/dev/null | grep -v ' ' | tail -n1)"   # "package X is not installed" has spaces
      [ -n "$have" ] && have="$(s "$have")" || have=null
      rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"installed\":$have,\"available\":$(s "$new")}")
    done <<<"$out"
    echo "{\"updates\":[$(join "${rows[@]}")]}"
    return
  fi
  out="$(pkcon -p get-updates </dev/null)"; rc=$?
  [ "$rc" -eq 0 ] || [ "$rc" -eq 5 ] || { echo "$out" >&2; return 1; }
  # The kind is one word or two (Normal, Security, "Bug fix"), then a tab or spaces, by PackageKit version. So the
  # package is the line's first word shaped like one. Taking the second word lost every "Bug fix" (08.12.2026).
  while read -ra words; do
    name=""
    for w in "${words[@]}"; do
      [[ "$w" =~ ^(.+)-([^-]+-[^-]+)\.([^.]+)$ ]] && { name="${BASH_REMATCH[1]}"; new="${BASH_REMATCH[2]}"; break; }
    done
    [ -n "$name" ] || continue
    have="$(rpm -q --qf '%{evr}\n' "$name" 2>/dev/null | grep -v ' ' | tail -n1)"   # "package X is not installed" has spaces
    [ -n "$have" ] && have="$(s "$have")" || have=null
    rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"installed\":$have,\"available\":$(s "$new")}")
  done < <(sed -n '/^Results:/,$p' <<<"$out" | tail -n +2)
  echo "{\"updates\":[$(join "${rows[@]}")]}"
}

# Updates on apt: PackageKit refreshed the lists, apt reads them. A Debian version cannot be split from a
# combined "name-version" safely (both may hold hyphens), so not from pkcon's list.
# {"updates": what installs now, "held": the rest with the reason} (apt_held.py); --no-reasons is quicker.
# Line: "curl/noble-updates,noble-security 8.5.0-2ubuntu10.16 amd64 [upgradable from: 8.5.0-2ubuntu10]"
apt_updates() {
  local rows=() name rest new have out arch native
  native="$(dpkg --print-architecture 2>/dev/null)"
  # apt's own word on whether it could read its lists: a failure is not "nothing is waiting" (review 20.12.2026).
  out="$(LC_ALL=C apt list --upgradable 2>/dev/null)" || return 1
  while read -r name rest; do
    [[ "$name" == */* ]] || continue
    read -r new arch _ <<<"$rest"
    name="${name%%/*}"
    # The same package for another architecture is one of its own, as dpkg names it: libfoo:i386.
    case "$arch" in "$native"|all) ;; *) [ -z "$native" ] || name="$name:$arch" ;; esac
    have="$(sed -n 's/.*\[upgradable from: \(.*\)\]$/\1/p' <<<"$rest")"
    [ -n "$have" ] && have="$(s "$have")" || have=null
    rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"installed\":$have,\"available\":$(s "$new")}")
  done <<<"$out"
  python3 -I "$HERE/apt_held.py" "$@" <<<"{\"updates\":[$(join "${rows[@]}")]}"
}

# Names still waiting, without a refresh: what the last check saw, minus what got installed since. "held" as argument:
# also the ones that cannot be installed now, which only apt's list has.
pending_ids() {
  if [ "$PM" = apt ]; then apt_updates --no-reasons; else rpm_updates; fi | python3 -c 'import json,sys
v = json.load(sys.stdin)
for u in v["updates"] + (v.get("held", []) if "held" in sys.argv else []):
    print(u["id"], *([u["available"] or ""] if "versions" in sys.argv else []), sep="\t")' "$@" 2>/dev/null
}

# The package ids of the updates with these names, one a line; a name with none stays a name. A name alone can fit
# several packages: the same version for another processor (VS Code's repository) or as a source package (COPR keeps
# them), and then PackageKit's command asks which. On 20.12.2026 Penjing's own update waited for ever there.
update_targets() {
  local known="" native=""
  # A Debian name and version cannot be told apart in "foo-2-1.0", so apt says which ones there are.
  [ "$PM" = apt ] && { known="$(LC_ALL=C apt list --upgradable 2>/dev/null)"; native="$(dpkg --print-architecture 2>/dev/null)"; }
  if [ "$PK" = pkgcli ]; then pk_json list-updates 2>/dev/null
  else
    # "Available    penjing-0.3.9-2.fc45.x86_64 (copr:...)": the id is "name;version;arch;source".
    LC_ALL=C pkcon -p get-updates </dev/null 2>/dev/null | sed -n '/^Results:/,$p' | python3 -c 'import re, sys
known = {}
for l in sys.argv[2].splitlines():
    m = re.match(r"([^/\s]+)/\S* (\S+) (\S+)", l)
    if m:
        known[m[1] + "-" + m[2], m[3]] = (m[1], m[2])
for l in sys.stdin:
    m = re.search(r"(\S+)\.(\w+) \((\S+)\)\s*$", l)
    if not m:
        continue
    if sys.argv[1] == "apt":
        found = known.get((m[1], m[2]))
    else:
        # An RPM has neither a version nor a release with a "-" in it.
        p = m[1].rsplit("-", 2)
        found = (p[0], p[1] + "-" + p[2]) if len(p) == 3 else None
    if found:
        print(*found, ";".join((*found, m[2], m[3])), sep="\t")' "$PM" "$known"
  fi | python3 -c 'import sys
native, ids = sys.argv[1], {}
for l in sys.stdin:
    name, _, whole = l.rstrip("\n").split("\t")
    arch = whole.split(";")[2]
    if native and arch not in (native, "all", ""):
        name += ":" + arch   # as apt_updates names it
    ids.setdefault(name, []).append(whole)
for n in sys.argv[2:]:
    print("\n".join(ids.get(n, [n])))' "$native" "$@"
}

# name<TAB>version of what the user chose and a repo updates. Packages installed from a file are left out:
# no repo updates them, and listing them would make `penjing coverage` count them as covered (16.11.2026).
user_installed() {
  case "$PM" in
    dnf) "$DNF" -q repoquery --userinstalled --disablerepo='*' --qf $'%{name}\t%{evr}\t%{from_repo}\n' 2>/dev/null \
           | awk -F'\t' '$3 != "@commandline" && $3 != "" {print $1 "\t" $2}' ;;
    apt) local local_; local_="$(LC_ALL=C apt list --installed 2>/dev/null | awk -F/ '/\[installed,local\]$/ {print $1}')"
         apt-mark showmanual 2>/dev/null | grep -vxF -f <(printf '%s\n' "$local_") | xargs -r dpkg-query -W -f '${Package}\t${Version}\n' 2>/dev/null ;;
    zypper) local orphans; orphans="$(zypper -n --no-refresh -q packages --orphaned 2>/dev/null | awk -F'|' '$1 ~ /i/ {gsub(/ /,"",$3); print $3}')"
            zypper -n --no-refresh -q se -i -t package 2>/dev/null | awk -F'|' '$1 ~ /i\+/ {gsub(/ /,"",$2); print $2}' \
              | grep -vxF -f <(printf '%s\n' "$orphans") \
              | while read -r n; do printf '%s\t%s\n' "$n" "$(rpm -q --qf '%{evr}' "$n")"; done ;;
  esac | sort -u
}

# For `setup`: the names among "$@" that are installed, and the ones the repositories have. Read-only.
installed_of() {
  [ $# -gt 0 ] || return 0
  case "$PM" in
    dnf|zypper) rpm -q --qf '%{name}\n' -- "$@" 2>/dev/null | grep -v ' ' ;;
    # Both the plain name and the one with its architecture (libfoo:i386, as apt-mark prints it).
    apt) dpkg-query -W -f '${db:Status-Abbrev}\t${Package}\t${binary:Package}\n' -- "$@" 2>/dev/null \
           | awk -F'\t' '$1 ~ /^ii/ {print $2; print $3}' ;;
  esac | sort -u
}
# From PackageKit's own lists (root keeps them; no repository key prompt as the user). One call for all.
# Lines: "Available    name-version-release.arch (repo)". The name is what precedes "-<digit>": a version
# always starts with a digit (Debian policy; RPM versions in practice), a name part after "-" rarely does.
available_of() {
  [ $# -gt 0 ] || return 0
  if [ "$PK" = pkgcli ]; then pk_json --filter '~installed' resolve -- "$@" 2>/dev/null | cut -f1 | sort -u; return; fi
  LC_ALL=C pkcon -p resolve --filter ~installed -- "$@" </dev/null 2>/dev/null \
    | awk '$1 == "Available" {print $2}' \
    | while read -r pkg; do
        for n in "$@"; do [[ "$pkg" == "$n-"[0-9]* ]] && echo "$n"; done
      done
}

# The restore plan for the names given: three lists, as JSON parts in the globals P_INSTALL, P_HAVE, P_SKIP.
plan() {
  local n have avail
  P_INSTALL=(); P_HAVE=(); P_SKIP=(); P_GO=()
  local ok=()
  for n in "$@"; do [[ "$n" == -* || -z "$n" ]] && P_SKIP+=("{\"id\":$(s "$n"),\"reason\":\"not a package name\"}") || ok+=("$n"); done
  have="$(installed_of "${ok[@]}")"
  avail="$(available_of "${ok[@]}")"
  for n in "${ok[@]}"; do
    if grep -qxF -- "$n" <<<"$have"; then P_HAVE+=("$(s "$n")")
    elif grep -qxF -- "$n" <<<"$avail"; then P_INSTALL+=("$(s "$n")"); P_GO+=("$n")
    else P_SKIP+=("{\"id\":$(s "$n"),\"reason\":\"not found in this machine's repositories\"}"); fi
  done
}

# Extra repositories, URLs only: no credentials (user:password@ or a token in the query is dropped).
# The distribution's own repositories are left out.
extra_repos() {
  local ids=""
  if [ "$PM" = dnf ]; then
    # dnf decides what is on (repos.override.d, config-manager); the files give the URLs.
    ids="$("$DNF" repo list --enabled --json </dev/null 2>/dev/null | python3 -c 'import json,sys; [print(r["id"]) for r in json.load(sys.stdin)]' 2>/dev/null \
          || "$DNF" -q repolist --enabled </dev/null 2>/dev/null | awk 'NR > 1 {print $1}')"
  fi
  python3 - "$PM" "$ids" <<'PY'
import configparser, glob, json, os, subprocess, sys
from urllib.parse import urlsplit, urlunsplit, parse_qsl, urlencode
pm = sys.argv[1]
on = set(sys.argv[2].split()) if len(sys.argv) > 2 and sys.argv[2].strip() else None
KEEP_QUERY = {"repo", "arch", "protocol", "country", "releasever", "basearch"}

def clean(u):
    try:
        p = urlsplit(u.strip())
        host = p.hostname or ""
        if ":" in host:
            host = f"[{host}]"
        if p.port:
            host += f":{p.port}"
    except ValueError:
        return None
    if not p.scheme or (not host and p.scheme != "file"):
        return None
    # A mirror list is useless without its repo= and arch=; anything else in the query may be a token.
    q = urlencode([(k, v) for k, v in parse_qsl(p.query) if k in KEEP_QUERY], safe="$")
    out = urlunsplit((p.scheme, host, p.path, q, ""))
    # Malformed userinfo ("user:12/ab@host") parses as a path: never keep anything that still has an "@".
    return None if "@" in out else out

def owner(f):
    r = subprocess.run(["rpm", "-qf", "--qf", "%{name}", f], capture_output=True, text=True)
    return r.stdout.strip() if r.returncode == 0 else ""

def suse_own(url):
    p = urlsplit(url)
    return (p.hostname or "").endswith(("download.opensuse.org", "cdn.opensuse.org")) and not p.path.startswith("/repositories/")

out = []
if pm in ("dnf", "zypper"):
    dirs = ["/etc/yum.repos.d", "/etc/distro.repos.d", "/usr/share/dnf5/repos.d"] if pm == "dnf" else ["/etc/zypp/repos.d"]
    files = [f for d in dirs for f in sorted(glob.glob(f"{d}/*.repo"))]
    for f in files:
        if pm == "dnf" and owner(f).startswith("fedora-repos"):
            continue
        c = configparser.RawConfigParser(strict=False)
        try:
            c.read(f)
        except configparser.Error:
            continue
        for sec in c.sections():
            if on is not None:
                if sec not in on:
                    continue
            elif c.get(sec, "enabled", fallback="1").strip() not in ("1", "yes", "true", "True"):
                continue
            raw = next((c.get(sec, k) for k in ("baseurl", "metalink", "mirrorlist") if c.get(sec, k, fallback="").strip()), "")
            url = clean(raw.replace(",", " ").split()[0]) if raw.strip() else None
            if not url or (pm == "zypper" and suse_own(url)):
                continue
            out.append({"name": sec, "url": url, "kind": pm})
elif pm == "apt":
    OWN = ("ubuntu.com", "debian.org")
    def add(uri, suite, comps, f):
        url = clean(uri)
        if not url:
            return
        p = urlsplit(url)
        host = p.hostname or ""
        if host in ("ppa.launchpadcontent.net", "ppa.launchpad.net"):
            parts = p.path.strip("/").split("/")
            if len(parts) >= 2:
                out.append({"name": f"ppa:{parts[0]}/{parts[1]}", "url": url, "kind": "ppa", "detail": suite})
            return
        if host.endswith(OWN) or os.path.basename(f) in ("sources.list", "ubuntu.sources", "debian.sources"):
            return
        out.append({"name": os.path.basename(f).rsplit(".", 1)[0], "url": url, "kind": "apt", "detail": " ".join([suite, *comps]).strip()})
    for f in ["/etc/apt/sources.list", *sorted(glob.glob("/etc/apt/sources.list.d/*.list"))]:
        try:
            lines = open(f).read().splitlines()
        except OSError:
            continue
        for l in lines:
            w = l.split("#", 1)[0].split()
            if not w or w[0] != "deb":
                continue
            w = w[1:]
            if w and w[0].startswith("["):      # [arch=amd64 signed-by=...]
                while w and not w[0].endswith("]"):
                    w = w[1:]
                w = w[1:]
            if len(w) >= 2:
                add(w[0], w[1], w[2:], f)
    for f in sorted(glob.glob("/etc/apt/sources.list.d/*.sources")):
        try:
            text = open(f).read()
        except OSError:
            continue
        for block in text.split("\n\n"):
            d = {}
            for l in block.splitlines():
                if ":" in l and not l.startswith((" ", "\t", "#")):
                    k, v = l.split(":", 1)
                    d[k.strip().lower()] = v.strip()
            if d.get("enabled", "yes").lower() == "no" or "deb" not in d.get("types", "").split():
                continue
            for uri in d.get("uris", "").split():
                for suite in d.get("suites", "").split() or [""]:
                    add(uri, suite, d.get("components", "").split(), f)
seen, uniq = set(), []
for r in out:
    k = (r["name"], r["url"])
    if k not in seen:
        seen.add(k)
        uniq.append(r)
print(json.dumps(uniq))
PY
}

# Why pkcon_ask.py said no, from its output: the packages the plan would remove, replace or downgrade, and the command
# that shows the same plan and asks. On Tumbleweed PackageKit always plans the whole system, whatever was named, so one
# replaced package holds up every update there (VM, 22.12.2026).
refused_plan() {
  local gone how
  # "The following packages have to be obsoleted:", then an indented line for each: "name-version" or "name_version".
  # What is installed in a new version too (the oldest kernel) comes last: it is not why the plan was refused.
  gone="$(tr -d '\r' | awk '/have to be (removed|obsoleted|downgraded)/ {on="-"; next} /have to be installed/ {on="+"; next}
      on && /^[ \t]/ {print on $1; next} {on=""}' | sed -E 's/[-_][0-9][^-]*(-[^-]*)?$//' \
    | awk '/^\+/ {new[substr($0, 2)]; next} {p = substr($0, 2); if (!seen[p]++) gone[++n] = p}
      END {for (late = 0; late < 2; late++) for (i = 1; i <= n; i++) if ((gone[i] in new) == late && ++k <= 3) printf "%s%s", (k > 1 ? ", " : ""), gone[i]
        if (n > 3) printf " and more"}')"
  [ -n "$gone" ] || { echo "not done: PackageKit's plan would have changed other packages too, or asked something; see the log"; return; }
  case "$PM" in
    dnf) how="sudo dnf upgrade" ;;
    apt) how="sudo apt full-upgrade" ;;
    zypper) how="sudo zypper update"; grep -qs '^ID="\?opensuse-\(tumbleweed\|slowroll\)' /etc/os-release && how="sudo zypper dup" ;;
  esac
  echo "not done: it would remove or replace $gone, and Penjing does not do that for an update. To see the plan and decide: $how"
}

# Why an update asked for by name is not there to install.
no_update() {
  if [ "$PM" = apt ] && pending_ids held | grep -qxF -- "$1"; then echo "it can't be installed yet; penjing check says why"
  else echo "no update is waiting for it"; fi
}

# The check's answer, finished: with the sources that are gone (dead_sources.py), {"sources": [...]} beside its updates, and
# a mark on the versions the user went back from (left.py).
finished() {
  local dead
  dead="$(timeout 90 python3 -I "$HERE/dead_sources.py" "$PM" 2>/dev/null)" || dead='{"sources":[]}'
  python3 -c 'import json,sys
a = json.loads(sys.argv[1])
try:
    a["sources"] = json.loads(sys.argv[2]).get("sources", [])
except ValueError:
    a["sources"] = []
print(json.dumps(a))' "$1" "$dead" | python3 -I "$HERE/left.py" mark
}

# Does dnf know a repository of exactly this id? With --enabled: and is it on?
known_source() {
  "$DNF" -q repo list "${2:---all}" --json </dev/null 2>/dev/null \
    | python3 -c 'import json,sys; sys.exit(sys.argv[1] not in [r["id"] for r in json.load(sys.stdin)])' "$1" 2>/dev/null
}

reboot_due() {
  case "$PM" in
    dnf) ! "$DNF" -q needs-restarting -r --disablerepo='*' >/dev/null 2>&1 ;;   # exit 1: reboot needed
    apt) [ -f /var/run/reboot-required ] ;;
    zypper) zypper -n needs-rebooting >/dev/null 2>&1; [ $? -eq 102 ] ;;
  esac
}

case "${1:-}" in
  list)
    rows=()
    while IFS=$'\t' read -r name ver; do
      [ -n "$name" ] && rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"version\":$(s "$ver")}")
    done < <(user_installed)
    echo "{\"items\":[$(join "${rows[@]}")],\"manager\":$(s "$PM")}" ;;
  check)
    # "force": without it PackageKit keeps lists younger than the repo expiry (hours), and missed
    # 71 updates on 15.11.2026 that dnf upgrade --refresh then found.
    # PENJING_NO_PROMPT=1 (penjing remind): never a password and never a refresh as root; PackageKit's and the
    # package manager's own lists are used as they are.
    if [ "${PENJING_NO_PROMPT:-0}" != 1 ]; then
      r="$(pk refresh force 2>&1)" || { echo "$r" >&2; exit 1; }
    fi
    if [ "$PM" = apt ]; then
      j="$(apt_updates)" || { echo "apt could not read its package lists (apt list --upgradable)" >&2; exit 1; }
      finished "$j"; exit 0
    fi
    j="$(rpm_updates)" || exit 1
    # Updates PackageKit leaves out because they cannot be installed yet, with the reason (dnf_held.py, zypper_held.py).
    if [ "$PM" = zypper ] || python3 -c 'import gi' 2>/dev/null; then
      mapfile -t offered < <(python3 -c 'import json,sys; [print(u["id"]) for u in json.loads(sys.argv[1])["updates"]]' "$j")
      held="$(timeout 300 python3 -I "$HERE/${PM}_held.py" "${offered[@]}" 2>/dev/null)" || held='{"held":[]}'
      j="$(python3 -c 'import json,sys
a = json.loads(sys.argv[1])
try:
    a["held"] = json.loads(sys.argv[2]).get("held", [])
except ValueError:
    a["held"] = []
print(json.dumps(a))' "$j" "$held")"
    fi
    finished "$j" ;;
  packages) exec python3 -I "$HERE/packages.py" "$PM" list ;;
  search) exec python3 -I "$HERE/packages.py" "$PM" search "${2:-}" ;;
  older)
    # Its older versions; with a version, what going back to it would change (a simulation).
    if [ $# -eq 3 ]; then exec python3 -I "$HERE/older.py" "$PM" plan "$2" "$3"; fi
    exec python3 -I "$HERE/older.py" "$PM" list "${2:-}" ;;
  go-older)
    # Back to an older version, with the packages that must go back together. They are planned anew here, and PackageKit
    # may put back only those (pkcon_ask.py). What rpm or dpkg says afterwards decides.
    [ $# -eq 3 ] || { echo "go-older needs a package and a version" >&2; exit 1; }
    plan="$(python3 -I "$HERE/older.py" "$PM" plan "$2" "$3")" || exit 1
    mapfile -t rows < <(python3 -c 'import json,sys
p = json.loads(sys.argv[1])
if p["refused"]:
    sys.exit(p["refused"])
for c in p["changes"]:
    print(c["name"], ";".join((c["name"].split(":")[0], c["to"], c["arch"], c["source"] if sys.argv[2] == "dnf" else "")), sep="\t")' "$plan" "$PM")
    [ ${#rows[@]} -gt 0 ] || { echo "go-older: nothing changed" >&2; exit 1; }
    names=(); ids=()
    for r in "${rows[@]}"; do IFS=$'\t' read -r n id <<<"$r"; names+=("$n"); ids+=("$id"); done
    out="$(python3 "$HERE/pkcon_ask.py" --may-downgrade "$(join "${names[@]%%:*}")" install --allow-downgrade "${ids[@]}" </dev/null 2>&1)"
    printf '%s\n' "$out" | grep -v '^Percentage:\|^Status:' >&2
    now="$(python3 -I "$HERE/older.py" "$PM" installed "${names[@]}")" || exit 1
    answer="$(python3 -c 'import json,sys
p, now = json.loads(sys.argv[1]), json.loads(sys.argv[2])["installed"]
print(json.dumps({"back": [c for c in p["changes"] if now.get(c["name"]) == c["to"]], "failed": [c["name"] for c in p["changes"] if now.get(c["name"]) != c["to"]]}))' "$plan" "$now")"
    # Left alone by "Update all" from now on: the ones that really went back.
    mapfile -t went < <(python3 -c 'import json,sys; [print(c["name"] + "=" + c["from"]) for c in json.loads(sys.argv[1])["back"]]' "$answer")
    [ ${#went[@]} -eq 0 ] || python3 -I "$HERE/left.py" add "${went[@]}" || echo "go-older: could not note that Update all shall leave them alone" >&2
    echo "$answer" ;;
  source-off|source-on)
    # One source the user added, switched off or on again in the package manager's own settings, through PackageKit's
    # password dialog. Nothing is deleted. dnf only: its ids are the ones PackageKit takes (dead_sources.py says "off").
    [ "$PM" = dnf ] && [ $# -eq 2 ] || { echo "$1: only with dnf, and with one repository id" >&2; exit 1; }
    on="$1"; id="$2"
    known_source "$id" || { echo "$1: no repository has the id $id" >&2; exit 1; }
    out="$(pk "repo-$([ "$on" = source-on ] && echo enable || echo disable)" "$id" 2>&1)"
    # Never the exit code: what dnf says now decides.
    if known_source "$id" --enabled; then now=source-on; else now=source-off; fi
    [ "$now" = "$on" ] || { printf '%s\n' "$out" | grep -v '^Percentage:\|^Status:' >&2; echo "$1: nothing changed (was the password dialog closed?)" >&2; exit 1; }
    echo "{\"ok\":true}" ;;
  update)
    shift
    # pkcon's exit code cannot be trusted: it returned 0 when PackageKit did not answer, and for a name that
    # does not exist (Ubuntu container, 16.11.2026). So look again afterwards: whatever was asked for and is
    # still waiting failed, and an error line from pkcon fails the run.
    # A list that cannot be read is no list: "nothing waiting" would then pass for success (review 20.12.2026).
    before_txt="$(pending_ids versions)" || { echo "system plugin: could not list the waiting updates ($PM)" >&2; exit 1; }
    before=(); while IFS=$'\t' read -r n _; do [ -n "$n" ] && before+=("$n"); done <<<"$before_txt"
    if [ $# -gt 0 ]; then want=("$@"); named=1
    else
      # All but the versions the user went back from.
      mapfile -t want < <(python3 -I "$HERE/left.py" names <<<"$before_txt")
      if [ ${#want[@]} -eq ${#before[@]} ]; then named=0; else named=1; fi
    fi
    ok=(); failed=(); go=()
    for n in "${want[@]}"; do
      [ -n "$n" ] || continue
      if printf '%s\n' "${before[@]}" | grep -qxF -- "$n"; then go+=("$n")
      else failed+=("{\"id\":$(s "$n"),\"error\":$(s "$(no_update "$n")")}"); fi
    done
    out=""; rc=0
    if [ ${#go[@]} -gt 0 ]; then
      # No names when everything waiting is wanted: one transaction, as PackageKit plans it.
      # Not `pkcon -y`: that also forbids the password dialog (pkcon_ask.py says why).
      # On apt always by name: "everything" there takes in what is held back too, and one update that would remove a
      # package then had the whole plan refused, the security updates with it (22.12.2026).
      if [ "$named" = 1 ] || [ "$PM" = apt ]; then
        mapfile -t ids < <(update_targets "${go[@]}")
        out="$(python3 "$HERE/pkcon_ask.py" update "${ids[@]}" </dev/null 2>&1)"; rc=$?
      else out="$(python3 "$HERE/pkcon_ask.py" update </dev/null 2>&1)"; rc=$?; fi
    fi
    if after_txt="$(pending_ids held)"; then after_ok=1; else after_ok=0; fi
    after=(); while IFS= read -r n; do [ -n "$n" ] && after+=("$n"); done <<<"$after_txt"
    [ "$rc" = 3 ] && refused="$(refused_plan <<<"$out")"
    for n in "${go[@]}"; do
      # 3: pkcon_ask.py said no to the plan, so nothing was installed, whatever the list says now.
      if [ "$rc" = 3 ]; then failed+=("{\"id\":$(s "$n"),\"error\":$(s "$refused")}")
      elif [ "$after_ok" = 0 ]; then failed+=("{\"id\":$(s "$n"),\"error\":\"could not look again after the update; see the log\"}")
      elif printf '%s\n' "${after[@]}" | grep -qxF -- "$n"; then failed+=("{\"id\":$(s "$n"),\"error\":\"still waiting after the update; see the log\"}")
      else ok+=("$(s "$n")"); fi
    done
    # The log: what changed, one line each. pkcon names every package two or three times ("Package:",
    # "Downloaded", "Cleaned up"); all of it goes to the log only when something failed.
    if [ ${#failed[@]} -gt 0 ] || grep -qi "$PK_ERROR" <<<"$out"; then
      printf '%s\n' "$out" | grep -v '^Percentage:\|^Status:' >&2
    elif [ "$PK" = pkgcli ]; then
      # "▲ name version.arch [repository]", whatever the sign in front says.
      printf '%s\n' "$out" | sed -n 's/^[^ ]* \([^ ]* [^ ]*\) \[.*\]$/Updated \1/p' | awk '!seen[$0]++' >&2
    else
      printf '%s\n' "$out" | grep -E '^(Updated|Installed|Removed|Obsoleted) ' | awk '!seen[$0]++' >&2
    fi
    # After a no of our own PackageKit's "user declined" says nothing new.
    if [ "$rc" != 3 ] && grep -qi "$PK_ERROR" <<<"$out"; then
      failed+=("{\"id\":\"packagekit\",\"error\":$(s "$(grep -i -m1 "$PK_ERROR" <<<"$out")")}")
    fi
    notes=()
    # Something the user went back from can come along when an update needs its newer version: said, and it is theirs again.
    if [ ${#go[@]} -gt 0 ]; then
      while IFS= read -r n; do
        [ -z "$n" ] || printf '%s\n' "${go[@]}" | grep -qxF -- "$n" || notes+=("$(s "$n is on its newer version again: another update needed it.")")
      done < <(python3 -I "$HERE/left.py" settle "$PM")
    fi
    reboot_due && notes+=("$(s "Reboot recommended: the kernel or core libraries were updated.")")
    echo "{\"updated\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[$(join "${notes[@]}")]}" ;;
  remove)
    shift; [ $# -gt 0 ] || { echo "remove needs a package name" >&2; exit 1; }
    for a in "$@"; do [[ "$a" == -* ]] && { echo "remove: not a package name: $a" >&2; exit 1; }; done
    # Only the names given may go, as PackageKit plans it (pkcon_remove.py). pkcon_ask.py refuses every removal.
    python3 "$HERE/pkcon_remove.py" --allow "$(join "$@")" -- "$@" >&2 || exit 1
    # Never pkcon's exit code: what the system still records as installed decides.
    still="$(installed_of "$@")"
    [ -z "$still" ] || { echo "remove: still installed after PackageKit: $(tr '\n' ' ' <<<"$still")" >&2; exit 1; }
    echo "{\"removed\":[$(for a in "$@"; do printf '%s,' "$(s "$a")"; done | sed 's/,$//')]}" ;;
  snapshot)
    rows=()
    while IFS=$'\t' read -r name _; do [ -n "$name" ] && rows+=("$(s "$name")"); done < <(user_installed)
    # No package at all means the query failed, not an empty system: say so rather than save nothing.
    [ ${#rows[@]} -gt 0 ] || { echo "system plugin: could not list the installed packages ($PM)" >&2; exit 1; }
    echo "{\"manager\":$(s "$PM"),\"items\":[$(join "${rows[@]}")],\"sources\":$(extra_repos || echo '[]')}" ;;
  restore)
    shift
    # Fresh package lists first (metadata only, no install), so the plan sees what the repositories have.
    pk refresh >/dev/null 2>&1
    if [ "${1:-}" = --dry-run ]; then
      shift; plan "$@"
      echo "{\"manager\":$(s "$PM"),\"install\":[$(join "${P_INSTALL[@]}")],\"have\":[$(join "${P_HAVE[@]}")],\"skipped\":[$(join "${P_SKIP[@]}")]}"
      exit 0
    fi
    plan "$@"
    failed=(); out=""; go=()
    # PackageKit's own plan first, answered with "n": a batch that would remove a package is never installed. Then
    # each name alone, to find the ones that would. (With nothing to add to the names, PackageKit installs them
    # without asking: that is what was asked for here.)
    # The list under "have to be removed:" is indented; the first line that is not ends it.
    # In a terminal of its own: PackageKit 1.3 and later ask on the user's terminal, whatever stdin is.
    removes() { python3 "$HERE/pkcon_ask.py" --plan install -- "$@" </dev/null 2>&1 | tr -d '\r' | awk '/have to be removed/ {on=1; next} on && /^[ \t]/ {print $1; next} {on=0}'; }
    if [ ${#P_GO[@]} -gt 0 ]; then
      if [ -n "$(removes "${P_GO[@]}")" ]; then
        for n in "${P_GO[@]}"; do
          r="$(removes "$n" | tr '\n' ' ')"
          if [ -n "$r" ]; then failed+=("{\"id\":$(s "$n"),\"error\":$(s "installing it would remove: ${r% }; install it yourself if you want that")}")
          else go+=("$n"); fi
        done
      else go=("${P_GO[@]}"); fi
    fi
    if [ ${#go[@]} -gt 0 ]; then
      # Through pkcon_ask.py, not pkcon -y: -y also forbids polkit's password dialog.
      out="$(LC_ALL=C python3 "$HERE/pkcon_ask.py" install -- "${go[@]}" </dev/null 2>&1)"
      printf '%s\n' "$out" | grep -E '^(Installed|Updated) ' | awk '!seen[$0]++' >&2
      # One name PackageKit cannot place fails the whole transaction: then each missing one alone. Not when
      # the whole run failed (the password dialog closed, PackageKit or the network down), and at most 50.
      mapfile -t missing < <(comm -23 <(printf '%s\n' "${go[@]}" | sort -u) <(installed_of "${go[@]}"))
      if [ ${#missing[@]} -gt 0 ] && [ ${#go[@]} -gt 1 ] && [ ${#missing[@]} -le 50 ] \
         && ! grep -qi 'not authorized\|authentication\|failed to contact packagekit\|failed to connect to packagekit\|cancel\|cannot download\|network' <<<"$out"; then
        printf '%s\n' "$out" | grep -v '^Percentage:\|^Status:' | tail -n 20 >&2
        for n in "${missing[@]}"; do [ -n "$n" ] && out+=$'\n'"$(LC_ALL=C python3 "$HERE/pkcon_ask.py" install -- "$n" </dev/null 2>&1)"; done
      fi
    fi
    # Never the exit code: what is installed now decides.
    have="$(installed_of "${go[@]}")"; ok=()
    for n in "${go[@]}"; do
      if grep -qxF -- "$n" <<<"$have"; then ok+=("$(s "$n")")
      else
        err="$(grep -i -m1 "$PK_ERROR\|not found\|conflict" <<<"$out")"
        failed+=("{\"id\":$(s "$n"),\"error\":$(s "${err:-not installed after the install; see the log}")}")
      fi
    done
    [ ${#failed[@]} -gt 0 ] && printf '%s\n' "$out" | grep -v '^Percentage:\|^Status:' | tail -n 30 >&2
    echo "{\"installed\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}" ;;
  *) echo "system plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
