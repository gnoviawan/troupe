#!/bin/bash
# keep.sh PREFIX : unsent text in the launcher of "Cloud Box", then a Send to it from this computer. Is the text still there?
cd /tmp/two-computers/bin; N=$1; F=composer-launcher-cloud-api-field; L=composer-launcher-a-laptop-field
d() { timeout 55 bun run d.ts "$@" 2>&1 | cut -c1-420; }
clear="key a +ctrl key Backspace"
d rail cloud-api wait 1500 tree "^$F" click $F $clear type "not sent yet" wait 400 snap $N-keep-typed tree "^$F"
d rail laptop-app wait 1200 rail "New chat" wait 1500 click $L $clear type "Say hello from the cloud" wait 200 click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 clickt "Cloud Box" wait 500 click $L key Enter wait 7000 snap $N-keep-chat text
d rail "New chat" wait 1800 snap $N-keep-after tree "^composer-launcher.*-field"
