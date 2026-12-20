#!/usr/bin/env bash
# penjing plugin: what a Linux system piles up (contract: PLUGINS.md, "Care plugins").
#   autoremove   packages nothing needs any more (dnf, apt, pacman orphans)   root, off by default
#   pkg-cache    downloaded packages (dnf, apt, zypper; pacman keeps the 2 newest)   root
#   old-kernels  Fedora (dnf5): kernels beyond the newest two; dnf keeps the running one   root, off by default
#   journal      system logs beyond 200 MB, oldest first         root, permanent, off by default
#   coredumps    systemd's crash dumps older than 7 days, with what keeps crashing (30 days)   root, permanent, off by default
#   thumbnails   picture previews; made again when needed
#   trash        the Trash, emptied for good                     permanent
# Root steps run through the helper in at most two pkexec calls: its clean job (the package cache), which the "No
# password" setting may cover, and its remove-old job (unused packages, old kernels, logs, crash dumps), which always
# asks for the password: they cannot be undone or are off by default. With both, remove-old takes the cache along and
# the password is asked once (an older helper refuses that: two calls).
set -uo pipefail
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
join() { local IFS=,; echo "$*"; }
KEEP_KERNELS=2; JOURNAL_MAX=200M; JOURNAL_MAX_B=$((200*1024*1024))
bytes_of() { [ $# -gt 0 ] || { echo 0; return; }; du -sb "$@" 2>/dev/null | awk '{t+=$1} END {print t+0}'; }
human() { numfmt --to=iec --suffix=B "$1" 2>/dev/null || echo "$1 B"; }

if command -v dnf5 >/dev/null; then PM=dnf5; elif command -v dnf >/dev/null; then PM=dnf
elif command -v apt-get >/dev/null; then PM=apt; elif command -v zypper >/dev/null; then PM=zypper
elif command -v pacman >/dev/null; then PM=pacman; else PM=""; fi

# "name bytes" per package nothing needs. openSUSE has no safe equivalent of autoremove: none offered.
unneeded() {
  case "$PM" in
    dnf5|dnf) "$PM" -q repoquery --unneeded --installed --disablerepo='*' --qf $'%{name} %{size}\n' 2>/dev/null ;;
    apt) LANG=C apt-get -s autoremove 2>/dev/null | awk '/^Remv / {print $2}' \
           | while read -r n; do sz="$(dpkg-query -W -f '${Installed-Size}' "$n" 2>/dev/null)"; echo "$n $(( ${sz:-0} * 1024 ))"; done ;;
    pacman) local o all; o="$(pacman -Qdtq 2>/dev/null)"; [ -n "$o" ] || return 0
            # What the helper's `pacman -Rns` really takes: the orphans and the dependencies only they need, from
            # pacman's own dry run (no root for --print). The orphans alone if the dry run says nothing.
            # shellcheck disable=SC2086
            all="$(pacman -Rsp --print-format '%n' $o 2>/dev/null)"; [ -n "$all" ] && o="$all"
            # shellcheck disable=SC2086
            LANG=C pacman -Qi $o | awk -F': ' '/^Name/ {n=$2} /^Installed Size/ {split($2,a," "); m=(a[2]=="KiB")?1024:(a[2]=="MiB")?1048576:(a[2]=="GiB")?1073741824:1; printf "%s %d\n", n, a[1]*m}' ;;
  esac
}
# Bytes the package cache item would free.
cache_bytes() {
  case "$PM" in
    dnf5|dnf) bytes_of /var/cache/libdnf5 /var/cache/dnf "$HOME/.cache/libdnf5" ;;
    apt) bytes_of /var/cache/apt/archives/*.deb ;;
    zypper) bytes_of /var/cache/zypp/packages ;;
    pacman) command -v paccache >/dev/null || { echo 0; return; }
            # "==> finished dry run: 3 candidates (disk space saved: 12.34 MiB)"
            paccache -dk2 2>/dev/null | sed -n 's/.*disk space saved: \([0-9.]*\) \([KMG]\)iB.*/\1\2/p' | numfmt --from=iec 2>/dev/null || echo 0 ;;
    *) echo 0 ;;
  esac
}
# Kernel versions to remove: all but the newest KEEP_KERNELS (by version), never the running one.
old_kernels() {
  local run; run="$(uname -r)"
  # Ubuntu: autoremove; openSUSE: purge-kernels; Arch: one kernel. dnf 4 is not offered: its remove --oldinstallonly
  # has no --limit, so the helper could not keep the newest two.
  case "$PM" in dnf5) ;; *) return 0 ;; esac
  rpm -q kernel-core --qf '%{version}-%{release}.%{arch}\n' 2>/dev/null | sort -V | head -n -"$KEEP_KERNELS" | grep -vxF "$run"
}
kernel_bytes() { local v t=0; for v in "$@"; do t=$((t + $(rpm -qa 'kernel*' --qf "%{version}-%{release}.%{arch} %{size}\n" | awk -v v="$v" '$1==v {s+=$2} END {print s+0}'))); done; echo "$t"; }
journal_bytes() {
  local u; u="$(journalctl --disk-usage 2>/dev/null | grep -oE '[0-9.]+[KMGT]' | head -n1)"
  [ -n "$u" ] || { echo 0; return; }
  local b; b="$(numfmt --from=iec "$u" 2>/dev/null || echo 0)"
  [ "$b" -gt "$JOURNAL_MAX_B" ] && echo $((b - JOURNAL_MAX_B)) || echo 0
}
HELPER=/usr/local/libexec/penjing-root
INSTALL_CMD="sudo $(cd "$(dirname "$0")/../.." && pwd)/helper/install.sh"
# Crash dumps: the same files the helper's coredumps job removes (helper/penjing-root, COREDUMP_RE); the folder
# is readable, and each dump is readable by the user it belongs to.
COREDUMP_DIR=/var/lib/systemd/coredump; COREDUMP_DAYS=7
COREDUMP_RE='core\.[^./]+\.[0-9]+\.[0-9a-f]{32}\.[0-9]+\.[0-9]+(\.(zst|xz|lz4))?'
old_coredumps() {  # "bytes" per dump old enough to go
  [ -d "$COREDUMP_DIR" ] || return 0
  find -P "$COREDUMP_DIR" -xdev -mindepth 1 -maxdepth 1 -type f -mmin +$((COREDUMP_DAYS * 24 * 60)) \
    -regextype posix-extended -regex "$COREDUMP_DIR/$COREDUMP_RE" -printf '%s\n' 2>/dev/null
}
# What keeps crashing: crashes per program over 30 days, most first, from the journal (read-only).
crash_summary() {
  command -v coredumpctl >/dev/null && command -v python3 >/dev/null || return 0
  coredumpctl list --json=short --since=-30d --no-pager 2>/dev/null | python3 -c '
import collections, json, os, sys
try:
    rows = json.load(sys.stdin)
except ValueError:
    sys.exit(0)
n = collections.Counter(os.path.basename(r.get("exe") or "?") for r in rows if isinstance(r, dict))
if n:
    top = ", ".join(f"{p} {c}x" for p, c in n.most_common(6))
    more = f" and {len(n) - 6} more" if len(n) > 6 else ""
    print(f"What crashed in the last 30 days: {top}{more}.")'
}
# An older installed helper has no remove-old job (and did those items through clean, which "No password" may cover):
# until it is installed again, those items say so on their row (detail and status) and are never sent to it.
# PENJING_HELPER_FILE (tests) only changes which file is read for that; the helper run is always $HELPER, and an
# older one refuses a job it does not know.
HELPER_FILE="${PENJING_HELPER_FILE:-$HELPER}"
helper_has() { [ -x "$HELPER_FILE" ] && grep -qE "(^|[|( ])$1\)" "$HELPER_FILE" 2>/dev/null; }
REMOVE_OLD=" autoremove old-kernels journal coredumps "
OLD_HELPER=""
if [ -e "$HELPER_FILE" ] && ! helper_has remove-old; then
  OLD_HELPER="The root helper on this computer is from an older Penjing. Install it again before this can be cleaned, so that it asks for your password: $INSTALL_CMD"
fi
TRASH="$HOME/.local/share/Trash"; THUMBS="$HOME/.cache/thumbnails"

# The four plain lines of a row (PLUGINS.md): the advice, where it comes from, what you lose, how to get it back.
plain() {
  local a f l b
  case "$1" in
    autoremove) a="Read the list of names first. Leave it if you use one of them."; f="Programs that other programs needed once."; l="These programs. None of your files."; b="Install one again by its name." ;;
    pkg-cache) a="Clean it."; f="Your system's updates."; l="Only downloads. Your programs stay."; b="Downloaded again when needed." ;;
    old-kernels) a="Keep them, unless you need the space."; f="Your system's updates."; l="An older version of the system's core, to start from if a new one fails."; b="Your package manager can install it again, while it is still offered." ;;
    journal) a="Keep them, unless you need the space."; f="Your system writes down what happens."; l="Old notes that help to find out why something broke. None of your files."; b="Not possible." ;;
    coredumps) a="Fine to remove, unless you are looking into a crash."; f="Programs that crashed more than $COREDUMP_DAYS days ago."; l="Only what helps a developer find the bug. None of your files."; b="Not possible." ;;
    thumbnails) a="Clean it."; f="Your file manager."; l="Only small previews. Your pictures stay."; b="Made again when you open a folder." ;;
    trash) a="Open the Trash and look before you empty it."; f="Files you or Penjing moved to the Trash."; l="Everything in the Trash."; b="Not possible." ;;
    *) return ;;
  esac
  echo ",\"advice\":$(s "$a"),\"from\":$(s "$f"),\"lose\":$(s "$l"),\"back\":$(s "$b")"
}
item() {  # id name bytes detail root permanent [default [summary]]: default false = not ticked, cleaned only when named
  local sum="" detail="$4" old=""; [ -n "${8:-}" ] && sum=",\"summary\":$(s "$8")"
  if [ -n "$OLD_HELPER" ] && [[ "$REMOVE_OLD" == *" $1 "* ]]; then
    detail+=" $OLD_HELPER"; old=",\"status\":\"Update the helper\",\"status_tone\":\"warn\""
  fi
  echo "{\"id\":$(s "$1"),\"name\":$(s "$2"),\"bytes\":$3,\"detail\":$(s "$detail"),\"root\":$5,\"permanent\":$6,\"default\":${7:-true}$sum$old$(plain "$1")}"
}
# Every Trash folder `gio trash --empty` empties: the home one and each mounted drive's (.Trash-UID, .Trash/UID).
trash_dirs() {
  local u m d; u="$(id -u)"
  echo "$TRASH/files"
  findmnt -rn -o TARGET 2>/dev/null | while read -r m; do
    m="$(printf '%b' "$m")"   # findmnt writes a space as \x20
    for d in "$m/.Trash-$u/files" "$m/.Trash/$u/files"; do [ -d "$d" ] && echo "$d"; done
  done | sort -u
}

dry_run() {
  local rows=() n b
  n="$(unneeded | wc -l)"; b="$(unneeded | awk '{t+=$2} END {print t+0}')"
  # Not ticked by default, and every name shown: dnf's idea of "unneeded" can include something you use.
  local what="nothing needs any more, by ${PM}'s count"; [ "$PM" = pacman ] && what="installed as dependencies that nothing needs any more (orphans), with the dependencies only they need; their settings in /etc go too"
  [ "$n" -gt 0 ] && rows+=("$(item autoremove "Unused packages" "$b" "$n package(s) $what. Read the list before you tick it: $(unneeded | awk '{print $1}' | paste -sd, - | sed 's/,/, /g')." true false false "Packages that nothing needs any more")")
  b="$(cache_bytes)"
  local cdetail="Downloaded packages; fetched again when needed."; [ "$PM" = pacman ] && cdetail="Old downloaded packages; the two newest versions of each stay, to go back to."
  [ "${b:-0}" -gt 0 ] && rows+=("$(item pkg-cache "Package cache" "$b" "$cdetail" true false true "Downloaded packages, fetched again when needed")")
  mapfile -t ks < <(old_kernels)
  [ "${#ks[@]}" -gt 0 ] && rows+=("$(item old-kernels "Old kernels" "$(kernel_bytes "${ks[@]}")" "${ks[*]}. The newest $KEEP_KERNELS stay, and the running one always. Not ticked: an older kernel is the way back if a new one fails." true false false "Old kernels; the newest two and the running one stay")")
  b="$(journal_bytes)"
  [ "$b" -gt 0 ] && rows+=("$(item journal "System logs" "$b" "Logs are $(journalctl --disk-usage 2>/dev/null | grep -oE '[0-9.]+[KMGT]' | head -n1); the oldest go until $JOURNAL_MAX are left. Deleted for good: they cannot be restored, and they are what you read to find out why something broke." true true false "Oldest system logs beyond 200 MB")")
  mapfile -t cds < <(old_coredumps)
  if [ "${#cds[@]}" -gt 0 ]; then
    b="$(printf '%s\n' "${cds[@]}" | awk '{t+=$1} END {print t+0}')"
    local cd="${#cds[@]} crash dump(s) older than $COREDUMP_DAYS days in $COREDUMP_DIR, for debugging crashes; deleted for good. Newer ones stay."
    local why; why="$(crash_summary)"; [ -n "$why" ] && cd+=" $why"
    rows+=("$(item coredumps "Crash dumps" "$b" "$cd" true true false "Crash dumps older than 7 days")")
  fi
  b="$(bytes_of "$THUMBS")"
  [ "$b" -gt 0 ] && rows+=("$(item thumbnails "Picture previews" "$b" "Thumbnails of files; made again when you open a folder." false false true "Picture previews, made again when needed")")
  mapfile -t tds < <(trash_dirs)
  command -v gio >/dev/null || tds=()   # emptying needs gio (GLib); without it the Trash is not offered
  b=0; [ ${#tds[@]} -gt 0 ] && b="$(bytes_of "${tds[@]}")"   # du with no path would measure the current folder
  n="$(for d in "${tds[@]}"; do find "$d" -mindepth 1 -maxdepth 1 2>/dev/null; done | wc -l)"
  drives=$(( ${#tds[@]} - 1 )); where=""; [ "$drives" -gt 0 ] && where=", on this disk and $drives other drive(s)"
  [ "$n" -gt 0 ] && rows+=("$(item trash "Trash" "$b" "$n item(s)$where. Emptied for good: they cannot be restored." false true false "Everything in the Trash, emptied for good")")
  echo "{\"items\":[$(join "${rows[@]}")]}"
}

# pkexec HELPER JOB IDS...: what it cleaned and what failed, added to clean's done_ and failed (bash scoping).
root_job() {
  local job="$1" out rc k v id; shift
  echo "Root job $job: $*" >&2
  out="$(pkexec "$HELPER" "$job" "$@" 2>&1)"; rc=$?
  printf '%s\n' "$out" | grep -v '^cleaned: \|^failed: ' >&2
  while read -r k v; do
    case "$k" in cleaned:) done_+=("$(s "$v")") ;; failed:) failed+=("{\"id\":$(s "$v"),\"error\":\"see the log\"}") ;; esac
  done <<<"$out"
  if [ "$rc" -ne 0 ] && ! grep -q '^cleaned: \|^failed: ' <<<"$out"; then
    for id in "$@"; do failed+=("{\"id\":$(s "$id"),\"error\":\"password dialog closed or refused; not done\"}"); done
  fi
}

# The helper calls for what clean() collected (its cache and lasting, by bash scoping).
root_jobs() {
  if [ ${#cache[@]} -gt 0 ] && [ ${#lasting[@]} -gt 0 ] && grep -qF 'coredumps|pkg-cache)' "$HELPER_FILE" 2>/dev/null; then
    root_job remove-old "${cache[@]}" "${lasting[@]}"
    return
  fi
  [ ${#cache[@]} -eq 0 ] || root_job clean "${cache[@]}"
  [ ${#lasting[@]} -eq 0 ] || root_job remove-old "${lasting[@]}"
}

clean() {
  local want=("$@") cache=() lasting=() done_=() failed=() id
  # No names: everything the dry run lists except what is lost for good (the Trash, logs, crash dumps) or off by
  # default (unused packages, old kernels): those go only when named (safety review, 16.11.2026; logs and crash
  # dumps, 18.11.2026).
  [ ${#want[@]} -gt 0 ] || mapfile -t want < <(dry_run | python3 -c 'import json,sys; [print(i["id"]) for i in json.load(sys.stdin)["items"] if not i["permanent"] and i.get("default", True)]')
  for id in "${want[@]}"; do
    case "$id" in
      autoremove|old-kernels|journal|coredumps)
                   if [ -n "$OLD_HELPER" ]; then
                     failed+=("{\"id\":$(s "$id"),\"error\":$(s "$OLD_HELPER")}")
                   else lasting+=("$id"); fi ;;
      pkg-cache|dnf-cache) cache+=(pkg-cache)
                   case "$PM" in dnf5|dnf) "$PM" clean all >/dev/null 2>&1 ;; esac ;;   # also the user's own dnf cache
      thumbnails)  find "$THUMBS" -type f -delete 2>/dev/null
                   # find's own exit status is not enough: a file it could not delete is still there
                   if [ -z "$(find "$THUMBS" -type f -print -quit 2>/dev/null)" ]; then done_+=("$(s thumbnails)")
                   else failed+=("{\"id\":\"thumbnails\",\"error\":\"some previews could not be removed\"}"); fi ;;
      trash)       if gio trash --empty; then done_+=("$(s trash)"); else failed+=("{\"id\":\"trash\",\"error\":\"gio trash --empty failed\"}"); fi ;;
      *)           failed+=("{\"id\":$(s "$id"),\"error\":\"unknown item\"}") ;;
    esac
  done
  if [ $(( ${#cache[@]} + ${#lasting[@]} )) -gt 0 ]; then
    # Root work only through the installed helper, whose dialog names the job; no "pkexec /bin/sh" fallback.
    if ! command -v pkexec >/dev/null; then
      for id in "${cache[@]}" "${lasting[@]}"; do failed+=("{\"id\":$(s "$id"),\"error\":\"pkexec is not installed (package pkexec or polkit)\"}"); done
    elif ! { [ -x "$HELPER" ] && [ "$(stat -c %u "$HELPER")" = 0 ]; }; then
      for id in "${cache[@]}" "${lasting[@]}"; do failed+=("{\"id\":$(s "$id"),\"error\":$(s "needs penjing's root helper: $INSTALL_CMD")}"); done
    else
      root_jobs
    fi
  fi
  echo "{\"cleaned\":[$(join "${done_[@]}")],\"failed\":[$(join "${failed[@]}")]}"
}

case "${1:-}" in
  clean) shift; if [ "${1:-}" = --dry-run ]; then dry_run; else clean "$@"; fi ;;
  *) echo "system-clean plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
