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
# A check that needs GitHub's API. Where its name leads to the machine itself, as on some of GitHub's own, that is not a fault
# of penjing, which refuses such an address: noted, not failed.
fail_api() {
  if getent ahosts api.github.com | head -1 | grep -q '^127\.'; then note "$1" "not tested: api.github.com leads to this machine itself here"
  else fail "$1" "$2"; fi
}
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
  # The package cache and an item that always asks, together: one helper call, so one password. An old crash dump by
  # systemd's own name, and something in the package cache again (the cleanup above may have emptied it).
  dump=/var/lib/systemd/coredump/core.penjtest.1000.0123456789abcdef0123456789abcdef.4242.1700000000000000.zst
  sudo mkdir -p /var/lib/systemd/coredump && echo x | sudo tee "$dump" >/dev/null && sudo touch -d '10 days ago' "$dump"
  if command -v dnf >/dev/null; then sudo dnf -q makecache >/dev/null 2>&1
  elif command -v apt-get >/dev/null; then echo x | sudo tee /var/cache/apt/archives/penjtest_1.0_all.deb >/dev/null
  elif command -v zypper >/dev/null; then sudo mkdir -p /var/cache/zypp/packages/penjtest && echo x | sudo tee /var/cache/zypp/packages/penjtest/a.rpm >/dev/null; fi
  offered="$(penjing clean --dry-run --json 2>/dev/null)"
  if grep -q '"id": *"pkg-cache"' <<<"$offered" && grep -q '"id": *"coredumps"' <<<"$offered"; then
    run clean-both penjing clean -y pkg-cache coredumps
    if [ "$(grep -c '^Root job' ~/checks/clean-both.log)" = 1 ] && grep -q 'Cleaned: pkg-cache' ~/checks/clean-both.log \
      && grep -q 'Cleaned: coredumps' ~/checks/clean-both.log && ! sudo test -e "$dump"; then pass "root cleanup: both kinds in one helper call"
    else fail "root cleanup: both kinds in one helper call" "$(tail -4 ~/checks/clean-both.log | tr '\n' ';')"; fi
  else note "root cleanup: both kinds" "not both offered here"; fi
  # Arch upgrades everything at once, through the helper's system-upgrade job.
  if [ "$sys" = pacman ]; then
    # First, a plan that would remove a package: a repository of our own where "baz" replaces "bar". Penjing must
    # read pacman's plan, refuse and change nothing (pacman -Syu --noconfirm would swap the two without asking).
    # "pjkeep" gets a new version too, so an update is waiting even when the image itself is up to date: a replacement
    # alone is not listed as an update, and Penjing would then not upgrade at all.
    arch_replace_test() {
      local d=$HOME/archtest r=/srv/penjtest n v extra
      rm -rf "$d"; mkdir -p "$d"
      for nv in "bar 1.0" "pjkeep 1.0" "pjkeep 1.1" "baz 1.0 replaces=(bar)"; do
        set -- $nv; n=$1; v=$2; extra=${3:-}
        mkdir -p "$d/$n"; printf 'pkgname=%s\npkgver=%s\npkgrel=1\npkgdesc=test\narch=(any)\nlicense=(MIT)\noptions=(!debug !strip)\n%s\npackage() { install -d "$pkgdir/usr/share/%s"; }\n' "$n" "$v" "$extra" "$n" > "$d/$n/PKGBUILD"
        (cd "$d/$n" && PKGDEST=$d makepkg -f --nodeps) >/dev/null 2>&1 || return 1
      done
      sudo mkdir -p $r && sudo cp "$d"/bar-1.0-1-any.pkg.tar.zst "$d"/pjkeep-1.0-1-any.pkg.tar.zst $r/ \
        && (cd $r && sudo repo-add penjtest.db.tar.gz bar-1.0-1-any.pkg.tar.zst pjkeep-1.0-1-any.pkg.tar.zst) >/dev/null 2>&1 || return 1
      printf '\n[penjtest]\nSigLevel = Never\nServer = file://%s\n' $r | sudo tee -a /etc/pacman.conf >/dev/null
      sudo pacman -Sy --noconfirm >/dev/null 2>&1 && sudo pacman -S --noconfirm bar pjkeep >/dev/null 2>&1 || return 1
      # pacman fetches a list again only when it is newer than its copy, in whole seconds: on a fast machine both
      # versions of ours fell into one second, and pacman never saw "baz".
      sleep 2
      sudo cp "$d"/baz-1.0-1-any.pkg.tar.zst "$d"/pjkeep-1.1-1-any.pkg.tar.zst $r/ \
        && (cd $r && sudo repo-add penjtest.db.tar.gz baz-1.0-1-any.pkg.tar.zst pjkeep-1.1-1-any.pkg.tar.zst) >/dev/null 2>&1 || return 1
      run update-replace penjing update -p pacman -y
      if grep -q 'would remove packages' ~/checks/update-replace.log && pacman -Q bar >/dev/null 2>&1 && ! pacman -Q baz >/dev/null 2>&1; then pass "pacman: an upgrade that would replace a package is refused, nothing changed"
      else fail "pacman: replacing upgrade refused" "$(tail -3 ~/checks/update-replace.log | tr '\n' ';')"; fi
      # And the helper alone says no too, even when it is called without the plugin.
      helper_out="$(sudo /usr/local/libexec/penjing-root system-upgrade 2>&1)"
      grep -q 'would remove packages' <<<"$helper_out" && pacman -Q bar >/dev/null 2>&1 \
        && pass "pacman: the helper refuses it too" || fail "pacman: the helper refuses it too" "it said: $(tail -n 4 <<<"$helper_out" | tr '\n' ';'); bar: $(pacman -Q bar 2>&1)"
    }
    arch_replace_test || fail "pacman: replacing upgrade refused" "the test repository could not be made"
    # Clean up: our repository and packages go again, so the real upgrade below sees only the system's own plan.
    sudo sed -i '/^\[penjtest\]/,$d' /etc/pacman.conf; sudo rm -rf /srv/penjtest "$HOME/archtest"
    sudo pacman -Rns --noconfirm bar pjkeep >/dev/null 2>&1; sudo pacman -Sy --noconfirm >/dev/null 2>&1
    run update-all penjing update -p pacman -y
    if grep -q '^!!\|"failed": *\[{' ~/checks/update-all.log; then fail "pacman: full upgrade through the helper" "$(grep -m2 '^!!\|error' ~/checks/update-all.log | tr '\n' ';')"
    else pass "pacman: full upgrade through the helper ($(penjing check -p pacman --json 2>/dev/null | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["plugins"][0]["result"]["updates"]))' 2>/dev/null) left)"; fi
  fi
else fail "root helper install" "$(tail -2 ~/checks/helper.log | tr '\n' ';')"; fi

# An app from GitHub: the draft, then saved (it installs into the home folder). First up to two minutes for GitHub's API
# to answer from this new VM (rate_limit costs no call).
for _ in $(seq 12); do curl -sf -m 10 -o /dev/null https://api.github.com/rate_limit && break; sleep 10; done
run add-draft penjing add https://github.com/BurntSushi/ripgrep --json
if grep -q '"toml"' ~/checks/add-draft.log && ! grep -q '"error"' ~/checks/add-draft.log; then
  pass "add: draft from a GitHub link"
  if run add-write penjing add https://github.com/BurntSushi/ripgrep --write; then pass "add: saved and installed"
  elif grep -q "FILL IN" ~/checks/add-write.log; then note "add: saved" "the draft asks for its FILL IN lines first (an archive)"
  else fail "add: saved and installed" "$(tail -2 ~/checks/add-write.log | tr '\n' ';')"; fi
else fail_api "add: draft" "$(head -c 300 ~/checks/add-draft.log)"; fi

# Agent suggestions: an agent puts an app on the list, may not install it; the user does, as it was shown.
# stdout is the JSON; progress ("Looking inside the archive ...") goes to stderr, kept apart.
PENJING_CALLER=agent penjing suggest http://192.168.1.1/x >/dev/null 2>&1 && fail "suggest: local link refused" "it was accepted" || pass "suggest: local link refused"
PENJING_CALLER=agent penjing suggest https://localhost/x >/dev/null 2>&1 && fail "suggest: localhost refused" "it was accepted" || pass "suggest: localhost refused"
if PENJING_CALLER=agent penjing suggest https://github.com/sharkdp/fd --json >~/checks/suggest.log 2>~/checks/suggest.err; then
  sid="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["suggested"]["id"])' ~/checks/suggest.log 2>/dev/null)"
  if [ -n "$sid" ]; then
    pass "suggest: an agent adds an app to the list"
    PENJING_CALLER=agent penjing suggest https://github.com/sharkdp/fd >/dev/null 2>&1 && fail "suggest: the same link twice" "it was accepted again" || pass "suggest: the same link is not suggested twice"
    PENJING_CALLER=agent penjing suggestions accept "$sid" -y >/dev/null 2>&1 && fail "suggest: install refused to an agent" "an agent installed it" || pass "suggest: install refused to an agent"
    if run suggest-accept penjing suggestions accept "$sid" -y && { [ -x ~/.local/bin/fd ] || command -v fd >/dev/null; }; then pass "suggest: the user installs it"
    else fail "suggest: the user installs it" "$(tail -3 ~/checks/suggest-accept.log | tr '\n' ';')"; fi
  else fail "suggest" "no id in: $(head -c 300 ~/checks/suggest.log)"; fi
elif grep -q "archive that Penjing cannot set up\|FILL IN" ~/checks/suggest.err; then
  note "suggest" "fd's archive has no file penjing knows to start, so it is not suggested (as add asks for its FILL IN lines)"
elif grep -q "GitHub refused for now" ~/checks/suggest.err; then
  # An agent's suggestion is looked up without a login, and GitHub's machines share an address: not a fault of penjing.
  note "suggest" "not tested: GitHub's hourly limit for this address is used up"
else fail_api "suggest" "$(tail -2 ~/checks/suggest.err | tr '\n' ';')"; fi

# A network fault of the machine looks like a fault of add and suggest: say where GitHub's name led.
grep -qs "could not read https://api.github.com" ~/checks/add*.log ~/checks/suggest.err && note "api.github.com leads to" "$(getent ahosts api.github.com | awk '{print $1}' | sort -u | head -4 | tr '\n' ' '); $(grep -v '^#' /etc/resolv.conf | tr '\n' ' ')"
run setup-save penjing setup save && pass "setup save" || fail "setup save" "$(tail -2 ~/checks/setup-save.log | tr '\n' ';')"
run setup-restore penjing setup restore ~/.config/penjing/setup.toml --dry-run && pass "setup restore --dry-run" || fail "setup restore --dry-run" "$(tail -2 ~/checks/setup-restore.log | tr '\n' ';')"

# Packages put back by `setup restore`, through PackageKit for real: one that fits, and on Debian and Ubuntu one that would
# remove another (only one time service can be installed), which must be refused. Called as penjing calls it.
if [ -x ~/.local/share/penjing/plugins/system/system.sh ] && ! command -v pacman >/dev/null; then
  installed_here() { rpm -q "$1" >/dev/null 2>&1 || dpkg-query -W -f '${db:Status-Abbrev}' "$1" 2>/dev/null | grep -q '^ii'; }
  LC_ALL=C.UTF-8 run restore-one ~/.local/share/penjing/plugins/system/system.sh restore hello
  installed_here hello && grep -q '"installed":\["hello"\]' ~/checks/restore-one.log && pass "restore: a package is installed" || fail "restore: a package is installed" "$(tail -4 ~/checks/restore-one.log | tr '\n' ';')"
  if command -v apt-get >/dev/null; then
    if installed_here chrony; then have=chrony want=systemd-timesyncd; else have=systemd-timesyncd want=chrony; fi
    if installed_here "$have"; then
      LC_ALL=C.UTF-8 run restore-swap ~/.local/share/penjing/plugins/system/system.sh restore "$want"
      installed_here "$have" && ! installed_here "$want" && grep -q "would remove: $have" ~/checks/restore-swap.log && pass "restore: $want is refused, it would remove $have" || fail "restore: refuse $want" "$(tail -4 ~/checks/restore-swap.log | tr '\n' ';')"
    else note "restore: refuse" "no time service is installed here"; fi
  fi
fi

# Ubuntu and Debian: an update that would remove a package waits with its reason, and the one beside it installs. Until
# 0.3.12 the first stopped them all. A repository of our own, where version 2 of "pjconf" conflicts with "pjother".
if command -v apt-get >/dev/null; then
  held_test() {
    local r=/srv/pjheld d=$HOME/heldtest f
    rm -rf "$d"; sudo mkdir -p $r
    deb() { # name version, extra control line
      mkdir -p "$d/$1-$2/DEBIAN" && printf 'Package: %s\nVersion: %s\nArchitecture: all\nMaintainer: t <t@t>\n%sDescription: test\n' "$1" "$2" "${3:+$3
}" > "$d/$1-$2/DEBIAN/control" && dpkg-deb --root-owner-group -b "$d/$1-$2" "$d/$1_$2_all.deb" >/dev/null && sudo cp "$d/$1_$2_all.deb" $r/
    }
    lists() {
      for f in $r/*.deb; do dpkg-deb -f "$f"; printf 'Filename: ./%s\nSize: %s\nSHA256: %s\n\n' "${f##*/}" "$(stat -c %s "$f")" "$(sha256sum "$f" | cut -d' ' -f1)"; done | sudo tee $r/Packages >/dev/null
      sudo apt-get update -q >/dev/null 2>&1
    }
    deb pjother 1 && deb pjconf 1 && deb pjok 1 || return 1
    echo "deb [trusted=yes] file:$r ./" | sudo tee /etc/apt/sources.list.d/pjheld.list >/dev/null
    lists; sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q pjother pjconf pjok >/dev/null 2>&1 || return 1
    deb pjconf 2 "Conflicts: pjother" && deb pjok 2 || return 1
    sleep 2; lists
    # The plugin itself, as `penjing remind` calls it: without PackageKit's refresh, which takes the missing index of
    # our bare repository for an error (Ubuntu 26.04, Debian 13). The lists are fresh.
    PENJING_NO_PROMPT=1 LC_ALL=C.UTF-8 run held ~/.local/share/penjing/plugins/system/system.sh check
    if python3 - ~/checks/held.log <<'PY'
import json, sys
v = json.loads(open(sys.argv[1]).read().splitlines()[-1])
why = {h["id"]: h["reason"] for h in v["held"]}
sys.exit(0 if why.get("pjconf") == "installing it would remove pjother" and "pjok" in [u["id"] for u in v["updates"]] else 1)
PY
    then pass "apt: an update that would remove a package waits, with the reason"
    else fail "apt: held back" "$(head -c 400 ~/checks/held.log)"; fi
    run held-update penjing update -p system -y pjok
    [ "$(dpkg-query -W -f '${Version}' pjok)$(dpkg-query -W -f '${Version}' pjconf)$(dpkg-query -W -f '${Version}' pjother)" = 211 ] && pass "apt: the update beside it installs" || fail "apt: the update beside a held one" "$(tail -4 ~/checks/held-update.log | tr '\n' ';')"
  }
  held_test || fail "apt: held back" "the test repository could not be made"
  sudo rm -rf /etc/apt/sources.list.d/pjheld.list /srv/pjheld; rm -rf "$HOME/heldtest"
  sudo apt-get purge -y -q pjother pjconf pjok >/dev/null 2>&1; sudo apt-get update -q >/dev/null 2>&1
fi

# Going back to the version before the last update, on an app of our own with the copy an update keeps.
mkdir -p ~/.config/penjing/apps ~/.local/opt/pjback ~/.local/opt/pjback.bak-1.0-20261201-101010
printf 'id = "pjback"\nname = "PJ Back"\n[source]\nformat = "manual"\n[install]\nkind = "tar"\npath = "~/.local/opt/pjback"\nfrom = "."\nexec = "pjback"\nversion_file = "~/.local/opt/pjback.version"\n' > ~/.config/penjing/apps/pjback.toml
echo two > ~/.local/opt/pjback/pjback; echo one > ~/.local/opt/pjback.bak-1.0-20261201-101010/pjback; echo 2.0 > ~/.local/opt/pjback.version
PENJING_CALLER=agent penjing go-back pjback -y >/dev/null 2>&1 && fail "go back: refused to an agent" "an agent did it" || pass "go back: refused to an agent"
run go-back penjing go-back pjback -y
if [ "$(cat ~/.local/opt/pjback/pjback) $(cat ~/.local/opt/pjback.version)" = "one 1.0" ] && ls -d ~/.local/opt/pjback.bak-2.0-* >/dev/null 2>&1; then pass "go back: the version before is in place, the newer one kept"
else fail "go back" "$(tail -3 ~/checks/go-back.log | tr '\n' ';')"; fi
rm -rf ~/.config/penjing/apps/pjback.toml ~/.local/opt/pjback ~/.local/opt/pjback.bak-* ~/.local/opt/pjback.version

# Uninstall an app (btop: small, with a visible launcher and nothing that depends on it, on every distribution): the list, the plan, the removal
# through PackageKit, a check that it is gone, and the files it left behind in the Trash. A real removal: VMs only.
# (Arch has no PackageKit by default, and penjing removes system packages only through it: here it comes after the full
# upgrade above, since the image's package lists are old and cloud-init could not install it.)
# Next to btop, an unrelated package that is an orphan already (installed as a dependency, nothing needs it): the
# plan and the removal must leave it alone (apt's auto-remove is global and once took it along).
if command -v dnf >/dev/null; then pm_install="sudo dnf install -y -q btop tree" pm_mark="sudo dnf -y mark dependency tree || sudo dnf -y mark remove tree"
elif command -v apt-get >/dev/null; then pm_install="sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q btop tree" pm_mark="sudo apt-mark auto tree"
elif command -v zypper >/dev/null; then pm_install="sudo zypper -n -q install btop tree" pm_mark=true
elif command -v pacman >/dev/null; then pm_install="sudo pacman -S --noconfirm -q --needed btop tree packagekit" pm_mark="sudo pacman -D --asdeps tree"
else pm_install=""; pm_mark=true; fi
if [ -n "$pm_install" ] && run uninstall-prepare bash -c "$pm_install && $pm_mark"; then
  mkdir -p ~/.config/btop ~/.config/btopper ~/.cache/btop
  echo "a=1" > ~/.config/btop/btoprc; echo "keep" > ~/.config/btopper/keep.txt; echo "c" > ~/.cache/btop/c.txt
  run apps-list penjing apps --json
  python3 - ~/checks/apps-list.log <<'PY' && pass "apps: btop is listed (system, with a name)" || fail "apps list" "btop is not in penjing apps: $(head -c 300 ~/checks/apps-list.log)"
import json, sys
a = json.load(open(sys.argv[1]))["apps"]
h = [x for x in a if x["id"] == "system:btop"]
sys.exit(0 if h and h[0]["source"] == "system" and h[0]["name"] else 1)
PY
  # Its install time, from this system's package records (rpm, dpkg or pacman): installed a moment ago.
  python3 - ~/checks/apps-list.log <<'PY' && pass "apps: btop's install time is read" || fail "apps install time" "$(python3 -c 'import json,sys; print([x for x in json.load(open(sys.argv[1]))["apps"] if x["id"]=="system:btop"])' ~/checks/apps-list.log)"
import json, sys, time
h = [x for x in json.load(open(sys.argv[1]))["apps"] if x["id"] == "system:btop"]
sys.exit(0 if h and isinstance(h[0].get("installed"), int) and abs(time.time() - h[0]["installed"]) < 7200 else 1)
PY
  run apps-plan penjing uninstall system:btop --dry-run --json
  python3 - ~/checks/apps-plan.log <<'PY' && pass "uninstall: dry run names the app and only its exact leftovers" || fail "uninstall dry run" "$(head -c 400 ~/checks/apps-plan.log)"
import json, sys
p = json.load(open(sys.argv[1]))
ids = [l["id"] for l in p["leftovers"]]
ok = (p["refused"] is None and any(i["name"] == "btop" and i["role"] == "app" for i in p["removes"])
      and not any(i["name"] == "tree" for i in p["removes"])
      and ".config/btop" in ids and ".cache/btop" in ids and ".config/btopper" not in ids
      and all(l["default"] for l in p["leftovers"]))
sys.exit(0 if ok else 1)
PY
  PENJING_CALLER=agent penjing uninstall system:btop -y >/dev/null 2>&1; pkg_here() { command -v btop >/dev/null; }
  pkg_here && pass "uninstall: refused to an agent" || fail "uninstall: refused to an agent" "an agent removed btop"
  PENJING_CALLER=agent penjing uninstall system:btop --dry-run --json 2>/dev/null | grep -q '"removes"' && pass "uninstall: an agent may read the plan" || fail "uninstall plan for an agent" "no plan"
  # dpkg first: an Ubuntu can have the rpm tool too (GitHub's machines), and its list is empty there.
  pkg_present() { if command -v apt-get >/dev/null; then dpkg-query -W -f='${Status}' "$1" 2>/dev/null | grep -q 'install ok installed'; elif command -v rpm >/dev/null; then rpm -q "$1" >/dev/null 2>&1; else pacman -Q "$1" >/dev/null 2>&1; fi; }
  { pkg_present btop && pkg_present tree; } || fail "uninstall: the check itself" "btop or tree is not in this system's list before the removal"
  run uninstall-btop penjing uninstall system:btop -y
  pkg_present btop && fail "uninstall" "btop is still installed: $(tail -4 ~/checks/uninstall-btop.log | tr '\n' ';')" || pass "uninstall: btop is gone"
  { [ ! -e ~/.config/btop ] && [ ! -e ~/.cache/btop ] && [ -e ~/.local/share/Trash/files/btop ]; } && pass "uninstall: its folders went to the Trash" || note "uninstall leftovers" "$(tail -3 ~/checks/uninstall-btop.log | tr '\n' ';') (gio: $(command -v gio || echo missing))"
  pkg_present tree && pass "uninstall: an unrelated orphan (tree) is still installed" || fail "uninstall removed an unrelated package" "tree is gone: $(tail -4 ~/checks/uninstall-btop.log | tr '\n' ';')"
  [ -f ~/.config/btopper/keep.txt ] && pass "uninstall: a folder with a similar name stayed" || fail "uninstall" "$HOME/.config/btopper was touched"
  penjing history 2>/dev/null | grep -q "uninstall system:btop" && pass "uninstall: recorded in the history" || fail "uninstall history" "no uninstall line"
  # A leftover of the removed app, untouched for 100 days: proven by Penjing's own history, so Cleanup offers it,
  # unticked (data); a folder of an app that is still installed (tree) is not offered.
  mkdir -p ~/.local/share/btop ~/.local/share/tree; echo x > ~/.local/share/btop/old.dat; echo x > ~/.local/share/tree/t
  touch -d '100 days ago' ~/.local/share/btop/old.dat ~/.local/share/btop ~/.local/share/tree/t ~/.local/share/tree
  # JSON on stdout only: the plugins' progress lines go to stderr.
  penjing clean -p app-leftovers --dry-run --json >~/checks/leftovers.log 2>~/checks/leftovers.err
  python3 - ~/checks/leftovers.log <<'PY' && pass "cleanup: a removed app's old data is offered, unticked; an installed app's is not" || fail "app leftovers" "$(head -c 400 ~/checks/leftovers.log)"
import json, sys
d = json.load(open(sys.argv[1]))
its = [i for p in d.get("plugins", []) for i in ((p.get("result") or {}).get("items") or [])] or d.get("items", [])
by = {i["id"]: i for i in its}
b = by.get("app-leftover:share/btop")
sys.exit(0 if b and b.get("default") is False and "app-leftover:share/tree" not in by else 1)
PY
  # Ubuntu's server image has ubuntu-server depend on htop: removing it would take that too, which is refused.
  if dpkg-query -W -f='${Status}' ubuntu-server 2>/dev/null | grep -q 'install ok installed' && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q htop >/dev/null 2>&1; then
    penjing uninstall system:htop --dry-run >/dev/null 2>&1 && fail "uninstall: refused when something needs the app" "htop was allowed although ubuntu-server needs it" || pass "uninstall: refused when something needs the app (htop, ubuntu-server)"
  fi
else note uninstall "could not install btop here: $(tail -2 ~/checks/uninstall-prepare.log 2>/dev/null | tr '\n' ';')"; fi

# Get apps, for real: one from Flathub, and where there is such a repository, one from its maker's (after the root helper,
# which adds it). Small ones; Flathub's also brings its runtime.
run get-list penjing get && pass "get: the list ($(grep -c '^  ' ~/checks/get-list.log) apps)" || fail "get: the list" "$(tail -2 ~/checks/get-list.log | tr '\n' ';')"
PENJING_CALLER=agent penjing get flatseal -y >/dev/null 2>&1 && fail "get: refused to an agent" "an agent installed it" || pass "get: refused to an agent"
if run get-flathub penjing get flatseal -y && flatpak info com.github.tchx84.Flatseal >/dev/null 2>&1; then pass "get: an app from Flathub"
else fail "get: an app from Flathub" "$(tail -3 ~/checks/get-flathub.log | tr '\n' ';')"; fi
# Any app by the link of its Flathub page: shown first, installed only with a yes (177 KB, on Flatseal's runtime).
sweep=https://flathub.org/apps/io.github.giantpinkrobots.flatsweep
if run add-flathub-look penjing add $sweep && grep -q '^Verified:  yes' ~/checks/add-flathub-look.log \
  && ! flatpak info io.github.giantpinkrobots.flatsweep >/dev/null 2>&1; then pass "add: a Flathub page is shown, nothing installed"
else fail "add: a Flathub page is shown, nothing installed" "$(tail -3 ~/checks/add-flathub-look.log | tr '\n' ';')"; fi
if run add-flathub penjing add $sweep --write -y && flatpak info io.github.giantpinkrobots.flatsweep >/dev/null 2>&1; then
  pass "add: an app from its Flathub page"
else fail "add: an app from its Flathub page" "$(tail -3 ~/checks/add-flathub.log | tr '\n' ';')"; fi
# An app of Penjing's own list, from its maker's releases (a first install), and one whose maker has only a script.
if run get-known penjing get t3code -y && [ -x ~/Applications/T3-Code.AppImage ]; then pass "get: an app from its maker's releases"
else fail_api "get: an app from its maker's releases" "$(tail -3 ~/checks/get-known.log | tr '\n' ';')"; fi
# Known apps that come as an archive, an AppImage (none for ARM) and a Flatpak file, each with its entry in the menu.
# With a picture of its own: until 0.4.6 they had the desktop's plain one.
in_menu() { local f; f="$(grep -rls "^Exec=.*$1" ~/.local/share/applications | head -1)"; [ -n "$f" ] && ! grep -q '^Icon=application-x-executable' "$f"; }
picture_of() { penjing get --json 2>/dev/null | python3 -c 'import json,os,sys; i=[a["icon"] for a in json.load(sys.stdin)["apps"] if a["id"]==sys.argv[1]][0]; sys.exit(0 if i and os.path.isfile(i) else 1)' "$1"; }
if run get-maia penjing get maia -y && ~/.local/opt/maia/bin/maia -V >/dev/null 2>&1 && in_menu maia; then pass "get: Maia, an archive"
else fail_api "get: Maia, an archive" "$(tail -3 ~/checks/get-maia.log | tr '\n' ';') $(~/.local/opt/maia/bin/maia -V 2>&1 | head -1)"; fi
if run get-bloodshed penjing get bloodshed -y && [ -x ~/.local/opt/bloodshed/bin/bloodshed ] && in_menu bloodshed; then pass "get: Bloodshed, an archive"
else fail_api "get: Bloodshed, an archive" "$(tail -3 ~/checks/get-bloodshed.log | tr '\n' ';')"; fi
if [ "$(uname -m)" != x86_64 ]; then
  penjing get bloodlust -y >~/checks/get-bloodlust.log 2>&1 && fail "get: BloodLust is for PCs only" "it was installed" || pass "get: BloodLust is for PCs only"
elif run get-bloodlust penjing get bloodlust -y && [ -x ~/Applications/BloodLust.AppImage ] && in_menu BloodLust; then pass "get: BloodLust, an AppImage"
else fail_api "get: BloodLust, an AppImage" "$(tail -3 ~/checks/get-bloodlust.log | tr '\n' ';')"; fi
if run get-sung penjing get sung -y && flatpak info io.github.yappologistic.sung-next >/dev/null 2>&1; then pass "get: Sung, a Flatpak file"
else fail_api "get: Sung, a Flatpak file" "$(tail -3 ~/checks/get-sung.log | tr '\n' ';')"; fi
run logos penjing logos --json && [ "$(penjing get --json 2>/dev/null | python3 -c 'import json,sys; print(sum(not a["icon"] for a in json.load(sys.stdin)["apps"]))')" -le 1 ] \
  && pass "logos: every app in Get apps has one" || fail_api "logos: every app in Get apps has one" "$(cat ~/checks/logos.log) $(penjing get --json 2>/dev/null | python3 -c 'import json,sys; print([a["id"] for a in json.load(sys.stdin)["apps"] if not a["icon"]])')"
PENJING_CALLER=agent penjing logos >/dev/null 2>&1 && fail "logos: refused to an agent" "it fetched them" || pass "logos: refused to an agent"
for a in maia bloodshed sung $([ "$(uname -m)" = x86_64 ] && echo bloodlust); do picture_of $a && pass "get: $a shows its logo" || fail_api "get: $a shows its logo" "$(grep -rh '^Icon=' ~/.local/share/applications | tr '\n' ';')"; done
penjing get hermes -y >~/checks/get-page.log 2>&1 && fail "get: a script is never run" "it said it installed hermes" || pass "get: a tool with only an installer script is not installed, its page is named"
if command -v pacman >/dev/null; then note "get: from a maker's repository" "there is none for pacman"
elif run get-vendor penjing get sublime-text -y && { rpm -q sublime-text >/dev/null 2>&1 || dpkg-query -W sublime-text >/dev/null 2>&1; }; then
  pass "get: an app from its maker's repository"
  penjing get --json 2>/dev/null | python3 -c 'import json,sys; a={x["id"]: x for x in json.load(sys.stdin)["apps"]}; sys.exit(0 if a["sublime-text"]["installed"] and a["flatseal"]["installed"] and not a["krita"]["installed"] else 1)' \
    && pass "get: both are shown as installed" || fail "get: both are shown as installed" "they are not"
  run repo-remove penjing repo remove sublime-text || fail "repo remove" "$(tail -2 ~/checks/repo-remove.log | tr '\n' ';')"
else fail "get: an app from its maker's repository" "$(tail -4 ~/checks/get-vendor.log | tr '\n' ';')"; fi

# An app's lock from when this machine had another name, dead: named in Health, and moved to the Trash with the profile kept.
L=~/.var/app/org.example.Locked/config/locked; mkdir -p $L && echo mine > $L/prefs
ln -sfn old-name.lan-5 $L/SingletonLock; ln -sfn 1 $L/SingletonCookie; ln -sfn /tmp/org.chromium.Chromium.gone/SingletonSocket $L/SingletonSocket
penjing checks -p health --json 2>/dev/null | grep -q 'old-name.lan' && pass "locks: Health names the app that cannot start" || fail "locks: Health names the app that cannot start" "it does not"
run app-lock penjing clean -y "lock:.var/app/org.example.Locked/config/locked" && [ ! -L $L/SingletonLock ] && [ "$(cat $L/prefs)" = mine ] && pass "locks: the dead lock is moved away" \
  || fail "locks: the dead lock is moved away" "$(tail -3 ~/checks/app-lock.log | tr '\n' ';')"

# lpf (Fedora only), the real one: an app its builder makes is found, and no window is opened for it.
if command -v dnf >/dev/null && run lpf-install sudo dnf -y install lpf; then
  B=/usr/share/lpf/packages/penjing-probe; sudo mkdir -p $B /var/lib/lpf/packages/penjing-probe
  printf 'Name: penjing-probe\nVersion: 2.0\nRelease: 1\nSummary: A probe\nLicense: MIT\n%%description\nA probe.\n%%files\n' | sudo tee $B/penjing-probe.spec >/dev/null
  run lpf-check penjing check -p lpf --json && grep -q '"available": *"2.0-1"' ~/checks/lpf-check.log && pass "lpf: an app waits to be built" \
    || fail "lpf: an app waits to be built" "$(tail -c 400 ~/checks/lpf-check.log)"
  PENJING_CALLER=agent penjing update -p lpf -y >~/checks/lpf-agent.log 2>&1 && fail "lpf: refused to an agent" "it ran" || pass "lpf: refused to an agent"
  echo OK | sudo tee /var/lib/lpf/packages/penjing-probe/state >/dev/null
  penjing check -p lpf --json 2>/dev/null | grep -q 'penjing-probe' && fail "lpf: one taken off again is not offered" "it is" || pass "lpf: one taken off again is not offered"
  run lpf-hide penjing set lpf-icons on; n="$(grep -lx 'X-Penjing-Hidden=true' ~/.local/share/applications/lpf*.desktop 2>/dev/null | wc -l)"
  run lpf-show penjing set lpf-icons off; m="$(ls ~/.local/share/applications/lpf*.desktop 2>/dev/null | wc -l)"
  [ "$n" -ge 3 ] && [ "$m" = 0 ] && pass "lpf: its icons are hidden and come back" || fail "lpf: its icons are hidden and come back" "$n hidden, $m left; $(tail -1 ~/checks/lpf-hide.log)"
  penjing set lpf-icons on >/dev/null 2>&1   # the uninstall at the end brings them back
  sudo rm -rf /usr/share/lpf/packages/penjing-probe /var/lib/lpf/packages/penjing-probe
fi

# Homebrew for real: one program made old by its folder's name, then checked, updated and its old version cleaned.
if [ "$(uname -m)" = x86_64 ] && command -v git >/dev/null && ! command -v pacman >/dev/null; then
  H=/home/linuxbrew/.linuxbrew
  sudo mkdir -p $H/bin && sudo chown -R "$(id -u)" /home/linuxbrew
  if git clone -q --depth 1 https://github.com/Homebrew/brew $H/Homebrew && ln -s ../Homebrew/bin/brew $H/bin/brew \
    && run brew-install $H/bin/brew install hello; then
    v="$(ls $H/Cellar/hello)"
    $H/bin/brew unlink -q hello >/dev/null; mv "$H/Cellar/hello/$v" $H/Cellar/hello/0.1; $H/bin/brew link -q hello >/dev/null 2>&1
    run brew-check penjing check -p brew --json && grep -q '"hello"' ~/checks/brew-check.log && pass "homebrew: an update is found, though brew is not on PATH" \
      || fail "homebrew: an update is found" "$(tail -c 400 ~/checks/brew-check.log)"
    run brew-update penjing update -p brew -y hello && [ -x "$H/Cellar/hello/$v/bin/hello" ] && [ -d $H/Cellar/hello/0.1 ] && pass "homebrew: updated, the old version kept" \
      || fail "homebrew: updated" "$(tail -3 ~/checks/brew-update.log | tr '\n' ';')"
    run brew-clean penjing clean -y brew-old && [ ! -d $H/Cellar/hello/0.1 ] && pass "homebrew: the old version is cleaned" \
      || fail "homebrew: the old version is cleaned" "$(tail -3 ~/checks/brew-clean.log | tr '\n' ';')"
  else note "homebrew" "not tested: it could not be set up here: $(tail -2 ~/checks/brew-install.log 2>/dev/null | tr '\n' ';')"; fi
fi

# The git state of a project, and a real fetch from GitHub: only what the server has moves.
rm -rf ~/gitview && git clone -q --depth 3 https://github.com/octocat/Hello-World.git ~/gitview 2>~/checks/git-clone.log && {
  git -C ~/gitview -c user.name=a -c user.email=a@example.com commit -q --allow-empty -m mine; echo x > ~/gitview/new-file
  run git-state penjing projects git
  grep -E "gitview +master +1 commit to push, 1 new file" ~/checks/git-state.log >/dev/null && pass "projects: the git state" || fail "projects: the git state" "$(grep gitview ~/checks/git-state.log)"
  h="$(git -C ~/gitview rev-parse HEAD)"; git -C ~/gitview update-ref -d refs/remotes/origin/test 2>/dev/null
  run git-fetch penjing projects fetch ~/gitview && [ "$(git -C ~/gitview rev-parse HEAD)" = "$h" ] && [ -f ~/gitview/.git/FETCH_HEAD ] && pass "projects: fetch" || fail "projects: fetch" "$(tail -3 ~/checks/git-fetch.log | tr '\n' ';')"
  rm -rf ~/gitview; }

# Tools that update themselves, each in an older version first, then updated by its own updater. rustup is here where the
# image's own Rust is too old: its stable toolchain is put back to an older one (a renamed 1.100.0).
self_update() { # name version-command: penjing offers it, updates it, and offers it no more
  local n=$1 was; was="$($2 2>/dev/null | head -1)"
  run "self-$n-check" penjing check -p self-update
  grep -q "\[$n\]" ~/checks/"self-$n-check.log" || { fail "self-update: $n is offered" "$was; $(tail -3 ~/checks/"self-$n-check.log" | tr '\n' ';')"; return; }
  run "self-$n" penjing update -p self-update -y "$n" && [ "$($2 2>/dev/null | head -1)" != "$was" ] \
    && ! penjing check -p self-update 2>/dev/null | grep -q "\[$n\]" && pass "self-update: $n ($was -> $($2 2>/dev/null | head -1))" \
    || fail "self-update: $n" "$was; $(tail -4 ~/checks/"self-$n.log" | tr '\n' ';')"
}
arch="$(uname -m)"
if curl -fsSL -m 180 -o /tmp/deno.zip "https://github.com/denoland/deno/releases/download/v2.9.5/deno-$arch-unknown-linux-gnu.zip" \
  && mkdir -p ~/.deno/bin && python3 -c 'import sys, zipfile; zipfile.ZipFile("/tmp/deno.zip").extract("deno", sys.argv[1])' ~/.deno/bin && chmod +x ~/.deno/bin/deno; then
  self_update deno "$HOME/.deno/bin/deno --version"; rm -f /tmp/deno.zip; rm -rf ~/.deno
else note "self-update: deno" "its older version could not be downloaded"; fi
if curl -fsSL -m 60 -o /tmp/codex.sh https://chatgpt.com/codex/install.sh && CODEX_NON_INTERACTIVE=1 sh /tmp/codex.sh --release 0.179.0 >~/checks/codex-install.log 2>&1; then
  self_update codex "$HOME/.local/bin/codex --version"; rm -rf ~/.codex ~/.local/bin/codex
else note "self-update: codex" "its older version could not be installed: $(tail -2 ~/checks/codex-install.log 2>/dev/null | tr '\n' ';')"; fi
rm -f /tmp/codex.sh
if command -v rustup >/dev/null; then
  if { rustup toolchain uninstall stable; rustup toolchain install --profile minimal --no-self-update 1.100.0; } >~/checks/rust-old.log 2>&1 \
    && mv ~/.rustup/toolchains/1.100.0-"$arch"-unknown-linux-gnu ~/.rustup/toolchains/stable-"$arch"-unknown-linux-gnu; then
    self_update rustup "rustc +stable --version"
  else note "self-update: rustup" "no older toolchain: $(tail -2 ~/checks/rust-old.log | tr '\n' ';')"; fi
fi

# An app whose own updater says "later" (exit 75): it waits, and the update as a whole is no failure.
mkdir -p ~/.local/bin ~/.config/penjing/apps
printf '#!/bin/sh\n[ "$1" = --check ] && { echo "installed: 1"; echo "newest: 2"; echo "Update available"; exit 0; }\necho "building needs 99 GB of free memory."\nexit 75\n' > ~/.local/bin/later-update
chmod +x ~/.local/bin/later-update
printf 'id = "later"\nname = "Later"\n[source]\nupdater = "later-update"\n[install]\nkind = "updater"\n' > ~/.config/penjing/apps/later.toml
run waits penjing update -p github-release -y later && grep -q '^Waits: Later: building needs 99 GB' ~/checks/waits.log && ! grep -q '^!!\|^Failed' ~/checks/waits.log \
  && pass "an app that cannot update now waits" || fail "an app that cannot update now waits" "$(tail -3 ~/checks/waits.log | tr '\n' ';')"
rm -f ~/.local/bin/later-update ~/.config/penjing/apps/later.toml

# What a tool left in the temporary folder: offered unticked, cleaned when named, and a folder of another name stays.
mkdir -p /tmp/node-compile-cache/v1 /tmp/my-own-work
head -c 30000000 /dev/zero > /tmp/node-compile-cache/v1/x; head -c 30000000 /dev/zero > /tmp/my-own-work/x
run temp penjing clean -y temp-node && [ ! -e /tmp/node-compile-cache ] && [ -f /tmp/my-own-work/x ] && grep -q 'Freed about' ~/checks/temp.log \
  && pass "cleanup: temporary files" || fail "cleanup: temporary files" "$(tail -3 ~/checks/temp.log | tr '\n' ';')"
rm -rf /tmp/my-own-work

# Any package: found in the repositories, installed and removed again, and one that others need refused.
if [ "$sys" = system ]; then
  run pkg-search penjing packages search sl
  grep -q '^sl ' ~/checks/pkg-search.log && pass "packages: the search finds sl" || fail "packages: search" "$(tail -3 ~/checks/pkg-search.log | tr '\n' ';')"
  run pkg-install penjing packages install sl -y
  installed_here sl && pass "packages: sl is installed" || fail "packages: install" "$(tail -4 ~/checks/pkg-install.log | tr '\n' ';')"
  run pkg-list penjing packages
  grep -q '^sl ' ~/checks/pkg-list.log && [ "$(wc -l < ~/checks/pkg-list.log)" -gt 100 ] && pass "packages: the list ($(wc -l < ~/checks/pkg-list.log))" || fail "packages: list" "$(tail -3 ~/checks/pkg-list.log | tr '\n' ';')"
  run pkg-remove penjing uninstall system:sl -y
  installed_here sl && fail "packages: remove" "$(tail -4 ~/checks/pkg-remove.log | tr '\n' ';')" || pass "packages: sl is gone again"
  penjing uninstall system:bash --dry-run >~/checks/pkg-bash.log 2>&1; grep -q "will not remove it" ~/checks/pkg-bash.log && pass "packages: bash is refused" || fail "packages: bash is refused" "$(tail -3 ~/checks/pkg-bash.log | tr '\n' ';')"
fi

# Back to an older version for real, left alone after that, and taken again: the first package here that can.
if [ "$sys" = system ] && ! command -v zypper >/dev/null; then
  old=""
  for p in ${id:-} nano less wget tmux rsync vim-common vim-minimal jq tree tzdata busybox-static bsdextrautils python3-certifi ca-certificates; do
    v="$(penjing packages older "$p" 2>/dev/null | awk 'NR == 2 && !/^No/ {print $1}')"
    [ -n "$v" ] && penjing packages older "$p" "$v" >~/checks/older-plan.log 2>&1 && { old=$p; break; }
  done
  if [ -n "$old" ]; then
    was="$(penjing packages older "$old" | sed -n '1s/.* is on \(.*\)\.$/\1/p')"
    run older-back penjing packages go-back "$old" "$v" -y
    now="$(penjing packages older "$old" | sed -n '1s/.* is on \(.*\)\.$/\1/p')"
    [ "$now" = "$v" ] && pass "older version: $old $was -> $v" || fail "older version" "$old is on $now, wanted $v: $(tail -5 ~/checks/older-back.log | tr '\n' ';')"
    penjing check -p system --json 2>/dev/null >~/checks/older-check.log
    python3 -c 'import json,sys; u=[u for u in json.load(open(sys.argv[1]))["plugins"][0]["result"]["updates"] if u["id"]==sys.argv[2]]; sys.exit(not (u and (u[0].get("left") or u[0]["available"]!=sys.argv[3])))' ~/checks/older-check.log "$old" "$was" \
      && pass "older version: Update all leaves $was alone" || fail "older version: left alone" "$(cat ~/.local/state/penjing/system-left.json 2>&1); $(grep -o "{[^{}]*\"id\": *\"$old\"[^{}]*}" ~/checks/older-check.log)"
    run older-again penjing update -p system -y "$old"
    now="$(penjing packages older "$old" | sed -n '1s/.* is on \(.*\)\.$/\1/p')"
    [ "$now" != "$v" ] && ! grep -q "\"$old\"" ~/.local/state/penjing/system-left.json && pass "older version: $old is taken again ($now)" || fail "older version: taken again" "$now; $(cat ~/.local/state/penjing/system-left.json); $(tail -4 ~/checks/older-again.log | tr '\n' ';')"
  else note "older version" "not tested: none of the packages tried can go back here ($(tail -1 ~/checks/older-plan.log 2>/dev/null))"; fi
  penjing packages older glibc >/dev/null 2>&1; penjing packages go-back bash 1.0 -y >~/checks/older-no.log 2>&1 && fail "older version: one that is not there" "it said yes" || pass "older version: one that is not there is refused"
fi

# A source that is gone (a COPR project that does not exist), said by the check and switched off through PackageKit for real.
if command -v dnf5 >/dev/null; then
  gone=copr:copr.fedorainfracloud.org:penjing-nobody:nothing
  printf '[%s]\nname=Gone\nbaseurl=https://download.copr.fedorainfracloud.org/results/penjing-nobody/nothing/fedora-$releasever-$basearch/\nenabled=1\ngpgcheck=1\nskip_if_unavailable=1\n' "$gone" | sudo tee /etc/yum.repos.d/gone.repo >/dev/null
  run gone-check penjing check -p system
  grep -q "A source is gone: Gone: COPR has no project penjing-nobody/nothing any more" ~/checks/gone-check.log && pass "gone source: the check names it" || fail "gone source: the check names it" "$(tail -4 ~/checks/gone-check.log | tr '\n' ';')"
  run gone-off penjing repo off "$gone"
  dnf -q repo list --enabled </dev/null 2>/dev/null | grep -q "$gone" && fail "gone source: switched off" "$(tail -4 ~/checks/gone-off.log | tr '\n' ';')" || pass "gone source: switched off"
  run gone-again penjing check -p system
  grep -q "A source is gone" ~/checks/gone-again.log && fail "gone source: quiet once it is off" "$(tail -4 ~/checks/gone-again.log | tr '\n' ';')" || pass "gone source: quiet once it is off"
  sudo rm -f /etc/yum.repos.d/gone.repo

  # A kernel update that takes the oldest kernel away. Two are kept here, so an old one beside the running one is enough.
  new="$(dnf -q list --showduplicates kernel-core </dev/null 2>/dev/null | awk '$1 ~ /^kernel-core\./ {print $2}' | sort -uV)"
  oldest="$(head -1 <<<"$new")"; newest="$(tail -1 <<<"$new")"; running="$(uname -r)"; running="${running%.*}"
  if [ "$oldest" != "$running" ] && [ "$newest" != "$running" ] && [ "$oldest" != "$newest" ]; then
    sudo mkdir -p /etc/dnf/libdnf5.conf.d; printf '[main]\ninstallonly_limit=2\n' | sudo tee /etc/dnf/libdnf5.conf.d/90-two.conf >/dev/null
    run kernel-old sudo dnf -y -q install "kernel-core-$oldest" "kernel-modules-core-$oldest"
    run kernel-update penjing update -p system -y kernel-core
    have="$(rpm -q --qf '%{version}-%{release}\n' kernel-core | sort -V | tr '\n' ' ')"
    [ "$have" = "$running $newest " ] && pass "kernel update: the oldest goes ($oldest), the running one stays" || fail "kernel update" "have: $have, wanted: $running $newest; $(tail -4 ~/checks/kernel-update.log | tr '\n' ';')"
  else note "kernel update" "not tested: running $running, offered $(tr '\n' ' ' <<<"$new")"; fi
fi

# Penjing's own update, as the window's button does it, from the real COPR repository: it also holds source packages, so
# the name alone fits two, and 0.3.8 waited for ever there. The version before the newest is installed first. (The penjing
# that runs the update is this checkout's, in the home folder.)
if command -v dnf >/dev/null && sudo dnf -y -q install 'dnf5-command(copr)' >/dev/null 2>&1 && sudo dnf -y copr enable avtak/penjing >/dev/null 2>&1; then
  older="$(sudo dnf -q repoquery --arch "$(uname -m)" --qf '%{version}-%{release}\n' penjing 2>/dev/null | sort -uV | tail -n 2 | head -n 1)"
  if run own-install sudo dnf -y -q install "penjing-$older"; then
    run own-check penjing check -p system   # as the window does before it shows the button
    run own-update timeout 300 penjing update -p system -y penjing; rc=$?
    now="$(rpm -q --qf '%{version}-%{release}' penjing)"
    [ "$rc" = 0 ] && [ "$now" != "$older" ] && pass "own update: $older -> $now" || fail "own update" "exit $rc, still $now: $(tail -4 ~/checks/own-update.log | tr '\n' ';')"
    sudo dnf -y -q remove penjing >/dev/null 2>&1
  else fail "own update" "could not install $older first: $(tail -2 ~/checks/own-install.log | tr '\n' ';')"; fi
  sudo dnf -y copr remove avtak/penjing >/dev/null 2>&1
fi

# A menu entry whose program is gone is offered; the projects map finds a project and its Node version.
mkdir -p ~/.local/share/applications
printf '[Desktop Entry]\nType=Application\nName=Ghost\nExec=/opt/nothing/ghost %%U\n' > ~/.local/share/applications/ghost.desktop
penjing clean -p menu-entries --dry-run --json >~/checks/menu-entries.log 2>~/checks/menu-entries.err
grep -q '"menu-entry:apps/ghost.desktop"' ~/checks/menu-entries.log && pass "cleanup: a menu entry whose program is gone is offered" || fail "menu entries" "$(head -c 300 ~/checks/menu-entries.log)"
if command -v git >/dev/null; then
  mkdir -p ~/proj && git -C ~/proj init -q && echo 20 > ~/proj/.nvmrc
  penjing projects --json >~/checks/projects.log 2>~/checks/projects.err
  python3 - ~/checks/projects.log <<'PY' && pass "projects: a project and its Node version are found" || fail "projects" "$(head -c 300 ~/checks/projects.log)"
import json, sys
d = json.load(open(sys.argv[1]))
p = [x for x in d["projects"] if x["path"].endswith("/proj")]
sys.exit(0 if p and any("Node" in e["label"] for e in p[0]["envs"]) else 1)
PY
else note projects "git is not installed here"; fi

n="$(printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | penjing mcp 2>/dev/null | python3 -c 'import json,sys; ls=[json.loads(l) for l in sys.stdin]; print(len(ls[-1]["result"]["tools"]))' 2>/dev/null)"
[ "$n" = 21 ] && pass "mcp (21 tools)" || fail mcp "tools: ${n:-none}"

run history penjing history
grep -qE "done +penjing (update|clean|add|setup|uninstall)" ~/checks/history.log && pass "history records changes" || fail history "$(head -3 ~/checks/history.log | tr '\n' ';')"

missing="$(ldd "$HOME/.local/bin/penjing-cui" 2>/dev/null | grep 'not found' | tr -s ' ' | tr '\n' ';')"
[ -z "$missing" ] && pass "window: all libraries present" || fail "window libraries" "$missing"
[ -f "$HOME/.local/share/applications/app.penjing.Penjing.desktop" ] && pass "launcher installed" || fail launcher "no .desktop file"

# German: the same answers as in English.
if locale -a 2>/dev/null | grep -qi '^de_DE.utf'; then
  # Names, not only their number: a difference says which. Each check fetches the lists anew, and a distribution may
  # publish something between the two: English once more then, and German must agree with one of them.
  waiting() { python3 -c 'import json,sys
v = [(p["plugin"], p.get("result") or {}) for p in json.load(sys.stdin)["plugins"]]
print(len(v), "sources")
print(*sorted(":".join((i, k, u["id"])) for i, r in v for k in ("updates", "held") for u in r.get(k, [])), sep="\n")'; }
  english() { LC_ALL=C.UTF-8 penjing check --json 2>/dev/null | waiting; }
  en="$(english)"
  de="$(LC_ALL=de_DE.UTF-8 LANG=de_DE.UTF-8 LANGUAGE=de penjing check --json 2>/dev/null | waiting)"
  differ="$(diff <(echo "$en") <(echo "$de") | grep '^[<>]' | head -5 | tr '\n' ' ')"
  if [ -n "$differ" ]; then note "German: differs from the English check before it" "$differ"; en="$(english)"; fi
  if [ -n "$en" ] && [ "$en" = "$de" ]; then pass "German: same updates as English ($(grep -c ':updates:' <<<"$de"), and $(grep -c ':held:' <<<"$de") held back)"
  else fail German "$(diff <(echo "$en") <(echo "$de") | grep '^[<>]' | head -8 | tr '\n' ' ')"; fi
else note German "no de_DE locale in this image"; fi

# Update reminders: the timer files are installed (never turned on by an install), the quiet check runs without a
# desktop and without a password, and the switch reports off.
[ -f ~/.local/share/systemd/user/penjing-remind.timer ] && [ -f ~/.local/share/systemd/user/penjing-remind.service ] && pass "reminder timer files installed" || fail "reminder timer files" "not in ~/.local/share/systemd/user"
run remind timeout 300 penjing remind; rc=$?
[ "$rc" = 0 ] && pass "penjing remind runs quietly" || fail "penjing remind" "exit $rc (124: timed out): $(tail -2 ~/checks/remind.log | tr '\n' ';')"
penjing remind status --json 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); sys.exit(0 if d["on"] is False else 1)' && pass "reminders are off until turned on" || fail "reminders status" "$(penjing remind status --json 2>&1 | head -c 200)"

# Uninstall, then purge: nothing of penjing left in the home folder.
cd ~/penjing-src && run uninstall make uninstall && pass uninstall || fail uninstall "$(tail -2 ~/checks/uninstall.log | tr '\n' ';')"
left="$(ls ~/.local/bin/penjing ~/.local/bin/penjing-cui ~/.local/share/penjing ~/.local/share/applications/app.penjing.Penjing.desktop ~/.local/share/systemd/user/penjing-remind.timer ~/.local/share/systemd/user/penjing-remind.service 2>/dev/null | tr '\n' ' ')"
left="$left$(grep -lx 'X-Penjing-Hidden=true' ~/.local/share/applications/lpf*.desktop 2>/dev/null | tr '\n' ' ')"
[ -z "$left" ] && pass "uninstall left no program files" || fail "uninstall left" "$left"
sudo "$HOME/penjing-src/helper/install.sh" --remove >/dev/null 2>&1 && pass "root helper removed" || fail "root helper remove" "see helper"
run purge make purge
left="$(ls -d ~/.config/penjing ~/.local/state/penjing 2>/dev/null | tr '\n' ' ')"
[ -z "$left" ] && pass "purge removed settings and history" || fail "purge left" "$left"
