# Claude Agent ACP

Troupe launches the official Claude Agent ACP adapter using a host-managed,
version-pinned npm package. Troupe does not install or update Anthropic's
separate Claude Code CLI.

## Prerequisites

- Node.js 22 or newer with npm on `PATH`, or a macOS or Linux host that the
  standalone executable supports.
- Either a Claude Code login or an Anthropic API key.

See [Runtime and credentials](#runtime-and-credentials).

## Desktop setup

The desktop app uses the default Claude Code login. Start a Claude Agent chat
and choose **Install** when prompted. Troupe installs the exact catalog version
into its managed host cache. Then sign in from Settings → Accounts, or run
`claude auth login` in a terminal.

The API-key method is available on headless hosts only (see below).

Claude Code login is the default. API keys are host-wide; the selected auth
mode is per state directory. API keys stay in the OS keychain; Troupe never
displays a saved key or sends it to a browser client. The selected auth mode
is not a secret: it is stored as a plain file at `<state
dir>/claude-auth-mode` (beside `acp-registry-binaries` — the app-data dir on
desktop), so `claude-code` mode keeps working on hosts with no OS keychain.
Setting the mode writes this file and removes the legacy
`acp.claude-agent.auth-mode` keychain entry that older versions used.

When host status confirms a Claude Code login, Troupe does not also invoke the
ACP adapter's separate sign-in methods before creating a session. This confirms
only that the CLI reports an active login, not that the adapter can use that
session. Anthropic's guidance restricts using Claude.ai subscription
authentication through third-party products unless Anthropic has approved it.
Confirm approval before using this mode; live ACP session creation with a
subscription login has not been verified. Use API-key mode if this integration
is not approved.

## Headless setup

API-key management is headless-only. Run these commands on the server host,
using the same state directory as the server process if it was configured with
`--state-dir`:

```sh
troupe-server claude auth status
troupe-server claude auth login
troupe-server claude install
```

The API-key mode is optional. On bash or zsh, provide the key through a hidden
prompt and pipe it to Troupe so it is not echoed or placed in command history:

```sh
read -s -r -p "Anthropic API key: " CLAUDE_API_KEY
printf '%s' "$CLAUDE_API_KEY" | troupe-server claude api-key set
unset CLAUDE_API_KEY
troupe-server claude auth mode api-key
```

To return to Claude Code login or remove the saved key:

```sh
troupe-server claude auth mode claude-code
troupe-server claude api-key delete
```

For an explicit state directory, pass `--state-dir PATH` after `claude`.
Auth-mode changes are written to `PATH/claude-auth-mode`; the API key stays
in the OS keychain.

## Claude accounts

In Claude Code login mode, a host can hold several Claude subscription logins
(Accounts). A chat uses its own Account when it has one, else its Project's
Account, else the Default Account. A new chat starts on its Project's Account.
The choices live in `claude-accounts.json` (`projectAccounts` and
`chatAccounts`). The built-in Account uses the host's normal Claude config
folder (`~/.claude`, or `CLAUDE_CONFIG_DIR` when the host sets it). See
[ADR-0004](./adr/0004-claude-accounts-linked-config-dirs.md).

Every other Account has its own folder at `<state dir>/claude-accounts/<id>`.
Troupe starts the Claude agent of that Account with `CLAUDE_CONFIG_DIR` set to
it. The login and `.claude.json` stay in that folder; `projects`, `skills`,
`plugins`, `rules`, `plans`, `file-history`, `agents`, `commands`, `output-styles`, `workflows`,
`settings.json` and `CLAUDE.md` are links back to the shared folder, so session
history, settings and skills are the same on every Account. Troupe never reads
or refreshes the login tokens; Claude Code keeps them in its own credential
store. The Account list (`<state dir>/claude-accounts.json`) holds names and
ids only.

The account picker in a chat (`set_chat_claude_account`) moves only that chat:
it restarts on a new agent with the chosen Account and resumes the same
session. Other chats of the Project, including chats on the same agent, keep
running. "Follow project" removes the chat's own choice. Choosing the Account
the chat already runs on changes nothing. When a person moves a chat at its
limit from the limit card, its held turn is cancelled and the chat continues
with a short notice, worded like the host's, instead of the last prompt sent
again. A chat that is opened
again starts its agent with the chat id (`spawn_agent` `sessionId`), so the
host starts it on the chat's Account. Such an agent belongs to that chat: the
renderer registers it under a reuse key with the chat id, and no other chat or
warm session takes it.

When a Project's Account changes, each open Claude chat of the Project without
its own Account restarts on the new Account and resumes the same session.
Chats with their own Account stay where they are. If the new Account cannot find the
session (the agent answers `session/resume` with `Resource not found`), the
chat continues in a new session. That session starts from a summary of the
conversation, the same handoff as an agent switch, and the earlier messages
stay above a handoff divider.

Headless hosts manage Accounts with:

```sh
troupe-server claude account list
troupe-server claude account add "Work"
troupe-server claude account login <id>
troupe-server claude account rename <id> "Office"
troupe-server claude account default <id>
troupe-server claude account project <project-id> <id>
troupe-server claude account project <project-id> default
troupe-server claude account remove <id>
```

### Account usage

Troupe reads the usage windows of each Account (5-hour session, weekly, and
per-model weekly windows, with percent used and reset time) through the Claude
Agent SDK that ships with the managed Claude ACP package. It runs a short
`node` probe with the Account's `CLAUDE_CONFIG_DIR`, so Claude Code uses and
refreshes its own login; Troupe never reads a token, and the probe prints only
the limits and the plan type. The probe asks only for plan limits
(`skipBehaviors`), writes no session file, and loads no MCP servers or user
settings. Reads are cached on the host for 5 minutes; a forced refresh reuses a
read younger than 60 seconds. An Account with no login reads as `signed_out`;
API-key mode reads as `unavailable`. The SDK usage call is experimental, so an
unknown reply shape yields no windows instead of an error.

During a turn, the Claude ACP adapter also attaches the live rate-limit state
(`allowed`, `allowed_warning`, or `rejected`, with reset time and percent) to
`usage_update` events. Troupe forwards a state that does not block the chat as
`rateLimit` on `acp:usage_update`. A state that blocks the chat (`rejected`
with no overage in use) travels only as `limitReached`, so a client from before
the host switch never runs its own account switch on it.

When Claude Code reports that plan limits apply but returns no limits, the read is an error and the host keeps the last good read. Per-model weekly windows come from the SDK's `model_scoped` list.

A running Claude agent also pushes `quota/status_update`. The host merges these windows into the cached usage of the agent's Account and tells clients with `acp:claude_usage_update`. A push does not delay the next probe. When `auth/status_update` reports that the login is gone, the host drops the cached usage and clients read it again. The host keeps only the login state, its kind and the plan name.

A turn refused before its first usage reports the limit only in the prompt error (`-32003`, or `-32603` from older adapters). The host sends that limit as `limitReached` on a `usage_update` with 0 tokens, before the error. The reset time is that of the blocking plan window that resets last. The Rune client keeps the later reset when both reports arrive, in either order.

If the SDK reports no plan limits and no plan, Troupe asks `claude auth status --json`. A login without a plan (a token, a cloud provider, a Console key) reads as `unavailable`. In Rune, a confirmed sign-in takes priority over a signed-out usage read.

### At the limit

The host acts on a blocking limit itself, with or without a client connected.
A supervisor in the host (`src-tauri/src/acp/claude_limit/`) receives each
`limitReached` from a managed `claude-acp` agent that runs on a Troupe Account
inside a Project:

- When automatic switching is on and another signed-in Account has room, the
  host sets the chat's own Account to the Account with the most room, with a
  compare-and-set on the Account the chat ran on. The Project's Account does
  not change, and no other chat moves. The host takes the chat off its agent
  (it stops the agent when no other durable chat runs on it, and otherwise
  closes only this chat there), starts a new agent for the chat from the
  launch recipe the client's spawn recorded, resumes the same session, and
  sends a short continuation notice as a user prompt.
- When no Account has room, the host schedules a resume at the reset time in
  `claude-limit-resumes.json` in the host state folder. The resume survives the
  agent being reaped and a host restart. A turn of the chat, closing it, or
  `set_claude_resume` with `at: null` cancels it.
- When the agent runs another Account than the chat now uses (a client moved
  the chat, or the Project, first), the host restarts the chat on its
  Account.

Each step is recorded as `acp:claude_limit_action` in the chat's session log,
and clients follow it. While the host moves a chat, a client that reopens it
waits for the move and then finds it on the new agent. The launch recipe stays
in memory only, and the host forgets it when the chat closes or its agent stops,
unless the chat waits for a scheduled resume.

Accounts with known usage rank before accounts with unknown usage. The host waits until the latest exhausted window resets. When the chat's model is known, windows of other models do not count. If a newer turn starts while the host checks the accounts, the host leaves the chat alone. After a failed switch, the next limit can try again.

After a host restart, a due resume reopens the chat from its saved session and continues.

### Worker chats

An agent can start worker chats with the `start_chat` host tool
(`src-tauri/src/acp/worker_chats/`). The host builds the worker from the
caller's launch recipe: the same agent config, Project, folder, worktree, MCP
list and additional folders. A caller with no recipe is refused, and so is a
start whose Project is removed or archived while the worker starts. The user's
automatic account switching setting is the consent to run a worker on another
Account: with it off, the worker follows its Project whatever `account` says.
With it on and the caller a managed Claude, Codex or Antigravity chat on an
Account, `account: "auto"` (the default) takes that provider's signed-in
Account with the most room by the same ranking a chat at its limit moves by,
and skips the Accounts that provider's supervisor saw reach a limit. A named
`account` must be an Account of that provider and signed in. The host starts
the worker's agent on that Account, then writes it as the worker's own
Account before the first message, so the supervisor moves the worker alone
when it reaches a limit. When no Account has room, or the caller runs on
credentials no Account switch changes, the worker follows its Project and the
tool result says why. The worker starts in the caller's current mode, so a
caller that allowed its tools does not leave a worker waiting on a permission
prompt with no client to answer it.

`send_to_chat` reaches only chats the caller started (`startedBy` in the
session metadata). It refuses while the worker answers its last message, and
when no live agent holds the worker. `list_started_chats` lists the caller's
workers and whether each is working, idle or stopped. A worker cannot start workers, and one
caller may have six running.

`remove` signs the Claude CLI out of that Account, deletes its folder (never
the shared folder), and moves its Projects back to the Default Account. The
built-in Account cannot be removed. On Windows, directory entries (such as
`projects`) are shared with an NTFS junction, which needs no privilege; file
entries use a symlink and fall back to a copy, logged, when the symlink
privilege (Developer Mode or elevation) is missing. A private `projects`
directory left by an earlier version is migrated — its sessions are merged into
the shared directory before it becomes a junction. A file that is already in the
shared directory is never overwritten; if the private copy differs, it is kept
next to it as `<name>.private-backup` (then `-2`, `-3`, ...), and an identical
one is skipped. The private directory is only touched when it is a plain
directory directly inside the Account folder, never a link. It is not deleted
until the merge succeeded: it is renamed to `<name>.migrating`, the junction is
created, and then the renamed copy is deleted; if the junction cannot be created
the rename is undone. The migration is skipped, to be retried next time, when
any file in the directory changed in the last 30 seconds. That recent-write
check is the only protection against a running Claude Code and it does not fully
close the window: an idle process, or a write right after the check, is not
detected, and Windows does not reliably refuse to move or delete files that
another process has open. The merge runs while the Account store is locked, so a
very large private directory briefly blocks other Account calls.

## Remote browser clients

Authenticated remote users can launch Claude ACP through the host and use the
host's configured credential. Credential status and management remain local to
the server host's CLI. There are no HTTP or WS routes for reading or changing
Claude credentials. A remote client can list the Accounts (names, ids, and
signed-in state) and their usage, and choose the Default or a Project Account
(`list_claude_accounts`, `list_claude_usage`, `set_default_claude_account`,
`set_project_claude_account`). A write-capable connection can also add,
rename and remove an Account (`add_claude_account`, `rename_claude_account`,
`remove_claude_account`) and sign it in with a link
(`start_claude_link_login`, `finish_claude_link_login`,
`cancel_claude_login`): the host runs `claude auth login` without a browser,
returns the sign-in link, and writes the code the user pastes from the Claude
page to the CLI, which stores the login. Troupe never sees the token.
View-only connections can only list; Settings hides the add, sign-in, rename
and remove controls on them.

## Per-project Claude profiles

The agent process runs with the project's environment variables (Project
Settings → Environment Variables) underneath the agent config's own env. Set
`CLAUDE_CONFIG_DIR` on a project to pin its agent chats, like its terminal
tabs, to one Claude Code login.

The agent's `CLAUDE_CONFIG_DIR` is chosen once and used by both the
`claude auth status` preflight and the agent process:

1. `CLAUDE_CONFIG_DIR` in the agent env (the project env, or the agent config).
2. Otherwise the config dir of the project's linked Claude Account.
3. Otherwise the host's own Claude config dir.

The host logs which of the three it used, and when a project env value
overrides a linked Account, without logging the path.

Changing a project's env gives the next chat a fresh agent. The previous agent
keeps serving its open chats and running work until the idle reaper stops it.

## Runtime and credentials

Troupe uses the Claude CLI that comes with the installed adapter. A separate Claude Code install is not necessary. `CLAUDE_CODE_EXECUTABLE` selects another CLI. Troupe installs the pinned npm package when Node.js 22 or newer and npm are available; that install can take up to 10 minutes. Otherwise, on macOS and Linux, Troupe installs the standalone executable from the registry and verifies its sha256. The standalone executable cannot read account usage.

In Claude Code mode Troupe removes `ANTHROPIC_API_KEY`. For linked Accounts it also removes other tokens, `CLAUDE_SECURESTORAGE_CONFIG_DIR` and cloud switches such as `CLAUDE_CODE_USE_BEDROCK`. If such a variable drives auth for the default Account, Troupe does not switch Accounts for that chat. The login check expands `$VAR` references and uses the project's auth variables and `CLAUDE_CODE_EXECUTABLE`. A check that gets no answer is reported as unknown, not as signed out.

In API-key mode Troupe drops client variables that could redirect or capture the key, such as `ANTHROPIC_BASE_URL`, `NODE_OPTIONS`, `PATH` and proxy settings, and starts `node` from the host's PATH. Other project variables stay. No agent inherits the server's own secrets, such as `TROUPE_WEB_AUTH_TOKEN`.

One-shot sessions load no settings files. Troupe carries over only the credential helpers and the auth and provider variables from the user's `settings.json`.

## Account changes in Rune

- When a Claude Account is signed out, the stopped chat and the picker's setup step offer **Sign in** for that Account.
- Clients restart the chats of a removed Account. The host stops agents still on it after they are idle for 10 seconds.
- A chat opened right after Rune starts waits up to 10 seconds for the Account list, so its first agent runs on the chat's Account.
- The host keeps the env of client spawns per agent and project. An agent the host starts gets that project's env and never another's. `spawn_agent` accepts optional `agentEnv` and `projectEnv`. A subagent on its caller's agent uses the caller's launch config.

## Session behavior

- A steer that arrives after its turn ended is sent as a new prompt.
- Slash commands, custom commands and skills work with attachments or a Crew role. `/plugin`, `/remote-control`, `/mcp` and `/usage` run without them.
- If Claude Code stops, Troupe releases the chat and reopens it. Rune resends a message that never ran.
- A reopened chat keeps its saved mode when that mode is stricter. Plan returns only over Auto or Bypass.
- A reopened chat and automation runs start with their saved model and options.
- **Settings → Preferences → Composer → Show prompt suggestions** is on by default. Turning it off hides suggestions at once, and agents started later stop predicting.

## Subagents

Troupe advertises `clientCapabilities.subagents` to Claude Agent ACP, so each subagent runs in its own session inside the chat.

Claude can end the chat's turn while a background subagent still works. A permission request or question from a working subagent stays open after a normal turn end. The host marks it with `subagentId`. It ends when the user answers, when the subagent stops, when the user cancels the chat or stops the subagent, when a turn fails, or when the chat closes. The host then sends `acp:permission_resolved`, `acp:question_cancelled` or `acp:elicitation_cancelled`. Both clients keep these requests.

A Claude agent that Troupe starts as a subagent (`subagent_start`) does not get the capability. Claude then ends that run's turn only after its own subagents end. When a run's profile allows every tool, the subagents inside that run follow the same policy.

The first message a parent sends to a subagent is saved as the subagent's task. Claude reports no token usage for a subagent, so the record has `caps.usage: false`.

## Fork a chat

**Fork chat** in the chat menu copies a Claude chat into a new chat. **Edit from here** on an earlier user message makes a copy that ends before that message and puts its text in the new chat's composer. The original chat does not change. **Edit** still copies the text into the same chat.

The host starts a short-lived adapter process for each fork (`src-tauri/src/acp/session_fork/`). For a fork at a message, it reads the cursors with `_session/read` and matches them to Troupe's saved messages. Then it calls `session/fork`. The new chat has the same project, folder, worktree, Claude account, model and MCP servers, and a copy of the saved history. It opens like any saved chat.

The feature needs an adapter that advertises `sessionCapabilities.fork`. A fork at a message also needs `_session/read`. You cannot fork before the first message, before a message sent into a running reply, or before a command that Claude did not keep. A fork of the whole chat waits until the reply ends. Crew chats cannot be forked.

## Notices, compaction and retries

Troupe asks Claude for notices and compaction updates. Notices show apart from replies. Compaction and API retries show in the status line, and each compaction leaves a divider with its token counts. Work Claude starts on its own ends when Claude reports the result. Rune shows the full output of background commands and keeps large images in tool results.

## Folder trust

If `.claude/settings*.json` has hooks, credential helpers, MCP auto-approval or risky env, Troupe asks once before a new Claude chat. Grants are in `claude-trusted-folders.json` in the sessions folder. Troupe does not ask for quick chats, folders Claude Code trusts, worktrees of trusted repos, or folders with earlier Claude chats.

Only clients that can ask take part (`askFolderTrust` on `create_session`, which Rune sends). Other clients open chats as before. Once such a client has used the host, sessions the host starts in an untrusted folder load only user settings.

Troupe does not ask for the home of a Crew teammate, because nobody is there to answer. A session in a home, or in a folder inside it, never applies such settings, whatever client uses the host. `CLAUDE.md` and the skills, commands and agents of the home go with the settings in Claude Code, so Troupe tells the teammate which of these files there are. It does so in the system prompt, or with the first message when the session has none. To let the settings count, accept the folder once in Claude Code.

## Tool cards and attachments in Rune

- An approval for a tool with no command or explanation, such as an MCP tool, shows the tool's arguments as JSON, up to 2000 characters.
- When Claude asks to leave plan mode, Rune shows the full plan as Markdown with every choice Claude offers. After the answer, the transcript row shows the plan's first line and opens to the full plan. A reopened chat keeps the row but not the plan text.
- Diffs show the line numbers of the file, and opening a diff goes to the changed line.
- Rune sends PNG, JPEG, GIF and WebP images inline. It sends SVG as text and refuses other image types.
- Rune accepts PDF files, up to 5 MB in total per message. This needs claude-agent-acp 0.99.0 or later.
- A reopened chat shows its last context usage and plan. The reported cost stays shown when a later usage update has no cost.

## Contract tests

`scripts/ci/claude-asks-first/contract.mjs` checks the adapter behavior Troupe relies on against the real adapter. CI runs it on the pinned version for pull requests and on the newest version each week.

## Startup failures

- **Node.js 22 or newer required:** upgrade Node and restart Troupe. On macOS
  and Linux a new install uses the standalone executable instead.
- **Claude Code CLI missing:** install Claude Agent ACP again, or set
  `CLAUDE_CODE_EXECUTABLE`.
- **API-key mode selected but no key is saved:** run the headless
  `api-key set` command.
- **OS keychain unavailable:** `claude-code` mode still launches and
  `troupe-server claude auth status` still reports (keychain-derived fields
  show as unavailable). API-key flows stay fail-closed: `api-key set`,
  `api-key delete`, and launching in `api-key` mode all require a working
  keychain.

`Incoming transport closed` means the ACP process closed its stdio connection
during initialization. It does not, by itself, prove which prerequisite or
runtime step failed. Check the host's prerequisite/auth status and Troupe's ACP
startup error without sharing credentials or environment dumps.
