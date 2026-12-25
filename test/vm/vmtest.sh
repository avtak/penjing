#!/usr/bin/env bash
# Penjing in a fresh VM of a distribution, as a new user would meet it: the README's build dependencies, make
# install, then test/vm/checks.sh. Headless (qemu + KVM, cloud image, cloud-init), nothing on your screen.
#
#   test/vm/vmtest.sh ubuntu|ubuntu26|debian|fedora|opensuse|arch [--keep]
#
# On ARM: runner.sh does the same round on GitHub's ARM machine itself.
# Images: $PENJING_VM_DIR/images/<distro>.(img|qcow2), downloaded and checksum-checked beforehand with test/vm/fetch.sh.
# PENJING_VM_CPUS=2 uses less power (a laptop on a small charger). The VM's disk is a throwaway overlay; --keep leaves the VM running (ssh command printed) instead of removing it.
# Test-only shortcuts, inside the VM: the user "tester" may sudo without a password (the README's install steps
# use sudo), and polkit lets tester act without a password dialog, since a headless VM has no dialog to answer.
# The dialogs themselves are tested on a desktop VM by hand.
set -euo pipefail
{ # read whole before it runs: editing this file during a run must not change the run
distro="${1:?distro: ubuntu, ubuntu26, debian, fedora, opensuse or arch}"; keep="${2:-}"
here="$(cd "$(dirname "$0")" && pwd)"; repo="$(cd "$here/../.." && pwd)"
vmdir="${PENJING_VM_DIR:-$HOME/.local/share/penjing-vm}"
case "$distro" in
  ubuntu|ubuntu26) img=$distro.img; port=2231; [ "$distro" = ubuntu26 ] && port=2236; deps="sudo apt-get update -q && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q git build-essential libx11-dev"; rustup=1
          pkgs="packagekit pkexec python3-gi flatpak language-pack-de" ;;
  debian) img=debian.qcow2; port=2232; deps="sudo apt-get update -q && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q git build-essential libx11-dev"; rustup=1
          pkgs="packagekit pkexec python3-gi flatpak curl locales" ;;
  fedora) img=fedora.qcow2; port=2233; deps="sudo dnf install -y -q git make cargo gcc libX11-devel"; rustup=0
          pkgs="PackageKit polkit python3-gobject flatpak glibc-langpack-de" ;;
  opensuse) img=opensuse.qcow2; port=2234; deps="sudo zypper -n -q install git make cargo gcc libX11-devel"; rustup=0
          pkgs="PackageKit polkit pkexec python3-gobject flatpak glibc-locale" ;;
  arch) img=arch.qcow2; port=2235; deps="sudo pacman -Sy --noconfirm -q git make rust gcc libx11"; rustup=0   # not -Syu: the rest waits for penjing's upgrade through the helper
          pkgs="polkit python python-gobject pacman-contrib fakeroot flatpak" ;;
  *) echo "unknown distro $distro" >&2; exit 1 ;;
esac
[ -f "$vmdir/images/$img" ] || { echo "no image $vmdir/images/$img (run test/vm/fetch.sh first)" >&2; exit 1; }
run="$vmdir/run-$distro"; mkdir -p "$run"
key="$vmdir/vm_key"; [ -f "$key" ] || ssh-keygen -q -t ed25519 -N '' -f "$key"
qemu-img create -q -f qcow2 -F qcow2 -b "$vmdir/images/$img" "$run/disk.qcow2" 30G 2>/dev/null \
  || qemu-img create -q -f qcow2 -F raw -b "$vmdir/images/$img" "$run/disk.qcow2" 30G

# cloud-init over HTTP from this machine (the VM reaches it as 10.0.2.2).
mkdir -p "$run/seed"
printf 'instance-id: penjing-%s-%s\nlocal-hostname: penjing-%s\n' "$distro" "$(date +%s)" "$distro" > "$run/seed/meta-data"
: > "$run/seed/vendor-data"
cat > "$run/seed/user-data" <<EOF
#cloud-config
users:
  - name: tester
    gecos: Penjing tester
    shell: /bin/bash
    sudo: "ALL=(ALL) NOPASSWD:ALL"
    lock_passwd: true
    ssh_authorized_keys: ["$(cat "$key.pub")"]
write_files:
  - path: /etc/polkit-1/rules.d/49-penjing-vm-test.rules
    content: |
      // Test VM only: a headless VM has no password dialog to answer.
      polkit.addRule(function(action, subject) { if (subject.user == "tester") return polkit.Result.YES; });
packages: [$(echo $pkgs | sed 's/ /, /g')]
package_update: true
runcmd:
  - [sh, -c, "command -v locale-gen >/dev/null && (sed -i 's/^# *de_DE.UTF-8/de_DE.UTF-8/' /etc/locale.gen; locale-gen) || true"]
  - [sh, -c, "systemctl enable --now packagekit 2>/dev/null || true"]
  - [touch, /var/tmp/penjing-ready]
EOF
seedport=$((port + 6000))
(cd "$run/seed" && exec python3 -m http.server "$seedport" --bind 127.0.0.1) >/dev/null 2>&1 &
seedpid=$!
cleanup() { kill "$seedpid" 2>/dev/null || true; if [ "$keep" != --keep ] && [ -f "$run/vm.pid" ]; then kill "$(cat "$run/vm.pid")" 2>/dev/null || true; fi; }
trap cleanup EXIT
rm -f "$run/vm.pid"
qemu-system-x86_64 -enable-kvm -cpu host -m 3072 -smp "${PENJING_VM_CPUS:-4}" -drive "file=$run/disk.qcow2,if=virtio" \
  -nic "user,model=virtio,hostfwd=tcp:127.0.0.1:$port-:22" -display none -daemonize -pidfile "$run/vm.pid" \
  -smbios "type=1,serial=ds=nocloud;s=http://10.0.2.2:$seedport/"
ssh_vm() { ssh -q -i "$key" -p "$port" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5 tester@127.0.0.1 "$@"; }
# A download that fails because of its server is tried three times.
again() { "$@" || { sleep 30; "$@"; } || { sleep 60; "$@"; }; }
echo "[$distro] booting; waiting for cloud-init (packages) ..."
for _ in $(seq 180); do ssh_vm test -e /var/tmp/penjing-ready 2>/dev/null && break; sleep 10; done
ssh_vm test -e /var/tmp/penjing-ready || { echo "[$distro] the VM did not get ready in 30 min" >&2; exit 1; }

# Some of GitHub's machines answer "127.0.0.2" for api.github.com, an address of their own that a VM cannot reach (six jobs
# on 25.12.2026). The VM then asks a public name server for that one name.
ssh_vm 'getent ahosts api.github.com | grep -q "^127\." || exit 0
ip="$(curl -s -m 15 -H "accept: application/dns-json" "https://1.1.1.1/dns-query?name=api.github.com&type=A" | grep -oE "\"data\": *\"[0-9.]+\"" | grep -oE "[0-9.]+" | head -1)"
[ -n "$ip" ] && echo "$ip api.github.com" | sudo tee -a /etc/hosts >/dev/null && echo "api.github.com led to this machine itself: now $ip"' || true

echo "[$distro] the README's steps: build dependencies, Rust, make install"
git -C "$repo" archive --prefix=penjing-src/ HEAD | ssh_vm tar -x -C '~'
# The tree as it is now (uncommitted changes included), over the committed one.
(cd "$repo" && tar --exclude=./target --exclude=./ui-cui-rs/target --exclude=.git --exclude=./.claude -cf - .) | ssh_vm "tar -x -C ~/penjing-src"
again ssh_vm "$deps" > "$run/deps.log" 2>&1 || { echo "[$distro] build dependencies failed (deps.log)"; }
if [ "$rustup" = 1 ]; then
  again ssh_vm "curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal" > "$run/rustup.log" 2>&1 || echo "[$distro] rustup failed (rustup.log)"
fi
ssh_vm 'export PATH=$HOME/.cargo/bin:$PATH; cd ~/penjing-src && make install' > "$run/install.log" 2>&1 \
  && echo "[$distro] make install: done" || { echo "[$distro] make install FAILED"; tail -15 "$run/install.log"; exit 1; }
echo "[$distro] checks"
# PENJING_VM_GITHUB_TOKEN (vm.yml: the run's own read-only token): GitHub's API allows few anonymous calls from a
# shared address, and "add" reads it. Handed over on stdin, never on a command line.
printf '%s\n' "${PENJING_VM_GITHUB_TOKEN:-}" | ssh_vm 'read -r t; [ -n "$t" ] && export GITHUB_TOKEN="$t"; bash ~/penjing-src/test/vm/checks.sh </dev/null' | tee "$run/result.txt"
ssh_vm 'tar -C ~ -cf - checks' | tar -x -C "$run" 2>/dev/null || true
if [ "$keep" = --keep ]; then
  echo "[$distro] kept: ssh -i $key -p $port tester@127.0.0.1   (stop: kill \$(cat $run/vm.pid))"
fi
exit
}
