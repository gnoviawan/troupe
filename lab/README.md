# Two computers on one machine

This lab runs the packaged Rune desktop app as "My Laptop" and a second `troupe-server` as "Cloud Box". Both are linked to one account of the Connect service from this repository. Nothing leaves the machine.

You need Linux, `bun`, `Xvfb` and a software Vulkan driver (lavapipe). The browser scripts also need Chrome.

1. Put these files in `/tmp/two-computers/bin`, a checkout of the repository in `/tmp/troupe`, and an unpacked Rune desktop archive in `/tmp/troupe-app`.
2. Run `bun install` in `/tmp/troupe`.
3. Run `./fresh.sh`. It starts a new lab. Set `DESK_BIN` to test another desktop archive.
4. Run one of the scripts below. Pictures go to `/tmp/two-computers/shots`.

| Script | What it does |
| --- | --- |
| `allow.sh` | Lets the app in on "Cloud Box" once. Run it before `verify.sh`, and before the flows `open`, `send`, `back` and `down`. |
| `verify.sh NAME good\|wrong-first\|dead-first\|relay-only` | Sets the saved addresses of "Cloud Box", then opens New chat, `/` and a terminal there. |
| `flows.sh first\|row\|ask NAME` | Opens a computer that has not let this device in: from Remote access, from the Projects list, and with a Send. |
| `flows.sh open\|send\|back\|down\|down-end NAME` | Opens "Cloud Box", sends a prompt there, sends one back, and sends one after its server stopped. |
| `web-wrong.ts NAME`, `web-react.ts NAME` | The same first-address case in Chrome, for the Rune and the React client. |
| `desk.sh stop`, `cloud.sh stop` | Stop the lab. |
