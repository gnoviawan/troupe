# Rune Crew live E2E

This directory holds the Crew live journeys run by `.github/workflows/rune-crew-e2e.yml`.

The job is intentionally a live end-to-end test, not a set of mocked view-model states:

1. `server-fixture.ts` starts the real `troupe-server` binary with a throwaway state directory and registers `tests/e2e/fake-longrun-agent.ts` as the only installed agent, with one project and one sub-agent profile that runs on it.
2. `run-crew-e2e.sh` starts the real `troupe-rune` desktop binary under Xvfb, attached to that server over loopback, with a throwaway app data directory.
3. `drive-crew.mjs` drives the running window through Rune's automation socket (`RUNE_DRIVE_SOCK`), clicking keyed controls or the centre of the element carrying the visible label. It does not use hard-coded coordinates.

The journey covers the Crew zero state, hiring, the member rail, the member chat and a deterministic fake-agent reply, Simple/Detailed, a group whose answer is unread until somebody looks at it, and whose two members hand work to each other (the hand-off limit, a request in a turn, a hand-off that waits while the crew is paused, and one outside the group), pause/resume, let-go confirmation, the suggested-id retry after rehiring a let-go name, an event routine on a fake app, the 390×844 phone-width member list and chat, and Crew inside Code: the section's menu, a hire from a job and from a profile, the Crew page, and the same tabs after an app restart.

The app cannot make an event routine yet. `event-routines.ts` asks the host for two of them on `fake-app.ts`, a small MCP server: one counts ("Not yet today") and one fails its first check, which comes within half a minute. A real new item would take the host's shortest cadence, five minutes, so no run is waited for.

The drive turns Ana from Quiet to Suggest in About → Initiative, which asks for something to look at first, and picks a list of the fake shop. A member's ideas come from looks that take a quarter of an hour, and the fake agent may not look. `ideas.ts` puts two ideas in the isolated server's store instead; the drive starts one, reads the reply in the chat, and puts the other away and back. On a host without crew initiative the step is skipped and `summary.md` says so.

Near the end Ana asks five times to read ROLE.md in her own folder (`[ASK:permission-read]`), and the drive says yes on each card. Today then asks if she should do it without asking, the drive says yes, and the sixth request goes without a card and is counted under Done without asking. The drive stops the rule from that row's menu and looks at it in About → Initiative. The driver cannot scroll, so the phone's page of the same rows is shot by the snapshot scenes only. The step comes after the phone pass, which needs Settings → Approvals without a rule.

After it, `run-crew-e2e.sh` stops both processes and starts a second server (`E2E_FIRST_RUN=1`, one port up, with no project and no profile) and a second app, each with its own data folder. `drive-crew-first-run.mjs` goes from the welcome screen to a hired crew: Crew, the fake agent, a sentence for Crew Master, one person switched off, the hires, Open Crew. The runner then restarts the app and the script checks that onboarding stays away. Either drive failing fails the job.

## Until it is done, and skills

A third server and app (two ports up) run `drive-crew-until-done.mjs`. The fixture registers the fake agent twice there (`E2E_SECOND_AGENT=1`), so that a teammate can get another AI. What the AI does is in `tests/e2e/fake-crew-turns.ts`: `[JOB:suppliers]` in a message ends the answer at 2 of 5 and calls `crew_until_done`, the rounds that the host begins need no marker, `[LEARN:invoices]` and `[FOLLOW:labels]` save and open a skill, and `[TOLD:words]` answers whether the host ever said those words to that chat.

The journey has five parts: a job until it is done (with a message in between and an app restart between two rounds), a job that is stuck, Stop in the chat while a sub-agent of the round works, the skills of an own chat, and a group that keeps to itself. A part that fails is told of in `summary.md` and the next one still runs. The rounds of a job have 5 s between them, so a step that needs that gap must not take a slow picture first: `snapSettled`, not `snapStill`.

## Before a mail or money goes out

A fourth server and app (three ports up) run `drive-crew-check.mjs`. `check-apps.ts` installs two apps there as the app's own settings do: Mail and Bank, both `fake-office.ts`, a small MCP server that notes what it really sent in `check/sent/mail.jsonl` and `bank.jsonl`. That is how the drive tells "sent" from "not sent". Ana gets both on the page Apps.

What the AI does is in `tests/e2e/fake-check-turns.ts`. A turn goes by words of the message and needs no marker, and a wrong address must not stand in a message of the drive, because what a person writes is known from then on. The first AI asks for permission as Claude's adapter does, Fake Second as Codex's does (`ASKS_LIKE=codex` in `server-fixture.ts`).

The journey has nine parts: an address with one letter more, Ask Ana to check, a saved rule, another account and ten times the sum, the same card in a group, on Today and in Code, the list of known addresses with Undo, an address that is new again after Remove, a chat that goes on with another AI, and Stop that reaches the teammate who was asked. The later ones need what the first one sent. A part that fails is told of in `summary.md`, its open requests are refused, and the next one still runs.

## Write with the crew from Telegram

A fifth server and app (four ports up) run `drive-crew-phone.mjs`. `fake-messenger.ts` stands in for the messenger: it speaks the methods of the Telegram Bot API that the host uses, keeps what comes in until the host confirms it, notes every call, and can answer 401, 409 or 429, break the line before or after it did something, or say nothing. The host does not know that it is a stand-in. It gets the address from `TROUPE_TELEGRAM_STAND_IN`, which only a debug build reads and which only takes an address on this computer; `scripts/check-release-has-no-stand-in.sh` looks into each release for the name. The key is made up, and the real messenger is never asked.

`phone-lib.mjs` is the person with the phone: she writes and presses, and reads what stands in her talk. `phone-app.mjs` is the app and the server, and `phone-late-orders.mjs` has two of the parts. What a teammate does goes by words of the message (`tests/e2e/fake-phone-turns.ts`, and the mails of `fake-check-turns.ts`). SIGUSR2 to `server-fixture.ts` takes the server off and starts it again, and `age-messenger.ts` moves back what the host wrote down about the time, so no part waits ten minutes or a week.

The journey connects the phone and then has these parts: a message without a name, a question, a mail that is allowed on the phone (also when the line breaks right after the request and in the moment of Send), what has no yes there, a teammate who acts without asking, groups, a job and a routine, a server that was off with messages waiting, a contact that goes to another computer and a key that is refused, a quiet week after which the numbers begin anew, what is typed there and may decide nothing by itself (a new address, a template, a skill, a question of a teammate with a rule for commands), an order left there for a later routine until somebody saw it in Troupe, Stop and Disconnect, and a stranger who writes all the way through and gets nothing. `summary.md` has what stood on the phone under the pictures of each step.

## What a teammate made

A sixth server and app (five ports up) run `drive-crew-made.mjs`. What Bima makes is in `tests/e2e/fake-made-turns.ts`, by words of the message: real files in his own folder or in one that the person gave. Raka is asked for a file and a post by the second AI, which asks for permission as Codex does.

What leaves the app is caught by stand-ins, and each part looks at what really arrived:

- `posts-app.ts` is the app Posts. It notes a call as it comes in (`made/sent/asked.jsonl`), reads the picture four seconds later, and notes its SHA-256 (`posts.jsonl`). So the drive can change the file before the yes and after it.
- `fake-portal.py` is the window that asks where to keep a file, on a session bus of its own. It keeps every copy in `made/saved/`.
- A small `xdg-open`, first in the app's path, notes the address of a page. `made-web.mjs` opens that in the runner's own Chrome and Firefox, over WebDriver.

`tests/e2e/hostile-page.txt` is the page that Bima makes. It asks a server of `made-web.mjs` for something in every way a page can, wants Troupe's own things, and leads its tab away. `hostile-plain.txt` does what plain HTML can without a script. The server counts requests, calls, who only connects, and questions for a name (on GitHub's runner, whose names below `made.internal` go there). The same pages without Troupe around them run first, and must reach that server: only then does it say something that nothing comes when Troupe shows them. In Chrome the scripts run, in Firefox they may not, and a line over the page says so. A last step looks at the header that Chrome gets over plain http at a network address, as a phone in the house has it. The page with the header is opened first there, because the calls of the one without it go on for a while after it is left.

The journey has nine parts: an invoice (open, keep, changed, changed while it is open, another name, gone), pictures with a folder and a table, groups, a post with a picture that is swapped before the yes and after it, a post in Codex's shape, a folder of the person, the page, the rows after an app restart, and thirty answers.

`tests/e2e/made-answers.json` has those: made up in the manner of real AIs, in four languages, each with the files that such a turn leaves and the rows a person would look for. `made-answers.md` has what the host found beside it. The part doesn't fail when they differ, because five differ today: a script that the answer names and a draft that it doesn't wait behind "1 more file", and a note that nobody asked for has a row.

## A group: a routine, a reply, and who answers

A seventh server and app (six ports up) run `drive-crew-group.mjs`. Ana leads two groups with the same two people in them, so that what goes to Bo did not get there by itself, and what is for one group would show in the other. The fake agent notes each prompt it gets in `group/asked.jsonl`, with the folder of the teammate who got it (`ASKED_LOG`). So the drive compares what stands on screen with who was really asked. `[FAIL]` in a message ends the turn with an error, until the host says that the teammate tries it again.

The journey has four parts:

- A routine is made on the group's page and read back after an app restart, there and on Schedule. Run now brings one answer from Bo, and nothing of it is in the other group or in anybody's own chat.
- One that starts by the clock, two minutes later, fails by the name of Ana, and Try again brings her answer.
- A reply to a message of Bo reaches him alone, and a press on the quote leads to that message.
- A message that names nobody (`group-hears.mjs`), in a third group that has Cici too. Everybody is asked, and `[FITS:<words>]` in the message says whose role it is for (`tests/e2e/fake-group-turns.ts`); the others pass. It fits one, two or nobody, who begins first ends last and stands last, one only reacts to the message, one makes a file and says nothing, somebody is mentioned, the person presses Stop, Bo works in his own chat, only Ana may answer, and the rows are the same after a restart of the server and the app. In Shop team a second message comes while both still read the first one, and each gets its own answer. The word with which a teammate passes comes in two pieces, and may be on screen in none of them, and neither may the sign of a reaction.

After most checks the drive asks the same check for something that is not so: another teammate, another group, another time. The step fails when the check says yes to that, and `summary.md` has what it said.

## The projects that the crew knows

An eighth server and app (seven ports up) run `drive-crew-projects.mjs`. `project-chats.ts` makes the projects Roastery and Cellar with chats in them. The crew gets to know Roastery alone, on its page. `projects/asked.jsonl` has what the host gave to Ana's AI with each prompt, so the drive reads there that the next one has the project with its chats, and that none ever had a word of Cellar. Take away, Undo, and a restart of the server and the app follow.

## Artifacts

The workflow drives the eight journeys in four jobs side by side, `crew,first-run,group`, `until-done,check,projects`, `phone` and `made`. Each job always uploads its own artifact, `rune-crew-e2e-<journeys>`:

- numbered PNG screenshots for every verified state;
- `summary.md` with the pass/fail status of each named step;
- `drive.log` with the driver commands and replies (large `tree` replies are omitted);
- `app-stdout.log`, `app-stdout-restarted.log` and `app-logs/` with the Rune process logs;
- `fixture.log` and `server/server.log` with the isolated server logs.
- `first-run-NN-*.png`, `first-run-drive.log`, `first-run-app-stdout.log`, `first-run-fixture.log` and `first-run-server.log` from the first-run drive; its steps are appended to `summary.md`.
- `until-done-NN-*.png` and the same logs with `until-done-` before their names, from the third drive; its steps are appended to `summary.md` too.
- `check-NN-*.png` and the same logs with `check-` before their names, from the fourth drive, and `check/sent/` with what the apps sent.
- `phone-NN-*.png` and the same logs with `phone-` before their names, from the fifth drive, `phone-messenger.log`, and `phone/sent/`. A part that fails leaves `failure-phone-part-N-talk.json`, with all that the stand-in saw.
- `made-NN-*.png` and the same logs with `made-` before their names, from the sixth drive, `made-chrome-page*.png` and `made-firefox-page*.png` from the browsers, `made-portal.log`, and `made/sent/`.
- `group-NN-*.png` and the same logs with `group-` before their names, from the seventh drive, and `group/asked.jsonl`.
- `projects-NN-*.png` and the same logs with `projects-` before their names, from the eighth drive, and `projects/asked.jsonl`.
- `failure-tree.json` and `failure-elements.txt` with the accessibility tree when a step fails (`failure-until-done-tree.json` and so on from the third drive).

The app's data dir is not uploaded: it holds the run's throwaway device key.

## Running it manually

CI is the supported gate. On a Linux checkout with the two binaries already built, the equivalent invocation is:

```bash
sudo apt-get install xvfb xdotool xclip mesa-vulkan-drivers
icd=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -1)
VK_ICD_FILENAMES="$icd" RUNE_CPU_FIRST=off xvfb-run -a -s '-screen 0 1500x1200x24' \
  apps/rune/e2e/run-crew-e2e.sh \
  src-tauri/target/debug/troupe-server \
  apps/rune/target/debug/troupe-rune \
  /tmp/rune-crew-e2e
```

`workflow_dispatch` runs the same workflow without opening a PR and accepts a `reason` input so the run records why it was started. Its `journey` input drives one journey alone: `gh workflow run rune-crew-e2e.yml --ref <branch> -f journey=until-done`. On a checkout `E2E_JOURNEY=until-done` before the runner does the same, and `E2E_JOURNEY=until-done,check` drives those two.

## How to add a flow

Every step of the main journey lives in `drive-crew.mjs`, one file, as a `step('name', async () => { ... })` block in run order. The helpers are in `drive-lib.mjs`, which the until-done, check, phone, made, group and projects journeys use too:

1. Drive with the helpers: `clickKey` for a keyed control (it clicks again while a row that is still moving covers the control), `typeInto` for a keyed field (it verifies the text landed), `keyPress` for a chord, `poll`/`pollGone` for an assertion, `snap` for the screenshot. The wire protocol is serde-tagged `cmd`: `tree`, `click` (by `key` or `x`/`y`), `type`, `key` (`name` + `mods`), `snap`. `tree` answers `{ elements: [...] }` where each element is `{ key, role, label, text, rect: [x, y, w, h], focused }`.
2. Assert on stable keys and labels, never pixel positions. Crew keys are in `apps/rune/crates/app/src/crew/` (`crew-member-{id}`, `crew-hire-save`, `crew-mode-Simple`, ...); a chat composer's field and send are `composer-chat-{sessionId}-field`/`-send`.
3. End the block with `return await snap('short-name')` so the artifact keeps `NN-short-name.png` in step order. Steps that can only be captured, not asserted, still snap; they fail only on a crash or a timeout.

When the Crew UI changes, update the keys and labels in `drive-crew.mjs`; nothing else in the lane depends on them.
