#!/bin/bash
# allow.sh : on a fresh lab, let this device in on "Cloud Box" with one Open and one approval, then restart the app.
cd /tmp/two-computers/bin; d() { timeout 55 bun run d.ts "$@" 2>&1 | cut -c1-300; }
d wait 6000 click rail-settings wait 900 clickt "Remote access" wait 2000 | tail -1
K=$(timeout 20 bun run d.ts tree 'remote-access-computer-open-' | grep -oE 'remote-access-computer-open-[0-9a-f-]+' | head -1)
d click $K wait 4000 text; ./approve.sh; d wait 13000 text
./desk.sh stop; ./desk.sh start; d wait 5000 text
