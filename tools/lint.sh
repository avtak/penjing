#!/usr/bin/env bash
# The checks of CI's "scripts" job, for before a push too (make lint): shellcheck, the plugins' execute bits and Python
# syntax. Needs shellcheck (Fedora: ShellCheck, elsewhere: shellcheck).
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
[ "$bad" = 0 ] && echo "lint: clean"
exit "$bad"
