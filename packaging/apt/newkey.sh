#!/usr/bin/env bash
# Once, by the maintainer: the key that signs the apt repository.
#   packaging/apt/newkey.sh
# Makes it in a folder of its own (~/.local/share/penjing-apt-key), gives the secret half to GitHub (environment "apt",
# secret APT_SIGNING_KEY) without showing it, and writes the public half to packaging/apt/penjing.asc, to be committed.
# Keep a copy of that folder somewhere safe: without the key, every user would have to add a new one.
# It has no passphrase, as GitHub could not type one; the folder is readable for you alone.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; repo="${PENJING_REPO:-avtak/penjing}"
home="${XDG_DATA_HOME:-$HOME/.local/share}/penjing-apt-key"
for t in gpg gh; do command -v "$t" >/dev/null || { echo "$t is needed" >&2; exit 1; }; done
[ ! -e "$home" ] && [ ! -e "$here/penjing.asc" ] || { echo "there is a key already ($home or $here/penjing.asc): users may have it, so it is not replaced" >&2; exit 1; }
gh api "repos/$repo/environments/apt" >/dev/null 2>&1 || { echo "$repo has no environment \"apt\" yet" >&2; exit 1; }
mkdir -p "$(dirname "$home")"; mkdir -m 700 "$home"
export GNUPGHOME="$home"
gpg --batch --quiet --pinentry-mode loopback --passphrase '' --quick-gen-key 'Penjing apt repository' ed25519 sign never
gpg --batch --quiet --armor --export-secret-keys | gh secret set APT_SIGNING_KEY --env apt --repo "$repo"
gpg --batch --quiet --armor --export > "$here/penjing.asc"
gpgconf --kill all
echo "Public key: $here/penjing.asc"
gpg --batch --quiet --show-keys --with-fingerprint "$here/penjing.asc"
echo "Now keep a safe copy of $home (an encrypted drive or your password manager)."
