# Penjing for COPR (Fedora). Made by packaging/copr/srpm.sh, which vendors the Rust crates of both crates into
# penjing-<version>-vendor.tar.xz. The build needs no network. The installed files are those of tools/pkg.sh's .rpm.
# Raise this (only) for a packaging fix of the same version: 1, then 2, ... The release tag's version comes from the
# build, not from this file.
%global release_number 2
%global debug_package %{nil}
# Fedora's RUSTFLAGS would override the release profiles of both Cargo.toml files: debug data kept, optimised for speed.
# That made 88 MB of 7 (the first COPR build, 19.12.2026). The C code keeps Fedora's flags.
%global build_rustflags %{nil}
%global _build_id_links none
# As tools/pkg.sh: the programs are copied as built (no stripping, no byte-compiled plugins).
%global __os_install_post %{nil}

Name:           penjing
Version:        %{penjing_version}
Release:        %{release_number}%{?dist}
Summary:        Update everything on your laptop, and look after it
# Penjing and the programs it contains: GPL-3.0-or-later. The crates (MIT or Apache-2.0, Unlicense, Unicode-3.0),
# CUI (MIT), the fonts (OFL-1.1) and the icons (ISC): the list is in THIRD-PARTY-NOTICES.
License:        GPL-3.0-or-later AND MIT AND Apache-2.0 AND ISC AND OFL-1.1 AND Unicode-3.0 AND Unlicense
URL:            https://github.com/avtak/penjing
Source0:        penjing-%{version}.tar.gz
Source1:        penjing-%{version}-vendor.tar.xz

BuildRequires:  cargo >= 1.89
BuildRequires:  rust >= 1.89
BuildRequires:  gcc
BuildRequires:  libX11-devel
# For the tests (%%check): they run the plugins, and those call these.
BuildRequires:  python3 >= 3.11
BuildRequires:  /usr/bin/gio
BuildRequires:  /usr/bin/git
BuildRequires:  /usr/bin/curl
BuildRequires:  /usr/bin/gpg

Requires:       python3 >= 3.11
Requires:       (/usr/bin/pkcon or /usr/bin/pkgcli)
Requires:       /usr/bin/pkexec
Requires:       /usr/bin/curl
Requires:       /usr/bin/gpg
Requires:       /usr/bin/gio
Recommends:     /usr/bin/jq
Recommends:     python3-gobject
Recommends:     /usr/bin/notify-send
Suggests:       gnome-shell-extension-appindicator

%description
Penjing updates a Linux laptop from every source in one list: system
packages, Flatpak, Snap, developer tools, apps from GitHub releases and
vendor feeds, and firmware. It also looks after it: cleanup with a dry run
first, storage, memory, startup apps, the battery charge limit, health
checks and a backup check. A window, a command (penjing) and an MCP server
for AI agents. The optional root helper: sudo /usr/share/penjing/helper/install.sh

%prep
%setup -q -n penjing-%{version} -a 1

%build
cargo build --release --frozen --offline
(cd ui-cui-rs && cargo build --release --frozen --offline)

%check
# No network and no display in a COPR build. One test starts a local proxy and connects to 127.0.0.1, which needs
# the loopback interface up: a build chroot has it down. It is skipped here and runs in the tests of the repository.
# Both sets run to their end, so one build log names everything that fails.
bad=0
cargo test --release --frozen --offline --no-fail-fast -- --skip the_proxy_refuses_local_destinations \
  --skip a_bad_inrelease_falls_back_to_a_good_release_pair_only || bad=1
# That one first makes a signing key, and in a fresh Fedora 44 gpg's agent often does not answer (COPR and the VM round,
# 19.12.2026). Penjing itself only checks signatures, which needs no agent. So: up to five tries, and if gpg never made
# a key, the test could not run, which is no fault of the package. Any other failure fails the build.
for try in 1 2 3 4 5; do
  if cargo test --release --frozen --offline --test apt_signature > apt_signature.log 2>&1; then cat apt_signature.log; break; fi
  cat apt_signature.log
  grep -q "key generation failed: No agent running" apt_signature.log || { bad=1; break; }
  echo "apt_signature: try $try, gpg made no key"; sleep 3
done
(cd ui-cui-rs && cargo test --release --frozen --offline --no-fail-fast) || bad=1
[ "$bad" = 0 ]

%install
./install.sh --no-build --prefix %{buildroot}/usr >/dev/null
# Paths written into files name the build root: make them /usr. Drop the install list and the caches the desktop
# tools wrote there (the packaging makes the real ones).
sed -i "s#%{buildroot}##g" %{buildroot}/usr/share/applications/app.penjing.Penjing.desktop \
  %{buildroot}/usr/lib/systemd/user/penjing-remind.*
rm -f %{buildroot}/usr/share/penjing/installed-files %{buildroot}/usr/share/applications/mimeinfo.cache \
  %{buildroot}/usr/share/icons/hicolor/icon-theme.cache
if grep -rlI -- "%{buildroot}" %{buildroot}; then
  echo "a file still names the build root" >&2
  exit 1
fi
install -d %{buildroot}/usr/share/doc/penjing
install -m 644 README.md CHANGELOG.md SECURITY.md TRADEMARKS.md THIRD-PARTY-NOTICES LICENSE %{buildroot}/usr/share/doc/penjing/
install -m 644 ui-cui-rs/third_party/cui/LICENSE %{buildroot}/usr/share/doc/penjing/LICENSE.CUI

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

%changelog
