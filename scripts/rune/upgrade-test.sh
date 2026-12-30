#!/usr/bin/env bash
# The 0.8.0 upgrade and switch test (S080 V1): an older classic AppImage writes seeded data,
# the candidate AppImage replaces it, and the handoff to Rune, the switch back, the crash
# fallback, the kill switch and the web client's `/` routing are each checked on that data.
# Linux x64 only; needs a display (xvfb-run on CI), curl, jq, node and bun.
#
#   scripts/rune/upgrade-test.sh --baseline-appimage <old Troupe.AppImage>
#     --baseline-server <old troupe-server> --candidate-appimage <Troupe.AppImage>
#     --candidate-archive <troupe-rune-<v>-linux-x64.tar.gz, its .sig beside it> --out <dir>
#     [--fake-archive <signed fake from upgrade-fake-archive.sh, its .sig beside it>]
#
# Step 6 needs the fake archive, built and signed beforehand by upgrade-fake-archive.sh so this
# script never holds the updater key. Without it step 6 is skipped, or fails when CI=true.
# AppImages run through FUSE when the machine has it, else with APPIMAGE_EXTRACT_AND_RUN=1
# (UPGRADE_APPIMAGE_MODE=fuse|extract forces one). Every step logs PASS, FAIL or SKIP lines;
# <out>/summary.md holds the table and <out> the logs, driver trees and screenshots.
set -uo pipefail

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)

baseline_appimage="" baseline_server="" candidate_appimage="" candidate_archive="" out="" fake_archive=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --baseline-appimage) baseline_appimage=$2; shift 2 ;;
    --baseline-server) baseline_server=$2; shift 2 ;;
    --candidate-appimage) candidate_appimage=$2; shift 2 ;;
    --candidate-archive) candidate_archive=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    --fake-archive) fake_archive=$2; shift 2 ;;
    *) sed -n '2,18p' "$0" >&2; exit 2 ;;
  esac
done
for v in baseline_appimage baseline_server candidate_appimage candidate_archive out; do
  [[ -n "${!v}" ]] || { echo "missing --${v//_/-}" >&2; exit 2; }
done
for f in "$baseline_appimage" "$baseline_server" "$candidate_appimage" "$candidate_archive" "$candidate_archive.sig"; do
  [[ -s "$f" ]] || { echo "missing file: $f" >&2; exit 2; }
done
if [[ -n "$fake_archive" ]]; then
  [[ -s "$fake_archive" && -s "$fake_archive.sig" ]] || { echo "missing fake archive or its .sig: $fake_archive" >&2; exit 2; }
fi
[[ -n "${DISPLAY:-}" ]] || { echo "no DISPLAY: run under xvfb-run" >&2; exit 2; }
# The updater key never belongs here; drop it if the caller passed it along.
unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD

mkdir -p "$out"
out=$(cd "$out" && pwd)
mkdir -p "$out/logs" "$out/shots" "$out/trees"

# --- reporting ---------------------------------------------------------------------------
STEP="" FAILED=0
declare -A RESULT=()
ORDER=()
log() { printf '[upgrade %s] %s\n' "$(date -u +%H:%M:%S)" "$*"; }
step() {
  STEP=$1
  RESULT[$1]=PASS
  ORDER+=("$1|$2")
  log "=== step $1: $2"
}
pass() { log "  PASS [$STEP] $*"; }
fail() {
  log "  FAIL [$STEP] $*"
  RESULT[$STEP]=FAIL
  FAILED=1
  echo "- step $STEP: $*" >> "$out/failures.txt"
  shot "fail-$STEP-$(date +%s)"
}
skip() {
  log "  SKIP [$STEP] $*"
  RESULT[$STEP]=SKIP
  echo "- step $STEP skipped: $*" >> "$out/skips.txt"
}
# A pass that left part of the step unchecked.
partial() {
  log "  PARTIAL [$STEP] $*"
  [[ "${RESULT[$STEP]}" == PASS ]] && RESULT[$STEP]="PASS (partial: $*)"
}

shot() { import -display "$DISPLAY" -window root "$out/shots/$1.png" 2>/dev/null || true; }

collect() {
  cp -f "$hlog" "$out/handoff.log" 2>/dev/null || true
  cp -f "$choice" "$out/ui-choice.json" 2>/dev/null || true
  [[ -d "$data/logs" ]] && cp -r "$data/logs" "$out/data-logs" 2>/dev/null
  find "$data" -maxdepth 3 -name '*.log' -not -path "$data/logs/*" -exec cp --parents {} "$out/logs/" \; 2>/dev/null
  ls -laR "$runes" > "$out/rune-dir.txt" 2>/dev/null || true
}

finish() {
  [[ -n "$work" ]] || return 0
  stop_all
  [[ -n "${http_pid:-}" ]] && kill "$http_pid" 2>/dev/null
  collect
  {
    echo "| Step | What | Result |"
    echo "|---|---|---|"
    for entry in "${ORDER[@]}"; do
      echo "| ${entry%%|*} | ${entry#*|} | ${RESULT[${entry%%|*}]} |"
    done
    [[ -s "$out/failures.txt" ]] && { echo; echo "Failures:"; cat "$out/failures.txt"; }
    [[ -s "$out/skips.txt" ]] && { echo; echo "Skipped:"; cat "$out/skips.txt"; }
    echo
    echo "Not asserted: the classic \"Rune failed to start\" toast after step 6's fallback (the"
    echo "webview's text is not readable here). It is mounted on desktop by #2854; step 6's frame"
    echo "is in shots/6-failure-toast.png."
  } > "$out/summary.md"
  cat "$out/summary.md"
  [[ -n "${GITHUB_STEP_SUMMARY:-}" ]] && cat "$out/summary.md" >> "$GITHUB_STEP_SUMMARY"
  [[ -n "$work" ]] && rm -rf "$work"
}

# --- processes ---------------------------------------------------------------------------
# Every app start runs in its own session (setsid; the session id is the started pid). Rune,
# its troupe-server (own process group) and a classic started by Switch back stay in that
# session, so the test sees and stops only what it started, never other processes by name.
SESSIONS=()
ours() { # pid comm of each process in our sessions
  ((${#SESSIONS[@]})) || return 0
  ps -eo pid=,sid=,comm= | awk -v s=" ${SESSIONS[*]} " 'index(s, " " $2 " ") { print $1, $3 }'
}
pids_of() { ours | awk -v n="$1" '$2 == n { print $1 }'; }
running() { [[ -n "$(pids_of "$1")" ]]; }
# Polls `cmd...` once a second for up to `secs`.
wait_until() {
  local secs=$1
  shift
  local end=$((SECONDS + secs))
  until "$@"; do
    ((SECONDS >= end)) && return 1
    sleep 1
  done
}
not() { ! "$@"; }
all_gone() { not running troupe-rune && not running troupe && not running troupe-server; }

# Quits everything this test started: Rune first (its server stops with it), then classic,
# then whatever is left in our sessions.
stop_all() {
  local name pid
  for name in troupe-rune troupe troupe-server; do
    for pid in $(pids_of "$name"); do kill -TERM "$pid" 2>/dev/null; done
  done
  if ! wait_until 30 all_gone; then
    for name in troupe-rune troupe troupe-server; do
      for pid in $(pids_of "$name"); do kill -KILL "$pid" 2>/dev/null; done
    done
    wait_until 10 all_gone
  fi
  for pid in $(ours | awk '{ print $1 }'); do kill -KILL "$pid" 2>/dev/null; done
  SESSIONS=()
  sleep 2
}

mark=0
launch() {
  local label=$1 image=$2
  rm -f "$sock"
  mark=$(wc -l < "$hlog" 2>/dev/null || echo 0)
  log "  start $label ($mode)"
  setsid "$image" >> "$out/logs/$label.out" 2>&1 < /dev/null &
  SESSIONS+=($!)
}
new_log() { tail -n "+$((mark + 1))" "$hlog" 2>/dev/null; }
log_has() { new_log | grep -Eq -- "$1"; }
# Waits for a handoff.log line from this start.
expect_log() {
  local pattern=$1 secs=$2 what=$3
  if wait_until "$secs" log_has "$pattern"; then
    pass "$what: $(new_log | grep -E -- "$pattern" | tail -1 | cut -d' ' -f4-)"
    return 0
  fi
  fail "$what: no handoff.log line matching '$pattern' within ${secs}s"
  return 1
}
classic_only() { running troupe && not running troupe-rune; }
# Classic opened: the classic exe runs with no Rune beside it, still after `settle` seconds.
expect_classic() {
  local what=$1
  if wait_until 60 classic_only && sleep "${2:-15}" && classic_only; then
    pass "$what: the classic app runs, Rune does not"
    return 0
  fi
  fail "$what: classic is not the running client (troupe: $(pids_of troupe | xargs), troupe-rune: $(pids_of troupe-rune | xargs))"
  return 1
}
expect_rune() {
  local what=$1
  if wait_until 60 running troupe-rune && sleep 5 && running troupe-rune; then
    pass "$what: troupe-rune runs"
    return 0
  fi
  fail "$what: troupe-rune is not running"
  return 1
}

# --- choice file -------------------------------------------------------------------------
choice_field() { jq -r ".$1 // \"<absent>\"" "$choice" 2>/dev/null || echo "<no file>"; }
write_choice() { printf '%s\n' "$1" > "$choice"; }

# --- Rune live driver --------------------------------------------------------------------
drive() { node "$here/drive.mjs" --connect-timeout "${DRIVE_CONNECT_MS:-60000}" "$sock" "$@"; }
tree_dump() { drive '{"cmd":"tree"}' > "$out/trees/$1.jsonl" 2>/dev/null; }
# Whether the window shows every text in "$@" (substring of an element's text or label).
tree_has() {
  local file="$work/tree.jsonl"
  DRIVE_CONNECT_MS=5000 drive '{"cmd":"tree"}' > "$file" 2>/dev/null || return 1
  node -e '
    const [file, ...want] = process.argv.slice(1)
    const line = require("fs").readFileSync(file, "utf8").trim().split("\n")[0]
    const texts = (JSON.parse(line).elements ?? []).flatMap((e) => [e.text, e.label].filter(Boolean))
    process.exit(want.every((w) => texts.some((t) => t.includes(w))) ? 0 : 1)
  ' "$file" "$@"
}
# Clicks the centre of the first element whose text or label is exactly `text`.
click_text() {
  local file="$work/tree.jsonl" xy
  drive '{"cmd":"tree"}' > "$file" 2>/dev/null || return 1
  xy=$(node -e '
    const [file, want] = process.argv.slice(1)
    const line = require("fs").readFileSync(file, "utf8").trim().split("\n")[0]
    const hit = (JSON.parse(line).elements ?? []).find((e) => (e.text === want || e.label === want) && e.rect[2] > 0)
    if (!hit) process.exit(1)
    console.log(`${hit.rect[0] + hit.rect[2] / 2} ${hit.rect[1] + hit.rect[3] / 2}`)
  ' "$file" "$1") || return 1
  drive "{\"cmd\":\"click\",\"x\":${xy% *},\"y\":${xy#* }}" > /dev/null
}
rune_snap() { drive "{\"cmd\":\"snap\",\"path\":\"$out/shots/$1.png\"}" > /dev/null 2>&1 || shot "$1"; }

# --- the throwaway user and app environment ----------------------------------------------
# Set before $work exists, so an early exit still stops what started and removes $work.
work="" data="" runes="" hlog="" choice="" http_pid=""
trap 'finish' EXIT
work=$(mktemp -d)
bin="$work/bin"
mkdir -p "$bin"
cp "$baseline_appimage" "$bin/troupe-base.AppImage"
cp "$candidate_appimage" "$bin/troupe-cand.AppImage"
cp "$baseline_server" "$bin/troupe-server-base"
chmod +x "$bin"/*

# One throwaway user: the data dir is Tauri's app_data_dir under XDG_DATA_HOME.
export HOME="$work/home"
export XDG_DATA_HOME="$HOME/.local/share" XDG_CONFIG_HOME="$HOME/.config"
export XDG_CACHE_HOME="$HOME/.cache" XDG_STATE_HOME="$HOME/.local/state"
export XDG_RUNTIME_DIR="$work/run"
mkdir -p "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
data="$XDG_DATA_HOME/com.termul-manager.app"
runes="$data/rune"
hlog="$runes/handoff.log"
choice="$data/ui-choice.json"
sock="$work/drive.sock"
export RUNE_DRIVE_SOCK="$sock"
export RUNE_CPU_FIRST=off WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1
if [[ -z "${VK_ICD_FILENAMES:-}" ]]; then
  icd=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json 2>/dev/null | head -1 || true)
  [[ -n "$icd" ]] && export VK_ICD_FILENAMES="$icd"
fi

mode=${UPGRADE_APPIMAGE_MODE:-}
if [[ -z "$mode" ]]; then
  if [[ -e /dev/fuse ]] && command -v fusermount >/dev/null 2>&1; then mode=fuse; else mode=extract; fi
fi
# Inherited by every start, including the one Rune's switch back makes from the .AppImage file.
[[ "$mode" == extract ]] && export APPIMAGE_EXTRACT_AND_RUN=1

# --- archives and the local manifest server ----------------------------------------------
serve="$work/serve"
mkdir -p "$serve"
http_port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
manifest_url="http://127.0.0.1:$http_port/manifest.json"

# Writes the manifest the handoff reads: `manifest <version> <archive path under $serve>
# [defaultClient]`. The asset's `file` is the archive's own name; its URL may sit in a subfolder.
manifest() {
  local version=$1 file=$2 default=${3:-}
  local path="$serve/$file"
  jq -n --arg v "$version" --arg f "$(basename "$file")" --arg url "http://127.0.0.1:$http_port/$file" \
    --arg sha "$(sha256sum "$path" | cut -d' ' -f1)" --argjson size "$(stat -c %s "$path")" \
    --arg sig "$(tr -d '\n' < "$path.sig")" --arg dc "$default" '
    {schema: 1, version: $v, pub_date: (now | todate),
     platforms: {"linux-x64": {file: $f, url: $url, sha256: $sha, size: $size, signature: $sig}}}
    + (if $dc == "" then {} else {defaultClient: $dc} end)' > "$serve/manifest.json.tmp"
  mv "$serve/manifest.json.tmp" "$serve/manifest.json"
  log "  manifest: version $version${default:+, defaultClient $default}"
}

is_nightly() {
  local core=${1%%+*} pre=""
  [[ "$core" == *-* ]] && pre=${core#*-} core=${core%%-*}
  [[ "$pre" == nightly* ]] && return 0
  local patch=${core##*.}
  [[ "$patch" =~ ^[0-9]+$ && "$patch" != 0 ]]
}

# ==========================================================================================
step 1 "older release writes seeded data, then quits"
token="upgrade-$(date +%s)"
seed_port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
mkdir -p "$data"
# The same flags the Rune launcher gives the server: the desktop data dir's own stores.
TROUPE_WEB_AUTH_TOKEN="$token" "$bin/troupe-server-base" --desktop --host 127.0.0.1 --port "$seed_port" \
  --state-dir "$data" --sessions-dir "$data/acp-sessions" --projects-file "$data/projects.json" \
  --store-file "$data/store.json" > "$out/logs/seed-server.log" 2>&1 &
seed_pid=$!
if wait_until 60 curl -fsS --max-time 5 -o /dev/null "http://127.0.0.1:$seed_port/health"; then
  pass "older troupe-server ($("$bin/troupe-server-base" --version 2>/dev/null)) answers /health"
else
  fail "older troupe-server never answered /health"
  exit 1
fi
if timeout 300 bun "$here/upgrade-seed.ts" --base-url "http://127.0.0.1:$seed_port" --token "$token" \
  --root "$work/projects" > "$out/seed.json" 2> "$out/logs/seed.err"; then
  pass "seeded: $(cat "$out/seed.json")"
else
  fail "seeding failed: $(tail -3 "$out/logs/seed.err")"
  exit 1
fi
kill -TERM "$seed_pid" 2>/dev/null
# `wait` has no timeout of its own: poll, then kill.
if ! wait_until 20 not kill -0 "$seed_pid" 2>/dev/null; then
  log "  the older troupe-server ignored TERM; killing it"
  kill -KILL "$seed_pid" 2>/dev/null
fi
wait "$seed_pid" 2>/dev/null
mapfile -t seed_projects < <(jq -r '.projects[]' "$out/seed.json")
seed_chat=$(jq -r '.chat.title' "$out/seed.json")
seed_prompt=$(jq -r '.chat.prompt' "$out/seed.json")
launch baseline "$bin/troupe-base.AppImage"
if expect_classic "older classic AppImage" 20; then shot "1-baseline-classic"; fi
stop_all
if all_gone; then pass "older release quit"; else fail "older release still running after quit"; fi
grep -q "${seed_projects[0]}" "$data/projects.json" 2>/dev/null &&
  pass "projects.json still holds the seeded projects" ||
  fail "projects.json lost the seeded projects"

# ==========================================================================================
step 2 "candidate replaces it; TROUPE_RUNE_MANIFEST_URL points at a local manifest"
version=$(tar -xzOf "$candidate_archive" VERSION | tr -d '[:space:]')
archive_file=$(basename "$candidate_archive")
cp "$candidate_archive" "$candidate_archive.sig" "$serve/"
appimage_version=$(basename "$candidate_appimage" | sed -nE 's/^[^_]+_([0-9][^_]*)_amd64\.AppImage$/\1/p')
log "  candidate archive $version, AppImage ${appimage_version:-<unknown>}"
if [[ "$archive_file" == "troupe-rune-$version-linux-x64.tar.gz" ]]; then
  pass "archive name matches its VERSION ($version)"
else
  fail "archive $archive_file does not carry VERSION $version"
fi
if [[ -z "$appimage_version" || "$appimage_version" == "$version" ]]; then
  pass "AppImage and Rune archive are one version (${appimage_version:-name not parsed})"
else
  fail "the AppImage is $appimage_version but the Rune archive is $version (the version lock needs them equal)"
fi
nightly=0
is_nightly "$version" && nightly=1
log "  candidate channel: $([[ $nightly == 1 ]] && echo nightly || echo stable)"
python3 -m http.server "$http_port" --bind 127.0.0.1 --directory "$serve" > "$out/logs/manifest-server.log" 2>&1 &
http_pid=$!
manifest "$version" "$archive_file"
export TROUPE_RUNE_MANIFEST_URL="$manifest_url"
if wait_until 20 curl -fsS --max-time 5 -o /dev/null "$manifest_url"; then
  pass "local manifest server answers"
else
  fail "the local manifest server never answered"
  exit 1
fi

# ==========================================================================================
step 3 "first start: classic opens, the archive installs, no client in ui-choice.json"
launch first-start "$bin/troupe-cand.AppImage"
expect_log "opening the classic app: ClassicFetchingRune" 60 "the handoff opened classic to fetch Rune"
expect_classic "first start"
expect_log "update: Rune $version installed for the next start" 240 "the background fetch installed Rune"
if [[ -f "$runes/$version/.installed" && -x "$runes/$version/troupe-rune" ]]; then
  pass "installed into <data dir>/rune/$version/"
else
  fail "no finished install at <data dir>/rune/$version/"
fi
c=$(choice_field client)
if [[ "$c" == "<absent>" || "$c" == "<no file>" ]]; then
  pass "ui-choice.json has no client ($(cat "$choice" 2>/dev/null | tr -d '\n ' || echo 'no file'))"
else
  fail "ui-choice.json has client=$c after the first start"
fi
shot "3-first-start"
stop_all

# ==========================================================================================
step 4 "restart: Rune takes the start and shows the seeded projects and chat"
launch rune-start "$bin/troupe-cand.AppImage"
expect_log "Rune $version runs after" 90 "handoff.log says Rune took the start"
expect_rune "restart"
if wait_until 120 tree_has "${seed_projects[@]}"; then
  pass "Rune shows the seeded projects: ${seed_projects[*]}"
else
  fail "Rune never showed the seeded projects ${seed_projects[*]}"
fi
tree_dump "4-projects"
click_text "${seed_projects[0]}" || log "  (could not click the ${seed_projects[0]} row)"
# A project's chats may start collapsed in the rail; open them (the seeded project id is its name).
if drive "{\"cmd\":\"find\",\"key\":\"project-chats-toggle-${seed_projects[0]}\"}" 2>/dev/null | grep -q 'Show chats'; then
  log "  ${seed_projects[0]}'s chats start collapsed in the rail; expanding them"
  drive "{\"cmd\":\"click\",\"key\":\"project-chats-toggle-${seed_projects[0]}\"}" > /dev/null
fi
chat_shown() { tree_has "$seed_chat" || tree_has "${seed_prompt:0:24}"; }
if wait_until 60 chat_shown; then
  pass "Rune shows the seeded chat"
else
  fail "Rune never showed the seeded chat ('$seed_chat')"
fi
tree_dump "4-chat"
rune_snap "4-rune"

# ==========================================================================================
step 8 "web: / redirects to /rune/, ?ui=react sticks, ?ui=react&fallback=1 does not"
port=$(cat "$data/troupe-rune/last-port" 2>/dev/null || true)
if [[ -z "$port" ]]; then
  fail "no <data dir>/troupe-rune/last-port: Rune's server is not up"
else
  base="http://127.0.0.1:$port"
  status() { curl -s --max-time 15 -o /dev/null -w '%{http_code} %{redirect_url}' "$@"; }
  r=$(status "$base/")
  [[ "$r" =~ ^30[0-9]\ .*/rune/ ]] && pass "/ -> $r" || fail "/ answered '$r', expected a redirect to /rune/"
  jar="$work/react.jar"
  curl -s --max-time 15 -o /dev/null -c "$jar" "$base/?ui=react"
  grep -q 'troupe_ui' "$jar" && pass "?ui=react sets troupe_ui" || fail "?ui=react set no troupe_ui cookie"
  # -j drops session cookies, as a new browser session would.
  r=$(status -j -b "$jar" "$base/")
  [[ "$r" =~ ^200 ]] && pass "?ui=react sticks across sessions (/ -> $r)" || fail "?ui=react did not stick: / -> '$r'"
  jar="$work/fallback.jar"
  curl -s --max-time 15 -o /dev/null -c "$jar" "$base/?ui=react&fallback=1"
  r=$(status -b "$jar" "$base/")
  [[ "$r" =~ ^200 ]] && pass "fallback=1 holds React for this session (/ -> $r)" || fail "fallback=1 did not hold React in its session: / -> '$r'"
  r=$(status -j -b "$jar" "$base/")
  [[ "$r" =~ ^30[0-9]\ .*/rune/ ]] && pass "fallback=1 does not stick (new session / -> $r)" || fail "fallback=1 stuck past its session: / -> '$r'"
fi

# ==========================================================================================
step 5 "switch back through the driver: classic runs; restart: classic stays"
drive '{"cmd":"key","name":",","mods":["ctrl"]}' > /dev/null
if drive '{"cmd":"wait","key":"page-about","timeout_ms":20000}' > /dev/null &&
  drive '{"cmd":"click","key":"page-about"}' > /dev/null &&
  drive '{"cmd":"wait","key":"switch-back-button","timeout_ms":20000}' > /dev/null; then
  rune_snap "5-about"
  drive '{"cmd":"click","key":"switch-back-button"}' > /dev/null
  pass "pressed Settings, About, Switch back"
else
  tree_dump "5-no-switch-back"
  fail "Settings, About had no Switch back button"
fi
if wait_until 60 not running troupe-rune; then pass "Rune quit"; else fail "Rune did not quit"; fi
c=$(choice_field client)
[[ "$c" == react ]] && pass "ui-choice.json client=react" || fail "ui-choice.json client=$c after the switch back"
expect_classic "after the switch back" && shot "5-classic"
stop_all
launch classic-restart "$bin/troupe-cand.AppImage"
expect_classic "restart after the switch back"
if log_has "runs after"; then fail "a Rune start was logged after the switch back"; else pass "no Rune start logged"; fi
stop_all

# ==========================================================================================
step 6 "a Rune that exits 1: two failed starts, classic opens, .failed marker; a new good archive runs again"
if [[ -z "$fake_archive" ]]; then
  if [[ "${CI:-}" == true ]]; then
    fail "no --fake-archive: CI must build and sign one (upgrade-fake-archive.sh)"
  else
    skip "no --fake-archive (build one with upgrade-fake-archive.sh)"
  fi
else
  fake_version=$(tar -xzOf "$fake_archive" VERSION | tr -d '[:space:]')
  fake_file=$(basename "$fake_archive")
  # Stable runs only its own version, so its fake must carry it; nightly's must be older.
  if [[ $nightly == 0 && "$fake_version" != "$version" ]]; then
    fail "the fake archive is $fake_version but this stable candidate is $version"
  elif [[ $nightly == 1 && "$fake_version" == "$version" ]]; then
    fail "the fake archive must be older than the nightly candidate $version"
  fi
  # A subfolder, so a stable fake never shadows the candidate's archive of the same name.
  mkdir -p "$serve/fake"
  cp "$fake_archive" "$fake_archive.sig" "$serve/fake/"
  # A default user with no install, as after an upgrade.
  find "$runes" -mindepth 1 -maxdepth 1 -type d -exec rm -rf {} +
  write_choice '{"failedStarts":0}'
  manifest "$fake_version" "fake/$fake_file"
  launch fake-fetch "$bin/troupe-cand.AppImage"
  expect_log "update: Rune $fake_version installed for the next start" 240 "the fake archive installed"
  stop_all
  launch fake-start "$bin/troupe-cand.AppImage"
  expect_log "Rune $fake_version failed at start \\(2 in a row\\)" 90 "two failed starts"
  expect_log "Rune $fake_version marked failed" 30 "the install is marked failed"
  expect_log "opening the classic app: ClassicAfterFailure" 30 "classic opens after the failure"
  expect_classic "after two failed starts" && shot "6-failure-toast"
  log "  the 'Rune failed to start' toast is not asserted (see the summary note)"
  if [[ -f "$runes/$fake_version/.failed" ]]; then pass "<data dir>/rune/$fake_version/.failed exists"; else fail "no .failed marker in rune/$fake_version"; fi
  c=$(choice_field client)
  [[ "$c" == "<absent>" ]] && pass "the failure wrote no client" || fail "the failure wrote client=$c"
  stop_all
  if [[ $nightly == 1 ]]; then
    manifest "$version" "$archive_file"
    launch good-fetch "$bin/troupe-cand.AppImage"
    expect_log "update: Rune $version installed for the next start" 240 "the new good archive installed"
    stop_all
    launch good-start "$bin/troupe-cand.AppImage"
    expect_log "Rune $version runs after" 90 "Rune runs again on the new version"
    expect_rune "after a new good archive"
    stop_all
  else
    partial "newer-archive half skipped on stable"
    echo "- step 6: stable candidate, so the 'new good archive' half needs a shell update and was not run" >> "$out/skips.txt"
  fi
fi

# ==========================================================================================
step 7 "kill switch: defaultClient react gives classic to a default user, Rune to an explicit one"
# Start from the real candidate archive: on stable, step 6's fake shares its version and
# folder, and an install is only its marker files, so whatever is there goes.
manifest "$version" "$archive_file"
find "$runes" -mindepth 1 -maxdepth 1 -type d -exec rm -rf {} +
write_choice '{"failedStarts":0}'
launch kill-prep "$bin/troupe-cand.AppImage"
expect_log "update: Rune $version installed for the next start" 240 "the real candidate archive installed again"
stop_all
if cmp -s <(tar -xzOf "$candidate_archive" troupe-rune) "$runes/$version/troupe-rune"; then
  pass "rune/$version/troupe-rune is the candidate's"
else
  fail "rune/$version/troupe-rune is not the candidate's binary"
fi
manifest "$version" "$archive_file" react
launch kill-cache "$bin/troupe-cand.AppImage"
expect_log "Rune $version runs after" 90 "a default user's start before the kill switch is cached runs Rune"
remote_react() { [[ "$(choice_field remoteDefault)" == react ]]; }
if wait_until 60 remote_react; then pass "the background fetch cached remoteDefault=react"; else fail "remoteDefault=$(choice_field remoteDefault), expected react"; fi
stop_all
launch kill-default "$bin/troupe-cand.AppImage"
expect_classic "default user under the kill switch"
if log_has "runs after"; then fail "Rune started for a default user under the kill switch"; else pass "no Rune start for the default user"; fi
shot "7-kill-default"
stop_all
jq '.client = "rune"' "$choice" > "$choice.tmp" && mv "$choice.tmp" "$choice"
launch kill-explicit "$bin/troupe-cand.AppImage"
expect_log "Rune $version runs after" 90 "an explicit Rune user still gets Rune"
expect_rune "explicit user under the kill switch"
stop_all

exit "$FAILED"
