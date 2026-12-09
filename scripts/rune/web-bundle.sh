#!/usr/bin/env bash
# Builds the troupe-web bundle (app.js, app_bg.wasm, index.html, Inter faces) into <out dir>
# with the pinned Rune checkout's scripts/web-build.sh. Needs the wasm32 target and a
# wasm-bindgen CLI at the version in apps/rune/Cargo.lock.
#   scripts/rune/web-bundle.sh <out dir>
set -euo pipefail

out=$(mkdir -p "$1" && cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../../apps/rune"
# Cargo checks the pinned rev out; `cargo metadata` reports where.
# `0004` puts a text field's name and hint in the web mirror. It applies on the
# pinned rev by itself. The other patches stay out of this build.
rune_root=$(node -e "
  const m = JSON.parse(require('node:child_process').execSync('cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown', { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 }));
  const p = m.packages.find((p) => p.name === 'rune');
  const path = require('node:path');
  console.log(path.dirname(path.dirname(path.dirname(p.manifest_path))));
")
# Cargo fingerprints a git dependency by its commit. A dirty patch does not
# rebuild until that package is cleaned.
log=$(node "$here/apply-patches.mjs" --in-place "$rune_root" --only 0004-web-a11y-text-field-name.patch)
printf '%s\n' "$log"
if [[ $log == *'applied '* ]]; then
  cargo clean -p rune --target wasm32-unknown-unknown --profile release
fi
bash "$rune_root/scripts/web-build.sh" troupe-web --out "$out" --no-html
cp crates/web/index.html "$out/"
