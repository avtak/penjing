#!/usr/bin/env bash
# penjing plugin: command-line tools with their own updater (contract: PLUGINS.md).
# Each row: command, label, its own update subcommand (checks and installs in one step).
# Ollama has no updater of its own on Linux: its installer needs root, which Penjing never gives a script. So it is only
# said that a newer one is out, and how to get it.
set -uo pipefail
TOOLS=("claude|Claude Code|update" "agy|Antigravity CLI|update" "bun|Bun|upgrade" "hermes|Hermes Agent|update"
  "codex|Codex|update" "flutter|Flutter|upgrade" "rustup|Rust (rustup)|update" "deno|Deno|upgrade" "ollama|Ollama|")
# Where these tools install themselves: a desktop session may not have it on PATH, only the shell.
PATH="$PATH:$HOME/.local/bin:$HOME/.cargo/bin:$HOME/.deno/bin:$HOME/.bun/bin"
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
join() { local IFS=,; echo "$*"; }
# What `rustup check` says, one line for each toolchain and rustup itself ("stable-... - update available: 1.90.0 (...) ->
# 1.91.0 (...)", with a capital and " : " before 1.29). Asked once a run and again after an update; RUST_ASKED: it answered.
RUST_SAID="" RUST_ASKED=""
rust_check() {
  RUST_SAID="$(NO_COLOR=1 TERM=dumb timeout 60 rustup check 2>/dev/null </dev/null)"
  case $? in 0|100) RUST_ASKED=1 ;; *) RUST_ASKED="" ;; esac   # 100: nothing to update
  RUST_SAID="$(sed -E 's/\x1b\[[0-9;]*m//g' <<<"$RUST_SAID")"
}
rust_waits() { grep -im1 ' - update available' <<<"$RUST_SAID"; }
# "1.91.0 (f8297e351 2025-10-28)" is 1.91.0; a nightly or beta keeps its date, as its number stays for weeks.
rust_short() { sed -E 's/^([^ ]+-(nightly|beta)[^ ]*) \([^ ]+ ([0-9-]+)\).*/\1 \3/; s/^([^ ]+) \(.*/\1/'; }
# Flutter's own note of what is installed, in its folder.
flutter_note() { echo "$(dirname "$(readlink -f "$(command -v flutter)")")/cache/flutter.version.json"; }
ver() {
  case "$1" in
    codex) codex --version 2>/dev/null </dev/null | sed -nE '1s/^codex-cli ([0-9]+(\.[0-9]+)+)$/\1/p' ;;
    # Only stable releases: `deno upgrade` would move an LTS or canary build to stable.
    deno) deno --version 2>/dev/null </dev/null | sed -nE '1s/^deno ([0-9]+(\.[0-9]+)+) \(stable,.*/\1/p' ;;
    flutter) python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["frameworkVersion"])' "$(flutter_note)" 2>/dev/null ;;
    # The last number: with an old server running it names the server first and then the program.
    ollama) ollama --version 2>&1 </dev/null | grep -oE '[0-9]+(\.[0-9]+)+' | tail -n1 ;;
    rustup)
      if [ -z "$RUST_ASKED" ]; then rustup --version 2>/dev/null </dev/null | awk 'NR == 1 {print $2}'
      elif rust_waits >/dev/null; then rust_waits | sed -E 's/^.*available ?: (.*) -> .*$/\1/' | rust_short
      else grep -im1 ' - up to date' <<<"$RUST_SAID" | sed -E 's/^.*up to date ?: //I' | rust_short; fi ;;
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
    codex) echo https://developers.openai.com/codex/cli ;;
    flutter) echo https://docs.flutter.dev/install ;;
    rustup) echo https://rustup.rs ;;
    deno) echo https://deno.com ;;
    ollama) echo https://ollama.com/download/linux ;;
  esac
}
# Is the command here, and the one meant?
here() {
  command -v "$1" >/dev/null || return 1
  case "$1" in
    hermes|deno|ollama) [ -n "$(ver "$1")" ] ;;
    # Its own installer's copy; one from npm, pnpm or bun is updated by that source.
    codex) case "$(readlink -f "$(command -v codex)")" in */packages/standalone/*) ;; *) return 1 ;; esac ;;
    flutter) [ -f "$(flutter_note)" ] ;;
  esac
}
# The tag GitHub's "latest release" leads to, without its first part: `latest OWNER/REPO v`.
latest() {
  curl -fsS -m 15 -o /dev/null -w '%{redirect_url}' "https://github.com/$1/releases/latest" 2>/dev/null |
    sed -nE "s#^https://github\.com/$1/releases/tag/$2([0-9]+(\.[0-9]+)+)\$#\1#p"
}
# The newest version a tool's own updater would install, read without installing it; nothing when it cannot be
# read; "-" when a package manager owns the tool, so its own source updates it.
# Hermes: its own `update --check`, which installs nothing; its version again when there is nothing newer, "-" on a
# channel without releases (every commit of main).
# agy: its update server lists its releases, newest first. Claude Code: the version file of its channel (`latest`,
# or `stable` by autoUpdatesChannel in its settings). Bun, Codex, Ollama: GitHub's latest release, which their updaters
# install. Deno: the file `deno upgrade` reads. rustup: its own `check`; its toolchains are the user's wherever rustup
# itself came from. Flutter: Google's list of releases, for the channel it is on; "-" on another channel, and for a
# version that is no release, or a folder that has moved on since Flutter wrote its note, as `flutter upgrade` would drop
# the commits someone made in it.
newest() {
  case "$1:$(readlink -f "$(command -v "$1")")" in
    rustup:*|ollama:/usr/local/*) ;;
    *:/usr/*|*:/opt/*|*:/nix/*|*:/snap/*|*/lib/node_modules/*|*/.linuxbrew/*|*/fvm/*) echo "-"; return ;;
  esac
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
    bun) latest oven-sh/bun bun-v ;;
    # An older Codex has no `update`, and would take the word for a question to answer.
    codex) if codex --help 2>/dev/null </dev/null | grep -qE '^ +update( |$)'; then latest openai/codex rust-v; else echo "-"; fi ;;
    ollama) latest ollama/ollama v ;;
    deno) curl -fsS -m 15 --max-filesize 1000 https://dl.deno.land/release-latest.txt 2>/dev/null | sed -nE '1s/^v([0-9]+(\.[0-9]+)+)$/\1/p' ;;
    rustup)
      if [ -z "$RUST_ASKED" ]; then return   # no answer: said as such, never "up to date"
      elif rust_waits >/dev/null; then rust_waits | sed -E 's/^.* -> //' | rust_short
      elif [ -z "$RUST_SAID" ]; then echo "-"   # only toolchains that stay as they are
      else ver rustup; fi ;;
    flutter)
      [ "$(git -C "$(dirname "$(flutter_note)")" rev-parse HEAD 2>/dev/null)" = "$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["frameworkRevision"])' "$(flutter_note)" 2>/dev/null)" ] || { echo "-"; return; }
      curl -fsS -m 30 --max-filesize 20000000 https://storage.googleapis.com/flutter_infra_release/releases/releases_linux.json 2>/dev/null |
      python3 -c 'import json, sys
note, all_ = json.load(open(sys.argv[1])), json.load(sys.stdin)
channel, have = note.get("channel"), note["frameworkVersion"]
plain = lambda r: r["version"].removeprefix("v")
rows = all_["releases"]
if channel not in ("stable", "beta") or have not in [plain(r) for r in rows]:
    print("-")
else:
    print(next(plain(r) for r in rows if r["hash"] == all_["current_release"][channel] and r["channel"] == channel))' "$(flutter_note)" 2>/dev/null ;;
    agy) curl -fsS -m 15 "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/releases" 2>/dev/null |
      python3 -c 'import json,re,sys
v = str(json.load(sys.stdin)[0]["version"])
print(v if re.fullmatch(r"[0-9]+(\.[0-9]+)*", v) else "")' 2>/dev/null ;;
  esac
}
# Only told, never run: its own installer needs root.
by_hand() { [ "$1" = ollama ]; }
OLLAMA_HOW="To update it, run its installer in a terminal: curl -fsSL https://ollama.com/install.sh | sh"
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
    rows=(); errors=(); held=()
    ! here rustup || rust_check
    for t in "${TOOLS[@]}"; do
      cmd="${t%%|*}"; rest="${t#*|}"; label="${rest%%|*}"
      here "$cmd" || continue
      have="$(ver "$cmd")"; want="$(newest "$cmd")"
      [ "$want" = "-" ] && continue
      if [ -z "$have" ] || [ -z "$want" ]; then
        errors+=("{\"id\":$(s "$cmd"),\"name\":$(s "$label"),\"error\":\"its newest version could not be read\"}"); continue
      fi
      newer "$want" "$have" || continue
      row="\"id\":$(s "$cmd"),\"name\":$(s "$label"),\"installed\":$(s "$have"),\"available\":$(s "$want")"
      if by_hand "$cmd"; then
        held+=("{$row,\"reason\":\"its installer needs the administrator, and Penjing never runs a downloaded script as one\",\"next\":$(s "$OLLAMA_HOW")}")
      else
        rows+=("{$row}")
      fi
    done
    echo "{\"updates\":[$(join "${rows[@]}")],\"held\":[$(join "${held[@]}")],\"errors\":[$(join "${errors[@]}")]}" ;;
  update)
    shift
    done_=(); failed=(); notes=()
    # Answers for the tools that ask before they change something.
    export CODEX_NON_INTERACTIVE=1
    { [ $# -gt 0 ] && [[ " $* " != *" rustup "* ]]; } || ! here rustup || rust_check
    for t in "${TOOLS[@]}"; do
      cmd="${t%%|*}"; rest="${t#*|}"; label="${rest%%|*}"; sub="${rest#*|}"
      [ $# -gt 0 ] && [[ " $* " != *" $cmd "* ]] && continue
      here "$cmd" || continue
      if by_hand "$cmd"; then
        [ $# -eq 0 ] || failed+=("{\"id\":$(s "$cmd"),\"error\":$(s "$OLLAMA_HOW")}")
        continue
      fi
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
        if [ "$cmd" = rustup ]; then   # done when its own check names nothing any more
          rust_check; after="$want"
          [ -n "$RUST_ASKED" ] && ! rust_waits >/dev/null || after="$before"
        else after="$(ver "$cmd")"; fi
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
