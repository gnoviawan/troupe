#!/usr/bin/env bash
# Installs Binaryen's wasm-opt, at the version web-bundle.sh optimizes the troupe-web wasm with,
# into ${CARGO_HOME:-~/.cargo}/bin from the release tarball pinned by SHA-256. Does nothing when
# that version is already on PATH.
#   scripts/rune/install-binaryen.sh
set -euo pipefail

version=134
tag=version_134.a
expected_sha=1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd

if command -v wasm-opt >/dev/null 2>&1 && [ "$(wasm-opt --version 2>/dev/null)" = "wasm-opt version $version" ]; then
  exit 0
fi
if [ "$(uname -s)-$(uname -m)" != "Linux-x86_64" ]; then
  echo "Put Binaryen's wasm-opt version $version ($tag) on PATH" >&2
  exit 1
fi

release_base="${BINARYEN_RELEASE_BASE:-https://github.com/WebAssembly/binaryen/releases/download}"
case "$release_base" in
  file://*) expected_sha="${BINARYEN_TEST_SHA256:-$expected_sha}" ;;
esac
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL --retry 3 --retry-all-errors "$release_base/$tag/binaryen-$tag-x86_64-linux.tar.gz" -o "$tmp/binaryen.tar.gz"
if ! echo "$expected_sha  $tmp/binaryen.tar.gz" | sha256sum -c - >/dev/null 2>&1; then
  echo "Binaryen $tag checksum mismatch" >&2
  exit 1
fi
tar -xzf "$tmp/binaryen.tar.gz" -C "$tmp" "binaryen-$tag/bin/wasm-opt"
bin_dir="${CARGO_HOME:-$HOME/.cargo}/bin"
mkdir -p "$bin_dir"
install -m 0755 "$tmp/binaryen-$tag/bin/wasm-opt" "$bin_dir/wasm-opt"
echo "Installed wasm-opt version $version into $bin_dir"
