#!/usr/bin/env bash
# penjing plugin: device firmware through fwupd (contract: PLUGINS.md). fwupd asks through polkit itself.
set -uo pipefail

case "${1:-}" in
  list)
    fwupdmgr get-devices --json 2>/dev/null \
      | jq -c '{items: [.Devices[] | select(.Version != null)
                | {id: .DeviceId, name: .Name, version: .Version}]}' ;;
  check)
    fwupdmgr refresh >/dev/null 2>&1 || true   # "already up to date" exits non-zero; harmless
    out="$(fwupdmgr get-updates --json 2>/dev/null)"
    jq -c '{updates: [(.Devices // [])[] | select((.Releases // []) | length > 0)
            | {id: .DeviceId, name: .Name, installed: .Version, available: .Releases[0].Version}]}' <<<"$out" ;;
  update)
    shift
    # Firmware may need a reboot, and a failed flash on battery can brick a device.
    for ps in /sys/class/power_supply/*; do
      if [ "$(cat "$ps/type" 2>/dev/null)" = Mains ] && [ "$(cat "$ps/online" 2>/dev/null)" = 0 ]; then
        echo "On battery. Plug in the charger first." >&2; exit 1
      fi
    done
    # Firmware always needs the password (polkit auth_admin_keep), and fwupdmgr lets polkit ask only in a
    # terminal: run it in a pseudo-terminal (plugins/with_tty.py), as snap refresh.
    TTY="$(cd "$(dirname "$0")/.." && pwd)/with_tty.py"
    if [ $# -eq 0 ]; then python3 "$TTY" fwupdmgr update -y --no-reboot-check >&2 || exit 1
    else for d in "$@"; do python3 "$TTY" fwupdmgr update -y --no-reboot-check "$d" >&2 || exit 1; done; fi
    echo '{"updated":[],"failed":[],"notes":["Firmware updated. Some devices finish the update on the next reboot."]}' ;;
  *) echo "fwupd plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
