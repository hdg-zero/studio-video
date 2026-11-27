#!/usr/bin/env bash
# Renders the oracle images of tests/overlay_oracle.rs with the TypeScript studio (built): the
# overlay layer only (the 3-D canvas hidden, black behind), for each fixture project at TIMES.
#
#   STUDIO_ORACLE_HOME=/path/to/typescript/studio ./make-oracle.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
oracle="${STUDIO_ORACLE_HOME:?set STUDIO_ORACLE_HOME to the TypeScript studio}"
TIMES="3 5 14 20 28 34.2 38"
for name in landscape portrait; do
  work="$(mktemp -d)"
  mkdir -p "$work/p/.studio" "$work/p/scenes"
  cp "$here/$name/capsule.json" "$work/p/"
  cp "$here/$name/timeline.json" "$work/p/.studio/"
  printf 'export default { scenes: [] };\n' >"$work/p/scenes/index.ts"
  printf 'canvas { visibility: hidden !important; }\n' >"$work/p/styles.css"
  (cd "$work" && node "$oracle/bin/studio.mjs" stills ./p $TIMES --gpu cpu >/dev/null)
  mkdir -p "$here/oracle/$name"
  cp "$work"/p/.studio/stills/*.png "$here/oracle/$name/"
  rm -rf "$work"
done
