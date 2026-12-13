#!/usr/bin/env bash
# Builds the troupe-web bundle (app.js, app_bg.wasm, index.html, Inter faces) into <out dir>
# with the pinned Rune checkout's scripts/web-build.sh and optimizes the wasm with wasm-opt.
# web-size.mjs then writes Brotli and gzip copies of app_bg.wasm and app.js beside them (for the
# server to send as they are) and prints their sizes.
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
bash "$here/install-binaryen.sh"
# wasm SIMD: Rune's glyph coverage takes its 128-bit lane path and LLVM vectorizes the CPU
# canvas's pixel loops. Browsers without it (Safari before 16.4, Chrome before 91) can't load
# the module. web-build.sh appends its own flags to RUSTFLAGS.
# Size first: opt-level z and fat LTO, except the paint crates apps/rune/Cargo.toml keeps at 3.
# web-build.sh defaults to s and thin LTO and keeps what the caller sets.
CARGO_PROFILE_RELEASE_OPT_LEVEL=${CARGO_PROFILE_RELEASE_OPT_LEVEL:-z} \
CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-fat} \
RUSTFLAGS="-C target-feature=+simd128 ${RUSTFLAGS:-}" \
  bash "$rune_root/scripts/web-build.sh" troupe-web --out "$out" --no-html
# The pinned wasm-opt instead of web-build.sh's --opt, which lists features without SIMD. With
# no feature flags, wasm-opt takes them (SIMD included) from the module's target_features section.
node "$here/web-size.mjs" "$out"
wasm-opt -Oz "$out/app_bg.wasm" -o "$out/app_bg.opt.wasm"
mv "$out/app_bg.opt.wasm" "$out/app_bg.wasm"
cp crates/web/index.html "$out/"
node "$here/web-size.mjs" "$out"
