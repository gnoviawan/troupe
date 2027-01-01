# Speed targets: Rune and troupe-server

What each number of [`perf-baselines.md`](perf-baselines.md) should become, what limits it, and the work in order. Tracked by #3015 (unit P4.1), measured on 2027-01-01.

- **A target of 100x only where the gap is waste**: work nobody sees, work done twice, or a wasteful format. Everywhere else the target is the measured ceiling.
- **Measured** means we ran it. **Worked out** means it follows from measured numbers. **Guess** means neither.
- CPU is in percent of one core. Nothing has been changed yet.

## The short version

1. The largest waste is **drawing that nobody sees**: the start screen's glow behind settings (3 cores on a software GPU), and the whole window redrawn for one small spinner (2 cores).
2. The largest gap in code is **reading terminal output**: 8 ms for 64 KB that could take 0.05 ms.
3. **The server has no hot spot while chats stream.** It spends 400 to 600 µs on an update, mostly in small pieces around waking up.

## Targets

### Start screen (`idle`, `launch`)

| Metric | Baseline | Target | Why, and what limits it |
|---|---|---|---|
| software GPU, glow covered by settings | 303 | 6 or less | Waste: nobody sees it. 6 is what a resting chat costs (measured) |
| software GPU, glow visible, no graphics card | 302 | 6 or less | One still picture, as with reduced motion. React draws no glow without a WebGPU adapter |
| app | 11.5 | 2.5 or less | What the app takes at rest (measured). Holds where the glow rests |
| server | 0.4 | no target | Nothing to win |
| memory: app 202 MB, server 67 MB | | no target | Not looked into yet |

### `stream-storm` and `soak`

| Metric | Baseline | Target | Why, and what limits it |
|---|---|---|---|
| app, `stream-storm` | 57 | 40 | Half the frames (unit 2). A frame costs the main thread 2.0 ms, and an update to the visible chat 7.5 ms on top (measured). That 7.5 ms is the ceiling for now: it's spread over hundreds of functions |
| app, `soak` | 48 | 35 | The same |
| extra time for each KB of a long answer | 9 µs | 1 µs | Waste: the whole answer is read again for every update |
| drawing after a long answer ends | 60 s for 31,000 points | 0.25 s | Waste: 240x. React folds in 250 ms |
| server alone, `stream-storm` | 7.3 | 7.3 | The ceiling. See "Checked and left alone" |

The app's two targets are worked out, not tried.

### `pty-flood`

| Metric | Baseline | Target | Why, and what limits it |
|---|---|---|---|
| reading a 64 KB message in the app | 8 ms | 0.06 ms | Waste: 100x and more (measured) |
| received by the app, KB/s | 253 | 125 | Base64 is 4/3 of the raw size, and each message carries about 75 bytes around it |
| burst of 20,000 lines, ms | 407 | 100 | Reading alone takes about 340 ms of it (worked out). Then the terminal and the program set the pace (guess) |
| server alone | 6.4 | 3.5 | Half the messages at a quarter of the rate (measured beside it: 8.4 down to 4.2). 140 µs a message is the ceiling |

### `project-switch`

| Metric | Baseline | Target | Why, and what limits it |
|---|---|---|---|
| app, measure window | 54 | 38 | Like `stream-storm` (worked out) |
| server alone | 4.6 | 4.6 | The ceiling, as above |

### `rune-soak`

| Metric | Baseline | Target | Why, and what limits it |
|---|---|---|---|
| memory change in 10 minutes | under 1 % | under 10 % | The rule of the scenario. Hours haven't been tested |

### No target here: the graphics card decides

Chat switch (76 ms), project switch (73 ms), starting a chat (567 ms), frames a second, the gap between frames, and every row "software GPU" apart from the ones above. The two start times (0.4 s, first start 1.8 s) probably belong here too (guess).

They need **a real computer with a graphics card and a screen**, best of all two: a common laptop (built-in graphics, 60 Hz) and one with 120 Hz or more. It shouldn't be a rented virtual machine.

## The work, in order of expected gain

Each unit is meant to be one PR.

| # | Unit | Now | After | How sure |
|---|---|---|---|---|
| 1 | **Let the glow rest when nobody can see it, and on a software GPU** | 303 % | 6 % | both ends measured |
| 2 | **Draw movement that runs by itself at 30 frames a second, and slower without focus** | 59 frames a second, 194 % software GPU, main thread 12 % | 30 frames, about 100 %, 6 % | worked out |
| 3 | **Read terminal messages in one step** (app only) | 64 KB: 8.0 ms; 120 bytes: 7.8 µs | 0.84 ms; 1.7 µs | measured |
| 4 | **Fold a finished answer in a fixed time** | 60 s at 2 cores for 31,000 points | 0.25 s | start measured |
| 5 | **Send terminal output as base64 to apps that ask for it** | 64 KB: 226 KB, 0.84 ms after unit 3 | 87 KB, 0.05 ms | measured |
| 6 | **Collect terminal output for 16 ms instead of 4** | server 8.4 % | 4.2 % | measured with a program that writes that way |
| 7 | **Look at a long answer only once** | 100 KB: 0.9 ms an update | 0.1 ms | start measured |

### 1. The glow

What it does today (measured, software GPU):

| State | CPU % |
|---|---|
| visible | 301 to 306 |
| settings cover it completely | 303 |
| a project's settings lie over it | 306 |
| the window has no focus | 296 |
| another window covers Troupe, or it's minimized | 0 |

- **Nobody would see a difference** if it stopped behind the app's settings, which cover it completely.
- **On a software GPU** one still picture is enough. Rune tells the app which adapter it has (`Frame::adapter`, `rune-host/src/compose/effect.rs:75`).
- **Without focus** it's visible, so slowing it down is a choice for the product.
- The picture changes 30 times a second, but `Gpu::animating` (`apps/rune/crates/ui/src/glow/gpu.rs`) asks for a new frame every time. So a 120 Hz screen redraws the window four times for each picture (read in the code, not measured).

### 2. Movement that runs by itself

- A chat that works draws 59 frames a second for "Working…" and the spinner, even when no text arrives. One "Running" spinner in the sidebar costs about 2 cores of software GPU while the chat on screen rests (measured).
- Rune has the switches: `App::ambient_fps` and `App::unfocused_fps` (`rune-host/src/app/pacing.rs`). Troupe sets neither (`app_with` in `apps/rune/crates/app/src/lib.rs`).
- On a 120 or 144 Hz screen the gain would be four times or more (guess).
- **To decide first:** 30 frames make a spinner a little less smooth. Without focus there's no such question.
- **To check first:** whether Rune's cap also holds back the glow.

### 3 and 5. Terminal output

Microseconds for one message, as it is, and through the relay with encryption (measured, one thread):

| Output | Format | Host | App | Bytes | Host, relay | App, relay | Bytes, host to relay |
|---|---|---|---|---|---|---|---|
| 120 bytes | as now | 0.7 | 7.8 | 489 | 2.2 | 7.7 | 818 |
| | read in one step | 0.7 | 1.7 | 489 | 2.2 | 2.4 | 818 |
| | base64 | 0.3 | 0.3 | 237 | 1.6 | 0.8 | 482 |
| | binary | 0.02 | 0.04 | 154 | 1.3 | 0.6 | 451 |
| 4 KB | as now | 20 | 477 | 14,302 | 44 | 488 | 19,235 |
| | read in one step | 20 | 53 | 14,302 | 43 | 66 | 19,235 |
| | base64 | 4.1 | 3.3 | 5,541 | 14 | 8.3 | 7,554 |
| | binary | 0.07 | 0.08 | 4,130 | 11 | 9.0 | 7,519 |
| 64 KB | as now | 374 | 7,981 | 226,480 | 735 | 8,089 | 302,139 |
| | read in one step | 374 | 843 | 226,480 | 736 | 1,067 | 302,139 |
| | base64 | 94 | 51 | 87,461 | 230 | 149 | 116,780 |
| | binary | 1.4 | 1.2 | 65,570 | 181 | 125 | 116,746 |

- **Sizes that really occur** (measured with the server's rules): typing 1 to 80 bytes, a program that writes line by line 120, `git log` 1 to 8 KB, a large `cat` 42 to 64 KB.
- **Why today's reading is so slow:** `WebTerminalFrame` is `untagged`, so each number goes into a general form first, and then each kind of message is tried (`apps/rune/crates/client/src/terminal.rs`). Looking at `type` first ends that, without any change to what is sent. That's unit 3, and it helps with old hosts too.
- **Base64, not binary.** Over the relay both are the same size, because the relay puts everything into base64 anyway. Locally binary saves another 0.05 ms for 64 KB, but the app and the relay read text messages only.

**A compatible change** for unit 5 (not made):

1. The app adds one field to `attach`, such as `"output": "base64"`. An old host ignores fields it doesn't know there and goes on sending numbers.
2. A new host then sends this connection messages with a new `type` and a base64 field. An app that didn't ask never gets one.
3. The app reads both forms for good. The same goes for the saved output that `attach` sends back.
4. **`WS_PROTOCOL_VERSION` must stay as it is**: each side refuses any other number, so a new one would cut off old apps. Its comment asks for a new number on any change, so that sentence needs a decision.

### 4. Folding a finished answer

When a turn ends, its row folds up and the answer appears below it. Rune limits such a row to 960 points a second when it grows and about 460 when it shrinks (`caps`, `rune-core/src/growth.rs:56`). For an answer of 31,000 points the text slides past for 30 seconds, and the window goes on drawing for another 30 (measured). An answer of 3,000 points should need about 10 seconds (worked out). React takes 250 ms, so this is a bug as well as a cost.

### 6. Collecting terminal output

Three terminals, server alone, without a profiler (measured):

| Writes a second, each terminal | Lines a write | Server CPU % | µs a message | Wake-ups a message |
|---|---|---|---|---|
| 200 | 1 | 8.4 | 140 | 5.1 |
| 60 | 3 | 4.2 | 233 | 5.2 |
| 20 | 10 | 2.1 | 345 | 5.5 |
| 200 | 10 | 13.2 | 219 | 4.7 |

The price is per message, not per byte. The first piece after a pause goes out at once today and should go on doing so, so typing stays as quick.

### 7. Long answers

CPU of the main thread while one answer grows, 20 updates a second (measured, without the live driver):

| Length | Words only, one paragraph | With code and tables |
|---|---|---|
| 20 KB | 25 % | 22 % |
| 110 KB | 33 % | 20 % |
| 290 KB | 49 % | 24 % |
| 460 KB | 68 % | 29 % |
| 640 KB | 60 to 64 % | 32 % |

- **Yes, it grows with the length of the answer**, by about 9 µs for each KB and update with ordinary Markdown. But an update costs 7.5 ms anyway, so at 10 KB it's 1 %.
- **The number of messages in the chat** matters less: with tool calls between short messages the main thread went from 28 % to 36 % in 2 minutes.
- **Where** (share of the main thread at 550 KB): `shared_definitions` 13 % (`apps/rune/crates/ui/src/markdown/segments.rs`), rune-kit's search for "latex" and "math" 9 % (`may_have_math_fence`, `rune-kit-core/src/math/mod.rs:548`), `display_source` 6 % (`markdown/mod.rs`), the link scan 5 % (`apps/rune/crates/app/src/link_previews.rs`).
- **A cheap first step:** without `]:` in the text there are no definitions to look for. That takes 100 KB from 256 to 4 µs (measured).

## Checked and left alone

| What | Result |
|---|---|
| The server's JSON tree for each update (`web/sink/mod.rs`) | All trees and copies take 5.4 µs, writing it once would take 3.4. The server spends 400 to 600 µs on an update, so that's under 1 % (measured) |
| The chat log writer (`session_persistence/writer.rs`) | 80 µs a record, 1.3 % of a core at `stream-storm`'s pace. Keeping the file open safely gives only 1.2x (measured separately) |
| The server's 54 % kernel time under `pty-flood` | Came from the profiler. Without it the cost is the 140 µs a message above |
| The rest of an update in the server | The agent's thread 180 to 300 µs, the network threads 140 to 215, the log 70 to 100. No function stands out; each update wakes threads 4 to 5 times |
| Allocation in the app's main thread | 17 to 23 % with copying. The largest single caller, `troupe_app::poll`, has 1.4 %, the next 0.9 %. No unit |
| Chats that stream unseen | 1.9 million instructions an update against about 40 million for the visible chat (measured). Nothing wasted |
| A window at rest | 0.2 % of a core and no drawing (measured) |

## Before the first unit

- **Measure in turns**: old build, new build, old build, on the same day. The same build was two to three times slower in the morning than in the afternoon, because the provider limited the machine.
- **Look at steal first**: `sar -u`, or `machine.stealPct` in the toolkit's results.
- **Repeat the baselines** with five clean runs each. Today's are mostly one to three.
- Long builds and measurements don't belong on the same machine on the same day (guess, see the baselines).

Paths that begin with `rune-` are in Rune at the commit in `apps/rune/rune.pin`, under `crates/`.
