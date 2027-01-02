# OpenCode ACP

Troupe runs OpenCode 2 through `opencode acp`. An adapter in the host (`src-tauri/src/acp/vendor/opencode/`) sits between the driver and the OpenCode process. It translates what OpenCode does its own way into the ACP the driver and the clients know.

The adapter is on for `acp-registry:opencode`, its old ID `acp-registry:opencode-v2`, and any custom agent that runs `opencode acp`. It acts only when `initialize` reports OpenCode 2 or later. OpenCode 1 passes unchanged. Clients see the adapter in `capabilities._meta["troupe/opencode"]`.

The behavior on this page is for the host and the Rune client.

## Safety

Troupe adds its own agents to OpenCode 2.6 and later through `OPENCODE_CONFIG_CONTENT`. This config ranks above user and project config.

- **Ask first** (`troupe-ask`) asks before edits, commands, web requests and app tools. Reading and searching need no approval, except for `.env` files and files outside the project. Native sub-agents and Code Mode are off. Crew uses this mode for "Ask me first".
- **Sub-agents.** A profile set to "Ask in chat" with no mode runs in `troupe-ask`. If you choose another mode, the run uses it and Settings shows a warning. Questions from the sub-agent reach the parent agent like `ask_user` questions.
- **Automations** run in `troupe-run`. Only the allowed tools exist. Project config, user plugins and other MCP servers are off. Unless shell commands are allowed, file access is limited to the project folder and protected files are blocked.
- **Helpers**, such as commit messages, run with no tools.
- **Folder trust.** If a folder has OpenCode plugins, MCP servers, providers, permission rules or other risky config, Troupe asks before it loads them. Decisions are kept in `opencode-trusted-folders.json`.
- **Older versions.** Before 2.6, Troupe refuses automations, and sub-agents or Crew turns that must ask. On 2.0 to 2.5 it also refuses helpers.

## Subagents

Each OpenCode subagent gets one card with its role, prompt and transcript. The card stays active until the subagent ends, also after the turn. Then it shows the subagent's last reply. A new task for a finished subagent gets a new card.

Approvals and questions from a subagent stay open after the turn ends. Use Stop on a card to stop that subagent. Stop in the chat does not stop subagents.

## Commands and background work

A slash command such as `/review` keeps the turn open until its work is done. If the command gives no output, Troupe shows a warning. A `/goal` turn ends when the goal starts, so you can pause or clear the goal.

When background work ends, OpenCode replies by itself. This reply appears under a "Follow-up" divider. The chat shows as busy until the reply is complete. Stop ends this work.

Background shell commands appear in the list of background commands until they end.

When Troupe runs OpenCode as a sub-agent, the run waits for its background work, for 30 minutes at most. A headless run waits for 5 minutes at most.

Before OpenCode 2.7, the output of a slash command does not appear and Troupe shows no warning.

### Wire fields

- The adapter asks for `opencode/child-session-updates` and reads `opencode/session/child_update`.
- `subagent_update`: `_meta["troupe/opencodeChild"]` with `role`, `prompt` and `model`.
- Trace `troupe-trace:info:followup-<id>` marks the start of work outside a turn.
- `_session/steering` with an empty image tells whether a session is busy.
- `session/close` and `session/resume` stop work outside a prompt.

## Prompts and commands

- Slash commands work with Troupe's added context, such as a Crew role, a handoff summary or a mentioned chat. OpenCode gets that context apart from your message.
- A command you pick in the middle of a message moves to the start.
- `/compact` takes no attachments. Context sent with it goes with your next message.
- Troupe sends its instructions to each chat once. It sends them again only when they change. The record is in `opencode-briefed.json` in the sessions folder.

## Skills

- OpenCode loads a skill it knows by itself. Troupe matches skills by folder name.
- Skills that only OpenCode knows appear with the other skills in the `/` and `$` menus.
- The new-chat composer shows the commands OpenCode listed last on this device.

## Steering

- You can steer while OpenCode works on its own.
- A steered command waits in the queue and runs after the reply.
- A steered message appears after the message that was being written.
- If the agent does not answer a steer, the message stays in the queue and Troupe asks you to check the chat.
- **Settings → Preferences → Composer → Steer with Enter** is off by default. Turn it on to send messages into the running reply.

## Agents, models and attachments

### Agents

- The mode chip lists OpenCode's agents in OpenCode's order. Press Shift+Tab in the message field to switch to the next agent.
- "Ask first" is the agent that asks for your approval before it acts.
- The chip and the `/` menu always show the same agent. Troupe remembers your last choice for new chats.

### Models

- The model picker groups models by provider and shows your recent models first.
- Search matches each word. For example, `claude 5` finds "Claude Sonnet 5".
- Type `/models` to open the model picker.
- When you change the model, OpenCode resets the effort. Troupe shows the new effort and applies the effort you saved for that model.
- If an OpenCode command changes the model or the agent, Troupe shows that change and keeps it.

### Attachments

- You can attach PNG, JPEG, GIF and WebP images, text files and PDF files. Troupe refuses other image types.
- One message can carry 5 MB of attached files. In the desktop app on the same computer, larger images and PDF files go as file links, up to 20 MB each.
- If a linked or mentioned file is larger than 20 MB, Troupe sends its path and tells you in the chat.

## Tools

Each OpenCode process gets one `troupe` MCP server per folder. Troupe sends each call to the chat that made it. Calls from a subagent go to its chat. When Troupe cannot tell which chat called, it uses the only open chat, or refuses the call.

OpenCode calls Troupe tools inside its `execute` tool as `tools.troupe.<tool>`. A script that calls one tool shows as that tool. Other scripts show the tools they called and their source.

In chats, a command with a non-zero exit code and a failed script show as failed. Troupe cuts diffs of large files to the changed parts and keeps large images in tool results.

## Approvals and questions

The approval card says what the agent wants to do. It shows the change, the input or the script.

**Reject and stop** and **Dismiss and stop** end the turn. Escape only hides the question. Inside a script, **Reject** fails one step and the agent goes on.

**Always allow** saves a rule for the whole project. For files, the rule covers all files. The button says what the rule covers.

In automation runs, Troupe leaves questions unanswered, so the run continues.

## Compaction, usage and goals

Troupe asks OpenCode for compaction updates. While a compaction runs, the status line shows it. Each compaction leaves a divider in the chat. Open the divider to read the summary. A failed compaction leaves a divider with the reason. A cancelled one leaves nothing.

OpenCode reports context use once, at the end of a turn. The context ring shows from the first report and comes back when you reopen the chat. The cost is the total for the chat and its subagents. After a compaction the ring is dimmed until the next turn reports a new count.

Separate replies stay separate when you reopen a chat. Replies saved by older versions keep their old grouping.

When a chat has a goal (`/goal <objective>`), Rune shows it above the composer with its status and rounds. Use Pause, Resume or Clear. Troupe saves the last known goal. If OpenCode stopped while a goal was active, the goal comes back paused.

### Wire fields

- `usage_update` and payload `usage`: `perTurn: true`, and `stale: true` after a compaction.
- `message_chunk`: `splitById: true`. Restored messages carry `messageId`.
- `session_info_update` and payload: `goal` with `id`, `objective`, `status` (`active`, `paused`, `complete`), optional `reason`, `rounds` and `maxRounds`. `goal: null` on the event clears it.

## Errors, sign-in and token use

The host reads the errors of a failed prompt and puts its verdict in `error.opencode` on `prompt_complete`.

- `-32000` means the provider needs a sign-in. The notice offers **Sign in**, which opens `opencode acp --login` in a terminal. After the login, the chat moves to a new process and sends the message again. **Connect a provider** in Settings and in the model picker opens the same terminal.
- `-32003` and the limit names (`provider.quota`, `provider.rate-limit`, `provider.free-limit`, `provider.go-limit`, `provider.go-active`, `provider.budget-limit`, `provider.model-budget-limit`, `provider.chatgpt-limit`, `provider.chatgpt-workspace-limit`) are usage limits. The notice shows the reset time when the provider gave `retryAfterMs`.
- `data.service: "command"` is a hint from a slash command. It shows without an error toast.
- `provider.invalid-request` and `provider.unsupported-operation` are refused requests. Errors that OpenCode does not name go through the general classifier.

Messages from OpenCode lose the `Internal error:` prefix.

`prompt_complete.usage` holds the tokens of the turn: `input`, `output`, `reasoning`, `cacheRead`, `cacheWrite` and `total`. No count includes another. Rune shows the total under the turn's reply. Sub-agents that Troupe starts add these counts to their record.

## Sessions

### Reopen

When the host reopens a chat in the background and OpenCode no longer has its model or mode, the host skips that value. If the session still uses the missing value, it moves to the default of a new session in that folder.

### A missing session

OpenCode can lose a session. For example, it deletes a session that closes before its first message. The adapter reports this as `-32002`.

The host then opens a new OpenCode session and keeps the chat ID. The link between the two IDs is in `opencode-relinked.json` in the sessions folder.

- An empty chat continues with no notice.
- A chat with messages shows "Continued in a new OpenCode session". Open this divider to read the summary. The next message carries the summary to the model.
- The new session takes the chat's saved model and mode. A chat in Ask first continues only in that mode.
- If the session goes missing while the chat is open, Rune reopens the chat and sends the message again.

### Import

The import list does not show subagent sessions.

### Fork a chat

**Fork chat** copies a whole OpenCode chat into a new chat. OpenCode cannot fork at an earlier message. The short-lived process that makes the fork loads no project config or plugins.

### Delete

Troupe deletes its temporary sessions in OpenCode when they end. Sub-agent runs stay, so that they can resume.

When you delete a stopped chat, select **Also delete in OpenCode** to remove OpenCode's copy too. The box is off by default. The client sends `delete_agent_session` with `stored: true`.

## Install and launch

Troupe picks the OpenCode binary in this order:

1. An OpenCode 2.x that Troupe installed (`opencode`, then `opencode-v2`).
2. An OpenCode 2.x on the computer. Troupe checks up to four matches on `PATH`, then `~/.opencode/bin`.
3. An OpenCode 1.x that Troupe installed.

For a binary on the computer, the catalog sends `installed.external: true` and `installed.externalVersion`. It sends no `installed.version`. Rune shows that version and offers no update.

`acp-registry:opencode-v2` is an old ID for `acp-registry:opencode`. Sub-agents, Crew, Troupe MCP, automations and reopened chats accept both IDs.

When a launch starts, Troupe replaces a path in its install folder that is out of date, and a path that no longer exists. A background launch uses the path in the saved agent config.

## Contract tests

`scripts/ci/opencode-contract/contract.mjs` checks the OpenCode behavior Troupe relies on against the real binary. CI runs it on the pinned version for pull requests and on the newest version each week.
