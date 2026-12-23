#!/usr/bin/env bash
# Starts the isolated troupe-server fixture and the real Rune desktop app,
# then drives the Crew journey through RUNE_DRIVE_SOCK. The caller normally
# runs this under xvfb-run. Usage:
#   apps/rune/e2e/run-crew-e2e.sh <troupe-server-bin> <troupe-rune-bin> <out-dir>
set -uo pipefail

SERVER_BIN=${1:?troupe-server binary path required}
APP_BIN=${2:?troupe-rune binary path required}
OUT=$(realpath "${3:?artifact output directory required}")
REPO_ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
PORT=${E2E_PORT:-8288}
TOKEN=rune-crew-e2e-token

mkdir -p "$OUT/server" "$OUT/app-data"
rm -f "$OUT/server/fixture-ready" "$OUT/driver.sock"

export TROUPE_SERVER_BIN=$(realpath "$SERVER_BIN")
export E2E_OUT="$OUT/server"
export E2E_PORT="$PORT"

fixture_pid=
app_pid=
status=1
cleanup() {
  if [[ -n "$app_pid" ]] && kill -0 "$app_pid" 2>/dev/null; then
    kill "$app_pid" 2>/dev/null || true
  fi
  if [[ -n "$fixture_pid" ]] && kill -0 "$fixture_pid" 2>/dev/null; then
    kill "$fixture_pid" 2>/dev/null || true
  fi
  sleep 1
  if [[ -n "$app_pid" ]] && kill -0 "$app_pid" 2>/dev/null; then kill -9 "$app_pid" 2>/dev/null || true; fi
  if [[ -n "$fixture_pid" ]] && kill -0 "$fixture_pid" 2>/dev/null; then kill -9 "$fixture_pid" 2>/dev/null || true; fi
  mkdir -p "$OUT/app-logs"
  if [[ -d "$OUT/app-data/logs" ]]; then cp -a "$OUT/app-data/logs/." "$OUT/app-logs/" 2>/dev/null || true; fi
  exit "$status"
}
trap cleanup EXIT INT TERM

bun "$REPO_ROOT/apps/rune/e2e/server-fixture.ts" >"$OUT/fixture.log" 2>&1 &
fixture_pid=$!

for _ in $(seq 1 240); do
  [[ -f "$OUT/server/fixture-ready" ]] && break
  if ! kill -0 "$fixture_pid" 2>/dev/null; then
    echo "server fixture exited before it was ready" >&2
    cat "$OUT/fixture.log" >&2 || true
    exit 1
  fi
  sleep 0.25
done
if [[ ! -f "$OUT/server/fixture-ready" ]]; then
  echo "server fixture did not become ready" >&2
  cat "$OUT/fixture.log" >&2 || true
  exit 1
fi

# The app attaches to the isolated server over loopback. Its own throwaway
# data dir holds only the device key and window state. Lavapipe gives wgpu a
# deterministic software Vulkan device under Xvfb. RUNE_CPU_FIRST=off keeps the
# window on the GPU path: the CPU-first path never presents a frame there.
if [[ -z "${VK_ICD_FILENAMES:-}" ]]; then
  icd=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json 2>/dev/null | head -1 || true)
  [[ -n "$icd" ]] && export VK_ICD_FILENAMES="$icd"
fi
# Exported, because the drive restarts the app with the same environment.
export TROUPE_SERVER_URL="http://127.0.0.1:${PORT}"
export TROUPE_SERVER_TOKEN="$TOKEN"
export TROUPE_RUNE_DATA_DIR="$OUT/app-data"
export RUNE_DRIVE_SOCK="$OUT/driver.sock"
export RUNE_CPU_FIRST=off
export RUST_LOG=info
export E2E_APP_BIN=$(realpath "$APP_BIN")
"$E2E_APP_BIN" >"$OUT/app-stdout.log" 2>&1 &
app_pid=$!

E2E_APP_PID="$app_pid" node "$REPO_ROOT/apps/rune/e2e/drive-crew.mjs" "$OUT/driver.sock" "$OUT"
status=$?
if [[ $status -ne 0 ]] && ! kill -0 "$app_pid" 2>/dev/null; then
  echo "troupe-rune exited during the drive" >&2
fi
exit "$status"
