#!/usr/bin/env bash
# penjing plugin: every `uv tool` install (contract: PLUGINS.md). uv prints text only, so this parses it.
set -uo pipefail
s() {   # a JSON string: \ and " escaped, and control characters (tab, newline, ...) as \uXXXX
  local x="${1//\\/\\\\}" o="" c i; x="${x//\"/\\\"}"
  if [[ $x == *[[:cntrl:]]* ]]; then
    for ((i = 0; i < ${#x}; i++)); do c="${x:i:1}"; [[ $c == [[:cntrl:]] ]] && printf -v c '\\u%04x' "'$c"; o+="$c"; done
    x="$o"
  fi
  printf '"%s"' "$x"
}
join() { local IFS=,; echo "$*"; }
# The waiting period (plugins/update-wait), in days; 0 is off.
wait_days() { python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); import common_dev; print(common_dev.wait_days())' "$(dirname "$(readlink -f "$0")")/.."; }

case "${1:-}" in
  list)
    rows=()
    while read -r name ver _; do
      rows+=("{\"id\":$(s "$name"),\"name\":$(s "$name"),\"version\":$(s "${ver#v}")}")
    done < <(uv tool list 2>/dev/null | grep -v '^-')
    echo "{\"items\":[$(join "${rows[@]}")]}" ;;
  check)
    # `uv tool list --outdated` only sees a tool whose own version is newer, but `uv tool upgrade`
    # also upgrades its dependencies (browser-use, 16.11.2026). A dry-run upgrade sees both.
    # The waiting period: the dry run sees what `uv tool upgrade --exclude-newer "N days"` would install. Off, a
    # tool's own exclude-newer stays, except the duration Penjing left in its receipt (cleared by the update).
    python3 - "$(uv tool dir)" "$(wait_days)" <<'PY'
import json, subprocess, sys, tomllib, tempfile
from pathlib import Path

def req(r):
    extras = f"[{','.join(r['extras'])}]" if r.get("extras") else ""
    return f"{r['name']}{extras}{r.get('specifier', '')}"

rows, errors = [], []
tools = Path(sys.argv[1])
days = int(sys.argv[2] or 0)
# uv installed, but no tool yet: there is no tools folder (fresh home, review 18.11.2026).
for d in (sorted(tools.iterdir()) if tools.is_dir() else []):
    receipt, py = d / "uv-receipt.toml", d / "bin" / "python"
    if not receipt.is_file() or not py.exists():
        continue
    tool = tomllib.loads(receipt.read_text())["tool"]
    reqs = tool.get("requirements", [])
    # A git, url or path source is not on the index; a dry run against the index would mislead.
    if not reqs or any(k in r for r in reqs for k in ("git", "url", "path", "directory", "editable")):
        continue
    args = ["uv", "pip", "install", "--dry-run", "--upgrade", "-p", str(py), *map(req, reqs)]
    opts = tool.get("options", {})
    if days:
        args += ["--exclude-newer", f"{days} days"]
    elif opts.get("exclude-newer") and not opts.get("exclude-newer-span"):
        args += ["--exclude-newer", opts["exclude-newer"]]
    with tempfile.TemporaryDirectory() as t:
        for key, flag in (("constraints", "-c"), ("overrides", "--overrides")):
            if tool.get(key):
                f = Path(t) / key
                f.write_text("\n".join(map(req, tool[key])))
                args += [flag, str(f)]
        out = subprocess.run(args, capture_output=True, text=True)
    if out.returncode != 0:
        print(out.stderr.strip(), file=sys.stderr)
        errors.append({"id": reqs[0]["name"], "name": reqs[0]["name"],
                       "error": "uv could not look: " + " ".join(out.stderr.split())[:200]})
        continue
    old = dict(l.strip()[2:].split("==", 1) for l in out.stderr.splitlines() if l.startswith(" - ") and "==" in l)
    new = dict(l.strip()[2:].split("==", 1) for l in out.stderr.splitlines() if l.startswith(" + ") and "==" in l)
    changed = [n for n in new if old.get(n) != new[n]]
    if not changed:
        continue
    main = reqs[0]["name"].lower().replace("_", "-").replace(".", "-")
    have = subprocess.run([str(py), "-c", f"import importlib.metadata as m; print(m.version({main!r}))"],
                          capture_output=True, text=True).stdout.strip() or None
    deps = [n for n in changed if n != main]
    n = f"{len(deps)} {'dependency' if len(deps) == 1 else 'dependencies'}"
    want = new[main] + (f" and {n}" if deps else "") if main in new else f"{have or 'same'}, {n} newer"
    rows.append({"id": main, "name": main, "installed": have, "available": want})
print(json.dumps({"updates": rows, "errors": errors}))
PY
    ;;
  update)
    shift
    days="$(wait_days)"
    if [ "${days:-0}" -gt 0 ]; then
      w=(--exclude-newer "$days days")
      if [ $# -eq 0 ]; then uv tool upgrade --all "${w[@]}" >&2 || exit 1
      else uv tool upgrade "${w[@]}" "$@" >&2 || exit 1; fi
    else
      # Off: a duration Penjing left in a tool's receipt (exclude-newer-span) is cleared; a date the user set stays.
      dir="$(uv tool dir)"
      if [ $# -gt 0 ]; then names=("$@"); else mapfile -t names < <(uv tool list 2>/dev/null | grep -v '^-' | cut -d' ' -f1); fi
      for t in "${names[@]}"; do
        if grep -qs '^exclude-newer-span' "$dir/$t/uv-receipt.toml"; then uv tool upgrade --exclude-newer false "$t" >&2 || exit 1
        else uv tool upgrade "$t" >&2 || exit 1; fi
      done
    fi
    echo '{"updated":[],"failed":[],"notes":[]}' ;;
  remove)
    shift; [ $# -gt 0 ] || { echo "remove needs a tool name" >&2; exit 1; }
    uv tool uninstall "$@" >&2 || exit 1
    echo "{\"removed\":[$(for a in "$@"; do printf '%s,' "$(s "$a")"; done | sed 's/,$//')]}" ;;
  clean)
    if [ "${2:-}" = "--dry-run" ]; then
      # uv has no dry run for prune, so `bytes` stays unknown; `holds` is the whole cache, the most prune can free.
      command -v uv >/dev/null || { echo '{"items":[]}'; exit 0; }
      dir="$(timeout 10 uv cache dir 2>/dev/null)"
      b="$([ -d "$dir" ] && timeout 120 nice -n 19 du -sbx -- "$dir" 2>/dev/null | cut -f1)"
      [ "${b:-0}" -gt 0 ] || { echo '{"items":[]}'; exit 0; }
      tick=true; advice="Clean it."; lose="Only downloads. Your projects and tools stay."
      if [ "${UV_LINK_MODE:-}" = symlink ] || grep -qsE '^ *link-mode *= *"symlink"' "${XDG_CONFIG_HOME:-$HOME/.config}/uv/uv.toml" /etc/uv/uv.toml; then
        tick=false; advice="Keep it: uv is set to link your projects into this folder."; lose="Your Python projects and tools may stop working."
      fi
      echo "{\"items\":[{\"id\":\"uv-cache\",\"default\":$tick,\"name\":\"uv cache\",\"bytes\":null,\"holds\":$b,\"detail\":$(s "The cache is $(numfmt --to=iec --suffix=B "$b"); pruning drops what can be downloaded again and keeps what was built here."),\"root\":false,\"permanent\":false,\"summary\":$(s "Downloaded Python packages; uv fetches them again if needed"),\"advice\":$(s "$advice"),\"from\":\"uv, a Python tool, kept them on this computer.\",\"lose\":$(s "$lose"),\"back\":\"uv downloads them again when needed.\"}]}"
    else
      # --ci keeps wheels built locally and drops ones that can be downloaded again.
      uv cache prune --ci >&2 || { echo '{"cleaned":[],"failed":[{"id":"uv-cache","error":"uv cache prune failed"}]}'; exit 0; }
      echo '{"cleaned":["uv-cache"],"failed":[]}'
    fi ;;
  snapshot)
    # Tools from the package index only: a git, URL or path source would install a different thing by name.
    dir="$(uv tool dir)" || { echo "uv tool dir failed" >&2; exit 1; }
    python3 - "$dir" <<'PY'
import json, sys, tomllib
from pathlib import Path
rows = []
root = Path(sys.argv[1]) if sys.argv[1] else None
for d in sorted(root.iterdir()) if root and root.is_dir() else []:
    try:
        reqs = tomllib.loads((d / "uv-receipt.toml").read_text())["tool"].get("requirements", [])
    except (OSError, KeyError, ValueError):
        continue
    if not reqs:
        continue
    if any(k in reqs[0] for k in ("git", "url", "path", "directory", "editable")):
        print(f"uv: {d.name} is installed from {next(k for k in ('git', 'url', 'path', 'directory', 'editable') if k in reqs[0])}; not recorded", file=sys.stderr)
        continue
    rows.append(reqs[0]["name"])
print(json.dumps({"items": rows}))
PY
    ;;
  restore)
    shift; dry=0; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
    tools() { uv tool list 2>/dev/null | awk '!/^-/ {print $1}'; }
    have_now="$(tools)"; install=(); have=(); skipped=(); go=(); ok=(); failed=()
    for id in "$@"; do
      if [[ "$id" == -* || ! "$id" =~ ^[A-Za-z0-9._-]+$ ]]; then skipped+=("{\"id\":$(s "$id"),\"reason\":\"not a package name\"}")
      elif grep -qixF -- "$id" <<<"$have_now"; then have+=("$(s "$id")")
      else install+=("$(s "$id")"); go+=("$id"); fi
    done
    if [ $dry = 1 ]; then echo "{\"install\":[$(join "${install[@]}")],\"have\":[$(join "${have[@]}")],\"skipped\":[$(join "${skipped[@]}")]}"; exit 0; fi
    for id in "${go[@]}"; do uv tool install -- "$id" >&2; done
    have_now="$(tools)"
    for id in "${go[@]}"; do
      if grep -qixF -- "$id" <<<"$have_now"; then ok+=("$(s "$id")"); else failed+=("{\"id\":$(s "$id"),\"error\":\"not installed after uv tool install; see the log\"}"); fi
    done
    echo "{\"installed\":[$(join "${ok[@]}")],\"failed\":[$(join "${failed[@]}")],\"notes\":[]}" ;;
  *) echo "uv plugin: unknown subcommand ${1:-}" >&2; exit 2 ;;
esac
