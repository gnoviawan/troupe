#!/bin/bash
# Let devices that come over the relay make changes on "My Laptop", as the switch in Remote access does.
cd /tmp/two-computers; S=$(cat desk/troupe-rune/server-token); P=$(cat desk/troupe-rune/last-port)
curl -s -o /dev/null -w 'laptop: changes over the relay %{http_code}\n' -X POST http://127.0.0.1:$P/server/remote-writes -H "Authorization: Bearer $S" -H "x-troupe-host-local: $(cat desk/host-local.token)" -H 'content-type: application/json' -d '{"allowWrites":true}'
