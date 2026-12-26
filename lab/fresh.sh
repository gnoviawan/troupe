#!/bin/bash
# fresh.sh : a new lab. Wipes this lab's own folders, starts Connect with "Cloud Box", then the app with
# one project of its own, linked to the same account as "My Laptop". DESK_BIN picks the app's build.
cd /tmp/two-computers/bin; R=/tmp/two-computers; BIN=${DESK_BIN:-/tmp/troupe-app}
./desk.sh stop; ./cloud.sh stop; sleep 1
rm -rf $R/desk $R/home-desk $R/desk-projects $R/cloud $R/cloud-projects $R/home-cloud $R/devices.json
./cloud.sh start | cut -c1-200
curl -s -o /dev/null -w 'changes over the relay: %{http_code}\n' -X POST http://127.0.0.1:8291/server/remote-writes -H 'Authorization: Bearer lab-cloud-token' \
  -H "x-troupe-host-local: $(cat $R/cloud/host-local.token)" -H 'content-type: application/json' -d '{"allowWrites":true}'
./desk.sh start; timeout 30 bun run seed-desk.ts; ./desk.sh stop
S=$(python3 -I -c "import json;print(json.load(open('$R/desk/troupe-rune/remote/connect-session.json'))['sessionToken'])")
env -i PATH="$PATH" HOME=$R/home-desk LANG=C.UTF-8 DO_NOT_TRACK=1 $BIN/troupe-server connect link --token "$S" --url http://127.0.0.1:8292 --name "My Laptop" --state-dir $R/desk > $R/link.log 2>&1; echo "link My Laptop: $?"
./desk.sh start; timeout 30 bun run d.ts wait 9000 clickt "Remind me tomorrow" | tail -1
