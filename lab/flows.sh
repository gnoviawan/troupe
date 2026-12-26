#!/bin/bash
# flows.sh first|row|ask|open|send|back|down|down-end PREFIX : the ways to another computer, in the running app.
cd /tmp/two-computers/bin; R=/tmp/two-computers; N=$2; ROWS='^rail-computer-[a-z0-9-]+ \|'; CHIPS='composer-launcher[^|]*(-computer|-workspace|-branch) \|'
d() { timeout 55 bun run d.ts "$@" 2>&1 | cut -c1-420; }
open_key() { timeout 20 bun run d.ts tree 'remote-access-computer-open-' | grep -oE 'remote-access-computer-open-[0-9a-f-]+' | head -1; }
settings() { d click rail-settings until "\| Remote access" wait 300 clickt "Remote access" until remote-access-computer-open- wait 600; }
clear="key a +ctrl key Backspace"
case "$1" in
first) # this device has never been let in: Open, Cancel on the approval page, Open again, approve
  d wait 8000 snap $N-first-rail tree "^rail-computer|reconnect|pair" text
  settings; d snap $N-first-settings; K=$(open_key); echo "open $K"
  d click $K wait 3500 snap $N-first-waiting text; d clickt Cancel wait 2500 snap $N-first-cancelled tree "$ROWS" text
  d rail laptop-app wait 1500 tree "$CHIPS"; settings; d click $(open_key) wait 3500 text; ./approve.sh
  d wait 12000 snap $N-first-open tree "$ROWS" text ;;
row) # after an Open that was cancelled and a restart: what the computer's row in the Projects list says and offers
  settings; d click $(open_key) wait 3500 clickt Cancel wait 1000 | tail -1; ./desk.sh stop; ./desk.sh start; d wait 6000 snap $N-row tree "$ROWS"
  d rail "Cloud Box" wait 900 snap $N-row-open tree '^computer-[a-z0-9-]+-reconnect \|'; K=$(timeout 20 bun run d.ts tree '^computer-[a-z0-9-]+-reconnect' | grep -oE '^computer-[a-z0-9-]+-reconnect' | head -1)
  d click $K wait 3500 snap $N-row-pressed tree "$ROWS" text ;;
ask) # a Send to a computer that has not let this device in: Cancel, then Send again and approve it there
  d wait 6000 rail laptop-app wait 1200 click composer-launcher-a-laptop-field $clear type "Say hello from the cloud" wait 200 click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 clickt "Cloud Box" wait 500 click composer-launcher-a-laptop-field key Enter wait 4000 snap $N-ask-waiting text
  d clickt Cancel wait 2000 snap $N-ask-cancelled tree "$ROWS|composer-launcher-a-laptop-(field|computer) \|" text
  d click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 clickt "Cloud Box" wait 500 click composer-launcher-a-laptop-field key Enter wait 4000 text; ./approve.sh; d wait 14000 snap $N-ask-result tree "$ROWS" text rail laptop-app wait 1500 snap $N-ask-back tree "composer-launcher-a-laptop-(field|computer) \|" ;;
open) # unsent text stays on this computer; Remote access > Open shows the other one beside it
  d rail laptop-app wait 1200 rail "New chat" wait 1200 click composer-launcher-a-laptop-field $clear type "not sent yet" wait 400 snap $N-open-laptop
  settings; d snap $N-open-settings click $(open_key) wait 3500 snap $N-open-result tree "$ROWS|$CHIPS" text \
    rail laptop-app wait 1500 snap $N-open-back tree "composer-launcher-a-laptop-field|composer-launcher-a-laptop-computer \|" click composer-launcher-a-laptop-field $clear ;;
send)
  d rail laptop-app wait 1200 rail "New chat" wait 1200 click composer-launcher-a-laptop-field $clear type "Say hello from the cloud" wait 200 click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 snap $N-send-menu tree "a-laptop-computer-menu-item" \
    clickt "Cloud Box" wait 500 snap $N-send-ready click composer-launcher-a-laptop-field key Enter wait 6000 snap $N-send-result tree "$ROWS" text rail laptop-app wait 1500 snap $N-send-back tree "composer-launcher-a-laptop-(field|computer) \|" ;;
back) # from the cloud computer to this one; the picked computer stays picked while Settings is open
  d rail cloud-api wait 1200 rail "New chat" wait 1200 click composer-launcher-cloud-api-field $clear type "Say hello from the laptop" wait 200 click composer-launcher-cloud-api-computer until computer-menu-item1 wait 250 snap $N-back-menu tree "cloud-api-computer-menu-item" text \
    clickt "My Laptop" wait 500 snap $N-back-ready click rail-settings wait 1500 snap $N-back-settings key Escape wait 1200 tree "composer-launcher-cloud-api-(field|computer) \|"
  d snap $N-back-kept click composer-launcher-cloud-api-field key Enter wait 6000 snap $N-back-result tree "$ROWS" text rail cloud-api wait 1500 tree "$CHIPS" ;;
down) # the cloud server stops after it is picked; the Send waits 120 seconds, then comes back
  d rail laptop-app wait 1200 rail "New chat" wait 1200 click composer-launcher-a-laptop-field $clear type "Wait for the cloud" wait 200 click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 clickt "Cloud Box" wait 500
  kill "$(cat $R/cloud-server.pid)"; sleep 1; date +%s > $R/down.at; d click composer-launcher-a-laptop-field key Enter wait 5000 snap $N-down-waiting tree "$ROWS" text ;;
down-end) # run it any time after "down"; it looks at the app 123 seconds after the Send
  left=$(($(cat $R/down.at) + 123 - $(date +%s))); [ $left -gt 0 ] && { echo "waiting ${left}s for the 120 second limit"; sleep $left; }
  echo "$(($(date +%s) - $(cat $R/down.at))) seconds after the Send"
  d snap $N-down-end tree 'toast' text rail laptop-app wait 1500 snap $N-down-back tree "composer-launcher-a-laptop-(field|computer) \|" ;;
esac
