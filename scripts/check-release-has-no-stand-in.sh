#!/usr/bin/env bash
# Fails when a release of `troupe-server` or of the app can be told to talk to a
# stand-in for the messenger. Only a debug build reads that variable (src-tauri/src/crew/
# messenger/telegram.rs): in a release, whoever sets it would be given the key.
#
# Usage: scripts/check-release-has-no-stand-in.sh [path/to/the/program]
set -euo pipefail

bin="${1:-src-tauri/target/release/troupe-server}"
[ -f "$bin" ] || { echo "error: $bin not found; build it first" >&2; exit 2; }

# Another variable it reads, so that a packed program or the wrong file does not pass.
grep -aqF 'TROUPE_REMOTE_POLICY' "$bin" || { echo "error: no names can be read in $bin; is it the right program?" >&2; exit 2; }
if grep -aqF 'TROUPE_TELEGRAM_STAND_IN' "$bin"; then
  echo "error: $bin reads TROUPE_TELEGRAM_STAND_IN; is it a debug build?" >&2
  exit 1
fi
echo "ok: $bin has no stand-in for the messenger"
