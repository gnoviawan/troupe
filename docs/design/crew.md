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

**Schedule** shows today and the next seven days. A run takes the place of its slot. A routine with more than four slots in a day is one row, and one started by an event is one "All day" row under Today; a run that failed, was stopped or is still going always keeps its own row. Proposals to check come first, paused routines last. "All routines" lists them by member. The sentence box starts on the member last used on this device, and its picker keeps the text. In the routine dialog another member can be picked until the routine is turned on: the host never moves a routine, so the client saves a new one and then deletes the proposal, unless the proposal was turned on meanwhile. Then both stay, and a dialog still open goes back to the routine's own member.

**Activity** joins the approval ledger and the routine runs of the last seven days, newest first, at most 200 rows. Requests of Code chats are left out: they name no member. A request or run of someone who left is "A past teammate". An unanswered request that ended is "Leo's request to … ran out", under All only. A failed run "didn't finish", and its second line says why. A rule is named only when it was made before the request; otherwise the row says "Without asking".

The host lists at most 100 runs and 50 resolved requests, Code chats' included. When that may leave out part of what a page shows, Activity and Schedule say "Shows the last …", counts read "3+" or "At least 3", and an empty segment speaks only of what was listed. A full list that reaches back past the page's days is not cut, and nothing is said. A host without the ledger shows runs only, and one without routines shows requests only.

On a phone both pages sit under the shell's header and above its tab bar. Schedule has a tab; Activity is a row in the list the Crew tab opens. Both pages read when they open, never at boot. Snapshot scenes: `crew-schedule`, `crew-schedule-all`, `crew-schedule-empty`, `crew-activity`, `crew-activity-needs-you`, `crew-activity-failed`.

## Groups

A group is two or more members who share one chat. The rail lists groups with the faces of their first two members, the lead first. "New group" is off while the crew is read-only, on a view-only device, and until the crew has two members; its help says which. The form asks for a name, who is in it, who answers a message that mentions nobody, how many hand-offs members may make before they ask, and whether they ask before they act.

**About this group** opens from the group's page and is not a page of its own in the saved place, so a restart opens the conversation. Every control there saves on its own and shows at once. Presses made while a save is on its way go out together after it. A refusal puts the control back and says why. What everyone in the group knows (8 KiB) saves only on Save: a change from another device never replaces words being typed, and unsaved words stay with their group while the user looks elsewhere.

The client makes a group's id from its name and numbers it when it is taken. An edit sends the whole group back, unknown fields included. An odd group in the host's view is read as far as it can be and never hides the crew. A host that lists groups without `approvals` does not know that setting or archiving, so neither is offered there.

An archived group leaves the rail for the "Archived" row under it, which opens the list to bring one back. Deleting asks first, then turns the group's controls off until the host answers: the host adds a group it is sent and does not have, so a late change would bring it back. A group that was open and is gone, deleted here or elsewhere, gives way to Today. Letting a member go names the groups they leave, and the ones nobody leads after that.

When a group asks first but a member's agent is in a mode that never asks, About this group names that member. It can only tell from a mode the crew record holds; an agent on its own default is not named.

Groups arrive with the crew. Nothing is read for them at boot. Snapshot scenes: `crew-group-new`, `crew-group-about`, `crew-group-empty-rail`.

## Shortcuts

Ctrl+Shift+1 opens Code. Ctrl+Shift+2 opens Crew. Cmd replaces Ctrl on macOS.

Ctrl/Cmd+1–9 without Shift already pick projects, so the workspace switch uses Shift. Those chords are unused on the desktop, web, and macOS default shortcut maps.

The same switch is on the menu that opens from the Troupe mark at the top-left of the rail. A collapsed Code rail with no traffic lights still shows the expand control in the mark's place; the shortcut still switches. On a phone, Code's drawer has an Open Crew row, and Crew's rail is the drawer, which the Crew tab opens. Today's phone header has the same mark and menu. A chat and the hire form take the whole phone screen: one header with a way back, and no tab bar.
