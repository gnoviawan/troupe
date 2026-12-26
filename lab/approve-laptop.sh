#!/bin/bash
# Approve every device waiting on the server that the desktop app started ("My Laptop").
R=/tmp/two-computers; S=/tmp/troupe-app/troupe-server
E="env -i PATH=$PATH HOME=$R/home-desk LANG=C.UTF-8 TROUPE_WEB_AUTH_TOKEN=$(cat $R/desk/troupe-rune/server-token)"
$E $S devices list --json --state-dir $R/desk 2>/dev/null > $R/devices-laptop.json
for ID in $(python3 -I -c "
import json;d=json.load(open('$R/devices-laptop.json'));d=d if isinstance(d,list) else d.get('devices',d)
print('\n'.join(x['id'] for x in d if 'pend' in json.dumps(x).lower()))"); do $E $S devices approve "$ID" --access full-control --state-dir $R/desk 2>&1 | tail -1 | sed -E 's/[0-9a-f]{8}-[0-9a-f-]{27}/<id>/g'; done
