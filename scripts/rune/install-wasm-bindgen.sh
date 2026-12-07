#!/usr/bin/env bash
# Installs the wasm-bindgen CLI matching the version pinned in Cargo.lock.
# Reuses an existing binary in PATH, downloads the SHA-256-verified Linux x64
# musl release tarball when available, and falls back to cargo install.
set -euo pipefail

lockfile="${1:-Cargo.lock}"
version="$(node -e '
  const text = require("node:fs").readFileSync(process.argv[1], "utf8");
  const match = text.match(/name = "wasm-bindgen"\r?\nversion = "([^"]+)"/);
  if (!match) { console.error("wasm-bindgen not found in " + process.argv[1]); process.exit(1); }
  console.log(match[1]);
' "$lockfile")"

if command -v wasm-bindgen >/dev/null 2>&1 &&
   wasm-bindgen --version 2>/dev/null | grep -qxF "wasm-bindgen $version"; then
  echo "wasm-bindgen $version already installed"
  exit 0
fi

bin_dir="${CARGO_HOME:-$HOME/.cargo}/bin"
mkdir -p "$bin_dir"

expected_sha=""
if [ "$(uname -s)-$(uname -m)" = "Linux-x86_64" ]; then
  case "$version" in
    0.2.129) expected_sha="82d12bb940e2d4e72e0d5605387fc1b8ca179044e012b620f0ce4e7440e8320e" ;;
  esac
fi

if [ -n "$expected_sha" ]; then
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  slug="wasm-bindgen-${version}-x86_64-unknown-linux-musl"
  url="${WASM_BINDGEN_RELEASE_BASE:-https://github.com/wasm-bindgen/wasm-bindgen/releases/download}/${version}/${slug}.tar.gz"
  if curl -fsSL "$url" -o "$tmp/wb.tar.gz" &&
     echo "${expected_sha}  $tmp/wb.tar.gz" | sha256sum -c - >/dev/null 2>&1; then
    tar -xzf "$tmp/wb.tar.gz" -C "$tmp"
    install -m 0755 "$tmp/$slug/wasm-bindgen" "$bin_dir/wasm-bindgen"
    install -m 0755 "$tmp/$slug/wasm-bindgen-test-runner" "$bin_dir/wasm-bindgen-test-runner"
    echo "Installed prebuilt wasm-bindgen $version into $bin_dir"
    exit 0
  fi
  echo "Prebuilt wasm-bindgen $version unavailable or checksum mismatch; falling back to cargo install" >&2
fi

cargo install wasm-bindgen-cli --version "$version" --locked
