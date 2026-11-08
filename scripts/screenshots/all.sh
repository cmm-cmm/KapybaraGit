#!/usr/bin/env bash
# Regenerates the main screenshots in docs/screenshots from the Rust binary.
# Usage: scripts/screenshots/all.sh [kapygit binary]   (needs: pip install pyte, Node + Playwright)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
binary="${1:-$repo/target/release/kapygit}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
"$here/demo-workspace.sh" "$work" > /dev/null
mkdir -p "$work/home"
for lang in vi en; do
  python3 - "$work" "$lang" <<'PY'
import json, sys
work, lang = sys.argv[1], sys.argv[2]
repos = [f"{work}/projects/{name}" for name in ["api", "web", "mobile", "docs"]]
json.dump({"version": 1, "target": "dev", "refreshSeconds": 0, "language": lang, "repos": repos,
           "metadata": {repos[0]: {"name": "api", "notes": "REST API · Node service", "addedAt": "2026-11-01T00:00:00Z"}}},
          open(f"{work}/home/config-{lang}.json", "w"))
PY
done
shot() { # name lang cols rows keys...
  local name=$1 lang=$2 cols=$3 rows=$4; shift 4
  HOME="$work/home" python3 -I "$here/capture.py" "$binary" "$work/home/config-$lang.json" "$work" "$repo/docs/screenshots/$name.png" "$cols" "$rows" "$@"
}
shot dashboard vi 120 36
shot dashboard-en en 120 36
shot graph vi 120 36 2
shot graph-en en 120 36 2
shot dialog-merge vi 120 36 m
shot logs vi 120 36 3
shot workers vi 120 36 4
shot settings vi 120 36 5
shot command-palette vi 120 36 '\x10'
