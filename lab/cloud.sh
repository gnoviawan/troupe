#!/bin/bash
# cloud.sh start|stop : Connect + the linked cloud server + the decoy.
R=/tmp/two-computers
[ -f $R/cloud.pid ] && kill "$(cat $R/cloud.pid)" 2>/dev/null && sleep 1.5
[ -f $R/cloud-server.pid ] && kill "$(cat $R/cloud-server.pid)" 2>/dev/null
rm -f $R/cloud.pid $R/cloud-server.pid $R/cloud.ready
[ "$1" = stop ] && exit 0
cd $R/bin
env -i PATH="$PATH" HOME=$R LANG=C.UTF-8 LAB_RUNE_WEB="$LAB_RUNE_WEB" nohup bun run cloud.ts > $R/cloud-up.log 2>&1 & echo $! > $R/cloud.pid
for i in $(seq 1 80); do [ -f $R/cloud.ready ] && break; kill -0 $(cat $R/cloud.pid) 2>/dev/null || break; sleep 0.5; done
cut -c1-400 $R/cloud-up.log
