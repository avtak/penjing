#!/usr/bin/env bash
# Runs inside a test VM as an ordinary user, after the README's install steps: everything a new user would try.
# One line per check: "PASS name", "FAIL name: why", or "NOTE name: what was seen". Output of each step goes to
# ~/checks/<name>.log. Never run this on your own computer: it updates a package, cleans and uninstalls.
set -uo pipefail
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"
mkdir -p ~/checks
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1: $2"; }
note() { echo "NOTE $1: $2"; }
run() { # name command...: runs it, keeps its output
  local n=$1; shift
  "$@" >"$HOME/checks/$n.log" 2>&1
}

run version penjing --version && pass version || fail version "$(tail -1 ~/checks/version.log)"

run plugins penjing plugins
sys="$(grep -E '^(system|pacman) +packages .* on$' ~/checks/plugins.log | awk '{print $1}' | head -1)"
[ -n "$sys" ] && pass "plugins ($sys on)" || fail plugins "no system package source is on: $(grep -E '^(system|pacman)' ~/checks/plugins.log | tr -s ' ' | tr '\n' ';')"

start=$(date +%s)
run check penjing check; rc=$?
secs=$(( $(date +%s) - start ))
if grep -q '^!!' ~/checks/check.log; then fail check "rc=$rc, $(grep '^!!' ~/checks/check.log | head -3 | tr '\n' ';')"; else pass "check (${secs}s)"; fi

# One system package: the first one waiting (the whole lot would take long on a fresh image).
if [ "$sys" = system ]; then
  id="$(penjing check -p system --json 2>/dev/null | python3 -c 'import json,sys; u=json.load(sys.stdin)["plugins"][0]["result"]["updates"]; print(u[0]["id"] if u else "")')"
  if [ -n "$id" ]; then
    run update-one penjing update -p system -y "$id"
    if grep -q "failed\|^!!" ~/checks/update-one.log; then fail "update one ($id)" "$(grep -m2 'failed\|^!!' ~/checks/update-one.log | tr '\n' ';')"; else pass "update one ($id)"; fi
  else note "update one" "nothing waiting"; fi
fi

run clean-dry penjing clean --dry-run && pass "clean dry run ($(grep -c . ~/checks/clean-dry.log) lines)" || fail "clean dry run" "$(tail -2 ~/checks/clean-dry.log | tr '\n' ';')"
run care penjing care && pass care || fail care "$(tail -2 ~/checks/care.log | tr '\n' ';')"
if grep -q "does not let Linux set a charge limit\|no battery" ~/checks/care.log || ! grep -qi "charge limit" ~/checks/care.log; then pass "no battery: no charge limit offered"; else fail battery "a charge limit is offered in a VM with no battery"; fi
run checks penjing checks && pass "health and backup checks" || fail "health and backup checks" "$(tail -2 ~/checks/checks.log | tr '\n' ';')"

# The root helper, as the README says, then one root cleanup item through it.
if run helper sudo "$HOME/.local/share/penjing/helper/install.sh" --yes; then
  pass "root helper install"
  # A root item that is safe to clean: the journal (offered over 200 MB) or downloaded packages.
  offered="$(penjing clean --dry-run --json 2>/dev/null)"
  item=""; for i in journal pkg-cache dnf-cache; do echo "$offered" | grep -q "\"id\": *\"$i\"" && { item=$i; break; }; done
  if [ -n "$item" ]; then
    run clean-root penjing clean -y "$item" && ! grep -q '^!!\|failed' ~/checks/clean-root.log && pass "root cleanup through the helper ($item)" || fail "root cleanup ($item)" "$(tail -2 ~/checks/clean-root.log | tr '\n' ';')"
  else note "root cleanup" "no root item offered here"; fi
  # Arch upgrades everything at once, through the helper's system-upgrade job.
  if [ "$sys" = pacman ]; then
    run update-all penjing update -p pacman -y
    if grep -q '^!!\|"failed": *\[{' ~/checks/update-all.log; then fail "pacman: full upgrade through the helper" "$(grep -m2 '^!!\|error' ~/checks/update-all.log | tr '\n' ';')"
    else pass "pacman: full upgrade through the helper ($(penjing check -p pacman --json 2>/dev/null | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["plugins"][0]["result"]["updates"]))' 2>/dev/null) left)"; fi
  fi
else fail "root helper install" "$(tail -2 ~/checks/helper.log | tr '\n' ';')"; fi

# An app from GitHub: the draft, then saved (it installs into the home folder).
run add-draft penjing add https://github.com/BurntSushi/ripgrep --json
if grep -q '"toml"' ~/checks/add-draft.log && ! grep -q '"error"' ~/checks/add-draft.log; then
  pass "add: draft from a GitHub link"
  if run add-write penjing add https://github.com/BurntSushi/ripgrep --write; then pass "add: saved and installed"
  elif grep -q "FILL IN" ~/checks/add-write.log; then note "add: saved" "the draft asks for its FILL IN lines first (an archive)"
  else fail "add: saved and installed" "$(tail -2 ~/checks/add-write.log | tr '\n' ';')"; fi
else fail "add: draft" "$(head -c 300 ~/checks/add-draft.log)"; fi

run setup-save penjing setup save && pass "setup save" || fail "setup save" "$(tail -2 ~/checks/setup-save.log | tr '\n' ';')"
run setup-restore penjing setup restore ~/.config/penjing/setup.toml --dry-run && pass "setup restore --dry-run" || fail "setup restore --dry-run" "$(tail -2 ~/checks/setup-restore.log | tr '\n' ';')"

n="$(printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | penjing mcp 2>/dev/null | python3 -c 'import json,sys; ls=[json.loads(l) for l in sys.stdin]; print(len(ls[-1]["result"]["tools"]))' 2>/dev/null)"
[ "$n" = 14 ] && pass "mcp (14 tools)" || fail mcp "tools: ${n:-none}"

run history penjing history
grep -qE "done +penjing (update|clean|add|setup)" ~/checks/history.log && pass "history records changes" || fail history "$(head -3 ~/checks/history.log | tr '\n' ';')"

missing="$(ldd "$HOME/.local/bin/penjing-cui" 2>/dev/null | grep 'not found' | tr -s ' ' | tr '\n' ';')"
[ -z "$missing" ] && pass "window: all libraries present" || fail "window libraries" "$missing"
[ -f "$HOME/.local/share/applications/app.penjing.Penjing.desktop" ] && pass "launcher installed" || fail launcher "no .desktop file"

# German: the same answers as in English.
if locale -a 2>/dev/null | grep -qi '^de_DE.utf'; then
  en="$(LC_ALL=C.UTF-8 penjing check --json 2>/dev/null | python3 -c 'import json,sys; print(sum(len((p.get("result") or {}).get("updates",[])) for p in json.load(sys.stdin)["plugins"]))')"
  de="$(LC_ALL=de_DE.UTF-8 LANG=de_DE.UTF-8 LANGUAGE=de penjing check --json 2>/dev/null | python3 -c 'import json,sys; print(sum(len((p.get("result") or {}).get("updates",[])) for p in json.load(sys.stdin)["plugins"]))')"
  [ -n "$en" ] && [ "$en" = "$de" ] && pass "German: same updates as English ($de)" || fail German "English $en, German $de"
else note German "no de_DE locale in this image"; fi

# Update reminders: the timer files are installed (never turned on by an install), the quiet check runs without a
# desktop and without a password, and the switch reports off.
[ -f ~/.local/share/systemd/user/penjing-remind.timer ] && [ -f ~/.local/share/systemd/user/penjing-remind.service ] && pass "reminder timer files installed" || fail "reminder timer files" "not in ~/.local/share/systemd/user"
run remind timeout 300 penjing remind && pass "penjing remind runs quietly" || fail "penjing remind" "$(tail -2 ~/checks/remind.log | tr '\n' ';')"
penjing remind status --json 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); sys.exit(0 if d["on"] is False else 1)' && pass "reminders are off until turned on" || fail "reminders status" "$(penjing remind status --json 2>&1 | head -c 200)"

# Uninstall, then purge: nothing of penjing left in the home folder.
cd ~/penjing-src && run uninstall make uninstall && pass uninstall || fail uninstall "$(tail -2 ~/checks/uninstall.log | tr '\n' ';')"
left="$(ls ~/.local/bin/penjing ~/.local/bin/penjing-cui ~/.local/share/penjing ~/.local/share/applications/app.penjing.Penjing.desktop ~/.local/share/systemd/user/penjing-remind.timer ~/.local/share/systemd/user/penjing-remind.service 2>/dev/null | tr '\n' ' ')"
[ -z "$left" ] && pass "uninstall left no program files" || fail "uninstall left" "$left"
sudo "$HOME/penjing-src/helper/install.sh" --remove >/dev/null 2>&1 && pass "root helper removed" || fail "root helper remove" "see helper"
run purge make purge
left="$(ls -d ~/.config/penjing ~/.local/state/penjing 2>/dev/null | tr '\n' ' ')"
[ -z "$left" ] && pass "purge removed settings and history" || fail "purge left" "$left"
