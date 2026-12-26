#!/bin/bash
# quick.sh PREFIX : leave a new quick chat open on "Cloud Box", then send a prompt there from this computer.
# Is the new chat on screen?
cd /tmp/two-computers/bin; N=$1; F=composer-launcher-a-laptop-field
d() { timeout 55 bun run d.ts "$@" 2>&1 | cut -c1-420; }
d rail cloud-api wait 1500 click rail-new-quick-chat wait 1200 snap $N-quick-open tree 'Message' | grep -v clicked
d rail laptop-app wait 1200 rail "New chat" wait 1200 click $F key a +ctrl key Backspace type "Say hello from the cloud" wait 200 click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 clickt "Cloud Box" wait 500 click $F key Enter wait 7000 snap $N-quick-chat tree 'heading|Message' text | grep -vE 'clicked|snap'
