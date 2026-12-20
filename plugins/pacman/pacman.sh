#!/usr/bin/env bash
# penjing plugin: Arch packages (contract: PLUGINS.md).
# Arch supports only whole-system upgrades (pacman -Syu); updating some packages and not others can break it.
# So `update` always upgrades everything, through penjing's root helper, whose dialog names the job.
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
HELPER=/usr/local/libexec/penjing-root

# "name old -> new", from a temporary copy of the sync databases. Exit 2 = no updates.
pending() { checkupdates 2>"${ERR:-/dev/null}"; local rc=$?; [ "$rc" -eq 0 ] || [ "$rc" -eq 2 ]; }

# "OLD NEW" for each installed package the upgrade would replace (a package that `replaces` another is how Arch
# retires one, and `pacman --noconfirm` does it without asking), from the sync databases in folder $1, which
# checkupdates has just fetched. The same check runs again, as root, in the helper before it upgrades.
replaced_by_upgrade() {
  local names n info r x
  names="$(LC_ALL=C pacman -Sup --dbpath "$1" --logfile /dev/null --print-format '%n' 2>/dev/null)" || return 1
  while read -r n; do
    [ -n "$n" ] || continue
    info="$(LC_ALL=C pacman -Si --dbpath "$1" -- "$n" 2>/dev/null)" && [ -n "$info" ] || return 1
    r="$(sed -n 's/^Replaces *: *//p' <<<"$info")"
    for x in $r; do
      x="${x%%[<>=]*}"
      # Exactly that package: -Qq also answers with one that only provides the name, often the new package itself.
      [ "$x" != None ] && [ "$x" != "$n" ] && [ "$(pacman -Qq -- "$x" 2>/dev/null)" = "$x" ] && echo "$x $n"
    done
  done <<<"$names"
  return 0
}

case "${1:-}" in
  list)
    rows=()
    while read -r name ver; do
      [ -n "$name" ] && rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"version\":$(s "$ver")}")
    done < <(pacman -Qen 2>/dev/null)   # native only: AUR and file packages are not pacman -Syu's to update
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  check)
    ERR="$(mktemp)"; out="$(pending)" || { echo "checkupdates failed: $(cat "$ERR")" >&2; rm -f "$ERR"; exit 1; }
    rm -f "$ERR"; ERR=/dev/null
    rows=()
    while read -r name have _ new; do
      [ -n "$name" ] && rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"installed\":$(s "$have"),\"available\":$(s "$new")}")
    done <<<"$out"
    echo "{\"updates\":[$(join "${rows[@]}")]}" ;;
  update)
    shift
    command -v pkexec >/dev/null || { echo "pacman: pkexec is not installed (package polkit)" >&2; exit 1; }
    { [ -x "$HELPER" ] && [ "$(stat -c %u "$HELPER")" = 0 ]; } \
      || { echo "pacman: install penjing's root helper first: sudo $(cd "$(dirname "$0")/../.." && pwd)/helper/install.sh" >&2; exit 1; }
    notes=()
    [ $# -gt 0 ] && notes+=("$(s "Arch updates the whole system at once (partial upgrades are not supported), so all waiting packages were included.")")
    db="$(mktemp -d)" || { echo "pacman: no temporary folder" >&2; exit 1; }
    trap 'rm -rf -- "$db"' EXIT
    export CHECKUPDATES_DB="$db"   # checkupdates keeps its copy of the package lists here: the plan is read from it
    # A list that cannot be read is no list: "nothing waiting" would then pass for success (review 20.12.2026).
    before_txt="$(pending)" || { echo "pacman: checkupdates failed; nothing was changed" >&2; exit 1; }
    mapfile -t before < <(awk '{print $1}' <<<"$before_txt")
    # Show before doing: read pacman's plan without root and stop if it would remove a package.
    plan="$(replaced_by_upgrade "$db")" || { echo "pacman: could not read pacman's plan for the upgrade; nothing was changed" >&2; exit 1; }
    replaced="$(while read -r old new; do [ -n "$old" ] && printf '%s is replaced by %s. ' "$old" "$new"; done <<<"$plan")"
    if [ -n "$replaced" ]; then
      echo "{\"updated\":[],\"failed\":[{\"id\":\"pacman\",\"error\":$(s "This upgrade would remove packages: ${replaced}Penjing does not remove packages as a side effect of an update. Nothing was changed. Read the plan and decide in a terminal: sudo pacman -Syu")}],\"notes\":[]}"
      exit 0
    fi
    out="$(pkexec "$HELPER" system-upgrade 2>&1)"; rc=$?
    printf '%s\n' "$out" >&2
    # pacman's exit code is reliable, but check what is still waiting anyway, as the other plugins do.
    if after_txt="$(pending)"; then after_ok=1; else after_ok=0; fi
    mapfile -t after < <(awk '{print $1}' <<<"$after_txt")
    ok=(); failed=()
    for n in "${before[@]}"; do
      [ -n "$n" ] || continue
      if [ "$after_ok" = 0 ]; then failed+=("{\"id\":$(s "$n"),\"error\":\"could not look again after the upgrade; see the log\"}")
      elif printf '%s\n' "${after[@]}" | grep -qxF -- "$n"; then failed+=("{\"id\":$(s "$n"),\"error\":\"still waiting after the upgrade; see the log\"}")
      else ok+=("$(s "$n")"); fi
    done
    [ "$rc" -eq 0 ] || failed+=("{\"id\":\"pacman\",\"error\":$(s "pacman -Syu exited with $rc (password dialog closed, or see the log)")}")
    # After a kernel upgrade the running kernel's modules are gone: a reboot is due.
    [ ${#ok[@]} -gt 0 ] && [ ! -d "/usr/lib/modules/$(uname -r)" ] && notes+=("$(s "Reboot recommended: the kernel was updated.")")
    grep -q '\.pacnew' <<<"$out" && notes+=("$(s "Some config files got a .pacnew next to them: compare and merge them (pacdiff).")")
    echo "{\"updated\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[$(join "${notes[@]}")]}" ;;
  snapshot)
    list="$(pacman -Qeqn)" || { echo "pacman -Qeqn failed" >&2; exit 1; }
    rows=()
    while read -r name; do [ -n "$name" ] && rows+=("$(s "$name")"); done <<<"$list"
    echo "{\"manager\":\"pacman\",\"items\":[$(join "${rows[@]}")]}" ;;
  restore)
    shift; dry=0; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
    plan() {
      install=(); have=(); skipped=(); go=()
      local n hv av
      hv="$(pacman -Qq 2>/dev/null)"; av="$(pacman -Slq 2>/dev/null)"
      for n in "$@"; do
        if [[ ! "$n" =~ ^[a-z0-9@_+][a-z0-9@._+-]*$ ]]; then skipped+=("{\"id\":$(s "$n"),\"reason\":\"not a package name\"}")
        elif grep -qxF -- "$n" <<<"$hv"; then have+=("$(s "$n")")
        elif grep -qxF -- "$n" <<<"$av"; then install+=("$(s "$n")"); go+=("$n")
        else skipped+=("{\"id\":$(s "$n"),\"reason\":\"not found in this machine's repositories\"}"); fi
      done
    }
    plan "$@"
    if [ $dry = 1 ]; then echo "{\"manager\":\"pacman\",\"install\":[$(join "${install[@]}")],\"have\":[$(join "${have[@]}")],\"skipped\":[$(join "${skipped[@]}")]}"; exit 0; fi
    command -v pkexec >/dev/null || { echo "pacman: pkexec is not installed (package polkit)" >&2; exit 1; }
    { [ -x "$HELPER" ] && [ "$(stat -c %u "$HELPER")" = 0 ]; } \
      || { echo "pacman: install penjing's root helper first: sudo $(cd "$(dirname "$0")/../.." && pwd)/helper/install.sh" >&2; exit 1; }
    [ ${#go[@]} -gt 0 ] && { pkexec "$HELPER" install "${go[@]}" >&2; }
    hv="$(pacman -Qq 2>/dev/null)"; ok=(); failed=()
    for n in "${go[@]}"; do
      if grep -qxF -- "$n" <<<"$hv"; then ok+=("$(s "$n")"); else failed+=("{\"id\":$(s "$n"),\"error\":\"not installed after pacman -S; see the log\"}"); fi
    done
    echo "{\"installed\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}" ;;
  *) echo "pacman plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
