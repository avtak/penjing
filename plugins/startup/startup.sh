#!/usr/bin/env bash
# penjing plugin: what starts when you log in (contract: PLUGINS.md, "Care plugins").
#   app:<file>.desktop   XDG autostart: ~/.config/autostart, and /etc/xdg/autostart entries meant to be seen
#   job:<unit>           systemd user services and timers the user made (~/.config/systemd/user) with an [Install]
# A system autostart entry is switched off by a user copy with Hidden=true (the XDG way); the system file is
# never touched. Switching it back on deletes that copy. The user's own entries are edited, and one that is a link is
# replaced by a real file: what the link points to is never written.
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
USER_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
IFS=: read -ra SYS_DIRS <<<"${XDG_CONFIG_DIRS:-/etc/xdg}"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
DESKTOP="${XDG_CURRENT_DESKTOP:-}"
MARK="X-Penjing-Override=true"

key() {  # file key: the value in the [Desktop Entry] group, unlocalised
  [ -f "${1:-}" ] || return 0   # no file: no value (awk would read stdin and wait)
  awk -v k="$2" -F= '/^\[/ {g = ($0 == "[Desktop Entry]")} g && $1 == k {sub(/^[^=]*=/, ""); print; exit}' "$1"
}
sys_file() { local d; for d in "${SYS_DIRS[@]}"; do [ -f "$d/autostart/$1" ] && { echo "$d/autostart/$1"; return; }; done; }
listed_for_desktop() {  # OnlyShowIn / NotShowIn against XDG_CURRENT_DESKTOP (GNOME, KDE, ...)
  local only not d; only="$(key "$1" OnlyShowIn)"; not="$(key "$1" NotShowIn)"
  if [ -n "$only" ]; then
    for d in ${DESKTOP//:/ }; do [[ ";$only;" == *";$d;"* ]] && return 0; done; return 1
  fi
  for d in ${DESKTOP//:/ }; do [[ ";$not;" == *";$d;"* ]] && return 1; done; return 0
}
enabled_entry() { [ "$(key "$1" Hidden)" != true ] && [ "$(key "$1" X-GNOME-Autostart-enabled)" != false ]; }

apps() {  # one line per app: file<TAB>effective path
  local names=() f n
  for f in "$USER_DIR"/*.desktop; do [ -f "$f" ] && names+=("$(basename "$f")"); done
  for d in "${SYS_DIRS[@]}"; do for f in "$d"/autostart/*.desktop; do [ -f "$f" ] && names+=("$(basename "$f")"); done; done
  printf '%s\n' "${names[@]}" | sort -u | while read -r n; do
    [ -n "$n" ] || continue
    local sys; sys="$(sys_file "$n")"
    # GNOME's own parts (keyring, screen reader, ...) are NoDisplay: not the user's to switch off here.
    if [ -n "$sys" ]; then
      [ "$(key "$sys" NoDisplay)" = true ] && continue
      listed_for_desktop "$sys" || continue
      local try; try="$(key "$sys" TryExec)"; [ -z "$try" ] || command -v "$try" >/dev/null || continue
    fi
    if [ -f "$USER_DIR/$n" ]; then
      [ -z "$sys" ] && { [ "$(key "$USER_DIR/$n" NoDisplay)" = true ] && continue; listed_for_desktop "$USER_DIR/$n" || continue; }
      printf '%s\t%s\n' "$n" "$USER_DIR/$n"
    else
      printf '%s\t%s\n' "$n" "$sys"
    fi
  done
}

jobs() {  # user-made units that can be enabled: unit name
  local f
  for f in "$UNIT_DIR"/*.service "$UNIT_DIR"/*.timer; do
    [ -f "$f" ] && grep -q '^\[Install\]' "$f" && basename "$f"
  done
  return 0   # the last file's test failing is no error: under pipefail `jobs | grep` would refuse every job (review 20.12.2026)
}

status() {
  local rows=() n path v name ex
  while IFS=$'\t' read -r n path; do
    [ -n "$n" ] || continue
    enabled_entry "$path" && v=true || v=false
    # Our own override says only "off"; name and command come from the system entry under it.
    info="$path"; grep -qx "$MARK" "$path" 2>/dev/null && info="$(sys_file "$n")"
    name="$(key "$info" Name)"; ex="$(key "$info" Exec)"
    rows+=("{\"id\":$(s "app:$n"),\"name\":$(s "${name:-$n}"),\"value\":$v,\"note\":$(s "Command: ${ex%% *}")}")
  done < <(apps)
  while read -r n; do
    [ -n "$n" ] || continue
    [ "$(systemctl --user is-enabled "$n" 2>/dev/null)" = enabled ] && v=true || v=false
    name="$(systemctl --user show -p Description --value "$n" 2>/dev/null)"
    # Off is `systemctl --user disable --now`: it stops at once, not only at the next login (review 16.11.2026).
    case "$n" in *.timer) kind="Background job on a timer. Off also stops it now" ;; *) kind="Background service. Off also stops it now" ;; esac
    rows+=("{\"id\":$(s "job:$n"),\"name\":$(s "${name:-$n}"),\"value\":$v,\"note\":$(s "$kind ($n)")}")
  done < <(jobs)
  local note="Nothing starts at login apart from the desktop itself."
  echo "{\"group\":\"Apps at startup\",\"description\":\"What starts when you log in. Off keeps it installed: an app no longer opens at login, and a background job stops now and does not start again until you switch it back on.\",\"settings\":[$(join "${rows[@]}")]$([ ${#rows[@]} -eq 0 ] && echo ",\"note\":$(s "$note")")}"
}

# An entry in ~/.config/autostart may be a link to the app's launcher (~/.local/share/applications) or to any other
# file. Writing through it would change that file: Hidden=true in a launcher hides the app from the menu. So a new
# version is written beside it and renamed over the entry, which replaces the link itself and never its target.
replace() {  # path: stdin becomes the file at path, a real file even where path was a link (dangling or not)
  local tmp; tmp="$(mktemp "$(dirname "$1")/.penjing-XXXXXX")" || return 1
  if cat > "$tmp" && chmod 644 "$tmp" && mv -fT -- "$tmp" "$1"; then return 0; fi
  rm -f -- "$tmp"; return 1
}

entry_switch() {  # file on|off: rewrite Hidden and X-GNOME-Autostart-enabled in [Desktop Entry] only
  local text
  text="$(awk -v off="$2" '
    /^\[/ { g = ($0 == "[Desktop Entry]"); print; if (g && off == "off") { print "Hidden=true"; print "X-GNOME-Autostart-enabled=false" }; next }
    g && (/^Hidden=/ || /^X-GNOME-Autostart-enabled=/) { next }
    { print }' "$1")" || return 1
  printf '%s\n' "$text" | replace "$1"
}

set_app() {  # file on|off
  local n="$1" on="$2" u="$USER_DIR/$1" sys; sys="$(sys_file "$n")"
  [ -f "$u" ] || [ -n "$sys" ] || { echo "startup: no autostart entry $n" >&2; exit 1; }
  mkdir -p "$USER_DIR"
  if [ "$on" = on ]; then
    if [ -f "$u" ] && grep -qx "$MARK" "$u"; then rm -f "$u"     # our override: the system entry applies again
    elif [ -f "$u" ]; then entry_switch "$u" on
    fi
  else
    if [ -f "$u" ]; then
      entry_switch "$u" off
    else
      printf '[Desktop Entry]\nType=Application\nName=%s\nHidden=true\nX-GNOME-Autostart-enabled=false\n%s\n' "$(key "$sys" Name)" "$MARK" | replace "$u"
    fi
  fi
}

case "${1:-}" in
  status) status ;;
  set)
    id="${2:-}"; case "${3:-}" in true|on|yes) on=on ;; false|off|no) on=off ;; *) echo "startup: say on or off" >&2; exit 2 ;; esac
    case "$id" in
      app:*.desktop) n="${id#app:}"; [[ "$n" != */* ]] || { echo "startup: no folders in a name" >&2; exit 2; }; apps | cut -f1 | grep -qxF "$n" || { echo "startup: $n is not in the list" >&2; exit 1; }
                     set_app "$n" "$on"
                     path="$(apps | awk -F'\t' -v n="$n" '$1 == n {print $2}')"
                     if enabled_entry "$path"; then now=on; else now=off; fi
                     label="$(key "$(sys_file "$n")" Name)"; [ -n "$label" ] || label="$(key "$USER_DIR/$n" Name)" ;;
      job:*) n="${id#job:}"; jobs | grep -qxF "$n" || { echo "startup: $n is not a job of yours" >&2; exit 1; }
             # A unit that does not start (or stop) is a failure, not "running again" (review 20.12.2026).
             if [ "$on" = on ]; then systemctl --user enable --now "$n" >&2 || { echo "startup: $n did not start; see the log" >&2; exit 1; }
             else systemctl --user disable --now "$n" >&2 || { echo "startup: $n did not stop; see the log" >&2; exit 1; }; fi
             [ "$(systemctl --user is-enabled "$n" 2>/dev/null)" = enabled ] && now=on || now=off
             label="$(systemctl --user show -p Description --value "$n" 2>/dev/null)" ;;
      *) echo "startup: settings are app:<file>.desktop or job:<unit>" >&2; exit 2 ;;
    esac
    [ "$now" = "$on" ] || { echo "startup: $id still reads $now" >&2; exit 1; }
    if [ "$on" = on ]; then msg="starts at login again."; [[ "$id" == job:* ]] && msg="is running again and starts at login."
    else msg="will not start at login."; [[ "$id" == job:* ]] && msg="is stopped and will not start at login."; fi
    echo "{\"ok\":true,\"notes\":[$(s "${label:-${id#*:}} $msg")]}" ;;
  *) echo "startup plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
