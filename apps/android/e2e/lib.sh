# What the scripts that run the app on an emulator share. Source it after HERE, OUT and APP_ID are set.

# The crash and "isn't responding" dialogs on screen. Their window titles name the process
# (AOSP AppErrorDialog.java, AppNotRespondingDialog.java).
error_dialogs() {
  adb shell dumpsys window windows | tr -d '\r' | grep -oE 'Application (Error|Not Responding): [^ }]+' | sort -u || true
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

# Starts the computer the app is paired with, as `fixture_pid`.
start_fixture() {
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
}

ready_device() {
  adb wait-for-device
  # A slow emulator can raise "isn't responding" dialogs for system apps (the launcher) that
  # cover the app under test. Hide new ones (Settings.Global.HIDE_ERROR_DIALOGS), unlock, and
  # close one that came up before that.
  adb shell settings put global hide_error_dialogs 1 || true
  adb shell input keyevent 82 || true
}
