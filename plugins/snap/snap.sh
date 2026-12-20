#!/usr/bin/env bash
# penjing plugin: Snap apps (contract: PLUGINS.md). `snap` prints aligned columns:
#   snap list:            Name  Version  Rev  Tracking  Publisher  Notes
#   snap refresh --list:  Name  Version  Rev  Size  Publisher  Notes   (or "All snaps up to date.")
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

installed() { LANG=C snap list 2>/dev/null | awk 'NR > 1 {print $1, $2}'; }
pending() { LANG=C snap refresh --list 2>/dev/null | awk 'NR > 1 && $1 != "All" {print $1, $2}'; }

case "${1:-}" in
  list)
    rows=()
    while read -r name ver; do
      [ -n "$name" ] && rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"version\":$(s "$ver")}")
    done < <(installed)
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  check)
    LANG=C snap refresh --list >/dev/null 2>&1 || { echo "snap refresh --list failed: is snapd running?" >&2; exit 1; }
    declare -A have=()
    while read -r name ver; do have[$name]="$ver"; done < <(installed)
    rows=()
    while read -r name new; do
      [ -n "$name" ] || continue
      h="${have[$name]:-}"; [ -n "$h" ] && h="$(s "$h")" || h=null
      rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"installed\":$h,\"available\":$(s "$new")}")
    done < <(pending)
    echo "{\"updates\":[$(join "${rows[@]}")]}" ;;
  update)
    shift
    # A list that cannot be read is no list: "nothing waiting" would then pass for success (review 20.12.2026).
    before_txt="$(pending)" || { echo "snap refresh --list failed: is snapd running?" >&2; exit 1; }
    mapfile -t before < <(awk '{print $1}' <<<"$before_txt")
    if [ $# -gt 0 ]; then want=("$@"); else want=("${before[@]}"); fi
    # In a pseudo-terminal: without one snap does not let polkit ask for the password ("access denied").
    out="$(python3 "$(cd "$(dirname "$0")/.." && pwd)/with_tty.py" snap refresh "$@" 2>&1)"; rc=$?
    printf '%s\n' "$out" >&2
    if after_txt="$(pending)"; then after_ok=1; else after_ok=0; fi
    mapfile -t after < <(awk '{print $1}' <<<"$after_txt")
    ok=(); failed=()
    for n in "${want[@]}"; do
      [ -n "$n" ] || continue
      if ! printf '%s\n' "${before[@]}" | grep -qxF -- "$n"; then failed+=("{\"id\":$(s "$n"),\"error\":\"no update is waiting for it\"}")
      elif [ "$after_ok" = 0 ]; then failed+=("{\"id\":$(s "$n"),\"error\":\"could not look again after the refresh; see the log\"}")
      elif printf '%s\n' "${after[@]}" | grep -qxF -- "$n"; then failed+=("{\"id\":$(s "$n"),\"error\":\"still waiting after the refresh; see the log\"}")
      else ok+=("$(s "$n")"); fi
    done
    [ "$rc" -eq 0 ] || [ ${#failed[@]} -gt 0 ] || failed+=("{\"id\":\"snap\",\"error\":$(s "snap refresh exited with $rc")}")
    echo "{\"updated\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}" ;;
  snapshot)
    # Apps only: bases, snapd and kernels come by themselves. Classic snaps need --classic again: NAME:classic.
    list="$(LANG=C snap list)" || { echo "snap list failed: is snapd running?" >&2; exit 1; }
    rows=()
    while read -r name notes; do
      [ -n "$name" ] || continue
      [[ ",$notes," =~ ,(base|core|snapd|gadget|kernel), ]] && continue
      [[ ",$notes," == *,classic,* ]] && rows+=("$(s "$name:classic")") || rows+=("$(s "$name")")
    done < <(awk 'NR > 1 {print $1, $NF}' <<<"$list")
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  restore)
    shift; dry=0; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
    install=(); present=(); skipped=(); ok=(); failed=()
    for id in "$@"; do
      name="${id%:classic}"; flag=(); [ "$name" != "$id" ] && flag=(--classic)
      if [[ ! "$name" =~ ^[a-z0-9][a-z0-9-]*$ ]]; then skipped+=("{\"id\":$(s "$id"),\"reason\":\"not a snap name\"}"); continue; fi
      if snap list "$name" >/dev/null 2>&1; then present+=("$(s "$id")"); continue; fi
      if ! LANG=C snap info "$name" >/dev/null 2>&1; then skipped+=("{\"id\":$(s "$id"),\"reason\":\"not found in the Snap Store (or snapd is not running)\"}"); continue; fi
      install+=("$(s "$id")")
      [ $dry = 1 ] && continue
      snap install "${flag[@]}" "$name" >&2   # snapd asks through polkit
      if snap list "$name" >/dev/null 2>&1; then ok+=("$(s "$id")"); else failed+=("{\"id\":$(s "$id"),\"error\":\"not installed after snap install; see the log\"}"); fi
    done
    if [ $dry = 1 ]; then echo "{\"install\":[$(join "${install[@]}")],\"have\":[$(join "${present[@]}")],\"skipped\":[$(join "${skipped[@]}")]}"
    else echo "{\"installed\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}"; fi ;;
  *) echo "snap plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
