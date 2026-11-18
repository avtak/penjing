#!/bin/sh
# `penjing setup` round trip in podman: install some packages and tools in one container, save a snapshot,
# restore it into a fresh container of the same distribution, and show what arrived. Rootless; runs as
# root inside the containers only. Uses this checkout's binary and plugins (cargo build --release first).
#   test/distros/setup-test.sh                 ubuntu fedora opensuse
#   test/distros/setup-test.sh fedora
# The containers stay for a look afterwards: podman rm -f pj6-<distro>-a pj6-<distro>-b
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; repo="$(cd "$here/../.." && pwd)"
out="${SETUP_TEST_OUT:-$(mktemp -d)}"
pj() { podman exec -e PENJING_PLUGIN_PATH=/penjing/plugins -e PENJING_APPS_PATH=/nonexistent "$@"; }
[ $# -gt 0 ] || set -- ubuntu fedora opensuse
for d in "$@"; do
  podman image exists "penjing-test-$d" || podman build -q -t "penjing-test-$d" -f "$here/Containerfile.$d" "$here"
  for side in a b; do
    podman rm -f "pj6-$d-$side" >/dev/null 2>&1 || true
    podman run -d --name "pj6-$d-$side" --systemd=always -v "$repo:/penjing:ro,z" "penjing-test-$d" >/dev/null
  done
  sleep 8
  case "$d" in
    opensuse) pkgs="htop tree python313-pipx" ;;
    fedora)   pkgs="htop tree pipx uv" ;;
    *)        pkgs="htop tree pipx" ;;
  esac
  echo "######## $d: the machine to record (pj6-$d-a)"
  # shellcheck disable=SC2086
  podman exec "pj6-$d-a" sh -c "pkcon -p refresh >/dev/null; pkcon -p -y install $pkgs >/dev/null 2>&1; rpm -q $pkgs 2>/dev/null || dpkg-query -W $pkgs" || true
  podman exec "pj6-$d-a" sh -c 'pipx install pycowsay >/dev/null 2>&1; pipx list --short'
  [ "$d" = fedora ] && podman exec "pj6-$d-a" sh -c 'uv tool install ruff >/dev/null 2>&1; uv tool list'
  # An app manifest of the user's own: yq's static binary from GitHub, under another name.
  podman exec -i "pj6-$d-a" sh -c 'mkdir -p /root/.config/penjing/apps && cat > /root/.config/penjing/apps/yqx.toml' <<'TOML'
id = "yqx"
name = "yq from GitHub"
process = ["yqx"]

[source]
github = "mikefarah/yq"
asset = "yq_linux_amd64"

[install]
kind = "binary"
path = "~/.local/bin/yqx"
version_cmd = "/root/.local/bin/yqx --version"
TOML
  # An extra repository with credentials in its URL: the snapshot must keep the address only.
  case "$d" in
    ubuntu|debian) podman exec "pj6-$d-a" sh -c 'echo "deb [signed-by=/usr/share/keyrings/x.gpg] https://user:secret@apt.example.com/repo?token=secret stable main" > /etc/apt/sources.list.d/example.list; echo "deb https://ppa.launchpadcontent.net/deadsnakes/ppa/ubuntu noble main" > /etc/apt/sources.list.d/deadsnakes.list' ;;
    fedora)        podman exec "pj6-$d-a" sh -c 'printf "[example]\nname=Example\nbaseurl=https://user:secret@rpm.example.com/el/\$releasever/?token=secret\nenabled=1\n" > /etc/yum.repos.d/example.repo' ;;
    opensuse)      podman exec "pj6-$d-a" sh -c 'printf "[example]\nname=Example\nbaseurl=https://user:secret@rpm.example.com/suse/?token=secret\nenabled=1\n" > /etc/zypp/repos.d/example.repo' ;;
  esac
  pj "pj6-$d-a" /penjing/target/release/penjing setup save
  podman cp "pj6-$d-a:/root/.config/penjing/setup.toml" "$out/setup-$d.toml"
  podman cp "$out/setup-$d.toml" "pj6-$d-b:/root/setup.toml"
  echo "-- sources in the snapshot; 'secret' found $(grep -c secret "$out/setup-$d.toml") time(s):"
  grep -A3 '^\[\[packages.sources\]\]' "$out/setup-$d.toml" | grep -v '^\[\[' || true

  echo "######## $d: a fresh machine (pj6-$d-b), dry run"
  pj "pj6-$d-b" /penjing/target/release/penjing setup restore /root/setup.toml --dry-run
  echo "######## $d: restore"
  pj "pj6-$d-b" /penjing/target/release/penjing setup restore /root/setup.toml -y || echo "(restore exited $?)"
  echo "######## $d: what arrived, asked of the system itself"
  # shellcheck disable=SC2086
  podman exec "pj6-$d-b" sh -c "rpm -q $pkgs 2>/dev/null || dpkg-query -W $pkgs; pipx list --short; command -v uv >/dev/null && uv tool list; ls -l /root/.local/bin/yqx && /root/.local/bin/yqx --version" || true
  echo "######## $d: a second dry run (all should be installed now)"
  pj "pj6-$d-b" /penjing/target/release/penjing setup restore /root/setup.toml --dry-run | tail -n 2
done
echo "Snapshots: $out"
