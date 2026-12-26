#!/bin/bash
# settings.sh PREFIX : Settings over the launcher of "My Laptop" while its field has the focus. Does the first Escape close it?
# First with the shortcut, then from "Cloud Box" after a Send there, which shows "My Laptop" under Settings.
cd /tmp/two-computers/bin; N=$1; F=composer-launcher-a-laptop-field
d() { timeout 55 bun run d.ts "$@" 2>&1 | cut -c1-420; }
seen="tree settings-back|FOCUS|^tab-chat"
echo "--- shortcut"
d rail laptop-app wait 1000 rail "New chat" wait 1200 click $F wait 300 key , +ctrl wait 1500 snap $N-settings $seen key Escape wait 1000 $seen | grep -v clicked
d key Escape wait 600 > /dev/null
echo "--- after a Send"
d rail laptop-app wait 1000 rail "New chat" wait 1200 click $F key a +ctrl key Backspace type "Say hello from the cloud" wait 200 click composer-launcher-a-laptop-computer until computer-menu-item1 wait 250 clickt "Cloud Box" wait 500 click $F key Enter wait 7000 $seen \
  click rail-settings wait 1500 snap $N-settings-sent $seen key Escape wait 1200 snap $N-settings-closed $seen | grep -vE 'clicked'
