#!/usr/bin/env bash
# Builds and signs the upgrade test's fake Rune archive (step 6 of upgrade-test.sh): a
# `troupe-rune` that exits 1 at once, and its VERSION. It reads nothing from the candidate, so
# the job that holds the updater key never touches the candidate's files, and the test never
# holds the key.
#
#   TAURI_SIGNING_PRIVATE_KEY=... scripts/rune/upgrade-fake-archive.sh <fake version> <out dir>
#
# The fake's version: 0.0.1 for a nightly candidate (older, so the candidate's own archive is
# the "new good" one), the candidate's own version for a stable one (stable runs only its own).
# Writes <out dir>/troupe-rune-<version>-linux-x64.tar.gz and its .sig. `TAURI_SIGNER` is the
# command that runs `tauri signer` (default `npx --yes @tauri-apps/cli@2.12.2`).
set -euo pipefail

version=${1:?fake version}
out=${2:?out dir}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || { echo "not a semver version: $version" >&2; exit 2; }
[[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]] || { echo "TAURI_SIGNING_PRIVATE_KEY is not set" >&2; exit 2; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/stage" "$out"
printf '#!/bin/sh\nexit 1\n' > "$work/stage/troupe-rune"
printf '%s\n' "$version" > "$work/stage/VERSION"
chmod 0755 "$work/stage/troupe-rune"
fake="$(cd "$out" && pwd)/troupe-rune-$version-linux-x64.tar.gz"
tar --owner=0 --group=0 --numeric-owner -czf "$fake" -C "$work/stage" troupe-rune VERSION

# shellcheck disable=SC2086 # TAURI_SIGNER is a command line
if ! timeout 300 ${TAURI_SIGNER:-npx --yes @tauri-apps/cli@2.12.2} signer sign "$fake" > "$work/sign.out" 2>&1 ||
  [[ ! -s "$fake.sig" ]]; then
  echo "cannot sign the fake archive:" >&2
  tail -n 5 "$work/sign.out" >&2
  exit 1
fi
echo "fake archive: $(basename "$fake")"
