#!/usr/bin/env bash
# Renders the oracle images of tests/stills.rs with the TypeScript studio (built), for the
# template's TypeScript scenes and the timeline stored next to this script.
#
#   STUDIO_ORACLE_HOME=/path/to/typescript/studio ./make-oracle.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
oracle="${STUDIO_ORACLE_HOME:?set STUDIO_ORACLE_HOME to the TypeScript studio}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/demo/.studio"
cp -r "$oracle/templates/capsule/." "$work/demo/"
cp "$here/timeline.json" "$work/demo/.studio/timeline.json"
# the 3-D layer only: titles, subtitles, fades, visuals and the vignette are phase P4
printf '#ui, #fade, #visual, #vig { display: none !important; }\n' >"$work/demo/styles.css"
(cd "$work" && node "$oracle/bin/studio.mjs" stills ./demo 4.7 11 17.4 23.8 --gpu cpu)
mkdir -p "$here/oracle"
cp "$work"/demo/.studio/stills/*.png "$here/oracle/"
