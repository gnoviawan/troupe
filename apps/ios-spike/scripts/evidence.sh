#!/usr/bin/env bash
# Drives both spike apps on a booted simulator and writes the K0 evidence to $OUT:
# launch times, screenshots (default and largest Dynamic Type), scroll videos, framework sizes
# and the Swift API excerpt. Run from apps/ios-spike after Gradle and xcodebuild build-for-testing.
# Env: UDID (booted simulator), OUT (evidence dir), DERIVED (xcodebuild -derivedDataPath).
# Every section runs even when an earlier one fails; the exit status reports any failure.
set -uo pipefail
status=0
fail() { echo "FAILED: $*"; status=1; }

HERE="$(cd "$(dirname "$0")" && pwd)"
SPIKE="$(cd "$HERE/.." && pwd)"
PRODUCTS="$DERIVED/Build/Products/Release-iphonesimulator"
A=dev.usetroupe.spike.a
B=dev.usetroupe.spike.b
mkdir -p "$OUT"

xcrun simctl install "$UDID" "$PRODUCTS/SpikeA.app" || fail "install SpikeA"
xcrun simctl install "$UDID" "$PRODUCTS/SpikeB.app" || fail "install SpikeB"
xcrun simctl status_bar "$UDID" override --time 9:41 --batteryState charged --batteryLevel 100 --cellularBars 4 --wifiBars 3
xcrun simctl ui "$UDID" appearance light
xcrun simctl ui "$UDID" content_size large

echo "== launch times"
python3 "$HERE/launch_times.py" "$UDID" "$OUT/launch-times.json" | tee "$OUT/launch-times.txt" || fail "launch times"

shot() {
  local bundle=$1 file=$2
  shift 2
  # Terminate both apps so the status bar shows no "back to the other app" breadcrumb.
  xcrun simctl terminate "$UDID" "$A" >/dev/null 2>&1 || true
  xcrun simctl terminate "$UDID" "$B" >/dev/null 2>&1 || true
  sleep 1
  xcrun simctl launch "$UDID" "$bundle" "$@" >/dev/null || { fail "launch $bundle for $file"; return; }
  sleep 5
  xcrun simctl io "$UDID" screenshot "$OUT/$file" || fail "screenshot $file"
}

echo "== screenshots"
shot $A a-projects.png
shot $A a-chat.png -openProject fixture-proj-a
shot $B b-projects.png
shot $B b-chat.png -openProject fixture-proj-a
xcrun simctl ui "$UDID" content_size accessibility-extra-extra-extra-large
shot $A a-dyntype.png -openProject fixture-proj-a
shot $A a-dyntype-projects.png
shot $B b-dyntype.png -openProject fixture-proj-a
shot $B b-dyntype-projects.png
xcrun simctl ui "$UDID" content_size large
xcrun simctl terminate "$UDID" $A >/dev/null 2>&1 || true
xcrun simctl terminate "$UDID" $B >/dev/null 2>&1 || true

echo "== scroll videos"
record() {
  local scheme=$1 file=$2
  xcrun simctl io "$UDID" recordVideo --codec=h264 --force "$OUT/$file" &
  local recorder=$!
  sleep 2
  local result=0
  xcodebuild test-without-building -project "$SPIKE/iosApp/TroupeSpike.xcodeproj" -scheme "$scheme" \
    -configuration Release -destination "id=$UDID" -derivedDataPath "$DERIVED" \
    -resultBundlePath "$RUNNER_TEMP/$scheme-uitest.xcresult" >"$OUT/$scheme-uitest.log" 2>&1 || result=1
  kill -INT "$recorder"
  wait "$recorder" || true
  grep -E "K0 |Test Case|TEST (SUCCEEDED|FAILED)|error:" "$OUT/$scheme-uitest.log" || true
  [ $result -eq 0 ] || fail "UI test $scheme"
}
record SpikeA a-scroll.mp4
record SpikeB b-scroll.mp4

echo "== sizes"
{
  printf '%-8s %-14s %14s %14s %14s %12s %12s\n' variant framework "binary bytes" "stripped" "app bundle KB" "app zip KB" "arch"
  for spec in A:SpikeA:TroupeCore B:SpikeB:TroupeCompose; do
    IFS=: read -r variant app framework <<<"$spec"
    binary="$PRODUCTS/$app.app/Frameworks/$framework.framework/$framework"
    [ -f "$binary" ] || { echo "$variant: $binary missing"; continue; }
    bytes=$(stat -f%z "$binary")
    cp "$binary" "$RUNNER_TEMP/$framework.stripped"
    xcrun strip -x "$RUNNER_TEMP/$framework.stripped" 2>/dev/null || true
    stripped=$(stat -f%z "$RUNNER_TEMP/$framework.stripped")
    bundle_kb=$(du -sk "$PRODUCTS/$app.app" | cut -f1)
    (cd "$PRODUCTS" && zip -qry "$RUNNER_TEMP/$app.zip" "$app.app")
    zip_kb=$(( $(stat -f%z "$RUNNER_TEMP/$app.zip") / 1024 ))
    arch=$(lipo -archs "$binary")
    printf '%-8s %-14s %14s %14s %14s %12s %12s\n' "$variant" "$framework" "$bytes" "$stripped" "$bundle_kb" "$zip_kb" "$arch"
  done
  echo
  echo "Release frameworks for iosSimulatorArm64, dynamic, embedded in Release .app builds."
  echo "binary bytes: the framework Mach-O as embedded; stripped: after strip -x; app zip: the whole .app zipped."
} | tee "$OUT/size.txt"
swift "$HERE/render_text.swift" "$OUT/size.txt" "$OUT/size.png" || fail "render size.png"

echo "== swift api"
# Xcode strips Headers from embedded frameworks, so read the framework Gradle linked.
FRAMEWORK_DIR="$SPIKE/shared/build/bin/iosSimulatorArm64/releaseFramework"
HEADER="$FRAMEWORK_DIR/TroupeCore.framework/Headers/TroupeCore.h"
SKIE_SWIFT=$(find "$SPIKE/shared/build" -path '*skie*' -name '*.swift' 2>/dev/null || true)
SDK=$(xcrun --sdk iphonesimulator --show-sdk-path)
xcrun swift-synthesize-interface -module-name TroupeCore -F "$FRAMEWORK_DIR" \
  -target arm64-apple-ios17.0-simulator -sdk "$SDK" >"$OUT/TroupeCore.swiftinterface.txt" 2>"$OUT/swift-synthesize.log" \
  || echo "swift-synthesize-interface unavailable or failed, see swift-synthesize.log"
{
  echo "// iosApp/SpikeA/ProjectListView.swift: consuming SpikeStore.projects (a Kotlin StateFlow), as written"
  sed -n '/swift-api:begin/,/swift-api:end/p' "$SPIKE/iosApp/SpikeA/ProjectListView.swift" | grep -v swift-api
  echo
  echo "// How Swift sees SpikeStore after SKIE (swift-synthesize-interface on TroupeCore.framework)"
  if [ -s "$OUT/TroupeCore.swiftinterface.txt" ]; then
    awk '/class SpikeStore/,/^}/' "$OUT/TroupeCore.swiftinterface.txt" | grep -v '^ *$' | head -14
  else
    echo "(interface not synthesized; Objective-C header instead)"
    awk '/@interface [A-Za-z]*SpikeStore[ :]/,/@end/' "$HEADER" | head -14
  fi
  echo
  echo "// Sealed MdBlock becomes an exhaustive Swift enum (SKIE onEnum)"
  MDBLOCK=$(printf '%s\n' $SKIE_SWIFT | grep 'MdBlock.swift$' | head -1)
  if [ -n "$MDBLOCK" ]; then
    grep -m1 -E "public func onEnum" "$MDBLOCK" | sed 's/^ *//'
    grep -E "^ *case md[A-Z]" "$MDBLOCK" | sed 's/^ */  /' | head -8
  fi
} | tee "$OUT/swift-api.txt"
swift "$HERE/render_text.swift" "$OUT/swift-api.txt" "$OUT/swift-api.png" || fail "render swift-api.png"
cp "$HEADER" "$OUT/TroupeCore.h" || fail "copy TroupeCore.h"
if [ -n "$SKIE_SWIFT" ]; then
  mkdir -p "$OUT/skie-swift"
  for f in $SKIE_SWIFT; do cp "$f" "$OUT/skie-swift/"; done
fi

exit $status
