#!/bin/bash
# remove.sh PREFIX : on a fresh lab, let this device in on "Cloud Box" with one Open and one approval. Then Remote > ... > Remove,
# and Open it again from Settings without a restart. Does that computer ask again, or does the app still sign in with the removed key?
cd /tmp/two-computers/bin; N=$1
d() { timeout 55 bun run d.ts "$@" 2>&1 | cut -c1-700 | grep -v clicked; }
key() { timeout 20 bun run d.ts tree "$1" | grep -oE "$1[^ |]+" | head -1; }
rows='^rail-computer-[a-z0-9-]+ \|'
echo "--- let it in"
d click rail-settings wait 900 clickt "Remote access" until 'remote-access-computer-open-' wait 1200 | tail -1
d click "$(key remote-access-computer-open-)" wait 4000 snap $N-remove-first text; ./approve.sh; d wait 9000 snap $N-remove-let-in tree "$rows"
echo "--- Remove"
d rail laptop-app wait 1200 click remote-button until 'remote-open-more-' wait 400 snap $N-remove-popover
M=$(key remote-open-more-); echo "menu $M"; [ -n "$M" ] || exit 1
d click "$M" until 'menuitem.*Remove' wait 300 snap $N-remove-menu clickt Remove until '^confirm ' wait 400 snap $N-remove-ask click confirm wait 2500 snap $N-remove-done tree "$rows"
echo "--- Open again"
d click rail-settings wait 900 clickt "Remote access" until 'remote-access-computer-open-' wait 1200 snap $N-remove-settings
K=$(key remote-access-computer-open-); echo "open $K"; [ -n "$K" ] || exit 1
d click "$K" wait 6000 snap $N-remove-open tree "$rows" text
