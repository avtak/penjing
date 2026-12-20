#!/usr/bin/env bash
# The .deb or .rpm in a fresh container, as root: install it with its dependencies, run it, look for missing
# libraries, remove it, and see that nothing of it stays. For a throwaway container only (.github/workflows/vm.yml).
#
#   test/distros/pkgtest.sh <folder with the packages>
#
# One line per check, "PASS name" or "FAIL name: why"; exits 1 when one failed.
set -uo pipefail
[ "$(id -u)" = 0 ] && { [ -e /run/.containerenv ] || [ -e /.dockerenv ]; } || { echo "only as root in a throwaway container" >&2; exit 2; }
dir="$(cd "${1:?folder with the packages}" && pwd)"; log="$(mktemp)"; bad=0
rpm="$(uname -m)"; case "$rpm" in aarch64) deb=arm64 ;; *) deb=amd64 ;; esac   # this machine's, as the files name it
check() { # name command...
  local n=$1; shift
  if "$@" >"$log" 2>&1; then echo "PASS $n"; else echo "FAIL $n: $(tail -n 4 "$log" | tr '\n' ';')"; bad=1; fi
}
if command -v apt-get >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -q >/dev/null
  check "install the .deb" apt-get install -y -q "$dir"/penjing_*_"$deb".deb
  remove=(apt-get remove -y -q penjing)
elif command -v zypper >/dev/null; then
  check "install the .rpm" zypper -n --no-gpg-checks install --allow-unsigned-rpm "$dir"/penjing-*."$rpm".rpm
  remove=(zypper -n remove penjing)
else
  check "install the .rpm" dnf install -y -q --nogpgcheck "$dir"/penjing-*."$rpm".rpm
  remove=(dnf remove -y -q penjing)
fi
if ls "$dir"/penjing_*_"$deb".deb >/dev/null 2>&1; then want="$(basename "$(ls "$dir"/penjing_*_"$deb".deb)" | cut -d_ -f2)"
else want="$(basename "$(ls "$dir"/penjing-*."$rpm".rpm)" | sed 's/^penjing-\([^-]*\)-.*/\1/')"; fi   # the version: the .deb's, or the rpm's (COPR's has .fc45 in it)
says_version() { penjing --version; penjing --version | grep -qF "$want"; }
check "penjing says $want" says_version
check "sources are listed" penjing plugins
# A container has no system services, so only that the dry run answers, not what it finds.
check "cleanup dry run" penjing clean --dry-run
libraries() { local b; for b in penjing penjing-cui penjing-tray; do ldd "/usr/bin/$b" || return 1; done | tee /dev/stderr | { ! grep -q 'not found'; }; }
check "window and tray: all libraries present" libraries
check "programs Penjing calls are there" sh -c 'for p in curl gpg gio pkexec python3; do command -v $p || { echo "no $p"; exit 1; }; done'
check "remove" "${remove[@]}"
gone() { ! ls -d /usr/bin/penjing /usr/bin/penjing-cui /usr/bin/penjing-tray /usr/share/penjing /usr/share/applications/app.penjing.Penjing.desktop /usr/lib/systemd/user/penjing-remind.* 2>/dev/null; }
check "nothing of it left" gone
exit $bad
