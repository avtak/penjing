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

# UPower's own charge limit (GNOME Settings > Power > "Preserve Battery Health", UPower 1.90 and newer): "true",
# "false", or "" where UPower has none. When it is on, it owns the limit (80% on most laptops) and sets it again
# when UPower starts: Penjing shows it and does not fight it.
upower() {   # property name -> its value, or nothing
  busctl --system get-property org.freedesktop.UPower "/org/freedesktop/UPower/devices/battery_$(basename "$BAT")" \
    org.freedesktop.UPower.Device "$1" 2>/dev/null | awk '{print $2}'
}

# Every other tool that sets the charge limit, as JSON objects {"title", "detail"}, one per line. Two tools that
# both set it take turns: the limit is whichever wrote last (a test laptop, 19.11.2026: GNOME at 80, Penjing at
# 60). The first systemd unit that writes the limit is the one Penjing's helper keeps up to date, so it is not one.
others() {
  local f n managed
  managed=$(grep -l charge_control_end_threshold /etc/systemd/system/*.service 2>/dev/null | head -n1)
  for f in /etc/systemd/system/*.service; do
    [ -f "$f" ] && [ "$f" != "$managed" ] && grep -q charge_control_end_threshold "$f" 2>/dev/null || continue
    echo "{\"title\":$(s "Another start-up service sets the limit"),\"detail\":$(s "$f writes the charge limit at every start, after Penjing's. Remove it (sudo systemctl disable --now $(basename "$f")), or set the limit only there.")}"
  done
  for f in /etc/udev/rules.d/*.rules; do
    grep -q charge_control_end_threshold "$f" 2>/dev/null || continue
    echo "{\"title\":$(s "A udev rule sets the limit"),\"detail\":$(s "$f writes the charge limit whenever the battery appears, so it can replace Penjing's. Keep one of the two.")}"
  done
  if systemctl is-enabled --quiet tlp.service 2>/dev/null \
     && grep -qsE '^[[:space:]]*STOP_CHARGE_THRESH_' /etc/tlp.conf /etc/tlp.d/*.conf; then
    echo "{\"title\":$(s "TLP sets the limit too"),\"detail\":$(s "TLP's settings (STOP_CHARGE_THRESH in /etc/tlp.conf or /etc/tlp.d) set the charge limit at every start and on every charger change, so Penjing's does not last. Choose one: remove those lines from TLP's settings, or set the limit only in TLP.")}"
  fi
  if systemctl is-active --quiet asusd.service 2>/dev/null; then
    n=$(grep -soE 'charge_control_end_threshold: *[0-9]+' /etc/asusd/asusd.ron | grep -oE '[0-9]+$')
    echo "{\"title\":$(s "asusctl sets the limit too"),\"detail\":$(s "asusd keeps its own charge limit${n:+ ($n%)} and sets it again at every start. Choose one: set the limit with asusctl (asusctl -c NUMBER), or stop asusd from managing it.")}"
  fi
  if grep -qsiE '^[[:space:]]*enable_thresholds[[:space:]]*=[[:space:]]*true' /etc/auto-cpufreq.conf; then
    echo "{\"title\":$(s "auto-cpufreq sets the limit too"),\"detail\":$(s "/etc/auto-cpufreq.conf has enable_thresholds = true, so auto-cpufreq sets the charge limit itself. Choose one of the two.")}"
  fi
  # The boot unit and the limit now disagree: something else wrote it since the last start.
  if [ -n "$managed" ]; then
    n=$(grep -oE 'echo +[0-9]+ *> *[^ ;"'"'"'|&]*/charge_control_end_threshold' "$managed" | grep -oE '[0-9]+' | head -n1)
    if [ -n "$n" ] && [ "$n" != "$(cat "$BAT/charge_control_end_threshold")" ] && [ "$(upower ChargeThresholdEnabled)" != true ]; then
      echo "{\"title\":$(s "The limit changed since the last start"),\"detail\":$(s "Charging stops at $(cat "$BAT/charge_control_end_threshold")% now, but $(basename "$managed") sets $n% at the next start. Another tool wrote the limit in between; apply the limit here again to make them agree.")}"
    fi
  fi
}

case "${1:-}" in
  status)
    if [ -z "$BAT" ]; then
      echo '{"settings":[],"note":"This laptop does not let Linux set a charge limit."}'; exit 0
    fi
    cur="$(cat "$BAT/charge_control_end_threshold")"
    note="Charging stops here. 60 to 80 keeps the battery healthy longer; 100 for a long day away from a socket."
    locked=""
    case "$(upower ChargeThresholdEnabled)" in
      true) locked="Your system's battery setting keeps the battery healthy now: charging stops at $cur% (GNOME: Settings > Power > Battery Charging, Preserve Battery Health). To choose your own limit, set it to Maximize Charge there first; Penjing then keeps the limit you choose." ;;
      false) note="$note Your system's own battery setting is off (GNOME: Settings > Power, Maximize Charge), so this limit is the one that counts. Turning that setting on replaces it." ;;
    esac
    [[ ${XDG_CURRENT_DESKTOP:-} == *KDE* ]] && note="$note KDE's System Settings > Power Management can set a charge limit too: use one of the two."
    warnings=$(others | paste -sd, -)
    echo "{\"settings\":[{\"id\":\"charge-limit\",\"name\":\"Battery charge limit\",\"value\":$cur,\"unit\":\"%\",\"min\":20,\"max\":100,\"step\":5,\"note\":$(s "$note"),\"locked\":$(s "$locked")}],\"warnings\":[${warnings}]}" ;;
  set)
    [ "${2:-}" = charge-limit ] || { echo "battery: the only setting is charge-limit" >&2; exit 2; }
    n="${3:-}"
    [[ "$n" =~ ^[0-9]+$ ]] && [ "$n" -ge 20 ] && [ "$n" -le 100 ] || { echo "battery: give a whole number from 20 to 100" >&2; exit 1; }
    [ -n "$BAT" ] || { echo "battery: no charge limit control on this laptop" >&2; exit 1; }
    # Never fight the system's own setting: while it is on, it would set its limit again anyway.
    [ "$(upower ChargeThresholdEnabled)" = true ] && { echo "battery: your system's Preserve Battery Health setting is on and sets the limit itself. Turn it off first (GNOME: Settings > Power > Battery Charging, Maximize Charge)." >&2; exit 1; }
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
