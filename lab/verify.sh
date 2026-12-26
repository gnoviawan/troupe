#!/bin/bash
# verify.sh PREFIX MODE : restart the app with the MODE address list, open the cloud project from
# the Projects list, type "/", open a terminal there, and report what reached the decoy address.
# DESK_BIN picks the build. Pictures: PREFIX-MODE-launcher, -slash, -terminal.
cd /tmp/two-computers/bin; R=/tmp/two-computers; N="$1-$2"
./desk.sh stop; python3 -I routes.py "$2"; : > $R/decoy.log; L=$R/desk/logs/troupe-rune.log; B=$(wc -l < $L 2>/dev/null || echo 0)
./desk.sh start
timeout 60 bun run d.ts wait 1500 rail cloud-api wait 2500 rail "New chat" wait 1500 click composer-launcher-cloud-api-field key a +ctrl key Backspace wait 300 snap $N-launcher \
  tree "composer-launcher[^|]*(-workspace|-branch|-computer|-repo|-agent) \|" type "/" wait 1800 snap $N-slash tree "slash-|commands match|^- .*\| /" \
  key a +ctrl key Backspace click tool-strip-terminal wait 4000 type "echo on-\$(hostname | wc -c)-here; pwd" key Enter wait 1500 snap $N-terminal 2>&1 | cut -c1-260
echo "--- decoy"; cut -c1-160 $R/decoy.log | sort | uniq -c
echo "--- app log"; tail -n +$((B + 1)) $L | grep -E "the /ws link is on|HTTP and terminals|not signed in|WARN|ERROR" | sed -E 's/[0-9a-f]{8}-[0-9a-f-]{27}/<id>/g' | cut -c1-220 | sort -k4 | uniq -f1 -c | head -20
