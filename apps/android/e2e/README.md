# Android E2E harness

The Android app runs end to end on an emulator against a real troupe-server. The server
uses the fake ACP agent and a seeded project. Each user journey is a Maestro flow in
`flows/`. The workflow is `.github/workflows/android-e2e.yml`.

## What runs

1. The workflow builds three things in parallel: a debug `troupe-server`
   (`--features standalone-server`), the staging APK (`:app:assembleStaging`), and an
   API 34 x86_64 emulator with KVM. The emulator settings match `android-perf.yml`.
2. `run-suite.sh` starts `server-fixture.ts` on the runner. The fixture does the following:
   - Starts the server on port 8188 with an empty state directory. The server cannot
     use the runner's GitHub login, because `GH_CONFIG_DIR` points at an empty
     temporary directory.
   - Registers the fake agent (`tests/e2e/fake-longrun-agent.ts`) and seeds two
     projects, `alpha-app` and `beta-service`, which has an icon in `public/favicon.svg`.
   - Seeds one chat in `alpha-app` named "Seeded chat from the fixture". It already
     has one answered turn.
   - Serves a small control API on `127.0.0.1:8190`. The flows call it from
     `runScript`, because the emulator shares the runner's network:

     | Call                                  | What it does                                                      |
     | ------------------------------------- | ----------------------------------------------------------------- |
     | `GET /state`                          | Host id and name, the projects and the seeded chat                |
     | `POST /pair`                          | Gets a fresh pairing link on `http://10.0.2.2:8188`               |
     | `POST /chats/create?prompt=P&project=ID&subdir=D` | Makes a chat in project ID (alpha-app without one) whose first prompt is P; `subdir=composer-row-e2e` gives it the fake's modes, model and effort options. A turn still running after 5 s, such as one waiting on a permission, keeps running |
     | `GET /chats`, `POST /chats/rename`    | Lists the host's chats, or renames one as another device would    |
     | `POST /chats/archive?sessionId=S&archived=1` | Archives a chat as the desktop does; `archived=0` brings it back |
     | `GET /chats/places`                   | The pins and the archive the host holds, and whether it has a layout for them |
     | `POST /server/restart?downMs=N`       | Kills the server, waits N ms, then starts it on the same state    |
     | `POST /server/stop`, `/server/start`  | Stops or starts the server                                        |
     | `POST /devices/ask?name=N`            | Another device pairs and waits: `{name, code}` with the digits it shows |
     | `POST /devices/standing?name=N`       | That device connects again: `{approval, access, refused}`         |
     | `POST /repo/write?path=P`             | Adds a line to that file of alpha-app, as an agent would          |
    | `POST /repo/check?title=T&committed=F&left=G` | Compares alpha-app's last commit (title, files) and its changed files on disk; a difference fails the flow |
     | `POST /skills`                        | Whether the server lists skills over the socket (`{listed}`). The `settings` flow then expects the Skills row, or expects none |
     | `POST /subagents?enabled=1&maxRunning=N` | The server's own subagent settings, `{enabled, maxRunning, maxDepth}`: once they are as asked, or after 5 s as they are then |
     | `POST /wait?ms=N`                     | Sleeps (Maestro has no sleep command)                             |
     | `POST /mark?flow=F&name=N`            | Adds a timestamp to `marks.jsonl` for the suite timers            |
     | `POST /gfx?action=reset`              | Runs `adb shell dumpsys gfxinfo <APP_ID> reset` on the runner, so frame stats start now |
     | `POST /gfx?action=dump&flow=F&name=N` | Saves `dumpsys gfxinfo <APP_ID>` as `F/gfxinfo-N.txt` and appends one summary line to `perf.jsonl` |
3. The app is installed, then each flow runs in its own directory. Every flow starts from
   a cleared app: it turns on "Allow plain LAN connections" in Settings, then pairs by
   code. Lane 10 leaves that setting off. The emulator reaches the host at `10.0.2.2`,
   so the server sees a loopback peer.
4. `summarize.py` writes `summary.md`, which becomes the job summary. It has one row per
   flow with PASS or FAIL, the suite wall time against 20 minutes, and the cold start
   to the workspace against 10 s.

## Run it for a branch

The workflow runs on every pull request to `feat/android` that touches `apps/android/**`.
To run it on any branch:

```sh
gh workflow run android-e2e.yml --ref <branch>                          # every flow but the picture tour
gh workflow run android-e2e.yml --ref <branch> -f flows="send stop"    # some flows
gh run list --workflow android-e2e.yml --branch <branch> -L 3
gh run download <run-id> -n android-e2e-screenshots -D evidence/
```

### The nightly that updates itself

`-f flows=self-update` runs `self-update.sh` on API 30, 34 and 36. It is no flow: it builds three versions of
the staging app, installs the first, and serves the next ones on the runner (`-Ptroupe.updateFeed`) the way the
nightly job publishes them. Nothing touches the phone while it waits for the second version. Its flows are in
`self-update/`, and `timeline.txt` in the artifact `self-update-api-<n>` says what happened when. A pull
request that changes the updater runs it on API 34.

### The picture tour

The `tour-*` flows photograph 57 of the design's 65 screens in dark and light, each as `<screen>-dark.png` and `<screen>-light.png`, with
data like the design's (`tour-world.ts`). They replace the data of the other flows, so a full round leaves them out. Run them by name and
only with each other, in any order: each starts with a fresh app that pairs again. `tour-connectors` needs the internet, for the catalog.

Keep a run under about 1350 s of flows. The job has 40 minutes, and before the first flow a slow package server can take 12 of them.
Measured: `tour-home` 582 s, `tour-decisions` 615, `tour-composer` 524, `tour-settings` 319, `tour-connectors` 481, `tour-chats` 872 and
`tour-tabs` 460. The last two together are at the limit, so each has its own run:

```sh
gh workflow run android-e2e.yml --ref <branch> -f flows="tour-home tour-decisions"
gh workflow run android-e2e.yml --ref <branch> -f flows="tour-composer tour-settings tour-connectors"
gh workflow run android-e2e.yml --ref <branch> -f flows="tour-chats"
gh workflow run android-e2e.yml --ref <branch> -f flows="tour-tabs"
```

The eight screens without a picture:

| Screen | Why |
| --- | --- |
| `home-a`, `home-long` | The question and the step in a row of Home need a server with #3682 |
| `s-conn2`, `s-signin` | The flow takes them, but only from a server with #3684, which can sign a phone in to a connector |
| `p-conns2` | The state of each connector in the composer needs a server with #3684 too |
| `c-voice` | The emulator has no voice |
| `s-lock` | The lock screen is not a screen of the app; `notifications` photographs it |
| `d-bug` | It shows a fault of the old app |

When #3684 is in:

- Take away the condition around `s-conn2` and `s-signin` (`flows/common/tour-connectors-screens.yaml`). With it, an app that wrongly
  calls the server too old stays green.
- The pages with connectors then try each one that is on, and the tour's have the real addresses of their services, since the pages show
  them (`CONNECTORS` in `tour-world.ts`). A loopback address would change the pictures. So the server has to answer for these services
  itself, or CI calls them. `s-conns` and `s-conn` also have to wait for the answer.

## Artifacts

| Artifact                  | Contents                                                                                                                                                                       |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `android-e2e-screenshots` | `shard-<n>/<flow>/<step>.png`: every `takeScreenshot` of every flow, all shards                                                                                                 |
| `android-e2e-logs`        | `shard-<n>/` per shard: `summary.md`, `results.tsv`, `suite-seconds.txt`, `marks.jsonl`, `perf.jsonl`, `server.log`, `fixture.log`, and per flow `<flow>/logcat.txt` (tag `TroupeConn`), `<flow>/report.xml` and `<flow>/maestro/` (Maestro's command log, failure screenshot and view hierarchy); `summary.md` at the top covers every shard |
| `android-e2e-*-shard-<n>` | The same, for one shard, as its emulator job uploaded it                                                                                                                       |

## Shards

The flows run on nine emulators at once, so each job stays under its 20 minute budget.
`shards.txt` says which job runs each flow, one line per flow: `<flow> <shard> <seconds>`.
The `plan` job turns it into the job matrix (`shards.py plan`). Each shard has its own
emulator, server fixture and fresh app install, so a flow should not depend on another
flow having run first. One exception lives in `shards.py`, and `balance` keeps it: chat-open
runs first on its shard, before any flow sends into the seeded chat (`RUNS_FIRST`). The
`Maestro flows summary` job merges every shard into one table and fails when any shard
failed or left no results.

- A job that runs out of its 40 minutes is cut. It still saves its pictures and logs, and the round
  is red: the table ends that shard with "the flows after these". The pictures of the flow that was
  cut are in the logs artifact, under `<flow>/maestro/`.
- Before the first flow `packages.sh` gives the runner's own package server two minutes. Then it asks
  Ubuntu's, for ten at most.
- A flow that `shards.txt` does not list still runs, on the shard with the fewest listed
  seconds, and the plan job warns about it. Only the picture tour does not (`BY_NAME` in `shards.py`).
- To rebalance after adding flows, download the logs artifact of a green run and run
  `python3 -I apps/android/e2e/shards.py balance shard-*/results.tsv > apps/android/e2e/shards.txt`.
- A dispatch with `-f flows=<names>` runs only those flows, in one job.
- `files-git` and `launch-worktree` never share a job: a new worktree leaves a `.gitignore` in
  alpha-app, and `files-git` counts the changed files there. Naming both stops the run at once, and so
  does a `shards.txt` with both on one shard (`APART` in `shards.py`). Start two runs instead.
- `notifications` sends a real push, so it needs the internet and Google's push service. It has
  an emulator of its own that may fail without failing the round (`OUTSIDE` in `shards.py`,
  `continue-on-error` in the workflow). A failure is a red job, a note in the summary and a
  warning on the run; without results the round fails, as for any shard. Look at it before a release. Run by name, `-f flows=notifications`, it
  counts like any other flow.

Each lane screenshot in `android-e2e-screenshots`:

| Lane | Flow             | Pass screenshot                    | Also                                                        |
| ---- | ---------------- | ---------------------------------- | ----------------------------------------------------------- |
| 1    | `pair`           | `pair/pair.png`                    | `pair/pair-cold-start.png`, `pair/settings-cleartext-on.png` |
| 2    | `host-select`    | `host-select/host-select.png`      | `host-select/host-select-sheet.png`                         |
| 3    | `chat-open`      | `chat-open/chat-open.png`          |                                                             |
| 4    | `send`           | `send/send.png`                    |                                                             |
| 5    | `stop`           | `stop/stop.png`                    | `stop/stop-running.png`                                     |
| 6    | `permission`     | `permission/permission.png`        | `permission/permission-asked.png`                           |
| 7    | `switch-project` | `switch-project/switch-project.png`| `switch-project/switch-project-beta.png`, `switch-project-sheet` (beta-service has an icon)                    |
| 8    | `resume`         | `resume/resume.png`                | `resume/resume-answered.png`                                |
| 9    | `reconnect`      | `reconnect/reconnect.png`          | `reconnect/reconnect-down.png`, `reconnect/reconnect-answered.png` |
| 10   | `cleartext-off`  | `cleartext-off/cleartext-off.png`  | `cleartext-off/cleartext-off-cover.png`                     |

Every flow that pairs also saves `<flow>/settings-cleartext-on.png`.

The `shell` flow runs right after `pair`. It covers the U02 shell: the tab bar, Settings
from the avatar, a chat that needs you, the header's picks, the one-line composer and back.
Its screenshots are `shell-home`, `composer-agent`, `tab-terminal`, `tab-files`,
`tab-github`, `tab-chats`, `settings-avatar`, `needs-you`, `needs-you-open`,
`needs-you-answered`, `show-beta`, `show-alpha`, `show-all`, `view-focus`, `view-projects`, `composer-typed`,
`composer-reply`, `back-chat`, `back-tab`, `back-exit` and `back-relaunch`. Its review video
is `shell/U02-review.mp4` in the logs artifact.

Flows after the lanes:

| Flow           | Covers                                                    | Screenshots                                                                                     |
| -------------- | --------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `chat-actions` | A chat's menu: Rename, Pin, Close and Delete; the default project (M4)  | see the flow's header comment                                                                   |
| `swipe-archive` | V22: a row swiped away on Home, Undo, the same from the chat's menu, and Unarchive from search; the host has each | `swiped`, `undone`, `menu-archived`, `search-archived` |
| `dead-ui`      | U01: a changed file opens its diff, a subagent opens as a chat, no row that does nothing | `diff`, `diff-next`, `subagent`, `subagent-back`, `more-sheet`, `switcher`, `drawer`; video `U01-review.mp4` in the logs artifact |
| `terminal`     | U07b: the Terminal tab opens a real shell in alpha-app's folder, takes keys, Ctrl-C, an output flood and the exit | `terminal-list`, `terminal-snapshots`, `terminal-new`, `terminal-hello`, `terminal-ctrl-c`, `terminal-flood`, `terminal-exited`, `terminal-actions`, `terminal-list-after`; videos `U07b-review.mp4` and `U07b-review-exit.mp4` and `terminal/gfxinfo-flood.txt` in the logs artifact |
| `chat-states`  | C1: a chat made on another device: its models in the chip and the Agent sheet, a markdown reply with a long URL, thinking, a failed turn, the idle strip, typing, and a JPEG attached from the photo picker | `states-markdown`, `states-markdown-2`, `states-agent-sheet`, `states-thinking`, `states-failed`, `states-strip-idle`, `states-composer-typing`, `states-attach`, `states-attach-sent`; video `C1-review.mp4` in the logs artifact |
| `sent-attachments` | R7: a photo sent with a prompt shows as a tile, is still there after leaving and reopening the chat, opens full screen and closes; one picked in the composer opens before it is sent; one sent without words | `sent-photo`, `sent-photo-reopened`, `sent-photo-open`, `sent-preview`, `sent-photo-alone` |
| `pictures`     | V57: an agent names a picture and a video by their paths in its folder before it has written them: the reason, then both without leaving the chat; the picture opens full screen and is saved, the video plays, and both are there when the chat is opened again; then a picture of 1.4 MB, which comes in many parts | `pictures-missing`, `pictures`, `picture-open`, `video-plays`, `pictures-reopened`, `picture-large` |
| `drafts`       | V08: a chat's words and photo and a project's words on Home come back after the app was killed; a sent message leaves none | `drafts-typed`, `drafts-back`, `drafts-sent`, `drafts-home`, `drafts-home-back` |
| `never-lost`   | V08c: the app is killed with words in the field, with two messages that wait, and with a chat that was sent while the computer was away: each is sent once or still there | `never-lost-typed`, `never-lost-queued`, `never-lost-paused`, `never-lost-sent`, `never-lost-away`, `never-lost-home`, `never-lost-started` |
| `steer`        | V08, V13: "Steer" puts a queued message into the running turn, which goes on | `steer-queued`, `steer-sent`, `steer-reopened` |
| `connect`      | U05: Welcome, pairing by link, the connected screen, a forced disconnect (strip after 10 s, recovered), 30 s out of reach (Home keeps its list), back online | `connect-welcome`, `connect-pair-code`, `connect-paired`, `connect-reconnecting`, `connect-recovered`, `connect-offline`, `connect-back`; video `U05-review.mp4` in the logs artifact |
| `devices`      | V33: a second device asks, the phone compares the code and approves it as View only, lets it make changes, removes it, rejects another, and makes a code for a new one | `devices-settings`, `devices-ask`, `devices-confirm`, `devices-in`, `devices-raise`, `devices-add` |
| `notifications` | V16: the Notifications page asks Android when a switch goes on; with the app's process gone and the screen off, a real push shows on the lock screen without the command; a tap opens its chat; with the lock screen switches on, the banner and the shade offer Review and Reject and nothing that allows, and Reject answers the agent; a phone with a PIN that hides content shows neither title nor command | `notif-page`, `notif-permission`, `notif-on`, `lock-screen`, `shade`, `opened`, `banner`, `shade-buttons`, `answered`, `lock-hidden` |
| `connectors-chat` | V04: a chat started on Home gets the host's connector that is on and that its agent can use, and opens again with the list as it is then | `connectors-chat`, `connectors-chat-reopened` |
| `connectors-composer` | V15: a connector turned off behind the composer's + does not reach the chat that starts next; turned on again in that chat, Restart chat gives it to it | `connectors-page`, `connectors-off`, `connectors-old-list`, `connectors-restarted` |
| `install-request` | V17: an agent asks to install a connector: declined, answered in your own words, and read and installed | `install-asked`, `install-typed`, `install-review`, `install-done` |
| `connectors-settings` | V31: a connector is added from the catalog after its review, turned off, removed and brought back with Undo; a link gets the same review | `conns-none`, `conns-catalog`, `conns-review`, `conns-list`, `conns-one`, `conns-removed`, `conns-link`, `conns-link-review` |
| `connector-sign-in` | V31: a sign-in at a fake provider in the browser comes back to the phone; the second time its address is pasted. A server from before #3684 cannot, and its page says so | `sign-in-needed`, `sign-in-page`, `sign-in-done`, `sign-in-paste`, `sign-in-pasted` |
| `launch-worktree` | V07: a chat starts in a new worktree from main, under a typed name, names its branch in the header, and the next chat's sheet lists that worktree with the chat that uses it | `launch-work-on`, `launch-name-worktree`, `launch-new-worktree`, `launch-worktree-chat`, `launch-worktree-listed` |
| `agents-accounts` | V32: Settings opens Agents (the fake agents are ready), Accounts and usage with the first step of adding one, and Subagents, where one more may work at once. The server is asked after each change, and it goes back to what it was | `agents-list`, `agents-accounts`, `agents-add-account`, `subagents`, `subagents-five`, `subagents-off`, `subagents-row` |

### Terminal flow

Each screenshot proves one step:

- `terminal-list` shows that the Terminal tab lists the project's terminals under "New terminal".
- `terminal-snapshots` shows that the Snapshots row opens the project's snapshots on this phone.
- `terminal-new` shows the New terminal sheet with Shell picked.
- `terminal-hello` shows that "Open terminal" spawned a shell and opened "Terminal 1" full screen
  with no tab bar. A tap on the output raised the keyboard and the extra keys, and `echo hello`
  printed `hello` on its own row.
- `terminal-ctrl-c` shows that "Ctrl" then `c` interrupted `sleep 300`. The tty echoed `^C`
  and the next command ran long before the sleep could end on its own.
- `terminal-flood` shows that `seq 1 40000` reached its last line.
- `terminal-exited` shows that `exit` ended the shell with code 0, with "Exited" and "Restart",
  and closed the keyboard.
- `terminal-actions` shows the exited terminal's actions sheet, with Restart and no Stop process.
- `terminal-list-after` shows that back returned to the list, which still lists Terminal 1.

The output node's text is the visible rows joined with newlines. The fixture's shell shows no
prompt, and each typed line shows twice (tty echo, then readline). So the flow matches a
command's output as a whole row, for example `(.*\n)?hello *(\n.*)?`.

The flood records frame stats. The flow calls `/gfx?action=reset` right before it types
`seq 1 40000`, and `/gfx?action=dump&flow=terminal&name=flood` once `40000` shows. The full
dump lands in `terminal/gfxinfo-flood.txt`. One line lands in `perf.jsonl`, with `totalFrames`,
`jankyFrames`, `jankyPercent` and `p50Ms`, `p90Ms`, `p95Ms`, `p99Ms`. The numbers are evidence,
not a gate:

- An adb failure answers 200 with `error` and is recorded the same way.
- The emulator renders with SwiftShader on the CPU, so the numbers compare runs of this
  workflow, not phones.
- Maestro reads the view hierarchy while it waits for `40000`, and those reads fall inside the
  window.
- Screen recording is off during the flood, because screenrecord encodes on the same CPU.

## Add a flow

1. Create `flows/<name>.yaml` with `appId: ${APP_ID}`. Start it with
   `- runFlow: common/workspace.yaml` to reach Home on a paired app, or with
   `- runFlow: common/paired.yaml` to pair a fresh install. Add
   `- runFlow: common/open-seeded-chat.yaml` to open the seeded chat with an idle
   composer. `common/home.yaml` returns to Home from a chat (a cold start reopens the last
   chat), and `common/delete-chat.yaml` deletes a chat by its row.
2. To drive the agent, send a prompt through `common/send.yaml` with a `PROMPT` env. The
   fake agent reads markers in the prompt:
   - `[REPLY:n]` replies with about n characters ending in `Replied to: <prompt>`.
   - `[DURATION:n]` keeps the turn running for n seconds.
   - `[ASK:permission]` asks a permission question with the options Reject,
     Always allow and Allow once.
   See `tests/e2e/fake-longrun-agent.ts` for the full list.
3. Take a `takeScreenshot: <step>` at each step you want as evidence. The file lands in
   `<name>/<step>.png` in the screenshots artifact.
4. Optional: list forbidden logcat lines in `flows/<name>.logcheck`, one extended regex
   per line. The flow fails if its `TroupeConn` log matches one.
5. Add a line for it to `shards.txt` (see Shards); an unlisted flow still runs, on the
   lightest shard. To run only the new flow, use `-f flows=<name>`.

Selector notes:
- Maestro text selectors are regular expressions. They match an element's whole text
  or content description, so use `(?s).*word.*` for "contains".
- Use the accessibility labels from the Compose screens. Home: "Search chats"
  (the ready marker), the header "<title>. <computer>, branch <branch>. Change" (it opens the
  sheet "Show": computers and projects; `common/show.yaml` picks there), "Settings" (the avatar), the tabs "Chats", "Terminal", "Files" and "GitHub", and the
  composer's "Start a task", its agent pill ("<model>. <effort>. <agent>", or "Default model.
  <agent>" while the model is not known) and "Start chat". A chat row
  reads "<title>, <status>, <project>, <what it does>, <time>": a tap opens it, a long press
  (`longPressOn`) opens its actions. In a chat: "Back", "Chat menu" (the chat's actions), "Message",
  "Send message" and "Cancel turn".
- Sheets draw in the app's window, so the screen under a sheet stays in the hierarchy.
  Pick a sheet row with `below: "<sheet title>"` when the screen behind shows the same
  label (a project is on Home's rows and in the sheet "Show").
- A `runScript` path is relative to the flow file. That is `scripts/…` in a lane flow
  and `../scripts/…` in a file under `common/`.
