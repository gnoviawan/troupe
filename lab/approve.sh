#!/bin/bash
# Approve every device waiting on the cloud server of the lab.
R=/tmp/two-computers; S=/tmp/troupe-app/troupe-server
E="env -i PATH=$PATH HOME=$R/home-cloud LANG=C.UTF-8 TROUPE_WEB_AUTH_TOKEN=lab-cloud-token"
$E $S devices list --json --state-dir $R/cloud 2>/dev/null > $R/devices.json
for ID in $(python3 -I -c "
import json;d=json.load(open('$R/devices.json'));d=d if isinstance(d,list) else d.get('devices',d)
print('\n'.join(x['id'] for x in d if 'pend' in json.dumps(x).lower()))"); do $E $S devices approve "$ID" --access full-control --state-dir $R/cloud 2>&1 | tail -1; done
