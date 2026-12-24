#!/usr/bin/env bash
# penjing plugin: Flatpak apps, system and user installs (contract: PLUGINS.md).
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

case "${1:-}" in
  list)
    rows=()
    # A list that cannot be read is an error, not a system with no apps.
    here="$(flatpak list --app --columns=application,name,version)" || { echo "flatpak could not list what is installed" >&2; exit 1; }
    while IFS=$'\t' read -r id name ver; do
      [ -n "$id" ] && rows+=("{\"id\":$(s "$id"),\"name\":$(s "$name"),\"version\":$(s "$ver")}")
    done <<<"$here"
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  check)
    # Keyed by app and branch: two branches of one runtime (25.08 and 26.08) are installed side by side, and
    # keyed by app alone the 26.08 version stood next to the 25.08 update, like a downgrade (16.11.2026).
    declare -A have=() count=()
    # A list that cannot be read is an error, not a system with nothing installed.
    here="$(flatpak list --columns=application,branch,version)" || { echo "flatpak could not list what is installed" >&2; exit 1; }
    while IFS=$'\t' read -r id br ver; do
      [ -n "$id" ] || continue
      # A runtime has no version, only its branch: "installed" must not hinge on the version (it said "not
      # installed" for GNOME Platform 51, which three apps use; 18.11.2026).
      have["$id//$br"]="${ver:-$br}"; count[$id]=$(( ${count[$id]:-0} + 1 ))
    done <<<"$here"
    # Nothing installed, nothing to ask about. A fresh Fedora has its own Flatpak remote and no app, and asking that
    # one took over a minute (KDE VM, 22.12.2026).
    [ ${#have[@]} -gt 0 ] || { echo '{"updates":[],"errors":[]}'; exit 0; }
    rows=(); errors=""; log="$(mktemp)"
    waiting="$(flatpak remote-ls --updates --columns=application,name,branch,version 2>"$log")" \
      || errors="{\"id\":\"flatpak\",\"name\":\"Flatpak\",\"error\":$(s "$(tail -n1 "$log" | cut -c1-200)")}"
    cat "$log" >&2; rm -f "$log"
    while IFS=$'\t' read -r id name br ver; do
      [ -n "$id" ] || continue
      inst="${have[$id//$br]:-}"
      want="${ver:-new build}"
      [ -n "$ver" ] && [ "$ver" = "$inst" ] && want="$ver, new build"
      [ -n "$inst" ] && inst="$(s "$inst")" || inst=null
      # The branch in the name only when more than one is installed; in the id always (flatpak update NAME//BRANCH).
      label="$name"; [ "${count[$id]:-0}" -gt 1 ] && label="$name ($br)"
      rows+=("{\"id\":$(s "$id//$br"),\"name\":$(s "$label"),\"installed\":$inst,\"available\":$(s "$want")}")
    done <<<"$waiting"
    echo "{\"updates\":[$(join "${rows[@]}")],\"errors\":[$errors]}" ;;
  update)
    shift
    # -y answers flatpak's questions; no --noninteractive, which would also forbid polkit's password dialog
    # where a system asks for one (pkcon -y did that to Ubuntu updates, 17.11.2026).
    flatpak update -y "$@" </dev/null >&2 || exit 1
    echo '{"updated":[],"failed":[],"notes":[]}' ;;
  remove)
    shift; [ $# -gt 0 ] || { echo "remove needs an app ID" >&2; exit 1; }
    flatpak uninstall -y "$@" >&2 || exit 1
    echo "{\"removed\":[$(for a in "$@"; do printf '%s,' "$(s "$a")"; done | sed 's/,$//')]}" ;;
  clean)
    if [ "${2:-}" = "--dry-run" ]; then
      # Runtimes no installed app uses. flatpak has no dry run: answer its question with "n" and read the list.
      refs="$(echo n | flatpak uninstall --unused 2>/dev/null | sed -n 's/^ *[0-9]\+\. \+\([^ ]\+\) \+\([^ ]\+\).*/\1 \2/p')"
      if [ -z "$refs" ]; then echo '{"items":[]}'; exit 0; fi
      n="$(wc -l <<<"$refs")"
      echo "{\"items\":[{\"id\":\"unused-runtimes\",\"name\":\"Unused Flatpak runtimes\",\"bytes\":null,\"detail\":$(s "$n runtime(s) no installed app uses: $(awk '{print $1}' <<<"$refs" | head -n 4 | tr '\n' ' ')"),\"root\":false,\"permanent\":false,\"summary\":\"Runtimes that no installed app needs; Flatpak fetches one again if asked\",\"advice\":\"Clean it.\",\"from\":\"Flatpak apps you removed or updated.\",\"lose\":\"Only parts no app uses. Your apps and files stay.\",\"back\":\"Flatpak downloads them again when an app needs them.\"}]}"
    else
      flatpak uninstall --unused -y >&2 || { echo '{"cleaned":[],"failed":[{"id":"unused-runtimes","error":"flatpak uninstall --unused failed"}]}'; exit 0; }
      echo '{"cleaned":["unused-runtimes"],"failed":[]}'
    fi ;;
  snapshot)
    # Each app as INSTALLATION/REMOTE/APP, so a restore puts it back where it was. Apps from a bundle file
    # (a remote with no URL) cannot be fetched again and are left out. A restore adds "flathub" itself; every other
    # remote is listed as a source with its URL, also Flathub's own beta one and Flathub under another name.
    # A failed list must not read as "no apps".
    apps="$(flatpak list --app --columns=application,origin,installation)" || { echo "flatpak list failed" >&2; exit 1; }
    rows=(); srcs=(); declare -A url=() seen=()
    for inst in system user; do
      while IFS=$'\t' read -r name u; do [ -n "$name" ] && url["$inst/$name"]="$u"; done < <(flatpak remotes --"$inst" --columns=name,url 2>/dev/null)
    done
    while IFS=$'\t' read -r app origin inst; do
      [ -n "$app" ] || continue
      u="${url[$inst/$origin]:-}"
      # oci+https: Fedora's own remote (registry.fedoraproject.org).
      case "$u" in http://*|https://*|oci+https://*) ;; *) echo "flatpak: $app comes from a file or a local remote ($origin); not recorded" >&2; continue ;; esac
      rows+=("$(s "$inst/$origin/$app")")
      if [[ "$origin $u" != "flathub https://dl.flathub.org/repo"* ]] && [ -z "${seen[$inst/$origin]:-}" ]; then
        seen["$inst/$origin"]=1
        # The bare address of a remote has no signing key, so flatpak refuses it; Flathub's beta file is known.
        [[ "$u" == https://dl.flathub.org/beta-repo* ]] && u=https://dl.flathub.org/beta-repo/flathub-beta.flatpakrepo
        u="${u%%\?*}"; u="${u/:\/\/*@/://}"   # no query, no user:password@
        srcs+=("{\"name\":$(s "$origin"),\"url\":$(s "$u"),\"kind\":\"flatpak\",\"detail\":$(s "$inst")}")
      fi
    done <<<"$apps"
    echo "{\"items\":[$(join "${rows[@]}")],\"sources\":[$(join "${srcs[@]}")]}" ;;
  restore)
    shift; dry=0; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
    FLATHUB=https://dl.flathub.org/repo/flathub.flatpakrepo
    has_app() { flatpak info --system "$1" >/dev/null 2>&1 || flatpak info --user "$1" >/dev/null 2>&1; }
    has_remote() { flatpak remotes --"$1" --columns=name 2>/dev/null | grep -qxF -- "$2"; }
    install=(); present=(); skipped=(); ok=(); failed=()
    for id in "$@"; do
      IFS=/ read -r inst remote app <<<"$id"
      if [[ "$inst" != system && "$inst" != user ]] || [ -z "$remote" ] || [ -z "$app" ] || [[ "$remote" == -* || "$app" == -* ]]; then
        skipped+=("{\"id\":$(s "$id"),\"reason\":\"not INSTALLATION/REMOTE/APP\"}"); continue
      fi
      if has_app "$app"; then present+=("$(s "$id")"); continue; fi
      if ! has_remote "$inst" "$remote" && [ "$remote" != flathub ]; then
        skipped+=("{\"id\":$(s "$id"),\"reason\":$(s "the $inst remote $remote is not set up here; add it with flatpak remote-add and its .flatpakrepo file (the plan lists its address), then restore again")}"); continue
      fi
      install+=("$(s "$id")")
      [ $dry = 1 ] && continue
      # Flathub is added the usual way when an app needs it (system-wide: polkit asks).
      if ! has_remote "$inst" "$remote"; then flatpak remote-add --if-not-exists --"$inst" flathub "$FLATHUB" >&2; fi
      # No --noninteractive: it forbids the password dialog a system-wide install may need (as in update, above).
      flatpak install -y --"$inst" "$remote" "$app" >&2
      if has_app "$app"; then ok+=("$(s "$id")"); else failed+=("{\"id\":$(s "$id"),\"error\":\"not installed after flatpak install; see the log\"}"); fi
    done
    if [ $dry = 1 ]; then echo "{\"install\":[$(join "${install[@]}")],\"have\":[$(join "${present[@]}")],\"skipped\":[$(join "${skipped[@]}")]}"
    else echo "{\"installed\":[$(join "${ok[@]}")],\"have\":[$(join "${present[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}"; fi ;;
  *) echo "flatpak plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
