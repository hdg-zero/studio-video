#!/usr/bin/env bash
# Renders the oracle images of tests/visuals_oracle.rs with the TypeScript studio (built): the
# ready-made shots only (the 3-D canvas, texts, dip and vignette hidden, black behind), for each
# fixture project at TIMES (each shot during its reveals and once settled, then the credits).
#
#   STUDIO_ORACLE_HOME=/path/to/typescript/studio ./make-oracle.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
oracle="${STUDIO_ORACLE_HOME:?set STUDIO_ORACLE_HOME to the TypeScript studio}"
TIMES="1.6 5.5 7.6 11.5 13.6 17.5 19.6 23.5 25.6 29.5 31.6 35.5 37.6 41.5 43.6 47.5 49.6 53.5 55.6 59.5 61"
for name in landscape portrait; do
  work="$(mktemp -d)"
  mkdir -p "$work/p/.studio" "$work/p/scenes"
  cp "$here/$name/capsule.json" "$work/p/"
  cp "$here/$name/timeline.json" "$work/p/.studio/"
  cp -r "$here/media" "$work/p/media"
  printf 'export default { scenes: [] };\n' >"$work/p/scenes/index.ts"
  printf 'canvas { visibility: hidden !important; }\n#ui, #fade, #vig { display: none !important; }\n' >"$work/p/styles.css"
  (cd "$work" && node "$oracle/bin/studio.mjs" stills ./p $TIMES --gpu cpu >/dev/null)
  rm -rf "$here/oracle/$name"
  mkdir -p "$here/oracle/$name"
  for f in "$work"/p/.studio/stills/*.png; do
    # palette-free 8-bit RGB, the smallest lossless form of these frames
    ffmpeg -hide_banner -loglevel error -y -i "$f" -pix_fmt rgb24 "$here/oracle/$name/$(basename "$f")"
  done
  rm -rf "$work"
done
