# Speed baselines: Rune and troupe-server

The first speed numbers for the Rune desktop app and `troupe-server`, measured on 2027-01-01. Tracked by #3015 (unit P4.0).

> **Provisional.** The first version of this page was measured while the provider of this virtual machine held it to 30 % of its processors, for 24 hours. Everything was two to three times too slow. The numbers below come from the hours after that (12:30 to 17:20), before the limit came back. They're right as far as we know, but most come from 1 to 3 runs. Repeat the full set before quoting them as "before", and compare builds only in turns, on the same day.

- **Build**: the nightly release 0.8.13, commit `cf50e1e0513a7a339bc45433d9e99bffc73b71af`. Nothing was built for this.
- **Machine**: a virtual machine with 4 cores (AMD EPYC 9354P) and 15 GB of memory, Linux 7.0, Node 26.10. It's shared with other work.
- **Screen**: Xvfb, a window of 1200x800. There's no graphics card: Mesa's `lavapipe` draws on the processor.

## What the numbers show, and what they don't

- **They show** what the app and the server cost on this machine, and whether a later build costs more or less on the same one.
- **They don't show how fast Troupe feels on a real computer.** Drawing on the processor takes 1.2 to 3 of the 4 cores and holds the app at 25 to 47 frames a second. Chat and project switches take about 2 such frames, so they mostly show the missing graphics card. A start may be slower for the same reason.
- **Software GPU** is the time of the `llvmpipe` threads. On a computer with a graphics card it falls away, so it has its own row. The app's own work is the row **app**.
- **The tool is part of the app's number.** While the live driver is connected, the app copies its element tree after every frame. That was about a fifth of the app's CPU in `stream-storm` and a quarter in `project-switch`, and nothing we could see in `idle` and `pty-flood`. Later runs carry the same cost, so comparisons hold.
- **Accessibility is off.** The toolkit starts the app without the desktop session. When a screen reader or another program turns accessibility on, the app needs about 1.4 to 1.6 times the CPU while chats stream.
- These last two factors were measured while the machine was limited.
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

- Each run waited until the load was below 2 for 30 seconds. During a run the load says nothing, because the software GPU alone raises it above 2. So two things are checked: the processor time of all other programs (at most 125 % of a core; the X server and the samplers alone take up to 110 %) and **steal**, the time the machine's host gave to others (at most 20 % of a core). `baseline-table.ts` leaves out runs above either.
- Steal was recorded from the second version on. For two of the three `idle` and `stream-storm` runs it comes from the system log instead (`sar -u`, 1 to 2 % of the machine).
- The limit began both times after hours of nearly full load. That heavy builds cause it is a guess. Check `sar -u` before a series.
- p50 and p95 are over the runs, one value a run, so with 5 runs p95 is the highest. For latencies they are over every single one. **Range** is the spread: lowest to highest.
- CPU is in percent of one core. Memory is PSS. "While it runs" is the scenario's main part, "measure" the calm window after it, in which the tool sends the app nothing.

## Start and idle

| Metric | p50 | Range | n |
|---|---|---|---|
| first start with an empty folder, to the project list, ms | 1813 | 1762 to 1983 | 5 |
| later start, to the project list, ms | 395 | 369 to 452 | 7 |
| idle: app, CPU % | 11.5 | 11.1 to 12.1 | 3 |
| idle: software GPU, CPU % | 302 | 299 to 305 | 3 |
| idle: server, CPU % | 0.4 | 0.3 to 0.4 | 3 |
| idle: frames a second | 28.2 | 26.8 to 28.5 | 3 |
| idle: app memory, MB | 202 | 202 to 221 | 3 |
| idle: server memory, MB | 66.6 | 66.4 to 66.9 | 3 |

Costs:

1. **The glow on the start screen redraws for as long as it shows.** In one app, one after the other, the software GPU took 301 % of a core on the start screen and 6 % in a finished chat without the glow (measured). It's most of the cost here; what it costs a real graphics card is unknown. The timer is `FRAME_SEC` in `apps/rune/crates/ui/src/glow/mod.rs:26`, used at `glow/gpu.rs:167`. Settings open over it don't stop it (measured: 303 %), even where they cover it completely.
2. **The app's main thread, 4.8 % of a core** (measured). No single function stands out.
3. **Copying the finished picture to the X server** (measured, thread `WSI swapchain q`). It falls away with a graphics card (guess).
4. **The server fetches the MCP catalog at every start**, `src-tauri/src/server_main.rs:497`. It shows in the server's profile (measured), but the whole server takes 0.4 % of a core.

## stream-storm

4 agents, 8 chats, 20 updates a second each, a chat switch every 5 seconds.

| Metric | p50 | Range | n |
|---|---|---|---|
| chat switch, ms (p95 98) | 76 | 62 to 98 | 11 |
| start the first chat, ms | 552 | 498 to 689 | 3 |
| start one more chat under load, ms (median of a run) | 567 | 539 to 620 | 3 |
| while it runs: app, CPU % | 56.8 | 56.3 to 58.4 | 3 |
| measure: app, CPU % | 60.3 | 60.3 to 61.7 | 3 |
| while it runs: software GPU, CPU % | 144 | 128 to 145 | 3 |
| while it runs: server alone, CPU % | 7.3 | 6.5 to 7.7 | 3 |
| while it runs: server with its agents, CPU % | 11.0 | 10.2 to 11.4 | 3 |
| while it runs: frames a second | 28.8 | 26.4 to 30.3 | 3 |
| while it runs: gap between frames, p95 of a run, ms | 45 | 44 to 50 | 3 |
| measure: app memory, MB | 289 | 289 to 315 | 3 |
| measure: server memory, MB | 88.9 | 88.4 to 110 | 3 |

One chat switch in one of these runs timed out in the toolkit.

Costs, as shares of the app's main thread or of the server:

1. **Building the paint list, 13 %** (measured): `rune-runtime-paint/src/runtime/paint/build.rs:44` and `rune-runtime/src/runtime/motion/props.rs:154`.
2. **Turning the new view into nodes and layout, 12 %** (measured): `rune-runtime/src/runtime/commit/flatten/enter.rs:125` and `commit/apply.rs:60`.
3. **Memory allocation and copying, 17 to 23 %** (measured). It's spread thin: the largest single caller has 1.4 % ([`perf-targets.md`](perf-targets.md)).
4. **The server turns every update into a JSON tree before it writes it out**, `src-tauri/src/web/sink/mod.rs:631`. It looked like a cost in the profile, but all trees and copies of one update take 5 µs of the 400 to 600 µs the server spends on it (measured).
5. **The server opens the chat's log file anew for every record**, `src-tauri/src/acp/session_persistence/writer.rs:371`. This isn't a cost worth work: without a profiler a record takes about 80 µs (opening 25, writing 18, sleeping and waking about 20), 1.3 % of a core at this pace, and keeping the file open safely makes it only 1.2 times faster (measured). The first version of this page named 11 % of the server's time; that share came from the profiler.

## project-switch

3 projects with a streaming chat each, shown in turn 20 times.

| Metric | p50 | Range | n |
|---|---|---|---|
| project switch, ms (p95 111) | 73 | 52 to 196 | 60 |
| while it runs: app, CPU % (with the tool's own requests) | 65.2 | one run | 1 |
| measure: app, CPU % | 54.3 | one run | 1 |
| while it runs: software GPU, CPU % | 128 | one run | 1 |
| while it runs: server alone, CPU % | 4.6 | one run | 1 |
| while it runs: frames a second | 27.5 | one run | 1 |
| while it runs: gap between frames, p95 of a run, ms | 51 | one run | 1 |
| measure: app memory, MB | 332 | one run | 1 |
| measure: server memory, MB | 96.9 | one run | 1 |

Costs, as shares of the app's main thread or of the server:

1. **Turning the new view into nodes and layout, 15 %** (measured): `commit/flatten/enter.rs:125` and `commit/apply.rs:60`, as above.
2. **Building the paint list, 11 %** (measured): `paint/build.rs:44`, as above.
3. **Memory allocation and copying, 14 %** (measured), callers unknown.
4. **Waiting for frames.** At 27 frames a second a frame takes about 36 ms, so most of the 73 ms is two frames (guess, from the two numbers).

## pty-flood

3 terminals with 200 lines a second each, then one burst of 20,000 lines.

| Metric | p50 | Range | n |
|---|---|---|---|
| a terminal answers a request under the flood, ms (p95 44) | 14 | 1 to 57 | 174 |
| burst: all lines read and answered, ms | 407 | one run | 1 |
| burst: MB a second | 6.5 | one run | 1 |
| while it runs: app, CPU % | 34.5 | one run | 1 |
| while it runs: software GPU, CPU % | 199 | one run | 1 |
| while it runs: server alone, CPU % | 6.4 | one run | 1 |
| while it runs: received by the app, KB/s | 253 | one run | 1 |
| while it runs: frames a second | 47.0 | one run | 1 |
| measure: app memory, MB | 361 | one run | 1 |
| measure: server memory, MB | 70.7 | one run | 1 |

Costs:

1. **Terminal output travels as a JSON list of numbers**, `data: Vec<u8>` in `crates/troupe-protocol/src/terminal.rs:129`, sent at `src-tauri/src/web/terminal_ws.rs:1102`. The terminals wrote 84 KB/s and the app received 253 KB/s, three times as much (measured).
2. **The app reads each such message in two steps**, `apps/rune/crates/client/src/terminal.rs:572`: first into a general form, then it tries the kinds of message in turn (`untagged`, `terminal.rs:215` in the protocol). A 64 KB message takes 8 ms, and 0.84 ms when it's read in one step (measured).
3. **The server spends about 140 µs and 5 wake-ups on every message**, whatever its size (measured without a profiler). A terminal sends one as soon as 4 ms after the last, `FLUSH_INTERVAL` in `src-tauri/src/pty/manager/types.rs:13`, so here every line is a message of its own. The first version of this page named 54 % kernel time, which came from the profiler.
4. **Text and paint list in the app, 8 % and 10 % of the main thread** (measured): `rune-text/src/atlas/glyph_emit/replay.rs:59` and `paint/build.rs:44`.

## soak

2 agents with one chat each, 10 updates a second, for 10 minutes, with a chat switch every 2 minutes.

| Metric | Value | n |
|---|---|---|
| chat switch, ms (p50) | 99 | 1 |
| while it runs: app, CPU % | 47.6 | 1 |
| measure: app, CPU % | 50.6 | 1 |
| while it runs: software GPU, CPU % | 131 | 1 |
| while it runs: server alone, CPU % | 1.3 | 1 |
| while it runs: frames a second | 28.5 | 1 |
| while it runs: app memory, MB | 306 | 1 |
| measure: app memory, MB | 308 | 1 |

In its start phase the host took 27 % of a core away, later 8 % at most, so `baseline-table.ts` leaves this run out.

Costs, from a profile after 5.5 minutes:

1. **Building the paint list, 12 %, and nodes and layout, 10 %** (measured), at the lines named above.
2. **Memory allocation and copying, 17 %** (measured), spread thin.
3. **The length of the answer** adds about 9 µs to an update for each KB (measured, [`perf-targets.md`](perf-targets.md)).
4. **The server's log writer** looked like 12 % of the server's time in the profile. Measured without a profiler it's no cost worth work, see `stream-storm`.

## rune-soak

The release pair for 10 minutes with a prompt every 2 minutes and one terminal. It passes when memory changes by less than 10 % after minute 5.

| Run | App at 5 min, MB | App at 10 min, MB | Server at 5 min, MB | Server at 10 min, MB | Result |
|---|---|---|---|---|---|
| 1 | 303 | 302 | 78.8 | 79.2 | pass |
| 2 | 307 | 306 | 78.6 | 79.0 | pass |
| 3 | 303 | 302 | 79.1 | 79.6 | pass |

- All 15 prompts were answered. Ten minutes say nothing about hours. The machine was limited during these runs; that it leaves memory alone is a guess.
- An earlier run failed with 29 % **less** memory. The app and the server shrank in the same minute, and the machine was using swap, so the system probably moved their memory out (guess). The rule counts a fall like a rise.
- This scenario records memory only, so it has no costs of its own. Its work is a lighter `soak`.

## Server alone (`agent-latency`)

One agent at 200 updates a second for 5 seconds, without an app. The machine was limited, but this test needs little of it; a repeat gave 5 to 10 % higher times for starting an agent.

| Metric | p50 | Range | n |
|---|---|---|---|
| start an agent, ms | 67.9 | 65.5 to 75.7 | 5 |
| first chat of an agent, ms | 5.7 | 4.4 to 6.0 | 5 |
| next chat of the same agent, ms | 6.9 | 6.2 to 7.4 | 5 |
| prompt to the first piece of the answer, ms | 52.5 | 52.4 to 53.7 | 5 |
| messages for 1,000 pieces | 1,003 | the same | 5 |
| bytes for each piece | 329 | the same | 5 |

## About the costs

- The profiles are 10 seconds each from `perf` at 499 samples a second, one for each scenario, taken while the machine was limited. Shares hold better than absolute times. They count the function that was running, not who called it: the release build has no data for that. Shares can move by a few points between profiles.
- **`perf` itself inflates threads that sleep and wake often.** In the server's log writer, 37 to 51 % of the samples were `perf`'s own work at each thread switch, and a record rose from 80 to 125 to 143 µs while it was attached. Don't trust the kernel shares of such threads on this page. The server's files were also in `/tmp`, which is memory on this machine, so no number here includes a disk.
- **Measured** means the share or number was measured. The link from a share to one line is measured only where the function itself is in the profile.
- Lines are those of the measured commit. Paths that begin with `rune-` are in Rune at the commit in `apps/rune/rune.pin`, under `crates/`.
- Nothing has been made faster yet.
