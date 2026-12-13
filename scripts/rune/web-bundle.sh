#!/usr/bin/env bash
# Builds the troupe-web bundle (app.js, app_bg.wasm, index.html, Inter faces) into <out dir>
# with the pinned Rune checkout's scripts/web-build.sh, then prints its size (web-size.mjs).
# Every workflow that ships the bundle calls this script, so they all build it the same way.
# Needs the wasm32 target and a wasm-bindgen CLI at the version in apps/rune/Cargo.lock.
#   scripts/rune/web-bundle.sh <out dir>
set -euo pipefail

out=$(mkdir -p "$1" && cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../../apps/rune"
# Cargo checks the pinned rev out; `cargo metadata` reports where.
# Troupe's patch series stays out of this build: it compiles the pinned rev as is.
rune_root=$(node -e "
  const m = JSON.parse(require('node:child_process').execSync('cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown', { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 }));
  const p = m.packages.find((p) => p.name === 'rune');
  const path = require('node:path');
  console.log(path.dirname(path.dirname(path.dirname(p.manifest_path))));
")
# wasm SIMD: Rune's glyph coverage takes its 128-bit lane path and LLVM vectorizes the CPU
# canvas's pixel loops. Browsers without it (Safari before 16.4, Chrome before 91) can't load
# the module. web-build.sh appends its own flags to RUSTFLAGS.
RUSTFLAGS="-C target-feature=+simd128 ${RUSTFLAGS:-}" \
  bash "$rune_root/scripts/web-build.sh" troupe-web --out "$out" --no-html
cp crates/web/index.html "$out/"
node "$here/web-size.mjs" "$out"
