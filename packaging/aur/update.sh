#!/usr/bin/env bash
# The AUR files for a published release: packaging/aur/update.sh <version> <its SHA256SUMS> <folder>
# Writes PKGBUILD and .SRCINFO with that version and the checksums of the published files into the folder.
# .github/workflows/publish.yml runs it for each release, checks the result in Arch and pushes it to the AUR.
# pkgrel: the same version published again (a fix of the PKGBUILD itself) needs a higher one: raise it in the PKGBUILD
# and the .SRCINFO here, with pkgver set to that version. A new version starts at 1.
set -euo pipefail
ver="${1:?the version, like 0.3.5}"; sums="${2:?the SHA256SUMS of the release}"; out="${3:?the folder to write to}"
here="$(cd "$(dirname "$0")" && pwd)"
[[ "$ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not a version: $ver" >&2; exit 1; }
file="penjing-$ver-x86_64-linux.tar.gz"
tarball="$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$sums")"
[[ "$tarball" =~ ^[0-9a-f]{64}$ ]] || { echo "no single checksum for $file in $sums" >&2; exit 1; }
list="$(sha256sum < "$sums" | cut -d' ' -f1)"
old="$(sed -n 's/^pkgver=//p' "$here/PKGBUILD")"
rel="$(sed -n 's/^pkgrel=//p' "$here/PKGBUILD")"
[ "$old" = "$ver" ] || rel=1
mkdir -p "$out"
sed -e "s/^pkgver=.*/pkgver=$ver/" -e "s/^pkgrel=.*/pkgrel=$rel/" \
  -e "s/^sha256sums=('[0-9a-f]*'/sha256sums=('$tarball'/" \
  -e "s/^            '[0-9a-f]\{64\}')/            '$list')/" "$here/PKGBUILD" > "$out/PKGBUILD"
awk -v old="$old" -v ver="$ver" -v rel="$rel" -v a="$tarball" -v b="$list" '
  $1 == "pkgver" { print "\tpkgver = " ver; next }
  $1 == "pkgrel" { print "\tpkgrel = " rel; next }
  $1 == "sha256sums" { print "\tsha256sums = " (n++ ? b : a); next }
  # Left to right, each place once: 0.3.50 holds 0.3.5, so looking again from the start would never end.
  $1 == "source" { done = ""; rest = $0
    while ((i = index(rest, old)) > 0) { done = done substr(rest, 1, i - 1) ver; rest = substr(rest, i + length(old)) }
    $0 = done rest }
  { print }' "$here/.SRCINFO" > "$out/.SRCINFO"
for f in PKGBUILD .SRCINFO; do
  grep -q "$tarball" "$out/$f" && grep -q "$list" "$out/$f" || { echo "$f did not take the checksums" >&2; exit 1; }
done
