#!/usr/bin/env bash
# The ready-built download: dist/penjing-<version>-<arch>-linux.tar.gz and dist/SHA256SUMS, from a built checkout
# (make build first). Unpacked, ./install.sh (or make install) installs it with no Rust and no compiler.
# A binary runs only where the C library is at least as new as where it was built: build releases on the oldest
# system they should run on (the release workflow uses Debian 12), never on a new Fedora.
set -euo pipefail
cd "$(dirname "$0")/.."
ver="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
name="penjing-$ver-$(uname -m)-linux"
for f in target/release/penjing target/release/penjing-tray ui-cui-rs/target/release/penjing-cui; do
  [ -x "$f" ] || { echo "$f is not built: run make build first" >&2; exit 1; }
done
stage="$(mktemp -d)"; trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/$name"
# What install.sh copies, the docs, and nothing else: no sources, no tests, no build output, and not the README's
# video preview (docs/media), which is bigger than Penjing.
git ls-files -z -- install.sh Makefile LICENSE README.md CHANGELOG.md SECURITY.md ROADMAP.md CONTRIBUTING.md TRADEMARKS.md THIRD-PARTY-NOTICES PLUGINS.md APPS.md docs ui-cui-rs/third_party/cui/LICENSE \
  plugins apps helper repos data ui-cui-rs/assets/app.penjing.Penjing.svg ':!docs/media' | xargs -0 cp --parents -p -t "$stage/$name"
install -D -m 755 target/release/penjing "$stage/$name/target/release/penjing"
install -D -m 755 target/release/penjing-tray "$stage/$name/target/release/penjing-tray"
install -D -m 755 ui-cui-rs/target/release/penjing-cui "$stage/$name/ui-cui-rs/target/release/penjing-cui"
mkdir -p dist
tar -C "$stage" --owner=0 --group=0 --numeric-owner --sort=name -czf "dist/$name.tar.gz" "$name"
(cd dist && sha256sum "$name.tar.gz" > SHA256SUMS)   # tools/pkg.sh rewrites it with the .deb and .rpm
echo "dist/$name.tar.gz"
