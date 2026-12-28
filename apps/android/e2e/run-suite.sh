#!/usr/bin/env bash
# Runs the Android E2E flows against the server fixture on a booted emulator.
#
#   apps/android/e2e/run-suite.sh [flow ...]
#
# Needs: adb with one device, maestro on PATH, bun, TROUPE_SERVER_BIN, APK (the staging APK).
# With no arguments it runs every flow in flows/*.yaml but the picture tour (tour-*), lanes in plan
# order (the files in flows/common are subflows). Writes everything under E2E_OUT (default android-e2e-out):
#   <flow>/*.png          the flow's screenshots (takeScreenshot)
#   <flow>/logcat.txt     adb logcat -s TroupeConn during the flow
#   <flow>/maestro/       Maestro's own output (commands, failure screenshot, hierarchy)
#   server.log            troupe-server output for the whole run
#   marks.jsonl           timestamps the flows record through the fixture
#   perf.jsonl            frame stats the flows record through the fixture (POST /gfx)
#   results.tsv, suite-seconds.txt, summary.md
# CI splits the flows across emulator jobs (shards.txt, shards.py) and passes each job its list.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
OUT="$(mkdir -p "${E2E_OUT:-android-e2e-out}" && cd "${E2E_OUT:-android-e2e-out}" && pwd)"
export E2E_OUT="$OUT"
export APP_ID="${APP_ID:-dev.usetroupe.android.staging}"
CONTROL_PORT="${E2E_CONTROL_PORT:-8190}"
CONTROL="http://127.0.0.1:$CONTROL_PORT"
: "${APK:?APK must point at the staging APK}"

flows=("$@")
if [ ${#flows[@]} -eq 0 ] || [ -z "${flows[*]// /}" ]; then
  # The plan's lane order first (the shell flow right after pairing), then any other flow in
  # name order.
  flows=(pair shell host-select chat-open send stop permission switch-project resume reconnect cleartext-off)
  for file in "$HERE"/flows/*.yaml; do
    name="$(basename "$file" .yaml)"
    [[ "$name" == tour-* ]] && continue # by name only, see shards.py
    [[ " ${flows[*]} " == *" $name "* ]] || flows+=("$name")
  done
else
  python3 -I "$HERE/shards.py" plan "${flows[@]}" >/dev/null || exit 1
fi

# The crash and "isn't responding" dialogs on screen. Their window titles name the process
# (AOSP AppErrorDialog.java, AppNotRespondingDialog.java).
error_dialogs() {
  adb shell dumpsys window windows | tr -d '\r' | grep -oE 'Application (Error|Not Responding): [^ }]+' | sort -u
}

# Closes the error dialogs of system apps. CLOSE_SYSTEM_DIALOGS also ends each hung app, as "Close app"
# does (AppNotRespondingDialog.closeDialog), and the launcher starts again by itself. It reaches every
# open dialog, so one of the app under test keeps them all: that fault has to fail the flows.
clear_system_error_dialogs() {
  local open
  for _ in $(seq 1 10); do
    open="$(error_dialogs)"
    [ -n "$open" ] || { echo "No error dialog on screen"; return 0; }
    if grep -qF ": $APP_ID" <<<"$open"; then
      echo "::warning::Left open, the app under test has an error dialog: ${open//$'\n'/; }"
      return 0
    fi
    echo "Closing ${open//$'\n'/; }"
    adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS || true
    sleep 2
  done
  echo "::warning::System error dialogs would not close: ${open//$'\n'/; }"
}

echo "::group::Start the server fixture"
rm -f "$OUT/fixture-ready"
bun "$HERE/server-fixture.ts" >"$OUT/fixture.log" 2>&1 &
fixture_pid=$!
for _ in $(seq 1 180); do
  [ -f "$OUT/fixture-ready" ] && break
  if ! kill -0 "$fixture_pid" 2>/dev/null; then
    echo "::error::The server fixture exited"; cat "$OUT/fixture.log"; exit 1
  fi
  sleep 1
done
[ -f "$OUT/fixture-ready" ] || { echo "::error::The server fixture was not ready in 180 s"; cat "$OUT/fixture.log"; exit 1; }
cat "$OUT/fixture.log"
echo "::endgroup::"

echo "::group::Install the app"
adb wait-for-device
# A slow emulator can raise "isn't responding" dialogs for system apps (the launcher) that
# cover the app under test. Hide new ones (Settings.Global.HIDE_ERROR_DIALOGS), unlock, and
# close one that came up before that.
adb shell settings put global hide_error_dialogs 1 || true
adb shell input keyevent 82 || true
adb install -r -g "$APK"
clear_system_error_dialogs
echo "::endgroup::"

printf 'flow\tresult\tseconds\n' >"$OUT/results.tsv"
suite_start=$(date +%s)
failed=0
for flow in "${flows[@]}"; do
  file="$HERE/flows/$flow.yaml"
  dir="$OUT/$flow"
  mkdir -p "$dir"
  if [ ! -f "$file" ]; then
    echo "::error::No flow $flow"; printf '%s\tMISSING\t0\n' "$flow" >>"$OUT/results.tsv"; failed=1; continue
  fi
  echo "::group::Flow $flow"
  adb logcat -c || true
  adb logcat -v time -s TroupeConn:V >"$dir/logcat.txt" 2>&1 &
  logcat_pid=$!
  start=$(date +%s)
  # Older Maestro writes takeScreenshot files into the working directory.
  (cd "$dir" && maestro test \
    --format junit --output "$dir/report.xml" \
    --test-output-dir "$dir/maestro" \
    -e APP_ID="$APP_ID" -e CONTROL="$CONTROL" -e FLOW="$flow" \
    "$file")
  status=$?
  seconds=$(( $(date +%s) - start ))
  # Newer Maestro writes takeScreenshot files under the test output directory instead.
  find "$dir/maestro" -path '*/takeScreenshot/*.png' -exec cp {} "$dir/" \; 2>/dev/null || true
  kill "$logcat_pid" 2>/dev/null || true
  wait "$logcat_pid" 2>/dev/null || true
  # A flow may forbid log lines: flows/<flow>.logcheck holds one extended regex per line.
  if [ $status -eq 0 ] && [ -f "$HERE/flows/$flow.logcheck" ]; then
    while IFS= read -r pattern; do
      [ -z "$pattern" ] && continue
      if grep -Eq "$pattern" "$dir/logcat.txt"; then
        echo "::error::$flow: logcat matched the forbidden pattern '$pattern'"
        grep -E "$pattern" "$dir/logcat.txt" | head -n 5
        status=1
      fi
    done <"$HERE/flows/$flow.logcheck"
  fi
  result=PASS
  [ $status -eq 0 ] || { result=FAIL; failed=1; }
  printf '%s\t%s\t%s\n' "$flow" "$result" "$seconds" >>"$OUT/results.tsv"
  echo "$flow: $result in ${seconds}s"
  echo "::endgroup::"
done
suite_seconds=$(( $(date +%s) - suite_start ))
echo "$suite_seconds" >"$OUT/suite-seconds.txt"

kill "$fixture_pid" 2>/dev/null || true
wait "$fixture_pid" 2>/dev/null || true

python3 -I "$HERE/summarize.py" "$OUT" "$suite_seconds" >"$OUT/summary.md"
cat "$OUT/summary.md"
exit $failed
