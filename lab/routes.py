# routes.py good|wrong-first|dead-first|relay-only : set the saved computer's address list while the app is closed.
import json, sys, time
f = '/tmp/two-computers/desk/troupe-rune/remote/client.json'
d = json.load(open(f)); h = next(iter(d['hosts'].values())); now = int(time.time() * 1000)
r = lambda url, kind: dict(url=url, kind=kind, source='advertised', firstSeenAt=now, lastSeenAt=now)
direct, relay = r('http://127.0.0.1:8291', 'custom'), r('http://127.0.0.1:8292', 'relay')
h['routes'] = {'good': [direct, relay], 'wrong-first': [r('http://127.0.0.1:8293', 'lan'), direct, relay], 'dead-first': [r('http://192.0.2.10:8080', 'lan'), direct, relay], 'relay-only': [relay]}[sys.argv[1]]
h.pop('networkHints', None)
json.dump(d, open(f, 'w')); print([(x['kind'], x['url']) for x in h['routes']])
