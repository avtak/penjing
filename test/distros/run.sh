#!/bin/sh
# Penjing on other distributions: build (once) and start a systemd container per distribution, then run
# `penjing check` inside with this checkout's binary and plugins. Rootless podman; nothing touches the host.
#   test/distros/run.sh                 check in ubuntu, debian, opensuse, arch (fedora: run.sh fedora)
# Arch: polkitd cannot run in a rootless container, so an update there needs a pkexec stand-in
# (podman exec pj-arch: /tmp/fake/pkexec that execs its arguments; see the log of 16.11.2026).
#   test/distros/run.sh debian update   run another penjing command (update -p system -y ...)
# Stop them after: podman rm -f pj-ubuntu pj-debian pj-opensuse pj-arch
set -eu
here="$(cd "$(dirname "$0")" && pwd)"; repo="$(cd "$here/../.." && pwd)"
distros="${1:-ubuntu debian opensuse arch}"; [ $# -gt 0 ] && shift
cmd="${*:-check}"
for d in $distros; do
  podman image exists "penjing-test-$d" || podman build -q -t "penjing-test-$d" -f "$here/Containerfile.$d" "$here"
  if ! podman container exists "pj-$d"; then
    podman run -d --name "pj-$d" --systemd=always -v "$repo:/penjing:ro,z" "penjing-test-$d" >/dev/null
    sleep 6
  fi
  echo "######## $d"
  # shellcheck disable=SC2086
  podman exec -e PENJING_PLUGIN_PATH=/penjing/plugins "pj-$d" /penjing/target/release/penjing $cmd
done
