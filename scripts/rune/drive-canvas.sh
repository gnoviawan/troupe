#!/usr/bin/env bash
# Runs scripts/rune/drive-canvas.mjs against a real `canvas-live` window. Needs a display
# (xvfb-run on CI), xdotool and ImageMagick. Saves the frames and the app's log in <out dir>.
#   scripts/rune/drive-canvas.sh <canvas-live binary> <out dir>
set -euo pipefail

bin=$1
out=$(realpath -m "$2")
mkdir -p "$out"
dir=$(mktemp -d)

RUNE_DRIVE_SOCK="$dir/drive.sock" "$bin" > "$out/app.log" 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; rm -rf "$dir"' EXIT

code=0
timeout 150 node "$(dirname "$0")/drive-canvas.mjs" "$dir/drive.sock" "$out" || code=$?
[ "$code" -eq 0 ] || tail -60 "$out/app.log"
exit "$code"
