#!/usr/bin/env bash
# Builds the troupe-web bundle (app.js, app_bg.wasm, index.html, Inter faces) into <out dir>
# with the pinned Rune checkout's scripts/web-build.sh. web-size.mjs then writes Brotli copies
# of app_bg.wasm and app.js beside them (for the server to send as they are), prints their
# sizes and fails the build when app_bg.wasm is over its budget.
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
# Speed over size: opt-level 3 everywhere, since view build, layout and text run every frame.
# opt-level z made frames 20 to 45% slower in the #2880 A/B. Fat LTO drops what the module never
# calls. web-build.sh defaults to s and thin LTO and keeps what the caller sets; its --size preset
# would also run wasm-opt (see below).
CARGO_PROFILE_RELEASE_OPT_LEVEL=${CARGO_PROFILE_RELEASE_OPT_LEVEL:-3} \
CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-fat} \
RUSTFLAGS="-C target-feature=+simd128 ${RUSTFLAGS:-}" \
  bash "$rune_root/scripts/web-build.sh" troupe-web --out "$out" --no-html
# No wasm-opt pass: on this module -Oz cut the raw wasm by 11% but grew its Brotli copy by 4%,
# and the Brotli copy is what a browser downloads.
cp crates/web/index.html "$out/"
node "$here/web-size.mjs" "$out"
