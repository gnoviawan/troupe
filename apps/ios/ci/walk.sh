#!/usr/bin/env bash
# Walks the built app on a booted simulator (TourTests), films only the walk and keeps its pictures.
# Env: UDID, OUT (where the evidence goes), DERIVED (what build-for-testing used).
set -uo pipefail
ios="$(cd "$(dirname "$0")/.." && pwd)"
walk="$(mktemp -d)"
mkdir -p "$OUT"

xcrun simctl status_bar "$UDID" override --time 9:41 --batteryState charged --batteryLevel 100 --cellularBars 4 --wifiBars 3
xcrun simctl ui "$UDID" appearance dark
# Else the first keyboard shows a lesson about sliding over the letters in place of its keys.
xcrun simctl spawn "$UDID" defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true

TEST_RUNNER_WALK_DIR="$walk" xcodebuild test-without-building -project "$ios/Troupe.xcodeproj" -scheme Troupe \
  -destination "id=$UDID" -derivedDataPath "$DERIVED" -resultBundlePath "$OUT/walk.xcresult" >"$OUT/walk.log" 2>&1 &
test=$!

until [ -e "$walk/ready" ] || ! kill -0 "$test" 2>/dev/null; do sleep 0.2; done
if [ -e "$walk/ready" ]; then
  xcrun simctl io "$UDID" recordVideo --codec=h264 --force "$walk/walk.mp4" 2>"$walk/film.log" &
  film=$!
  for _ in {1..200}; do
    if grep -q "Recording started" "$walk/film.log" || ! kill -0 "$film" 2>/dev/null; then break; fi
    sleep 0.1
  done
  touch "$walk/filming"
  until [ -e "$walk/walked" ] || ! kill -0 "$test" 2>/dev/null; do sleep 0.2; done
  kill -INT "$film" 2>/dev/null
  for _ in {1..300}; do
    kill -0 "$film" 2>/dev/null || break
    sleep 0.2
  done
  kill -KILL "$film" 2>/dev/null
  wait "$film"
  touch "$walk/filmed"
fi
wait "$test"
result=$?
grep -E "Test Case|TEST EXECUTE|error:" "$OUT/walk.log"

cp "$walk"/*.png "$OUT/" 2>/dev/null
if [ -s "$walk/walk.mp4" ]; then
  # The simulator films at the size of its screen and at 60 frames; half of both is sharp and small.
  ffmpeg -nostdin -y -v error -i "$walk/walk.mp4" -vf "fps=30,scale=590:-2" -c:v libx264 -crf 27 -pix_fmt yuv420p -movflags +faststart "$OUT/walk.mp4" || {
    echo "::error::ffmpeg cannot read the film of the walk; it is kept as it was filmed."
    cp "$walk/walk.mp4" "$OUT/walk.mp4"
    if [ "$result" -eq 0 ]; then result=1; fi
  }
  ls -l "$walk/walk.mp4" "$OUT/walk.mp4"
fi
if [ "$result" -eq 0 ]; then rm -rf "$OUT/walk.xcresult"; fi
if [ "$result" -eq 0 ] && { [ ! -s "$OUT/walk.mp4" ] || ! ls "$OUT"/*.png >/dev/null 2>&1; }; then
  echo "::error::The walk passed, but its film or its pictures are missing."
  cat "$walk/film.log" 2>/dev/null
  result=1
fi
exit "$result"
