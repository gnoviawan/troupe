#!/bin/bash
# desk.sh start|stop : the desktop app under its own Xvfb, isolated from this machine's state. DESK_BIN picks the build.
R=/tmp/two-computers; BIN=${DESK_BIN:-/tmp/troupe-app}
case "$1" in
stop)
  P=$(cat $R/desk.pid 2>/dev/null); [ -n "$P" ] && kill $P 2>/dev/null
  for i in $(seq 1 40); do [ -n "$P" ] && kill -0 $P 2>/dev/null || break; sleep 0.2; done
  L=$(grep -oE '"pid": *[0-9]+' $R/desk/troupe-rune/server.json 2>/dev/null | grep -oE '[0-9]+')
  if [ -n "$L" ] && tr '\0' ' ' < /proc/$L/cmdline 2>/dev/null | grep -q "$R/desk"; then kill $L; for i in $(seq 1 24); do kill -0 $L 2>/dev/null || break; sleep 0.25; done; fi
  [ -f $R/xvfb.pid ] && kill "$(cat $R/xvfb.pid)" 2>/dev/null
  rm -f $R/desk.pid $R/xvfb.pid $R/drive.sock ;;
start)
  D=98; mkdir -p $R/desk $R/home-desk $R/shots
  Xvfb :$D -nocursor -screen 0 1440x900x24 >/dev/null 2>&1 & echo $! > $R/xvfb.pid
  for i in $(seq 1 40); do [ -S /tmp/.X11-unix/X$D ] && break; sleep 0.1; done
  env -i PATH="$PATH" HOME=$R/home-desk LANG=C.UTF-8 SHELL=/bin/bash USER=root GH_CONFIG_DIR=$R/home-desk/gh \
    XDG_CONFIG_HOME=$R/home-desk/.config XDG_DATA_HOME=$R/home-desk/.local/share XDG_STATE_HOME=$R/home-desk/.local/state XDG_CACHE_HOME=$R/home-desk/.cache XDG_RUNTIME_DIR=$R/home-desk \
    DISPLAY=:$D RUNE_CPU_FIRST=off VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json RUNE_DRIVE_SOCK=$R/drive.sock \
    TROUPE_RUNE_DATA_DIR=$R/desk TROUPE_DEVICE_ID=11111111-1111-4111-8111-111111111111 TROUPE_SERVER_BIN=$BIN/troupe-server \
    TROUPE_CONNECT_URL=http://127.0.0.1:8292 DO_NOT_TRACK=1 RUST_LOG=info nohup $BIN/troupe-rune > $R/desk.log 2>&1 & echo $! > $R/desk.pid
  for i in $(seq 1 80); do [ -S $R/drive.sock ] && break; kill -0 $(cat $R/desk.pid) 2>/dev/null || break; sleep 0.25; done
  sleep 2; grep -vE "^\s*$" $R/desk.log | tail -4 | cut -c1-200 ;;
esac
