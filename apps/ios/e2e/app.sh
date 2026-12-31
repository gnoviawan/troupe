#!/usr/bin/env bash
# The real app on a booted simulator against a real troupe-server on this Mac: how fast it starts, then a
# filmed walk (AppTests). The computer, its chats and its agents are those of the Android suite
# (apps/android/e2e/server-fixture.ts).
# Env: UDID, OUT (where the evidence goes), DERIVED (what build-for-testing used), TROUPE_SERVER_BIN,
# CONFIGURATION (Debug, or Release).
set -uo pipefail
ios="$(cd "$(dirname "$0")/.." && pwd)"
walk="$(mktemp -d)"
mkdir -p "$OUT/server"

# The server looks for gh in Homebrew's folder too, and the fixture ends when it finds the real one: `brew unlink gh` first.
E2E_PUBLIC_BASE=http://127.0.0.1:8188 E2E_OUT="$OUT/server" bun "$ios/../android/e2e/server-fixture.ts" >"$OUT/server/fixture.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null' EXIT
for _ in $(seq 1 180); do
  [ -f "$OUT/server/fixture-ready" ] || { kill -0 "$server" 2>/dev/null && sleep 1; }
done
[ -f "$OUT/server/fixture-ready" ] || { echo "::error::The server did not start"; cat "$OUT/server/fixture.log"; exit 1; }

xcrun simctl status_bar "$UDID" override --time 9:41 --batteryState charged --batteryLevel 100 --cellularBars 4 --wifiBars 3
xcrun simctl ui "$UDID" appearance dark
# Else the first keyboard shows a lesson about sliding over the letters in place of its keys.
xcrun simctl spawn "$UDID" defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true

TEST_RUNNER_WALK_DIR="$walk" TEST_RUNNER_COMPUTER=http://127.0.0.1:8190 xcodebuild test-without-building -project "$ios/Troupe.xcodeproj" -scheme Troupe -configuration "${CONFIGURATION:-Debug}" \
  -only-testing:TroupeUITests/AppTests \
  -destination "id=$UDID" -derivedDataPath "$DERIVED" -resultBundlePath "$OUT/app.xcresult" >"$OUT/app.log" 2>&1 &
test=$!

until [ -e "$walk/ready" ] || ! kill -0 "$test" 2>/dev/null; do sleep 0.2; done
if [ -e "$walk/ready" ]; then
  xcrun simctl io "$UDID" recordVideo --codec=h264 --force "$walk/app.mp4" 2>"$walk/film.log" &
  film=$!
  until grep -q "Recording started" "$walk/film.log" || ! kill -0 "$film" 2>/dev/null; do sleep 0.1; done
  touch "$walk/filming"
  until [ -e "$walk/walked" ] || ! kill -0 "$test" 2>/dev/null; do sleep 0.2; done
  kill -INT "$film"
  wait "$film"
  touch "$walk/filmed"
fi
wait "$test"
result=$?
grep -E "Test Case|TEST EXECUTE|error:|measured" "$OUT/app.log"

cp "$walk"/*.png "$walk"/*.txt "$OUT/" 2>/dev/null
cp ~/Library/Logs/DiagnosticReports/Troupe-*.ips "$OUT/" 2>/dev/null
if [ -s "$walk/app.mp4" ]; then
  # The simulator films at the size of its screen and at 60 frames; half of both is sharp and small.
  ffmpeg -nostdin -y -v error -i "$walk/app.mp4" -vf "fps=30,scale=590:-2" -c:v libx264 -crf 25 -pix_fmt yuv420p -movflags +faststart "$OUT/app.mp4" ||
    cp "$walk/app.mp4" "$OUT/app.mp4"
fi
if [ "$result" -eq 0 ]; then rm -rf "$OUT/app.xcresult"; fi
exit "$result"
