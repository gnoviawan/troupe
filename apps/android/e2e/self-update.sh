#!/usr/bin/env bash
# The nightly updates itself on a booted emulator: version A is installed by hand, B comes by itself
# without a touch, C after a tap on "Update now". On Android 11 and older B needs that tap, and Android asks.
#
#   APKS=<folder with a.apk, b.apk, c.apk> apps/android/e2e/self-update.sh
#
# The three are staging builds with one key, rising version codes and -Ptroupe.updateFeed=http://10.0.2.2:8191,
# where this script serves what the nightly job publishes. Needs what run-suite.sh needs.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
OUT="$(mkdir -p "${E2E_OUT:-self-update-out}" && cd "${E2E_OUT:-self-update-out}" && pwd)"
export E2E_OUT="$OUT"
APP_ID=dev.usetroupe.android.staging
: "${APKS:?APKS must point at the folder with the three versions}"
source "$HERE/lib.sh"

say() { echo "$(date -u +%H:%M:%S) $*" | tee -a "$OUT/timeline.txt"; }

fail() {
  say "FAILED: $*"
  echo "::error::$*"
  exit 1
}

at_exit() {
  adb logcat -d -v time >"$OUT/logcat.txt" 2>&1 || true
  adb shell dumpsys package "$APP_ID" >"$OUT/package.txt" 2>&1 || true
  adb shell dumpsys jobscheduler "$APP_ID" >"$OUT/jobs.txt" 2>&1 || true
  adb exec-out screencap -p >"$OUT/last.png" || true
  kill "${feed_pid:-}" "${fixture_pid:-}" 2>/dev/null || true
}
trap at_exit EXIT

installed() { adb shell dumpsys package "$APP_ID" | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p' | head -n 1; }

package_of() {
  "$(find "$ANDROID_HOME/build-tools" -name aapt2 | sort -V | tail -n 1)" dump badging "$APKS/$1.apk" |
    sed -n "s/^package:.* $2='\([^']*\)'.*/\1/p"
}
code_of() { package_of "$1" versionCode; }
name_of() { package_of "$1" versionName; }

# As the nightly job does it: the APK first, what it is last.
publish() {
  cp "$APKS/$1.apk" "$OUT/feed/troupe-staging.apk"
  "$REPO/.github/scripts/android-nightly-json.sh" "$APKS/$1.apk" "$(code_of "$1")" "$(name_of "$1")" test <<<"feat: version \"$1\"" \
    >"$OUT/feed/troupe-staging.json"
  say "published $1 ($(code_of "$1"), $(name_of "$1"))"
}

downloads() { grep -c 'GET /troupe-staging.apk' "$OUT/feed.log" || true; }

flow() {
  local name=$1 next
  # What About shows: 8002 in 0.1.0-staging.8002+abc1234.
  next="$(name_of "$2" | sed -n 's/.*-staging\.\([0-9]*\)+.*/\1/p')"
  next="${next:-$(code_of "$2")}"
  say "flow $name"
  (cd "$OUT" && maestro test --test-output-dir "$OUT/maestro-$name" \
    -e APP_ID="$APP_ID" -e CONTROL=http://127.0.0.1:8190 -e FLOW="self-update" -e NEXT="$next" -e SDK="$sdk" \
    "$HERE/self-update/$name.yaml") || fail "the flow $name"
  find "$OUT/maestro-$name" -path '*/takeScreenshot/*.png' -exec cp {} "$OUT/" \; 2>/dev/null || true
}

# Waits until the version $1 runs, at most $2 seconds.
becomes() {
  local start=$SECONDS
  until [ "$(installed)" = "$1" ]; do
    [ $((SECONDS - start)) -lt "$2" ] || fail "after $2 s the phone still has $(installed), not $1"
    sleep 5
  done
  say "the phone has $1, $((SECONDS - start)) s after the last touch"
}

a=$(code_of a) b=$(code_of b) c=$(code_of c)
mkdir -p "$OUT/feed"
python3 -I -m http.server 8191 --bind 127.0.0.1 --directory "$OUT/feed" 2>"$OUT/feed.log" &
feed_pid=$!

start_fixture
ready_device
sdk=$(adb shell getprop ro.build.version.sdk | tr -d '\r')
say "Android $(adb shell getprop ro.build.version.release | tr -d '\r'), API $sdk, $(adb shell getprop ro.build.fingerprint | tr -d '\r')"
# The emulator starts on mobile data at times, where the app looks for nothing.
adb shell svc data disable
adb shell svc wifi enable
for _ in $(seq 1 60); do
  adb shell dumpsys connectivity | grep -qE 'ni\{WIFI CONNECTED|type: WIFI.*CONNECTED/CONNECTED' && break
  sleep 2
done
# The emulator's Wi-Fi says "connected" and carries nothing at times. Then it has to begin again.
reaches_host() {
  local answer
  answer="$(timeout 10 adb shell "printf 'GET / HTTP/1.0\r\n\r\n' | nc -w 3 10.0.2.2 8191" </dev/null 2>/dev/null || true)"
  [[ "$answer" == HTTP/* ]]
}
for try in $(seq 1 24); do
  reaches_host && break
  [ "$try" -lt 24 ] || fail "the Wi-Fi of the emulator carries nothing, so nothing was tested"
  if [ $((try % 6)) -eq 0 ]; then
    say "the Wi-Fi carries nothing, off and on again"
    adb shell svc wifi disable
    sleep 2
    adb shell svc wifi enable
  fi
  sleep 3
done
say "network: $(adb shell dumpsys connectivity | grep -oE 'Active default network: [0-9a-z]+|ni\{[A-Z]+ [A-Z]+' | sort -u | tr -d '\r' | paste -sd ' ')"
adb install -r -g "$APKS/a.apk"
clear_system_error_dialogs
adb shell appops set "$APP_ID" REQUEST_INSTALL_PACKAGES default
say "installed by hand: $(installed)"
publish b

flow first b
adb shell input keyevent KEYCODE_HOME
# The flow stopped the app by force, and the app plans its look again as it is left.
sleep 5
adb shell cmd jobscheduler run -f "$APP_ID" 7301
sleep 30
[ "$(installed)" = "$a" ] || fail "the version changed without permission"
[ "$(downloads)" = 0 ] || fail "it downloaded a file it may not install"
say "without permission: still $a, and nothing was downloaded"

adb shell appops set "$APP_ID" REQUEST_INSTALL_PACKAGES allow
say "allowed, as Android's own switch does"
flow ready b
adb shell input keyevent KEYCODE_HOME
say "left the app; nothing touches the phone from here on"
adb shell dumpsys jobscheduler "$APP_ID" >"$OUT/jobs-waiting.txt" || true

if [ "$sdk" -ge 31 ]; then
  becomes "$b" 900
else
  sleep 420
  adb shell cmd jobscheduler run -f "$APP_ID" 7301
  sleep 30
  [ "$(installed)" = "$a" ] || fail "this Android has to ask first"
  say "this Android asks about every update: still $a"
  flow by-hand b
  becomes "$b" 120
fi
sleep 10
adb shell dumpsys jobscheduler "$APP_ID" >"$OUT/jobs-after.txt" || true
grep -q "/7301" "$OUT/jobs-after.txt" || fail "the next look is not planned"
if adb root >/dev/null 2>&1; then
  adb wait-for-device
  sleep 3
  left="$(adb shell ls "/data/data/$APP_ID/cache/update" 2>/dev/null | tr -d '\r' || true)"
  say "downloads left on the phone: ${left:-none}"
  [ -z "$left" ] || fail "a download stayed"
fi
flow after b

if [ "$sdk" -ge 31 ]; then
  publish c
  flow by-hand c
  becomes "$c" 120
fi
say "PASSED"
