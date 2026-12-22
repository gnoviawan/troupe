# Crew

Crew is Rune-only. That is a written exception to the AGENTS.md parity rule: React gets no Crew UI in this program. Proof is Rune snapshot scenes (`crew-shell`, `crew-shell-phone`) and unit tests, not a React/Rune parity matrix.

## Two workspaces

Troupe has two workspaces that share one host:

- **Code** is the existing shell: projects, agents, terminals, git, and the tool strip.
- **Crew** is a second shell for the same host. It has its own rail (Today, members, groups, Settings) and a Today page. A chat opened from Today draws inside Crew with a synthetic chat tab. It does not add a Code workspace tab.

Switching keeps each workspace's place: the last Crew page, and the Code tab that was on screen.

Mode lives in Rune's client-local device record `crew/workspace`. It is not stored in `sidebar/layout`, `shell-layout`, or workspace tabs.

Members are not on the host yet. The shell draws `CrewMemberView` with an empty list and the zero-member states (Today: "Hire your first teammate", inert until hiring lands). Code chats that already need the user still appear on Today, because those flags already reach every socket.

## Schedule and Activity

**Schedule** shows today and the next seven days. A run takes the place of its slot. A routine with more than four slots in a day is one row, and one started by an event is one "All day" row under Today; a failed run always keeps its own row. Proposals to check come first, paused routines last. "All routines" lists them by member. The sentence box starts on the member last used on this device, and its picker keeps the text. In the routine dialog another member can be picked until the routine is turned on: the host never moves a routine, so the client saves a new one and then deletes the proposal.

**Activity** joins the approval ledger and the routine runs of the last seven days, newest first, at most 200 rows. The host lists at most 100 runs at once, and the page says so when it reaches that. A host without the ledger shows runs only, and one without routines shows requests only.

On a phone both pages sit under the shell's header and above its tab bar. Schedule has a tab; Activity is a row in the list the Crew tab opens. Both pages read when they open, never at boot. Snapshot scenes: `crew-schedule`, `crew-schedule-all`, `crew-schedule-empty`, `crew-activity`, `crew-activity-needs-you`, `crew-activity-failed`.

## Shortcuts

Ctrl+Shift+1 opens Code. Ctrl+Shift+2 opens Crew. Cmd replaces Ctrl on macOS.

Ctrl/Cmd+1–9 without Shift already pick projects, so the workspace switch uses Shift. Those chords are unused on the desktop, web, and macOS default shortcut maps.

The same switch is on the menu that opens from the Troupe mark at the top-left of the rail. A collapsed Code rail with no traffic lights still shows the expand control in the mark's place; the shortcut still switches. On a phone, Code's drawer has an Open Crew row, and Crew's rail is the drawer, which the Crew tab opens. Today's phone header has the same mark and menu. A chat and the hire form take the whole phone screen: one header with a way back, and no tab bar.
