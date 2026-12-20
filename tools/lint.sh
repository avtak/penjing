#!/usr/bin/env bash
# The checks of CI's "scripts" job, for before a push too (make lint): shellcheck, the plugins' execute bits, Python
# syntax, the Rust format and how long a Rust file may be (AGENTS.md, "Code rules"). Needs shellcheck (Fedora: ShellCheck, elsewhere: shellcheck).
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
bad=0
if command -v shellcheck >/dev/null; then
  mapfile -t files < <({ git ls-files '*.sh' helper/penjing-root; grep -rlE '^#!.*(ba)?sh' plugins | grep -v '\.py$'; } | sort -u)
  shellcheck -S warning "${files[@]}" || bad=1
else
  echo "shellcheck is not installed: CI will run it, and may fail" >&2
  bad=1
fi
# A plugin's exec file committed without its execute bit fails on every install (0.1.2: app-leftovers).
for t in plugins/*/plugin.toml; do
  f="$(dirname "$t")/$(sed -n 's/^exec *= *"\(.*\)"/\1/p' "$t")"
  [ "$(git ls-files -s "$f" | cut -c1-6)" = 100755 ] || { echo "not executable in git: $f"; bad=1; }
done
mapfile -t py < <(git ls-files '*.py')
python3 - "${py[@]}" <<'PY' || bad=1
import ast, sys
bad = 0
for p in sys.argv[1:]:
    try:
        ast.parse(open(p, encoding="utf-8").read(), p)
    except SyntaxError as e:
        print(e); bad = 1
sys.exit(bad)
PY
if command -v cargo >/dev/null && cargo fmt --version >/dev/null 2>&1; then
  for c in Cargo.toml ui-cui-rs/Cargo.toml; do
    cargo fmt --manifest-path "$c" --check >/dev/null || { echo "not in the one Rust format: run cargo fmt ($c)"; bad=1; }
  done
else
  echo "cargo fmt is not here: CI checks the Rust format" >&2
fi
# A Rust file has at most 800 lines before its tests. The ones that were longer when the rule came (20.12.2026) are
# named with their length: they may shrink, never grow. Delete a line here once its file is under 800.
declare -A long=( [ui-cui-rs/src/cui/mod.rs]=1550 [src/uninstall.rs]=1140 [ui-cui-rs/src/model.rs]=1095 [src/repos.rs]=1000 [src/main.rs]=980
  [src/care.rs]=820 [src/bin/penjing-tray/dbus.rs]=810 )
while read -r f; do
  n="$(awk '/^#\[cfg\(test\)\]/{exit} {n++} END{print n}' "$f")"
  max="${long[$f]:-800}"
  [ "$n" -le "$max" ] || { echo "$f has $n lines of code, more than $max: split it by what it does"; bad=1; }
done < <(git ls-files '*.rs' | grep -v 'third_party\|bindings.rs\|^tests/')
[ "$bad" = 0 ] && echo "lint: clean"
exit "$bad"
