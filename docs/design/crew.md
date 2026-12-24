# Crew

Crew is Rune-only. That is a written exception to the AGENTS.md parity rule: React gets no Crew UI in this program. Proof is Rune snapshot scenes (`crew-shell`, `crew-shell-phone`) and unit tests, not a React/Rune parity matrix.

## Two workspaces

Troupe has two workspaces that share one host:

- **Code** is the existing shell: projects, agents, terminals, git, and the tool strip.
- **Crew** is a second shell for the same host. It has its own rail (Today, members, groups, Settings) and a Today page. A chat opened from Today draws inside Crew with a synthetic chat tab. It does not add a Code workspace tab.

Switching keeps each workspace's place: the last Crew page, and the Code tab that was on screen.

Mode lives in Rune's client-local device record `crew/workspace`. It is not stored in `sidebar/layout`, `shell-layout`, or workspace tabs.

Members are not on the host yet. The shell draws `CrewMemberView` with an empty list and the zero-member states (Today: "Hire your first teammate", inert until hiring lands). Code chats that already need the user still appear on Today, because those flags already reach every socket.

## First run

A host with no projects opens on "How do you want to use Troupe?". Crew is picked; **Code** goes on to the three steps both clients share. This screen is Rune-only, part of the same exception: React still opens on "Welcome to Troupe". The Crew card says "Loading…" until the host sends its crew. A host that cannot hire turns the card off with its reason, and Code is picked.

Crew has three steps, drawn under a bar with the mark, "1 of 3" and Back:

1. **Connect the AI your crew thinks with.** The rows, actions and dialogs of Code's agents step in one card, with the account name beside a ready agent. An agent whose login the host cannot read says "Can't check sign-in". It can be picked, but the crew starts on one that is signed in for sure when there is one, and Continue waits while a sign-in check could still find it. "Set up later" goes to Crew's empty Today, because a hire needs an agent.
2. **Meet Nina.** She asks what the business is and what eats the day. A word table on the device (English and Indonesian) picks at most four people; no agent reads the answer, and the copy never says one did. An answer that names no job gets "Here's a common start." Hires go out one at a time and each row shows its own state. A refusal does not stop the rest. After a dropped or replaced link the row says it is waiting for the connection. The fresh crew is read before anything is sent again, and a resend keeps the member id, so nobody is hired twice.
3. **Give your crew their apps.** Who may use each app, then notifications and the phone, each shown only where it works.

The first hire writes `onboardingCompletedAt`, so closing the app after it never brings first run back. The path ends on Crew's Today.

On the first day Today offers ideas under "Or try". Each names the member whose job it came from. Pressing one fills the field, and the words go to that member until the field is empty. When that member leaves the crew first, the words stay and go to nobody: Send waits until the field is cleared.

A face the client picks, here, on the hire form or with Shuffle, is one that no member and nobody still being hired here has: a job's own face changes colour first, then character, when somebody already wears it. It is checked again as the hire is sent, in case somebody joined with it meanwhile. A face the user picked stays, a shuffled one included. Once every character is taken in every colour, only a detail differs.

Today with nobody hired asks the same question. Its answer opens the same people inside Crew, and Today comes back once they are hired.

Snapshot scenes: `crew-welcome`, `crew-welcome-code`, `crew-welcome-off`, `crew-first-ai`, `crew-first-ai-failed`, `crew-first-ai-installing`, `crew-first-meet`, `crew-first-suggested`, `crew-first-hiring`, `crew-first-apps`, `crew-first-apps-empty`, `crew-zero`. A phone draws the same scenes in a narrow window. The live drive is `apps/rune/e2e/drive-crew-first-run.mjs`.

## Crew inside Code

Code's rail has a Crew section: the title opens the Crew page, the chevron folds the section, and + adds. The page (who is on the crew, what needs you, what runs next, or how to start) and the New member form draw over the pane area. They are not tabs: the page lives in memory, no record knows it, and `workspace`, `sidebar/layout` and `shell-layout` stay byte for byte as they were. Opening any tab, the one under the page included, closes it. So do another project, Close Tab and a switch to Crew. A quick chat stays open under the page and shows again when it closes. A lost link does not close the page: it and a half-filled form wait for the new link, and a hire that turns out to have landed opens its member. A hire that lands after its page was left opens nothing and is a toast. The section's rows are one line each on a desktop, in step with the chats below. Under the members it lists the groups. A group, on the page or in the rail, and New group in the + menu open in the Crew workspace, where a group's conversation is. Going there from Code opens only that page, not the one that was last open in Crew, so nobody's agent starts for it. On a phone, Back on a member's or a group's page that was opened from Code says "Back to Code" and returns there, to the Crew page when that was open. The Members table counts today's routine runs, not chat turns, and its Settings opens Settings in the Crew workspace.

A hire starts from a job, a sub-agent profile or a blank role, in Crew too. A profile is copied, not linked: its agent, model and options, and its description as the role when none was typed. Its mode, and any option that decides what runs unasked, is copied only when it is known to ask first; the rest (`auto`, `acceptEdits`, allow everything, a mode this client does not know) is left out and the form names it. Then the form says what is true of the picked agent (`model::crew_asks`, the same names as the host's `approval_reach.rs`): for one that starts in a mode that acts unasked, a line under what it runs on. For any other it names only the setting ("This teammate is set to Ask me first"), because an agent's own settings decide the mode it starts in. The tag on the hire card and over the first chat reads Ask first only for a mode known to ask; else Set to ask first, Asks sometimes, Never asks or Just do it. `fromProfile` keeps where the member came from. Profiles are read when the choice opens, never at boot; a host that does not know the request or refuses it loses the choice, and any other failure can be tried again. In Code the form also sets Thinking (once a chat has shown the agent's levels), Before acting and Can ask.

After a hire in Code the first chat opens as an ordinary Code tab with the member's face, a card over the transcript, the "Hired" work row, and the member's face, name and time over each answer. Snapshot scenes: `code-crew-menu`, `code-crew-home-empty`, `code-crew-home`, `code-crew-hire-profile`, `code-crew-first-chat`.

## Schedule and Activity

**Schedule** shows today and the next seven days. A run takes the place of its slot. A routine with more than four slots in a day is one row, and one started by an event is one "All day" row under Today; a run that failed, was stopped or is still going always keeps its own row. Proposals to check come first, paused routines last. "All routines" lists them by member. The sentence box starts on the member last used on this device, and its picker keeps the text. In the routine dialog another member can be picked until the routine is turned on: the host never moves a routine, so the client saves a new one and then deletes the proposal at the revision it was opened on, unless the proposal was turned on meanwhile. Then both stay, and a dialog still open goes back to the routine's own member. When the proposal changed, or the host is too old to check the revision, it stays too and a note says "Remove the old one yourself". When the connection drops before the delete is answered, the next list says whether it landed: a proposal still there is deleted once more, and the note comes only if that goes unanswered too.

Run now and Try it now run the revision on screen, and nothing else. When the routine changed meanwhile nothing runs: the newest version opens with "This routine just changed". A host too old to check the revision runs nothing, and the client says so instead of asking again without it.

An event routine starts when something new shows up in an app. Its row and its panel say how often that was today ("6 times today", "Not yet today"), from the host's own count, and a run says how much was new ("3 new items"). It has no next slot, and none is claimed. While its app checks fail, a line under the count says why, with a warning colour on the icon only, and the button that helps: **Fix** opens the app to sign in again, or the member's Abilities when this device does not know the app; **Edit** opens the routine. An app that only did not answer gets no button. The same buttons stand on the failed run in Recent runs and in Activity, and from the panel over Code's Crew page **Fix** goes to the Crew workspace. The reason is in the routine's runs. When a member's other routines ran so often that their list no longer has it, the client reads that routine's own runs, on the member's page and in "All routines".

**Activity** joins the approval ledger and the routine runs of the last seven days, newest first, at most 200 rows. Requests of Code chats are left out: they name no member. A request or run of someone who left is "A past teammate". An unanswered request that ended is "Leo's request to … ran out", under All only. A failed run "didn't finish", and its second line says why. A rule is named only when it was made before the request; otherwise the row says "Without asking".

The host lists at most 100 runs and 50 resolved requests, Code chats' included. When that may leave out part of what a page shows, Activity and Schedule say "Shows the last …", counts read "3+" or "At least 3", and an empty segment speaks only of what was listed. A full list that reaches back past the page's days is not cut, and nothing is said. A host without the ledger shows runs only, and one without routines shows requests only.

On a phone both pages sit under the shell's header and above its tab bar. Schedule has a tab; Activity is a row in the list the Crew tab opens. Both pages read when they open, never at boot. Snapshot scenes: `crew-schedule`, `crew-schedule-all`, `crew-schedule-empty`, `crew-activity`, `crew-activity-needs-you`, `crew-activity-failed`, and for event routines `crew-routines`, `crew-routines-failing` and `crew-routine-sign-in`.

## Ideas and looking around

A member who may suggest leaves ideas, and **Ideas from your crew** on Today lists the ones nobody has answered, under what waits on the user. The words are a model's, so they are drawn whole and as plain text, with a word longer than the line broken over lines: no Markdown, no links, nothing behind "more". Start sends exactly the text on the row, and "Edit before starting" is the only way to send another. The host puts "Idea · <title>" above whatever is sent, so the edit dialog shows that line, fixed, over the field. The host never runs an idea nobody started. A phone has the desktop row in one column, with the buttons on their own line; there is no phone mockup of this list.

Start asks nothing and has no Undo, so no row may slide under a press that was meant for another one. New ideas go below the ones on screen. What became of an idea takes its row's place, at the row's height: "Leo is on it" with Open, "Put away" with Undo, "Already answered on another device", or "This idea is gone" when it ran out or its member was let go. That line leaves after ten seconds, but only while nobody is at the list: not while the pointer is over it, the keyboard's focus is in it, or a menu or the edit dialog is open, and not within ten seconds of the last touch in it, because a finger has no hover. Leaving Today ends every line. Rows can still move for reasons outside the list, such as a new approval above it, so Start ignores a press that went down on a row less than half a second after it came to its place. An idea that Undo brings back counts as just come, because its Start stands where Undo stood. A scroll does not count as a move. The keyboard is not held back: focus stays with its row.

A start whose answer the link lost is tried again under the same command id, so the member gets it once. If the person then answers again and the host says that the idea is starting or started, the row says what holds whoever started it: "Starting…" or "Leo is on it". Which state closed an idea comes from the refusal's `details.state`, never from its words. A start that the host refuses leaves the idea waiting, with the reason under it. When the member has to ask first and its agent cannot (`CREW_CANNOT_ASK_FIRST`), that is the host's own message, because it says what helps. A start that someone stopped in the chat says that it was stopped, not that the chat did not open. Ideas do not count in the Crew badge; the section shows its own number.

**Looking around** is the last block beside the page, or under the ideas on a phone. It has a line per member who is not Quiet: the last check, "Nothing new" once the host lists a look that ended with nothing, or a moon and why nobody looks now. The host sends nothing when such a reason ends by the clock, so the client ends it at its `until`. A failed check has no time beside it, because the host only keeps when a check last worked. A line opens the member's About page. The mockup's "is checking new email" is not drawn: the host does not say that a look is under way.

A started idea is one of the host's posts (`crew_posts`, see The group conversation), known by its turn id: `turn:idea-<ideaId>`, with `-<n>` behind it after n stopped starts. In the member's chat it is the marker "Idea · <title>" with its text under it, in Simple too, because the person started it. In Code it is the same post as a routine's: plain text, Copy, no Edit, no Retry on its answer, and Arrow Up skips it. An edited idea has the same turn id, so it is the same marker, with the person's words under it.

The `initiative` watch starts when Today opens, never at boot, and an older host shows neither block. Snapshot scenes: `crew-ideas`, `crew-ideas-starting`, `crew-ideas-notes`, `crew-ideas-menu`, `crew-ideas-edit`, `crew-ideas-hard`, `crew-looking-around` and `crew-idea-marker`.

## Apps

Crew Settings → Apps lists the host's MCP servers as apps. **Installed** shows what is in, **All** searches the MCP catalog; there are no categories, because the catalog has none. A card carries one state: On with the members who use the app, Add, Sign in again, or Off. A card shows the catalog's title. The registry keeps that title beside the server's saved name (`google-calendar`), and a server the user renames shows its own name. A card opens a side sheet with the sign-in and a switch per member, which edits that member's `mcpServers`.

The page is Crew's own. Which Settings page is open stays in memory, never in `crew/workspace`: an older build could not read a new page there. The catalog searches and polls only while this page or the MCP page of Settings is on screen, and never at boot. An open install or add dialog stays on screen when a shortcut switches to Code.

"Add an app" in a member's Abilities opens the page for that member. An app added from there, from the catalog, by link or as JSON, is switched on for them once the host has saved it. If the host refuses that change, the app stays, and the install dialog says so (for a link or JSON, a toast does). From the page itself, the last step asks "Who can use it?" with every switch off. The install dialog keeps the full consent review and puts the plan's facts in plain words above it. Snapshot scenes: `crew-apps`, `crew-apps-all`, `crew-apps-searching`, `crew-apps-empty`, `crew-apps-failed`, `crew-apps-sheet`, `crew-apps-connect`, `crew-apps-who`, `crew-apps-sign-in`.

## Groups

A group is two or more members who share one chat. The rail lists groups with the faces of their first two members, the lead first. "New group" is off while the crew is read-only, on a view-only device, and until the crew has two members; its help says which. The form asks for a name, who is in it, who answers a message that mentions nobody, how many hand-offs members may make before they ask, and whether they ask before they act.

**About this group** opens from the group's page and is not a page of its own in the saved place, so a restart opens the conversation. Every control there saves on its own and shows at once. Presses made while a save is on its way go out together after it. A refusal puts the control back and says why. What everyone in the group knows (8 KiB) saves only on Save: a change from another device never replaces words being typed, and unsaved words stay with their group while the user looks elsewhere.

The client makes a group's id from its name and numbers it when it is taken. An edit sends the whole group back, unknown fields included. An odd group in the host's view is read as far as it can be and never hides the crew. A host that lists groups without `approvals` does not know that setting or archiving, so neither is offered there.

An archived group leaves the rail for the "Archived" row under it, which opens the list to bring one back. Deleting asks first, then turns the group's controls off until the host answers: the host adds a group it is sent and does not have, so a late change would bring it back. A group that was open and is gone, deleted here or elsewhere, gives way to Today. Letting a member go names the groups they leave, and the ones nobody leads after that.

When a group asks first but a member's agent is in a mode that never asks, About this group names that member. It can only tell from a mode or an approval option the crew record holds; an agent on its own default is not named.

Groups arrive with the crew. Nothing is read for them at boot. Snapshot scenes: `crew-group-new`, `crew-group-about`, `crew-group-empty-rail`.

### The group conversation

The host owns the conversation. A page watches its group (`group:<id>`) while it is open, once per connection, and leaves the watch when it closes. The rail watches `groups` once Crew shows a group, for the spinner on a group that works. Both start from the app's tick, never at boot. A page keeps entries by id and the higher `rev` wins. Messages stand where they were written and turns where they started, so a reply never moves when its text arrives. The list holds what is being read when something above it arrives or grows, an older page included.

**Simple** shows what was said. Under a member who handed work to others is a plan card: a row each with a face, the title and one word (Done, Needs you, Writing, Waiting, Stopped, Didn't finish). A hand-off is done when the whole chain below it has ended: until then its row names who still works ("Raka is working"). A row opens what was asked, the steps, Stop or Try again, and the way to that member's chat. The hand-offs that ran into the limit fold into one line. **Detailed** adds the agent and model, the tool rows and every hand-off with its number and time, refused ones too. Steps are read when they show and once more when the turn ends; a host without them shows none, and a read that failed is tried three times.

In a member's own chat in Crew, the host's posts for a routine, a group turn, an idea, a hand-off ("From Nina · Shop team") and its answers ("Replies · Raka, Bima") are one-line markers; Detailed shows the text under them, and so does the chat in Code. The message's id says that the host wrote it (`turn:crew-…`, `turn:routine-…`, `turn:idea-…`), never its text: a person can write "From Nina" too, and an edited approval (`turn:crew-edit-…`) or a sentence for a routine (`turn:routine-ask-…`) is the person's own. An agent switch puts `switch-splice:` before an id, and the id under it counts. A host post has Copy but no Edit, its answer has no Retry (sent again, it would be the person's message), and Arrow Up skips it. A chat that stopped after one still offers Resume chat, which only opens it again. The same goes for a limit notice (`turn:claude-limit-…` and the like) in every chat; it is a marker in a member's chat and a message in any other. News from a member's sub-agents is a marker in Crew, where Detailed adds each one's state and what it says, and the usual sub-agent row in Code.

A member's approval request and question are drawn in the turn that made them, with the same card and the same answer path as the member's chat. Both leave one line after the answer, and the turn stays in view while it works on. The host does not say which group a request is from, so one whose turn is not loaded comes last only when the page lacks older entries and more turns of the group run than it shows. When a member waits for something this page cannot show, the turn says "Raka needs you" and opens the chat.

The composer has the look of the chat composer and takes text and mentions only, because the host's `crew_group_send` takes no more: attachments, slash commands and file mentions need the host first; dictation, prompt history and a queue shown to the user need only the client. `@` lists the group, then the rest of the crew greyed out as not in this group. Send is off when nobody leads and nobody is mentioned. The text stays in the field until the host took the message, a retry after a lost answer is the same command, and a draft is kept in memory only. One Stop ends everything the last message set off.

In Simple, a window of 1100 px or more has "About this group" beside the conversation, with who needs you, who works, and the three settings. Detailed and a narrower window have a button to the settings page, and so has a phone, where the group is a page with its own header and no tab bar, and Simple shows a member's name without the time. An archived group has "Bring back" in place of the composer. A view-only device has no composer. A host without group conversations says "Group chats need a newer Troupe server".

Snapshot scenes: `crew-group`, `crew-group-detailed`, `crew-group-mention`, `crew-group-limit`, `crew-group-approval`, `crew-group-waiting`, `crew-group-failed`, `crew-group-empty`, `crew-group-unsupported`, and `crew-group-phone` and `crew-group-limit-phone` for a narrow window.

## Shortcuts

Ctrl+Shift+1 opens Code. Ctrl+Shift+2 opens Crew. Cmd replaces Ctrl on macOS.

Ctrl/Cmd+1–9 without Shift already pick projects, so the workspace switch uses Shift. Those chords are unused on the desktop, web, and macOS default shortcut maps.

The same switch is on the menu that opens from the Troupe mark at the top-left of the rail. A collapsed Code rail with no traffic lights still shows the expand control in the mark's place; the shortcut still switches. On a phone, Code's drawer has an Open Crew row, and Crew's rail is the drawer, which the Crew tab opens. Today's phone header has the same mark and menu. A chat and the hire form take the whole phone screen: one header with a way back, and no tab bar.
