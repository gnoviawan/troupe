# The computer of the walk: a real troupe-server with the projects, chats and fake agents of the Android suite
# (apps/android/e2e/server-fixture.ts), controlled at $COMPUTER. For app.sh and check.sh, which end it.
# Env: TROUPE_SERVER_BIN. The server looks for gh in Homebrew's folder too, and the fixture ends when it finds
# the real one: `brew unlink gh` first.
COMPUTER=http://127.0.0.1:8190

# start_computer <folder for its logs>
start_computer() {
  mkdir -p "$1"
  # A Mac's temporary folder is behind a link, and the server knows its projects by their real place.
  TMPDIR="$(cd "${TMPDIR:-/tmp}" && pwd -P)"
  export TMPDIR
  E2E_PUBLIC_BASE=http://127.0.0.1:8188 E2E_OUT="$1" bun "$(dirname "${BASH_SOURCE[0]}")/../../android/e2e/server-fixture.ts" >"$1/fixture.log" 2>&1 &
  computer=$!
  trap 'kill "$computer" 2>/dev/null' EXIT
  for _ in $(seq 1 180); do
    [ -f "$1/fixture-ready" ] || { kill -0 "$computer" 2>/dev/null && sleep 1; }
  done
  [ -f "$1/fixture-ready" ] || { echo "::error::The server did not start"; cat "$1/fixture.log"; exit 1; }
}
