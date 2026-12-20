#!/usr/bin/env bash
# The round of vmtest.sh on this machine itself instead of in a VM: for GitHub's ARM machines, which are new for each
# job, thrown away after it, and cannot run a fast VM of their own. Ubuntu only (.github/workflows/vm.yml, job "arm").
# A fresh user "tester" meets Penjing as a new user would: the README's steps, then test/vm/checks.sh.
# It installs, updates and removes packages, so it refuses to run anywhere else.
set -euo pipefail
[ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || { echo "only on a throwaway machine of GitHub's" >&2; exit 2; }
repo="$(cd "$(dirname "$0")/../.." && pwd)"
export DEBIAN_FRONTEND=noninteractive
again() { "$@" || { sleep 30; "$@"; } || { sleep 60; "$@"; }; }   # a server that does not answer is asked three times
again sudo apt-get update -q >/dev/null
again sudo apt-get install -y -q git build-essential libx11-dev packagekit packagekit-tools pkexec python3-gi flatpak language-pack-de >/dev/null

# As vmtest.sh's cloud-init: tester may sudo without a password, and there is no dialog to answer.
sudo useradd --create-home --shell /bin/bash tester
echo 'tester ALL=(ALL) NOPASSWD:ALL' | sudo tee /etc/sudoers.d/90-penjing-test >/dev/null
sudo tee /etc/polkit-1/rules.d/49-penjing-vm-test.rules >/dev/null <<'RULE'
// Throwaway test machine only: nobody is there to answer a password dialog.
polkit.addRule(function(action, subject) { if (subject.user == "tester") return polkit.Result.YES; });
RULE
sudo loginctl enable-linger tester   # the user's own systemd, for the reminder's timer
id="$(id -u tester)"
# A login of its own: nothing of this job's environment, so no token of the workflow but the one handed over below.
as_tester() { sudo -u tester env -i HOME=/home/tester USER=tester LOGNAME=tester SHELL=/bin/bash LANG=C.UTF-8 \
  PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin XDG_RUNTIME_DIR="/run/user/$id" bash -c "cd ~ && $1"; }

git -C "$repo" archive --prefix=penjing-src/ HEAD | as_tester 'tar -x'
again as_tester 'curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal' >/dev/null 2>&1
as_tester 'export PATH=$HOME/.cargo/bin:$PATH; cd penjing-src && make install' > "${RUNNER_TEMP:?}/install.log" 2>&1 \
  && echo "make install: done" || { echo "make install FAILED"; tail -15 "$RUNNER_TEMP/install.log"; exit 1; }
# On stdin, never on a command line, as vmtest.sh.
printf '%s\n' "${PENJING_VM_GITHUB_TOKEN:-}" |
  as_tester 'read -r t; [ -n "$t" ] && export GITHUB_TOKEN="$t"; bash penjing-src/test/vm/checks.sh </dev/null'
