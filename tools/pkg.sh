#!/usr/bin/env bash
# The .deb and .rpm, from a built checkout (make build first), into dist/ next to tools/dist.sh's tarball:
#   dist/penjing_<version>_amd64.deb   dist/penjing-<version>-1.x86_64.rpm   and dist/SHA256SUMS for everything.
# On an ARM machine: _arm64.deb and .aarch64.rpm. Each processor's files are built on its own kind of machine.
# The files are laid out by install.sh itself (into a staging folder, prefix /usr), so the packages hold exactly
# what ./install.sh --prefix /usr would. Needs dpkg-deb and rpmbuild (Debian: apt install rpm). Like the tarball,
# build it on the oldest system it should run on (the release workflow: Debian 12).
set -euo pipefail
cd "$(dirname "$0")/.."
ver="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
for t in dpkg-deb rpmbuild; do command -v "$t" >/dev/null || { echo "$t is needed (Debian: apt install dpkg-dev rpm)" >&2; exit 1; }; done
work="$(mktemp -d)"; trap 'rm -rf -- "$work"' EXIT
root="$work/root"

# 1. The tree, as install.sh lays it out under /usr.
./install.sh --no-build --prefix "$root/usr" >/dev/null
# Paths written into files name the staging folder: make them /usr. Drop what only a home install uses, and the
# caches the desktop tools wrote there (the package's triggers make the real ones).
sed -i "s#$root##g" "$root/usr/share/applications/app.penjing.Penjing.desktop" "$root"/usr/lib/systemd/user/penjing-remind.*
rm -f "$root/usr/share/penjing/installed-files" "$root/usr/share/applications/mimeinfo.cache" \
  "$root/usr/share/icons/hicolor/icon-theme.cache"
! grep -rl --binary-files=without-match "$work" "$root" || { echo "a file still names the staging folder" >&2; exit 1; }
install -d "$root/usr/share/doc/penjing"
install -m 644 README.md CHANGELOG.md SECURITY.md TRADEMARKS.md THIRD-PARTY-NOTICES LICENSE "$root/usr/share/doc/penjing/"
# The window has CUI built in (and its fonts, icons and the Rust crates): their notices travel with every copy.
install -m 644 ui-cui-rs/third_party/cui/LICENSE "$root/usr/share/doc/penjing/LICENSE.CUI"

summary="Update everything on your laptop, and look after it"
read -r -d '' about <<'TEXT' || true
Penjing updates a Linux laptop from every source in one list: system
packages, Flatpak, Snap, developer tools, apps from GitHub releases and
vendor feeds, and firmware. It also looks after it: cleanup with a dry run
first, storage, memory, startup apps, the battery charge limit, health
checks and a backup check. A window, a command (penjing) and an MCP server
for AI agents. The optional root helper: sudo /usr/share/penjing/helper/install.sh
TEXT
mkdir -p dist

# 2. The .deb (Debian 12, Ubuntu 24.04 and newer). PackageKit's command: pkcon in packagekit-tools, or pkgcli, which newer
# packagekit packages bring themselves (Ubuntu 26.04 has no packagekit-tools any more).
deb="$work/deb"; cp -a "$root" "$deb"; mkdir -p "$deb/DEBIAN"
{
  echo "Package: penjing"
  echo "Version: $ver"
  echo "Architecture: $(dpkg --print-architecture)"
  echo "Maintainer: avtak <45354976+avtak@users.noreply.github.com>"
  echo "Depends: python3 (>= 3.11), packagekit, packagekit-tools | packagekit (>= 1.3.4), pkexec, curl, gpg, gpgv, libglib2.0-bin, libx11-6, libc6 (>= 2.36)"
  echo "Recommends: jq, python3-gi, libnotify-bin"
  echo "Suggests: gnome-shell-extension-appindicator"
  echo "Section: admin"
  echo "Priority: optional"
  echo "Homepage: https://github.com/avtak/penjing"
  echo "Installed-Size: $(du -sk "$root" | cut -f1)"
  echo "Description: $summary"
  sed 's/^/ /' <<<"$about"
} > "$deb/DEBIAN/control"
{ echo "Penjing is under the GPL-3.0-or-later, below. The licences of what it contains (CUI, fonts, icons, Rust crates)"
  echo "are in /usr/share/doc/penjing/THIRD-PARTY-NOTICES."; echo; cat LICENSE; } > "$deb/usr/share/doc/penjing/copyright"
debfile="dist/penjing_${ver}_$(dpkg --print-architecture).deb"
dpkg-deb --root-owner-group -Zxz --build "$deb" "$debfile" >/dev/null

# 3. The .rpm (Fedora, openSUSE). Prebuilt files, so no build steps and no debug package. Dependencies by file,
# not package name: they differ between distributions (openSUSE's pkexec is its own package).
arch="$(uname -m)"
cat > "$work/penjing.spec" <<SPEC
%define debug_package %{nil}
%define __os_install_post %{nil}
%define _build_id_links none
Name: penjing
Version: $ver
Release: 1
Summary: $summary
License: GPL-3.0-or-later
URL: https://github.com/avtak/penjing
Requires: python3 >= 3.11
Requires: (/usr/bin/pkcon or /usr/bin/pkgcli)
Requires: /usr/bin/pkexec
Requires: /usr/bin/curl
Requires: /usr/bin/gpg
Requires: /usr/bin/gio
Recommends: /usr/bin/jq
Recommends: python3-gobject
Recommends: /usr/bin/notify-send
Suggests: gnome-shell-extension-appindicator
%description
$about
%install
cp -a $root/. %{buildroot}/
%files
/usr/bin/penjing
/usr/bin/penjing-cui
/usr/bin/penjing-tray
/usr/share/penjing
/usr/share/applications/app.penjing.Penjing.desktop
/usr/share/icons/hicolor/scalable/apps/app.penjing.Penjing.svg
/usr/share/metainfo/app.penjing.Penjing.metainfo.xml
/usr/lib/systemd/user/penjing-remind.service
/usr/lib/systemd/user/penjing-remind.timer
%doc /usr/share/doc/penjing
SPEC
rpmbuild -bb --quiet --define "_topdir $work/rpm" --target "$arch" "$work/penjing.spec" >/dev/null
cp "$work/rpm/RPMS/$arch/penjing-$ver-1.$arch.rpm" dist/

(cd dist && sha256sum ./*.tar.gz ./*.deb ./*.rpm | sed 's# \./# #' > SHA256SUMS)
ls dist/
