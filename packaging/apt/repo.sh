#!/usr/bin/env bash
# The apt repository: packaging/apt/repo.sh <folder to write> <public key> <.deb>...
# A signed static repository of the release's own .deb files, for Debian and Ubuntu, for any web server:
#   <folder>/penjing.asc                    the public key, which users put in /etc/apt/keyrings
#   <folder>/dists/stable/InRelease ...     the signed lists
#   <folder>/pool/penjing_<version>_amd64.deb, _arm64.deb   one list per processor the .debs are for
# Signs with the secret key in GNUPGHOME. It must be the one of the public key given (packaging/apt/penjing.asc): users
# have that one, and another key would lock them out. Needs apt-ftparchive (apt-utils), dpkg-deb, gpg and gpgv.
set -euo pipefail
out="${1:?the folder to write}"; pub="${2:?the public key}"; shift 2
[ $# -gt 0 ] || { echo "no .deb given" >&2; exit 1; }
[ ! -e "$out" ] || { echo "$out is there already" >&2; exit 1; }
for t in apt-ftparchive dpkg-deb gpg gpgv; do command -v "$t" >/dev/null || { echo "$t is needed" >&2; exit 1; }; done
fpr() { awk -F: '$1 == "fpr" { print $10; exit }'; }
want="$(gpg --batch --quiet --show-keys --with-colons "$pub" | fpr)"
have="$(gpg --batch --quiet --list-secret-keys --with-colons | fpr)"
[ -n "$want" ] && [ "$want" = "$have" ] || { echo "the signing key is not the one of $pub" >&2; exit 1; }

mkdir -p "$out/pool"
for deb in "$@"; do
  [ "$(dpkg-deb -f "$deb" Package)" = penjing ] || { echo "$deb is not penjing" >&2; exit 1; }
  arch="$(dpkg-deb -f "$deb" Architecture)"
  # apt-ftparchive sorts them into the lists by the end of their names, so the name must say what is inside.
  [[ "$deb" == *_"$arch".deb ]] || { echo "$deb is for $arch" >&2; exit 1; }
  install -m 644 "$deb" "$out/pool/"
  mkdir -p "$out/dists/stable/main/binary-$arch"
done
install -m 644 "$pub" "$out/penjing.asc"
cd "$out"
arches=()
for lists in dists/stable/main/binary-*; do
  arch="${lists##*-}"; arches+=("$arch")
  apt-ftparchive --arch "$arch" packages pool > "$lists/Packages"
  grep -q '^Package: penjing$' "$lists/Packages" || { echo "the list for $arch is empty" >&2; exit 1; }
  gzip -9kn "$lists/Packages"; xz -9k "$lists/Packages"
  # The lists under their checksums too: apt asks for them by it, so a web cache cannot hand out a mixed set.
  mkdir -p "$lists/by-hash/SHA256"
  for f in "$lists"/Packages "$lists"/Packages.gz "$lists"/Packages.xz; do
    cp "$f" "$lists/by-hash/SHA256/$(sha256sum < "$f" | cut -d' ' -f1)"
  done
done
apt-ftparchive \
  -o APT::FTPArchive::Release::Origin=Penjing -o APT::FTPArchive::Release::Label=Penjing \
  -o APT::FTPArchive::Release::Suite=stable -o APT::FTPArchive::Release::Codename=stable \
  -o APT::FTPArchive::Release::Architectures="${arches[*]}" -o APT::FTPArchive::Release::Components=main \
  -o APT::FTPArchive::Release::Acquire-By-Hash=yes -o APT::FTPArchive::Release::MD5=no -o APT::FTPArchive::Release::SHA1=no \
  release dists/stable > "$OLDPWD/.Release.$$"
mv "$OLDPWD/.Release.$$" dists/stable/Release
sign() { gpg --batch --yes --quiet --local-user "$have" --digest-algo SHA512 "$@"; }
sign --clearsign -o dists/stable/InRelease dists/stable/Release
sign --armor --detach-sign -o dists/stable/Release.gpg dists/stable/Release
# As apt will look at it: with the public key alone.
ring="$(mktemp)"; trap 'rm -f -- "$ring"' EXIT
gpg --batch --yes --quiet --dearmor -o "$ring" penjing.asc
gpgv --quiet --keyring "$ring" dists/stable/InRelease >/dev/null
gpgv --quiet --keyring "$ring" dists/stable/Release.gpg dists/stable/Release
grep -hE '^(Package|Architecture|Version|Filename|SHA256):' dists/stable/main/binary-*/Packages
