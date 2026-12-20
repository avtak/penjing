#!/bin/bash
# Installs penjing's root helper and its polkit actions. Run once with sudo:
#   sudo <prefix>/share/penjing/helper/install.sh            install or update (shows the SHA-256 sums, asks y/N)
#   sudo <prefix>/share/penjing/helper/install.sh --yes      the same without asking, for scripts
#   sudo <prefix>/share/penjing/helper/install.sh --remove   take the helper, its policy and its rules out again
#                                                           (vendor repositories and the charge limit it set stay)
# (<prefix> is where penjing is installed, ~/.local by default; in a source checkout: sudo helper/install.sh)
# It also installs repos/vendors.toml, root-owned: the only vendors whose repositories the add-repo job adds.
set -eu
yes=0; remove=0
for a in "$@"; do
  case "$a" in
    --yes|-y) yes=1 ;;
    --remove) remove=1 ;;
    *) echo "Unknown option $a. Options: --yes, --remove." >&2; exit 1 ;;
  esac
done
[ "$(id -u)" = 0 ] || { echo "Run it with sudo." >&2; exit 1; }
# The helper is reached only through pkexec; Ubuntu, Debian and openSUSE ship it as its own package.
command -v pkexec >/dev/null || { echo "pkexec is not installed. Install it first (Ubuntu, Debian, openSUSE: package pkexec; Fedora, Arch: polkit)." >&2; exit 1; }
here="$(cd "$(dirname "$0")" && pwd)"
BIN=/usr/local/libexec/penjing-root
POLICY=/usr/share/polkit-1/actions/org.penjing.policy
VENDORS=/usr/local/share/penjing/vendors.toml
RULES=/etc/polkit-1/rules.d/50-penjing.rules
if [ $remove = 1 ]; then
  rm -f "$BIN" "$POLICY" "$RULES" "$VENDORS"
  rmdir /usr/local/share/penjing 2>/dev/null || true
  echo "Removed the helper, its polkit actions, the no-password rule and the vendor list. penjing asks for the password again with the plain dialog."
  # What the helper did earlier stays: it is the system's now, and taking a repository away would stop its updates.
  left="$(ls -d /etc/apt/sources.list.d/penjing-*.sources /etc/yum.repos.d/penjing-*.repo /etc/zypp/repos.d/penjing-*.repo /etc/systemd/system/penjing-battery-limit.service 2>/dev/null || true)"
  if [ -n "$left" ]; then
    echo "Left as they are (remove them yourself if you want them gone):"
    echo "$left" | sed 's/^/  /'
    echo "  A vendor repository (penjing-NAME) goes with 'penjing repo remove NAME', which needs the helper: do that before --remove."
  fi
  exit 0
fi
# The source folder is the user's: anything running as the user could change these files. Copy them
# into a folder only root can write first, show their SHA-256 sums, and install exactly those copies,
# so what is checked is what gets installed (safety review, 16.11.2026). This script itself is started from that
# folder too: it cannot vouch for itself. From a .deb or .rpm it lies in /usr/share, where only root can change it.
# In /run (root-owned), not $TMPDIR: under sudo -E that could be a folder the user can write.
tmp="$(mktemp -d -p /run penjing-install.XXXXXX)"
trap 'rm -rf -- "$tmp"' EXIT
cp -- "$here/penjing-root" "$tmp/penjing-root"
cp -- "$here/org.penjing.policy" "$tmp/org.penjing.policy"
cp -- "$here/../repos/vendors.toml" "$tmp/vendors.toml"
echo "About to install as root, from $here:"
(cd "$tmp" && sha256sum penjing-root org.penjing.policy vendors.toml) | sed 's/^/  /'
echo "Install only if they match the sums of the version you reviewed (sha256sum helper/penjing-root helper/org.penjing.policy repos/vendors.toml, run when you reviewed it)."
if [ $yes = 0 ]; then
  if [ -t 0 ]; then
    read -r -p "Install these? [y/N] " ans
    case "$ans" in y|Y|yes|Yes) ;; *) echo "Nothing installed."; exit 1 ;; esac
  else
    echo "Not on a terminal: run it with --yes to install without asking." >&2; exit 1
  fi
fi
install -D -o root -g root -m 755 "$tmp/penjing-root" "$BIN"
install -D -o root -g root -m 644 "$tmp/org.penjing.policy" "$POLICY"
install -D -o root -g root -m 644 "$tmp/vendors.toml" "$VENDORS"
echo "Installed $BIN, $POLICY and $VENDORS."
if [ -e "$RULES" ]; then
  echo "Your Security choice stays: the jobs it lets run without a password still do (the gear button, Security, to change it)."
else
  echo "Every job still asks for the password. Choose otherwise in the penjing window: the gear button, Security."
fi
