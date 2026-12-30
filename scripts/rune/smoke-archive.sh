#!/usr/bin/env bash
# Starts an unpacked nightly Rune archive on a fresh data dir and proves it runs: the app starts
# its own troupe-server, that server answers /health, and the window draws. Saves a frame through
# the live driver and the window's text (one line per element) beside it. Linux needs a display
# (xvfb-run on CI); Windows uses smoke-archive.ps1.
#   scripts/rune/smoke-archive.sh <unpacked archive dir> <png path> [expected version]
set -euo pipefail

dir=$(cd "$1" && pwd)
png=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
expected=${3:-}
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
data="$tmp/data"
sock="$tmp/drive.sock"

version=$(tr -d '[:space:]' < "$dir/VERSION")
server_version_line=$("$dir/troupe-server" --version)
echo "VERSION: $version"
echo "troupe-server --version: $server_version_line"

# The archive, the version it was dispatched for and the server inside it must
# agree: a mismatch means the handoff would fetch a different Rune than this
# archive carries (S080 C1).
expected=${expected:-$version}
if [[ "$version" != "$expected" ]]; then
  echo "the archive's VERSION is $version, expected $expected" >&2
  exit 1
fi
server_version=${server_version_line#troupe-server }
server_version=${server_version%% *}
if [[ "$server_version" != "$expected" ]]; then
  echo "troupe-server reports $server_version, expected $expected" >&2
  exit 1
fi

RUNE_DRIVE_SOCK="$sock" TROUPE_RUNE_DATA_DIR="$data" "$dir/troupe-rune" > "$tmp/app.log" 2>&1 &
app=$!
cleanup() {
  kill "$app" 2>/dev/null || true
  wait "$app" 2>/dev/null || true
  # The app's own troupe-server can outlive the launcher for a moment and still be writing
  # under $data, so a failed removal of the throwaway dir must not fail a passing smoke.
  rm -rf "$tmp" 2>/dev/null || true
}
trap cleanup EXIT
fail() {
  echo "$1" >&2
  echo "--- app output" >&2
  cat "$tmp/app.log" >&2 || true
  find "$data" -name '*.log' -exec sh -c 'echo "--- $1"; tail -n 60 "$1"' _ {} \; >&2 || true
  exit 1
}

# The launcher writes last-port once its server answers.
port=""
for _ in $(seq 1 120); do
  kill -0 "$app" 2>/dev/null || fail "troupe-rune exited early"
  if [[ -s "$data/troupe-rune/last-port" ]]; then
    port=$(cat "$data/troupe-rune/last-port")
    break
  fi
  sleep 1
done
[[ -n "$port" ]] || fail "troupe-rune never started its troupe-server"
health=$(curl -fsS "http://127.0.0.1:$port/health") || fail "the server on $port does not answer /health"
echo "server /health on $port: $health"

# Let the shell connect and load before the frame.
sleep "${SMOKE_SETTLE_SECONDS:-20}"
node "$here/drive.mjs" --connect-timeout 60000 "$sock" '{"cmd":"tree"}' > "$tmp/tree.jsonl" ||
  fail "the live driver never reached the window"
node -e '
  const line = require("fs").readFileSync(process.argv[1], "utf8").trim().split("\n")[0];
  const elements = JSON.parse(line).elements ?? [];
  const texts = elements.flatMap((e) => [e.text, e.label].filter(Boolean));
  console.log(`window: ${elements.length} elements`);
  require("fs").writeFileSync(process.argv[2], texts.join("\n") + "\n");
  if (elements.length < 10) process.exit(1);
' "$tmp/tree.jsonl" "${png%.png}.txt" || fail "the window drew almost nothing"
node "$here/drive.mjs" "$sock" "{\"cmd\":\"snap\",\"path\":\"$png\"}" >/dev/null || fail "snap failed"
[[ -s "$png" ]] || fail "no frame at $png"
kill -0 "$app" 2>/dev/null || fail "troupe-rune exited during the smoke run"
echo "frame: $png"
