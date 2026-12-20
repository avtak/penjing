#!/usr/bin/env bash
# Penjing from an apt repository in a fresh Debian or Ubuntu container, as root, with the README's own steps:
#
#   test/distros/apttest.sh <address of the repository> <version> [<address of a tampered copy>]
#
# Installs, runs and removes it. With a tampered copy: apt must refuse that one. One line per check, as pkgtest.sh.
set -uo pipefail
[ "$(id -u)" = 0 ] && { [ -e /run/.containerenv ] || [ -e /.dockerenv ]; } || { echo "only as root in a throwaway container" >&2; exit 2; }
url="${1:?address}"; want="${2:?version}"; bad_url="${3:-}"; log="$(mktemp)"; bad=0
export DEBIAN_FRONTEND=noninteractive
check() { # name command...
  local n=$1; shift
  if "$@" >"$log" 2>&1; then echo "PASS $n"; else echo "FAIL $n: $(tail -n 4 "$log" | tr '\n' ';')"; bad=1; fi
}
apt-get update -q >/dev/null && apt-get install -y -q curl ca-certificates >/dev/null 2>&1
add() { # address
  install -d /etc/apt/keyrings &&
    curl -fsSL -o /etc/apt/keyrings/penjing.asc "$url/penjing.asc" && chmod 644 /etc/apt/keyrings/penjing.asc &&
    echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/penjing.asc] $1 stable main" > /etc/apt/sources.list.d/penjing.list
}
# Only this repository's lists (List-Cleanup=0 keeps the system's), and any warning about it is an error.
update() { apt-get update -q -o APT::Get::List-Cleanup=0 -o Dir::Etc::sourcelist=/etc/apt/sources.list.d/penjing.list -o Dir::Etc::sourceparts=- -o APT::Update::Error-Mode=any; }
if [ -n "$bad_url" ]; then
  add "$bad_url"
  # For the right reason, not because the address does not answer.
  refuses() {
    local said; if said="$(update 2>&1)"; then echo "apt took it"; return 1; fi
    # A changed list can also compress to another size, and apt then says that before it looks at the checksum.
    echo "$said"; grep -qE "Hash Sum mismatch|File has unexpected size" <<<"$said" && ! apt-cache policy penjing | grep -q "Candidate: [0-9]"
  }
  check "apt refuses a changed list" refuses
fi
check "add the repository" add "$url"
check "apt update takes it, with no warning" update
check "install" apt-get install -y -q penjing
says_version() { penjing --version; penjing --version | grep -qF "$want"; }
check "penjing says $want" says_version
check "sources are listed" penjing plugins
from_here() { apt-cache policy penjing; apt-cache policy penjing | grep -qF "$url"; }
check "it came from the repository" from_here
check "remove" apt-get remove -y -q penjing
gone() { ! ls -d /usr/bin/penjing /usr/share/penjing 2>/dev/null; }
check "nothing of it left" gone
exit $bad
