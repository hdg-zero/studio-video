#!/usr/bin/env bash
# Renders the oracle images of tests/overlay_oracle.rs with the TypeScript studio (built): the
# overlay layer only (the 3-D canvas hidden, black behind), for each fixture project at TIMES,
# with the runtime's styles alone (oracle/<name>) and with styled.css as the project's
# styles.css (oracle/<name>-styled).
#
#   STUDIO_ORACLE_HOME=/path/to/typescript/studio ./make-oracle.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
oracle="${STUDIO_ORACLE_HOME:?set STUDIO_ORACLE_HOME to the TypeScript studio}"
TIMES="3 5 14 20 28 34.2 38"
render() { # <fixture> <output name> <extra styles.css file or empty>
  local name="$1" out="$2" extra="$3" work
  work="$(mktemp -d)"
  mkdir -p "$work/p/.studio" "$work/p/scenes"
  cp "$here/$name/capsule.json" "$work/p/"
  cp "$here/$name/timeline.json" "$work/p/.studio/"
  printf 'export default { scenes: [] };\n' >"$work/p/scenes/index.ts"
  { if [ -n "$extra" ]; then cat "$extra"; fi; printf 'canvas { visibility: hidden !important; }\n'; } >"$work/p/styles.css"
  (cd "$work" && node "$oracle/bin/studio.mjs" stills ./p $TIMES --gpu cpu >/dev/null)
  mkdir -p "$here/oracle/$out"
  cp "$work"/p/.studio/stills/*.png "$here/oracle/$out/"
  rm -rf "$work"
}
for name in landscape portrait; do
  render "$name" "$name" ""
  render "$name" "$name-styled" "$here/styled.css"
done
