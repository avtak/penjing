#!/usr/bin/env bash
# penjing plugin: which root jobs ask for the password (contract: PLUGINS.md, "Care plugins").
# The jobs run through the root helper (helper/penjing-root); a polkit rule it writes lifts the password
# for the chosen ones. The state is read back from polkit itself (pkcheck), not from a file of ours.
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
SRC="$(cd "$(dirname "$0")/../.." && pwd)"
ASK="Ask every time"; FREE="No password"
JOBS=(battery-limit clean)   # the helper's jobs; one switch covers them all
# pkcheck exit 0: allowed without a password; 2: would ask.
free() { pkcheck --action-id "org.penjing.$1" --process $$ >/dev/null 2>&1; }
all_free() { local j; for j in "${JOBS[@]}"; do free "$j" || return 1; done; }
installed() { [ -x "$HELPER" ] && [ "$(stat -c %u "$HELPER")" = 0 ] && pkaction --action-id org.penjing.clean >/dev/null 2>&1; }

case "${1:-}" in
  status)
    if ! installed; then
      echo "{\"settings\":[],\"note\":$(s "Every root job asks for the password. To choose otherwise, run once in a terminal: sudo $SRC/helper/install.sh")}"; exit 0
    fi
    all_free && v="$FREE" || v="$ASK"
    echo "{\"settings\":[{\"id\":\"password\",\"name\":\"Password for root jobs\",\"value\":$(s "$v"),\"options\":[$(s "$ASK"),$(s "$FREE")],\"note\":$(s "Battery limit and the package cache only. Removing packages, old kernels, logs or crash dumps, and installing software, still ask.")}]}" ;;
  set)
    [ "${2:-}" = password ] || { echo "passwords: the only setting is password" >&2; exit 2; }
    case "${3:-}" in "$ASK"|ask) want=ask ;; "$FREE"|no) want=yes ;; *) echo "passwords: say '$ASK' or '$FREE'" >&2; exit 2 ;; esac
    installed || { echo "passwords: the helper is not installed (sudo $SRC/helper/install.sh)" >&2; exit 1; }
    pkexec "$HELPER" set-policy "${JOBS[@]/%/=$want}" >&2 || { echo "passwords: not changed (password dialog closed or refused)" >&2; exit 1; }
    # polkitd reloads its rules when the file changes; give it a moment before checking.
    for _ in 1 2 3 4 5 6 7 8 9 10; do
      if all_free; then [ "$want" = yes ] && break; else [ "$want" = ask ] && break; fi
      sleep 0.3
    done
    if all_free; then now=yes; else now=ask; fi
    [ "$now" = "$want" ] || { echo "passwords: polkit does not show the change yet" >&2; exit 1; }
    [ "$want" = yes ] && msg="Battery limit and the package cache run without the password now." || msg="Battery limit and the package cache ask for the password again."
    echo "{\"ok\":true,\"notes\":[$(s "$msg")]}" ;;
  *) echo "passwords plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
