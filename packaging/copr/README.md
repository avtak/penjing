# Penjing on COPR

COPR builds and signs packages for Fedora that are not in Fedora itself: https://copr.fedorainfracloud.org/coprs/avtak/penjing/

## How it works

- COPR clones `main` and runs `.copr/Makefile`, which runs `srpm.sh`. The recipe (`srpm.sh`, `penjing.spec`) always
  comes from `main`.
- The source is the newest published release, or `PENJING_COPR_TAG=vX.Y.Z`. Drafts and pre-releases never count.
- `srpm.sh` fetches the Rust crates into the source package, so the build itself has no network.
- `.github/workflows/publish.yml` starts a build for each release, through the project's custom webhook.

## The project's settings on COPR

- Project `penjing`, chroots `fedora-45-x86_64` and `fedora-44-x86_64`, from 0.3.9 on also `fedora-45-aarch64` and
  `fedora-44-aarch64` (ARM; `publish.yml` checks them once a release has ARM files), internet access during builds off,
  "Generate AppStream metadata" on. (On 19.12.2026 COPR made none all the same: the repository's `repomd.xml` has no
  `appstream` entry, so software centres do not list Penjing. Others report it too:
  https://discussion.fedoraproject.org/t/199623.)
- Package `penjing`, type SCM: clone URL `https://github.com/avtak/penjing.git`, committish `main`, spec file
  `packaging/copr/penjing.spec`, subdirectory empty, method `make srpm`. Auto-rebuild off: a push is not a release.
- The webhook address (Settings, Integrations, "Custom webhook", with `penjing/` at its end) is a key: anyone who has
  it can start a build. It is kept only as a secret on GitHub (`publish.yml` says where).

## A fix of the package, same version

Raise `release_number` in `penjing.spec`, push, and rebuild. A new version needs no change here.

## Compared with the .rpm on the release page

The same files in the same places. Built with Fedora's Rust and GCC instead of in Debian 12, and the licence field also
names the bundled code. `0.3.5-1.fc45` sorts above `0.3.5-1`, so `dnf upgrade` moves from the one to the other.
One test is left out of `%check`: `the_proxy_refuses_local_destinations` needs the loopback network, which a build
chroot has down. A second, `a_bad_inrelease_falls_back_to_a_good_release_pair_only`, runs on its own, up to five times:
gpg's agent often does not answer in a fresh Fedora 44, and a key gpg never made is no fault of the package.

## Test it

`gh workflow run vm.yml -f distro=none -f packages=false -f copr=true`: makes the source package in Fedora 44 and 45,
builds it with no network, installs it, checks it and removes it.
