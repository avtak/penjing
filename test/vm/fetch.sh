#!/usr/bin/env bash
# Downloads the distributions' official cloud images for the VM round (vmtest.sh) and checks each against the
# checksum its own site publishes, into $PENJING_VM_DIR/images (default ~/.local/share/penjing-vm/images):
#
#   test/vm/fetch.sh [ubuntu ubuntu26 debian fedora opensuse arch]     (no names: all six; ubuntu is 24.04)
#
# An image is kept once it checked out (a .ok file beside it; without the image itself it counts for nothing), so a second run downloads nothing. The addresses are
# the distributions' own image sites, over https, and nothing else is fetched; the checksum file comes from the same
# site, so it catches a damaged or incomplete download, not a compromised site. Needs curl and sha256sum/sha512sum.
set -u
dir="${PENJING_VM_DIR:-$HOME/.local/share/penjing-vm}/images"
mkdir -p "$dir" && cd "$dir" || exit 1

# A mirror that answers badly for a moment is asked again, for about two minutes.
dl() { curl -sfL --connect-timeout 20 --retry 6 --retry-all-errors --retry-delay 20 "$@"; }

get() { # name url checksum-url algorithm
  local name=$1 url=$2 sumurl=$3 algo=$4 want have
  [ -f "$name" ] && [ -f "$name.ok" ] && { echo "$name: have it"; return; }
  dl -o "$name.part" "$url" || { echo "$name: download failed"; rm -f "$name.part"; return 1; }
  # The checksum file lists several files: take the hash on the line that names this one.
  want="$(dl "$sumurl" | grep -F "$(basename "$url")" | grep -oE '[0-9a-f]{64,128}' | head -1)"
  have="$("${algo}sum" "$name.part" | cut -d' ' -f1)"
  if [ -n "$want" ] && [ "$want" = "$have" ]; then
    mv "$name.part" "$name" && touch "$name.ok" && echo "$name: OK"
  else
    echo "$name: CHECKSUM MISMATCH (want ${want:0:12} have ${have:0:12}); kept as $name.part"; return 1
  fi
}

fetch() {
  case "$1" in
    ubuntu)   get ubuntu.img https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-amd64.img https://cloud-images.ubuntu.com/noble/current/SHA256SUMS sha256 ;;
    ubuntu26) get ubuntu26.img https://cloud-images.ubuntu.com/resolute/current/resolute-server-cloudimg-amd64.img https://cloud-images.ubuntu.com/resolute/current/SHA256SUMS sha256 ;;
    debian)   get debian.qcow2 https://cloud.debian.org/images/cloud/trixie/latest/debian-13-genericcloud-amd64.qcow2 https://cloud.debian.org/images/cloud/trixie/latest/SHA512SUMS sha512 ;;
    fedora)   get fedora.qcow2 https://download.fedoraproject.org/pub/fedora/linux/releases/45/Cloud/x86_64/images/Fedora-Cloud-Base-Generic-45-1.4.x86_64.qcow2 https://download.fedoraproject.org/pub/fedora/linux/releases/45/Cloud/x86_64/images/Fedora-Cloud-45-1.4-x86_64-CHECKSUM sha256 ;;
    # Its server failed twice on 20.12.2026; the second address leads to other mirrors.
    opensuse) get opensuse.qcow2 https://download.opensuse.org/tumbleweed/appliances/openSUSE-Tumbleweed-Minimal-VM.x86_64-Cloud.qcow2 https://download.opensuse.org/tumbleweed/appliances/openSUSE-Tumbleweed-Minimal-VM.x86_64-Cloud.qcow2.sha256 sha256 ||
      get opensuse.qcow2 https://cdn.opensuse.org/tumbleweed/appliances/openSUSE-Tumbleweed-Minimal-VM.x86_64-Cloud.qcow2 https://cdn.opensuse.org/tumbleweed/appliances/openSUSE-Tumbleweed-Minimal-VM.x86_64-Cloud.qcow2.sha256 sha256 ;;
    arch)     get arch.qcow2 https://geo.mirror.pkgbuild.com/images/latest/Arch-Linux-x86_64-cloudimg.qcow2 https://geo.mirror.pkgbuild.com/images/latest/Arch-Linux-x86_64-cloudimg.qcow2.SHA256 sha256 ;;
    *) echo "unknown distribution $1 (ubuntu, ubuntu26, debian, fedora, opensuse, arch)" >&2; return 1 ;;
  esac
}

[ $# -gt 0 ] || set -- ubuntu ubuntu26 debian fedora opensuse arch
status=0
# One at a time: the images are large, and the output stays in order.
for d in "$@"; do fetch "$d" || status=1; done
exit $status
