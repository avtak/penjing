#!/usr/bin/env bash
# penjing plugin: the power mode, the same switch as GNOME's power-mode menu (contract: PLUGINS.md).
# Talks to the power-profiles D-Bus service, which power-profiles-daemon and tuned-ppd both provide.
# The active user may switch it without a password.
set -uo pipefail
BUS=org.freedesktop.UPower.PowerProfiles; OBJ=/org/freedesktop/UPower/PowerProfiles
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
active() { busctl get-property "$BUS" "$OBJ" "$BUS" ActiveProfile 2>/dev/null | sed 's/^s "\(.*\)"$/\1/'; }
profiles() { busctl --json=short get-property "$BUS" "$OBJ" "$BUS" Profiles 2>/dev/null | grep -o '"Profile":{"type":"s","data":"[^"]*"' | sed 's/.*"data":"//; s/"$//'; }

case "${1:-}" in
  status)
    cur="$(active)"
    if [ -z "$cur" ]; then
      echo '{"settings":[],"note":"No power-profiles service runs here (power-profiles-daemon or tuned-ppd)."}'; exit 0
    fi
    opts=(); while read -r p; do [ -n "$p" ] && opts+=("$(s "$p")"); done < <(profiles)
    IFS=,; echo "{\"settings\":[{\"id\":\"profile\",\"name\":\"Power mode\",\"value\":$(s "$cur"),\"options\":[${opts[*]}],\"note\":\"Power saver: longer battery. Performance: faster, louder, warmer.\"}]}" ;;
  set)
    [ "${2:-}" = profile ] || { echo "power: the only setting is profile" >&2; exit 2; }
    want="${3:-}"
    profiles | grep -qxF "$want" || { echo "power: unknown mode '$want' (modes: $(profiles | tr '\n' ' '))" >&2; exit 1; }
    busctl set-property "$BUS" "$OBJ" "$BUS" ActiveProfile s "$want" >&2 || exit 1
    [ "$(active)" = "$want" ] || { echo "power: the service did not switch to $want" >&2; exit 1; }
    echo "{\"ok\":true,\"notes\":[$(s "Power mode: $want.")]}" ;;
  *) echo "power plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
