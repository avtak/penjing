#!/usr/bin/env bash
# penjing plugin: device firmware through fwupd (contract: PLUGINS.md). fwupd asks through polkit itself.
set -uo pipefail

case "${1:-}" in
  list)
    fwupdmgr get-devices --json 2>/dev/null \
      | jq -c '{items: [.Devices[] | select(.Version != null)
                | {id: .DeviceId, name: .Name, version: .Version}]}' ;;
  check)
    fwupdmgr refresh >/dev/null 2>&1; rc=$?   # 2: already up to date
    errors='[]'; [ "$rc" = 0 ] || [ "$rc" = 2 ] || errors='[{"id":"lvfs","name":"firmware","error":"the list of new firmware could not be refreshed"}]'
    out="$(fwupdmgr get-updates --json 2>/dev/null)"
    jq -c --argjson errors "$errors" '{errors: $errors, updates: [(.Devices // [])[] | select((.Releases // []) | length > 0)
            | {id: .DeviceId, name: .Name, installed: .Version, available: .Releases[0].Version}]}' <<<"$out" ;;
  update)
    shift
    # Firmware may need a reboot, and a failed flash on battery can brick a device. A laptop can have two ways to be
    # charged, its own plug and USB-C: one that is empty is no reason to refuse when the other gives power (review
    # 20.12.2026). Only an empty mains plug says "on battery": a desktop's USB-C ports are listed too, always empty.
    unplugged=0; on_power=0
    for ps in "${PENJING_POWER_DIR:-/sys/class/power_supply}"/*; do   # the variable is for the tests
      online="$(cat "$ps/online" 2>/dev/null)"
      case "$(cat "$ps/type" 2>/dev/null)" in
        Mains) if [ "$online" = 1 ]; then on_power=1; else unplugged=1; fi ;;
        USB*) [ "$online" = 1 ] && on_power=1 ;;
      esac
    done
    if [ "$unplugged" = 1 ] && [ "$on_power" = 0 ]; then
      echo "On battery. Plug in the charger first." >&2; exit 1
    fi
    # Firmware always needs the password (polkit auth_admin_keep), and fwupdmgr lets polkit ask only in a
    # terminal: run it in a pseudo-terminal (plugins/with_tty.py), as snap refresh.
    TTY="$(cd "$(dirname "$0")/.." && pwd)/with_tty.py"
    if [ $# -eq 0 ]; then python3 "$TTY" fwupdmgr update -y --no-reboot-check >&2 || exit 1
    else for d in "$@"; do python3 "$TTY" fwupdmgr update -y --no-reboot-check "$d" >&2 || exit 1; done; fi
    echo '{"updated":[],"failed":[],"notes":["Firmware updated. Some devices finish the update on the next reboot."]}' ;;
  *) echo "fwupd plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
