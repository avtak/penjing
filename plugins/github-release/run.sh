#!/bin/sh
# Built into the penjing binary (src/apps.rs). Manifests: APPS.md.
exec "${PENJING_BIN:?run me through penjing}" plugin-github-release "$@"
