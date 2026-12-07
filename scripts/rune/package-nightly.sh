#!/usr/bin/env bash
# Packs the nightly Rune archives (Linux and macOS; Windows uses package-nightly.ps1).
#
#   scripts/rune/package-nightly.sh desktop <version> <target> <troupe-rune> <troupe-server> <out dir>
#     -> <out dir>/troupe-rune-<version>-<target>.tar.gz holding troupe-rune, troupe-server and
#        VERSION at its root, so `tar xf ... && ./troupe-rune` starts the app beside its server.
#   scripts/rune/package-nightly.sh web <version> <troupe-web bundle dir> <out dir>
#     -> <out dir>/troupe-rune-web-<version>.tar.gz: the bundle's files plus VERSION at its root,
#        ready for `troupe-server --experimental-rune-client --rune-web-dir <extracted dir>`.
#
# Prints the archive's path. Signing is the caller's step (`tauri signer sign`).
set -euo pipefail

usage() {
  sed -n '2,10p' "$0" >&2
  exit 2
}

check_version() {
  [[ "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || {
    echo "not a semver version: $1" >&2
    exit 2
  }
}

# Archive entries owned by root, not the build user.
if tar --version 2>/dev/null | grep -q 'GNU tar'; then
  owner=(--owner=0 --group=0 --numeric-owner)
else
  owner=(--uid 0 --gid 0)
fi

kind=${1:-}
case "$kind" in
  desktop)
    [[ $# -eq 6 ]] || usage
    version=$2 target=$3 desktop=$4 server=$5 out=$6
    check_version "$version"
    [[ "$target" =~ ^(linux|macos)-(x64|aarch64)$ ]] || {
      echo "not a Unix nightly target: $target" >&2
      exit 2
    }
    for bin in "$desktop" "$server"; do
      [[ -s "$bin" ]] || {
        echo "missing binary: $bin" >&2
        exit 1
      }
    done
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
    cp "$desktop" "$stage/troupe-rune"
    cp "$server" "$stage/troupe-server"
    chmod 0755 "$stage/troupe-rune" "$stage/troupe-server"
    printf '%s\n' "$version" > "$stage/VERSION"
    mkdir -p "$out"
    archive="$(cd "$out" && pwd)/troupe-rune-$version-$target.tar.gz"
    tar "${owner[@]}" -czf "$archive" -C "$stage" troupe-rune troupe-server VERSION
    ;;
  web)
    [[ $# -eq 4 ]] || usage
    version=$2 bundle=$3 out=$4
    check_version "$version"
    [[ -s "$bundle/index.html" ]] || {
      echo "not a web bundle (no index.html): $bundle" >&2
      exit 1
    }
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
    cp -R "$bundle/." "$stage/"
    printf '%s\n' "$version" > "$stage/VERSION"
    mkdir -p "$out"
    archive="$(cd "$out" && pwd)/troupe-rune-web-$version.tar.gz"
    (cd "$stage" && find . -type f | LC_ALL=C sort | sed 's|^\./||' > "$stage.list")
    tar "${owner[@]}" -czf "$archive" -C "$stage" -T "$stage.list"
    rm -f "$stage.list"
    ;;
  *)
    usage
    ;;
esac

echo "$archive"
