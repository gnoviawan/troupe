#!/bin/bash
# first-report.sh PREFIX : keep the logs of a first Open and count what it cost at the relay.
R=/tmp/two-computers; cp $R/desk/logs/troupe-rune.log $R/$1-first-app.log; cp $R/cloud.log $R/$1-first-cloud.log
echo "$1: answers 429 = $(grep -c '429 Too Many' $R/$1-first-app.log), handshakes the cloud refused = $(grep -c 'Relay client refused' $R/$1-first-cloud.log), terminal sockets refused = $(grep -c 'relay handshake refused' $R/$1-first-app.log)"
grep -nE "not opening|stays off|refused authenticate|pending approval|/ws link is on|signed in|racing|\[fleet\]|429" $R/$1-first-app.log | sed -E 's/[0-9a-f]{8}-[0-9a-f-]{27}/<id>/g' | cut -c1-200 | tail -40
