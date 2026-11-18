#!/usr/bin/env bash
# penjing plugin: command-line tools with their own updater (contract: PLUGINS.md).
# Each row: command, label, its own update subcommand (checks and installs in one step).
set -uo pipefail
TOOLS=("claude|Claude Code|update" "agy|Antigravity CLI|update" "bun|Bun|upgrade")
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
join() { local IFS=,; echo "$*"; }
ver() { "$1" --version 2>/dev/null | head -n1 | awk '{print $1}'; }

case "${1:-}" in
  list)
    rows=()
    for t in "${TOOLS[@]}"; do
      cmd="${t%%|*}"; rest="${t#*|}"; label="${rest%%|*}"; sub="${rest#*|}"
      command -v "$cmd" >/dev/null || continue
      rows+=("{\"id\":$(s "$cmd"),\"name\":$(s "$label"),\"version\":$(s "$(ver "$cmd")"),\"covers\":[$(s "$(command -v "$cmd")")]}")
    done
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  update)
    shift
    done_=(); failed=(); notes=()
    for t in "${TOOLS[@]}"; do
      cmd="${t%%|*}"; rest="${t#*|}"; label="${rest%%|*}"; sub="${rest#*|}"
      [ $# -gt 0 ] && [[ " $* " != *" $cmd "* ]] && continue
      command -v "$cmd" >/dev/null || continue
      before="$(ver "$cmd")"
      if "$cmd" "$sub" </dev/null >&2; then
        after="$(ver "$cmd")"
        if [ "$before" != "$after" ]; then
          done_+=("{\"id\":$(s "$cmd"),\"from\":$(s "$before"),\"to\":$(s "$after")}")
          notes+=("$(s "$label: $before -> $after. Restart it if it is open.")")
        fi
      else
        failed+=("{\"id\":$(s "$cmd"),\"error\":$(s "$cmd $sub failed")}")
      fi
    done
    echo "{\"updated\":[$(join "${done_[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[$(join "${notes[@]}")]}" ;;
  *) echo "self-update plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
