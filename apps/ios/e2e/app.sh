#!/usr/bin/env bash
# The real app on a booted simulator against a real troupe-server on this Mac: how fast it starts, then a
# filmed walk (AppTests).
# Env: UDID, OUT (where the evidence goes), DERIVED (what build-for-testing used), TROUPE_SERVER_BIN,
# CONFIGURATION (Debug, or Release), SCREENS (YES for a picture of every main screen in place of the walk).
set -uo pipefail
SCREENS="${SCREENS:-NO}"
ios="$(cd "$(dirname "$0")/.." && pwd)"
walk="$(mktemp -d)"
mkdir -p "$OUT"
# shellcheck source=computer.sh
source "$ios/e2e/computer.sh"
start_computer "$OUT/server"

xcrun simctl status_bar "$UDID" override --time 9:41 --batteryState charged --batteryLevel 100 --cellularBars 4 --wifiBars 3
xcrun simctl ui "$UDID" appearance dark
# Else the first keyboard shows a lesson about sliding over the letters in place of its keys.
xcrun simctl spawn "$UDID" defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true

# A photo in the format of the phone's own camera, larger than what the app sends, and a file on the phone.
sips -s format heic -z 3024 4032 "$ios/Troupe/Assets.xcassets/AppIcon.appiconset/AppIcon.png" --out "$walk/photo.heic" >/dev/null
xcrun simctl addmedia "$UDID" "$walk/photo.heic"
# "On My iPhone" is a folder of its own, which is there once the Files app was open.
xcrun simctl launch "$UDID" com.apple.DocumentsApp >/dev/null
files=""
for _ in $(seq 60); do
  for about in ~/Library/Developer/CoreSimulator/Devices/"$UDID"/data/Containers/Shared/AppGroup/*/.com.apple.mobile_container_manager.metadata.plist; do
    [ "$(plutil -extract MCMMetadataIdentifier raw "$about" 2>/dev/null)" = group.com.apple.FileProvider.LocalStorage ] && files="$(dirname "$about")/File Provider Storage"
  done
  [ -z "$files" ] || break
  sleep 1
done
[ -n "$files" ] || { echo "::error::The simulator has no folder for files on the phone"; exit 1; }
mkdir -p "$files" && echo "Dark mode follows the phone." >"$files/walk-notes.md"
# Files looks again with the file there. A file that iOS has not met yet can be shown and still be refused.
xcrun simctl terminate "$UDID" com.apple.DocumentsApp
xcrun simctl launch "$UDID" com.apple.DocumentsApp >/dev/null
sleep 5
xcrun simctl terminate "$UDID" com.apple.DocumentsApp

tests=(-only-testing:TroupeUITests/AppTests/testLaunch -only-testing:TroupeUITests/AppTests/testWalk)
[ "$SCREENS" = NO ] || tests=(-only-testing:TroupeUITests/AppTests/testScreens)
TEST_RUNNER_WALK_DIR="$walk" TEST_RUNNER_COMPUTER="$COMPUTER" TEST_RUNNER_SCREENS="$SCREENS" xcodebuild test-without-building -project "$ios/Troupe.xcodeproj" -scheme Troupe -configuration "${CONFIGURATION:-Debug}" \
  "${tests[@]}" \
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
[ -e "$walk/$([ "$SCREENS" = YES ] && echo pictured || echo walked)" ] || { echo "::error::Nobody walked through the app"; result=1; }
grep -E "Test Case|TEST EXECUTE|error:|measured" "$OUT/app.log"
# The touches that reached the app. Only a Debug build writes them.
xcrun simctl spawn "$UDID" log show --last 30m --style compact --predicate 'subsystem == "dev.usetroupe.ios" AND category == "touches"' >"$OUT/touches.log" 2>&1
xcrun simctl spawn "$UDID" log show --last 15m --style compact --info --debug --predicate 'process == "Troupe" OR process CONTAINS[c] "document"' 2>/dev/null | tail -c 60000000 | gzip >"$OUT/troupe.log.gz"
xcrun simctl spawn "$UDID" log show --last 15m --style compact --info --debug --predicate '(process == "backboardd" OR process == "SpringBoard" OR process == "filecoordinationd") AND (eventMessage CONTAINS[c] "touch" OR eventMessage CONTAINS[c] "gesture" OR eventMessage CONTAINS[c] "cancel" OR eventMessage CONTAINS[c] "digitizer" OR process == "filecoordinationd")' 2>/dev/null | tail -c 30000000 | gzip >"$OUT/system.log.gz"
if [ -e "$walk/no-file" ]; then
  # A simulator can list a file that iOS then cannot open, and the app never hears of the pick. iOS says so in its log.
  why="$(xcrun simctl spawn "$UDID" log show --last 30m --style compact --predicate 'process == "Troupe" AND subsystem == "com.apple.DocumentManager" AND eventMessage BEGINSWITH "Failed to create a url from bookmarkableString"' 2>/dev/null | grep -m1 -o "Failed to create a url.*")"
  if [ -n "$why" ]; then
    echo "::warning::SKIPPED picking a file: $why"
  else
    echo "::error::The picker of files stayed after a tap, and iOS gives no reason"
    result=1
  fi
fi

cp "$walk"/*.png "$walk"/*.txt "$OUT/" 2>/dev/null
cp ~/Library/Logs/DiagnosticReports/Troupe-*.ips "$OUT/" 2>/dev/null
if [ -s "$walk/app.mp4" ]; then
  # The simulator films at the size of its screen and at 60 frames; half of both is sharp and small.
  ffmpeg -nostdin -y -v error -i "$walk/app.mp4" -vf "fps=30,scale=590:-2" -c:v libx264 -crf 25 -pix_fmt yuv420p -movflags +faststart "$OUT/app.mp4" ||
    cp "$walk/app.mp4" "$OUT/app.mp4"
fi
exit "$result"
