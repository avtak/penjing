#!/usr/bin/env bash
# penjing plugin: command-line tools with their own updater (contract: PLUGINS.md).
# Each row: command, label, its own update subcommand (checks and installs in one step).
set -uo pipefail
TOOLS=("claude|Claude Code|update" "agy|Antigravity CLI|update" "bun|Bun|upgrade" "hermes|Hermes Agent|update")
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
join() { local IFS=,; echo "$*"; }
ver() {
  case "$1" in
    # "Hermes Agent v1.0.4 (2026.9.24) ...". Another program of that name (a JavaScript engine) is not it: nothing.
    hermes) hermes --version 2>/dev/null </dev/null | sed -nE '1s/^Hermes Agent v([0-9]+(\.[0-9]+)+).*/\1/p' ;;
    *) "$1" --version 2>/dev/null | head -n1 | awk '{print $1}' ;;
  esac
}
# The commands a tool brings along, as JSON strings: its own, and Hermes' two others.
covers() {
  s "$(command -v "$1")"
  [ "$1" != hermes ] || for c in hermes-agent hermes-acp; do command -v "$c" >/dev/null && { printf ','; s "$(command -v "$c")"; }; done
}
# The page to install a tool from, for the list a setup snapshot keeps (src/setup.rs).
page() {
  case "$1" in
    claude) echo https://claude.com/claude-code ;;
    agy) echo https://antigravity.google ;;
    bun) echo https://bun.sh ;;
    hermes) echo https://hermes-agent.nousresearch.com ;;
  esac
}
# Is the command here, and the one meant?
here() { command -v "$1" >/dev/null && { [ "$1" != hermes ] || [ -n "$(ver hermes)" ]; }; }
# The newest version a tool's own updater would install, read without installing it; nothing when it cannot be
# read; "-" when a package manager owns the tool, so its own source updates it.
# Hermes: its own `update --check`, which installs nothing; its version again when there is nothing newer, "-" on a
# channel without releases (every commit of main).
# agy: its update server lists its releases, newest first. Claude Code: the version file of its channel (`latest`,
# or `stable` by autoUpdatesChannel in its settings). Bun: GitHub's latest release, which `bun upgrade` installs.
newest() {
  case "$(readlink -f "$(command -v "$1")")" in /usr/*|/opt/*|/nix/*|/snap/*|*/lib/node_modules/*) echo "-"; return ;; esac
  case "$1" in
    claude)
      local ch; ch="$(python3 -c 'import json, os, sys
for f in ("/etc/claude-code/managed-settings.json", os.path.join(os.environ.get("CLAUDE_CONFIG_DIR") or os.path.expanduser("~/.claude"), "settings.json")):
    try:
        c = json.load(open(f)).get("autoUpdatesChannel")
    except (OSError, ValueError, AttributeError):
        continue
    if c:
        print(c); sys.exit()
print("latest")' 2>/dev/null)"
      case "$ch" in latest|stable) ;; *) return ;; esac
      curl -fsS -m 15 --max-filesize 1000 "https://downloads.claude.ai/claude-code-releases/$ch" 2>/dev/null | grep -xE '[0-9]+(\.[0-9]+)+' ;;
    hermes) timeout 60 hermes update --check 2>/dev/null </dev/null | python3 -c 'import re, sys
t = sys.stdin.read()
new = re.search(r"Selected release available: \S+ v([0-9]+(?:\.[0-9]+)+)", t)
if new:
    print(new[1])
elif re.search(r"No newer release|latest release|Holding at this build|newer than the selected release", t):
    print(sys.argv[1])
elif re.search(r"Update channel: (?!stable)", t) or "Already up to date" in t:
    print("-")' "$(ver hermes)" 2>/dev/null ;;
    bun) curl -fsS -m 15 -o /dev/null -w '%{redirect_url}' https://github.com/oven-sh/bun/releases/latest 2>/dev/null |
      sed -nE 's#^https://github\.com/oven-sh/bun/releases/tag/bun-v([0-9]+(\.[0-9]+)+)$#\1#p' ;;
    agy) curl -fsS -m 15 "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/releases" 2>/dev/null |
      python3 -c 'import json,re,sys
v = str(json.load(sys.stdin)[0]["version"])
print(v if re.fullmatch(r"[0-9]+(\.[0-9]+)*", v) else "")' 2>/dev/null ;;
  esac
}
# Is $1 newer than $2 (dotted numbers)?
newer() { [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n1)" = "$1" ]; }

case "${1:-}" in
  list)
    rows=()
    for t in "${TOOLS[@]}"; do
      cmd="${t%%|*}"; rest="${t#*|}"; label="${rest%%|*}"; sub="${rest#*|}"
      here "$cmd" || continue
      rows+=("{\"id\":$(s "$cmd"),\"name\":$(s "$label"),\"version\":$(s "$(ver "$cmd")"),\"homepage\":$(s "$(page "$cmd")"),\"covers\":[$(covers "$cmd")]}")
    done
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  check)
    rows=(); errors=()
    for t in "${TOOLS[@]}"; do
      cmd="${t%%|*}"; rest="${t#*|}"; label="${rest%%|*}"
      here "$cmd" || continue
      have="$(ver "$cmd")"; want="$(newest "$cmd")"
      [ "$want" = "-" ] && continue
      if [ -z "$have" ] || [ -z "$want" ]; then
        errors+=("{\"id\":$(s "$cmd"),\"name\":$(s "$label"),\"error\":\"its newest version could not be read\"}"); continue
      fi
      newer "$want" "$have" || continue
      rows+=("{\"id\":$(s "$cmd"),\"name\":$(s "$label"),\"installed\":$(s "$have"),\"available\":$(s "$want")}")
    done
    echo "{\"updates\":[$(join "${rows[@]}")],\"errors\":[$(join "${errors[@]}")]}" ;;
  update)
    shift
    done_=(); failed=(); notes=()
    for t in "${TOOLS[@]}"; do
      cmd="${t%%|*}"; rest="${t#*|}"; label="${rest%%|*}"; sub="${rest#*|}"
      [ $# -gt 0 ] && [[ " $* " != *" $cmd "* ]] && continue
      here "$cmd" || continue
      before="$(ver "$cmd")"
      # Only what the check lists, so nothing updates that was not shown (Claude Code, 08.12.2026). One asked for by
      # name says why not; one whose newest version cannot be read is tried, as its updater may know more.
      want="$(newest "$cmd")"
      if [ $# -eq 0 ]; then
        [ -n "$want" ] && [ "$want" != "-" ] && newer "$want" "$before" || continue
      elif [ "$want" = "-" ]; then
        failed+=("{\"id\":$(s "$cmd"),\"error\":\"its own updater does not update it here; the source it was installed from does\"}"); continue
      elif [ -n "$want" ] && [ -n "$before" ] && ! newer "$want" "$before"; then
        failed+=("{\"id\":$(s "$cmd"),\"error\":\"no update is waiting for it\"}"); continue
      fi
      if "$cmd" "$sub" </dev/null >&2; then
        after="$(ver "$cmd")"
        if [ "$before" != "$after" ]; then
          done_+=("$(s "$cmd")")
          notes+=("$(s "$label: $before -> $after. Restart it if it is open.")")
        else
          notes+=("$(s "$label: its updater left it at $before.")")
        fi
      else
        failed+=("{\"id\":$(s "$cmd"),\"error\":$(s "$cmd $sub failed")}")
      fi
    done
    echo "{\"updated\":[$(join "${done_[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[$(join "${notes[@]}")]}" ;;
  *) echo "self-update plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
