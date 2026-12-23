#!/usr/bin/env bash
# penjing plugin: GNOME Shell extensions, for setup snapshots only (contract: PLUGINS.md).
# A restore turns on an extension that is installed, and asks GNOME Shell to install one that is not
# (from extensions.gnome.org, in the Shell's own dialog, one per extension). GNOME updates them itself.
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
enabled() { gnome-extensions list --enabled 2>/dev/null; }
# GNOME Shell itself, not org.gnome.Shell.Extensions: that helper ends after a second or two, and the call with it, while
# the user still looks at the dialog (GNOME 51, 23.12.2026).
SHELL_AT=(--dest org.gnome.Shell --object-path /org/gnome/Shell)
shell_up() { gdbus introspect --session "${SHELL_AT[@]}" >/dev/null 2>&1; }

case "${1:-}" in
  snapshot)
    rows=()
    while read -r u; do [ -n "$u" ] && rows+=("$(s "$u")"); done < <(enabled)
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  restore)
    shift; dry=0; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
    on="$(enabled)"; all="$(gnome-extensions list 2>/dev/null)"
    install=(); have=(); skipped=(); ok=(); failed=()
    for u in "$@"; do
      if [[ ! "$u" =~ ^[A-Za-z0-9._@-]+$ || "$u" == -* ]]; then skipped+=("{\"id\":$(s "$u"),\"reason\":\"not an extension UUID\"}"); continue; fi
      if grep -qxF -- "$u" <<<"$on"; then have+=("$(s "$u")"); continue; fi
      if ! grep -qxF -- "$u" <<<"$all" && ! shell_up; then
        skipped+=("{\"id\":$(s "$u"),\"reason\":\"not installed, and GNOME Shell is not running to install it\"}"); continue
      fi
      install+=("$(s "$u")")
      [ $dry = 1 ] && continue
      why="not on afterwards"
      if grep -qxF -- "$u" <<<"$all"; then
        gnome-extensions enable "$u" >&2
      else
        # GNOME Shell's own dialog asks the user, then downloads from extensions.gnome.org and turns it on.
        echo "$u: GNOME asks in a dialog whether to install it" >&2
        said="$(gdbus call --session --timeout 600 "${SHELL_AT[@]}" --method org.gnome.Shell.Extensions.InstallRemoteExtension "$u" 2>&1)"
        echo "$said" >&2
        case "$said" in
          *successful*) ;;
          *cancelled*) why="you chose Cancel in GNOME's dialog" ;;
          *"Not Found"*) why="not on extensions.gnome.org, or not for this GNOME version" ;;
          *) why="GNOME Shell did not install it: $said" ;;
        esac
      fi
      if enabled | grep -qxF -- "$u"; then ok+=("$(s "$u")"); else failed+=("{\"id\":$(s "$u"),\"error\":$(s "$why")}"); fi
    done
    if [ $dry = 1 ]; then echo "{\"install\":[$(join "${install[@]}")],\"have\":[$(join "${have[@]}")],\"skipped\":[$(join "${skipped[@]}")]}"
    else echo "{\"installed\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}"; fi ;;
  *) echo "gnome-extensions plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
