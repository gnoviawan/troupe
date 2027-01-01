# Speed baselines: Rune and troupe-server

The first speed numbers for the Rune desktop app and `troupe-server`, measured on 2027-01-01. Tracked by #3015 (unit P4.0). Later changes quote these as "before".

- **Build**: the nightly release 0.8.13, commit `cf50e1e0513a7a339bc45433d9e99bffc73b71af`. Nothing was built for this.
- **Machine**: a virtual machine with 4 cores (AMD EPYC 9354P) and 15 GB of memory, Linux 7.0, Node 26.10. It's shared with other work.
- **Screen**: Xvfb, a window of 1200x800. There's no graphics card: Mesa's `lavapipe` draws on the processor.

## What the numbers show, and what they don't

- **They show** what the app and the server cost on this machine, and whether a later build costs more or less on the same one.
- **They don't show how fast Troupe feels on a real computer.** Drawing on the processor takes 1.4 to 3 of the 4 cores and holds the app at 9 to 19 frames a second. Chat and project switches take about 2 to 3 such frames, so they mostly show the missing graphics card. A start may be slower for the same reason.
- **Software GPU** is the time of the `llvmpipe` threads. On a computer with a graphics card it falls away, so it has its own row. The app's own work is the row **app**.
- **The tool is part of the app's number.** While the live driver is connected, the app copies its element tree after every frame. Without it, the app takes 29 % of a core instead of 36 % in `stream-storm` (4 runs) and 28 % instead of 38 % in `project-switch` (3 runs). In `idle` and `pty-flood` the difference is smaller than the spread. Later runs carry the same cost, so comparisons hold.
- **Accessibility is off.** The toolkit starts the app without the desktop session. When a screen reader or another program turns accessibility on, the app does more: 51 % instead of 36 % of a core in `stream-storm`, 59 % instead of 38 % in `project-switch`, 61 % instead of 45 % in `soak`.
- **The agents are fake.** They stream at a fixed pace and answer at once. A real agent's start is in [`../perf-opencode-baseline-2026-12-16.md`](../perf-opencode-baseline-2026-12-16.md).

## Which scenarios run here

All five run on this machine without a screen. None needs CI.

| Scenario | Rune app | Server | How |
|---|---|---|---|
| `stream-storm` | yes | measured beside it | `perf run --rune-bin` |
| `project-switch` | yes, as a new scenario of `perf run` | measured beside it | the older scenario of that name drives the React app only |
| `pty-flood` | yes | measured beside it | `perf run --rune-bin` |
| `soak` | yes | measured beside it | `perf run --rune-bin` |
| `rune-soak` | yes | measured beside it | `perf soak --client rune-desktop` |

`launch` and `idle` came along, and `agent-latency` measures the server alone.

## How to reproduce

Unpack a nightly Linux release, and have `Xvfb`, `mesa-vulkan-drivers`, `libxkbcommon-x11-0` and Python's `python-xlib` ready. `$RUNE` is the folder with `troupe-rune` and `troupe-server`.

```bash
node tools/perf/cli.ts run --clients rune-desktop \
  --rune-bin $RUNE/troupe-rune --server-bin $RUNE/troupe-server \
  --scenarios launch,idle,stream-storm,pty-flood,project-switch \
  --runs 5 --quiet-below 60 --quiet-wait 600 --out <dir>
# the same with: --scenarios soak --minutes 10 --runs 3
node tools/perf/cli.ts soak --client rune-desktop --rune-archive $RUNE \
  --duration 10m --interval-sec 15 --out <dir>
node tools/perf/cli.ts agent-latency --runs 5 --rate 200 --duration 5 \
  --server-bin $RUNE/troupe-server
node tools/perf/baseline-table.ts <dir> [<dir> ...]
```

- Each run waited until the load was below 2 for 30 seconds. During a run the load says nothing, because the software GPU alone raises it above 2. So the measure is the processor time of all other programs: a run beside which they took more than 125 % of a core was thrown away and repeated. 15 of 48 runs were. The X server and the samplers alone take 50 to 110 %.
- One `pty-flood` run that counts began at a load of 3.7, left over from the run before it.
- p50 and p95 are over the runs, one value a run, so with 5 runs p95 is the highest. For latencies they are over every single one. **Range** is the spread: lowest to highest.
- CPU is in percent of one core. Memory is PSS. "While it runs" is the scenario's main part, "measure" the calm window after it, in which the tool sends the app nothing.

## Start and idle

| Metric | p50 | p95 | Range | n |
|---|---|---|---|---|
| first start with an empty folder, to the project list, ms | 2000 | 2090 | 1791 to 2090 | 5 |
| later start, to the project list, ms | 550 | 628 | 523 to 628 | 5 |
| idle: app, CPU % | 4.8 | 5.9 | 4.4 to 5.9 | 5 |
| idle: software GPU, CPU % | 298 | 311 | 271 to 311 | 5 |
| idle: server, CPU % | 0.4 | 0.6 | 0.3 to 0.6 | 5 |
| idle: frames a second | 9.2 | 9.4 | 8.1 to 9.4 | 5 |
| idle: app memory, MB | 199 | 200 | 190 to 200 | 5 |
| idle: server memory, MB | 67.3 | 67.9 | 66.9 to 67.9 | 5 |

Costs:

1. **The glow on the start screen redraws for as long as it shows.** In one app, one after the other, the software GPU took 258 % of a core on the start screen and 5 % in a finished chat without the glow (measured once). It's most of the cost here; what it costs a real graphics card is unknown. The timer is `FRAME_SEC` in `apps/rune/crates/ui/src/glow/mod.rs:26`, used at `glow/gpu.rs:167`. A project's settings open over it don't stop it (measured: 316 %).
2. **The app's main thread, 2.4 % of a core** (measured). No single function stands out.
3. **Copying the finished picture to the X server, 1 % of a core** (measured, thread `WSI swapchain q`). It falls away with a graphics card (guess).
4. **The server fetches the MCP catalog at every start**, `src-tauri/src/server_main.rs:497`. It shows in the server's profile (measured), but the whole server takes 0.4 % of a core.

## stream-storm

4 agents, 8 chats, 20 updates a second each, a chat switch every 5 seconds.

| Metric | p50 | p95 | Range | n |
|---|---|---|---|---|
| chat switch, ms | 180 | 222 | 50 to 300 | 22 |
| start the first chat, ms | 1685 | 1794 | 1465 to 1794 | 5 |
| start one more chat under load, ms (median of a run) | 1801 | 1916 | 1692 to 1916 | 5 |
| while it runs: app, CPU % | 40.3 | 42.2 | 39.6 to 42.2 | 5 |
| measure: app, CPU % | 35.9 | 38.7 | 35.0 to 38.7 | 5 |
| while it runs: software GPU, CPU % | 173 | 175 | 165 to 175 | 5 |
| while it runs: server alone, CPU % | 13.3 | 14.7 | 12.1 to 14.7 | 5 |
| while it runs: server with its agents, CPU % | 19.8 | 20.7 | 18.6 to 20.7 | 5 |
| while it runs: frames a second | 13.7 | 14.8 | 13.6 to 14.8 | 5 |
| while it runs: gap between frames, p95 of a run, ms | 107 | 107 | 102 to 107 | 5 |
| measure: app memory, MB | 277 | 282 | 270 to 282 | 5 |
| measure: server memory, MB | 87.0 | 88.0 | 86.4 to 88.0 | 5 |

Costs, as shares of the app's main thread (19 % of a core in the profile) or of the server:

1. **Building the paint list, 13 %** (measured): `rune-runtime-paint/src/runtime/paint/build.rs:44` and `rune-runtime/src/runtime/motion/props.rs:154`.
2. **Turning the new view into nodes and layout, 12 %** (measured): `rune-runtime/src/runtime/commit/flatten/enter.rs:125` and `commit/apply.rs:60`.
3. **Memory allocation and copying, 17 %** (measured). Who asks for it is unknown: the release build doesn't show callers.
4. **The server turns every update into a JSON tree before it writes it out**, `src-tauri/src/web/sink/mod.rs:631`. JSON is 15 % of the server's time on the agents' threads (measured). That this line is the main part is a guess.
5. **The server opens the chat's log file anew for every record**, `src-tauri/src/acp/session_persistence/writer.rs:371`. The writer threads take about 11 % of the server's time, most of it in the kernel (measured). That opening the file is the main part is a guess.

## project-switch

3 projects with a streaming chat each, shown in turn 20 times.

| Metric | p50 | p95 | Range | n |
|---|---|---|---|---|
| project switch, ms | 185 | 221 | 96 to 317 | 300 |
| while it runs: app, CPU % (with the tool's own requests) | 54.8 | 55.3 | 53.2 to 55.3 | 5 |
| measure: app, CPU % | 37.6 | 41.5 | 34.0 to 41.5 | 5 |
| while it runs: software GPU, CPU % | 155 | 161 | 151 to 161 | 5 |
| while it runs: server alone, CPU % | 7.3 | 7.5 | 6.4 to 7.5 | 5 |
| while it runs: frames a second | 12.4 | 13.3 | 11.8 to 13.3 | 5 |
| while it runs: gap between frames, p95 of a run, ms | 159 | 174 | 112 to 174 | 5 |
| measure: app memory, MB | 321 | 323 | 308 to 323 | 5 |
| measure: server memory, MB | 93.9 | 95.6 | 91.4 to 95.6 | 5 |

Costs, as shares of the app's main thread (12 % of a core in the profile) or of the server:

1. **Turning the new view into nodes and layout, 15 %** (measured): `commit/flatten/enter.rs:125` and `commit/apply.rs:60`, as above.
2. **Building the paint list, 11 %** (measured): `paint/build.rs:44`, as above.
3. **Memory allocation and copying, 14 %** (measured), callers unknown.
4. **Waiting for frames.** At 12 frames a second a frame takes about 80 ms, so most of the 185 ms is two frames (guess, from the two numbers).
5. **JSON for the chats' updates in the server, 11 % of its time** (measured), at the line named under `stream-storm` (guess).

## pty-flood

3 terminals with 200 lines a second each, then one burst of 20,000 lines.

| Metric | p50 | p95 | Range | n |
|---|---|---|---|---|
| a terminal answers a request under the flood, ms | 11.9 | 94.4 | 0.7 to 183 | 870 |
| burst: all lines read and answered, ms | 1276 | 1496 | 1004 to 1496 | 5 |
| burst: MB a second | 2.1 | 2.6 | 1.8 to 2.6 | 5 |
| while it runs: app, CPU % | 24.2 | 26.0 | 22.8 to 26.0 | 5 |
| while it runs: software GPU, CPU % | 218 | 227 | 216 to 227 | 5 |
| while it runs: server alone, CPU % | 5.0 | 6.3 | 3.9 to 6.3 | 5 |
| while it runs: received by the app, KB/s | 257 | 279 | 217 to 279 | 5 |
| while it runs: frames a second | 18.6 | 20.2 | 17.0 to 20.2 | 5 |
| measure: app memory, MB | 337 | 338 | 327 to 338 | 5 |
| measure: server memory, MB | 71.3 | 72.2 | 70.6 to 72.2 | 5 |

Costs:

1. **Terminal output travels as a JSON list of numbers**, `data: Vec<u8>` in `crates/troupe-protocol/src/terminal.rs:129`, sent at `src-tauri/src/web/terminal_ws.rs:1102`. The terminals wrote 84 KB/s and the app received 257 KB/s, three times as much (measured).
2. **The app reads each such message in two steps**, `apps/rune/crates/client/src/terminal.rs:572`: first into a general form, then it tries the kinds of message in turn (`untagged`, `terminal.rs:215` in the protocol). Reading JSON is 35 % of the terminal thread, which takes 2.4 % of a core (measured). That the two steps cause most of it is a guess.
3. **The server's kernel time, 54 % of its processor time** (measured). The cause may be that output goes out as soon as 4 ms after the last piece, `FLUSH_INTERVAL` in `src-tauri/src/pty/manager/types.rs:13` (guess).
4. **Text and paint list in the app, 8 % and 10 % of the main thread**, which takes 6 to 10 % of a core (measured): `rune-text/src/atlas/glyph_emit/replay.rs:59` and `paint/build.rs:44`.

## soak

2 agents with one chat each, 10 updates a second, for 10 minutes, with a chat switch every 2 minutes.

| Metric | p50 | p95 | Range | n |
|---|---|---|---|---|
| chat switch, ms | 129 | 229 | 56 to 240 | 12 |
| while it runs: app, CPU % | 40.1 | 40.8 | 39.4 to 40.8 | 3 |
| measure: app, CPU % | 44.5 | 46.2 | 43.8 to 46.2 | 3 |
| while it runs: software GPU, CPU % | 169 | 171 | 145 to 171 | 3 |
| while it runs: server alone, CPU % | 1.5 | 1.6 | 1.4 to 1.6 | 3 |
| while it runs: frames a second | 16.0 | 16.1 | 13.1 to 16.1 | 3 |
| measure: app memory, MB | 296 | 297 | 295 to 297 | 3 |
| measure: server memory, MB | 95.1 | 96.1 | 94.6 to 96.1 | 3 |

Costs, from a profile after 5.5 minutes, when the main thread took 31 % of a core:

1. **The app works harder here than in `stream-storm`**, although only about a fifth as much data arrives: 45 % of a core against 36 % in the measure window (measured). The chats are longer by then, so the cost may grow with the length of the answer (guess).
2. **Building the paint list, 12 %, and nodes and layout, 10 %** (measured), at the lines named above.
3. **Memory allocation and copying, 17 %** (measured), callers unknown.
4. **The server's log writer, 12 % of the server's time** (measured), at the line named under `stream-storm` (guess).

## rune-soak

The release pair for 10 minutes with a prompt every 2 minutes and one terminal. It passes when memory changes by less than 10 % after minute 5.

| Run | App at 5 min, MB | App at 10 min, MB | Server at 5 min, MB | Server at 10 min, MB | Result |
|---|---|---|---|---|---|
| 1 | 303 | 302 | 78.8 | 79.2 | pass |
| 2 | 307 | 306 | 78.6 | 79.0 | pass |
| 3 | 303 | 302 | 79.1 | 79.6 | pass |

- All 15 prompts were answered. Ten minutes say nothing about hours.
- An earlier run failed with 29 % **less** memory. The app and the server shrank in the same minute, and the machine was using swap, so the system probably moved their memory out (guess). The rule counts a fall like a rise.
- This scenario records memory only, so it has no costs of its own. Its work is a lighter `soak`.

## Server alone (`agent-latency`)

One agent at 200 updates a second for 5 seconds, without an app.

| Metric | p50 | Range | n |
|---|---|---|---|
| start an agent, ms | 67.9 | 65.5 to 75.7 | 5 |
| first chat of an agent, ms | 5.7 | 4.4 to 6.0 | 5 |
| next chat of the same agent, ms | 6.9 | 6.2 to 7.4 | 5 |
| prompt to the first piece of the answer, ms | 52.5 | 52.4 to 53.7 | 5 |
| messages for 1,000 pieces | 1,003 | the same | 5 |
| bytes for each piece | 329 | the same | 5 |

## About the costs

- The profiles are 10 seconds each from `perf` at 499 samples a second, one for each scenario. They count the function that was running, not who called it: the release build has no data for that. Shares can move by a few points between profiles.
- **Measured** means the share or number was measured. The link from a share to one line is measured only where the function itself is in the profile.
- Lines are those of the measured commit. Paths that begin with `rune-` are in Rune at the commit in `apps/rune/rune.pin`, under `crates/`.
- Nothing has been made faster yet.
