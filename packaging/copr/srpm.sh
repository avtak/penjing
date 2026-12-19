#!/usr/bin/env bash
# The source package for COPR, made by .copr/Makefile (make srpm). COPR clones main: this script and the spec are the
# recipe, from main. The source is the newest published release (or PENJING_COPR_TAG). Writes into the folder given:
#   penjing-<ver>.tar.gz            the release tag's source, no vendor folder, no preview videos or screenshots
#   penjing-<ver>-vendor.tar.xz     the Rust crates of both crates, vendored, with cargo's config that points at them
#   penjing-<ver>-<rel>.<dist>.src.rpm
# The release: PENJING_COPR_TAG (tests, by-hand builds), else https://github.com/avtak/penjing/releases/latest, read
# from its redirect (no API). Drafts and pre-releases never show there. The tag must be vX.Y.Z and the tag's own
# Cargo.toml files must say X.Y.Z.
set -euo pipefail
# COPR's clone can belong to another user than the one this runs as; git would refuse it. For this script only.
export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*'
out="${1:?the folder for the source package}"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
root="$(cd "$(dirname "$0")/../.." && pwd)"
for t in cargo git curl rpmbuild; do command -v "$t" >/dev/null || { echo "$t is needed" >&2; exit 1; }; done

tag="${PENJING_COPR_TAG:-}"
if [ -z "$tag" ]; then
  url="$(curl -fsSIL -o /dev/null -w '%{url_effective}' https://github.com/avtak/penjing/releases/latest)"
  tag="${url##*/tag/}"
fi
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not a release tag: '$tag'" >&2; exit 1; }
git -C "$root" rev-parse -q --verify "refs/tags/$tag" >/dev/null ||
  git -C "$root" fetch --no-tags origin "refs/tags/$tag:refs/tags/$tag" || { echo "cannot fetch the tag $tag" >&2; exit 1; }

# The version is the tag's own (not the recipe's): both crates must say it.
ver="$(git -C "$root" show "$tag:Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -n1)"
ui="$(git -C "$root" show "$tag:ui-cui-rs/Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -n1)"
[ "$ver" = "${tag#v}" ] && [ "$ui" = "$ver" ] || { echo "$tag: Cargo.toml says $ver, ui-cui-rs says $ui" >&2; exit 1; }

work="$(mktemp -d)"; trap 'rm -rf -- "$work"' EXIT
src="$work/penjing-$ver"
# No preview videos and screenshots (docs/media, ui-cui-rs/screenshots): the build does not use them.
git -C "$root" archive --format=tar --prefix="penjing-$ver/" "$tag" -- . ':(exclude)docs/media' ':(exclude)ui-cui-rs/screenshots' | tar -x -C "$work"
tar -C "$work" --owner=0 --group=0 --sort=name -czf "$out/penjing-$ver.tar.gz" "penjing-$ver"

# The crates: fetched now, from crates.io, into each crate's vendor/ folder; the build reads them offline.
(cd "$src" && mkdir -p .cargo && cargo vendor --locked vendor > .cargo/config.toml)
(cd "$src/ui-cui-rs" && mkdir -p .cargo && cargo vendor --locked vendor > .cargo/config.toml)
tar -C "$src" --owner=0 --group=0 --sort=name -cJf "$out/penjing-$ver-vendor.tar.xz" \
  vendor .cargo ui-cui-rs/vendor ui-cui-rs/.cargo

# The spec from the recipe, with this release's version and changelog entry written in, so nobody writes them by hand.
# In the file, not as a --define: COPR builds the source package again on its own and knows no defines of ours.
{ printf '%%global penjing_version %s\n' "$ver"; cat "$root/packaging/copr/penjing.spec"; } > "$out/penjing.spec"
rel="$(sed -n 's/^%global release_number[[:space:]]\+\([0-9][0-9]*\)$/\1/p' "$out/penjing.spec" | head -n1)"
[ -n "$rel" ] || { echo "release_number is missing from the spec" >&2; exit 1; }
date="$(git -C "$root" log -1 --format=%cd --date=format:'%a %b %d %Y' "$tag")"
printf '* %s avtak <45354976+avtak@users.noreply.github.com> - %s-%s\n- Release %s: https://github.com/avtak/penjing/releases/tag/%s\n' \
  "$date" "$ver" "$rel" "$ver" "$tag" >> "$out/penjing.spec"
rpmbuild -bs --quiet --define "_topdir $work/rpm" --define "_sourcedir $out" --define "_srcrpmdir $out" "$out/penjing.spec"
rm -f -- "$out/penjing.spec"
ls -1 "$out"
