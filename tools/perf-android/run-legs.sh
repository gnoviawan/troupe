#!/usr/bin/env bash
# Drives the perf gate's four legs on the one emulator the job boots: base, head, base, head.
#
# A leg installs one commit's app APK (the `benchmarkStaging` build of that commit), runs the
# `Partial` journeys on it, and pulls the benchmark JSON. The harness APK comes from the head and is
# installed once, so both sides are driven by identical test code; only the app under test changes,
# which is the thing being measured. Installing a fresh app per leg also means the per-leg compile
# step in `CompilationMode.Partial(Require)` starts from the same state every time.
#
# Inputs: BASE_APK HEAD_APK TEST_APK LEGS_DIR BASE_SHA HEAD_SHA
# Optional: APP_ID WARMUP LEG_TIMEOUT TRACES_DIR (where slideOpenLongChat's Perfetto traces go)
#
# Log lines are "== leg N of 4: A|B (base|head <sha>) ==" so the ABAB ordering is readable.
set -euo pipefail

: "${BASE_APK:?BASE_APK is not set}"
: "${HEAD_APK:?HEAD_APK is not set}"
: "${TEST_APK:?TEST_APK is not set}"
: "${LEGS_DIR:?LEGS_DIR is not set}"
BASE_SHA=${BASE_SHA:-unknown}
HEAD_SHA=${HEAD_SHA:-unknown}
APP_ID=${APP_ID:-dev.usetroupe.android.staging}
WARMUP=${WARMUP:-1}
LEG_TIMEOUT=${LEG_TIMEOUT:-30m}

# The four gated-plan journeys, then the two screen slides (informational). `Partial` is the shipped configuration: the
# APK carries the committed baseline profile, so a profile that no longer matches the code shows up
# here as a regression rather than going unnoticed.
STARTUP=dev.usetroupe.android.macrobenchmark.StartupBenchmark
CHAT=dev.usetroupe.android.macrobenchmark.ChatBenchmark
CLASSES="$STARTUP#coldStartPartial,$CHAT#openLongChatPartial,$CHAT#scrollLongChatPartial,$CHAT#loadOlderPagesPartial,$CHAT#slideOpenLongChatPartial,$CHAT#slideBackFromLongChatPartial"

mkdir -p "$LEGS_DIR"

command -v adb >/dev/null || {
  echo "::error::adb is not on PATH"
  exit 1
}
adb start-server >/dev/null
echo "== adb devices =="
adb devices
echo "boot_completed=$(adb shell getprop sys.boot_completed | tr -d '\r')"

app_sha() { sha256sum "$1" | cut -d' ' -f1; }
size_of() { stat -c%s "$1"; }

echo "App under test: base $BASE_SHA ($(size_of "$BASE_APK") bytes, $(app_sha "$BASE_APK"))"
echo "App under test: head $HEAD_SHA ($(size_of "$HEAD_APK") bytes, $(app_sha "$HEAD_APK"))"
echo "Harness APK: $(size_of "$TEST_APK") bytes, $(app_sha "$TEST_APK")"

# One JSON per leg and one trace per iteration, written into the harness's own external media dir.
# Clear the old ones first rather than trusting a timestamp.
clear_results() {
  adb shell "find /sdcard/Android \( -name '*benchmarkData.json' -o -name '*.perfetto-trace' \) -exec rm -f {} \; 2>/dev/null" || true
}

# The slide's frames are few, so a percentile that moves needs its trace to explain it. Only a
# diagnostic: a trace that does not pull never fails the leg.
pull_traces() {
  local leg=$1 trace
  [ -n "${TRACES_DIR:-}" ] || return 0
  mkdir -p "$TRACES_DIR"
  for trace in $(adb shell "find /sdcard/Android -name '*slideOpenLongChat*.perfetto-trace' 2>/dev/null" | tr -d '\r'); do
    adb pull "$trace" "$TRACES_DIR/$leg-$(basename "$trace")" >/dev/null || echo "::warning::Leg $leg: could not pull $trace"
  done
  echo "Leg $leg: $(find "$TRACES_DIR" -name "$leg-*" | wc -l) traces pulled"
}

clear_results

# Install the harness first, then resolve its instrumentation: the component only exists once the
# APK is on the device.
if ! adb install -r -t "$TEST_APK"; then
  echo "::error::The harness APK did not install: $TEST_APK"
  exit 1
fi
component=$(adb shell pm list instrumentation | tr -d '\r' | sed -n 's/^instrumentation:\([^ ]*\).*/\1/p' | grep -i macrobenchmark | head -n 1 || true)
if [ -z "$component" ]; then
  echo "::error::The harness APK installed but registered no macrobenchmark instrumentation."
  adb shell pm list instrumentation || true
  adb shell pm list packages | grep -i troupe || true
  exit 1
fi
echo "Harness: $component"
# The benchmark writes its JSON and traces to the harness's media dir. Do not pass
# `additionalTestOutputDir`: pointing it at that dir through `/sdcard` makes the library `mv` each
# trace onto itself, and the move fails the test.
OUTPUT_DIR="/sdcard/Android/media/${component%%/*}"

# Settle the device before anything is measured. A freshly booted emulator spends its first
# minutes on background dexopt and system jobs: the first measured leg's cold starts ran 30 to 60
# percent slower than every later leg's. Run the pending dexopt now, then one full discarded leg
# of the same journeys on the base APK, so A1 starts from the state every later leg sees.
loadavg() { adb shell cat /proc/loadavg | tr -d '\r' | cut -d' ' -f1-3; }

if [ "$WARMUP" = "1" ]; then
  echo "== settle: load $(loadavg) =="
  if timeout 20m adb shell cmd package bg-dexopt-job >/dev/null 2>&1; then
    echo "Background dexopt done. Load $(loadavg)."
  else
    echo "::warning::cmd package bg-dexopt-job did not finish; continuing."
  fi

  echo "== warm-up: one discarded leg on the base APK =="
  adb uninstall "$APP_ID" >/dev/null 2>&1 || true
  adb install -r -t "$BASE_APK" >/dev/null
  clear_results
  set +e
  timeout --signal=INT "$LEG_TIMEOUT" adb shell am instrument -w \
    -e class "$CLASSES" \
    -e androidx.benchmark.suppressErrors EMULATOR \
    -e androidx.benchmark.enabledRules Macrobenchmark \
    "$component" > "$LEGS_DIR/warmup.log" 2>&1
  set -e
  echo "Warm-up: $(grep -E '^(OK|FAILURES)' "$LEGS_DIR/warmup.log" | tail -n 1 | tr -d '\r'). Discarded."
  clear_results
  adb uninstall "$APP_ID" >/dev/null 2>&1 || true
  echo "Warm-up done. Load $(loadavg)."
fi

# The journeys save a window hierarchy and a screenshot to the harness's media dir when a step
# fails. Pull that dir next to the leg log, so the perf-results artifact carries it.
fail_leg() {
  local leg=$1 apk=$2
  echo "::error::Leg $leg failed on $apk"
  adb logcat -d -t 4000 > "$LEGS_DIR/$leg-logcat.txt" 2>&1 || true
  tail -n 120 "$LEGS_DIR/$leg-logcat.txt" || true
  adb pull "$OUTPUT_DIR" "$LEGS_DIR/$leg-device" >/dev/null 2>&1 || true
}

run_leg() {
  local leg=$1 apk=$2 sha=$3 side=$4
  local log="$LEGS_DIR/$leg.log"
  local kind="head"
  [ "$side" = "A" ] && kind="base"
  echo "== leg $leg of 4: $side ($kind ${sha:0:7}), load $(loadavg) =="

  adb uninstall "$APP_ID" >/dev/null 2>&1 || true
  if ! adb install -r -t "$apk" >/dev/null; then
    echo "::error::Leg $leg could not install $apk"
    fail_leg "$leg" "$apk"
    exit 1
  fi
  clear_results

  set +e
  timeout --signal=INT "$LEG_TIMEOUT" adb shell am instrument -w \
    -e class "$CLASSES" \
    -e androidx.benchmark.suppressErrors EMULATOR \
    -e androidx.benchmark.enabledRules Macrobenchmark \
    -e androidx.benchmark.targetPackageName "$APP_ID" \
    "$component" > "$log" 2>&1
  local status=$?
  set -e

  if ! grep -qE '^OK \(' "$log"; then
    tail -n 60 "$log"
    fail_leg "$leg" "$apk"
    echo "::error::Leg $leg did not finish with OK (exit $status)"
    exit 1
  fi
  if [ "$status" -ne 0 ]; then
    echo "::error::Leg $leg exited $status although the runner reported OK"
    exit 1
  fi
  echo "Leg $leg: $(grep -E '^OK \(' "$log" | tail -n 1 | tr -d '\r')"

  local remote
  remote=$(adb shell "find /sdcard/Android -name '*benchmarkData.json' 2>/dev/null | head -n 1" | tr -d '\r')
  if [ -z "$remote" ]; then
    tail -n 60 "$log"
    fail_leg "$leg" "$apk"
    echo "::error::Leg $leg wrote no benchmarkData.json"
    exit 1
  fi
  adb pull "$remote" "$LEGS_DIR/$leg.json" >/dev/null
  adb shell rm -f "$remote" || true
  echo "Leg $leg: pulled $(basename "$remote") as $leg.json"
  pull_traces "$leg"
  printf '%s\t%s\t%s\t%s\n' "$leg" "$side" "$sha" "$(app_sha "$apk")" >> "$LEGS_DIR/legs.tsv"
}

printf 'leg\tside\tsha\tapk_sha256\n' > "$LEGS_DIR/legs.tsv"

run_leg A1 "$BASE_APK" "$BASE_SHA" A
run_leg B1 "$HEAD_APK" "$HEAD_SHA" B
run_leg A2 "$BASE_APK" "$BASE_SHA" A
run_leg B2 "$HEAD_APK" "$HEAD_SHA" B

for leg in A1 B1 A2 B2; do
  if [ ! -f "$LEGS_DIR/$leg.json" ]; then
    echo "::error::Leg $leg has no result file"
    exit 1
  fi
done

{
  echo "{"
  printf '  "baseSha": "%s",\n' "$BASE_SHA"
  printf '  "headSha": "%s",\n' "$HEAD_SHA"
  printf '  "appId": "%s",\n' "$APP_ID"
  printf '  "harness": "%s",\n' "$(basename "$TEST_APK")"
  printf '  "legs": ['
  first=1
  while IFS=$'\t' read -r leg side sha apkSha; do
    [ "$first" = "1" ] || printf ', '
    first=0
    printf '{"leg": "%s", "side": "%s", "sha": "%s", "apkSha256": "%s"}' "$leg" "$side" "$sha" "$apkSha"
  done < <(tail -n +2 "$LEGS_DIR/legs.tsv")
  printf ']\n}\n'
} > "$LEGS_DIR/manifest.json"

echo "== legs =="
cat "$LEGS_DIR/legs.tsv"
echo "Gate legs done: A1 B1 A2 B2."
