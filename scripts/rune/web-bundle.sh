#!/usr/bin/env bash
# Builds the troupe-web bundle (app.js, app_bg.wasm, index.html, Inter faces) into <out dir>
# with the pinned Rune checkout's scripts/web-build.sh. Needs the wasm32 target and a
# wasm-bindgen CLI at the version in apps/rune/Cargo.lock.
#   scripts/rune/web-bundle.sh <out dir>
set -euo pipefail

out=$(mkdir -p "$1" && cd "$1" && pwd)
cd "$(dirname "$0")/../../apps/rune"
# Cargo checks the pinned rev out; `cargo metadata` reports where.
rune_root=$(node -e "
  const m = JSON.parse(require('node:child_process').execSync('cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown', { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 }));
  const p = m.packages.find((p) => p.name === 'rune');
  const path = require('node:path');
  console.log(path.dirname(path.dirname(path.dirname(p.manifest_path))));
")
bash "$rune_root/scripts/web-build.sh" troupe-web --out "$out" --no-html
cp crates/web/index.html "$out/"
