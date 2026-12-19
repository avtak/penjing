# COPR's "make srpm" source method (COPR user documentation). COPR runs this target as root in a chroot, with
# network, in a clone of main (the recipe). The source is the newest release tag: packaging/copr/srpm.sh.
# COPR gives outdir (where the source package goes) and spec (unused here: the script has its own spec).
root := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))/..)
.PHONY: srpm
srpm:
	dnf -y install --setopt=install_weak_deps=False cargo rust gcc git rpm-build
	"$(root)/packaging/copr/srpm.sh" "$(outdir)"
