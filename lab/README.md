# Two computers on one machine

This lab runs the packaged Rune desktop app as "My Laptop" and a second `troupe-server` as "Cloud Box". Both are linked to one account of the Connect service from this repository. Nothing leaves the machine.

You need Linux, `bun`, `Xvfb` and a software Vulkan driver (lavapipe). The browser scripts also need Chrome.

1. Put these files in `/tmp/two-computers/bin`, a checkout of the repository in `/tmp/troupe`, and an unpacked Rune desktop archive in `/tmp/troupe-app`.
2. Run `bun install` in `/tmp/troupe`.
3. Run `./fresh.sh`. It starts a new lab. Set `DESK_BIN` to test another desktop archive.
4. Run one of the scripts below. Pictures go to `/tmp/two-computers/shots`.

| Script | What it does |
| --- | --- |
| `allow.sh` | Lets the app in on "Cloud Box" once. Run it before `verify.sh`, `keep.sh`, `quick.sh`, `settings.sh`, `remove-wait.sh`, and the flows `open`, `send`, `back` and `down`. |
| `verify.sh NAME good\|wrong-first\|dead-first\|relay-only` | Sets the saved addresses of "Cloud Box", then opens New chat, `/` and a terminal there. |
| `flows.sh first\|row\|ask NAME` | Opens a computer that has not let this device in: from Remote access, from the Projects list, and with a Send. |
| `flows.sh open\|send\|back\|down\|down-end NAME` | Opens "Cloud Box", sends a prompt there, sends one back, and sends one after its server stopped. |
| `keep.sh NAME` | Leaves unsent text in the launcher on "Cloud Box", sends a prompt there from the other computer, then looks at that text again. |
| `quick.sh NAME` | Leaves a new quick chat open on "Cloud Box", sends a prompt there from the other computer, then lists what is on screen. |
| `settings.sh NAME` | Opens Settings while the launcher of "My Laptop" has the focus, with the shortcut and after a Send to "Cloud Box". Shows whether the first Escape closes it. |
| `remove.sh NAME` | On a new lab: lets the app in on "Cloud Box", removes that computer from the app, then opens it again. Shows whether it asks again. Run `fresh.sh` before it. |
| `remove-wait.sh NAME` | Halts the server of "Cloud Box", so a prompt sent there waits, and removes that computer meanwhile. Shows where the prompt goes. |
| `web-wrong.ts NAME`, `web-react.ts NAME` | The same first-address case in Chrome, for the Rune and the React client. |
| `web-pick.ts NAME` | Picks "My Laptop" in Chrome while the account has another, offline computer behind the relay. Shows which computer comes up. |
| `web-pick-addr.ts NAME good\|decoy\|gone` | Picks "My Laptop" in Chrome and measures how long New chat takes: as it is, with another program at its first address, and with the address that worked last blocked. Run `fresh.sh` before each one. |
| `web-report.ts NAME` | Raises one page error in Chrome while the page is still at the first address, and shows which address received it. |
| `desk.sh stop`, `cloud.sh stop` | Stop the lab. |
