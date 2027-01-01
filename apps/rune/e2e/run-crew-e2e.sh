#!/usr/bin/env bash
# Starts the isolated troupe-server fixture and the real Rune desktop app,
# then drives the Crew journey through RUNE_DRIVE_SOCK. After it, a second
# server and app start clean and drive Crew's first run, and a third pair
# drives a teammate that goes on until it is done and learns skills. A fourth
# pair drives one that sends mails and money, where a wrong address is seen
# before it goes out. A fifth pair, with a stand-in for the messenger, drives a
# person who writes with the crew from the phone. A sixth drives a teammate that
# makes files, a seventh a group with routines of its own, a reply in it and who answers
# what names nobody, and an eighth the projects that the crew knows. A failure in any
# fails the script. The caller normally runs this under xvfb-run. Usage:
#   apps/rune/e2e/run-crew-e2e.sh <troupe-server-bin> <troupe-rune-bin> <out-dir>
# E2E_JOURNEY=crew, first-run, until-done, check, phone, made, group or projects drives only
# that one,
# and E2E_JOURNEY=until-done,check those two.
set -uo pipefail

SERVER_BIN=${1:?troupe-server binary path required}
APP_BIN=$(realpath "${2:?troupe-rune binary path required}")
OUT=$(realpath -m "${3:?artifact output directory required}")
REPO_ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
PORT=${E2E_PORT:-8288}
JOURNEY=${E2E_JOURNEY:-all}
for name in ${JOURNEY//,/ }; do
  case "$name" in
    all | crew | first-run | until-done | check | phone | made | group | projects) ;;
    *)
      echo "unknown E2E_JOURNEY: $name" >&2
      exit 2
      ;;
  esac
done
TOKEN=rune-crew-e2e-token

mkdir -p "$OUT"
export TROUPE_SERVER_BIN=$(realpath "$SERVER_BIN")

# The app attaches to the isolated server over loopback. Its own throwaway
# data dir holds only the device key and window state. Lavapipe gives wgpu a
# deterministic software Vulkan device under Xvfb. RUNE_CPU_FIRST=off keeps the
# window on the GPU path: the CPU-first path never presents a frame there.
if [[ -z "${VK_ICD_FILENAMES:-}" ]]; then
  icd=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json 2>/dev/null | head -1 || true)
  [[ -n "$icd" ]] && export VK_ICD_FILENAMES="$icd"
fi

fixture_pid=
app_pid=
messenger_pid=
bus_pid=
portal_pid=
app_env=()
status=1

# Ends one process of ours: a term, a second to finish, then a kill.
stop() {
  local pid=$1
  [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null || return 0
  kill "$pid" 2>/dev/null || true
  for _ in $(seq 1 20); do
    kill -0 "$pid" 2>/dev/null || return 0
    sleep 0.25
  done
  kill -9 "$pid" 2>/dev/null || true
}

stop_app() {
  stop "$app_pid"
  app_pid=
}

stop_all() {
  stop_app
  stop "$fixture_pid"
  fixture_pid=
  stop "$messenger_pid"
  messenger_pid=
  stop "$portal_pid"
  portal_pid=
  stop "$bus_pid"
  bus_pid=
}

keep_logs() {
  mkdir -p "$OUT/app-logs"
  if [[ -d "$OUT/app-data/logs" ]]; then cp -a "$OUT/app-data/logs/." "$OUT/app-logs/" 2>/dev/null || true; fi
  local name
  for name in first-run until-done check phone made group projects; do
    if [[ -d "$OUT/$name/app-data/logs" ]]; then
      mkdir -p "$OUT/app-logs/$name"
      cp -a "$OUT/$name/app-data/logs/." "$OUT/app-logs/$name/" 2>/dev/null || true
    fi
    if [[ -f "$OUT/$name/server/server.log" ]]; then
      cp "$OUT/$name/server/server.log" "$OUT/$name-server.log" 2>/dev/null || true
    fi
    if [[ -f "$OUT/$name-summary.md" ]]; then
      cat "$OUT/$name-summary.md" >>"$OUT/summary.md" || true
    fi
  done
}

cleanup() {
  trap - EXIT INT TERM
  stop_all
  keep_logs
  exit "$status"
}
trap cleanup EXIT INT TERM

# start_fixture <dir> <port> <log> <first-run 0|1>
start_fixture() {
  local dir=$1 port=$2 fixture_log=$3 first_run=$4
  mkdir -p "$dir"
  rm -f "$dir/fixture-ready"
  E2E_OUT="$dir" E2E_PORT="$port" E2E_FIRST_RUN="$first_run" \
    bun "$REPO_ROOT/apps/rune/e2e/server-fixture.ts" >"$fixture_log" 2>&1 &
  fixture_pid=$!
  for _ in $(seq 1 240); do
    [[ -f "$dir/fixture-ready" ]] && return 0
    if ! kill -0 "$fixture_pid" 2>/dev/null; then
      echo "server fixture exited before it was ready" >&2
      cat "$fixture_log" >&2 || true
      return 1
    fi
    sleep 0.25
  done
  echo "server fixture did not become ready" >&2
  cat "$fixture_log" >&2 || true
  return 1
}

# start_app <data-dir> <port> <socket> <log>
# Its environment stays in app_env, for a drive that restarts the app itself.
start_app() {
  local data=$1 port=$2 sock=$3 app_log=$4
  mkdir -p "$data"
  rm -f "$sock"
  app_env=(
    TROUPE_SERVER_URL="http://127.0.0.1:${port}"
    TROUPE_SERVER_TOKEN="$TOKEN"
    TROUPE_RUNE_DATA_DIR="$data"
    RUNE_DRIVE_SOCK="$sock"
    RUNE_CPU_FIRST=off
    RUST_LOG=info
  )
  env "${app_env[@]}" "$APP_BIN" >>"$app_log" 2>&1 &
  app_pid=$!
}

# The main journey, on a host that finished onboarding.
drive_crew() {
  start_fixture "$OUT/server" "$PORT" "$OUT/fixture.log" 0 || return 1
  start_app "$OUT/app-data" "$PORT" "$OUT/driver.sock" "$OUT/app-stdout.log"
  local restarted_log="$OUT/app-stdout-restarted.log"
  rm -f "$restarted_log"
  # The drive's last step restarts the app, and the drive ends that one itself.
  env "${app_env[@]}" E2E_APP_BIN="$APP_BIN" E2E_APP_PID="$app_pid" E2E_PORT="$PORT" \
    node "$REPO_ROOT/apps/rune/e2e/drive-crew.mjs" "$OUT/driver.sock" "$OUT"
  local drove=$?
  if [[ $drove -ne 0 && ! -f "$restarted_log" ]] && ! kill -0 "$app_pid" 2>/dev/null; then
    echo "troupe-rune exited during the drive" >&2
  fi
  return "$drove"
}

# Crew's first run, on a server, app and data folder of its own, then once more
# after an app restart.
drive_first_run() {
  local dir="$OUT/first-run" port=$((PORT + 1))
  local app_log="$OUT/first-run-app-stdout.log"
  local drive="$REPO_ROOT/apps/rune/e2e/drive-crew-first-run.mjs"
  rm -f "$OUT/first-run-summary.md"
  start_fixture "$dir/server" "$port" "$OUT/first-run-fixture.log" 1 || return 1
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$app_log"
  node "$drive" "$dir/driver.sock" "$OUT" || return 1
  stop_app
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$app_log"
  node "$drive" "$dir/driver.sock" "$OUT" --restarted
}

# A teammate that goes on with a job until it is done, and what it learns. Two
# AIs are there, so that a teammate can get the other one.
drive_until_done() {
  local dir="$OUT/until-done" port=$((PORT + 2))
  rm -f "$OUT/until-done-summary.md"
  export E2E_SECOND_AGENT=1
  start_fixture "$dir/server" "$port" "$OUT/until-done-fixture.log" 0 || return 1
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$OUT/until-done-app-stdout.log"
  # The drive restarts the app in the middle, and ends that one itself.
  env "${app_env[@]}" E2E_APP_BIN="$APP_BIN" E2E_APP_PID="$app_pid" \
    node "$REPO_ROOT/apps/rune/e2e/drive-crew-until-done.mjs" "$dir/driver.sock" "$OUT"
}

# A teammate with a mail app and a bank app: what goes to a wrong address, or to
# another account, is seen before it goes out. Two AIs are there, one that asks
# for a tool as Claude does and one that asks as Codex does.
drive_check() {
  local dir="$OUT/check" port=$((PORT + 3))
  rm -f "$OUT/check-summary.md"
  export E2E_SECOND_AGENT=1
  start_fixture "$dir/server" "$port" "$OUT/check-fixture.log" 0 || return 1
  # What the apps really send ends up in this folder.
  mkdir -p "$dir/sent"
  E2E_PORT="$port" bun "$REPO_ROOT/apps/rune/e2e/check-apps.ts" "$dir/sent" || return 1
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$OUT/check-app-stdout.log"
  env "${app_env[@]}" E2E_APP_PID="$app_pid" E2E_SENT="$dir/sent" \
    node "$REPO_ROOT/apps/rune/e2e/drive-crew-check.mjs" "$dir/driver.sock" "$OUT"
}

# A person who writes with the crew from the messenger on the phone. The server
# asks the stand-in, never the real messenger: only a debug build reads the
# variable, and only an address on this computer is taken. Two AIs, as in check.
drive_phone() {
  local dir="$OUT/phone" port=$((PORT + 4)) messenger_port=$((PORT + 104))
  rm -f "$OUT/phone-summary.md" "$dir/messenger-ready"
  mkdir -p "$dir/sent"
  FAKE_MESSENGER_PORT="$messenger_port" \
    bun "$REPO_ROOT/apps/rune/e2e/fake-messenger.ts" "$dir/messenger-ready" >"$OUT/phone-messenger.log" 2>&1 &
  messenger_pid=$!
  for _ in $(seq 1 60); do
    [[ -f "$dir/messenger-ready" ]] && break
    sleep 0.25
  done
  if [[ ! -f "$dir/messenger-ready" ]]; then
    echo "the stand-in for the messenger did not become ready" >&2
    cat "$OUT/phone-messenger.log" >&2 || true
    return 1
  fi
  export E2E_SECOND_AGENT=1
  export TROUPE_TELEGRAM_STAND_IN="http://127.0.0.1:${messenger_port}"
  start_fixture "$dir/server" "$port" "$OUT/phone-fixture.log" 0 || return 1
  E2E_PORT="$port" bun "$REPO_ROOT/apps/rune/e2e/check-apps.ts" "$dir/sent" || return 1
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$OUT/phone-app-stdout.log"
  env "${app_env[@]}" E2E_APP_PID="$app_pid" E2E_SENT="$dir/sent" \
    E2E_SERVER_DIR="$dir/server" E2E_FIXTURE_PID="$fixture_pid" E2E_MESSENGER_PORT="$messenger_port" \
    node "$REPO_ROOT/apps/rune/e2e/drive-crew-phone.mjs" "$dir/driver.sock" "$OUT"
}

# The session bus of the journey made, with nobody on it but the stand-in for the
# window that asks where to keep a file. Its address stays in bus_address.
start_portal() {
  local dir=$1 portal_log=$2
  printf '%s\n' '<busconfig>' '<type>session</type>' "<listen>unix:path=$dir/bus</listen>" \
    '<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>' \
    '</busconfig>' >"$dir/bus.conf"
  bus_address="unix:path=$dir/bus"
  dbus-daemon --config-file="$dir/bus.conf" --nofork --nopidfile >"$portal_log" 2>&1 &
  bus_pid=$!
  for _ in $(seq 1 40); do
    [[ -S "$dir/bus" ]] && break
    sleep 0.25
  done
  DBUS_SESSION_BUS_ADDRESS="$bus_address" /usr/bin/python3 "$REPO_ROOT/apps/rune/e2e/fake-portal.py" \
    "$dir/saved" "$dir/portal-ready" >>"$portal_log" 2>&1 &
  portal_pid=$!
  for _ in $(seq 1 60); do
    [[ -f "$dir/portal-ready" ]] && return 0
    sleep 0.25
  done
  echo "the stand-in for the save window did not become ready" >&2
  cat "$portal_log" >&2 || true
  return 1
}

# names_to <port>: every question for a name below made.internal goes there, so that it can be counted.
# Only on GitHub's runner, whose own settings this changes.
names_to() {
  [[ "${GITHUB_ACTIONS:-}" == true ]] || return 0
  sudo mkdir -p /etc/systemd/resolved.conf.d &&
    printf '[Resolve]\nDNS=127.0.0.1:%s\nDomains=~made.internal\n' "$1" |
    sudo tee /etc/systemd/resolved.conf.d/crew-made.conf >/dev/null &&
    sudo systemctl restart systemd-resolved || echo "names below made.internal are not counted"
}

# A teammate that makes files. What leaves the app is caught here: a post by the
# app Posts, a copy by a stand-in for the window that asks where to keep it, and an
# address by a stand-in for xdg-open. The drive opens that in the real browsers.
drive_made() {
  local dir="$OUT/made" port=$((PORT + 5)) counter_port=$((PORT + 105)) bus_address=
  rm -rf "$OUT/made" "$OUT/made-summary.md"
  mkdir -p "$dir/sent" "$dir/saved" "$dir/bin"
  printf '#!/bin/sh\nprintf "%%s\\n" "$1" >>"%s"\n' "$dir/opened" >"$dir/bin/xdg-open"
  chmod +x "$dir/bin/xdg-open"
  start_portal "$dir" "$OUT/made-portal.log" || return 1
  export E2E_SECOND_AGENT=1 E2E_PAGES="$dir/pages"
  names_to "$((counter_port + 6))"
  # Browsers may not call their own computer as 127.0.0.1.
  E2E_CALLED="$(hostname -I 2>/dev/null | tr ' ' '\n' | grep -m1 -E '^[0-9.]+$' || echo 127.0.0.1)"
  export E2E_CALLED
  start_fixture "$dir/server" "$port" "$OUT/made-fixture.log" 0 || return 1
  E2E_PORT="$port" bun "$REPO_ROOT/apps/rune/e2e/posts-app.ts" install "$dir/sent" || return 1
  local path=$PATH
  export PATH="$dir/bin:$PATH" DBUS_SESSION_BUS_ADDRESS="$bus_address"
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$OUT/made-app-stdout.log"
  # The drive's last step restarts the app, and the drive ends that one itself.
  env "${app_env[@]}" E2E_APP_BIN="$APP_BIN" E2E_APP_PID="$app_pid" E2E_MADE="$dir" \
    E2E_SERVER_DIR="$dir/server" E2E_COUNTER_PORT="$counter_port" \
    node "$REPO_ROOT/apps/rune/e2e/drive-crew-made.mjs" "$dir/driver.sock" "$OUT"
  local drove=$?
  export PATH="$path"
  unset DBUS_SESSION_BUS_ADDRESS
  return "$drove"
}

# A group that has routines of its own, a reply to one message in it, and who answers
# a message that names nobody. Each prompt that a teammate's AI gets is noted in
# asked.jsonl.
drive_group() {
  local dir="$OUT/group" port=$((PORT + 6))
  rm -f "$OUT/group-summary.md" "$dir/asked.jsonl"
  mkdir -p "$dir"
  export E2E_ASKED_LOG="$dir/asked.jsonl"
  start_fixture "$dir/server" "$port" "$OUT/group-fixture.log" 0 || return 1
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$OUT/group-app-stdout.log"
  # The drive restarts the app and the server, and ends that app itself.
  env "${app_env[@]}" E2E_APP_BIN="$APP_BIN" E2E_APP_PID="$app_pid" \
    E2E_SERVER_DIR="$dir/server" E2E_FIXTURE_PID="$fixture_pid" \
    node "$REPO_ROOT/apps/rune/e2e/drive-crew-group.mjs" "$dir/driver.sock" "$OUT"
}

# Two projects of Code with chats in them, of which the crew may know one. What a
# teammate's AI is given is in asked.jsonl, as for the group.
drive_projects() {
  local dir="$OUT/projects" port=$((PORT + 7)) chats
  rm -rf "$dir" "$OUT/projects-summary.md"
  mkdir -p "$dir"
  export E2E_ASKED_LOG="$dir/asked.jsonl"
  start_fixture "$dir/server" "$port" "$OUT/projects-fixture.log" 0 || return 1
  chats=$(E2E_PORT="$port" bun "$REPO_ROOT/apps/rune/e2e/project-chats.ts" "$dir/person") || return 1
  start_app "$dir/app-data" "$port" "$dir/driver.sock" "$OUT/projects-app-stdout.log"
  env "${app_env[@]}" E2E_APP_BIN="$APP_BIN" E2E_APP_PID="$app_pid" E2E_CHATS="$chats" \
    E2E_SERVER_DIR="$dir/server" E2E_FIXTURE_PID="$fixture_pid" \
    node "$REPO_ROOT/apps/rune/e2e/drive-crew-projects.mjs" "$dir/driver.sock" "$OUT"
}

# journey <name> <function>: drives it on a clean start, unless another one was asked for.
failed=0
journey() {
  local name=$1 drive=$2
  if [[ "$JOURNEY" != all && ",$JOURNEY," != *",$name,"* ]]; then return 0; fi
  "$drive"
  local drove=$?
  stop_all
  echo "journey $name: $drove"
  if [[ $drove -ne 0 ]]; then failed=1; fi
}

journey crew drive_crew
journey first-run drive_first_run
journey until-done drive_until_done
journey check drive_check
journey phone drive_phone
journey made drive_made
journey group drive_group
journey projects drive_projects
status=$failed
