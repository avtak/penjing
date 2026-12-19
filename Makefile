# Penjing. `make install` builds and installs for this user (~/.local).
# For everyone: make build, then sudo ./install.sh --no-build --prefix /usr/local (building as root would need
# root's own Rust and leave root-owned files in target/).
PREFIX ?= $(HOME)/.local

.PHONY: build install uninstall purge helper test lint dist packages
build:
	cargo build --release
	cd ui-cui-rs && cargo build --release
install:
	./install.sh --prefix "$(PREFIX)"
uninstall:
	./install.sh --prefix "$(PREFIX)" --uninstall
purge:
	./install.sh --prefix "$(PREFIX)" --purge
helper:
	@echo "Run: sudo $(PREFIX)/share/penjing/helper/install.sh   (after make install)"
test:
	cargo test --release
	cd ui-cui-rs && cargo test --release
lint:
	tools/lint.sh
dist: build
	tools/dist.sh
packages: dist
	tools/pkg.sh
