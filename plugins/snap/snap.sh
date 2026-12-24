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

installed() { LC_ALL=C snap list 2>/dev/null | awk 'NR > 1 {print $1, $2}'; }
pending() { LC_ALL=C snap refresh --list 2>/dev/null | awk 'NR > 1 && $1 != "All" {print $1, $2}'; }

case "${1:-}" in
  list)
    rows=()
    while read -r name ver; do
      [ -n "$name" ] && rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"version\":$(s "$ver")}")
    done < <(installed)
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  check)
    LC_ALL=C snap refresh --list >/dev/null 2>&1 || { echo "snap refresh --list failed: is snapd running?" >&2; exit 1; }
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
    list="$(LC_ALL=C snap list)" || { echo "snap list failed: is snapd running?" >&2; exit 1; }
    rows=()
    while read -r name notes; do
      [ -n "$name" ] || continue
      [[ ",$notes," =~ ,(base|core|snapd|gadget|kernel), ]] && continue
      [[ ",$notes," == *,classic,* ]] && rows+=("$(s "$name:classic")") || rows+=("$(s "$name")")
    done < <(awk 'NR > 1 {print $1, $NF}' <<<"$list")
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  restore)
    # In a pseudo-terminal, as the update: without one snap does not let polkit ask for the password. A terminal also
    # gets progress lines and colours, which are taken out again.
    tty="$(cd "$(dirname "$0")/.." && pwd)/with_tty.py"
    # put_in "IDS" ARGS...: installs in one go; what is not there afterwards failed, with snap's own reason.
    put_in() {
      local ids="$1" said why id; shift
      said="$(LC_ALL=C python3 "$tty" snap install "$@" 2>&1 | sed -E $'s/\x1b\\[[0-9;?]*[A-Za-z]//g' | tr '\r' '\n' | awk 'NF')"
      grep -E ' installed$|^(error|warning|WARNING): |^ ' <<<"$said" >&2
      why="$(sed -n '/^error: /,$p' <<<"$said" | sed 's/^error: //' | tr -s ' \n' ' ' | sed 's/ $//')"
      # One snap that cannot be installed stops the others of the same command: then each one alone. Not when it was
      # the password or snapd itself, which would be asked for again and again.
      if [ "$ids" != "${ids%% *}" ] && [ -n "$why" ] && ! grep -qi 'access denied\|authenticat\|not authorized\|cancel\|cannot communicate\|unable to contact' <<<"$why"; then
        for id in $ids; do
          if snap list "$id" >/dev/null 2>&1; then ok+=("$(s "$id")"); else put_in "$id" "$id"; fi
        done
        return
      fi
      for id in $ids; do
        if snap list "${id%:classic}" >/dev/null 2>&1; then ok+=("$(s "$id")")
        else failed+=("{\"id\":$(s "$id"),\"error\":$(s "${why:-not installed after snap install; see the log}")}"); fi
      done
    }
    shift; dry=0; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
    install=(); present=(); skipped=(); ok=(); failed=(); strict=()
    # Fedora and openSUSE have no /snap, and a classic snap runs only from there.
    root="${PENJING_SNAP_ROOT:-}"
    no_link=0; [ ! -e "$root/snap" ] && [ -d "$root/var/lib/snapd/snap" ] && no_link=1
    for id in "$@"; do
      name="${id%:classic}"
      if [[ ! "$name" =~ ^[a-z0-9][a-z0-9-]*$ ]]; then skipped+=("{\"id\":$(s "$id"),\"reason\":\"not a snap name\"}"); continue; fi
      if snap list "$name" >/dev/null 2>&1; then present+=("$(s "$id")"); continue; fi
      if ! LC_ALL=C snap info "$name" >/dev/null 2>&1; then skipped+=("{\"id\":$(s "$id"),\"reason\":\"not found in the Snap Store (or snapd is not running)\"}"); continue; fi
      if [ "$name" != "$id" ] && [ $no_link = 1 ]; then
        skipped+=("{\"id\":$(s "$id"),\"reason\":\"a classic snap needs the folder /snap; make it with: sudo ln -s /var/lib/snapd/snap /snap, then restore again\"}"); continue
      fi
      install+=("$(s "$id")")
      [ $dry = 1 ] && continue
      # snapd asks through polkit, once per command: the others go together after the loop.
      if [ "$name" != "$id" ]; then put_in "$id" --classic "$name"; else strict+=("$name"); fi
    done
    [ ${#strict[@]} -eq 0 ] || put_in "${strict[*]}" "${strict[@]}"
    if [ $dry = 1 ]; then echo "{\"install\":[$(join "${install[@]}")],\"have\":[$(join "${present[@]}")],\"skipped\":[$(join "${skipped[@]}")]}"
    else echo "{\"installed\":[$(join "${ok[@]}")],\"have\":[$(join "${present[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}"; fi ;;
  *) echo "snap plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
