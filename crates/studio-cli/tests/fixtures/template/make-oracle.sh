#!/usr/bin/env bash
# Renders the oracle images of tests/stills.rs with the TypeScript studio (built), for a project
# made by its `studio new demo` and the timeline stored next to this script: `oracle/` holds the
# 3-D layer alone, `oracle-all/` the whole picture (scenes, shots, titles, subtitles, dips,
# vignette).
#
#   STUDIO_ORACLE_HOME=/path/to/typescript/studio ./make-oracle.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
oracle="${STUDIO_ORACLE_HOME:?set STUDIO_ORACLE_HOME to the TypeScript studio}"
times=(4.7 11 17.4 23.8)
render() { # <output dir> [styles.css content]
  local work
  work="$(mktemp -d)"
  (cd "$work" && node "$oracle/bin/studio.mjs" new demo --dir . >/dev/null)
  mkdir -p "$work/demo/.studio"
  cp "$here/timeline.json" "$work/demo/.studio/timeline.json"
  if [ -n "${2:-}" ]; then printf '%s\n' "$2" >"$work/demo/styles.css"; fi
  (cd "$work" && node "$oracle/bin/studio.mjs" stills ./demo "${times[@]}" --gpu cpu)
  rm -rf "${here:?}/$1"
  mkdir -p "$here/$1"
  cp "$work"/demo/.studio/stills/*.png "$here/$1/"
  rm -rf "$work"
}
render oracle '#ui, #fade, #visual, #vig { display: none !important; }'
render oracle-all
