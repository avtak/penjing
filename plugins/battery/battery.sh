#!/usr/bin/env bash
# penjing plugin: stop charging at a set level, which keeps a laptop battery healthy longer (contract: PLUGINS.md).
# The kernel's charge_control_end_threshold; the root helper writes it (helper/penjing-root), and a systemd
# unit sets it again at every boot. A unit that already does this (such as an asus-battery-threshold service) is
# updated instead of a second one being added.
set -uo pipefail
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
HELPER=/usr/local/libexec/penjing-root
BAT=""; for b in /sys/class/power_supply/BAT*; do [ -f "$b/charge_control_end_threshold" ] && { BAT="$b"; break; }; done

case "${1:-}" in
  status)
    if [ -z "$BAT" ]; then
      echo '{"settings":[],"note":"This laptop does not let Linux set a charge limit."}'; exit 0
    fi
    cur="$(cat "$BAT/charge_control_end_threshold")"
    echo "{\"settings\":[{\"id\":\"charge-limit\",\"name\":\"Battery charge limit\",\"value\":$cur,\"unit\":\"%\",\"min\":20,\"max\":100,\"step\":5,\"note\":\"Charging stops here. 60 to 80 keeps the battery healthy longer; 100 for a long day away from a socket.\"}]}" ;;
  set)
    [ "${2:-}" = charge-limit ] || { echo "battery: the only setting is charge-limit" >&2; exit 2; }
    n="${3:-}"
    [[ "$n" =~ ^[0-9]+$ ]] && [ "$n" -ge 20 ] && [ "$n" -le 100 ] || { echo "battery: give a whole number from 20 to 100" >&2; exit 1; }
    [ -n "$BAT" ] || { echo "battery: no charge limit control on this laptop" >&2; exit 1; }
    # Root work goes only through the installed helper, whose polkit dialog names the job. No generic
    # "pkexec /bin/sh" fallback: a dialog that says only "run /bin/sh" teaches people to approve anything,
    # and any program could show the same one (safety review, 16.11.2026).
    if ! { [ -x "$HELPER" ] && [ "$(stat -c %u "$HELPER")" = 0 ]; }; then
      echo "battery: install penjing's root helper first: sudo $(cd "$(dirname "$0")/../.." && pwd)/helper/install.sh" >&2; exit 1
    fi
    run=(pkexec "$HELPER" battery-limit "$n")
    # Exit 3: set now, but a boot unit penjing could not edit still sets the old limit (see the helper).
    "${run[@]}" >&2; rc=$?
    [ "$rc" = 0 ] || [ "$rc" = 3 ] || { echo "battery: not changed (password dialog closed or refused)" >&2; exit 1; }
    now="$(cat "$BAT/charge_control_end_threshold")"
    [ "$now" = "$n" ] || { echo "battery: the limit reads $now, not $n" >&2; exit 1; }
    if [ "$rc" = 3 ]; then
      echo "{\"ok\":true,\"notes\":[$(s "Charging stops at $n% now, but not after a reboot: a boot unit in /etc/systemd/system sets the limit in a way penjing cannot change. Edit it by hand.")]}"
    else
      echo "{\"ok\":true,\"notes\":[$(s "Charging stops at $n% now and after every reboot.")]}"
    fi ;;
  *) echo "battery plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
