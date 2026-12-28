#!/bin/bash
# remove-wait.sh PREFIX : on a lab where "Cloud Box" let this device in. Its server stands still, so a Send there starts
# and then waits. Remove takes "Cloud Box" away meanwhile. Where does the prompt go?
cd /tmp/two-computers/bin; R=/tmp/two-computers; N=$1; F=composer-launcher-a-laptop-field; ROWS='^rail-computer-[a-z0-9-]+ \|'
d() { timeout 55 bun run d.ts "$@" 2>&1 | cut -c1-420 | grep -v clicked; }
ID=$(timeout 20 bun run d.ts tree '^rail-computer-' | grep 'Cloud Box' | grep -oE '[0-9a-f]{8}-[0-9a-f-]{27}' | head -1); echo "Cloud Box is $ID"; [ -n "$ID" ] || exit 1
d rail laptop-app wait 1200 rail "New chat" wait 1200 click $F key a +ctrl key Backspace type "Keep this prompt" wait 200 click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 clickt "Cloud Box" wait 500
kill -STOP "$(cat $R/cloud-server.pid)"
d click $F key Enter wait 2000 snap $N-wait-sent tree "$ROWS" text rail laptop-app wait 1000 tree "$F \\|" click remote-button until "remote-open-more-$ID" wait 300 \
  click "remote-open-more-$ID" until 'menuitem.*Remove' wait 300 clickt Remove until '^confirm ' wait 300 click confirm wait 2500 snap $N-wait-removed tree "$ROWS|$F \\||toast" text
kill -CONT "$(cat $R/cloud-server.pid)"
