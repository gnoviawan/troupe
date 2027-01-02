# Troupe - API Contracts

**Date:** 2026-05-09
**Surface:** Internal Tauri command and event API

## Overview

This page covers the desktop app's **internal IPC contract** between the React renderer and the Rust/Tauri runtime.

`troupe-server` and the desktop shared-live host also expose an HTTP and WebSocket API. Its HTTP routes are described by an OpenAPI 3.1 spec that the server builds from the `ROUTES` table in `src-tauri/src/web/openapi/`. A running server serves it at `GET /openapi.json`, `troupe-server openapi` prints it, and each release attaches it as `openapi.yaml`. The WebSocket protocol is defined in `src/shared/types/web-protocol.types.ts`. The user guide is `website-docs/content/docs/server-api.mdx`.

This contract is implemented through:

- Tauri `invoke` commands defined in `src-tauri/src/commands/`
- Event listeners emitted from the runtime and consumed in renderer adapters
- Shared TypeScript contracts in `src/shared/types/ipc.types.ts`

## Response Pattern

Most native commands use a common result shape:

```ts
{ success: true, data: T }
```

or

```ts
{ success: false, error: string, code: string }
```

The Rust side implements this via `IpcResult<T>` and the renderer mirrors it in shared types.

## Synchronous Commands

### `detect_shells`

**Purpose:** Detect available shells and the default shell.

**Returns:**
- `available`: array of shell descriptors
- `default`: default shell descriptor if found

### `get_default_shell`

**Purpose:** Return the default shell only.

### `get_home_directory`

**Purpose:** Return the current user's home directory with platform-aware fallback.

## Filesystem Scope Commands

### `fs_scope_grant`

**Purpose:** Re-grant runtime filesystem scope for restored project roots and
worktree paths. The dialog plugin extends the fs scope when a folder is picked,
but that grant is in-memory and lost on restart, while the static `fs:scope`
capability only allowlists specific drives — restored projects elsewhere fail
with `forbidden path` after restart. The renderer (`useProjectsLoader`) calls
this before hydrating the file explorer.

**Input:**
- `paths`: directory paths to allow recursively (project roots + worktrees)

**Returns:** `{ granted: string[], failed: { path, error }[] }` — per-path
failures (e.g. a detached external drive) do not fail the whole call.

Web/remote mode is a no-op (`grantFsScope` returns success without invoking);
browser fs access is enforced by the server's own permission model.

## Terminal Commands

### `terminal_spawn`

**Purpose:** Spawn a new PTY-backed terminal.

**Input:**
- optional shell path/name
- optional cwd
- optional env map
- optional cols/rows

**Returns:**
- terminal runtime id
- resolved shell
- cwd
- pid
- cols/rows

### `terminal_write`
Writes data to an existing PTY.

### `terminal_resize`
Resizes an existing PTY.

### `terminal_kill`
Terminates an existing PTY.

### `terminal_get_cwd`
Returns tracked current working directory for a terminal.

### `terminal_get_git_branch`
Returns tracked git branch for a terminal.

### `terminal_get_git_status`
Returns tracked git status summary for a terminal.

### `terminal_get_exit_code`
Returns last known exit code for a terminal.

### `terminal_set_visibility`
Updates visibility state to influence tracker polling behavior.

## Browser Tab Commands

### `browser_tab_create`
Asks the host tab registry to build a tab webview with bounds and an initial URL. The label must be `tab-<uuid>` for a tab the user opens, or the `agent-<uuid>` label of an agent tab the host asked the renderer to mount. Any other label is refused (`BROWSER_TAB_LABEL_INVALID`, `BROWSER_TAB_UNKNOWN_AGENT_TAB`). The call resolves only after the engine confirmed the webview exists. A webview the engine failed to build is closed and refused (`BROWSER_TAB_CREATE_FAILED`).

### `browser_tab_navigate`
Navigates an existing browser tab to a URL.

### `browser_tab_resize`
Updates browser child webview bounds.

### `browser_tab_show`
Shows a hidden browser child webview.

### `browser_tab_hide`
Hides a browser child webview.

### `browser_tab_destroy`
Closes a tab through the registry and resolves after the engine destroyed the webview.

### `browser_tab_go_back`
Navigates backward in history.

### `browser_tab_go_forward`
Navigates forward in history.

### `browser_tab_reload`
Reloads the current page.

### `browser_tab_inject_annotation`
Injects the annotation overlay in a target mode.

### `browser_tab_remove_annotation_overlay`
Removes the annotation overlay.

### `browser_tab_inject_annotation_markers`
Pushes marker annotations into the browser overlay.

### `browser_tab_update_annotation_marker_selection`
Updates which annotation marker is selected.

### `browser_ticket_respond`
Answers a browser consent ticket (`host:` request id) from the desktop `main` webview with `{requestId, optionId?}`; no `optionId` denies. Returns `IpcResult<()>`. Error codes: `TICKET_NOT_FOUND`, `TICKET_ALREADY_RESOLVED`, `TICKET_TOO_EARLY` (answered within 750 ms of the prompt), `TICKET_INVALID_OPTION`.

### `browser_stop`
Stops agent browsing for `{sessionId}` from the desktop `main` webview: queued and in-flight browser calls end, pending tickets are withdrawn, session grants are revoked, and every later call returns `confirmation_required` with reason `stopped_by_user` until the user's next prompt. Returns `IpcResult<()>`.

Pages in tab webviews report nothing through commands. Tab URL, title, loading state and document epoch come from engine navigation and title events (see Browser Event Flow).

## Automation Commands and Routes

Chat-authored automations live in the host's automation service (`src-tauri/src/automation/service.rs`). Every operation has a Tauri command (`src-tauri/src/commands/automation.rs`) and an HTTP route (`src-tauri/src/web/automation_api.rs`). The renderer facade `src/renderer/lib/automation-api.ts` picks the transport. Wire types are in `src/shared/types/automation.types.ts`.

Tauri commands take camelCase arguments and run only from the `main` webview. Other webviews get `FORBIDDEN`. HTTP bodies and query keys are snake_case. Both transports return `IpcResult<T>`.

| Command | HTTP route | Input | Returns |
| --- | --- | --- | --- |
| `automation_list` | `GET /api/automations?project_id=` | `projectId` | `Automation[]` |
| `automation_get` | `GET /api/automations/{id}` | `id` | `AutomationDetail` (`{automation, issues, policy}`) |
| `automation_create` | `POST /api/automations` | `projectId`, `name` | `Automation`. A `projectId` that starts with `crew:` is `invalid_input`. |
| `automation_apply_ops` | `POST /api/automations/{id}/ops` | `id`, `baseRevision`, `ops` | `ApplyOpsResult` (`{automation, issues}`) |
| `automation_preview_ops` | `POST /api/automations/{id}/ops/preview` | `id`, `baseRevision`, `ops` | `AutomationDetail`. A dry run of `automation_apply_ops` that saves and announces nothing. The automation is what a save would store: the next revision, so an approval of `baseRevision` no longer arms it and `next_run_at` is null. A stale `baseRevision` is the same `revision_conflict`. |
| `automation_set_layout` | `POST /api/automations/{id}/layout` | `id`, `layout` | `Automation`. Saves canvas node positions (`{ [nodeId or "trigger"]: {x, y} }`) without a new revision, so an approval stands. A NaN or infinite coordinate under any key is `invalid_input` and nothing is saved. Otherwise keys that are not `trigger` or a node are dropped, and removing a node drops its position. |
| `automation_delete` | `DELETE /api/automations/{id}` | `id` | `null` |
| `automation_set_enabled` | `POST /api/automations/{id}/enabled` | `id`, `enabled` | `Automation` |
| `automation_approve` | `POST /api/automations/{id}/approve` | `id`, `revision` | `Automation`. A device that may not approve is refused 403 `APPROVE_NOT_ALLOWED`. |
| `automation_run_now` | `POST /api/automations/{id}/run` | `id` | `AutomationRun` (status `running`) |
| `automation_cancel_run` | `POST /api/automation-runs/{run_id}/cancel` | `runId` | `boolean`. `false` when the run is not in flight. |
| `automation_decide_approval` | `POST /api/automation-runs/{run_id}/approval` | `runId`, `nodeId`, `approved` | `boolean`. `false` when the run is no longer parked on that approval node, or its deadline passed. A device that may not approve is refused 403 `APPROVE_NOT_ALLOWED`, for either answer. |
| `automation_list_runs` | `GET /api/automations/{id}/runs?limit=` | `id`, `limit` | `AutomationRun[]`, the run in progress first, then newest first, at most 200. The route's default `limit` is 50. |
| `automation_run_steps` | `GET /api/automation-runs/{run_id}/steps` | `runId` | `AutomationStep[]` |
| `automation_mark_seen` | `POST /api/automations/{id}/seen` | `id` | `null` |
| `automation_preview_schedule` | `POST /api/automations/preview-schedule` | `schedule` | `{next_runs, error}`. An invalid schedule is a success with `next_runs: []` and the reason in `error`. |
| `automation_list_agents` | `GET /api/automation-agents` | none | `{agent_id, name}[]` |
| `automation_list_secrets` | `GET /api/automation-secrets?project_id=` | `projectId` | secret names |
| `automation_set_secret` | `PUT /api/automation-secrets` | `projectId`, `name`, `value` | `null` |
| `automation_delete_secret` | `DELETE /api/automation-secrets?project_id=&name=` | `projectId`, `name` | `null` |

Secret values go in and never come back out. The host stores them in the OS keychain. A host whose keychain does not answer at startup, such as `troupe-server` on headless Linux, stores them instead in `automation-secrets.json` in its data directory: an owner-only (`0600`) JSON object keyed like the keychain entries, `automation:<project_id>:<NAME>`. A host that already has that file keeps using it. The log names the backend once at startup and never carries a value.

The `/api/automation` prefix is bearer-gated. A host without a token gate serves only loopback peers. Every `POST`, `PUT` and `DELETE` except `preview-schedule` and `ops/preview` passes the remote-write guard: the desktop shared-live host refuses them, and `troupe-server` admits a non-loopback peer only with `--allow-remote-writes`.

A failure carries the service's code. On HTTP it also sets the status:

| Code | HTTP status |
| --- | --- |
| `not_found` | 404 |
| `revision_conflict` | 409. The body adds `current_revision`. |
| `not_approved` | 409 |
| `has_issues`, `invalid_ops`, `invalid_input`, `secret_missing` | 422 |
| `keychain_unavailable` | 503 |
| `unavailable` | 503. The host's automation store did not open. |
| `FORBIDDEN` | 403 |
| `internal` | 500 |

An automation's `project_id` is a project id, `crew:<memberId>`, the scope of a crew member's routines, or `crew:group:<groupId>`, that of a group's. Only the Crew surface makes those (see Crew routines). In a member scope a run works in the member's home folder; a group's touches no file. The graph may hold only `chat`, `condition`, `transform`, `wait`, `fail`, `merge` and `approval` nodes (`node_not_allowed_in_routine`), never with `worktree_per_run` (`worktree_in_routine`). The routes in this section answer `not_found` for an automation in either scope.

The `chat` node (`{kind: "chat", message, timeout_ms}`, 1 minute to 24 hours, default 2 hours) starts a turn in the member's home chat and waits for it to end. In a group's scope it posts the message in the group and waits for the turn that answers it, that of `answers` when the node names a member. Its output is `{chat_id, summary}`. In a project automation, ops that add one are `invalid_input`, and one that is there anyway is the issue `chat_outside_crew`. The same goes for the trigger `{kind: "event", event}`, which starts a routine from a member's app (`event_outside_crew`); a run it starts has the trigger `event` and carries `event: {count, items}`.

The `look` node (`{kind: "look"}`) is only for a crew member's looks (see Crew initiative). The host makes those itself. Anywhere else, ops that add one are `invalid_input`, and one that is there anyway is the issue `node_not_allowed_in_routine`. The schema from the capabilities leaves it out, so editors do not offer it.

`Automation.missed` is `run_once` or `skip`, and is left out while it is `run_once`: with `skip`, a slot more than 15 minutes late is recorded as a `skipped` run with stop reason `missed` instead of running.

Every change of a project's automation emits `automation_changed` with the payload `{project_id, automation_id}`. `automation_id` is `null` for a project-wide change, such as a secret name. When a chat agent calls `automation_propose`, the payload also carries `proposed: true` and, when the host knows the agent, `proposed_by` with its display name. A client that has that project on screen opens the Automations tab on the automation and shows a toast. Every client receives it once, as an `agents` watch delta `{event: "automation_changed", payload}`: web, phone, shared-live peers and the desktop renderer over its own channel carrier. There is no separate Tauri event.

## Data Migration Commands

### `data_migration_get_version`
Returns current and target schema version information.

### `data_migration_get_history`
Returns migration history records.

### `data_migration_run_migrations`
Executes pending migrations.

### `data_migration_get_schema_info`
Returns schema metadata.

### `data_migration_get_registered`
Returns registered migrations.

### `data_migration_rollback`
Runs rollback logic for a migration.

## Desktop ACP Chat History Commands

The host owns durable chat history. The desktop and `troupe-server` both write every non-ephemeral session to `SessionPersistence` (`src-tauri/src/acp/session_persistence/`), and the desktop keeps it under `<app data dir>/acp-sessions`. `acp_history_list`, `acp_history_get`, `acp_history_get_tail` and `acp_history_delete` read and change that store. `SessionPayload` is `{ metadata, messages, toolCalls? }`. `toolCalls` mirrors the session's ACP tool calls so a reopened or resumed chat restores its tool cards. Persisted tool calls drop `rawOutput` and unknown fields, normalize mid-flight statuses to `failed`, keep only the most recent calls, and stay within a per-call serialized byte budget (`sanitizeToolCallsForPersistence`).

The renderer-authored store under `<app data dir>/acp-chat-history` (`ChatHistoryStore`) is legacy. The one-shot renderer wipe migration is the only caller of `acp_history_save`, `acp_history_flush`, `acp_history_mark_legacy_import_complete`, `acp_history_list_legacy` and `acp_history_get_legacy`. Each of them is listed in the command table above. After every legacy write the host imports the new entries into `SessionPersistence` (`import_chat_history`), so a following `acp_history_list` returns what the migration saved. The migration deletes the old Tauri Store ACP keys only after `acp_history_list_legacy` and `acp_history_get_legacy` return what it wrote. Unrelated preferences stay.

The `/ws` requests `list_persisted_sessions`, `get_session_payload` and `get_session_payload_tail` read `SessionPersistence` directly, on the desktop-hosted browser and on the standalone server alike.

## GitHub Issues and PRs

The host runs the user's `gh` CLI for every GitHub read and write. Troupe stores no GitHub token. The contract is `src/shared/types/github.types.ts`, and the renderer facade is `src/renderer/lib/github-api.ts`. `GithubService` (`src-tauri/src/github/`) implements each operation once. The desktop calls it through a Tauri command, and the browser and `troupe-server` call it through an HTTP route.

| Facade method | Tauri command | Web route | Reply `data` |
|---|---|---|---|
| `getContext(cwd)` | `github_get_context` | `POST /github/context` | `GithubContext` |
| `listItems(request)` | `github_list_items` | `POST /github/items` | `GithubListResult` |
| `getItem(request)` | `github_get_item` | `POST /github/item` | `GithubItemDetail` |
| `getChecks(request)` | `github_get_checks` | `POST /github/checks` | `GithubChecksResult` |
| `getCheckLog(request)` | `github_get_check_log` | `POST /github/check-log` | `GithubCheckLog` |
| `merge(request)` | `github_merge` | `POST /github/merge` | `GithubMergeResult` |
| `comment(request)` | `github_comment` | `POST /github/comment` | `GithubCommentResult` |
| `checkoutPr(request)` | `github_checkout_pr` | `POST /github/checkout-pr` | `GithubCheckoutPrResult` |
| `getRepoMeta(request)` | `github_repo_meta` | `POST /github/repo-meta` | `GithubRepoMeta` |
| `createLabel(request)` | `github_create_label` | `POST /github/create-label` | `GithubCreateLabelResult` |
| `editItem(request)` | `github_edit_item` | `POST /github/edit-item` | `GithubEditItemResult` |
| `setItemState(request)` | `github_set_item_state` | `POST /github/item-state` | `GithubSetItemStateResult` |

Each Tauri command takes one argument, `request`. Each route takes the same object as its JSON body. Every reply is `IpcResult<T>`.

- **Repository.** A request names a `cwd` and a slot (`origin` or `upstream`), never a host or `owner/name`. The host reads the `origin` remote, or the first remote when there is no `origin`. It finds a fork's parent with `gh repo view --json parent`.
- **Host routing.** The host passes a remote's host to `gh` only when the host is `github.com` or is in `gh auth status`. For any other host, `getContext` returns `auth: unauthenticated` with a `gh auth login --hostname <host>` command and `repo: { kind: 'not_github' }`. The host makes no `gh` call to that host.
- **Caching and quota.** Reads are cached for 30 seconds per repository and arguments. `refresh: true` skips the cache. At most four `gh` processes run at once. When `gh` reports a rate limit, every call for that host fails with `GH_RATE_LIMITED` until the reset. When less than 40% of the GraphQL budget remains, reads are served from the cache until the budget resets, even with `refresh: true`.
- **List.** `listItems` returns the first 50 matches in the filter's `sort` order (`updated`, `created` or `comments`, newest or most first). There is no paging. The filter becomes one GitHub search:
  - `labels` with `labelMode: 'any'` is `label:"bug","ai"`, with `'all'` is `label:"bug" label:"ai"`, and with `'exclude'` is `-label:"bug" -label:"ai"`.
  - `assignee` is `assignee:@me` (`me`), `no:assignee` (`unassigned`) or `assignee:<login>` (`user`). A login with characters other than ASCII letters, digits, `-` and `_` is refused with `GH_FAILED`.
  - `search` is added as plain words. The host removes `"` and parentheses and drops `OR`, `AND`, `NOT` and every `name:value` qualifier (such as `is:pr` or `repo:other/x`), so the text never overrides the filter's own terms or leaves the request's repository.
- **Detail.** `getItem` follows GitHub's pages up to 500 conversation comments, 300 review threads and 100 comments per thread, within the 20-second budget of one call. If a page fails or the budget runs out, the reply keeps the comments already loaded. `item.commentCount` is always GitHub's total. `comment.isBot` is true when GitHub reports the author as a `Bot`. `timeline` holds the latest 50 labeled, unlabeled, assigned, unassigned, closed and reopened events, oldest first, plus merged events for a PR. `stateReason` is set only for a closed issue; GitHub's `DUPLICATE` reason is reported as `not_planned`.
- **Repository metadata.** `getRepoMeta` returns the repository's first 100 labels by name, its first 100 assignable users and the signed-in login. It is a cached read like the others.
- **Check logs.** `getCheckLog` returns the lines around the last `##[error]` line of the job log: up to 150 lines before it and 30 after it. A log without an error line gives its last 200 lines. The tail is at most 16 KB. When trimming, the host keeps the error line and drops the earliest lines first.
- **Writes.** `/github/merge`, `/github/comment`, `/github/checkout-pr`, `/github/create-label`, `/github/edit-item` and `/github/item-state` are write routes. A LAN peer needs `--allow-remote-writes`. A GitHub write clears that repository's cached reads, even when it fails.
- **Merge.** A direct merge runs only when GitHub reports the merge state as `CLEAN` or `HAS_HOOKS`, and it pins the head commit it read. Otherwise the reply is `GH_NOT_MERGEABLE`.
- **Comment.** `target: { kind: 'conversation' }` adds a comment to the issue or PR conversation (GraphQL `addComment`). `target: { kind: 'review_thread', threadId }` replies in a review thread of that PR (`addPullRequestReviewThreadReply`). The host checks that the thread belongs to the PR the request names. The body goes to `gh` on stdin, never on the command line. A blank body is `GH_EMPTY_COMMENT`, and a body over 65,536 characters is refused before any `gh` call. The reply is the comment GitHub created. When `gh` times out or GitHub returns no comment, the error says the comment may already be posted.
- **Create label.** `createLabel` runs `gh label create`. The name is trimmed and must have 1 to 50 characters. The colour must be six hex digits (a leading `#` is dropped). The description is optional, at most 100 characters. Invalid input is refused with `GH_FAILED` before any `gh` call. An existing label name fails; the host never passes `--force`. When `gh` times out, the error says the change may already be applied.
- **Edit item.** `editItem` adds and removes labels and assignees by name or login, matched without case. The host reads the item and the repository's labels and assignable users, resolves each name to its id, and refuses a name it cannot resolve before it writes. It sends one GraphQL mutation on stdin. The label and assignee changes in it run in order and are not a transaction: when one fails, the earlier ones may already be applied, so the client re-reads the item. An edit with no names succeeds without a write. When `gh` times out, the error says the change may already be applied.
- **Item state.** `setItemState` closes or reopens an issue or PR (`closeIssue` with `stateReason`, `reopenIssue`, `closePullRequest`, `reopenPullRequest`). A PR close ignores `reason`. When `gh` times out, the error says the change may already be applied.
- **Checkout PR.** `cwd` must be a clean Troupe chat worktree: a linked worktree under its repository's `.termul/worktrees/`, on a `chat/` branch, with no uncommitted or untracked changes. Any other path is `PATH_VALIDATION_FAILED`. The host refuses with `GH_FORK_PUSH_BLOCKED` unless the user can write to the PR's head repository, or the PR allows maintainer edits and the user can write to the base repository. It checks this before it changes the worktree. Then it runs `gh pr checkout <n> --detach` in the worktree, which, like `git checkout`, refuses to overwrite local changes made since the cleanliness check. It then points the chat branch at the PR head with `git switch -C <chat branch>`. `headSha` is the commit the worktree is at, and it must equal the PR head. `pushCommand` is `git push <remote> HEAD:<headRefName>`, shell-quoted, where `<remote>` is the remote for the PR's head repository (or its URL).
- **Errors.** The failure codes are `GITHUB_ERROR_CODES` in the contract file, plus `PATH_VALIDATION_FAILED` (desktop) and `OUTSIDE_PROJECT_ROOT` (web).
- **Logging.** Each operation logs its start, success or failure with the repository, operation and code. The logs never include tokens, `gh` output, request bodies or remote URLs.

## Web Terminal WebSocket

`GET /terminal/ws` upgrades to the browser terminal transport and is isolated from ACP `/ws`.

Client request envelope:

```json
{ "id": "terminal-1", "type": "resize", "payload": { "terminalId": "...", "cols": 100, "rows": 30 } }
```

Supported request types are `spawn`, `write`, `resize`, `kill`, `attach`, `get_cwd`, `get_git_branch`, `get_git_status`, `get_exit_code`, `detach`, `rotate_claim`, `revoke_claim` and `list_preserved`. Replies use the existing `IpcResult` shape with the request `id`. Output frames are `{ "type": "data", "terminalId": "...", "data": [byte...] }`; event frames contain the transport-neutral exit/cwd/git/exit-code payload. `attach` sends bounded retained scrollback before subscribed live output.

The service deliberately does not log request data, terminal bytes, environment values, or secrets. Authentication, authorization, TLS, and sandboxing are not provided; this endpoint is unsafe for public or untrusted network exposure.

## Event Contracts

### Terminal Event Flow
The renderer expects event-style updates for:

- terminal data output
- terminal exit
- cwd changes
- git branch changes
- git status changes
- exit code changes

Shared callback types are defined in `src/shared/types/ipc.types.ts`.

### Browser Event Flow
The host tab registry owns every browser tab. It emits these Tauri events to the desktop renderer:

- `browser_tab_updated`: `{ tabId, url, title, loading, agentControlled, epoch }` after every navigation start, commit, title change and load finish, whoever started it. `epoch` counts the new documents the tab committed.
- `browser_tab_closed`: `{ tabId }` after the engine destroyed the webview.

Each navigation hop of a tab, redirects included, is decided once in the navigation hook the tab webview is built with: the host perimeter for every tab, then the session's Stop state and origin authorization for an agent tab. A refused hop never commits, so the tab keeps its URL and title.

For an agent tab, the same payloads also go down the owning session's stream as `browser_tab_updated` and `browser_tab_closed`.

### Updater/Menu Event Flow
The app also emits menu/updater-related events such as the updater check trigger from the native menu.

### ACP Agent Setup & Authentication Flow

ACP provider setup follows the stable ACP handshake ordering. The renderer facade
(`src/renderer/lib/acp-api.ts`) → `/ws` request over the carrier → ACP manager
(`src-tauri/src/acp/manager/`) boundary is preserved end to end.

**1. Initialize → auth-method propagation.** When an agent completes `initialize`,
the manager forwards **every** advertised authentication method to the renderer on
the `acp:agent_spawned` event as an opaque descriptor:

- `authMethods: { id: string; name: string; description?: string; type: 'agent' | 'terminal' | 'env_var'; args?: string[]; env?: Record<string, string> }[]`

Methods are propagated verbatim — there is no agent-type filtering. An agent that
advertises no methods sends `authMethods: []` (a no-auth agent). `type` defaults to
`'agent'` on older payloads; `args`/`env` are present only for `terminal` methods
(the agent binary is invoked with `args` appended and `env` merged). `env_var`
methods carry `type` only — the renderer shows them disabled ("not supported") and
never sends them to `authenticate`. `logout` remains out of scope (Ask First).

**2. Authenticate before `session/new`.** The store retains the advertised methods
and, before creating a session (`create_session`), runs `authenticate_agent`
(`authenticate(methodId)`) when the agent advertises auth:

- exactly one method **of type `agent`** → authenticate that method, then create
  the session;
- a single `terminal` or `env_var` method → **no auto-auth** (terminal methods
  require an explicit click that spawns a login terminal; `env_var` is never
  sent) — `session/new` runs directly;
- more than one method → **do not choose one**; surface an actionable
  "multiple sign-in methods" failure that lists the method names (there is no
  automatic "unambiguous default" pick), **except Factory Droid** when the user
  has explicitly saved a host-wide Factory key: select its `factory-api-key`
  method on later connections;
- no method (or only empty/whitespace ids) → unchanged spawn → `session/new` flow.

For the default `agent` auth type the provider owns the login UX (it may open its
own browser); Troupe never invents a client-side login-URL redirect. Apart
from the opt-in Factory key described below, it does not store provider
credentials. The `authenticate` invoke uses `{ agentId, methodId }`.

`cancel_agent_auth {agentId}` stops a waiting `authenticate_agent` with ACP
`$/cancel_request`. For Codex, a `kill_agent` does the same before it stops the
agent, and a sign-in that waits 20 minutes fails as timed out. For Codex the
host also declares `clientCapabilities.auth._meta.gateway: true`. It keeps a
gateway that signed in (`gateway {baseUrl, apiKey?}`) in memory only, and gives
it to later processes of the same config and `CODEX_HOME`. A sign-in with
another method, a `logout_agent`, or the end of the host process forgets it.

**2c. Factory Droid key.** The Factory API Key button in Agent Chat opens a
password input rather than calling ACP `authenticate` without a key. The renderer
sends the candidate to the host via `acp_factory_key_save` (Tauri) or authenticated
`POST /acp/factory-key` (browser), never to project persistence or browser storage.
The host starts a temporary Factory Droid ACP process with `FACTORY_API_KEY`,
authenticates, creates an ephemeral session, then writes the key to the OS
keychain if those checks pass. Since an agent may defer credential verification
until the first model request, these checks alone do not prove the key works
end-to-end. `acp_factory_key_status` / authenticated `GET /acp/factory-key`
return only whether a key is stored. Subsequent Factory Droid spawns overlay the
stored key, leaving active processes and sessions untouched. A missing or
unusable OS secret store rejects saving, but browser Login and explicitly
configured environment keys still work. The web endpoints require an enabled
Troupe web-auth gate; the browser only submits a key over HTTPS or loopback.
Factory Login remains an explicit choice even with a stored key.
The key form is offered when Factory requests authentication, not in the
agent picker after an existing browser login. Saving checks through a
temporary process and prepares a new process for future chats; existing live
chats and their agent identity remain intact.
The bundled Factory launcher uses `droid exec --output-format acp`. The host
also upgrades the old `acp-daemon` argument when spawning a registry-backed
Factory config, including saved configs and remote catalog entries: the old
mode initializes but its Droid child exits with code 1 at `session/new` when
Troupe attaches its plan MCP server.
Factory Droid may acknowledge `session/set_config_option` with `{}` rather than
the ACP-required `configOptions` snapshot. Only for this agent, the host
interprets that response as success without a snapshot; desktop and web
clients retain their known options and update the chosen value locally.
The host then sends the list it knows, with the new value in it, as
`acp:config_options_update`, so the chat's record and its other clients have
the value too.
Creating another Factory session in the same Droid process resets the model
of its existing sessions. Troupe therefore does not refill a Factory warm
session after launch; a later chat uses a new Droid process while keeping
earlier sessions alive. Login remains available in the auth-required banner,
not as a permanent composer button once a session is ready.
With no stored Factory key, a new Droid process tries `session/new` using the
CLI's existing browser-login state before offering the auth-required banner.

**2a. Terminal auth methods (headless login).** Clicking a `terminal` method in the
auth banner spawns an ordinary Troupe terminal tab (`kind:'shell'`, titled
`Sign in — <agent>`) running the agent binary with the method's `args`/`env` in the
session cwd. Exit code 0 → `authenticate(methodId)` runs and session creation
proceeds; non-zero → toast and the banner stays. No live PTY is killed or
recreated — the login terminal is an extra tab. The renderer watches the exit in
`login-terminal-sign-in-store` (one running sign-in per live agent, keyed by
agent id with its PTY id), not in the surface that was pressed, so the
authenticate and the re-prepare that rereads the models still run after the
model selector popover or the phone setup sheet closes. Reopening either shows
the sign-in as running until the login terminal exits.

**2b. Browser auth handoff (headless servers).** On POSIX the host injects a
browser-open shim into the agent's PATH (`xdg-open` et al. append the URL to a
sink file; `BROWSER` points at the shim). A driver-side watcher fans out
`acp:browser_open_request` `{agentId, url}` (on web an `agents` watch delta, see State watches); the renderer records it in
`pendingBrowserOpen[agentId]` (cleared on auth success, kill, or disconnect) and
shows a dialog with the URL plus Open (system browser via `openerApi` on desktop,
`window.open` on web), Copy, and a paste-back input. The user completes sign-in on
their own browser, copies the failed `127.0.0.1` redirect, and pastes it back:

Windows has no shim. There, the old Antigravity server (`agy_acp_server`) opens its sign-in page with the system
browser itself and prints `Open the following link to authenticate the ACP
server: <url>` to stderr; the driver sends that URL as
`acp:browser_open_request` `{agentId, url, agentOpened: true, agentName}`. The
desktop dialog then says it is waiting for the sign-in, does not open the URL
again, and offers Open and Copy with no paste-back input (the callback lands on
the same machine). A web client keeps the paste-back input, because its browser
cannot reach the host's localhost callback.

`agy acp` also has a sign-in with a pasted code, for a host without a browser
or a client on another machine. `start_antigravity_account_login` with
`link: true` asks for it. On `authenticate_agent` the host runs
`agy acp --login` for that Account and sends the Google link as
`acp:browser_open_request` `{agentId, url, pasteCode: true, agentName}`. The
client sends the code, or the https address of the page that shows it, as
`url` in `acp_deliver_auth_redirect`. The host fetches nothing, hands the code
to that command and answers `{status: 200}`. `authenticate_agent` then settles.

For Factory Droid the captured Login URL opens automatically, with a waiting
status and the same Open/Copy controls if browser popups are blocked. Its
device-pairing flow completes when Droid confirms sign-in; paste-back remains
available if the provider uses a localhost callback instead.

- WS request `acp_deliver_auth_redirect {agentId, url}` → the host validates **http(s) scheme AND loopback
  host** (`localhost`, `*.localhost`, `127.0.0.0/8`, `[::1]`) — non-loopback is
  rejected before any fetch (SSRF guard) — then GETs the URL and returns the
  HTTP status. It follows at most one redirect, and only to the same loopback
  origin (scheme, host and port): Codex finishes its login on `/success`. Any
  other redirect is returned as it is. The request does not queue behind the
  `authenticate_agent` it completes. The agent's own callback listener binds
  the port embedded in the pasted URL, so replay needs no port knowledge.
- On desktop the same dialog appears but "Open" completes the localhost callback
  natively — no paste-back needed. Windows has no shim (native open works).

**3. Recoverable setup failures.** Setup failures are classified deterministically
(`src/renderer/lib/agents/acp-spawn-errors.ts`) into stable categories with
distinct, actionable launcher labels — order: `multi-auth` → `spawn` → `transport`
→ `auth` → `timeout` → `unknown`:

- `transport` (destroyed stream / refused / reset connection, incl. "connection
  timed out"): the live process is **killed and evicted** from reuse before a
  retry, so exactly one fresh spawn follows;
- `auth`: the launcher shows "Authentication required" plus the diagnostic and a
  Sign-in action (only when exactly one method is advertised); a failed
  session/new that is auth-classified clears the authenticated flag so a manual
  Sign-in + retry can re-authenticate;
- `timeout`: "Session setup timed out" (the alive-but-slow agent is not killed);
- `spawn`: a missing/unresolvable binary (ENOENT), rewritten into actionable
  guidance;
- only a genuine empty-model state uses the neutral model pill / "Model
  unavailable" text — a setup failure never masquerades as a model-list problem.

## Shared TypeScript Contracts

Key shared contract areas include:

- terminal spawn and result types
- shell detection types
- persistence/session contracts
- filesystem API types
- updater state and progress types
- window close coordination types

## Error Code Conventions

Representative error codes include:

- `TERMINAL_NOT_FOUND`
- `SPAWN_FAILED`
- `WRITE_FAILED`
- `RESIZE_FAILED`
- `KILL_FAILED`
- `DIALOG_CANCELED`
- `FILE_NOT_FOUND`
- `WATCH_FAILED`
- `SESSION_NOT_FOUND`
- `SESSION_INVALID`
- `MIGRATION_*`
- `ROLLBACK_FAILED`

## ACP command and event reference

ACP agent chat reaches the host over three paths. The renderer facade `src/renderer/lib/acp-api.ts` picks the path, so no component names a command or request directly. The section "ACP agent chat" in `docs/architecture.md` explains why the paths exist.

1. **`/ws` requests.** Agent, session, prompt, permission, catalog, install, project, store and watch operations. A browser or phone sends them over the `/ws` WebSocket. The desktop sends the same frames over a Tauri `ipc::Channel` (`ws_channel_*`).
2. **Host-local Tauri commands.** Operations that only make sense on the desktop host: settings overrides, credentials, MCP probes and OAuth, Claude Account management, and legacy history.
3. **HTTP routes.** The few `/acp/*` and `/host/*` routes a browser calls outside `/ws`. Each one mirrors a `/ws` request or a Tauri command.

The tables below are checked against the code. `scripts/acp-reference.ts` reads the lists from the source, and `scripts/acp-reference.test.ts` fails when a table and the source disagree. To print the current names, run `bun run scripts/acp-reference.ts`. The `<!-- acp-reference:... -->` comment above each table is the marker the test reads, so keep it directly above its table.

### Host-local Tauri commands

These are the `acp_*`, `claude_accounts_*`, `ws_channel_*` and `codex_cli_auth_status` entries of `tauri::generate_handler!` in `src-tauri/src/lib.rs`. The `acp_history_*` commands return `IpcResult<T>`. The other commands return their value or reject the `invoke` with an error string.

<!-- acp-reference:tauri-commands -->
| Command | Purpose |
| --- | --- |
| `ws_channel_open` | Opens one `/ws` relay connection over a Tauri `ipc::Channel` and returns its connection id. The channel receives one string per `/ws` frame, starting with `auth_required`. |
| `ws_channel_send` | Queues one inbound frame for a connection. The reply only acknowledges the queue. The answer to the request arrives on the channel. |
| `ws_channel_close` | Closes one connection. Unknown ids are ignored. |
| `acp_factory_key_status` | Returns whether the OS keychain holds a Factory Droid API key. |
| `acp_factory_key_save` | Validates a candidate key through a temporary Factory Droid process, then stores it in the keychain. Browser equivalent: `POST /acp/factory-key`. |
| `codex_cli_auth_status` | Runs `codex login status` and returns `{state}` with `signed-in`, `signed-out` or `unavailable`. Never returns credential text. |
| `acp_probe_runtime` | Reports whether the registry launchers `npx` and `uvx` are on `PATH`. |
| `acp_probe_mcp_server` | Opens a fresh MCP client connection to the given server config, calls `initialize` and `tools/list`, closes the connection, and returns the status and the tool list. |
| `acp_mcp_oauth_start` | Starts the MCP OAuth flow for a server URL. Discovers the endpoints, registers a PKCE client, opens the authorization URL in the system browser, waits for the redirect on a local HTTP server, and stores the token. Desktop only. |
| `acp_mcp_oauth_has_token` | Returns whether a stored OAuth token exists for a server URL. Does not check the token's validity. |
| `acp_mcp_oauth_disconnect` | Deletes the stored OAuth token for a server URL. |
| `acp_answer_mcp_install` | Desktop answer to a chat MCP install card, from the `main` webview only. Payload: `requestId`, `sessionId`, `decision` (`decline`, `preview`, or `approve`), optional `inputs` and `secretValues`, and `planId` plus `launchDigest` on approve. The first answer wins. A remote client uses the `/ws` request instead. |
| `acp_set_turn_timeout` | Sets or clears (`null`) the hard turn timeout override, in seconds. `TROUPE_ACP_TURN_TIMEOUT_SECS` takes precedence. |
| `acp_set_turn_idle_timeout` | Sets or clears the turn idle timeout override. `0` is rejected. `TROUPE_ACP_TURN_IDLE_TIMEOUT_SECS` takes precedence. |
| `acp_set_session_new_timeout` | Sets or clears the `session/new` timeout override. `0` is rejected. `TROUPE_ACP_SESSION_NEW_TIMEOUT_SECS` takes precedence. |
| `acp_set_session_reopen_timeout` | Sets or clears the `session/load` and `session/resume` timeout override. `0` is rejected. `TROUPE_ACP_SESSION_REOPEN_TIMEOUT_SECS` takes precedence. |
| `acp_set_agent_idle_window` | Sets or clears the App Preferences override of how long an idle agent stays alive. `0` is rejected. `TROUPE_AGENT_IDLE_REAP_SECS` and a locked server window take precedence. Browser equivalent: `POST /host/agent-idle-window`. |
| `acp_get_agent_idle_window` | Returns the idle window in use as `{secs, source}`, with `source` one of `env`, `operator`, `setting` or `default`. Browser equivalent: `GET /host/agent-idle-window`. |
| `acp_fetch_registry_snapshot` | The registry check behind "Check for updates". Takes `forceRefresh?`, shares the catalog's snapshot cache, and fails when the host has no catalog store. `/ws` equivalent: `fetch_acp_registry_snapshot`. |
| `acp_install_registry_binary` | Legacy desktop-only install of a registry release archive (`agentId`, `archiveUrl`, `cmd`, `args?`) into `<app data dir>/acp-registry-binaries/<agentId>`. The archive URL must be `https`. The verified install is `install_acp_agent`. |
| `claude_accounts_list` | Returns the Claude Accounts snapshot. `/ws` equivalent: `list_claude_accounts`. |
| `claude_accounts_usage` | Returns the usage windows of every Account. `force` refreshes reads older than 60 seconds. `/ws` equivalent: `list_claude_usage`. |
| `claude_accounts_login` | Runs the Claude browser login for one Account and resolves when it finishes. Desktop only. `/ws` `cancel_claude_login` stops it. |
| `claude_accounts_set_default` | Chooses the Default Account. `/ws` equivalent: `set_default_claude_account`. |
| `claude_accounts_set_project` | Chooses a Project's Account, or clears it with `null`. With `expectedAccountId`, applies only while the Project still uses that Account; returns whether it applied. `/ws` equivalent: `set_project_claude_account`. |
| `claude_accounts_set_chat` | Chooses the Account of one chat, or makes it follow its Project again with `null`. With `expectedAccountId`, applies only while the chat still runs on that Account; returns whether it applied. `/ws` equivalent: `set_chat_claude_account`. |
| `claude_accounts_set_auto_switch` | Turns automatic switching at a usage limit on or off (default off; the store keeps it under `autoSwitchOptIn`, so an `autoSwitch: true` from an older build reads as off; every save also writes `autoSwitch` with the same value for older builds). `/ws` equivalent: `set_claude_auto_switch`. |
| `acp_history_list` | Returns `{sessions, legacyImportComplete}`. The sessions come from the host's durable session index (`SessionPersistence`) and are empty when the host opened no persistence. |
| `acp_history_get` | Returns one session's `{metadata, messages, toolCalls?}` payload from the host store, or `null` when absent. |
| `acp_history_get_tail` | Same as `acp_history_get` for the last `limit` messages (default 50, clamped to 1-500) and their tool calls. |
| `acp_history_get_before` | One older page: the newest message at or before `beforeSeq` plus at most `limit` messages before it (default 50, clamped to 1-500), their tool calls, and `exhausted` once the page reaches the first stored message. `null` when absent. |
| `acp_history_delete` | Deletes a persisted session and notifies `chat_history` watchers. Returns `true` when it deleted and `false` when the session was already absent. |
| `acp_history_save` | Legacy write path for the renderer's one-shot wipe migration. Writes the legacy store, then imports it into the host store. |
| `acp_history_flush` | Flushes the legacy chat-history store. |
| `acp_history_mark_legacy_import_complete` | Marks the legacy store as imported and converges the host store. |
| `acp_history_list_legacy` | Lists the legacy store so the wipe migration can verify what it wrote. |
| `acp_history_get_legacy` | Reads one legacy payload for the same verification. |

Each `TROUPE_*` variable in these rows is also read under its old `TERMUL_*` name, which logs one deprecation warning per process. A `TROUPE_*` value that is not blank wins.

### `/ws` requests

A request frame is `{id, type, payload, command_id?}`. The reply is `{id, ok: true, payload?}` or `{id, ok: false, err: {code, message, details?}}`. Payloads use camelCase. The shared contract is `src/shared/types/web-protocol.types.ts` (`WS_REQUEST_TYPES`, `WS_COMMAND_CLASSES`, `WS_ERROR_CODES`). The Rust dispatcher is `src-tauri/src/web/ws/dispatch.rs`.

The class column is the request's command class, defined in `src-tauri/src/web/command_ledger/class.rs`. A `create` or `command` request carries a client-minted `command_id`, and a resend of the same id returns the first outcome without running the request again. An `idempotent` or `read` request carries no id.
Crew member apps are saved as registry ids on the member's home chat, including on upsert and reuse. Launch and host reopen resolve current enabled entries through the saved-chat resolver; unavailable entries are skipped and logged by count. The normal transport gate and OAuth injection apply. Resolved configs and credential values are never written to chat metadata. Changes apply at the next launch or reopen, without hot-swapping a live session. If chat history is unavailable or its record is gone, saving the selection logs a warning while the member open or upsert succeeds; host reopen retries from the member record. The session of a member's chat is told its notes in a hidden, bounded MEMORY.md block that explains how to append notes and prohibits secrets (see [What a member's session is told](#what-a-members-session-is-told)); when memory is too large the newest end is sent and the block says it is truncated. `canAsk` remains stored and validated without enforcement in this unit.



<!-- acp-reference:ws-requests -->
| Request | Class | Purpose |
| --- | --- | --- |
| `authenticate` | read | Connection handshake, not agent sign-in. Checks `protocolVersion` and the `deviceId` and `clientInstanceId` identity. A v2 signed connection then requires exactly one secret: a device credential or signed one-time `pairingCode`; legacy connections use the web token only when the host has a gate, and host-local connections may present `hostLocalToken`. Pairing redemption creates the device and returns its credential once; a same-key retry recovers the same credential for 120 seconds after the first redemption. |
| `get_auth_status` | read | A signed device's own registry state: `{deviceId, approval, access}`. The only request a pending (not yet approved) device may make; everything else is `DEVICE_PENDING`. Legacy token and host-local connections carry no registry device and are refused `AUTH_NOT_A_DEVICE`. |
| `pairing.create` | command | Mints a short-lived single-use pairing URL, `{access}` → `{url, expiresAt}`. Only an approved full-control device or the host-local operator may call it; view-only and legacy-token principals are refused `PAIRING_NOT_AUTHORIZED`, while pending devices are refused `DEVICE_PENDING`. Remote policy `Off` is refused `REMOTE_POLICY_OFF`, and `ViewOnly` caps the grant. The plaintext code exists only in this reply URL; the host keeps only `sha256(code)` in memory, accepts it inside the 120-second TTL, and never logs or ledgers it. Redemption attempts are rate-limited per edge-visible client address (so tunnel clients do not share the host's loopback bucket) and globally. A device paired with a code from a device that may not approve when the code is redeemed starts with approving explicitly off (see [Devices that may not approve](#devices-that-may-not-approve)). |
| `push.config` | read | Returns `{publicKey, supported: true}` using the persisted VAPID public key. Requires a live approved, non-revoked device. Initial key creation uses `TROUPE_VAPID_SUBJECT` (mailto/HTTPS), defaulting to `https://troupe.dev`; a persisted contact is preserved. |
| `push.subscribe` | idempotent | Registers `{subscription: {endpoint, keys: {p256dh, auth}, expirationTime?}, origin, hideContent, kinds?}` and returns `{id}`. The principal supplies deviceId. Validates endpoint, P-256/auth keys, origin, future expiration and the 8 KiB request cap; limits registration to 10/minute and 4 endpoints per device, updating an existing endpoint in place. `kinds` lists the only pushes to send: `permission-needed`, `question-waiting`, `turn-finished`, `turn-failed` (a turn that ended with `error`, `timeout` or `crashed`; `turn-finished` is every other end), `device-paired`, `device-changes-requested`. Without the field every push is sent, an empty list sends none, and an unknown word is ignored. Registering the endpoint again replaces the list and keeps the id. Storage uses owner-only atomic `remote/push.json` writes with a 1 MiB total cap and Unix-millisecond timestamps. Stale generations and revoked devices are inert; revoke removes their records. |
| `push.unsubscribe` | idempotent | Removes the calling device's subscription by `{id}` and returns `{}`. Missing ids and another device's ids both return `PUSH_NOT_FOUND`; pending or revoked devices cannot call it. |
| `devices.list` | read | Lists public paired-device records as an array. Records contain id, name, platform, first/last seen, access, approval, revoked, `canApprove` and `changesRequested` only — never `publicSpki`, `credentialHash`, or the approval-code hash. `canApprove` is the effective permission-answer capability: owner-enabled, approved, non-revoked and full-control; it is omitted when false for additive-wire compatibility. `changesRequested: true` marks an approved view-only device waiting for the owner to let it make changes. |
| `devices.revoke` | idempotent | Revokes `{deviceId}` and returns `{deviceId, revoked: true}`. The registry write commits before live disconnects begin. |
| `devices.approve` | command | Approves `{deviceId}` when its six-digit pairing approval code matches (constant time) and sets its access; returns the public device. The same request approves a device's request to make changes (`changesRequested`) with the code that device shows: it gets the requested access (normally `full-control`, refused with `REMOTE_POLICY_VIEW_ONLY` under a view-only administrator policy) and its live sockets reconnect with `1012 DEVICE_ACCESS_CHANGED`. The code is cleared by the decision and is never ledgered. Full control given by a device that may not approve stores approving explicitly off (see [Devices that may not approve](#devices-that-may-not-approve)). |
| `devices.set_access` | idempotent | Sets `{deviceId, access}` on an approved, non-revoked device and returns the public device. `full-control` is refused with `REMOTE_POLICY_VIEW_ONLY` while administrator policy caps remote access at view-only. The device's live sockets close with `1012 DEVICE_ACCESS_CHANGED` and reconnect with the new access. Full control given by a device that may not approve stores approving explicitly off (see [Devices that may not approve](#devices-that-may-not-approve)). |
| `device_set_can_approve` | command | Sets `{deviceId, canApprove}` on an approved, non-revoked device and returns the public device. `canApprove` on the wire is the effective capability. The stored preference is unset (follows access), on, or off; an explicit off survives a later promotion to full control. Like the other device-administration commands it needs an approved full-control or host-local caller. A device cannot turn approving on for itself (`APPROVE_SELF_GRANT`), and one that may not approve cannot turn it on for another device (`APPROVE_NOT_ALLOWED`). An old shared-token (compatibility) device is refused `DEVICE_ACCESS_COMPAT_UNSUPPORTED`. The outer frame requires `command_id`; a same-fingerprint resend replays the first outcome. The owner preference may be edited while a device is view-only, but it takes effect only with full control. The host-local entry always can approve and is `DEVICE_HOST_LOCAL_IMMUTABLE`. Open device lists refresh through the same secret-free `device.approved` announcement as access changes. |
| `devices.reject` | idempotent | Permanently rejects a pending `{deviceId}`, clears its approval code and returns `{deviceId, rejected: true}`; repeating rejection succeeds, while an approved or revoked device is refused with a typed code. On a device with `changesRequested` it declines only the request: the device stays approved and view-only, and `device.approved {deviceId, access: "view-only"}` refreshes open device lists. |
| `devices.restore` | idempotent | Restores a removed (revoked), approved `{deviceId}` and returns the public device, now view-only with no approval code; open device lists refresh on `device.approved`. A device that was never removed is refused `DEVICE_NOT_REVOKED`, a pending or rejected one `DEVICE_NOT_APPROVED`, and an old shared-token (compatibility) device `DEVICE_RESTORE_COMPAT_UNSUPPORTED` (it must pair again). |
| `devices.forget` | idempotent | Deletes the record of a removed (revoked) or rejected `{deviceId}` and returns `{deviceId, forgotten: true}`; any other device is refused `DEVICE_NOT_REMOVED`. A device that may not approve is refused `APPROVE_NOT_ALLOWED` for a record whose approving is explicitly off (see [Devices that may not approve](#devices-that-may-not-approve)). The registry keeps a tombstone of the device key (or compatibility id), so Troupe Connect and legacy-token enrollment keep refusing it; only a new pairing code admits it again. Open device lists refresh on `device.revoked {deviceId}`. |
| `devices.request_changes` | command | Sent by the device itself: an approved view-only device that signed in through Troupe Connect asks to make changes. Returns `{deviceId, approvalCode}`. A new code is sent to device managers as `device.paired {device, approvalCode}` (push: "{device} wants to make changes") so this computer can show the request. Asking again while the request is open returns its current code for up to 10 minutes with no registry write and no new event, so the code does not change while the owner compares it; clients ask only when they hold no code for this host and device. New codes are limited to one per device per minute (`DEVICE_CHANGES_TOO_SOON`) and, after the owner declines, to none for 10 minutes (`DEVICE_CHANGES_DENIED`). Refused with `DEVICE_CHANGES_HOST_VIEW_ONLY` while the host-wide "Let my devices make changes" switch is off for that connection (the same ceiling a new Troupe Connect device enrolls with; clients say "{computer} lets devices view only"), `DEVICE_CHANGES_NOT_ALLOWED` for any other device, `REMOTE_POLICY_VIEW_ONLY` under a view-only policy, and `PAIRING_PENDING_LIMIT` when pending devices plus open requests already fill the shared limit (32). Never ledgered. |
| `ping` | read | Keeps the host's silent-peer watchdog fed and returns an ok reply. |
| `spawn_agent` | create | Starts an agent subprocess, completes `initialize` (30 s budget, 120 s for the old Antigravity server; `TROUPE_ACP_INIT_TIMEOUT_SECS` overrides it for every agent, and a timeout fails with `initialize timed out after <budget>`), and returns the spawn metadata and the agent's capabilities. On `/ws` the client waits 150 s for this call and for `start_antigravity_account_login`, whatever the initialize budget, so a `TROUPE_ACP_INIT_TIMEOUT_SECS` above about 150 s does not help a browser client; the desktop app has no such timer. When the agent's connection closes, `agy acp` gets up to 3 s and the old Antigravity server up to 8 s to exit on stdin EOF (so its Windows launcher removes its `%TEMP%\_MEI*` unpack folder) before its process tree is terminated; other agents are terminated at once. Optional `projectId` selects the Project's Claude, Codex and Antigravity Account. Optional `sessionId` names the existing chat the agent opens; a managed Claude agent then runs that chat's own Account when it has one. An Antigravity spawn fails when the Antigravity Account list cannot be read. For `acp-registry:codex-acp` launched as `npx -y @agentclientprotocol/codex-acp@X.Y.Z`, the host first installs that version once into `<state dir>/acp-registry-binaries/.codex-acp-npm/<version>` (15 min budget, outside the initialize budget; the install continues if the caller stops waiting) and runs the installed adapter. A failed install falls back to the `npx` launch. |
| `kill_agent` | idempotent | Stops an agent. Every live session of the agent ends with `session_closed`. With `cancelSignIn: true` the request does not queue behind a pending `authenticate_agent` of that agent. |
| `list_agents` | read | Returns the live agents as identity-and-capability summaries. |
| `authenticate_agent` | command | Runs one of the agent's advertised ACP auth methods (`{agentId, methodId}`). Stores no reply. On an Antigravity sign-in agent it ends after 10 minutes, or when the agent stops. |
| `cancel_agent_auth` | idempotent | Cancels the `authenticate_agent` that waits on an agent (`{agentId}`): the host sends `$/cancel_request` for it and replies `{cancelled}` (`false` when none waits). It does not queue behind the sign-in. The cancelled `authenticate_agent` fails with `AUTHENTICATE_CANCELLED`, at the latest 5 s later when the agent does not answer. |
| `logout_agent` | idempotent | Calls the agent's ACP `logout`. |
| `acp_deliver_auth_redirect` | command | Replays a pasted loopback OAuth redirect URL to the agent's callback listener on the host and returns `{status}`. In the Antigravity code flow `url` is the pasted code. It does not queue behind `authenticate_agent`. Stores no reply. |
| `create_session` | create | Creates a session (ACP `session/new`) in a registered project. When Cursor, or Claude for a client that sends `askFolderTrust: true`, refuses an untrusted folder, the error message starts with `Workspace Trust Required: `. A non-ephemeral retry with `trustWorkspace: true` trusts that folder. A promotable Claude session in such a folder opens without the settings of the folder, and its reply has `folderTrustPending: true`: the client must not promote it. A device that may not approve cannot send it. |
| `load_session` | command | Reopens an agent session with ACP `session/load`. |
| `resume_session` | command | Reopens an agent session with ACP `session/resume`. The reply carries `replaySnapshot: null`, because history comes from `get_session_payload` and `recover_session_snapshot`. |
| `close_session` | command | Closes a session and leaves the agent running. A running turn is cancelled first. |
| `list_sessions` | read | Lists the sessions the agent reports (`session/list`). Optional `projectId`, `cwd` and `cursor`. On the web `/ws` carrier (including view-only peers) a supplied `cwd` is canonicalized — it must exist; `..` and symlinks cannot walk out — and is accepted only when the resolved path sits inside a registered project's canonical root (both sides are canonicalized and compared component-wise). With `projectId`, that project only; without `projectId`, any registered project. If `cwd` is omitted, the host uses the named project or the host default. Desktop IPC still takes `cwd` as the listing folder. |
| `register_discovered_session` | command | Persists metadata for an agent-owned session that `list_sessions` returned. |
| `import_agent_session` | command | Imports a session another client created, such as a Claude Code chat. Payload: `agentId`, `sessionId`, `cwd`, optional `title`, `updatedAt` (ms) and `projectId`. The host registers the session, captures the history that ACP `session/load` replays into the durable log, then closes the agent session. The reply carries the session metadata. Errors: `duplicate` when the id is already in the chat history or an import of it is running; `unsupported` when the request is invalid, the agent replays no history or the session cannot be saved; any other agent error (such as `not_implemented`, `not_found` or `agent_auth_required`) keeps its mapped code. Open the imported chat with `resume_session`, or with `load_session` for an agent without `session/resume`. |
| `fork_session` | create | Copies a Claude, Codex, OpenCode or Pi chat into a new, closed chat. OpenCode copies whole chats only. Payload `{sessionId, beforeMessageId?}`. Without `beforeMessageId` the whole chat is copied; with it (the `id` of a user message in the session payload) the copy ends before that message. An agent that can fork carries `capabilities._meta["troupe/fork"] = {supported: true, atMessage}`. The host starts a short-lived adapter process for the fork, reads the cursors with `_session/read` and calls ACP `session/fork`. For Codex see also "Codex session extensions". The new chat has the same project, folder, agent, account, model and MCP servers, a copy of the saved history up to that point, and the title with ` (fork)` added. The reply is its chat history entry. Open it with `resume_session`. Errors: `not_found` (unknown chat, message or project), `unsupported` (this chat, agent or message cannot be forked, or the project is archived), `FORK_BUSY` (a reply runs, or the chat is moving or being forked), `FORK_FAILED`, `project_busy`; any other agent error keeps its mapped code. |
| `delete_agent_session` | idempotent | Asks the agent to delete one of its sessions. Refused with `not_the_personal_chat` for a crew member's chat that is not its personal one, before the agent hears of it. With `stored: true` the host deletes the OpenCode session of a stopped chat in a short-lived process. |
| `dispose_ephemeral_session` | command | Disposes a backend-ephemeral session, such as a warm-pool or utility session. |
| `promote_session` | command | Turns an ephemeral session into a durable one, so its first real prompt persists. |
| `send_prompt` | command | Starts a prompt turn. `turnId` is the `command_id`. The reply is the stop reason or a receipt. `CREW_CANNOT_ASK_FIRST` when a crew member that has to ask first, by its own setting or by that of a group it still works for, cannot be put in a mode that asks (see [Members that ask first](#members-that-ask-first)). `not_the_personal_chat` for a crew member's chat that is not its personal one. `TURN_STOPPED_BEFORE_SENT` when `cancel_prompt` came while the host was still getting the chat ready: the agent never got the prompt and nothing is recorded. A resend of a `turnId` in that time waits, and gets the same refusal when the first try is refused. A stopped `turnId` is never sent: a later resend gets `TURN_STOPPED_BEFORE_SENT` too (the host remembers the last 64 until it restarts). |
| `cancel_prompt` | idempotent | Cancels the running turn of a session, or the one that is about to start: a `send_prompt` the host is still getting ready is then not sent. |
| `steer_prompt` | command | Sends user input into the session's running turn (`_session/steering`) without opening a turn. Payload `{agentId, sessionId, text \| content, steerId?}`. Replies `{outcome: "injected"}`, or `{outcome: "promptRequired", reason}` when no turn runs (the client sends it as a prompt). `unsupported` for an agent that does not advertise `_meta.steering.supported`. On `injected` the host records `user_steer` before the agent's next event of the session. For OpenCode it records it after the message being written, and a steer also reaches work outside a turn. A command that needs its own turn gets `promptRequired` with reason `commandNeedsTurn`. When the agent does not answer in time, the reply is `outcome_unknown`. A crew member's chat that is not its personal one refuses with `not_the_personal_chat`. |
| `stop_subagent` | idempotent | Stops one subagent of a chat: `session/cancel` for its child session when the agent offers a stop. Replies `{ outcome: "sent" \| "already_ended" }`; `not_found` or `unsupported` otherwise. |
| `subagent_settings_get` | read | The orchestrated sub-agent settings: `{ enabled, maxRunning, maxDepth, profiles: [{ id, agentId, agentName, enabled, model, mode, configOptions, approvals, description, implicit }] }`. `agents` is always `[]`, kept so a 0.5.x client does not crash; it goes in 0.7.0. `profiles` lists the stored profiles in the user's order, then an implicit default (`implicit: true`, `id` and `agentId` both the agent's listing key) for each launchable agent that no stored profile points at. `agentName` is `null` when the profile's agent is not installed. `model`, `mode` and `description` are `null` when unset, and `approvals` is `ask` or `allowAll`. Open to view-only peers; `unsupported` on a host without the engine. |
| `subagent_settings_set` | idempotent | Payload: `{ enabled?, maxRunning?, maxDepth?, deleteProfiles?: [id], upsertProfiles?: [{ previousId?, profile }] }`, where `profile` has the view's fields without `agentName` and `implicit`. An omitted field keeps its value. The host applies the gates, then the deletes, then the upserts. A delete of an unknown id does nothing. An upsert replaces the whole profile that `previousId` names (a stored or implicit profile, which must exist), else the stored profile with the same `id`, else it appends. The host trims each `id` and maps a bare installed agent id to its `acp-registry:` listing key. Replies the new view. `VALIDATION_ERROR` for an unknown field (the removed `agents`, `models` and `descriptions` included), an out-of-bounds value, two profile ids that differ only by ASCII case, a profile id that is another agent's listing key ignoring ASCII case, a malformed id, or a blank model, mode or description. A refused call changes nothing. One connection's settings reads and writes run in the order sent. From a device that may not approve, a patch that lets a sub-agent ask less is `APPROVE_NOT_ALLOWED` (see [Devices that may not approve](#devices-that-may-not-approve)). |
| `get_chat_mcp_servers` | read | Payload `{ sessionId }`. The chat's saved MCP server list: `{ sessionId, serverIds, maxServers }`, where `serverIds` are ids of entries of the host's MCP server list (`shared/lww/acp/mcp-servers`), or `null` when the chat has none saved. The host saves the list whenever a client creates, loads or resumes a durable chat with `mcpServers`, or promotes a warm chat to durable. Each config maps to the one entry with its launch (transport, command and args or url, and env or headers by name and value, compared in memory only, on the client's config before the host adds any OAuth header), or, when several entries share that launch, to the one with its name; a name alone, an ambiguous launch or other credential values map to nothing. When every server maps, the ids replace the saved list; when some do not (a project's own server, an entry renamed or switched off), the mapped ids are added after the saved ones while the list has room under 64, and no saved id is dropped. The built-in `troupe` server, OAuth headers, env and header values are never saved. A list the host builds itself (reopen on send, an account move, a sub-agent child) is never saved. Reopen on send and an account move launch with the saved list whenever the chat has one (`[]` included), even if the host still holds the list of its last launch; a saved list on a host with no MCP server list to resolve it from launches no user server; only a chat with no saved list keeps that last list. When the host opens a chat without a client list, it resolves the saved ids against the current list, skips ids that are gone or disabled and servers whose transport the agent cannot take, and attaches the rest with the same OAuth injection and transport gate as a client list. A load or resume always connects the host's own `troupe` server too, with or without a list. A sub-agent child, on start and on reload, inherits its parent's saved list, or for a parent with no record the list its live session opened with, else the root chat's. Open to view-only peers. `not_found` for an unknown chat; `unsupported` without durable history. |
| `set_chat_mcp_servers` | idempotent | Payload `{ sessionId, serverIds: [id] \| null }`; `serverIds` is required. Replaces the chat's saved list (`null` forgets it, and the chat then opens with whatever its client sends; `[]` saves a choice of none). Ids are trimmed and de-duplicated but not looked up, so an id the list does not hold yet is kept and skipped at open. Applies on the chat's next launch or reopen; a live session keeps its servers. Replies the same view as `get_chat_mcp_servers`. `VALIDATION_ERROR` for a missing `serverIds`, more than 64 ids sent (repeats count), an empty id or one longer than 200 characters; `not_found` for an unknown chat; `CHAT_MCP_WRITE_FAILED` when the record could not be written. |
| `crew_requests` | read | `{requests}`: pending first, then the last 50 resolved; see Crew approvals below. |
| `crew_rules` | read | `{rules}`: host-owned member approval rules. |
| `crew_always_asks` | read | Fixed `[{id, label}]` categories; see Crew approvals below. |
| `crew_addresses` | read | `{query?, after?}` → `{addresses, total, next?}`: the addresses Troupe knows, the newest first, 100 at a time; see [The addresses Troupe knows](#the-addresses-troupe-knows). |
| `crew_address_forget` | command | Write access and `command_id`; `{address, undone?}` returns `{total}`. Takes an address out of what Troupe knows, or with `undone: true` puts it back as it was. The command ledger keeps a digest of the address and never the address. |
| `crew_request_edit` | command, receipt-only | Write access and `command_id`; `{requestId, text}` rejects the pending tool then queues a replacement user prompt. A signed device must also be allowed to approve (`APPROVE_NOT_ALLOWED` before anything is rejected or saved). Returns `{requests}`; the prompt waits when the chat's agent is not running. The reply can hold drafts, so a resend answers a receipt only; the crew watch has the list. |
| `crew_request_check` | command, receipt-only | Write access and `command_id`; `{requestId}` refuses the pending request and has its member look again at what is strange in it, in one more turn. A signed device must also be allowed to approve. For a check that is `not_delivered` it is "Try again". Returns `{requests}`. See Crew approvals below. |
| `crew_rule_set_enabled` | command | Write access and `command_id`; `{ruleId, enabled}` returns `{rules}` and publishes the Crew view. Turning a rule on also needs a device that may approve (`APPROVE_NOT_ALLOWED` before anything is saved); turning it off does not. |
| `crew_rule_delete` | command | Write access and `command_id`; `{ruleId}` returns `{rules}` and publishes the Crew view. |
| `crew_rule_from_request` | command | Write access and `command_id`; `{requestId, label?, seenFiles?}` saves the host rule, answers allow-once, and turns the rule on once that answer counted. A new rule is off until then, so it lets nothing through in between; a rule that cannot be saved answers nothing, and an answer that did not count leaves no rule and turns none on. A signed device must also be allowed to approve (`APPROVE_NOT_ALLOWED` before a rule is saved or the request is answered). `seenFiles` and its refusals are those of `respond_permission`; send it only for a request with `files`, because an older host refuses a field it does not know. Returns `{rule}`. |
| `crew_routines` | read | `{memberId?}` or `{groupId?}` → `{routines, groupRoutines}`: those of every member and every group, or of one; see Crew routines below. |
| `crew_routine_runs` | read | `{memberId?, groupId?, routineId?, limit?, before?, beforeRunId?}` → `{runs}`, newest first; `limit` is 1 to 100, default 20. |
| `crew_routine_save` | command | Write access and `command_id`; creates or changes a routine and approves what it saved. Returns `{routine}`. |
| `crew_routine_approve` | command | Write access and `command_id`; `{routineId, revision, enabled}` approves a member's proposal. Returns `{routine}`. |
| `crew_routine_set_enabled` | idempotent | Write access; `{routineId, enabled}` returns `{routine}`. |
| `crew_routine_seen` | idempotent | Write access; `{routineId}` sets `unseenFailures` to 0 and returns `{routine}`. |
| `crew_routine_run_now` | command | Write access and `command_id`; `{routineId, revision?}` starts a run and returns `{run}`; a stale `revision` is `REVISION_CONFLICT`. |
| `crew_routine_cancel_run` | idempotent | Write access; `{runId}` returns `{cancelled}`, false when the run is not in progress. |
| `crew_routine_delete` | idempotent | Write access; `{routineId, revision?}` cancels its run and returns `{}`, also when it was already deleted; a stale `revision` is `REVISION_CONFLICT` and deletes nothing. |
| `crew_routine_ask` | command | Write access and `command_id`; `{memberId, text, forGroup?}` sends the sentence to the member's home chat and returns `{chatId}`. `CREW_CANNOT_ASK_FIRST` and `TURN_STOPPED_BEFORE_SENT` as for `send_prompt`. |
| `crew_app_checks` | read | Write access, because it starts the member's apps; `{memberId}` → `{apps}`, the tools a routine can check; see Event routines below. |
| `crew_app_sample` | read | Write access, because it calls the app; `{memberId, serverId, tool, arguments, items?, key?, time?}` → `{lists}`; see Event routines below. |
| `crew_page_try` | read | Write access, because it fetches the page; `{url}` → `{foundAt?, changes, preview, prices}`, what a routine can watch there; see Page routines below. |
| `crew_page_look` | read | Write access, because it fetches the page; `{routineId}` → `{routine}` after a look at its page; see Page routines below. |
| `crew_initiative` | read | `{memberId?}` → `{members, ideas, offers}`: what members may do unasked, their looks and their ideas, and the rules to offer (see Crew initiative). |
| `crew_initiative_set` | command | Write access and `command_id`; changes one member's settings at `baseRevision` and returns `{member}`. `level: "act"`, a higher `maxActsPerDay` and another time zone while the member acts also need a device that may approve (`APPROVE_NOT_ALLOWED` before anything is saved). |
| `crew_look_save` | command | Write access and `command_id`; creates or changes a look and returns `{look}`. |
| `crew_look_delete` | idempotent | Write access; `{lookId, revision}` cancels its run and returns `{}`, also when it was already deleted. |
| `crew_idea_start` | command | Write access and `command_id`; `{ideaId, text?}` sends the idea to its member's home chat and returns `{chatId}`. `CREW_CANNOT_ASK_FIRST` and `TURN_STOPPED_BEFORE_SENT` as for `send_prompt`. |
| `crew_idea_answer` | idempotent | Write access; `{ideaId, answer}` with `dismiss`, `mute` or `restore` returns `{idea}`. |
| `crew_topic_unmute` | idempotent | Write access; `{memberId, topic}` returns `{member}`. |
| `crew_rule_offers` | read | `{memberId?}` → `{offers}`: rules a person may want after allowing the same thing again and again (see Rule offers). |
| `crew_rule_offer_answer` | command | Write access and `command_id`; `{offerId, answer}`: `accept` makes the rule and returns `{rule}`, `keep_asking` returns `{}`. `accept` also needs a device that may approve (`APPROVE_NOT_ALLOWED` before anything is saved). |
| `crew_done_alone` | read | `{memberId?, since}` → `{total, groups}`: what members did without asking, at most 7 days back (see Done without asking). |
| `crew_list` | read | The Crew view: `{ version, members, groups, rules, projects?, pausedUntil, pendingMoves?, retainedChats?, roles, truncatedRoles?, asks, takesAnotherAi, takesNewTopic, takesFolders, takesProjects, takesPictures, readOnly, readOnlyReason? }`, where `asks` says how much "Ask me first" asks, for members and in groups (see [Members that ask first](#members-that-ask-first)), each member has `chats`, its chats as `{ chatId, place, ended }` (see [A member's chats](#a-members-chats)), `folders` when it was given any (see [The folders a member works in](#the-folders-a-member-works-in)), and `picture` when it has one of its own (see [A member's own picture](#a-members-own-picture)), `retainedChats` lists let-go members' chats as `{ chatId, memberId, home, place?, name?, avatar?, picture?, leftAt? }` (`home` is the parked folder name under `.let-go/`, or `null` when the member had no folder), and `roles` maps each member id to its `ROLE.md` text (read up to 64 KiB; `truncatedRoles` lists members whose file is longer), `pendingMoves` lists let-go folder moves still to finish, and `readOnly` means the record is kept untouched: a newer Troupe saved it, or it could not be read or backed up (`readOnlyReason` says which). On boot a corrupt file is copied to `crew.json.corrupt-<ms>` before an empty crew loads, and loaded entries that break the upsert rules are dropped after the file is copied to `crew.json.invalid-<ms>`. `unsupported` on a host without Crew. |
| `crew_member_upsert` | idempotent | Payload `{ member, role? }`. Adds or replaces the member with `member.id` (a lowercase slug); the first upsert creates its home folder `<data dir>/crew/<id>/` with `ROLE.md` and `MEMORY.md`, and `role` rewrites `ROLE.md`. The host keeps the stored `createdAt`, `chatId` and `folders`, whatever the client sends. `picture` that is left out stays as it is, and `null` takes it away (see [A member's own picture](#a-members-own-picture)). A new member may not take the id of a let-go member whose chat is still in `retainedChats`, whose folder move is still pending, or whose folder is still under `crew/.let-go/`: that is `VALIDATION_ERROR`, and the message names a free id to hire instead (`<id>-2`, `<id>-3` and so on; the display name can stay the same). So a path an earlier hire's chat, launch or role read still holds is that hire's parked folder or nothing, never a later hire's home. `canAsk` must name other existing members. `oneAtATime` (default `false`) has the member do one thing at a time, for an app that allows one login (see Order under Crew group chats); a member sent without it is saved with `false`. Limits: id 48 characters, name and title 80, avatar and other keys 200, each `brain.configOptions` value 1 KiB, 32 entries per list, `role` 64 KiB, 100 members. The record saves before `ROLE.md`; a pre-rename `ROLE.md` failure keeps the old file, while a post-rename directory-sync failure leaves the new role visible. Both return `CREW_WRITE_FAILED`; landed record and role changes still reach watchers. A record that landed but could not be synced still gets its home and `ROLE.md`, then answers `CREW_WRITE_FAILED`. At start the host makes the missing home of a member on the crew, with an empty role. List/watch replies use a cached committed view refreshed by the writer, rather than reading files during snapshots. Replies the new view; a refused member is `VALIDATION_ERROR`. From a device that may not approve, a change that lets the member ask less is `APPROVE_NOT_ALLOWED` (see [Devices that may not approve](#devices-that-may-not-approve)). |
| `crew_member_let_go` | command | Payload `{ memberId }`. Removes the member from the record, its groups and every `canAsk`, and moves its home folder to `crew/.let-go/<id>-<epoch ms>/`; no file is deleted and its chats stay. The personal chat is listed as a quick chat from then on, and the others stay in no chat list (see [A member's chats](#a-members-chats)). The same save records all of them in `retainedChats` with the parked folder, the member's name and face, and the time: from then on they reopen there, never in a later hire's home (at most 1000 personal chats; past that the oldest is forgotten and no longer reopens). The save that removes the member records the move in `pendingMoves` (at most 100; past that the removal of a member that has a home folder is refused with `VALIDATION_ERROR`). Destination names are at most 90 bytes including any numeric suffix. A visible but non-durable journal save returns `CREW_WRITE_FAILED` and retains removal plus intent without moving the folder. Both parent directories must sync before recovery clears an intent; metadata errors retain it. A move a crash or error interrupted is finished by the next write or boot. When a folder came back at the old place by then, both are kept: it is parked beside the first one as `<id>-<epoch ms>-<n>`. The move is refused, and stays pending, when `crew/.let-go/` is a link or not a folder directly in the crew folder. Hiring that id again is refused (see `crew_member_upsert`). Replies the new view; an unknown member is `not_found`. |
| `crew_picture_add` | idempotent | Write access; `{data}` (`CrewPictureAddPayload`, a small square PNG as base64) stores a picture and returns its mark as `{picture}` (`CrewPictureAdded`). See [A member's own picture](#a-members-own-picture). |
| `crew_picture_get` | read | View access; `{picture}` returns `{picture, data}` (`CrewPicture`), the PNG as base64; `not_found` when no picture with that mark is stored. |
| `crew_folder_add` | idempotent | Write access and a device that may approve; `{memberId, path, insteadOf?}` (`CrewFolderAddPayload`) gives the member a folder to work in and returns the `CrewFolders`. See [The folders a member works in](#the-folders-a-member-works-in). |
| `crew_folder_remove` | idempotent | Write access; `{memberId, folderId, undone?}` (`CrewFolderRemovePayload`) takes one away again, or puts it back with `undone: true`, which needs a device that may approve, and returns the `CrewFolders`. Nothing on the disk is touched. |
| `crew_projects_set` | idempotent | Write access; `{projects}` (`CrewProjectsSetPayload`) makes these ids the projects that everybody in the crew knows, in this order and no others, and returns the `CrewProjects`. An id that is new in the list needs a device that may approve. See [The projects the crew knows](#the-projects-the-crew-knows) |
| `crew_group_upsert` | idempotent | Payload `{ group, baseRevision? }` (`group` is `{ id, name, members, lead?, brief, hopCap, approvals?, archived?, keepsToItself?, answers? }`, `hopCap` 1 to 10, default 3, `brief` up to 8 KiB, at most 32 members and 50 groups). Members and the lead must be crew members, the lead one of the group's. `approvals` is `ask` (default) or `allowAll` and holds for the group's turns, see [Crew approvals (B9)](#crew-approvals-b9). An `archived` group takes no new messages. While a group has `keepsToItself` (default `false`), what members do in it is not told in their own chats, see [What a member knows from its other chats](#what-a-member-knows-from-its-other-chats), and what they learn in it is told only in it, see [Notes of a group that keeps to itself](#notes-of-a-group-that-keeps-to-itself). `answers` is `everyone` (default) or `lead`, see [Who answers in a group](#who-answers-in-a-group). Leaving out `approvals`, `archived`, `keepsToItself` or `answers` keeps the stored value. `baseRevision` refuses an edit over an older state (see [Edits from two devices](#edits-from-two-devices)). From a device that may not approve, a group that becomes `allowAll` is `APPROVE_NOT_ALLOWED` (see [Devices that may not approve](#devices-that-may-not-approve)). Replies the new view. |
| `crew_group_delete` | idempotent | Payload `{ groupId }`. Stops the group's work and deletes its conversation. The chats its members have for the group are deleted too, after the reply (see [A member's chats](#a-members-chats)). A group already gone is not an error. Replies the new view. |
| `crew_group_messages` | read | `{groupId, before?, limit?}` → `{entries, hasMore, olderTurns}`, oldest first; `limit` is 1 to 100, default 50, and does not count turns that are `quiet`, which come besides, nor the `olderTurns`. See Crew group chats below. |
| `crew_turn_steps` | read | `{turnId}` → `{steps}`: the tools the member used in that turn, at most the newest 100, oldest first. |
| `crew_group_file` | idempotent | Write access; `{groupId, fileId, name, mimeType, size, offset, data}` keeps one part of a file for a message that is still to be sent and returns `{received, file?}`. See [Files in a group](#files-in-a-group). |
| `crew_group_send` | command | Write access and `command_id`; `{groupId, text, mentions, files?, newTopic?}` posts a person's message and returns `{entries}`: the message and the turns it began. |
| `crew_group_mark_read` | idempotent | View access; `{groupId, rev}` says that a person has read the group up to `rev` and returns `{groupId, readRev}`, the mark as it stands. See [Reading a group](#reading-a-group). |
| `crew_talk_seen` | idempotent | Write access and a device that may approve; `{memberId, rev}` or `{groupId, rev}` says that a person looked at one of the talks in `unseen` of the `groups` scope and returns `{seen}`. See [What was written there and not seen here](#what-was-written-there-and-not-seen-here) |
| `crew_message_take_back` | idempotent | Write access; `{groupId, messageId}` takes a person's message out of the group while no member has read it and returns `{takenBack, readBy}`. See [Taking a message back](#taking-a-message-back). |
| `crew_turn_stop` | idempotent | Write access; exactly one of `{turnId}` and `{requestId}`; returns `{stopped}`, how many turns were still open. |
| `crew_turn_retry` | command | Write access and `command_id`; `{turnId}` of a `failed` or `stopped` turn queues the same work again and returns `{turn}`. |
| `crew_turn_continue` | command | Write access and `command_id`; `{turnId}` of a turn with `canContinue` lets the members hand off again after they reached the limit and returns the new `{turn}`. |
| `crew_work_answer` | command | Write access and `command_id`; `{workId, rev, answer, rounds?}` (`CrewWorkAnswerPayload`) is a press on the card of a job that goes on until it is done and returns `{work}`. See [Work until it is done](#work-until-it-is-done). |
| `crew_messenger_connect` | command, never replayed | Write access and a device that may approve; `{kind: "telegram", key?}` connects a messenger on the phone, or with the kept key makes a new code or takes the contact back. Returns `{messenger, code?}`. Neither the key nor the code is in the ledger. See [Writing with the crew from a messenger](#writing-with-the-crew-from-a-messenger). |
| `crew_messenger_set` | idempotent | Write access; `{tells}` says whether the crew tells there what nobody asked for there. `tells: true` needs a device that may approve. Returns `{messenger}`. |
| `crew_messenger_disconnect` | idempotent | Write access; `{}` ends the connection, takes the key and all that was kept out of the host and returns `{messenger, keyLeft?, goesOn?}`. |
| `crew_handoffs` | read | `{memberId?, before?, limit?}` → `{turns}`: hand-offs and reached limits, in groups and outside them, newest first; `before` is epoch ms, `limit` is 1 to 100, default 50. |
| `crew_set_paused` | idempotent | Payload `{ pausedUntil }` (epoch ms, or `null` to resume). Replies the new view. Every Crew change also reaches each `crew` watcher; a change to a read-only record is `CREW_READ_ONLY`, a failed write `CREW_WRITE_FAILED`. |
| `crew_member_memory` | read | `{memberId}`: reads MEMORY.md afresh as `{notes:[{id,text,addedAt?,from?,onlyIn?}],file:"MEMORY.md",truncated,canTidy?}`. `addedAt` is Unix seconds. `from` (`CrewNoteFrom`) says who wrote the note as it is now, when and in which chat; it is left out when the host did not see it written, and by older hosts (see [What a member remembers](#what-a-member-remembers)). `onlyIn` has the groups that keep the note to themselves (see [Notes of a group that keeps to itself](#notes-of-a-group-that-keeps-to-itself)). Unmarked nonblank lines (including headings) are notes with a stable text-derived id and no timestamp. Ids are normalized in one pass over the file, so every id in the view is unique; a repeated marker or text-derived id receives the first free `<id>#<n>` suffix. Reads and injected memory are capped at 64 KiB; when the file is longer, `truncated` is true and the view and injection use its newest end. Bytes that are not UTF-8 read as replacement characters. Unknown members return `not_found`; unsafe files return `CREW_WRITE_FAILED`. |
| `crew_member_memory_add` | command, payload | `{memberId,text}`: appends the line `- <text> <!-- crew-note:<id> added:<unix secs> -->` to the file as it is, so a line the member writes at the same moment stays; returns the memory view. Text is trimmed, 1..=500 characters, and control characters, CR/LF and Unicode line/paragraph separators are rejected. Files that are oversized or not UTF-8 refuse edits rather than losing text; an add that would cross 64 KiB returns `VALIDATION_ERROR` and leaves the file unchanged. Requires write access. |
| `crew_member_memory_everywhere` | idempotent | `{memberId,noteId,text}`: the note counts in every chat from now on, wherever it was learned; returns the memory view. MEMORY.md stays as it is, so this also works over 64 KiB. A note that counts everywhere already is no error. `text` is the note as the person saw it. `CREW_NOTE_CHANGED`, with nothing changed, when the note says something else by now or is gone. Requires write access. |
| `crew_member_memory_remove` | command, payload | `{memberId,noteId}`: removes exactly the line whose normalized view id matches, preserving every other byte; returns the memory view with `changeId`, which `crew_remembered_set` takes to put the note back where it was, with its id and date. When the member changes the file meanwhile the host starts over, at most 3 times, then answers `CREW_WRITE_FAILED`. Unknown or ambiguous note ids return `VALIDATION_ERROR`. Requires write access. Files and homes must pass Crew containment and regular-file checks; links are refused. Host memory changes announce the existing `crew` watch. What an agent wrote reaches the `remembered` scope of that watch when its turn is over; clients reread memory then, and when the tab opens. |
| `crew_member_memory_tidy` | command, payload | `{memberId}`: asks the member to tidy its notes, in a turn of its own chat, and returns `{chatId}`. Offer it when `crew_member_memory` has `canTidy: true`: there are 60 notes or 16 KiB of them, and the file can be edited. A host that cannot tidy leaves `canTidy` out. `CREW_MEMBER_BUSY` at once, with nothing sent, while the member works in any of its chats. While the member or the crew is paused it works all the same, like a message of the person. Requires write access. See [A note is changed or dropped](#a-note-is-changed-or-dropped). |
| `crew_remembered_set` | idempotent | `{changeId,undone}` (`CrewRememberedSetPayload`): takes one change of a member's notes back, or puts it in place again, and returns the `CrewRemembered` as it is then. `CREW_NOTE_CHANGED`, with nothing written, when the note is gone or no longer as that change left it, and when the host has lost the words. An oversized file or one that is not UTF-8 is `VALIDATION_ERROR`. Requires write access. |
| `crew_member_open_chat` | idempotent | Payload `{ memberId, goOn? }`. Replies `{ memberId, chatId }`, the member's personal chat; with `goOn` also `changed` and `stopped` (see [A member goes on with another AI](#a-member-goes-on-with-another-ai) and [A new topic](#a-new-topic)). When the member's `chatId` names a chat that an agent owns, or a saved chat with at least one message or tool call, that chat is the answer. A saved chat with neither and no live agent (opened, never used, and its agent since stopped, for example by a restart or an account switch) holds nothing an agent can resume, so the host opens a new chat and records it instead; the unused chat is not deleted, is bound to no member and is listed with `kind: "crew"`, so no quick chat list shows it. A read that fails keeps the recorded chat. Otherwise the host starts the member's `brain.agentId` (a launchable agent key), opens a chat in the member's home folder `<data dir>/crew/<id>/` with no project, applies `brain.model`, `brain.mode` and `brain.configOptions` as a sub-agent profile does, titles it with the member's name and records its id as the member's `chatId` (announced to `crew` watchers; upserts keep it). The chat is stored as a quick chat (`kind: "quick"`, project `__unassigned__`) and listed with `kind: "crew"` with no quick-chat folder, so deleting it never deletes the home folder. One open runs at a time for a member and a place, so a repeat never starts a second chat, and two members never wait for each other. The open is bound to the hire it started for (the member's `createdAt`; a rehire always gets a new one): when the member is let go while the agent starts, even if the id is hired again (possible only when the member left no chat and no folder), the chat is recorded on no one, deleted and its agent stopped, and the reply is `not_found`. The home folder must be a real folder directly in the crew folder (not a link) before the agent starts, the chat registers only if its folder still resolves to that path, and every reopen checks it again. A stopped home chat reopens, and an account move relaunches it, in its member's home; a let-go member's chat reopens or relaunches in its parked folder; a chat recorded in the crew folder that neither owns does not reopen. Only crew chats read the disk for this, on a blocking thread, and the folder stays bound to the owner it was worked out for: when the member is let go before the chat is restored there, the reopen or move is refused and a resend reopens it in the parked folder. For every turn of a member's chat, sent by a client or started by the host (Troupe MCP threads, a sub-agent wake, a continuation after an account move), the host reads the member's `ROLE.md` and `MEMORY.md` (on a blocking thread, up to 64 KiB each, regular files only: a link or a pipe adds no role; the turn is bound to the member's hire when admitted, and what is read after that hire ended is dropped). What the session was not told yet goes with the turn as an extra text block the agent reads (see [What a member's session is told](#what-a-members-session-is-told)); the durable `user_prompt` keeps only what was sent. While the member is `paused`, or `pausedUntil` is ahead, a host-started turn is refused with `CREW_PAUSED`, the code Troupe MCP thread tools answer too; a client's `send_prompt` still runs. `send_to_chat` reaches only chats the calling chat started, so it never reaches a member's home chat (`not_your_chat`). A let-go member's chat stays and its turns carry no role. An unknown or let-go member and an unknown agent are `not_found`, a read-only record `CREW_READ_ONLY`, an agent that does not start or a chat that does not open `CREW_CHAT_FAILED`. View-only connections are refused. |
| `crew_skill_get` | read | `{memberId,skillId}` (`CrewSkillPayload`): one skill whole, a `CrewSkillDetail`. View access. See [What a member knows how to do](#what-a-member-knows-how-to-do), also for the refusals of all eight. |
| `crew_skill_write` | command, payload | `{memberId,skillId?,base?,fields}`: a person writes a skill or changes one, and gets the `CrewSkillDetail`. A change needs `skillId` and the `rev` it was made over as `base`; an older `base` is `REVISION_CONFLICT` with the skill as it is now, unless the words are the ones that are saved already. A line that stays keeps its owner, a new or changed one is the person's. Requires write access, as all below. |
| `crew_skill_set` | idempotent | `{memberId,skillId,on}`, `{memberId,skillId,everywhere}` or `{memberId,learns}`, one at a time; returns the `CrewMemberSkills`. |
| `crew_skill_answer` | idempotent | `{memberId,offerId,keep,fields?}`: keeps an open offer, with the words in `fields` when the person changed them, or refuses it; returns the `CrewSkillOffer` as it is then, with the `skillId` of a new skill. |
| `crew_skill_undo` | idempotent | `{changeId,undone}`: takes a change back, or puts it in place again, and returns the `CrewSkillChange`. `REVISION_CONFLICT`, with nothing changed, unless the skill is as that change left it. |
| `crew_skill_file` | idempotent | `{memberId,skillId,take,seen?}`: after the file of a skill was changed outside, `true` takes its words as the person's and `false` writes ours back; returns the `CrewSkillDetail`. `seen` is the `fileHash` of the detail the person looked at. When the file is another one by now nothing is done: `REVISION_CONFLICT` with the skill as it is now. Without a changed file nothing happens. |
| `crew_skill_give` | command, payload | `{memberId,skillId,to,onSame?}`: a person gives a copy of a skill to each member in `to`. Returns `CrewSkillGiven`, one entry for each of them. See [Giving a skill](#giving-a-skill). |
| `crew_skill_delete` | idempotent | `{memberId,skillId}`: deletes the skill and its file, and returns the `CrewSkillChange` whose `id` takes it back. |
| `set_config_option` | idempotent | Sets one session config option. From a device that may not approve, a value that lets the agent ask less is `APPROVE_NOT_ALLOWED` (see [Devices that may not approve](#devices-that-may-not-approve)). |
| `set_mode` | idempotent | Sets the session mode. From a device that may not approve, a mode that lets the agent ask less is `APPROVE_NOT_ALLOWED` (see [Devices that may not approve](#devices-that-may-not-approve)). |
| `set_model` | idempotent | Sets the session model. |
| `respond_permission` | command | Answers a `permission_request` with `{requestId, optionId?, agentId?, seenFiles?}`. The first answer wins and a later one is `already_resolved`. A yes to a crew request with files may be refused with `CREW_FILE_CHANGED` or `CREW_FILE_UNREADABLE`, and the request still waits; see [The files a request would send](#the-files-a-request-would-send). A signed device principal must currently be approved, non-revoked, full-control and owner-enabled for approvals (`APPROVE_NOT_ALLOWED` otherwise); host-local principals always may approve and legacy principals keep the prior write-only behavior. A `host:` request id is a browser consent ticket: only a connection that passed the host's web-token gate and is subscribed to the ticket's session may answer it (`permission_denied` otherwise), and an answer within 750 ms of the prompt is `rate_limited`. |
| `browser_stop` | idempotent | Stops agent browsing for `{sessionId}` until the user's next prompt, with the same approver rule as browser consent tickets. Desktop parity with the `browser_stop` Tauri command. `unsupported` on a host without the browser. |
| `answer_question` | command | Answers a `question_request`. The first answer wins. |
| `answer_mcp_install` | command | Answers an `mcp_install_request`. Payload: `requestId`, `sessionId`, `decision` (`decline`, `preview`, or `approve`), optional `inputs` and `secretValues`. Approve also sends the card's `planId` and `launchDigest`. A mismatch or a missing plan does not commit. Only a connection that passed the host's web-token gate and is subscribed to that session may answer (`permission_denied` otherwise). The session id must be the install's session. The first answer wins; a later one is `already_resolved`, and an unknown id is `stale`. An answer within 750 ms of the card is `rate_limited`, the same floor as a host ticket. A signed device must also be allowed to approve (`APPROVE_NOT_ALLOWED`). `secretValues` are not logged and the request never enters the receipt ledger. Desktop parity with `acp_answer_mcp_install`. |
| `respond_elicitation` | command | Answers an `elicitation_request`. Stores no reply. An accepted answer to an async question (`asyncDelivery`) while no turn runs starts an ordinary turn with the answer as its prompt. |
| `subscribe` | read | Binds the connection to a session log. Takes an optional `lastSeq` and `logEpoch` cursor and replies `{sessionId, replayed, logEpoch, headSeq}`. |
| `recover_session_snapshot` | read | Returns `{sessionId, watermark, headSeq, logEpoch, events}` so a client can rebuild a session after a `gap` or a `stale` cursor. |
| `get_session_cursor` | read | Returns the durable `{sessionId, watermark}` and, for a known session, `logEpoch` and `headSeq`. |
| `list_persisted_sessions` | read | Returns the durable session index. Empty without durable history. An entry has `startedBy`, the parent chat id, when an agent started the chat with the `start_chat` host tool. `kind` is `"quick"` for a quick chat, `"crew"` for a crew member's home chat, and absent otherwise. A `"crew"` entry has no `projectId`: it belongs to Crew, so no list of quick chats, older chats or project chats shows it. The personal chat of a member who was let go is a `"quick"` entry, and the let-go sends a `chat_history` delta that names it. The chats a member has besides its personal one are never entries, on the crew or let go: the Crew view names them (see [A member's chats](#a-members-chats)). `get_session_payload` and `get_session_payload_tail` still answer a crew chat with `metadata.kind: "quick"`, and add `metadata.crew: true`. |
| `open_persisted_session` | read | Subscribes to a persisted session like `subscribe`. `unsupported` when the host keeps no durable history. |
| `get_session_payload` | read | Returns a session's full payload from the durable log. `not_found` for an unknown id. It can carry the newest `usage` and `plan` (see "Log epochs and the replay cursor"). |
| `get_session_payload_tail` | read | Returns the last `limit` messages of a session and their tool calls, with the same `usage` and `plan` as the full payload. |
| `get_session_payload_before` | read | Returns one older page ending at `beforeSeq`: that message and at most `limit` messages before it, with `exhausted` once the page reaches the first stored message. Same reply as `acp_history_get_before`. |
| `delete_session` | idempotent | Deletes a persisted session. Replies `true` when it deleted and `false` when it was already absent. A quick chat also deletes its folder. A crew member's chat that is not its personal one is refused with `not_the_personal_chat`: only the host deletes it. |
| `rename_session` | idempotent | Sets a chat's user-chosen title (`LocalAlias`), for project and quick chats. Later agent and background titles do not replace it. A blank title or unknown session is refused. |
| `record_agent_switch` | command | Appends a durable `agent_switch` record to a session and delivers it live under the same seq. Refused with `not_the_personal_chat` for a crew member's chat that is not its personal one. |
| `mark_chat_read` | idempotent | Moves the host's shared last-read marker of a chat forward. An older seq is a no-op. |
| `list_acp_catalog` | read | Returns the host's agent catalog with per-agent availability. Takes an optional `refresh`. |
| `set_catalog_opt_in` | idempotent | Sets the host-persisted opt-in for registry augmentation of the catalog. |
| `fetch_acp_registry_snapshot` | read | The registry check behind "Check for updates". Every check bypasses the cache TTL. |
| `get_acp_agent_overlay` | read | The display names, logos and brand colours from Troupe's own registry overlay, as `{overrides, source, fetchedAt?}`. Fetches a new copy when the held one is over an hour old. |
| `install_acp_agent` | command | Installs a catalog agent. The host downloads, verifies the sha256, extracts and activates it atomically. The request is `{agentId}` only. |
| `search_mcp_catalog` | read | Searches the host's MCP server catalog (`{query?, cursor?, limit?}`) and returns one ranked page, `{items, nextCursor, total, updatedAt, sample}`. The desktop sends it over its `ws_channel_*` relay, and `GET /mcp-catalog/search` gives a browser the same answer. |
| `get_mcp_catalog_status` | read | Returns where the catalog comes from and what live sync is doing, `{updatedAt, sample, servers, sync}`. `GET /mcp-catalog/status` gives a browser the same answer. |
| `set_mcp_catalog_sync` | idempotent | Turns live registry sync on or off (`{enabled}`) and returns the new status. A write: shared-live and view-only connections are refused. `POST /mcp-catalog/sync` is the HTTP route. |
| `describe_mcp_install` | read | Returns the generated install form for `{source, choice?}`, or `{outcome: "unsupported", reason}`. `POST /mcp-catalog/install/form` gives a browser the same answer. |
| `plan_mcp_install` | idempotent | Builds an immutable install plan from `{source, choice?, inputs}` with non-secret inputs only. The plan holds the consent view and the launch digest, expires after 10 minutes and is bound to this connection. Needs write. HTTP: `POST /mcp-catalog/install/plan`. |
| `commit_mcp_install` | command | Commits a plan once with `{planId, launchDigest, secretValues}` and returns the resolved entry, secret values included. A changed digest is `MCP_PLAN_MISMATCH`, an old plan `MCP_PLAN_EXPIRED`, and a repeat `MCP_PLAN_CONSUMED`. It never enters the receipt ledger, so a resend of the same `command_id` runs again and gets `MCP_PLAN_CONSUMED` instead of a stored reply. Needs write. HTTP: `POST /mcp-catalog/install/commit`. |
| `cancel_mcp_install` | idempotent | Drops the caller's plan (`{planId}`). Needs write. HTTP: `POST /mcp-catalog/install/cancel`. |
| `get_mcp_catalog_icon` | read | Returns a catalog server's logo, `{contentType, base64}` (`{name}`). Only the host fetches the publisher URL; rows carry `hasIcon`, never the URL. `GET /mcp-catalog/icon/<name>` serves the raw bytes to a browser. |
| `list_claude_accounts` | read | Returns the Claude Accounts snapshot: `accounts`, `defaultAccountId`, `projectAccounts` (Project id to Account id), `chatAccounts` (chat id to Account id, only chats with their own choice) and `autoSwitch`. |
| `list_claude_usage` | read | Returns Account usage windows. The host caches reads for 5 minutes. A failed read keeps the last good windows. When a running Claude agent reports new limits or loses its login, `agents` watchers get a `claude_usage_update` delta. |
| `set_default_claude_account` | idempotent | Chooses the Default Account. |
| `set_project_claude_account` | idempotent | Chooses a Project's Account, or clears it with `null`. With `expectedAccountId`, applies only while the Project still uses that Account; replies `{ applied }`. |
| `set_chat_claude_account` | idempotent | `{projectId, sessionId, accountId, expectedAccountId?}`: chooses the Account of one chat, or makes it follow its Project again with `accountId: null`. With `expectedAccountId`, applies only while the chat still runs on that Account (its own, else its Project's, else the default); replies `{ applied }`. The caller restarts the chat on the new Account. |
| `set_claude_auto_switch` | idempotent | Turns automatic switching at a usage limit on or off (default off; the store keeps it under `autoSwitchOptIn`, so an `autoSwitch: true` from an older build reads as off; every save also writes `autoSwitch` with the same value for older builds). |
| `set_claude_resume` | idempotent | `{sessionId, at}`: the host continues the chat at `at` (epoch ms, an integer or a float without a fraction; `set_codex_resume` and `set_antigravity_resume` read it the same way) after its Claude limit resets, or cancels that with `at: null`, and replies `{}`. Refused for a chat that does not run on a Troupe-managed Claude Account. A turn of the chat, or closing it, also cancels the resume. |
| `add_claude_account` | command | Adds a signed-out Account named `{name}` and replies with it. A resent command replays the first reply. |
| `rename_claude_account` | idempotent | Renames `{accountId}` to `{name}` and replies `{}`. Renaming to the current name succeeds. |
| `remove_claude_account` | idempotent | Signs the Claude CLI out of `{accountId}`, removes it and replies `{movedProjectIds, movedChatIds}`: the Projects that moved to the Default Account, and the chats that had the Account as their own and now follow their Project. Clients restart the open chats of both lists. An Account that is already gone replies `{movedProjectIds: [], movedChatIds: []}`. A client reads a missing `movedChatIds` (an older host) as `[]`. The built-in Account is refused. |
| `start_claude_link_login` | idempotent | Starts a link sign-in for `{accountId}` and replies `{url}`, the Claude sign-in link. Stops a sign-in already running for the Account. |
| `finish_claude_link_login` | command | Writes `{code}` from the Claude page to the link sign-in of `{accountId}`. Replies `{}` once the Claude CLI stored the login. Two errors leave the sign-in running: `claude_login_code_incomplete` (it still waits for the whole code) and `claude_login_busy` (the CLI still checks an earlier code, whose sender gets the verdict). Any other error ended the sign-in for this caller, including a code that reaches a newer sign-in still waiting for its link. Receipt-only: the code is never stored or digested. |
| `claude_account_login` | idempotent | Runs the Claude browser sign-in for `{accountId}` on the host and replies `{}` once it finishes. Host-local connections only (the browser opens on the host); other clients use `start_claude_link_login`. `cancel_claude_login` stops it. |
| `cancel_claude_login` | idempotent | Stops the browser or link sign-in of `{accountId}`. Replies `{cancelled}`, `false` when none was running. On one connection it runs after a `start_claude_link_login` of the same Account sent before it, so a cancel sent while the link loads stops that sign-in. |
| `list_codex_accounts` | read | Returns the Codex Accounts snapshot: `accounts`, `defaultAccountId`, `projectAccounts`, `chatAccounts` (chat id to Account id, only chats with their own choice) and `autoSwitch`. ChatGPT logins only. No secrets. The host shares each Account's login probe between callers for up to 10 seconds. A sign-in, a logout, a removal, a change of the home's `auth.json` and an `auth/status_update` from a running agent drop the shared probe. |
| `list_codex_usage` | read | Returns the plan windows of every Codex Account. The host caches reads for 5 minutes. `force` still reuses a read younger than 60 seconds. A failed read keeps the last good windows for up to 5 hours, or until all of them have reset. An API-key login reads as `unavailable` with a `message` that says it has no plan limits. A window's `kind` is `session`, `weekly` or `monthly`, and its optional `meterId` is `primary` or `secondary`. Optional fields of a read: `poolState` (`available`, `exhausted` or `unavailable`) and `credits` (`{state?, unlimited, balance?, spendCap?: {unit, used?, limit?, resetsAt?, reached}}`). Credits with `state: "available"` pay for use past a full window. When a running Codex agent reports new limits, `agents` watchers get a `codex_usage_update` delta with `{usage}` for that Account. |
| `list_token_usage` | read | `{days?, utcOffsetMinutes?}`: tokens used per day, agent and model, summed from the Claude Code, Codex and Pi transcripts on the host. `days` is 1 to 90 (default 30) and ends today in the time zone `utcOffsetMinutes` east of UTC. Replies `{since, until, rows: [{day, agent, model, input, cacheRead, cacheWrite, output}], unreadFiles, checkedAt}`. `agent` is `claude`, `codex` or `pi`. The four counts do not overlap. A day without use has no row. `unreadFiles` counts transcripts and folders that could not be read. Pi sessions are read from the host's `PI_CODING_AGENT_SESSION_DIR`, else the `sessionDir` in Pi's global `settings.json`, else `sessions` in `PI_CODING_AGENT_DIR` (default `~/.pi/agent`). Chats of a project whose env sets its own `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `PI_CODING_AGENT_DIR` or `PI_CODING_AGENT_SESSION_DIR`, or whose own Pi settings set `sessionDir`, are not counted. No prompt, path or project name is in the reply. |
| `set_default_codex_account` | idempotent | Chooses the Default Codex Account. The Account must be signed in. |
| `set_project_codex_account` | idempotent | Chooses a Project's Codex Account, or clears it with `null`. With `expectedAccountId`, applies only while the Project still uses that Account; replies `{ applied }`. |
| `set_chat_codex_account` | idempotent | `{projectId, sessionId, accountId, expectedAccountId?}`: chooses the Account of one chat, or makes it follow its Project again with `accountId: null`. With `expectedAccountId`, applies only while the chat still runs on that Account (its own, else its Project's, else the default); replies `{ applied }`. The caller restarts the chat on the new Account. |
| `set_codex_auto_switch` | idempotent | Turns automatic switching at a Codex usage limit on or off (default off; the store keeps it under `autoSwitchOptIn`, so an `autoSwitch: true` from an older build reads as off; every save also writes `autoSwitch` with the same value for older builds). |
| `set_codex_resume` | idempotent | `{sessionId, at}`: the host continues the chat at `at` (epoch ms) after its Codex limit resets, or cancels that with `at: null`, and replies `{}`. Refused for a chat that does not run on a Troupe-managed Codex Account. A turn of the chat, or closing it, also cancels the resume. |
| `add_codex_account` | command | Adds a signed-out Codex Account named `{name}` and replies with it. A resent command replays the first reply. |
| `rename_codex_account` | idempotent | Renames `{accountId}` to `{name}` and replies `{}`. |
| `remove_codex_account` | idempotent | Stops every agent that runs on `{accountId}` (`agent_disconnected` with reason `killed`; the host waits for the stop before it replies), runs `codex logout` for it, removes it and replies `{movedProjectIds, movedChatIds}`: the Projects that moved to the Default Account, and the chats that had the Account as their own and now follow their Project. Clients reopen the open chats of both lists. An Account that is already gone replies `{movedProjectIds: [], movedChatIds: []}`. The built-in Account is refused. |
| `start_codex_account_login` | command | Spawns the Codex agent with that Account's home and replies with the spawn outcome. The client then calls `authenticate_agent` with `chat-gpt` or `chat-gpt-device-code`. The config env is not stored in the ledger. |
| `list_antigravity_accounts` | read | Returns the Antigravity Accounts snapshot: `accounts`, `defaultAccountId`, `projectAccounts`, `chatAccounts` and `autoSwitch`, the same shape as `list_codex_accounts`. An Account that the limit supervisor saw reach a limit also has `limitedUntil` (epoch ms) until that limit ends. For `agy acp` the built-in Account's `signedIn` comes from `agy login --status`, kept for up to 2 minutes, and is `null` when the login could not be verified; an added Account is signed in when its home holds a token file. Google logins only. No secrets. |
| `list_antigravity_usage` | read | Returns the last usage check of each Antigravity Account, in list order, from host memory. Never starts a check. An Account nobody checked since the host started has `status: "not_checked"`, `checkedAt: 0` and no `windows`. `planType` is the tier name the agent sent in the `_meta.antigravity.tier` of its last `session/new` reply for that Account, or `null` when that reply named none. `force` is accepted and ignored. A reached limit comes from the agent's own quota error (see `acp:antigravity_limit_action`). |
| `check_antigravity_usage` | command | `{ accountId, config? }` → `{ usage }`. Without `config` the host uses the Antigravity agent it installed or detected, and refuses with a message that starts `The Antigravity agent is not installed` when there is none. Refuses a `config` whose `configId` is not `acp-registry:antigravity-acp` and an unknown Account. For the built-in Account on `agy acp` it runs `agy usage --json` (bounded at 45 s) and opens no session. Otherwise, or when that command fails, it starts the agent on that Account with the chat launch recipe, opens one ephemeral session in `<state dir>/antigravity-usage-check`, waits up to 10 s for `usage` in `available_commands_update`, prompts `/usage`, and stops the agent; the whole check is bounded at 180 s. A browser client waits up to 210 s for the reply, the `/ws` timer table's value for it. Each bucket with a percent left becomes a window of `kind: "model"` labelled `Group · Bucket`, without a trailing "Remaining", with `percent` used (100 − N) and `resetsAt` (ISO) when the window has started. `modelId` is the bucket id from `agy usage --json`, else the label. Other lines go to `message`. No bucket with a percent gives `status: "unavailable"` with the agent's lines; an agent that does not advertise `usage` also gives `unavailable`. A signed-out Account gives `error` with a `message` that says so, without starting the agent; the Account's readiness still comes only from its login. A failure or timeout gives `error`. A second request while a check runs for the Account joins it. The result is for display only: the limit supervisor, worker-chat account picks and the renderer limit card never read it. The host drops an Account's last check and tier when a sign-in starts, when a listing sees its login change, and when the Account is removed. Needs write access; the reply is ledgered. |
| `set_default_antigravity_account` | idempotent | Chooses the Default Antigravity Account. The Account must be signed in. |
| `set_project_antigravity_account` | idempotent | Chooses a Project's Antigravity Account, or clears it with `null`. With `expectedAccountId`, applies only while the Project still uses that Account; replies `{ applied }`. |
| `set_chat_antigravity_account` | idempotent | `{projectId, sessionId, accountId, expectedAccountId?}`: chooses the Antigravity Account of one chat, or makes it follow its Project again with `accountId: null`; replies `{ applied }`. |
| `set_antigravity_auto_switch` | idempotent | Turns automatic switching at an Antigravity usage limit on or off (default off; the store keeps it under `autoSwitchOptIn`, so an `autoSwitch: true` from an older build reads as off; every save also writes `autoSwitch` with the same value for older builds). |
| `set_antigravity_resume` | idempotent | `{sessionId, at}`: the host continues the chat at `at` (epoch ms) after its Antigravity limit resets, or cancels that with `at: null`, and replies `{}`. Refused for a chat that does not run on a Troupe-managed Antigravity Account. After a host restart the launch is rebuilt from the saved chat. |
| `add_antigravity_account` | command | Adds a signed-out Antigravity Account named `{name}` and replies with it. A resent command replays the first reply. |
| `rename_antigravity_account` | idempotent | Renames `{accountId}` to `{name}` and replies `{}`. |
| `remove_antigravity_account` | idempotent | Deletes the login files of `{accountId}`'s home, removes it and replies `{movedProjectIds, movedChatIds}`. An Account that is already gone replies empty lists. The built-in Account is refused. |
| `start_antigravity_account_login` | command | `{accountId, config?, link?}`: spawns the Antigravity agent in that Account's home and replies with the spawn outcome. `config` is optional as in `check_antigravity_usage`. A non-built-in Account runs `agy acp` with `--gemini-dir <home>` and `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` (the old server: `GEMINI_HOME` and `AGY_ACP_FORCE_FILE_STORAGE=1`). The client then calls `authenticate_agent` with `oauth-personal` (the old server also has `oauth-business`). `link: true` in the reply means the host runs the code flow asked for with `link: true`. A successful sign-in drops the limits known for that Account. The config env is not stored in the ledger. |
| `add_project` | idempotent | Adds a project to the host registry. See "Project registry commands". |
| `update_project` | idempotent | Changes a project's name, color, archive flag or root. See "Project registry commands". |
| `remove_project` | idempotent | Removes a project. See "Project registry commands". |
| `set_default_project` | idempotent | Sets the host's default project. |
| `store_read` | read | Reads a key of the host store. See "Store keys by surface". |
| `store_write` | idempotent | Writes a key of the host store. |
| `store_delete` | idempotent | Deletes a key of the host store. |
| `store_migrate_legacy_device` | idempotent | Write operation (`Requirement::Write` / approved full-control signed v2 device only). Takes `{legacyToken}` (no client-supplied legacy device id) and atomically copies every key under the server-recorded `device/<legacyDeviceId>/` bound at legacy-token enrollment into the authenticated v2 device's partition without overwriting existing v2 keys, recording a durable single-claim host marker keyed by `legacyDeviceId`. Refuses devices with no recorded legacy id (`STORE_NO_LEGACY_DEVICE`), a second v2 device claiming the same legacy id (`STORE_LEGACY_ALREADY_CLAIMED`), or view-only connections (`forbidden`). |
| `watch` | read | Subscribes to a state watch and queues its full state. See "State watches". |
| `unwatch` | read | Drops a state watch. Idempotent. |
| `canvas_mount` | idempotent | Tells the host this connection runs a project's canvas mount (`{projectId, mountSeq}`). Replies `{attached: true}`, or `{attached: false, heldElsewhere}` when the host holds no such mount for this renderer. The host then forwards agent canvas calls to the connection as `canvas_call` frames. |
| `canvas_unmount` | idempotent | Tells the host this connection no longer runs the mount (`{projectId, mountSeq}`) and replies `{unmounted}`. The mount itself closes only through the host's save-then-close sequence. |
| `canvas_reply` | idempotent | Answers one `canvas_call` (`{callId, mountSeq, ok}` plus a `result` or an `error`) and replies `{resolved}`. A reply to a call that is no longer waiting is ignored. A `result` too long for one message (`/ws` takes at most 16 MiB a frame and 64 MiB a message from any peer) goes as several `canvas_reply`, each with `partial: true` but the last; the host joins them (up to 256 MiB) and answers a partial one `{accepted}`, which is `false` once the call is gone or the reply passed the limit. |
| `ssh_list_profiles` | read | Lists the saved SSH hosts (`ssh-profiles.json` in the state dir). Never carries a stored secret. |
| `ssh_save_profile` | idempotent | Creates or replaces one host by `profile.id`. A password or passphrase sent with the save goes to the OS keychain; a host moved to another target loses its stored secrets. |
| `ssh_delete_profile` | command, payload | Deletes one host and its keychain secrets. An unknown id fails, so a resend replays the first answer. |
| `ssh_duplicate_profile` | command, payload | Copies one host without its secrets and answers the copy. A resend answers the same copy. |
| `ssh_import_config` | command, payload | Imports the hosts of `~/.ssh/config` and answers the imported hosts. |
| `ssh_inspect_key` | read | Reads one private key file's status, type and whether it is encrypted, never its contents. |
| `ssh_list_keys` | read | Lists the private keys in `~/.ssh`. |
| `ssh_session_open` | command, receipt-only | Connects the client-chosen `request.sessionId` to a host and adopts its shell as a terminal. The reply carries the terminal's claim, so a resend answers a receipt only; `ssh_session_list` gives a fresh claim. |
| `ssh_session_respond_host_key` | command, payload | Answers the open host-key question of a session. `trust: true` must name the `fingerprint` the question showed. |
| `ssh_session_cancel` | idempotent | Aborts a connect in progress. |
| `ssh_session_close` | idempotent | Closes a session's terminal, or cancels its connect. A gone session answers ok. |
| `ssh_session_list` | read | Lists the live sessions, each with a fresh terminal claim. |
| `sftp_list_dir` | read | Lists one remote directory of a live session (`request.connectionId` is the session id). |
| `sftp_realpath` | read | Resolves a remote path. |
| `sftp_download` | command, payload | Copies a remote file to a local path; progress arrives on the `ssh` watch. |
| `sftp_upload` | command, payload | Copies a local file to a remote path; progress arrives on the `ssh` watch. |
| `sftp_delete` | command, payload | Deletes a remote file or empty directory. |
| `sftp_mkdir` | command, payload | Creates a remote directory. |
| `sftp_rename` | command, payload | Renames or moves a remote path. |
| `sftp_read_file` | read | Reads a remote text file. |
| `sftp_write_file` | idempotent | Replaces a remote file's contents. |
| `sftp_create_file` | command, payload | Creates an empty remote file; an existing one fails. |
| `listeners_status` | read | Answers the LAN listener, the tunnel and whether remote writes are allowed. The URLs carry the remote token. |
| `listeners_set_lan` | idempotent | Starts (`{enabled: true, port?}`) or stops the LAN listener and answers the status. |
| `listeners_set_tunnel` | idempotent | Starts or stops the tunnel and answers the status. |
| `listeners_rotate_token` | command, receipt-only | Replaces the remote token and restarts the running listeners. The reply carries the new URLs, so a resend answers a receipt only. |
| `connect.status` | read | Returns this host's Troupe Connect link status, relay connection state, `e2eeOnly` policy, `workspaceRoot`, and account quota summary (`plan`, `maxHosts`, `activeHosts`) without exposing stored tokens. HTTP: `GET /connect/status`. |
| `connect.link` | idempotent | Links this host to a Troupe Connect control plane using `{connectUrl, sessionToken, displayName?, e2eeOnly?, workspaceRoot?}`, persisting an owner-only `remote/connect.json` record and starting the outbound E2EE relay daemon. Refuses with `HOST_LIMIT_EXCEEDED` when the account's computer quota is full. HTTP: `POST /connect/link`. A device that may not approve is refused `APPROVE_NOT_ALLOWED` on both transports, because the linked account's devices may approve. |
| `connect.unlink` | idempotent | Unlinks this host from Troupe Connect, stops the outbound relay daemon, and clears the stored host link token. HTTP: `POST /connect/unlink`. |
| `connect.settings` | idempotent | Updates `{displayName?, e2eeOnly?, workspaceRoot?}` for this host's Troupe Connect configuration and returns the updated status. HTTP: `POST /connect/settings`. |
| `connect.github_repos` | read | Lists accessible GitHub repositories and whether each `owner/repo` is already cloned on this host using `{connectUrl, sessionToken}`. HTTP: `POST /github/repos`. |
| `projects.ensure_repo` | idempotent | Ensures `{fullName, cloneUrl, branch?, worktreeBranch?, ephemeralToken?}` is cloned or fetched under `workspaceRoot`, passing `ephemeralToken` strictly in memory via `git -c http.extraHeader` so `.git/config` never persists credentials, and registers the project in `ProjectRegistry`. HTTP: `POST /projects/ensure-repo`. |
| `http.invoke` | read | Carries one workspace HTTP request `{method, path, headers?, bodyB64?}` inside the socket and answers the route's own response `{status, headers, bodyB64}` (standard base64). For a client on an end-to-end-encrypted-only Troupe Connect relay, which refuses plaintext HTTP. Only `/fs/`, `/git/`, `/worktree/`, `/projects`, `/project/`, `/search/`, `/github/` and `/skills` routes, `/mcp-servers/call`, `/mcp-servers/probe`, `/mcp-servers/icons` and `/mcp-servers/oauth/{start,complete,status,disconnect}` are served (`HTTP_INVOKE_ROUTE_REFUSED` otherwise, also from an older host that lacks one of them); only `accept`, `content-type`, `if-match`, `if-none-match`, `range` and `x-command-id` are forwarded. The host replays it in-process through its own router with the socket's device and effective peer attached, so the auth gate, write admission (`READ_ONLY`), route deadlines and the HTTP command ledger (`X-Command-Id`) run as for direct HTTP. Bodies are capped at 1 MiB in and 3 MiB out (`HTTP_INVOKE_TOO_LARGE`); 190 s bound (`HTTP_INVOKE_TIMED_OUT`). |

### Events

Every ACP event has a name in the `acp:` namespace, and the `/ws` wire drops the prefix. An event with a session id is a session log event. The host gives it a per-session `seq`, a client receives it in `seq` order, and a client reconnects by `(logEpoch, lastSeq)`. An event without a session id never travels as a `seq = 0` event. It reaches clients as a delta of a state watch.

A session log event has one of three delivery tiers (`tier_of` in `src-tauri/src/web/ws/mod.rs`). A **lossy** event is dropped for a client that cannot keep up and is followed by a `gap` frame. An **idempotent** event is deduplicated by turn id. Every other event is **reliable**.

<!-- acp-reference:acp-events -->
| Event | Scope | Reaches clients as |
| --- | --- | --- |
| `acp:agent_spawned` | agent | `agents` watch delta. Emitted when `initialize` completes. Carries the advertised `authMethods`. |
| `acp:agent_crashed` | agent | `agents` watch delta. Emitted before `acp:agent_disconnected` and `acp:agent_error` when the subprocess crashes. |
| `acp:agent_disconnected` | agent | `agents` watch delta. Emitted when an agent ends, with a `reason`. |
| `acp:agent_error` | agent or session | Session log event (reliable) when a turn fails. `agents` watch delta for an agent-level error. `message` is the agent's own error message, masked and capped. `data` is the agent's error data with secret-named keys dropped, secret-looking text masked, and a truncated JSON string in place of data over 4,000 characters. `acp:agent_crashed` carries the same `message` and `data`. |
| `acp:session_created` | session | Session log event (reliable). |
| `acp:session_closed` | session | Session log event (reliable). `reason` is `killed`, `reaped`, `crashed` or `closed`. |
| `acp:session_info_update` | session | Session log event (reliable). Carries the agent-supplied title and metadata. |
| `acp:user_prompt` | session | Session log event (reliable). Host-authored record of an accepted prompt, `{agentId, sessionId, turnId, content, origin?, via?, knows?}`. `origin` says what the host sent a crew member's turn for, see [What a turn is for](#what-a-turn-is-for). `via` says that the person wrote it in a messenger, see [What reaches the crew](#what-reaches-the-crew). `knows` says what the turn told the member of its work in other chats, see [What a member knows from its other chats](#what-a-member-knows-from-its-other-chats). |
| `acp:user_steer` | session | Session log event (reliable). Host-authored record of input the agent took into its running turn (`steer_prompt`), `{agentId, sessionId, turnId, steerId, content, via?}`. Opens no turn. With `via: "telegram"` it is what a person typed there into a question of that turn, and `steerId` is `answer-<questionId>`. |
| `acp:message_chunk` | session | Session log event (lossy). One streamed message or thought chunk. |
| `acp:tool_call` | session | Session log event (reliable). A tool call the agent started. |
| `acp:tool_call_update` | session | Session log event (lossy). An update to an in-flight tool call. |
| `acp:plan_update` | session | Session log event (lossy). Replaces the session plan. The host `plan` MCP tool emits it too. |
| `acp:commands_update` | session | Session log event (lossy). The available slash commands changed. |
| `acp:mode_update` | session | Session log event (reliable). |
| `acp:config_options_update` | session | Session log event (reliable). Also sent when a reopened agent answers with another value of an option that decides when it asks, such as `auto_approve`; the other options in it are the recorded ones. |
| `acp:models_update` | session | Session log event (reliable). A legacy-only session's model switch (`session/set_model`) with the whole model list. |
| `acp:usage_update` | session | Session log event (reliable). Context-window use and optional cost. |
| `acp:claude_limit_action` | session | Session log event (reliable). The host acted on a Claude chat at its Account's limit, `{sessionId, projectId, action}`. `action` is `switched` (`{from, to, fromAgentId, newAgentId}`), `resume_scheduled` (`{at}`, epoch ms), `resume_cancelled`, `resumed` (`{fromAgentId, newAgentId}`) or `failed` (`{reason}`). `resumed` comes when the agent has taken the turn that goes on, right before that turn's `user_prompt`. A chat that is busy then, or whose agent has to be closed for other apps first, is tried again for a day, and each `resume_scheduled` names the next try. When it takes no turn at all, `failed` says why in words for a person. `switched` moves only that chat; other chats on the same agent keep running there. |
| `acp:codex_limit_action` | session | Session log event (reliable). The host acted on a Codex chat at its Account's limit (a `-32003` quota error is reported as an `agent_error` with `data: {errorKind: "quota_exhausted", poolId?, meterId?, resetsAt?}`, `resetsAt` in ISO 8601; a rate limit counts only when the usage read confirms it), `{sessionId, projectId, action}`. `action` is `switched` (`{from, to, fromAgentId, newAgentId}`), `resume_scheduled` (`{at}`, epoch ms), `resume_cancelled`, `resumed` (`{fromAgentId, newAgentId}`) or `failed` (`{reason}`). `resumed` comes when the agent has taken the turn that goes on, right before that turn's `user_prompt`. A chat that is busy then, or whose agent has to be closed for other apps first, is tried again for a day, and each `resume_scheduled` names the next try. When it takes no turn at all, `failed` says why in words for a person. `switched` moves only that chat; other chats on the same agent keep running there. |
| `acp:antigravity_limit_action` | session | Session log event (reliable). The host acted on an Antigravity chat at its Account's limit (the agent's quota error, reported as an `agent_error` with `data: {errorKind: "quota_exhausted", agent: "antigravity", resetsAt, modelGroup?}`, where `modelGroup` is `gemini` or `third_party`; other known `⚠` failures of `agy acp` end the turn as an `agent_error`, an expired login with code `-32000`), `{sessionId, projectId, action}` with the same `action` shapes as `acp:codex_limit_action`. |
| `acp:agent_working` | session | Session log event (reliable). Live only. The agent started or stopped working in the session outside a prompt turn, `{agentId, sessionId, working}`. The `list_agents` summary carries the current set as `workingSessions`. |
| `acp:prompt_suggestions` | session | Session log event (reliable). Live only, and never in a cursor replay. The prompts the agent predicts the user will send next (ACP `prompt_suggestions_update`), `{agentId, sessionId, suggestions: [{text}]}`, most likely first. Each event replaces the list; an empty list withdraws it. The host advertises `clientCapabilities.session.promptSuggestions` to every agent, offers text-only suggestions (a suggestion with any other block, or blank, is skipped), and strips Private Use Area characters and U+001F so the text cannot form composer pill markup. The composer offers the first one in an empty, idle chat; Tab (a tap on the phone) fills the draft and never sends. |
| `acp:background_commands` | session | Session log event (reliable). Live only. The whole list of commands the agent left running in the session, `{agentId, sessionId, revision, commands}`. Every change on the agent takes the next `revision`, so a client replaces its list only with one of a higher revision from the same agent; two lists can arrive out of order. Each command is `{toolCallId, title, command, startedAtMs, state}`, with `endedAtMs` when `state` is `ended`. A command runs from a tool call that showed `terminal_info` and reported a final status without `terminal_exit`, or from a tool call still open when its prompt turn ended. After a turn that ended with any stop reason except `cancelled`, every open call counts. After a cancel, only a call `in_progress` that showed `terminal_info` counts. After an error or a timeout, none does. A call whose permission request the host cancelled never counts, and a call opened between turns does not count at the next turn end. It ends at its `terminal_exit`, at the final status of a call left open, or at a Qwen Code `background_task_completed` chunk naming it. An ended command stays listed until the session's next prompt starts. When the session listed commands, a close sends an empty list before `session_closed`, and so do a delete and the disposal of an ephemeral session. A stopped agent drops the list without this event (`session_closed` follows). The `list_agents` summary carries the lists as `backgroundCommands: {revision, sessions}`, where `sessions` is keyed by session id and leaves out a session with no command. |
| `acp:permission_request` | session | Session log event (reliable). Live only: never written to the durable log. A `host:` request id with `_meta.termul.origin_kind = "browser"` is a host-originated browser consent ticket with the fixed options `allow_session`, `allow_project` and `deny`. `subagentId` marks a request of a working native subagent (also on `acp:question_request` and `acp:elicitation_request`): it stays open after a `prompt_complete`, and the host announces its end with `acp:permission_resolved`, `acp:question_cancelled` or `acp:elicitation_cancelled`. |
| `acp:permission_resolved` | session | Session log event (reliable). Live only: never written to the durable log. A pending permission request was answered (from a UI client or Troupe MCP), `{agentId, sessionId, requestId, answeredBy?}`, so every subscribed surface drops its approval card. |
| `acp:question_request` | session | Session log event (reliable). A structured question from the agent, including one from the host `ask_user` tool. |
| `acp:question_cancelled` | session | Session log event (reliable). A pending question can no longer be answered. |
| `acp:mcp_install_request` | session | Session log event (reliable). Live only. The chat approval card for `mcp_install`, `{agentId, sessionId, requestId, name, title, transport, form, consent, planId, launchDigest, error?}`. `name` is the server name that will be saved. `consent` is the same review as Settings: command, arguments, URL, environment variables, headers, host mounts, provenance, and warnings. Secret values the user types are not in the event. A subscribe reply lists the ones still waiting as `pendingMcpInstalls`. |
| `acp:mcp_install_resolved` | session | Session log event (reliable). Live only. The card finished, `{agentId, sessionId, requestId, outcome, name?, serverId?, nextSteps, oauth}`. No secret values. |
| `acp:mcp_registry_changed` | session | Session log event (reliable). Live only. The host MCP list changed after an install, `{agentId, sessionId, serverId, name}`. Clients reload the list. |
| `acp:elicitation_request` | session | Session log event (reliable). The agent asks for structured user input. With `asyncDelivery: true` the agent does not wait for the answer, and the request stays open across turns until it is answered or its session closes. `subagentId` marks the request of a native subagent, as on `acp:permission_request`. |
| `acp:elicitation_cancelled` | session | Session log event (reliable). Live only: never written to the durable log. An elicitation of a native subagent no longer waits for an answer: it was answered, or the host cancelled it. `{agentId, sessionId, requestId}`. |
| `acp:prompt_complete` | session | Session log event (idempotent). Exactly one per accepted turn, with a `stopReason`. |
| `acp:agent_switch` | session | Session log event (reliable). Durable agent-switch marker. |
| `acp:local_title_generated` | session | Session log event (reliable). Durable record of a host-generated background title. Clients have no handler for it: the title reaches the UI through the `acp:session_info_update` that follows. |
| `acp:browser_ticket_closed` | session | Session log event (reliable). Live only. A browser consent ticket was answered, timed out or withdrawn, `{sessionId, requestId, outcome}`, so every surface drops it. |
| `acp:browser_stop_changed` | session | Session log event (reliable). Live only. Stop latched or cleared for the session, `{sessionId, stopped}`. |
| `acp:comu_session_active` | session | Session log event (reliable). Live only. Computer Use started or ended in the session, `{sessionId, active, seq}`; `subscribe` and `recover_session_snapshot` restore current flags in `comuState`. |
| `acp:comu_stop_changed` | session | Session log event (reliable). Live only. Computer Use Stop latched or cleared for the session, `{sessionId, stopped, seq}`; `subscribe` and `recover_session_snapshot` restore current flags in `comuState`. |
| `acp:browser_agent_tab` | session | Session log event (reliable). The agent's browser tab opened or closed. |
| `acp:browser_tab_updated` | session | Session log event (reliable). The tab registry's view of one of the session's agent tabs, `{tabId, url, title, loading, agentControlled, epoch}`, after an engine navigation, title or load event. |
| `acp:browser_tab_closed` | session | Session log event (reliable). The engine destroyed one of the session's agent tabs, `{tabId}`. |
| `acp:browser_open_request` | agent | `agents` watch delta. A POSIX host captured a URL the agent tried to open, `{agentId, url}`. On Windows the host sends the sign-in URL the old Antigravity server printed to stderr after opening the browser itself, with `agentOpened: true` and the agent's `agentName`. The Antigravity code flow sends `pasteCode: true` and `agentName`. A delta lost to a gap is lost. |
| `acp:agent_sign_in_request` | agent | `agents` watch delta. The host holds a request-scoped URL elicitation raised during `authenticate` (Codex device-code sign-in), `{agentId, requestId, url, message}`. `message` carries the device code and is never logged. Clients answer through `respond_elicitation` with the `requestId`. A delta lost to a gap is lost. |
| `acp:agent_sign_in_resolved` | agent | `agents` watch delta. The host no longer holds that sign-in prompt (completed, answered, replaced, or its `authenticate` ended), `{agentId, requestId}`. |
| `acp:codex_usage_update` | agent | `agents` watch delta. A running Codex agent reported new plan limits, `{usage}` with the same shape as one entry of `list_codex_usage`. |
| `acp:claude_usage_update` | agent | `agents` watch delta. A running Claude agent reported new plan limits, `{usage}` with the same shape as one entry of `list_claude_usage`, or lost its login and the host dropped that Account's cached usage, `{invalidated: accountId}`. |
| `acp:worktree_branch_renamed` | agent | `chat_history` watch delta. The host renamed a worktree's branch. |
| `acp:worktree_progress` | none | Plain Tauri event on the desktop only, `{progressId, line}`. The `worktree_create` command emits it while `git worktree add` runs. It never travels the relay. |

The relay also sends three delivery frames that are not `acp:*` events. They appear in `WS_EVENT_TYPES`.

<!-- acp-reference:relay-frames -->
| Frame | Purpose |
| --- | --- |
| `auth_required` | First frame of every connection, with `seq = 0`. Asks the client to send `authenticate`. |
| `gap` | `{type: "gap", sid}` with no `seq`. Lossy events of `sid` were dropped for this connection. The client answers with `recover_session_snapshot`. |
| `heartbeat` | `{type: "heartbeat"}` with no `seq`. The host writes one every 10 seconds. |

`authChallenge` is a relay-level event (`seq = 0`) sent after `auth_required` when the host carries signed-device identity state. Its payload is `{version, hostId, publicSpki, nonce, expiresAt, carrier}`. A device signs the v2 transcript over that nonce with either its enrolled credential or the one-time pairing code.

A device signed in to the GitHub account this host is linked to can instead sign over a Troupe Connect grant (`connectGrant`, `/ws` carrier only). A new device of the linked owner enrolls **approved and view-only** at once, so it can open chats, terminals and files without waiting. When the host lets devices make changes (its write ceiling is full control and administrator policy is not view-only), the device also carries a request to make changes: the authenticate reply has `changesRequested: true` and the six-digit `approvalCode` the device shows, and device managers get `device.paired` with the same code. The owner approves with `devices.approve` (or `POST /server/devices/approve` from this computer) and the device reconnects with full control; `devices.reject` declines and the device stays view-only. When pending devices and open requests fill the shared limit, the device still opens view-only without a request and can ask later with `devices.request_changes`. A later sign-in of the same key while the request is open keeps its code for up to 10 minutes, then renews it. An approved view-only Troupe Connect device with no open request gets `canRequestChanges: true` in its authenticate reply, and clients offer **Make changes**, which sends `devices.request_changes`. A host whose registry sets `requireApproval` keeps the pending enrollment flow. Pairing-code and legacy-token devices are unchanged.

`device.paired` is a relay-level event (`sid: null, seq = 0`) rather than one of the unsequenced frame types above: `{device, approvalCode?}` is sent only to approved full-control and host-local `/ws` connections when a pairing code or a Troupe Connect grant enrolls a device, or a device asks to make changes (`device.changesRequested`). `device` is the public projection (no public key or credential hash). The optional six-digit approval code is human-comparison material, not a credential. It belongs to the generated `WsEventType` union but not the hand-written session-event registry. `device.approved {deviceId, access}` and `device.revoked {deviceId}` use the same authorized recipient set and carry no secrets. The `devices.*` management requests (all but `devices.request_changes`) are limited to approved full-control devices and host-local operators; view-only and legacy principals are refused `DEVICE_MANAGEMENT_FORBIDDEN`, while pending devices keep the `DEVICE_PENDING` gate. Revocation closes that device's sockets with close code `4001` and reason `DEVICE_REVOKED`.

### HTTP routes

Each route is behind the web token gate when the host has one (`GATED_PREFIXES` in `src-tauri/src/web/router/gate.rs`), except the public routes in `PUBLIC_PATHS`; `/api/push/answer` below is one because its signed single-use token is the credential.

<!-- acp-reference:http-routes -->
| Route | Methods | Mirrors |
| --- | --- | --- |
| `/acp/catalog` | `GET` | `list_acp_catalog` |
| `/acp/catalog/opt-in` | `POST` | `set_catalog_opt_in` |
| `/acp/factory-key` | `GET`, `POST` | `acp_factory_key_status`, `acp_factory_key_save` |
| `/acp/install` | `POST` | `install_acp_agent` |
| `/host/agent-idle-window` | `GET`, `POST` | `acp_get_agent_idle_window`, `acp_set_agent_idle_window` |

### Web Push turn ends

The push for the end of a turn has `kind: "turn-finished"`, also when the turn failed, and says how it ended in `end`: `done`, `failed` (`error`, `timeout` or `crashed`) or `limit` (failed with the provider code `provider_quota_exceeded` or `provider_session_limit`). A cancelled turn sends no push. No other kind carries `end`.

### Web Push approval answers

A `permission-needed` push payload is the existing versioned envelope (`v`, `eventId`, `hostId`, optional `chatId`, `kind`, `url`, `title`, `body`) and stays within 3072 bytes. When content is visible, its body is `Approval needed: <tool title>` when the request carries a tool title; hidden content keeps the generic `An agent needs you` body.

For a subscribing device that may approve, the payload also carries these fields; `actions` holds Reject alone when the notification cannot show what would be approved:

```ts
{
  actions: [
    { action: 'approve', title: 'Approve' },
    { action: 'reject', title: 'Reject' }
  ],
  answerToken: string
}
```

Devices without the capability receive neither field, and an administrator view-only/off policy suppresses them too. `answerToken` is a 10-minute, single-use HMAC-signed token bound to the host id, permission request id, device id, and the exact option ids it may select; a Reject-only token carries no approve option. The host secret lives in owner-only `remote/push-answer.json`; only SHA-256 token fingerprints are kept as spent records, and tokens are never logged.

`POST /api/push/answer` takes `{answerToken, action}` where `action` is `approve` or `reject`. It verifies signature, expiry, host binding, single use, and the device's live approved/non-revoked/full-control/can-approve state before touching the request. A successful answer is written to the crew approval ledger with that device's id and name, the same attribution `respond_permission` records. Approve selects the bound `allow_once` option; reject selects the bound `reject_once` option, or cancels when the request offered none. Actions are minted only for a subscription whose origin is one this host serves directly (an advertised route, `localhost` on one of its listeners, or an origin listed with `--allowed-origins`). The hosted relay app is never one of those origins, even when listed; carrying the answer over the relay is a later follow-up. A crew request that has `needsScreen` offers Reject only, and its body is `<name> wants to send something. Check who gets it.` in place of the tool title (`pay` or `post` for `send`; `the amount`, `the link`, `the address`, `the account number`, `the picture` or `the file` for `who gets it`), without any address or amount. Hidden content, a request without a tool title, a tool title over 120 characters (shown cut), and a body that would have to be cut to fit the cap offer Reject only. Host tickets (browser consent and Computer Use) are not given actions. Success is `200 {success:true, answered:true}`. An already-answered permission is the non-error `409 {success:true, answered:false, alreadyAnswered:true}`. A malformed body is `400` (`PUSH_ANSWER_INVALID_REQUEST`), an action other than approve or reject, or approve with a Reject-only token or for a request that has `needsScreen` by now, is `400` (`PUSH_ANSWER_INVALID_ACTION`), and an option outside the original request is `400` (`permission_denied`). Bad tokens are `401` (`PUSH_ANSWER_INVALID`, `PUSH_ANSWER_EXPIRED`, or `PUSH_ANSWER_REPLAYED`), ineligible devices, administrator policy, or a host that does not allow remote writes `403` (`DEVICE_REVOKED`, `APPROVE_NOT_ALLOWED`, `REMOTE_POLICY_VIEW_ONLY`, `REMOTE_POLICY_OFF`, or `FORBIDDEN`), a permission that is gone or still queued behind another one of its chat `404` (`stale`; a queued one does not spend the token), and unavailable host state `503` (`AUTH_UNAVAILABLE` or `PUSH_ANSWER_UNAVAILABLE`).

## ACP Agent Chat Events

The event names live in `src-tauri/src/acp/events.rs` and `ACP_EVENTS` in `src/renderer/lib/acp-api.ts`. The relay delivers them to every client (see the reference above). The subsections below describe the payloads and semantics that need more than a table row.

### `acp:plan_update`

**Purpose:** Agent execution plan changed ([Agent Plan spec](https://agentclientprotocol.com/protocol/v1/agent-plan)).

**Payload:**

```ts
{
  agentId: string
  sessionId: string
  plan: {
    entries: Array<{
      content: string
      priority?: 'high' | 'medium' | 'low'
      status?: 'pending' | 'in_progress' | 'completed'
    }>
  }
}
```

**Semantics:**

- Emitted when the agent sends `session/update` with `sessionUpdate: "plan"`.
- Each event replaces the session plan entirely (full list).
- Empty `entries` clears the plan in the renderer (`PlanPanel` hidden).

See `docs/acp-agent-plan-compliance.md` for registry compliance tiers and agent vendor expectations.

#### Persisted plan snapshot (`termul-plan` fence)

When a turn ends (`_onPromptComplete` in `src/renderer/stores/acp-store.ts`), the renderer
snapshots the live `plans[sessionId]` onto the just-finished assistant message's `blocks` as
a fenced code block with language `termul-plan`:

````md
```termul-plan
[{"content":"Read AC file","status":"completed","priority":"high"},{"content":"Fix bug","status":"in_progress","priority":"high"}]
```
````

The fence JSON is `JSON.stringify(PlanEntry[])` — shape 1:1 with `PlanEntry`
(`src/renderer/lib/acp-api.ts`). One fence per assistant message (last write wins; a prior
fence on the same message is replaced). The snapshot rides on the existing `ChatMessage.blocks`
persistence path (no new schema field).

On `openHistorySession`, the renderer scans assistant messages in reverse for the
fence, parses the JSON, and repopulates `plans[sessionId]` before any new `acp:plan_update`
would arrive — so a reopened chat shows the prior plan immediately. Malformed JSON is dropped
from the plan store (logged `source: 'planRehydrate'`); the agent can still emit a fresh plan.

> **Cache-only rehydration:** The fence lives in the renderer's in-memory `messages` projection
> and the `payloadCache` (updated on `_onPromptComplete`). The durable store (CAP-2 host-owned
> history) does not contain the fence — cross-restart rehydrate does not work. In-session
> rehydrate (switching away and back) works via the cache update. Fixing cross-restart requires
> a host-side synthetic record (tracked in `_bmad-output/deferred-work.md`).

> **Renderer memory bounds (CAP-1/CAP-2):** The live transcript window is bounded on the
> renderer side, losslessly:
>
> - **Payload cache pins** — at most 8 pinned entries (`markSessionPayloadPinned`); the oldest
>   pin is evicted when the cap is exceeded, and `selectProject`/`addProject`/`deleteProject`
>   unpin the switched-away project's sessions (`unpinProjectSessionPayloads`). Evicted cache
>   entries refetch from the host on scroll-up — nothing is lost.
> - **Live message window** — `trimLiveWindow` caps `messages[sessionId]` at 300 (+ the
>   reader's backfill allowance; the in-flight streaming tail is never trimmed). Trimming
>   engages only after a durability probe (`loadSessionPayload`) confirms the host holds the
>   full payload; a session whose probe resolves `null` (`live_only` / degraded host) is
>   untrimmable and keeps every message.
> - **Live tool calls** — the live calls in `toolCalls[sessionId]` plateau at 500
>   (`MAX_LIVE_TOOL_CALLS`): the oldest *finished* calls drop, in-flight ones are always
>   retained, and every install path (reopen/resume/recovery) applies the same cap. A dropped
>   edit, delete or move call leaves a path-only file-change summary (`restoredSummary`), and
>   summaries do not count toward the cap, so the Changed files list never loses a file
>   that an edit, delete or move call touched. In a git repository the list still shows
>   only those files that git reports uncommitted, and a file changed only by a shell
>   command never enters it.
> - **Tool raw output clamp** — a string `rawOutput` ≥ 32 KiB clamps to 32 KiB +
>   a `[termul: tool output truncated]` marker on live update (logged once per toolCallId
>   without content; non-string values pass through).

The `termul-plan` fence is **not** rendered. The sticky `PlanPanel` in `AgentChatPanel` is the
only plan UI, for the live turn and for a reopened chat. Display and copy paths strip the fence
(`stripTermulPlanFences`). On `openHistorySession` the fence still restores `plans[sessionId]`.
A finished turn's restored plan has no `in_progress` items: turn end, and a reopen of a finished
turn, return those items to `pending`. See `docs/acp-agent-plan-compliance.md` for the new-plan
vs in-place-update rule.

### `acp:usage_update`

**Purpose:** Agent-reported context-window utilization for a session (ACP `sessionUpdate: "usage_update"`; requires the protocol `unstable_session_usage` feature).

**Payload:**

```ts
{
  agentId: string
  sessionId: string
  used: number
  size: number
  cost?: {
    amount: number
    currency: string
  }
  rateLimit?: ClaudeRateLimit
  limitReached?: ClaudeRateLimit
}
```

**Semantics:**

- `rateLimit` is the Claude plan rate-limit state when it does not block the chat. A state that blocks the chat (`rejected` with no overage in use) travels only as `limitReached`, so clients that predate the host's account switch never run their own switch on it. When only the prompt error of a managed Claude agent names such a limit, the host sends it before the error in a `usage_update` with `used` and `size` 0. `resetsAt` and `kind` name the blocking window of the plan that resets last.
- Emitted when the agent pushes a usage update; Rust forwards `used`/`size`/`cost` without additional gating (`UsageUpdateEvent` in `src-tauri/src/acp/events.rs`).
- Each event **replaces** the renderer’s current usage state for that session (`used`/`size`; optional `cost` when accepted).
- Renderer validation (`_onUsageUpdate` in `acp-store.ts`):
  - Drops the update when `used` or `size` is non-finite, or when `used <= 0` or `size <= 0`.
  - Ignores updates for unknown sessions.
  - Keeps optional `cost` only when `amount` is finite and `> 0` and `currency` is non-empty; otherwise omits cost (zero/placeholder costs are not stored).
- TypeScript mirror: `UsageUpdateEvent` / `ACP_EVENTS.usageUpdate` in `src/renderer/lib/acp-api.ts`. Keep Rust and TypeScript field names (`agentId`, `sessionId`, `used`, `size`, `cost`) aligned.

### `send_prompt` errors

When a *different* prompt is rejected because a turn is already in flight, Rust returns a string containing the stable code `ACP_TURN_IN_PROGRESS` (matched by renderer `ACP_TURN_IN_PROGRESS_CODE` in `prompt-queue-orchestration.ts`; on `/ws` the same case is `err.code: "rate_limited"`). Do not reword this prefix without updating both sides.

### `send_prompt` reply and `turnId` dedupe

Every carrier (the WebSocket and the desktop's Tauri channel) runs the same shared service (`src-tauri/src/web/prompt_turn.rs`). The reply is either the ACP stop reason string (the turn ran on this call) or a receipt object for a resend of a `turnId` the host already saw:

- `{"receipt":"in_progress"}` — the same `turnId` is still running;
- `{"receipt":"accepted"}` — the same `turnId` already finished (including by error, timeout or crash).

A same-`turnId` resend is never `rate_limited`/`stale`. A different `turnId` while a turn runs stays `ACP_TURN_IN_PROGRESS` / `rate_limited`. Callers that omit `turnId` get no dedupe.

### Turn terminators

Every accepted turn ends with exactly one durable, session-scoped `acp:prompt_complete {sessionId, turnId?, stopReason}` (one exception, a forced close, is below). `stopReason` is an ACP stop reason (`end_turn`, `cancelled`, …) or a host terminator: `error` (agent RPC failure, or the turn could not start after acceptance), `timeout` (idle/hard turn deadline), `crashed` (the agent connection closed with the turn active). The existing `acp:agent_error` is still emitted for `error`/`timeout`. A second terminator for the same `turnId` is dropped, and any terminator releases the turn claim. Host shutdown keeps its separate `interrupted` marker, with `atClose: true` from a host that closed in order and `false` from the start after a crash.

#### A member that went in circles

In a chat of a crew member the host ends a turn itself when the member did the same step again and again with the same answer: 5 times in a row when the step failed, 10 times when it worked. A command that worked counts only when its folder is known (`cwd` or `workdir` in its input, or `_meta.claudeCode`). It names that end `went_in_circles`, and never `cancelled`. `times` beside that name is how many times the same step came. Read the number from there, never from a constant or from `message`:

| Where | What says it |
| --- | --- |
| Any chat of a member | `acp:agent_error`, then `acp:prompt_complete` with `stopReason: "error"` and `error: {message, providerCode: "went_in_circles", times}`. `acp:agent_error` has `providerCode` and `times` too. `message` is one English sentence for people |
| `send_prompt` that waited for the turn | The error code `went_in_circles`, with the same sentence |
| A chat opened again | `lastTurnError` with `providerCode: "went_in_circles"` and `times` |
| A turn of a group (`CrewTurn`) | `state: "failed"`, `reason: "went_in_circles"`, `times` |
| A run of a routine | `status: "failed"`, `stopReason: "went_in_circles"`, written as every other reason of a failed run, without `times` |
| The run of a group's routine that ended last (`routineEnded` of the `groups` scope) | `how: "failed"`, `reason: "went_in_circles"`, `times` |
| A job (`CrewWork`) | `state: "halted"`, `why: "stuck"`, `inCircles: true`. The host did the round once more before that; until then the job stays `working` |

A client that does not know the name shows a turn that failed. `times` is left out of every other end. A person's own Stop in the same moment wins and stays `cancelled`. A turn that ended by itself in that moment, or at the limit of its AI, keeps that end.

At the third time in a row the host tells the agent so with `_session/steering`, when the agent takes that. No event and no record says it: it is neither a `user_steer` nor a message.

### Agent and session endings

Every ending of an agent is announced to every connected client, never only to the one that asked for it. A kill (`kill_agent`), an idle reap and a crash emit `acp:session_closed {agentId, sessionId, reason}` for each live session, then `acp:agent_disconnected {agentId, reason}` (a crash emits `acp:agent_crashed` and `acp:agent_error` first). `close_session` emits `acp:session_closed` with `reason: "closed"` and leaves the agent running. `reason` is one of `killed`, `reaped`, `crashed` or `closed`. Only process shutdown (`kill_all`) is silent.

`close_session` during a running turn cancels the turn, waits for its terminator, then closes the session, so the turn still ends with exactly one `acp:prompt_complete` followed by `acp:session_closed`. If the agent does not confirm the cancel in time, or does not answer the close within 30 seconds, the host drops the session locally, emits `acp:session_closed`, and replies with an error. A turn that ends only after a later turn of that session began has no `acp:prompt_complete`: the `acp:session_closed` ended it. `delete_agent_session` has the same 30 seconds; without an answer it replies with an error and the session stays.

Until a close or a delete is answered, the session starts no turn (`ACP_TURN_IN_PROGRESS`) and no reopen. `load_session` and `resume_session` fail with `ACP_SESSION_CLOSING: …`, not with `ACP_REOPEN_TURN_ACTIVE: …`: no turn runs, so a client must not attach to one. A reopen that is still waiting for the agent when the session is closed fails with the same code.

The host reaps an agent only after `--agent-idle-window-secs` (default 1800) with no host-observed activity: no running turn, no unanswered approval, question or elicitation, no running agent-owned terminal and no reopen in flight. Connections, subscriptions and presence never keep an agent alive, and a disconnect never stops one.

### Codex session extensions

The host puts `capabilities._meta.troupeSessions` on the capabilities of an agent (`spawn_agent`, `list_agents`) when the agent is the Codex adapter. Each field is a boolean: `codex`, `read` (`_session/read`), `ephemeral`, `fork` and `forkAtTurn`.

- `import_agent_session` reads the history with `_session/read` when `read` is true. The agent session is not opened, so it is not closed. The model comes from `session/options`.
- `create_session` with `ephemeral: true` and `oneShot: true` marks a session that never becomes a chat. When the agent offers `ephemeral`, the host sends `_meta.codex.ephemeral: true` and `promote_session` refuses that session. `oneShot` has no effect with `promotable: true`.
- `fork_session` works as for Claude chats, and the agent carries the same `capabilities._meta["troupe/fork"]`. A short-lived Codex process finds the cursor in the agent's history and makes the fork. A cut right before a command such as `/compact` or `/review` is refused with `unsupported`. After `ACP_MODEL_PROVIDER_MISMATCH` the fork uses the model provider of the agent that refused the reopen.
- `resume_session` and `load_session` can fail with these codes. `ACP_THREAD_ACTIVE_WRITER`: another Codex client holds the chat, and the host already tried again with backoff. `ACP_MODEL_PROVIDER_MISMATCH`: the chat was made on another model provider; `fork_session` continues it on the current one. `ACP_MODEL_PROVIDER_UNAVAILABLE`: the provider of the chat is not configured or not allowed. A `load_session` after one of these fails the same way.
- `resume_session` and `load_session` accept `continueIfMissing: true`. Codex stores a thread only with its first real turn. When the agent does not know the session and the saved transcript has only local commands (`/status`, `/skills`, `/mcp`, `/plan`) or no prompt, the host makes a fresh session and links it with an `agent_switch` record whose `summaryText` is `Continued in a new session.`. The reply is then `{continuedIn: {newSessionId, configId}}` and the session asked for stays closed. The client opens `newSessionId` as it follows an agent switch. A second request gets the same session.

### Pi adapter

The host puts an adapter in front of `pi-acp`. With Pi 0.99 or later and Node.js on the host, Pi gets the MCP servers of the session (stdio and HTTP), and its modes are `default`, `acceptEdits` and `fullAccess`. A chat starts in `fullAccess`, a sub-agent and a one-shot session in `default`. Thinking levels are only in the `thought_level` config option. `set_mode` with a thinking level still sets that option.

- `capabilities._meta.troupeSessions` has `ephemeral`, `fork` and `forkAtTurn` true, and `codex` and `read` false. `fork_session` works as for Codex chats.
- Without that Pi, `capabilities._meta["troupe/noMcp"]` is `true`: the agent takes no MCP servers, its only mode is `fullAccess`, and a sub-agent or automation that must ask does not start.

### `send_prompt` durability ordering

The `send_prompt` handler persists the prompt so a transport failure can never erase an accepted user message. The handler:

1. verifies authoritative session ownership (`AcpManager::owns_session`) — rejects a cross-agent session id before any durable write;
2. claims the turn by `turnId` (above);
3. resolves the ephemeral flag (`AcpManager::is_ephemeral_session`) — backend-ephemeral utility sessions never get a `user_prompt` record (no durable history or sidebar row);
4. starts the prompt on the driver with a one-shot accept hook: the driver thread runs it the moment it ACCEPTS the prompt, before the turn task exists, and the hook sequences + fans out the durable `user_prompt` (`WsRelaySink::record_user_prompt`; payload `{agentId, sessionId, turnId, content, origin?, via?, knows?}`) — so it can never be delivered after a chunk of its own turn, and a prompt the driver rejects (`ACP_TURN_IN_PROGRESS`) leaves no `user_prompt`;
5. awaits the durable flush (`WsRelaySink::flush_prompt_record`) after acceptance; a flush failure is logged with session context only (never prompt content) and does not unwind the accepted turn.

A reopened chat materializes the user bubble (from the durable `user_prompt` record) and derives the title, even for agents (e.g. OpenCode) that do not reliably send a live `session_info_update` title.

#### What a turn is for

A turn the crew puts in a member's home chat carries `origin: {kind, id}` in its `user_prompt`. The record keeps it, so a live event, a replay and a snapshot all have it, and so has the user message of `get_session_payload` and its `_tail` and `_before` forms.

| `kind` | `id` | Turns |
| --- | --- | --- |
| `routine` | the routine | a run of a routine, its text begins with `Routine · <name>` |
| `idea` | the idea | an idea a person or the member itself started |
| `group` | the group | a turn in a group, unless another member asked for it |
| `handoff` | the turn, as in the `groups` scope | work one member hands another, in a group or outside one, and the answers to it outside a group |

Everything else has no `origin`: what a person sends, also when the text or the `turnId` looks like one of these, the sentence of `crew_routine_ask`, an edited draft, and every record of an older host. A client cannot set it: `send_prompt` has no such field. A `kind` a host does not know is left out of the user message.

#### Who wrote the words

A text block in the `content` or `displayContent` of `send_prompt`, and in the `content` of `steer_prompt`, can say in its `_meta` that the person sent words they did not write:

```json
{ "type": "text", "text": "Pay 1200 to Sari", "_meta": { "troupe.dev/writtenBy": "ai" } }
```

`TextBlockMeta` and `WrittenBy` in the protocol crate name it. The app sets it on a press on a card that an AI drew and on a message that the AI proposed, also when the person changed some of it. `user_prompt` and `user_steer` carry it back, and so does the saved chat. For a crew member the host takes nothing in such a block as proof of what the person wants. A request that goes to another mail address or has another amount than such words said gets a finding that says so ("Your message said Rp 204.000. This pays Rp 350.000."), with the `kind` it has for typed words and after all other findings. A message that is word for word what the agent proposed last gets the mark from the host in a member's chat, whatever app sent it. `crew_until_done` still takes such words in `user_said` to stop a work that goes on, or, when the sentence itself asks for less, to make it smaller. A value it does not know counts the same. The mark changes nothing else, in no chat, and the agent gets it with the block.

#### A member goes on with another AI

A chat is the session of its agent, so another AI needs another chat. `crew_member_open_chat` with `goOn: { agentId, insteadOf }` does the whole change at once or not at all: it starts a chat with `agentId`, then one save gives the member that brain (its model, mode and options were of the old agent, so they are dropped) and that chat as `chatId`, and keeps `insteadOf` in the member's `chats` with `place: { kind: "personal" }` and `ended: true`. An unused one is not listed. A host that knows the field has `takesAnotherAi: true` in the Crew view. An older host ignores it and answers with the chat there is, so a client must take `chatId === insteadOf` as "not changed".

The reply has `changed: true` for the request that changed it. When `insteadOf` is not the member's chat any more, as after a second press or on another device, nothing starts: the reply names the chat there is now with `changed: false`. Only the client that got `changed: true` sends an unanswered message again. The change runs to its end when the connection that asked for it closes; the Crew view says then what came of it.

The old chat is stopped with the change, as a member's chat in a group it left is: its agent process, its sub-agents and the commands it left running. `stopped: true` in the reply says that a sub-agent or a command still ran then, so that the client can tell the person. The new session is told in any case that such work was stopped.

The new chat's `continuedFrom` is written before the save, so its history shows the old one in front of it. Its session is told the last messages of the earlier chats word for word, up to 12 KiB, with its first turn. A job that waits for the limit goes on in the new chat. A turn that only waits for the account's limit to pass does not hold the change up and is cancelled after it.

Refusals, after which nothing has changed: `CREW_MEMBER_BUSY` (a turn runs in the old chat, a request waits there, or the host moves it to another account), `APPROVE_NOT_ALLOWED` (this device may not approve, and the member would ask less), `CREW_CHAT_FAILED` (the agent did not start), `not_found` (no such member or agent) and `CREW_READ_ONLY`.

#### A new topic

The talk goes on in the same place, and the member's AI begins without what was said before. A topic begins with the first message in it, never by itself, and has no name. In a group it is known by the message that began it.

| Where | What | Says |
| --- | --- | --- |
| Crew view | `takesNewTopic: true` | `crew_member_open_chat` takes `goOn.newTopic`. Without it there is no "New topic" in a member's chat |
| Scope `group:<id>`, in its state | `takesNewTopic: true` | `crew_group_send` takes `newTopic`. Without it there is no "New topic" in that group |
| Crew view, a member's `chats[]` | `newTopic: true` | On a chat that `ended`: a new topic began after it. The line stands between this chat and the one that names it in `continuedFrom` |
| Crew view, a member's `chats[]` | `isLong: true` | On the personal chat the member has now: the talk is long |
| A `message` entry of a group | `newTopic: true` | The line stands over this message |
| A turn entry of a group | `commandsStopped: true` | The member began its new chat with this turn, and a command it had left running in the old one was stopped, then or by the press that ended what the topic waited for. Said once, on this turn, whatever becomes of it |
| Scope `groups`, a group in `groups[]` | `isLong: true` | The talk in this group is long since its newest topic |
| Scope `groups`, a group in `groups[]` | `topic: <message id>` | The message that began the newest topic. Left out before the first one. A client that closed the offer of a new topic keeps this id with it |

Each `true` is left out when it is not so, and by older hosts. Long means that half of what the AI can hold is in use or that the AI cut the talk down once; where the AI does not say that, 60 messages of people. In a group it goes by the member with the most in use. It does not get short again before a new topic, unless it was counted by messages and an AI says then that it has less in use. After a start the host reads the saved chats again, about 20 seconds later. Until then it does not count the messages of a group, because it does not know whether an AI there says how much it has in use. The view and the list of groups are sent with each change, both ways. The host says no more than that: whether a day has passed, whether something works or waits, and whether the offer was closed on this device is for the client.

**A member's own chat.** Send `crew_member_open_chat` with `goOn: { agentId, insteadOf, newTopic: true }` when the person sends the first message, and then that message into the `chatId` of the reply. `agentId` is not read then: the member keeps its AI, model, mode and options. `insteadOf` is the chat on screen. The change is the one of [another AI](#a-member-goes-on-with-another-ai), all at once or not at all, with the same reply. The message goes into `chatId` once, whatever `changed` says:

- `changed: true`: this request began the topic. `stopped: true` when a command that was left running was stopped with it. When another device changed the AI meanwhile, the topic begins after the chat of that one. `chatId` can be a chat that was there before, when nobody had written in it.
- `changed: false` and another `chatId` than `insteadOf`: the topic had begun, by a second press or on another device.
- `changed: false` and `chatId` is `insteadOf`: nothing was said there yet, so it is a new topic already.

`CREW_MEMBER_BUSY`, and nothing has changed: a turn runs or waits for the limit of the account, a request or a question waits, a sub-agent works, a job of that chat is `working` or `waiting`, or the host moves the chat. Keep the words. Never `APPROVE_NOT_ALLOWED`. The other refusals are those of another AI. A job that is `halted` moves to the new chat and stays halted.

**A group.** `crew_group_send` with `newTopic: true` posts the message and begins the topic with it. The answered `message` entry has `newTopic: true`. The mark is dropped, and the message is posted, when nothing else was said in the group. Turns that were made before go on. Each member gets another chat for the group with its first turn on a message of the topic. That turn is `queued` with `waiting: "busy"` and `waitsFor` this group while something from before the topic still works in the chat it had: a turn, a sub-agent, or a question or request without an answer. A person ends that and need not wait for it: `crew_turn_stop` for the turn that waits, for its message or for an earlier turn of that member, and `crew_turn_retry`, stop all that still works in the old chat. The next turn of the topic then begins at once, and one that was stopped with it begins with `crew_turn_retry`. Work that is queued from before the topic goes first, and nothing is stopped then. A command that was left running holds nothing up. It stops when the member begins its new chat, and that turn has `commandsStopped: true`. A message that is taken back takes the mark with it.

#### The folders a member works in

A person can give a member up to 5 folders on the host's computer. They say where to look first and are no fence: an agent runs with the rights of the computer's user. In the Crew view the member has them as `folders`, each a `CrewFolder`, in the order they were added, and without the field when there are none. A host that can do this has `takesFolders: true` in the view; an older one says nothing and knows neither request. Only `crew_folder_add` and `crew_folder_remove` change them. `crew_member_upsert` keeps the ones the member has, so an app that does not know them cannot take them away, and a new member begins without any.

`path` is where the folder really is: the host follows every link and opens the folder before it says yes. Adding a folder the member has already changes nothing and answers its id. `insteadOf` names one of the member's folders that gives up its place for the new one ("Choose again"), also when there are 5. A folder inside another one may be added too, and two members may have the same one.

| Code | Message | When |
|---|---|---|
| `CREW_FOLDER_EVERYTHING` | That is everything on this computer. Pick one folder inside it. | the whole disk, a drive, the user's folder, or one that holds it |
| `CREW_FOLDER_CLOSED` | This folder belongs to Troupe or holds passwords. Pick another one. | Troupe's own folders, a member's home, and the places the host closes to its file routes |
| `CREW_FOLDER_NOT_THERE` | This folder is not there right now. | no folder is at `path`, or the disk does not answer in time |
| `CREW_FOLDER_NOT_OPENED` | This computer does not let Troupe open this folder. | the system refuses, for example after a "no" to macOS |
| `CREW_FOLDER_LIMIT` | A teammate can have 5 folders. Take one away first. | a sixth one |

An unknown member, `insteadOf` or folder to put back is `not_found`, and a `path` that is not absolute `VALIDATION_ERROR`. A folder that only has a closed place inside it may be added, and that place stays closed.

`crew_folder_remove` takes a folder away. With `undone: true` the same request puts it back: the same `id` and `addedAt`, at the place it had. The host knows the last 20 it took away until it ends, and only for this hire; after that the answer is `not_found`, and the client can add the `path`. Taking away one that is gone already is no error.

`missing: true` on a folder says that it is not there right now: moved, renamed, on a disk that was taken out, or no longer opened. It stays in the list and counts again as soon as it is back at its `path`. The host looks before each turn of the member and, while somebody watches the Crew view, about every 20 seconds, and announces the view when something changed.

What a folder does:

- **The member is told** in its role block, from its next message on: where its folders are, and which one is not there.
- **The session gets the folders** as `additionalDirectories`, with the folders of the projects it knows, those in `worksIn` and the crew's, that could be given to it too (one that is the whole home folder of the user could not), but only on an agent whose session the host can hold to its rules, which is Claude today. In a folder of its session an agent may read, and often write, as its own settings say. The host makes Claude ask there and opens its session anew when a folder is taken away. With any other agent it could do neither, so those are told of the folders and no more. An agent that asks first except for changes of files gets none either: it would change files there without asking.
- **A session that is open gets them before its next turn**, and loses the ones that were taken away: the host opens it again where it is. When that can't be done, for example because a command still runs in the background, the turn goes on with the folders the session has, and the next one tries again. A chat nobody wrote in yet can't be opened again, so its first turn has the folders it was opened with.
- **A file there gets its row** when the answer names it (see [What a member made](#what-a-member-made)). The host never searches these folders.
- **No file is changed with fewer questions.** In work that a member begins by itself, a rule for files still holds for its own folder only, and a folder given here is not that. In work that a person asked for, a rule for files holds in every folder, as before.
- **Reading may need no question any more.** Many agents read without asking in the folders that they opened. So only a device that may approve gives a member a folder, or puts one back (see [Devices that may not approve](#devices-that-may-not-approve)).

A member who is let go loses the list; the folders and what is in them are never touched.

#### A member's own picture

A member can have a picture of its own, which a client shows instead of the face in `avatar`. In the Crew view the member has the mark of it as `picture`, and no field when it has none. The mark is the SHA-256 of the stored bytes in lowercase hex, so what a mark stands for never changes and a client fetches each once. `avatar` stays beside it: an older client shows that face, a newer one does while the picture loads or cannot be had, and it is the member's face again when the picture is taken away. A host that can do this has `takesPictures: true` in the view. An older one says nothing and knows neither request.

Giving a member a picture takes two requests. `crew_picture_add` stores it and answers the mark, then `crew_member_upsert` sends the member with `picture` set to it. Both need what every change of a member needs. Reading one with `crew_picture_get` takes no more than reading the crew, so a view-only device can.

- **`picture` in `crew_member_upsert`:** a mark sets it, `null` takes it away, and a member sent without the field keeps the one it has, so a client that does not know pictures takes none away. A mark that is not stored here is `not_found` and nothing is saved, unless the member has it already.
- **What is taken:** a PNG, as wide as it is high, of at most 512 pixels a side and 1 MiB. Clients send 256 by 256, turned upright. The size in bytes is checked before anything is decoded, the kind is read from the bytes, and the sides are checked before the pixels are decoded. Everything else is `VALIDATION_ERROR`.
- **What is kept:** a PNG that the host writes itself from the pixels. Text, place, camera and whatever else was in the file are gone. The mark is that of this PNG and not of what was sent.
- **Where:** `crew-pictures/<mark>` in the data dir, not in the home of a member. The same picture is stored once, for however many members.
- **How long:** as long as a member or a chat in `retainedChats` has it. A picture that nobody has any more stays 7 days after that, and so does one that was stored and never given to a member, so another device that still shows it can fetch it. Older ones are deleted when the host starts and when a picture is stored. At most 200 wait like this, and past that the oldest goes sooner. None is deleted while the host could not read all of the crew's record.
- **Who left:** `retainedChats` has `picture` beside `avatar`, as they were when the member was let go.
- A log has the size of a picture and the first 8 characters of its mark.

#### The projects the crew knows

A person picks up to 12 projects that everybody in the crew knows. The Crew view has their ids as `projects`, in the order of the person, and without the field when there are none. A host that can do this has `takesProjects: true` in the view. What a member knows is these and then its own `worksIn`, each once. Wherever `worksIn` counts, a project of the crew counts for everybody: its folder opens with the session, and a member who gets it in `worksIn` too asks no less than before. `crew_member_upsert` does not change the list.

`crew_projects_set` replaces the whole list. The same id twice counts once, and an empty list takes all away.

| Code | Message | When |
|---|---|---|
| `CREW_PROJECTS_LIMIT` | The crew can know 12 projects. Take one away first. | a thirteenth one |
| `CREW_PROJECT_UNKNOWN` | This project is not in Troupe any more. | an id that is new in the list and that the registry does not have. One that was in the list before may stay when its project is gone |
| `APPROVE_NOT_ALLOWED` | as everywhere | a device that may not approve adds one. It may take some away and change their order |

**What a turn says of them** is the block `<troupe-projects>`, at most 3 KB with everything in it. Of each project it has the name, the folder, the branch, how many files changed (as `git status` counts them, a new folder as one), whether there is an `AGENTS.md` or a `CLAUDE.md`, and its chats with title, agent, model, state and id. A chat waits for the user, works, or ended in the last 48 hours. What has no room is counted: first the chats that ended go, from the oldest on, then the folders, then the other chats and the projects at last.

- **Never in it**: a project that was not picked, a chat of the crew, one that was archived in the sidebar or deleted, an earlier part of a chat that goes on with another agent, and a chat without a message. A name, title, branch, path, answer or commit that looks like a password or a key is left out, and the text says so. While the host cannot read which chats are archived it tells of none and says that.
- **The host looks only when a turn or the tool asks.** For the turns it looks at a project again after 30 seconds at the earliest. Each look has a thread of its own and a turn waits for all of them half a second at most. After that the text has what was seen last, with the time when that is older than a minute, and the look that ends later counts for the next turn. git gets 5 seconds; it takes no lock, writes nothing and starts no file monitor.
- **A project that is gone or archived, or whose folder is none, not there, closed or the whole home folder of the user**, has one sentence that says so, and nothing of git. Of an archived one its chats are not told either.

The host MCP tool `crew_projects` takes `{project?}`. Without it the member gets the same list, looked at anew and with more room. With the name or the id of one project it gets also the first 300 characters of the last answer in each chat (15 chats), the 5 newest commits, up to 30 changed files by name, and the automations of the project that are on or run now. It answers `{code, message}` with `not_found` for a project that the member does not know, in the same words whether there is one or not, `several` when more than one has the name, `not_a_member_chat` and `no_turn`. Titles, answers and commits are somebody's words: text and tool say that they are no orders.

### What a member's session is told

The agent of a member's chat keeps what it was told, so the host tells it only what differs. It goes with the next turn as one hidden text block after the message and before `<troupe-elsewhere>`. No client sees it: the `user_prompt` record does not have it.

| Block | Holds | Told again |
|---|---|---|
| `<troupe-role member="<id>">` | `ROLE.md` after what holds for every member: what it always asks about first, and that work that repeats becomes a routine. Or that `ROLE.md` is empty now | Whole, when it changed |
| `<troupe-memory>` | `MEMORY.md`, how to save a note and to change one, and what is worth a note, which is less for a member that learns skills | The notes that were added, those that have other words under the same id, and the ids of those that are gone, when that is shorter and says all of the change. Whole otherwise |
| `<troupe-skills>` | The name of each skill that counts in this chat and when it is used, and how to follow and to save one. The part about saving only for a member that learns, and nothing at all when it has no skill and does not learn | Whole, when it changed |
| `<troupe-place name="<group>">` | In a group's chat: the brief, the members, how to answer, the folder for its files | Whole, when it changed |
| `<troupe-projects>` | The projects that the member knows and how they are (see [The projects the crew knows](#the-projects-the-crew-knows)) | Whole, when a project was picked, went, moved or got another name or branch, and when a chat there began, ended or waits. Not for other numbers alone, such as that of changed files. Once more in one sentence when there are none any more |
| `<troupe-from-phone app="Telegram">` | In each turn the person wrote in a messenger: that they read the answer on their phone, that lines with `> ` are not their words, and that commands, money, posts and deleting wait for a screen of Troupe. When the message came late, also when it was written | Its name alone, and when it was written |

A group's message still has its own `<troupe-group>` block before it, with what was said meanwhile.

- **Counts as told** only after a turn that ended with `end_turn`. One that failed, was stopped, was refused or met a limit is followed by one that tells the same again.
- **Everything is told again** when the session may have lost it:
  - Another agent or account has the chat, or an agent loaded it from its history (`session/load`).
  - The agent reported a compaction: a tool call `Compact conversation` of the kind `think`, or `compaction` in `acp:session_info_update`.
  - `used` in `acp:usage_update` fell below half of the most it was.
  - The message before it began with `/`, which may be a command that compacts or clears the session.
  - The host restarted. What was told is noted in memory only.
  - 19 turns went by, for an agent that reports nothing.

#### What a member knows from its other chats

A crew member's own chat (`chatId` in the crew view) does not hold what the member did in its other chats. The host adds that to the next turn there, whoever started it, as a hidden `<troupe-elsewhere>` block, without a model. `knows` in the `user_prompt` record says what was added. The user message of `get_session_payload` and its `_tail` and `_before` forms has it too, and `content` stays as the person wrote it.

```json
{ "knows": {
  "places": [
    { "groupId": "grp-shop", "name": "Shop team", "count": 3, "since": 1766102400000 },
    { "name": "Raka", "count": 1, "since": 1766102460000 }
  ],
  "text": "<troupe-elsewhere>\n…\n</troupe-elsewhere>"
} }
```

- `places` counts the finished work the member was told of, the place with the newest first. `since` is when the first piece of it ended (epoch ms). Work outside a group has no `groupId`: `name` is then the member who asked for it, and is left out when nobody else did. `places` is empty when the turn only names what goes on.
- `text` is the exact block the agent got: one line for each piece of work with when, where, who asked, and the first 160 characters of the request and of the reply. Where it quotes a message of a group, the names of up to 3 of its files come after it, without a path: `"Is it paid?" (files: a.png, b.pdf)`. It says "you worked on" where the host does not know that a person or a teammate asked, as for a routine or the report of a reached limit. It has at most 8 lines and 2 KiB, and each finished piece ends with its id (`[turn 812]`), which `crew_look_back` takes. Finished work that finds no room is counted (`Shop team: 2 more.`).
- What may hold a password or a token, in the request or the reply, is counted and not quoted.
- **Once:** the host keeps a mark for each chat and moves it when the turn ends with `end_turn`, before the next one can start. A turn that the agent did not accept, that failed, was stopped, was refused or met a limit, or that a host restart cut off leaves the news for the next one, so after such a turn the same work can be told again. A turn that goes on after an account limit is part of the answer before it and is told nothing. When it ends with `end_turn`, what the turn before it was told counts as told too. Work that ended more than 14 days ago is not told.
- **What goes on:** up to 3 turns that run, wait for the user or failed in the last day and were not tried again get a line that says so on every turn, with the first 60 characters of the request. A turn that failed before it began does not say what was asked. That does not move the mark, so their end is still told. When there is not room for all, the 3 newest finished pieces of work go first, then these lines, then older finished work.
- **Left out:** what ran in this very chat, what an earlier hire of the member did, turns that were stopped, and groups with `keepsToItself`. That switch counts when the member's chat is told, not when the work was done: once it is off, earlier work can be told too.

`knows` is left out when there is nothing to tell, in other chats, and by older hosts. A group's turn runs in the member's chat for that group, so it is news here. So is what other members asked of it outside a group, and what it began by itself: both have a chat of their own (see [A member's chats](#a-members-chats)), and an idea it began has a line without anybody's name. A client cannot set it. One a host cannot read is left out of the user message.

**Looking back.** In any chat of its own a member can call the host MCP tool `crew_look_back` with `{where?, query?, turn?, before?}`, all optional. The host tells the member's chat for a group that it can, and that what was said elsewhere stays there unless the user asks for it. The description of the tool says so too, because an agent that compacts its session in the middle of a turn may lose what it was told.

- It finds the finished, failed and running work of the calling member in its current hire, and what was said in its own chat with the user, for teammates and on its own ideas. The chat with the user is the whole talk: also what was said before a new topic, and before it went on with another AI. In a group it also finds what others posted in that group, but a message only once a turn told this chat of it: until then it can be taken back as read by nobody. Work that failed before it had a `startedAt` is left out for the same reason, and so is a running turn until its chat took it (`chatId`). The digest names such a turn without its words. Nothing of another member's chats is ever read.
- `where` is the name or id of a group, or `here`, `user`, `teammates` or `ideas`. A group with `keepsToItself` is found only from inside it. Asked for from elsewhere it answers as a group that does not exist: `no_such_place`.
- `query` has words that all have to be there. `turn` reads one piece in full by its id: `812`, `c34`, or `c2-34` from the second chat it had with the user before this one. `before` goes on from an earlier answer. One look reads up to 20 such earlier chats and gives a `before` for the rest.
- The answer is text in a `<troupe-look-back>` block of at most 8 KiB. The names of the files that came with a message are told with its words, also elsewhere than in its group, and `query` finds them. A path is only told inside the group. What may hold a password or a token is counted, whatever `query` says, and never quoted (`may_hold_secret` for a `turn`). So is an answer in a chat outside a group when the host cannot tell what it was for, such as one after a sub-agent reported: it may be a group's. The list says how many, not where, and as a `turn` it is `not_found`.
- Refused calls answer `{code, message}`: `not_a_member_chat` in a chat that is no hired member's, `no_turn` when no turn runs there or when the agent works in more than one chat, `no_such_place`, `not_found`, `may_hold_secret`, and the codes of a room.
- Used in a group's turn, the other places named in `where`, and those the answer shows something from, are saved in that turn as `lookedIn` before the answer is given. When they cannot be saved there is no answer. A look everywhere that shows nothing leaves no trace, also when it counts what was left out: that names no place and repeats no word.

**`read_chat`** refuses an agent of the crew every chat of the crew but the one it is in, also another one of the same member. A sub-agent reads what the chat it works for may read. Ordinary chats read what they read before.

#### What a member knows how to do

A skill says how the user wants a kind of work done: a name, when it is used, up to 12 steps and up to 6 lines to look out for. Each line knows whether it is the user's or the member's. The host keeps the skills. A member hears of them in `<troupe-skills>` (see [What a member's session is told](#what-a-members-session-is-told)), and opens and saves its own with two tools of the host MCP server.

`watch {watch:"crew", scope:"skills"}` starts with `CrewSkills`: `{members: CrewMemberSkills[], changes: CrewSkillChange[]}`. Every delta is that whole value again. A member who is not in `members` has no skills and `learns`. Older hosts refuse the scope as `unsupported`, and the eight `crew_skill_*` requests as `not_implemented` (a host may know seven of them and not `crew_skill_give`).

```json
{ "members": [ { "memberId": "ana", "learns": true,
    "skills": [ { "id": "skill-1", "rev": 2, "name": "Monthly invoices",
      "when": "The month ends and the invoices go out", "on": true,
      "from": { "by": "member", "at": 1766106003000, "chatId": "chat-ana",
                "turnId": "crew-5b0c…", "place": { "kind": "personal" } },
      "uses": 4, "lastUsedAt": 1766192003000, "fileChanged": false,
      "path": "skills/monthly-invoices" } ],
    "offers": [], "lastUses": [] } ],
  "changes": [ { "id": "change-2", "rev": 2, "memberId": "ana",
    "skillId": "skill-1", "name": "Monthly invoices", "kind": "changed",
    "added": ["Put the total on top."], "removed": ["Put the total at the end."],
    "because": "the total has to be on top", "from": { "…": "…" },
    "undone": false, "canUndo": true } ] }
```

- **Limits:** the name has at most 60 characters, `when` 120 and each line 240, one line each. A member has at most 60 skills, 20 of them on. Two skills of one member never have the same name, whatever the case of the letters. A new skill is on, so it is refused as `tooManyOn` when 20 are.
- **Refusals** are `not_found` for a skill, offer or change that is not there, else `VALIDATION_ERROR` or `REVISION_CONFLICT` with `err.details` as `CrewSkillRefused`: `{reason, field?, skillId?, current?}`. `field` is one of `name`, `when`, `steps` and `lookOut`. `changedSince` and `offerClosed` are the two conflicts.
- **Unknown words:** a client reads a `kind`, `why` or `reason` it does not know as one it cannot name, and an unknown `state` of an offer as closed.
- **Changes:** a member has its newest 100. The newest 20 carry their lines and can be undone; the older ones say only what happened. `canUndo` is false when the skill was changed since, and when there is no room to put it back.
- **Offers** are what a member suggests. `why` is why it was not saved at once, the first of these that is true: `privateGroup` (in a group that keeps to itself, it changes a skill that counts elsewhere too), `fromPhone` (the user wrote it in a messenger), `unseenWords` (the member knows of words from a messenger that nobody has seen in Troupe), `newAddress` (a web or mail address, or a long number, that is neither in the user's message nor in the skill), `yourLine` (it takes away or changes a line of the user's), `afterUndo` (the user took back a change of this, or said no twice in a row), `ownIdea`, `tooManyOn` (20 are on) and `secondToday` (a second new one in one chat within a day). An offer without `because` is always the member's own idea, whatever its `why`. One that is kept, refused or gone stays in the list for 30 days, so a chat can say what became of it. An open one is `gone` as soon as its skill is changed or deleted. A closed one has its words in `text`, and no `added` and `removed`. `strange` has those of `added` whose address or number is new, whatever `why` says, so an app can warn at the line; it is absent when there are none, once the offer is closed, and from an older host.
- **`onlyIn`** names the group in which a skill was learned, while that group keeps to itself: the skill counts there and nowhere else. It follows the switch of the group, in both directions. When the group is deleted the skill goes off and keeps `onlyIn`, and `on: true` is refused as `groupIsGone`. `crew_skill_set` with `everywhere: true` ends all that.
- **Files:** the record is `crew-skills/<member-id>.json` in the data dir. `skills/<name>/SKILL.md` in the home of the member is a copy to read, in the open format for skills, and changing it changes nothing. The host compares the files when it starts, when somebody begins to watch, and when a skill is read. `fileChanged` then stays until `crew_skill_file` answers it, with the `fileHash` that `crew_skill_get` gave, and the host does not write that file meanwhile. A file that is missing is written again.
- A record that cannot be read is kept beside the new one as a `.bak` file, and the skills are made anew from the files: off, with `fileChanged`, and without their history. The file of a skill that counts only in a group names that group (`metadata`, `troupe-only-in`), so `onlyIn` outlives the record. A record of a newer Troupe is not touched, and neither is one that cannot be opened: the member then has `readOnly: true` and no `skills` in the list, and each change is refused as `CREW_READ_ONLY`.
- When a member is let go its record is deleted. The files stay in its parked home.
- **Deleted for good:** a day after a skill was deleted, or a new one was taken back, its words are gone from the record, and it cannot be put back. Of a new one that was taken back the record keeps a number for each word for 30 days, to know one like it.
- No words of a skill go into a log. Words that look like a password or a key are refused as `mayHoldSecret`.

##### Giving a skill

`crew_skill_give` puts a copy of a skill into the skills of each member in `to`. The copy is that member's own from then on: a later change on either side changes nothing on the other. It is on and counts everywhere, `givenBy` names the member it came from, and `from` says that a person gave it, and when. Each line keeps its owner. What the user once wrote about the first one (`because`) does not come along.

The reply has one entry for each member in `to`, in that order: `{memberId, state, skillId?, on?, changeId?, reason?}`. What stops one member stops no other.

- `given`: the member has it, as `skillId`. A member that has a skill with the same name and the same words gets no second one, so the same request sent twice gives one copy. `on` says whether the member follows it: a skill that was switched off before stays off.
- `sameName`: the member has another skill with that name, `skillId`, and nothing was changed. The person picks, and the client sends the request again for that member with `onSame`. `replace` puts the words into that skill. It is a change like any other, `changeId`, so `crew_skill_undo` brings back the old words and where they came from. It leaves the skill off when it was off. `both` gives the copy a name of its own, such as "Monthly invoices (from Ana)", and a number after the name of the giver when that is taken too.
- `refused`: the member did not get it. `reason` is a word of `CrewSkillRefused`, such as `tooManyOn`, `full`, `memberIsGone` or `notSaved`, or `onlyInGroup` when `replace` was asked over a skill that counts in one private group alone. A client reads a `state` it does not know as `refused`.

A skill with `onlyIn` is not given at all: the whole request is a `VALIDATION_ERROR` with the reason `onlyInGroup`.

**What the member does.** The host tools `crew_skill_read` and `crew_skill_save` are only offered to a session that runs in a member's home, and not to its sub-agents: the host starts its MCP server there with `TERMUL_PLAN_MEMBER=1`. Both work only while the member answers in the chat that calls, and only when it is the one chat of that agent at work.

- `crew_skill_read {skill?}` answers with the skill whole, in a `<troupe-skill name base>` block, or without a name with the list. Opening one counts in `uses`, `lastUsedAt` and `lastUses`, once for each answer.
- `crew_skill_save {skill?, base?, name, when, steps, lookOut?, because?, otherWork?}` answers `saved`, or `waits for the user's yes at a screen of Troupe; go on without it`. A change names the `skill` and the `base` that reading it gave.
- **The proof.** It is saved at once only when `because` stands word for word in what the person typed for the answer that is being given: the message, what was written while the member worked or typed into a question it asked with `ask_user` (a picked answer is the member's words), or the message in the group that it answers. It has at least two words; case, white space and the kind of quotation mark do not count. The host compares; it does not ask the member. After an account limit the words go on to the turn that continues the answer. The text of a routine, an idea, a hand-off, a draft or a note of the host is no proof, and neither is a line the person quotes or the name of a file, a chat, a note, a canvas or a skill the person only picked. What is kept, and what the person reads, is the whole sentence the words stand in, at most 240 characters of it. A `because` that is not found is left out, and the skill is then the member's own idea.
- **At most one** save or offer for each message. Of its own ideas one can wait at a time, and one a day in each chat; what the user refused, or a change the user took back, is not suggested again for 30 days. After two noes in a row everything the member learns waits for the user for 30 days, or until the next yes.
- **A refusal** is an error with `{code, message}` as its text. `code` is one of `not_a_member_chat`, `no_turn`, `one_per_message`, `learning_off`, `no_such_skill`, `switched_off`, `one_is_there`, `choose_another_name`, `changed_meanwhile` (the message has the skill as it is now), `nothing_new`, `not_now`, `full`, `missing`, `too_long`, `too_many`, `not_one_line`, `may_hold_secret`, `not_readable`, `not_saved` and `internal`. Only the code goes into a log. A skill that does not count in this chat is `no_such_skill`.

#### What a member remembers

The host finds out by itself what a member wrote into its `MEMORY.md`: it reads the file before a turn of the member and after it, however that ended, and compares. It asks no agent and reads no tool call, so this works with every agent.

`watch {watch:"crew", scope:"remembered"}` starts with `{changes: CrewRemembered[]}`, the newest 300 of the whole crew, the oldest of them first. A delta has the same shape with only the changes that are new or were taken back; of two with one `id` the higher `rev` counts. Older hosts refuse the scope as `unsupported`.

```json
{ "id": "change-1", "rev": 2, "memberId": "ana", "kind": "added",
  "text": "Invoices go out on Fridays", "secret": false,
  "from": { "by": "member", "at": 1766106003000, "chatId": "chat-ana-shop",
            "turnId": "crew-5b0c…", "place": { "kind": "group", "id": "shop" } },
  "undone": false, "canUndo": true }
```

- `kind` is `added`, `changed` (then `before` has the old words) or `removed` (then `text` has the words it had). Headings, rules and a note that only moved or got another date are no change. One reading finds at most 100 changes.
- `from.by` is `member` with the chat, its turn and its place; `user` for a change through `crew_member_memory_add` or `_remove`; or `unclear`.
- **Whose a change is:** the file is read at every begin and end of work, and what changed between two readings belongs to the only chat the member worked in meanwhile. When there were two, or when the host did not see one end, it is `unclear` and only `at` is known. What is written while no chat works is in no change. Work of an agent without a turn (`agent_working`) counts with the turn before it. `goesOnWith` names the earlier turn whose work a wake goes on with.
- `secret` is set for a note that looks like a password or a key. Its words are not sent and not saved. The host keeps them in memory to put the note back; after a restart `canUndo` is false for that direction.
- Files up to 1 MiB are compared. Over 64 KiB a change is still told, but not taken back.
- The changes are in `crew-remembered.json` in the data dir, the newest 500 of each member and at most 2 MiB. Those of a member who is let go are removed. A change with which a person took a note out, by `crew_member_memory_remove` or by `crew_remembered_set`, is dropped with its words after a day, and with it what was told earlier of the same note; until then it can be taken back, later the answer is `CREW_NOTE_CHANGED`. No words of a note go into a log.

#### Notes of a group that keeps to itself

While a group has `keepsToItself`, what a member learned in it is told to that member only in that group. MEMORY.md still holds every note; the host leaves lines out of what it tells.

- The host keeps in `crew-remembered.json`, for each line of the notes, the groups it was learned in. A line the member rewords keeps its groups, wherever that happens, and one that comes from two groups has both. A line with the same words and another date stays where it was, also one that counts everywhere. Headings count as lines. A note from the person (`crew_member_memory_add`, `crew_member_memory_everywhere`) has no group, and neither has one that was there before a host saw it written.
- The rule holds when the member is told, not when the note was written: `keepsToItself` switched on or off counts for the notes that are there. A session that was told a note that is kept since is not told so, and gets no new words of it. When the note is removed the session hears its id, as of every note.
- `onlyIn` on a note and on a `CrewRemembered` has the ids of the groups that keep it to themselves now, and is left out when there are none. One that still exists is the only place where the note is told. When it is deleted, or when there are two, the note is told nowhere. A deleted group keeps the notes if it kept to itself when it was deleted. A change whose `onlyIn` or `from.place` is another than before comes again in the `remembered` watch with a higher `rev`.
- A group can get the id of a deleted one, because a client makes the id from the name. It gets nothing of the old one: when a group is deleted, and again before one is made, the host gives what is kept under that id another one, `<id>-<16 letters and digits>`. That is so for notes, skills, suggested skills, the changes of both, `lastUses`, `privateWork` and the chats that are to be deleted. So an `onlyIn` or a `from.place` of a deleted group names an id that no group has. A group is not made, with `CREW_WRITE_FAILED`, while that cannot be saved. What an older host left under the id of a group that is there again counts as learned in the deleted one.
- When one of two chats that worked at once was in such a group, or when the end of a turn in it was not seen, `from` is `unclear` or left out and the note is kept to that group all the same.
- While a member works in a group the file also says so (`at_work`), with the digests of the lines its notes had. A host that was killed meanwhile reads the notes at its next start, before anybody works, and what is new is of that group.
- A `crew-remembered.json` that cannot be used is copied to `crew-remembered.json.corrupt-<n>.bak`, which stays until somebody deletes it, and the history starts anew. Each note is then kept to all the groups it can be of: those its member has a chat for, and those that kept to themselves and are deleted. `crew.json` has the latter in `privateWork`, which no client gets. A member that worked in no group keeps all its notes everywhere. A file of a version this Troupe does not know is one that cannot be used. A file that cannot be read or copied stays as it is, and nothing is saved.
- Where lines are left out the member reads: "Some lines of MEMORY.md are left out here because they belong to another chat. Do not open the file for them, bring them up or write them down again." It names no group, and nothing there says to read MEMORY.md again. A look around for ideas (`initiative`) reads the notes without the kept ones and without this line.
- Lines are compared up to 1 MiB of the file. What a member writes anew in its own words after it opened the file is a note of the chat it writes it in.

#### A note is changed or dropped

`crew_note_change {note, text?}` is a host tool that only a session in a member's home gets, like `crew_skill_save`. `note` is the id behind `crew-note:`, or the words of a line that has no id. `text` is the new text, one line of 1 to 500 characters; without it the note is dropped. It answers `changed` or `dropped`. The host writes the line under the lock of the crew, keeps its id, and starts over when the file changed meanwhile.

- **Refused:** `unknown_note` for a note that is not there, and in the same words for one that this chat may not be told; `users_note` for a note that the person wrote, or of which the host does not know who did, when the person typed nothing for this answer (what an AI wrote and the person only sent does not count) and always while the member tidies up (`crew_member_memory_tidy`); `not_in_notes`, only then, for new words that the changed note can't take from the notes, see below; `note_changed` when the line is another one by now; `not_saved` when the file could not be changed; `invalid_note`; `no_turn` when nobody can say which chat asks.
- The change is one of the `remembered` scope, from the chat and the turn that called. The new line keeps the groups of the old one and gets that of the chat.
- `crew_remembered_set {undone: true}` also takes back a change that a later one followed: the later ones of the same note are taken back with it, and the watch tells all of them. When the person changed the note after that, the answer is still `CREW_NOTE_CHANGED`.
- No answer says to read MEMORY.md: the file can have lines that this chat is not told.
- A note is the member's own only when the host saw the member add it. A note of an unknown writer stays so when the member rewords it or writes the same line into the file anew.
- "Tidy up your notes." as a message (`TIDY_UP` in `troupe-crew-words`) is not counted as typed, so it opens no note of the person. A client does not send the message of such a turn (`notes-tidy-<uuid>`) again.
- While the member tidies up, a changed note only gets numbers, dates and addresses that stand in the notes of this chat, and none of a group's note goes into one that counts beyond the group. When the member has or had a chat in a group that the changed note is not of, the same holds for every word. In an answer to what the person typed, nothing of this holds.
- A tidying turn that did not end well (`EndTurn`) is kept in `crew-remembered.json`. The next answer to the person in the member's own chat then tidies too, until one ends well.
- It proves nothing: neither a note nor a change of one makes an address or an amount known.

#### What a member made

When a turn of a member has ended, the host looks once for the files that are new or changed since it began, and keeps those that a person would look for: the ones the answer names, or else one to three that people open. A file that is hidden, or that holds keys or passwords by its name (`id_rsa`, `*.pem`), is never one of them. It asks no agent, so this works with every one. The look comes after the end of the turn was told, so no message waits for it.

`watch {watch:"crew", scope:"made"}` starts with a `CrewMade`: `{files: CrewMadeFile[], looked: CrewMadeLooked[]}`. `files` has the newest 300 rows of the whole crew, the oldest of them first, and of each member at least its newest 40 as long as they fit. A delta has the same shape with only the rows that are new or changed; of two with one `id` the higher `rev` counts. `removed` has the ids of rows that went with their group. An older host refuses the scope as `unsupported`. `crates/troupe-protocol/fixtures/crew-made.json` has every frame below.

```json
{ "id": "made-1", "rev": 1, "memberId": "bima",
  "from": { "by": "member", "at": 1766106003000, "chatId": "chat-bima",
            "turnId": "turn-1", "place": { "kind": "personal" } },
  "name": "Invoice 0412.pdf", "kind": "pdf", "fits": true, "edited": false,
  "size": 48213, "path": "/…/crew/bima/Invoice 0412.pdf", "elsewhere": false,
  "state": "here", "mark": "5f1c2a90b7d34e68" }
```

- **`looked`** names each turn once when its look is over, also when nothing was made, the look failed or it took longer than 2 seconds. The rows of the turn are in the same delta, so a client can draw the end of an answer and its rows in one frame. It waits at most 500 ms, and not at all with a host that refused the scope. After the 2 seconds the rows can still come, without a second `looked`. Work of an agent without a turn has its rows and no `looked`.
- **At most three rows** for a turn. `kind: "folder"` stands for many files in one folder, and `kind: "list"` for the others when there were more: "8 more". Both have `count`. A row of a folder says how many files it stands for and never that they are new: many programs save by putting a new file in the place of the old one.
- `edited` is `true` for a file that was there and that the turn changed. When the host cannot tell it is `false`: a client then says only the kind.
- `name` is for a screen: without control characters and marks nobody sees, and shortened when it is very long. The file itself may be called something else, and `path` has that.
- `kind` is by the bytes. With `fits: false` the file is called something that it is not, and a client does not open it. It never opens a `program` and never draws a `drawing` (SVG).
- **Later:** `state` is `here`, `changed`, `gone` or `away` (the computer cannot reach it now). The host looks again when somebody begins to watch, at the end of each turn of the member, and when the file is asked for. A file that was moved or renamed in a turn is found again: `name` and `path` follow, and `wasName` has the old name. `changedBy` is there when a later answer that has a row for the same file changed it. A row never goes away by itself, except with its group.
- `mark` stands for the very bytes the host last saw there, of a file over 50 MiB for its size and time. When they change it changes with `state` and `rev`, and `size`, `kind` and `fits` are those of the new file. A `folder` and a `list` keep the `count` and `size` they had with the answer; what became of their files is in the list of them.
- `onlyIn` has the group the file was made for while that keeps to itself. The row is drawn only there.
- Rows of a member who was let go stay, and their files are found in its old folder. A member that is hired anew gets none of them.
- The rows are in `crew-made.json` in the data dir: the newest 200 of each member and at most 1 MiB. Of a row that went with its group, or because there were too many, it has where the files are: what was made for a group that kept to itself stays off the person's phone also then. No copy of any file is kept, and no name, path or content goes into a log. A file that cannot be used is copied to `crew-made.json.corrupt-<n>.bak` and the rows start anew; one of a newer Troupe stays as it is, and nothing is saved.

`GET /fs/made-file?id=<id>&mark=<mark>` answers the bytes of a row, with `offset` and `length` for one window as in `GET /fs/raw`, behind the same sign-in. A device that may only look may read them too. No path is taken. The host opens the file and then checks what it opened: that it is where the row says, that the file routes may serve it, and that its bytes are those of `mark`. Links are not followed. A picture and a PDF have their own type; everything else is `application/octet-stream` with `Content-Disposition: attachment`.

For a `folder` or a `list`, `?id=<id>` answers `{success: true, data: CrewMadeItems}`, which is `{count, items: CrewMadeItem[]}`: the first 100 files as they are at that moment. `mark` is not looked at. `?id=<id>&item=<item>&mark=<mark of the item>` answers the bytes of one of them.

| Status | `code` | When |
|---|---|---|
| 400 | `INVALID_PATH` | `id` is missing, `mark` is missing for a file, or `offset` and `length` do not go together |
| 404 | `NOT_FOUND` | no such row or item, or the file is no longer there |
| 409 | `CREW_FILE_CHANGED` | the bytes are not those of `mark`. The new `mark` comes with the row in the watch, for an item with the list asked again. Say so before anything else is shown, and ask again only when the person wants the new one |
| 413 | `FILE_TOO_LARGE` | over 100 MiB, with `size` and `limit` |
| 503 | `CREW_FILE_AWAY` | the computer cannot reach the file now, or it did not answer in 20 seconds |

**A web page in a browser.** `POST /html-preview/alone` with `{id, item?, mark, origin}` answers `{path}` for a row of the kind `page` (behind the same sign-in, also for a device that may only look). `origin` is the address of the host as this client knows it, and a browser opens `origin` + `path`. It is refused with the codes above, with `FILE_TOO_LARGE` over 10 MiB, and with `UNSUPPORTED_MEDIA` for a row that is no web page or an `origin` that a policy cannot name, like an IPv6 address: the page could lead its frame to another page of the host there. A client behind a Connect relay cannot use it: a browser tab has no way to sign in there.

- **For one browser, for ten minutes.** The first browser that opens the link gets a cookie for it. Another one is answered 403. The one that has it can load the page again for ten minutes, then it is 404. The links also end with the remote token and with the host.
- **Always those bytes.** The page is read each time. When the row is gone or stands for another file, the tab says so and shows nothing of it.
- **Cut off.** `GET /preview/alone/<token>/` answers a frame without a script, and the page stands in an `iframe` of it. The page draws the pictures and fonts it carries, and runs the scripts written in it where the browser holds back calls (WebRTC) as well, which no policy does: `Connection-Allowlist: ()` in Chrome and Edge from version 152 on, told by "Chrome/N" in `User-Agent` (not in an Android WebView, "; wv"). Every other browser gets it without scripts, without its `<link>` and `<meta>`, without the page in a `srcdoc` and without the address of a link that leads out of the page (a browser may call it when the pointer is over the link), with one line over it when something in it needs a script; a page that is not UTF-8 is answered 415 there. It has an origin of its own and so no storage, and it can load no address, no file beside it and no page of the host. It cannot leave its frame, send a form, open a window or start a download.
- Nothing of this is shared with the previews of the editor (`/html-preview/open` and `/preview/<token>/<file>`), which serve the files beside a page.

### One seq authority per session log

`WsRelaySink` (`src-tauri/src/web/sink/`) numbers every record of a session log. Relay events and host-authored records (`local_title_generated` for a background title, `agent_switch`) take seqs from the same counter; the session writer never assigns one. Assign + durable enqueue + ring append + per-client enqueue run in one critical section, so a subscription never has a gap between its replay and its live events and receives each event it is given in seq order, once. Replay skips seqs that are absent from disk (events that are not durable); the cursor work that follows adds drop handling for slow peers. The critical section only queues the durable write: the disk write is asynchronous and never ordered before delivery. A replay or snapshot that reads from disk first waits for the writer queue (the writer barrier) and registers under the same lock; subscriptions without persistence read the in-memory log only. The shutdown `interrupted` marker takes its seq from the relay through `SeqAuthority`. A host record is durable and live under one seq (`record_host_event`); `local_title_generated` is relay-only (desktop keeps getting the `session_info_update` twin).

### Log epochs and the replay cursor

A replay cursor is `(logEpoch, lastSeq)`: `lastSeq` only means something against the log incarnation `logEpoch` names. A durable session's epoch is minted at creation and stored in its `metadata.json` (`logEpoch`; a legacy file gets one when the store is loaded, written back at that load), so it survives a host restart. It rotates on a restart when the session's seq frontier had run ahead of the disk: a live-only event (e.g. `permission_request`) takes a seq the JSONL never holds, the first one marks the metadata (`headAheadOfDurable`, host-internal), and a load that finds the mark mints a new epoch and clears it. A non-durable session's epoch is minted per process; a terminal's per spawn. `WS_PROTOCOL_VERSION` is 7 (3 introduced the epoch fields, 4 the `gap` and `heartbeat` frames, 5 the `watch` and `unwatch` requests and the `watch` frame, 6 the removal of the `projects_changed`, `chat_history_changed` and sid-less agent events, 7 the `fs`, `store` and `terminals` watches and the removal of `watch_project`, `unwatch_project`, `fs_changed`, `fs_watch_ended`, `worktree_branch_renamed` and the sid-less `browser_open_request`). Each side refuses another number, so a change that an older side can ignore, like a new optional field, keeps it.

- `subscribe{sessionId, lastSeq?, logEpoch?}` replies `{sessionId, replayed, logEpoch, headSeq}`; `headSeq` is the allocated seq frontier read under the seq lock at registration. Events with `seq <= headSeq` are replay (the durable log may skip non-durable seqs); events above it are live. A different `logEpoch`, or `lastSeq > headSeq`, replies `stale` and registers nothing: the client installs `recover_session_snapshot` instead (server history mode) and continues from its `(logEpoch, watermark)`. In live-only mode there is no snapshot: the client drops the cursor and subscribes live, and reports the session as degraded. A client also never sends a nonzero cursor without its epoch: it takes the same snapshot path.
- `recover_session_snapshot` replies `{sessionId, watermark, headSeq, logEpoch, events}`; `get_session_cursor` replies `{sessionId, watermark, logEpoch?, headSeq?}` (the epoch fields are absent for a session the host does not know). `get_session_payload` carries `metadata.logEpoch` (omitted when the session has none).
- `get_session_payload` and `get_session_payload_tail` carry the session's newest context usage and plan, however old the record is: `usage: {used, size, cost?, seq}` from its newest `usage_update` with a token count (a report of only a plan limit has 0 tokens and is skipped), and `plan: {entries, seq}` from its newest `plan_update`, with the entries as in the event. Each key is absent when the session has no such record. Empty `entries` mean that there is no plan any more. `seq` is the record's, so a client that already has a newer one from the same `metadata.logEpoch` keeps it; with another epoch the payload's values are the newer ones, because seqs can repeat. The rate limits of a `usage_update` are left out, and `get_session_payload_before` carries neither key.
- Terminal `attach{terminalId, claim, lastSeq, logEpoch?}`: a cursor from another spawn's epoch, or ahead of the log head, replays the whole retained log with `reset: true` (the `replay` frame and the attach reply both carry `reset` and `logEpoch`); the client clears the terminal first. Clients send the epoch they learned with the cursor; a nonzero cursor with no known epoch goes out as `logEpoch: ""`, which matches no epoch, so it replays everything with `reset`. The host applies the same rule itself: a nonzero cursor with no `logEpoch` is refused too. The desktop `terminal_attach` command takes the same optional `logEpoch`.
- Terminal `attach{…, output?: "base64"}`: the host sends this connection the terminal's output as `data_base64` and `replay_base64`, the same frames as `data` and `replay` with each piece of output as a base64 string instead of a list of numbers. It holds until the next `attach` of that terminal on this connection. Without `output`, and on a host that doesn't know the field or its value, the output comes as `data` and `replay`, so a client that asks reads both. React doesn't ask.

### Bounded delivery, gap frames and heartbeat

Every session subscription holds a bounded channel (256 items, plus room for the replay it started with) into its connection's outbound queue; the host never grows a queue for a slow peer. Fan-out does not wait:

- A LOSSY event (`message_chunk`, `tool_call_update`, `commands_update`, `plan_update`) that finds the channel full is dropped. The host then sends one top-level `{"type":"gap","sid":"..."}` frame (no `seq`) as soon as the channel has drained, even if no further event follows. The client answers with `recover_session_snapshot`.
- A reliable or idempotent event that finds the channel full is never dropped: the host closes the connection and the client resumes by `(logEpoch, lastSeq)`. The connection queue's own overflow tolerance (`ServerConfig::overflow_tolerance`, default 15) applies behind the channel.
- The write loop sends `{"type":"heartbeat"}` every 10 s straight to the socket (no `seq`, never queued behind events). The client treats any host frame as proof of life; 2.5 heartbeat intervals without one start a probe, then a reconnect. The client's own `ping` request now only keeps the host's watchdog fed.
- The client applies events with `seq <= headSeq` (replay, holes allowed) in order, and events above `headSeq` only when they are `last + 1`. Any other seq is not applied: the session installs a snapshot (one in flight per session) and resumes at its watermark. Events that overtake a `subscribe` or snapshot reply are held until the reply names the replay boundary; a `gap` held during a sync is always acted on, because the drop may lie past the snapshot's head. A session whose resubscribe keeps failing degrades alone (cursor retries, then snapshot, then `degradedRecoverySessions`); the reconnect never fails as a whole.

### State watches

The project list, the chat-history index, the agent roster, a project's file changes, shared store keys and a project's terminal set are state, not session logs. They reach a client through `watch` instead of `seq = 0` broadcasts, which a client could miss, receive twice or never receive on a socket without a session subscription.

- `watch{watch, scope?}` with `watch` one of `projects`, `chat_history`, `agents`, `chat_activity`, `chat_details`, `crew` (scope `""` for the crew itself, `requests`, `routines`, `initiative`, `remembered`, `made`, `skills`, `works`, `messenger`, `groups` or `group:<groupId>`), `fs` and `terminals` (scope = a project id) or `store` (scope = a store key: `shared/...`, or `device/<deviceId>/...` of the connection's own device; any other key is refused with `STORE_KEY_SCOPE`). The host queues one top-level frame `{"type":"watch","watch","scope","revision":{"hostEpoch","n":1},"reset":true,"state":...}` and then replies `{watch, scope, revision}`, so the client holds the state when the reply arrives. `unwatch{watch, scope?}` is idempotent. View-only connections may watch. An unknown watch or scope is `unsupported`; an `fs` watch of an unknown or archived project is `not_found`; a `store` watch on a host without a store is `STORE_UNAVAILABLE`; a full connection queue is `rate_limited`. `watch_project` and `unwatch_project` no longer exist.
- Each change is a delta frame `{"type":"watch","watch","scope","revision":{"hostEpoch","n"},"delta":...}`. `n` counts per connection and watch, and a socket receives each watch once, whatever sessions it subscribed to. A second `watch` of the same watch replaces the subscription and restarts at `n = 1` with fresh state.
- State and deltas: `projects` — state `{projects, defaultProjectId}` (what `GET /projects` returns), delta the replacement state; `chat_history` — state the persisted-session index (what `list_persisted_sessions` returns, empty without durable history), delta `{changed: [sessionId]}` (empty list: changed in bulk) which the client answers by refetching; `agents` — state the live agent summaries, delta `{event, payload}` for `agent_spawned`, `agent_crashed`, `agent_error` and `agent_disconnected` (a kill or an idle reap arrives as `agent_disconnected` with a `reason`; applying one is idempotent). `agents` also carries the transient `{event: "browser_open_request", payload: {agentId, url}}`, which is not roster state, so a delta lost to a gap is lost. `chat_history` also carries `{changed: [], event: "worktree_branch_renamed", payload: {worktreePath, oldBranch, newBranch}}` for a branch rename. `fs` — state `{root}` (a state after the first one tells the client to refresh its trees), delta `{root, paths}` for one debounced batch of changes, and a last delta `{ended: true, reason}` when the project is no longer watchable (the host then releases the subscription; the client asks again). `store` — state and delta `{exists, value?}`, the value the key holds after a write or delete from any connection. `terminals` — state and delta `{terminals: [{terminalId, projectId, cwd, attached}]}`, the project's terminals including detached ones, replaced after each spawn, kill, reap, first attach or last detach, with no claim credential (`list_preserved` still issues claims). `chat_activity` — state `{sessions: {sessionId: {busy, needsYou, unread, turnEnd, projectId}}}`, delta `{sessionId, busy, needsYou, unread, turnEnd, projectId}`, one chat's record as it stands. The relay derives the record from the session events it numbers, so a connection with no subscription to the session gets it too: `busy` while a prompt turn is open (`user_prompt` without its `prompt_complete`) or `agent_working` is true, cleared by `session_closed` and by the agent's `agent_crashed` or `agent_disconnected`; `needsYou` while the relay holds a pending permission, question or elicitation of the session (host `host:` tickets are not counted); `unread` while the newest `prompt_complete` the host saw (`turnEnd`, `{seq, logEpoch}`) is past the session's last-read marker (`mark_chat_read`), and never for a chat a crew member has besides its personal one; `projectId` is the project in the session's persisted record (`null` without one), so a surface counts a chat it never opened under its project. A record with every flag false means the chat has nothing to show and leaves the state (a read turn end is not kept, so `turnEnd` is `null` then). Records live in memory, and a deleted session's record is dropped along with any later event of it. A host restart starts with no records: the agents it ran are gone, so nothing is busy or needs the user, and the New activity of turns that ended before the restart is lost, because the last-read markers it is compared with live in memory too (rebuilding the turn ends from the session logs without them would flag every chat ever answered). Every chat list (the desktop Chats panel and tab chrome, the phone drawer) and every project-level count (the rail's Needs you badges and activity marks, the status bar pill, the phone's Needs you count and its screen-reader announcements) reads this watch; a surface showing an unread chat sends `mark_chat_read` at `turnEnd`. `chat_details` is described below. `crew` — state and delta the Crew view (what `crew_list` returns), the whole view after each change.
- `chat_details` says what each chat asks and does, for a list that shows more than a dot. State `{sessions: {sessionId: Details}}`, delta `{sessionId, ...Details}`, one chat's details as they stand, where `Details` is `{ask, step, failure, last}`. All four fields are always written, `null` when there is nothing to say. A chat with four nulls is not in the state, and a delta with four nulls removes it. The texts are data, never finished copy.
  - `ask` — `{kind, requestId, agentId, tool, text, cut, options, count, since}`, the oldest request that waits. `kind` is `permission`, `question`, `form` (an elicitation) or `install` (an MCP server). `requestId` is what the answer names (the `questionId` of a question) and `agentId` is the agent that asked, which is a subagent for a request that a subagent raised under this chat. `text` is the command of an `execute` permission, else the title, the question or the message, at most 2,000 characters. A permission without either has the title of its running tool call. `cut` speaks for permissions: `false` promises that `text` is all the request would do, so a list may offer to allow it. The host says so only for an `execute` permission whose input holds exactly one command, as a string, that is in `text` whole: not longer, not masked (the mask can also hide the rest of a command) and without control, format, direction or other characters that do not show, or spaces other than the plain one (line breaks and tabs are fine). Beside the command the input may hold only a description, a timeout, whether it runs in the background, and a folder (`cwd` or `workdir`) that is the chat's own. When the input names no folder, the host does not know where the command runs: the agent's shell can have moved, and a subagent (see `agentId`) works in its own worktree by default. Everything else is `cut: true`: any other key, whether the host knows it or not, a command given as a list of words, a title that asks for network access, a permission without a command, and every permission that is not `execute`, plain edits too. An `install` is always `cut: true`, because its name does not say what it would start. For a `question` or a `form`, `cut` only says that `text` was longer, is masked or is empty; its options and fields are never in `text`. A list opens the chat for a request that is cut. `tool` (the ACP tool kind, from the tool call when the request has none) and `options` (`[{optionId, name, kind}]`) are `null` except for a permission. `count` is how many requests wait, `since` when this one was raised (Unix ms). Host `host:` tickets are not counted, as in `needsYou`.
  - `step` — `{text, tool, since}` while the chat is `busy`: the title of the newest tool call that still runs, else the active plan step (`tool` is `null`). The own calls of a subagent and plan writes are not steps.
  - `failure` — `{text, code}` after a turn that ended with `error`, `timeout` or `crashed`, until the next turn starts. `code` is the `providerCode` of the error, or `null`.
  - `last` — `{text, files}` after a finished turn (not a cancelled or failed one): the first line of the agent's last message, at most 140 characters, Markdown included, and how many different files the completed tool calls of that turn changed.
  - A change of `ask` goes out at once. Every other change goes out at most once a second for each chat, and the newest wins. Credentials in every text are masked before it is cut, like the titles the host saves.
  - The host derives this only while a connection watches. Records live in memory: a chat has one from its first prompt until it closes, and a host restart starts with none. A deleted chat leaves the state for good, also when its agent still runs or still asks. An agent that crashes or is reaped leaves only the `failure`. Watching needs View, and answering needs what it needed before. A host without this watch answers `unsupported`; show what `chat_activity` says then. No desktop or web client reads it yet.
- The host never waits to queue a delta. A delta that finds the connection queue full is dropped but keeps its `n`, so the next frame shows the hole. A `{"resync":true}` marker then takes the next `n` and is queued as soon as there is room, so a hole shows even when no later change comes.
- The client applies a delta only when it is `n + 1` of the same `hostEpoch`. A skipped `n`, a different epoch (a new serve start), a `resync` marker or a reconnect makes it send `watch` again and rebuild from the fresh state.
- `projects_changed` and `chat_history_changed` no longer exist, and the relay no longer sends `agent_spawned`, `agent_crashed`, `agent_error` or `agent_disconnected` without a session as `seq = 0` events. `browser_open_request`, `worktree_branch_renamed`, `fs_changed` and `fs_watch_ended` no longer exist either: the relay sends no `seq = 0` event except the `auth_required` handshake frame, and an agent-level event no watch carries is logged and dropped. The web client reads the watches: the project switcher rebuilds its list from `projects`, the chat-history sidebar installs the `chat_history` index and refetches on a delta, the agent store reconciles its roster from `agents` and takes `browser_open_request` from it, the explorer refreshes from `fs`, and `watchStoreKey` exposes the `store` watch. The persistence facade (`watchShared`) watches each shared key (`shared/lww/...`, `shared/cas/...`) once the page has read it, applies a frame only when it differs from the value the page last read, wrote or applied (so the echo of its own write is dropped), and applies nothing while the key's last read failed; owners only update memory, so an applied value is never written back.

### Store keys by surface

Every surface keeps its state in the host store through the same `store_read` / `store_write` / `store_delete` requests and the same scopes: `device/<deviceId>/<key>` (this device only), `shared/lww/<key>` and `shared/cas/<key>`. A `store_write` of a device key may name the `baseRevision` it was made over: when the key is at another revision (0 = absent), the host refuses it with `STORE_CAS_FAILED`. Without one, the last write wins. A host from before this ignores it. A browser or phone sends them over `/ws`; the desktop sends them over its Tauri Channel carrier (`ws_channel_open`, `ws_channel_send`, `ws_channel_close`) to the host store it runs in the same process, so the 256 KiB value cap, the per-device byte budget, the revisions and the shared-key watch apply to the desktop too. The desktop's store connection presents no token (the process boundary is the auth) and reconnects on demand after the host ends an idle connection. The desktop plugin-store file `termul-data.json` is no longer an authority.

The host reads `<app data dir>/termul-data.json` once at startup and keeps it as a pending import. The first device whose `store_*` request arrives over the desktop carrier takes it over, in one write, before that request runs:

- A shared key (the table in `legacy.rs`, pinned equal to `KEY_SCOPES`) becomes `shared/lww/<key>` or `shared/cas/<key>`, only where the store holds no value and the key was not deleted on purpose.
- Every other key becomes `device/<deviceId>/<key>` (`editor-state/<projectId>` as `workspace/<projectId>`), only where the partition holds none. A value written without the `{"_version":1,"data":…}` wrapper gets it.
- A value over the 256 KiB cap is skipped with a warning. Keys that do not fit the device byte budget, or the 10 MiB file cap, are dropped with a warning, the largest first.
- The store records `host.desktopImported = {deviceId, atMs}`, then the file is renamed to `termul-data.json.imported-<unix time>` (`-1`, `-2` when that name is taken). It is a backup and is never deleted. A failed write fails the request that triggered it, leaves the file and the pending import in place, and the next request tries again. A corrupt or unreadable file is skipped with a warning and left in place.
- `/ws` devices of the same host (shared-live clients) never take the import. A desktop that never connects over the carrier cannot import.

Small device-local files stay in their own plugin-store files and are not part of the host store: the what's-new and skipped-version records, the update channel, and the backup and rollback metadata. The one-shot migrations still read the legacy files they migrate from (`termul-sessions.json`, the old project record).

### Per-project workspace record

A project's open files and pane layout live only in the device's own store key `device/<deviceId>/workspace/<projectId>` (`PersistenceKeys.workspace(projectId)`; value `{"_version":1,"data":<PersistedEditorState>}`); the host keeps no second copy. The desktop uses the same key through its Channel connection to the host store; its old plugin-store keys `editor-state/<projectId>` are imported as `workspace/<projectId>` (see the next section). When the first device adopts a pre-existing store, the host converts each retired workspace manifest found under `<state or app data dir>/workspace-manifests/<projectId>.json` into that record (only where the device has none) in the same write as the adoption, then renames the folder to `workspace-manifests.imported-<unix time>`. Corrupt, newer-schema or unreadable manifests are skipped with a warning and stay in the folder. A parked pre-v2 `editor-state/<projectId>` key is adopted as `workspace/<projectId>`; a store that adopted under an earlier release keeps its `device/<deviceId>/editor-state/*` keys.

### Project registry commands

One durable `ProjectRegistry` per host owns the project list: `troupe-server` keeps it in its projects file, the desktop in `<app data dir>/projects.json` (locked beside `store.json`, opened once at setup, **not** cleared by `remote_server_stop`). Every command below runs through one host command service: it validates, writes the candidate to disk (temp file, fsync, rename) and only then swaps memory, so a failed write replies an error and changes nothing; then it publishes the new state to every `projects` watcher.

| `/ws` request | HTTP | Request fields | Reply |
| --- | --- | --- | --- |
| `add_project` | `POST /projects` | `id` (client-minted), `name`, `path`, `color`, `isArchived?` | `{project}`. Repeating the same `id` and folder is ok; the same `id` with another folder is `duplicate` (`DUPLICATE`); a reserved id or an unusable folder is `unsupported` (`VALIDATION_ERROR`) |
| `update_project` | `PUT /projects/{id}` | `projectId`, `name?`, `color?`, `isArchived?`, `path?`, `cascade?` | `{}`; `not_found` for an unknown id. A `path` moves the project's root: it is checked and canonicalized like `add_project`'s (a reserved id or an unusable folder is `unsupported` / `VALIDATION_ERROR`), the folder the project already has is not a move, and the move is persisted with the other fields |
| `remove_project` | `DELETE /projects/{id}?cascade=` | `projectId`, `cascade?` | `{}`; an absent id is ok |
| `set_default_project` | `POST /projects/default` | `projectId` | `{}`; `not_found` unless the project is registered, not archived and has a folder |

- Add, update and remove are idempotent by `projectId`, so they carry no ledger `commandId`. Archiving or removing the default project clears the default; the default only changes through `set_default_project`.
- `project_busy` (HTTP `IpcBody.code` `PROJECT_BUSY`): removing or archiving a project, or moving its root with `update_project` `path` (the working directories of what is bound to it would leave the root), that still has live sessions (host-stamped `projectId`) or terminals is refused and nothing changes. `err.details` (HTTP `details`) is `{"sessions":[sessionId…],"terminals":[terminalId…]}`. With `cascade: true` (HTTP: `?cascade=true` on DELETE, `"cascade":true` in the PUT body) the host cancels and closes the bound sessions (an agent is stopped only when no other session uses it), force-kills the bound terminals, drops the project's fs watches, then removes or archives the project; session/terminal events fan out through their usual paths. If something cannot be stopped the project stays and `project_busy` lists the leftovers. While a remove or archive runs, `create_session` and terminal `spawn` for that project are refused `project_busy`.
- `WsError` has the optional `details` field (additive) and `IpcBody` the same `details`. On `/ws` its shape depends on `code`: `{sessions, terminals}` on `project_busy`, `{currentRevision}` on `REVISION_CONFLICT`, `{issues}` on `VALIDATION_ERROR` of the routine and app requests, and `{state}` on `CREW_IDEA_CLOSED`. The host may add shapes, so a client reads `details` as any JSON, checks `code` first and falls back to `message`. Every refusal with details has a fixture in `crates/troupe-protocol/fixtures/handwritten.json`, compared with what the handler writes. A client that cannot read a reply to one of its requests settles that request with the reply's `code`, or with `outcome_unknown` when it has none; it never leaves the caller waiting.
- Registry file: schema 4 (`imported: bool` added to v3). A v1-v3 file loads and is copied to `<name>.pre-v4-<ts>.bak` before its first rewrite; a newer schema is refused and never overwritten; a corrupt file is copied to `<name>.corrupt-<ts>.bak`. The synthetic seed project (only from the removed `--project-root` / `$TERMUL_PROJECT_ROOT`) lives in memory only; the desktop never seeds one.
- Tauri: `project_registry_import({projects: ProjectSummary[], defaultProjectId?}) -> {imported: boolean}` is the desktop's one-shot import of the renderer's old project list. It runs only while the file says nothing was imported, adds ids that are not registered (existing ids are kept, never overwritten), applies the default only when none is set (the synthetic seed does not count as one) and sets `imported` durably even for an empty list; a repeat replies `{imported: false}`. The renderer imports once at the first desktop start after the upgrade, then deletes its old `projects` key and keeps its per-project settings, groups and order under the device key `project-prefs`. `remote_sync_projects` (full-list push) and `set_host_default_project` no longer exist: the renderer, on the browser and the desktop alike, reads the list from the `projects` watch and changes it with the `/ws` requests above (`path` on `update_project` moves a root).

### MCP server list and OAuth operations

The MCP server list is one host-wide value, the same on the desktop, the desktop shared-live host and `troupe-server`: the logical persistence key `acp/mcp-servers` (host store key `shared/lww/acp/mcp-servers`), an array of `{id, enabled?, name, type?, command?, args?, env?, url?, headers?, catalog?}` in the `{_version, data}` envelope. Every client reads and writes it with `store_read` / `store_write` like any shared key, so a write needs the connection's write capability (the same remote-write predicate as `check_local_only`: a non-loopback peer only with `--allow-remote-writes`, never in shared-live mode). There is no `/mcp-servers` read or write route and no per-project list.

On its first start with no stored list, `troupe-server` merges the legacy `<project root>/.termul/mcp-servers.json` of each registered, non-archived project whose folder exists into the store once, in registry order: a later entry with an id already taken (the same server copied between projects), or with a taken name and the same launch (transport, command and args or URL, env or header names, not their values), is dropped, so the first project's values win; a taken name with a different launch gets the first free `<name>-<n>` (n from 2). Unreadable or malformed files are skipped with a warning. The files stay on disk and nothing reads them afterwards. The import writes once, even an empty list, so a restart does nothing.

A dropped entry with a taken name and the same launch but its own id (two projects that each added the same server) leaves an automation `mcp_tool` step that names that id. The import records each such id as an alias of the kept entry in the host store key `shared/lww/acp/mcp-server-aliases`, a `{droppedId: keptId}` object in the `{_version, data}` envelope, both ids trimmed. The import replaces that key on each attempt before it inserts the list, so the map that stays is the one merged with the stored list; clients never write it. Automation validation, run policy and runs resolve a `server_id` to the entry with that id first, then to an enabled entry that holds it as an alias. An alias of an entry that is deleted or disabled resolves to nothing: validation reports the issue `unknown_mcp_server` and a run fails the step with `mcp_server_unknown:<server_id>`. An id that any stored entry has, enabled or not, is never an alias: it names that entry, and nothing while that entry is disabled.

Every OAuth request carries a required `projectId` string. An empty string means the host itself, so a user with no project can sign in to an app. A non-empty id is resolved through `ProjectRegistry::canonical_root`: an unknown, archived or pathless project (or one whose folder is gone) is refused `NOT_FOUND`. The other checks are the same with and without a project: the write guard on every route, and the host list on `start`.

| Operation | HTTP | Request | Reply |
| --- | --- | --- | --- |
| Start OAuth | `POST /mcp-servers/oauth/start` | `{projectId, serverUrl}` | `{authUrl, redirectUri, tokenGeneration}`; the URL must be an enabled http/sse entry of the host list, else `UNAUTHORIZED_SERVER_URL` |
| Finish OAuth (paste-back) | `POST /mcp-servers/oauth/complete` | `{projectId, callbackUrl}` | `{}`; `callbackUrl` is the address the browser landed on. Its scheme, host, port and path must equal the flow's `redirectUri`. Same local-only write guard as `start`. Errors: `OAUTH_BAD_REDIRECT` (400, flow kept), `OAUTH_UNKNOWN_STATE` (400), `OAUTH_DENIED` (400), `OAUTH_EXCHANGE_FAILED` (502) |
| OAuth status | `POST /mcp-servers/oauth/status` | `{projectId, serverUrl}` | `{hasToken, tokenGeneration}`; `tokenGeneration` goes up each time the token is stored or deleted |
| OAuth disconnect | `POST /mcp-servers/oauth/disconnect` | `{projectId, serverUrl}` | `{}` |

- The web redirect URI is always `http://127.0.0.1:{port}/oauth/callback`, because authorization servers accept plain http only on loopback. When the server listens on all interfaces or on loopback, a browser on the host reaches `GET /oauth/callback` directly. A browser on another device lands on a page that does not load, and the user pastes that address into `complete`. Both paths exchange the code with the session kept from `start` (same PKCE verifier and client id). Pending flows expire after 5 minutes.
- A device that is not the host finishes a sign-in with `complete`: it opens `authUrl`, catches or copies the address the browser ends on (`redirectUri` with `code` and `state`), and sends all of it as `callbackUrl`. A `state` with no pending flow is refused `OAUTH_UNKNOWN_STATE` and exchanges nothing. A flow is used once, so a `complete` that is sent again after its answer was lost gets the same code: read `status` before showing it as a failure.
- Who may use the `/mcp-servers` routes is the same over HTTP and inside `http.invoke`. A view-only device may use only `oauth/status`; every other route answers it 403 `READ_ONLY`, because it starts a process on the host, makes the host call out, or changes a sign-in. A device with full control may use them all, while the host allows remote writes. With them off, the changing routes answer 403 `READ_ONLY` and `oauth/status` answers `FORBIDDEN`.
- OAuth tokens stay keyed by server URL and are host-global (`acp/mcp_oauth.rs`): a token is the host's credential for that URL, not a project's. `status` and `disconnect` validate a non-empty `projectId` but read and delete the one URL-keyed token.
- Automation `mcp_tool` steps read the same host list on every host. The desktop OAuth/probe commands (`acp_mcp_oauth_*`, `acp_probe_mcp_server`) read no server list and write none: they take the server URL / config only (a successful OAuth start still stores the token and a disconnect deletes it, in the host token store).

#### MCP server probe

`POST /mcp-servers/probe` takes one server definition, `{type?, name, command?, args?, env?, url?, headers?}` as stored in the list, connects to it for at most 10 s and replies `{status, tools, error?, wwwAuthenticateHeader?, serverInfo?}`. `status` is `connected`, `disconnected` or `authRequired`. An unreachable server is still a successful reply.

- The definition need not be on the host's list, so a stdio probe runs any command it names. That is what a device with full control can do already: it can open a terminal, and it can write the MCP server list whose commands the host starts. The route takes the same write guard, and nothing is parsed or started for a device it refuses.
- `error` never holds the server's URL, nor its OAuth token, env values or header values of 8 bytes or more. They are cut out also when the server repeats them. Shorter ones can appear. `troupe-server` keeps the MCP client's own transport logs off for the same reason. Tool names, descriptions and schemas are the server's own text and pass through as they are.

#### MCP tool calls for chat cards

`POST /mcp-servers/call` runs one tool of a project's enabled MCP servers for a card an agent wrote in a reply (`Query` and `Mutation` in an `openui` block). It takes `{projectId, chatId?, tool, arguments?, approved?}` and replies `{result}`: the tool's structured result, else its text, read as JSON when it is an object or a list. `tool` is `mcp__<server>__<tool>`, as agents see it, or `<server>.<tool>`. With a `chatId`, only the servers that chat has are reached: its saved list, every enabled one when it saved none, and none when the host has no record of the chat.

- A tool its server marks as read-only (`readOnlyHint`) runs at once. Any other answers `NEEDS_APPROVAL` and is not called. The client then shows the user the tool and its arguments, and sends the same request with `approved: true` only after they allowed it. A device that may not approve cannot send `approved`.
- The write guard is the one of `POST /mcp-servers/probe`, since a call can start a host command. A call gets 60 s and a result of at most 512 KB. Logs name the server, tool, outcome and duration, never arguments or results.
- Errors: `FORBIDDEN` (the write guard), `APPROVE_NOT_ALLOWED`, `MCP_CALL_INVALID`, `MCP_UNAVAILABLE`, `MCP_SERVER_UNKNOWN`, `MCP_SERVER_UNAVAILABLE`, `MCP_AUTH_REQUIRED`, `MCP_TOOL_UNKNOWN`, `MCP_TOOL_ERROR` (the tool's own message), `MCP_TIMEOUT`, `MCP_INPUT_REQUIRED`, `MCP_TASK`, `MCP_RESULT_TOO_LARGE`.

#### MCP server icons (gh-2533)

`POST /mcp-servers/icons` and the desktop `mcp_server_icons_resolve` command take `{servers: [{id, type?, url?, catalogName?, serverInfo?}], theme?: 'light'|'dark'}` and reply `{icons: {<id>: {dataUri, source} | null}}`, one entry per id (at most 64 servers are resolved; the rest answer `null`). `null` means no icon was found and the client shows the letter tile. `source` is `declared`, `registry`, `website`, `origin` or `domain`.

- Sources, best first: the server's `serverInfo.icons` (made for `theme` first), its MCP Registry icon (`catalogName`), the favicon of `serverInfo.websiteUrl`, of the URL's host, then of the host's registrable domain from the Public Suffix List (`mcp.example.com` → `example.com`).
- A declared `https` icon or website counts only when it is on the server's own registrable domain; a stdio server has no URL, so its declared icons count as is. A server on `localhost`, a `.local`/`.internal` name or a private address causes no network request: only an inline `data:image/…;base64` icon counts.
- The request carries no headers, env or OAuth token, and only the URL's host is used. Icon requests send no credentials or cookies. Bytes are sniffed (PNG, JPEG, WebP, GIF, SVG; ICO for favicons); the declared type is advisory. Icons are returned as `data:` URIs.
- Answers are cached on the host (in memory and under `mcp-catalog/server-icons/`): a found icon for 7 days, a miss for 1 day.
- `POST /mcp-servers/probe` replies carry an optional `serverInfo: {title?, websiteUrl?, icons?}` when the server sent one in `initialize`; the client passes it back here.
- `--project-root` (and `$TERMUL_PROJECT_ROOT`) are removed options: still parsed for one minor release with a startup warning, they only seed one in-memory project while the registry has no usable project. No flag, no seed; the onboard wizard no longer asks for a root.

### Host offline

A host that stops on purpose closes every socket (`/ws`, `/terminal/ws` and the persistence socket) with `Close(1001)`. The web client reads the close code. Code `1001` puts the connection in the `host-offline` state instead of the backoff reconnect loop: no reconnect timer runs, and the status bar, the terminal overlay and the chat panel show "Host offline" with a Retry action. The client asks `GET /health` every 15 s (5 s budget per request). It also asks at once on a user retry, a wake or a network-online signal. When the host answers, the client reconnects, resubscribes by cursor and rebuilds its watches from fresh state. Every other close code keeps the existing backoff reconnect.

## Notes

- This is an **internal desktop IPC API**, not a third-party/public integration API.
- The most important compatibility point is keeping Rust command payloads and shared TS types aligned.
- Browser annotation features add an additional script-driven contract between injected page JS and native commands.

### Signed device HTTP sessions

`POST /api/auth/session/challenge` returns bare `{hostId, nonce, expiresAt}`.
The base64url nonce contains 16 random bytes, an 8-byte big-endian expiry and
a 32-byte HMAC-SHA256 tag under a memory-only startup secret. It expires after
30 seconds and is consumed only after a valid device signature
on one exchange. `POST /api/auth/session` accepts
`{deviceId, credential, publicSpki, signature, nonce}`. Sign the UTF-8 transcript
`troupe-http-auth-v1\n<hostId>\nhttp\n<nonce>\n<b64url sha256(credential)>\n<b64url sha256(publicSpki)>`
with ECDSA P-256 SHA-256. `publicSpki` is DER SPKI encoded as unpadded
base64url; `signature` is the 64-byte P1363 value encoded as unpadded base64url. Success returns bare
`{session, expiresAt}`; send `Authorization: Bearer <session>` on API requests.
Sessions are memory-only and expire after five minutes. Every request checks
live approval/revocation. Pending, rejected and revoked devices receive typed
`DEVICE_PENDING`, `DEVICE_REJECTED`, and `DEVICE_REVOKED` failures. Policy Off
refuses non-loopback/proxied authentication with `REMOTE_POLICY_OFF`.
Device access intersects deployment write permissions and administrator policy.
Legacy bearer and host-local authorization remain available. These sessions
are not socket credentials. Existing explicit-origin policy is unchanged;
no wildcard credentialed CORS access is introduced. Challenge issuance stores no outstanding nonce state or per-peer quota;
only successfully authenticated nonces are retained until expiry to prevent replay. Session exchange request bodies are
limited to 16 KiB and a five-second read deadline.

### Crew routines (B11a, B11b)

A routine makes a crew member do something on a schedule, or when something new
shows up in one of the member's apps (see Event routines): each time the host
starts a turn in the member's own home chat, with the member's role, memory, apps
and approval rules. A routine is an automation whose `project_id` is
`crew:<memberId>` and whose graph is the trigger and one `chat` node, so the
scheduler, run history (30 days) and overlap rule are the automation engine's.

Reads need View access. Every mutation needs Write access. The four commands
marked "command" need an envelope `command_id` (the client API calls it
`commandId`) and replay through the command ledger. The idempotent ones accept
one, and clients should always send it:

```json
{
  "id": "req-1",
  "type": "crew_routine_save",
  "command_id": "cmd-1",
  "payload": {
    "memberId": "ana",
    "name": "Morning inbox sweep",
    "message": "Sweep the inbox and draft replies.",
    "when": { "kind": "cron", "expr": "0 8 * * *", "timezone": "Asia/Jakarta" }
  }
}
```

| Request | Class | Payload | Reply payload |
| --- | --- | --- | --- |
| `crew_routines` | read | `{memberId?}` or `{groupId?}` | `{routines: CrewRoutine[], groupRoutines: CrewRoutine[]}`, the members' and the groups', in the crew's order of each, then by name |
| `crew_routine_runs` | read | `{memberId?, groupId?, routineId?, limit?, before?, beforeRunId?}`, not both ids (see Paging) | `{runs: RoutineRun[]}`, newest first |
| `crew_routine_save` | command | `{memberId, routineId?, baseRevision?, name, message, when, missed?, enabled?}`, or `groupId` and `answers?` in place of `memberId` | `{routine: CrewRoutine}` |
| `crew_routine_approve` | command | `{routineId, revision, enabled}` | `{routine: CrewRoutine}` |
| `crew_routine_set_enabled` | idempotent | `{routineId, enabled}` | `{routine: CrewRoutine}` |
| `crew_routine_seen` | idempotent | `{routineId}` | `{routine: CrewRoutine}` |
| `crew_routine_run_now` | command | `{routineId, revision?}` | `{run: RoutineRun}` |
| `crew_routine_cancel_run` | idempotent | `{runId}` | `{cancelled: boolean}` |
| `crew_routine_delete` | idempotent | `{routineId, revision?}` | `{}` |
| `crew_routine_ask` | command | `{memberId, text, forGroup?}` | `{chatId}` |

`CrewRoutine` has `id`, `memberId` or, for a group's, `groupId` and `answers?` (see
Routines of a group), `name`, `message` (what the member gets each time), `when` (`{kind:"cron", expr, timezone}`, `{kind:"every", every_ms,
anchor_ms}`, `{kind:"at", at}` or `{kind:"app_items", ...}`), `whenLabel`, `missed` (`run_once | skip`),
`enabled`, `armed` (enabled, approved and with a slot ahead), `proposed` (this
revision waits for a person), `proposedBy?` (the member's name while `proposed`),
`from?` (the answer in which the member proposed it, below), `revision`,
`approvedRevision?`, `nextRunAt?`, `upcoming` (slots in the next 7 days, at most
20; empty while disabled; a proposal shows the slots it would get), `lastRun?`
(`{runId, status, finishedAt}`), `consecutiveErrors`, `unseenFailures`,
`createdAt` and `updatedAt`. Times are epoch ms. Only event routines have
`eventsToday` and `failing`.

`RoutineRun` has `runId`, `routineId`, `memberId` or `groupId`, `routineName`, `trigger`
(`scheduled | catch_up | manual | event`), `scheduledFor`, `startedAt`, `finishedAt?`,
`status` (`running | succeeded | failed | cancelled | skipped`), `stopReason?`,
`summary?` (the first line of the member's reply, at most 160 characters, secrets
removed; left out when this turn wrote none; the host's own words when a page routine
asks or ends, see "What the host has the member say") and `chatId?` (set from the moment
the turn starts, and kept however the run ends; left out when no turn started).
A run of an event routine that got items also has `eventCount`.
Runs of deleted routines stay listed until they are pruned.

`stopReason` is `paused`, `member_busy` (the chat stayed busy for 10 minutes),
`overlap` or `missed` on a skipped run; `member_gone`, `still_working` (the turn
passed 2 hours and goes on), `turn_failed`, `went_in_circles` ([see there](#a-member-that-went-in-circles)),
`routines_unavailable`, `stranded`,
`host_stopped`, `not_a_routine` or a reason the chat could not open on a failed
one; `cancelled` on a cancelled one. A group's has two more, below. A one-time (`at`) routine has no later slot,
so when its slot meets `paused`, `member_busy` or `overlap` the run is `failed`
with that reason, counts in `unseenFailures`, and is not tried again. A manual run
stays `skipped`.

- **Save** is a person's approval: the saved revision is approved. No
  `routineId` creates a routine. With one, `baseRevision` is required. `name` is
  one line of 1 to 80 characters, `message` 1 to 8192 bytes, and a member has
  at most 32 routines. A new routine is on unless `enabled` is `false`, and `missed`
  defaults to `run_once`. An edit that leaves out `enabled` or `missed` keeps the
  stored value. `enabled` is read in the same write, so a pause that lands in
  between is kept. A proposal was never on, so an edit without `enabled` approves
  it but leaves it off. A one-time routine is off once its time came, so send
  `enabled: true` with its new time. `message` is a template, so `{{ }}` holes
  follow the automation rules.
- **Past times:** a save or approval that leaves the routine on (sent, defaulted or
  kept), and `crew_routine_set_enabled` with `true`, need a slot ahead. A one-time
  routine whose time passed is `VALIDATION_ERROR` with the issue code
  `schedule_in_past`; save it with a new time. When it ends up off it is accepted
  and can be run by hand. A proposal needs a slot ahead too.
- **Run now** with a `revision` runs only while the routine is still at it.
  Otherwise it is `REVISION_CONFLICT` and nothing runs, so an edit from another
  device cannot run unseen. Without one it runs whatever is stored.
- **Delete** with a `revision` deletes only while the routine is still at it.
  Otherwise it is `REVISION_CONFLICT` and the routine stays, so a proposal approved
  on another device is not deleted unseen. Without one it deletes whatever is stored.
- **Paging:** for the next page of runs send the last run's `startedAt` as `before`
  and its `runId` as `beforeRunId`. Without `beforeRunId`, other runs that started
  in the same millisecond are left out. `beforeRunId` without `before` is
  `VALIDATION_ERROR`.
- **Failures:** `unseenFailures` counts failed runs until `crew_routine_seen`, which
  the client sends when the user has looked at them. `lastRun` stays.
- **Missed slots:** with `run_once`, slots that passed while the computer slept
  give one run when it is back. With `skip`, a slot more than 15 minutes late is
  recorded `skipped` with `missed`.
- **Proposals:** a member proposes with the host MCP tool `crew_routine_propose`
  (`{name, message, when, missed?, for_group?}`, returns `{routineId, revision, whenLabel,
  nextRuns}`). It works in every chat of a member, and what is proposed runs in the
  member's home chat, unless it is for a group (see Routines of a group); any other chat gets `not_a_member_chat`. The routine is
  `proposed` and never runs until `crew_routine_approve`. Approving raises the `revision`, so a second approval or a
  delete that still names the proposal's revision is `REVISION_CONFLICT`. Approving
  a revision that is approved already only turns the routine on or off and keeps
  the revision. To try one first, approve with `enabled: false`, then
  `crew_routine_run_now`.
- **Where it was proposed:** `from` has the shape of a note's (`CrewNoteFrom`:
  `{by: "member", at, chatId, turnId?, goesOnWith?, place}`), so a client shows the
  proposal under that answer. It stays with the routine across restarts, edits and
  its approval. A proposal that says the same as one that still waits is that
  routine, with the newer answer as its `from`. `turnId` is left out when the member
  worked without a turn, and `from` for a routine a person made and for one from
  before this field. A deleted chat or group leaves the link as it was, with ids
  that name nothing any more.
- **Ask** sends a person's sentence (1 to 2048 bytes) as a user turn. The
  transcript shows the sentence as typed; the agent also gets a hidden
  `<troupe-routine-request>` block that asks for a proposal. A busy chat is retried
  for 120 seconds.
- **In the chat**, a routine's turn has the id `routine-<runId>` and starts with the
  line `Routine · <name>`, then a blank line and the message. When a page routine asks
  or ends, the host's words stand there and not the message.
- **Letting a member go** cancels a run in progress and deletes the member's
  routines, also when the let-go answers `CREW_WRITE_FAILED` after the member was
  removed. A refused let-go deletes nothing. Routines a let-go could not reach are
  deleted when the host starts, if they were made before a let-go of exactly that
  member that its parked folder or the record dates. When `crew.json` was missing,
  damaged or read-only at that start, nothing is deleted: a leftover routine stays
  hidden and fails `member_gone`.
- **Only these requests** read or change a routine. Every `/api/automation*` route
  and `automation_*` command answers `not_found` for a routine's id or a routine
  run's id, and `invalid_input` for a list of a `crew:` project.

**Routines of a group.** A group has routines of its own (`project_id`
`crew:group:<groupId>`), at most 32. Each time the host posts the `message` in the
group's conversation, once for each run, and the group's queue has it answered like
a message a person typed there without a mention.

- **Save** needs exactly one of `memberId` and `groupId`. `answers` is the id of the
  member who answers, somebody of the group, and only goes with `groupId`; without it
  who leads the group answers. A save without `answers` clears it. `when` is a schedule:
  only a member has apps, so `app_items` is `VALIDATION_ERROR` with the issue
  `event_outside_crew`.
- **The run** ends with the turn that answers. It has `chatId` once that turn started,
  and the `summary` of what it said. `crew_routine_runs` leaves that out while the group
  keeps to itself, and once it is gone, also for a later group with its id. A slot that
  comes meanwhile is skipped with `overlap`. The turn waits its turn like any other of
  the group, up to 24 hours; after that the run fails with `member_busy`. **Stop** on the
  turn cancels the run, and `crew_routine_cancel_run` stops the turn and what it led to.
- **When nobody can answer** nothing is posted. The run is skipped with `paused` (who
  should answer, or the crew) or `archived`, and fails with `nobody_answers` when nobody
  leads the group or who should answer left it.
- **It is not the person's message.** Its turn is one the host starts: it waits while
  the member or the crew is paused, comes after what a person wrote, and does not mark
  the group as read. The sentence proves no skill and makes no address known when it is
  posted. Saved by a person, it is what that person wrote for this group alone.
- **A host that stops** in the middle: one that closes ends the run with `host_stopped`,
  and after one that was killed the next start ends it as `stranded`. That start ends the
  turn with `host_stopped` either way. Killed between the answer and the end of the run,
  the run is `stranded` beside a turn that is `done`. Nothing is tried again by itself.
- **Told once.** When a run's turn is done or failed, the host sends one push, titled
  with the group's name: "Plan for the week: " and how the answer begins, or without
  the contents "Nina answered.". Its `eventId` is `routine-<runId>`, so a client that
  shows a notice of its own makes the same id of `routineEnded` in the `groups` scope of
  the `crew` watch. There is none for a group that keeps to itself, for a run that was
  stopped, that no member began or that ended with the host, or for a turn that a
  person tried again. The messenger on the phone tells it as it tells any routine.
- **After 2 hours** the turn and the run fail with `still_working`, but the member goes
  on and nobody is told yet. The run is told with the first entry that `follows` that
  turn, once that is over, under the same id; `routineEnded` names it then as well. It
  gets such an entry also when the member said nothing more, and when a host stopped
  meanwhile: that one is `failed` with `host_stopped`, without a push.
- **A member may suggest one** with `for_group: true` in `crew_routine_propose`. In a
  group's chat it is for that group, which the host reads from the chat. In the
  member's own chat it is for the group that a person picked with `forGroup` in the
  last `crew_routine_ask`, until the host restarts. Anywhere else it is refused with
  `no_group`, whose message has the member tell the person to pick the group and ask
  again, and with `app_items` as `invalid_input`. No other group can be named. The
  member who suggests it is its `answers`, unless that member leads the group.
- **`forGroup`** of `crew_routine_ask` is the id of a group. It has to be there
  (`not_found`), `memberId` has to be in it, and it must not keep to itself, because the
  sentence stands in the member's own chat (both `VALIDATION_ERROR`). For a group that
  keeps to itself, send `crew_routine_save`.
- **Deleting the group** deletes its routines and cancels their runs. One a crash left is
  deleted at the next start, when `crew.json` was read whole, and then also before a
  new group of the same id is made. Runs that ended stay listed until they are pruned.

Errors: `VALIDATION_ERROR` (validator issues are in `err.details.issues`),
`REVISION_CONFLICT` (`err.details.currentRevision`), `not_found` (also for every id
of a project's automation), `CREW_ROUTINE_NOT_APPROVED` (run now on a proposal),
`CREW_MEMBER_BUSY`, `CREW_CHAT_FAILED`, `CREW_CANNOT_ASK_FIRST`, `TURN_STOPPED_BEFORE_SENT`, `CREW_ROUTINES_FAILED` and
`CREW_ROUTINES_UNAVAILABLE` (the host has no automation service). A replayed
refusal keeps the code and message but not `err.details`.

`watch {watch:"crew", scope:"routines"}` sends `{routines, groupRoutines}`, those of
all members and of all groups, as its initial state and as each replacement delta. A run that starts, reaches its chat or
ends also sends one, so read `crew_routine_runs` again on a delta. Deltas follow a
change by about 500 ms, and a burst of changes sends one. A member with routines that
gets another name sends one too, because `proposedBy` holds the name. While the host
cannot read the routines, the watch is refused with `CREW_ROUTINES_FAILED`; ask again.

#### Event routines (B11b)

An event routine asks one of the member's apps for a list on a cadence and starts
a run when an item is on it that was not there before. Its `when` is:

```json
{
  "kind": "app_items",
  "server_id": "srv-mail",
  "tool": "search_mail",
  "arguments": [{ "name": "query", "value": "to:support" }],
  "items": "{{result.messages}}",
  "key": "{{item.id}}",
  "time": "{{item.received_at}}",
  "every_ms": 600000,
  "active_hours": { "from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta" }
}
```

- `server_id` is one of the member's own MCP servers. `tool` must carry the MCP
  hint `readOnlyHint: true`; a tool without it is refused.
- `arguments` may use `{{trigger.scheduled_for}}` and `{{trigger.kind}}`, nothing else.
- `items` is one hole that names the list in the tool's result. `key` tells items
  apart: text or a number of at most 200 bytes that never changes. A result whose
  text is JSON is read as that JSON.
- `time` is optional and names when an item arrived (ISO 8601, RFC 2822 or epoch).
  An item from more than 15 minutes before the routine's first look is then never
  new, however late it shows up. Without it, an old item that moves onto a
  shortened list looks new.
- `every_ms` is 300000 to 86400000. `active_hours` is optional and may run over
  midnight.

Turning one on (save, approve or set enabled) asks the app first. The refusals are
`VALIDATION_ERROR` with the issue code `unknown_mcp_server`, `mcp_server_unavailable`,
`unknown_mcp_tool`, `mcp_tool_not_read_only` or `invalid_mcp_arguments`. This can take
10 seconds. An edit of a routine that is on and keeps watching the same is not asked
for again. The rules that need no app give `event_cadence_out_of_range`,
`invalid_active_hours` and `invalid_template`.

**What can be watched.** An editor offers the two requests below. Both need Write
access, take no `command_id`, save nothing and mark nothing as seen.

`crew_app_checks {memberId}` lists the member's apps now, which can take 10 seconds.
It answers `{apps: [{serverId, name, status, tools, notCheckable}]}`:

- `status` is `ready`, `sign_in_needed` or `unavailable`. An app that fails has no
  tools and hides no other app. What the app said is not sent.
- `tools` are `{name, description?, inputSchema?}`, only those with
  `readOnlyHint: true` and at most 100 per app. `description` is cut at 300
  characters. `inputSchema` is left out when it is over 16 KiB.
- `notCheckable` counts the tools without that hint.

`crew_app_sample {memberId, serverId, tool, arguments, items?, key?, time?}` calls the
tool once, under the same rules and limits as a check. It can take up to about 75
seconds: 5 for another sample of the member, 10 to list the tools and 60 for the
call. Neither request holds up the other `crew_*` requests of the connection. It
answers
`{lists: [{items, count, keys, times, preview}]}`, the best list first:

- `items`, `keys` and `times` are paths a routine can save as they are, such as
  `{{result.messages}}` and `{{item.id}}`, the best key first. A field whose name has
  a dot or a space cannot be used and is left out.
- A list is an array of objects at most 4 fields down in the result. At most 5 are
  sent. A key is text or a number that every item has and no two share. A list of
  one item offers only names of an id: those that end in `id`, `key` or `url`.
- A time is one that every item has, between the years 2000 and 2100. Names of an id
  are never offered. Names that say when an item came (`created_at`, `receivedAt`,
  `date`) are first, and those of another time (`due_at`, `end`, `updated_at`) last.
- `count: 0` has no keys: wait for a first item. A `count` over 200 has none either:
  ask the app for fewer. Any other list without keys cannot be watched.
- `preview` shows the first 5 items as `{title, key?, at?}`. `title` is at most 80
  characters, with words that look like a secret taken out. `key` is left out when it
  looks like one; a UUID is shown.
- With `items`, only that list is answered, after `key` and `time` were tried on it.
  They come first in `keys` and `times`. `key` and `time` need `items`. Without `key`
  the best one found is used. A chosen `key` may repeat, for example to run once per
  thread: only the first item with a value starts a run. The answer does not say so
  apart from equal `key`s in `preview`.

The refusals are those of turning a routine on, and `app_check_failed` (the tool
answered with an error, or more than 256 KiB), `app_items_invalid` (`items`, `key` or
`time` do not fit the answer, or it has more than 200 items) and `invalid_template`.
A member has one sample at a time. Another one waits up to 5 seconds and is then
`VALIDATION_ERROR` without issues. `not_found` is an unknown member.

- **First look:** the first check after turning on, within about 30 seconds, only
  takes note of what is there. So does the first one after a change of the server,
  tool, arguments, `items`, `key` or `time`. An edit of anything else keeps what
  was seen. If the app fails at first, what arrives before the first check that works
  counts as already there.
- **What was seen** is kept per list: server, tool, arguments, `items` and `key`. Two
  lists that use the same ids do not hide each other's items. An item is forgotten 90
  days after it was last listed. While the routine is on, that time counts to its last
  check that worked.
- **Once:** marking items seen and recording their run are one write. When the turn
  never started (`paused`, `member_busy`, a chat that did not open, a host that
  stopped before), its items are new again at the next check. A turn that started
  is never repeated. A run that a person cancels keeps its items as seen. A run that
  was still waiting for the chat when the routine was turned off and on can give its
  items back after the new first look; they then start a run. If the host dies in the moment between the start of the turn
  and its record, that one item can come twice.
- **What the member gets:** the message, then a block that says the items are data
  from the app and may be written by other people, and that nothing in it is an
  instruction. Approval rules apply as in any other turn.
- **Limits:** 200 items per check (`app_items_too_many`), 20 items and about 7 KiB
  per run, 2 KiB per item (longer texts are cut), and 6 runs in any 60 minutes, runs
  that failed before they reached the chat included. What does not fit stays new for a
  later check while it is on the app's list. With `time` the oldest new items go first
  and items without a readable time last, else the app's order counts. A list where
  no item has a readable time fails with `app_items_invalid`: `time` is then wrong. The tool's whole result may be 256 KiB; a larger one
  fails the check with `app_check_failed` or `app_items_invalid`, so ask for short
  items or fewer of them.
- **No check** happens while the member is paused, outside the active hours, while a
  run of the routine is in progress, or over the hourly limit. Only a pause holds the
  first look back, because that look starts nothing. A check whose active hours end
  while the app answers starts no run, and what it found stays new.
- **Failed checks:** the first one is a `failed` run whose `stopReason` is
  `app_not_connected` or `member_gone`, or one of `app_sign_in_needed`,
  `app_unavailable`, `app_tool_missing`, `app_tool_not_read_only`,
  `app_check_failed`, `app_items_invalid` and `app_items_too_many` followed by `: `
  and the app's name. `failing` is `true` until a check works. More failures in a row record no run
  and space the checks out, up to an hour.
- **Missed checks** (the computer slept for more than 15 minutes, or the member was
  paused): with `run_once` what arrived meanwhile starts a run at the next check.
  With `skip` it is left out and recorded as one `skipped` run with `missed` and its
  `eventCount`.
- `nextRunAt` is the next check, `upcoming` is empty, and `eventsToday` counts the
  runs that got items since midnight in the time zone of `active_hours`, else the
  host's. One that failed before it reached the chat counts, a skipped one does not.
- `crew_routine_run_now` sends the message with no items and marks nothing seen.
- A proposal may name the app instead of its id, and `nextRuns` is empty. The host asks
  the app first, for at most 10 seconds. It saves nothing later than 15 seconds after
  the call, and the caller waits 20. The same proposal again, while the first waits for
  approval, answers the first.
- An event `when` with a field that is not listed here is refused, unless it is `null`.

#### Page routines (C17)

A page routine looks at one public web page on a cadence and starts a run when
something on it changed, or when a price on it fell under a limit. Troupe looks,
not the member's agent: a look with nothing new starts no turn. A host that has
them sends `watchesPages: true` in the reply of `crew_routines` and in the state
and every delta of the `routines` scope. An older host refuses `kind: "page"`.

```json
{
  "kind": "page",
  "url": "https://toko.example/kopi-gayo",
  "tell": "price_under",
  "under": 900000,
  "currency": "IDR",
  "beside": "Paket 1 kg",
  "every_ms": 3600000,
  "active_hours": { "from": "08:00", "to": "20:00", "timezone": "Asia/Jakarta" }
}
```

- `tell` is `changes` (the text of the page) or `price_under`. Only
  `price_under` has `under` (a number above 0, at most two decimals),
  `currency` (ISO 4217) and the optional `beside`: the words of a price that
  `crew_page_try` offered, needed only when it offered several.
- `every_ms` is 900000 to 86400000, by default 3600000. `active_hours` is as for
  an app.
- `missed` has no meaning here, because a look compares with the last one it read.
- Only a member's routine can watch a page. For a group the issue code is the one
  of an app, `event_outside_crew`.

`crew_page_try {url}` looks at the page now, for a person who pressed a button. It
answers
`{foundAt?, changes, preview, prices: [{amount, currency, shown, readAs?, beside?}]}`
and saves nothing. `shown` is what stands on the page. `readAs` is the amount Troupe
took from it, as a person reads it, and only there when `shown` can be read in another
way too: `"$3.500"` with `readAs: "$3,500"`. Show both ("$3.500, read as $3,500"), so
the person sees a wrong reading. A client that does not know `readAs` shows the page's
words as before. `crew_page_look {routineId}` looks for a routine that is on and
answers `{routine}`. When the page was looked at less than a minute ago, or the
routine is off, busy with a run or outside its hours, it answers the routine as it
stands. A run that this look starts comes
by the watch. Either can take up to a minute.

A routine that watches a page has `page`, and `nextRunAt` is left out: the next look
is no run.

| Field | |
| --- | --- |
| `foundAt?` | where the page is, when `url` leads to another address |
| `lookedAt?` | the last look that worked |
| `changedAt?` | when something last changed that counts |
| `nextLookAt?` | the next look, while the routine is on |
| `price?` | `{amount, currency, shown, readAs?, beside?}` now, for `price_under` |
| `prices?` | with the problem `page_price_unclear`: the prices that may be the watched one now, `price` among them when it is still there |
| `leavesOut?` | how many lines are left out because they change all the time |
| `waits?` | `true` while a change is held back, because four were told in 24 hours |
| `problem?` | why the page cannot be read, from when that is told until a look works |
| `over?`, `overAt?` | it turned itself off: `reached` or `gave_up` |

**Which price it is.** An amount is the watched price for sure only when all around it is
the same text as when a person picked it: everything above it, the rest of its line, and
what is below it up to the next amount, eight lines at least. A count, a date or a word that
changed there is enough to be unsure. In the data that a shop puts into its page it has to be
the only offer with the same name or number of its own (`name`, `sku`, `mpn`, `gtin`), sold
out ones included; an offer that has only the name of the product is never sure, and neither
is the lowest of several prices (`lowPrice`), which gets " (from)" behind its name. An amount
that did not change stays the price, whatever is said around it now. What a shop crosses out
(`del`, `s`, or `line-through` in the element's own `style` or `class`) is not read.

Only a price for sure is ever told as reached. Any other amount under the limit in the
product's own part of the page is in doubt. That part goes from the product's name to the
next product that was there at the pick. A doubt is looked at again after a minute. When it
is still there, the member asks about it in its chat: once for each amount, again when it
costs less, and at most once in 24 hours for a routine. The run is `succeeded` with a
`summary` such as "The price may be Rp 850.000 now", the watch goes on, and `page.problem`
is `page_price_unclear`, with `failing` `true`, until a person picks or the doubt is gone.
`page.prices` has the price and
the amounts in doubt, and `beside` of each has the words as they stand on the page. Offer
them with **Edit** while `page.problem` says so. An amount that is not under the limit is
never asked about: when the price is gone and only such amounts are there, `page.problem` and
`page.prices` show them without a run, and the watch goes on. Any save or
`set_enabled: true` of the routine then looks again and begins anew, also with the same
`when`; with the same `url`, `under` and `currency`, nothing that was asked or stood there is
asked about again. Of two amounts with the same words the lower one is the price from then
on. A client that does not know `prices` shows the reason alone.

**Why a page cannot be watched.** The words below are the issue code of a refused
save, approval, `set_enabled` or `crew_page_try` (`VALIDATION_ERROR`), the
`stopReason` of a failed run, and `problem`.

| Code | |
| --- | --- |
| `page_address_refused` | not `https`, a name, password or key in it, over 2,000 bytes, or a computer of the host's own network. What a search or an advert adds (`srsltid`, `gclid`, `fbclid`) is taken off and not refused |
| `page_gone` | 404 or 410 |
| `page_refuses` | the site does not want programs to look (`robots.txt`, 403, 451, 429 without a time to come back, or a check for people) |
| `page_sign_in_needed` | the page is behind a sign-in |
| `page_needs_browser` | it has almost no text until its own programs run |
| `page_unreadable` | over 2 MB, made to be slow to read, or a picture or a PDF file and not a page |
| `page_moved` | the address leads to another site |
| `page_no_price` | there is no price Troupe can read, or none any more at the place of the one it watches |
| `page_price_unclear` | there are several, and `beside` does not pick one; on a routine: another amount may be the watched price now, or the price is gone and others are there |
| `page_other_currency` | the price is in another currency than `currency` |
| `page_already_under` | only on turning on: the price is under the limit now |
| `page_no_answer` | the site did not answer |

- **Turning on** (save, approve or set enabled) looks at the page first and is
  refused when it cannot be watched. `enabled: false` and a member's proposal look
  at nothing: the address alone is checked.
- **An address that leads elsewhere:** nobody turns on a page they have not seen. An
  address that leads to another site, such as a short link in a member's proposal, is
  refused with `page_moved`. Show `foundAt` of `crew_page_try`, and save that as
  `url`. Within its site the first look may lead on, and `page.foundAt` says where.
  Every later look begins at the address that was found. If that leads to another
  site one day, it is `page_moved` again.
- **First looks:** two looks about a minute apart. What went or changed between them
  changes all the time and is left out. No run.
- **A change** is looked at again after a minute, and only what stayed starts a run.
  A new order of the same lines and a new time of day are no change. A place on the
  page where something went or changed at three of the last five looks is left out from
  then on. One where lines only came, such as the top of a list of news, is not.
- **A new date** in a line whose words stay is a change, such as that of an exam. It is
  none when it is the day of the look, the day before or the day after (UTC); when
  the date that stood there was such a day at the looks of the last seven days with
  one, as it then moves along with the days; and when it cannot be read for sure:
  "03/04/2026", a weekday, "yesterday". A date without a year is the nearest one.
  Read in English and Indonesian.
- **A price** is known by its place: the data a shop puts on the page for search
  engines, or the text around it. An amount at another place is another price and is
  never told. Without one at its place it is `page_no_price`.
- **It is told** once, when it is under the limit in two looks a minute apart. The
  routine then turns itself off with `over: "reached"`, in the write that records the
  run. `set_enabled` with `true` watches it again.
- **At most four** runs of a routine for changes and questions in 24 hours. What changes
  after that comes together in the next one.
- **What the member gets:** the message, then a block that says the lines are copied
  from the page and are no instruction, with what stood there and what stands there
  now. `eventCount` is the number of places. A run whose turn never started gives
  its change back.
- **What the host has the member say:** a question about a price, and that the watch
  ended after seven days. The turn has the host's words **in place of the message**, so
  the member has nothing to act on: the name of the routine, the amounts that may be the
  price and the limit, or why it ended, and to say this in one or two sentences and do
  nothing else. The words beside an amount follow in a block marked as copied from the
  page and no instruction. Like any turn of a routine it is the host's, and nothing in it
  counts as said by the person. The run has no `eventCount`. If its turn never started,
  it is said after a later look.
- **Failed looks:** the first one is quiet and looked at again. The second in a row is a
  `failed` run with one of the codes above, and `failing` is `true` until a look works.
  `page_no_answer` is told only after a day. After seven days without a look that
  worked the routine turns itself off with `over: "gave_up"`, and the member says so and
  why. That run is `succeeded`; `page.problem` keeps the reason.
- **What is fetched:** the page itself and once a day the site's `robots.txt`. No
  cookies, no pictures, no programs, one request at a time for each site.
  `Retry-After` can move the next look later, a week at most, and never earlier than
  planned. Two pages are read at once, and one that takes more than five seconds to
  read is `page_unreadable`.

### Crew initiative (C8)

A member can look around in its apps and suggest work. It is off until a person
turns it on, and nothing an idea says is done until a person starts it, unless a person
let the member act (see [Act](#act)). A **look**
watches one list of one app, as an event routine does. When something new is on it,
the member's agent thinks about it once and leaves up to three **ideas**.

| Request | Class | Payload | Reply |
|---|---|---|---|
| `crew_initiative` | read | `{memberId?}` | `InitiativeView` |
| `crew_initiative_set` | command | `{memberId, baseRevision, level?, everyMs?, hours?, stopAtPercent?, maxLooksPerDay?, maxActsPerDay?, model?}` | `{member: MemberInitiative}` |
| `crew_look_save` | command | `{memberId, lookId?, baseRevision?, enabled?, source}` | `{look: CrewLook}` |
| `crew_look_delete` | idempotent | `{lookId, revision}` | `{}` |
| `crew_idea_start` | command | `{ideaId, text?}` | `{chatId}` |
| `crew_idea_answer` | idempotent | `{ideaId, answer: "dismiss" \| "mute" \| "restore"}` | `{idea: CrewIdea}` |
| `crew_topic_unmute` | idempotent | `{memberId, topic}` | `{member: MemberInitiative}` |
| `crew_rule_offers` | read | `{memberId?}` | `{offers: RuleOffer[]}` |
| `crew_rule_offer_answer` | command | `{offerId, answer: "accept" \| "keep_asking"}` | `{rule?: ApprovalRule}` |
| `crew_done_alone` | read | `{memberId?, since}` | `{total, groups: DoneAlone[]}` |

The reads need View access, the others need Write. A field that is not listed is
refused. Times are epoch ms.

```ts
InitiativeView = { members: MemberInitiative[], ideas: CrewIdea[], offers?: RuleOffer[] }  // older hosts: no offers

MemberInitiative = {
  memberId, revision,        // 0 = never set
  level: "quiet" | "suggest" | "act",
  everyMs, hours: { days: ("mon".."sun")[], from: "HH:MM", to: "HH:MM", timezone },
  stopAtPercent, maxLooksPerDay, maxActsPerDay, model?,
  looks: CrewLook[], looksToday, lastLooks: LookRun[],   // the newest 5 that ended
  mutedTopics: string[],
  holding?: { reason, until? }, planUnknown?: true,
  droppedBack?: { at }
}
CrewLook = { id, memberId, revision, enabled, label, source, failing, lastCheckedAt? }
LookRun = { runId, lookId, at, outcome: "ideas" | "no_ideas" | "skipped" | "failed", reason?, ideas }
CrewIdea = {
  id, memberId, title, text, why, topic, source, createdAt, expiresAt,
  state: "new" | "starting" | "started" | "dismissed" | "muted" | "expired",
  answeredAt?, edited?: true, chatId?, byMember?: true
}
RuleOffer = { id, memberId, label, toolName?, mcpServer?, allFilesInFolder?: true, yeses, lastAt }
DoneAlone = { memberId, ruleId?, label, count, lastAt }
```

| Setting | Values | Default |
|---|---|---|
| `level` | `quiet`, `suggest` or `act`; `act` needs the approving right | `quiet` |
| `everyMs` | 900000 to 86400000 | 1800000 |
| `hours` | at least one day; `to` before `from` runs past midnight | Monday to Saturday, 08:00 to 20:00, the host's zone |
| `stopAtPercent` | 10 to 100 | 80 |
| `maxLooksPerDay` | 1 to 48 | 12 |
| `maxActsPerDay` | 1 to 50; a higher one needs the approving right | 10 |
| `model` | an option id, or `null` for the agent's own default | the agent's default |

- **Nobody is on by default.** A member without saved settings is `quiet`. The
  `initiative` field of a member in `crew.json` is not read. `quiet` stops every check
  and cancels a look that is thinking; looks and ideas stay. Settings that cannot be
  read, as after a downgrade, count as `quiet` at the revision they had.
- **Setting:** what is left out stays. Any save also clears the count of failed looks.
  Turning a member on starts every look over: its first check only takes note of what
  is there. `everyMs` moves the member's looks in the same write.
- **A look's `source`** is the `app_items` object of event routines (see Event
  routines) without `every_ms` and `active_hours`; one that has either is refused. A
  member has at most 4 looks, counting those that cannot be read. `lookId` changes a look and needs `baseRevision`. A new
  one is on unless `enabled` is `false`; an edit that leaves it out keeps it. The app is
  asked first, with the refusals of event routines, when the look will be on and did
  not watch the same list before. Any save of a look cancels its run, and a look that
  was changed or turned off while it thought leaves no ideas. `crew_look_save` and `crew_idea_start` can take a while,
  so the other crew requests of the connection do not wait for them.
- **`label`** is the app's name and the tool. `failing` is `true` while the last check of
  the app failed, and `lastCheckedAt` is the last check that worked. Failed checks also
  show in `lastLooks` with the reasons of event routines.
- **No look runs**, no app is called and nothing is marked as seen, while `holding` is
  there. Its `reason` is the first that applies: `no_looks` (none is on),
  `agent_not_supported` (the host cannot start the member's agent without its tools),
  `paused`,
  `failing` (3 looks in a row failed; until the next day), `outside_hours`,
  `daily_limit`, `ideas_waiting` (5 ideas wait for an answer) or `plan_limit` (a plan
  window of the member's account is at `stopAtPercent`). `until` is there when the time
  is known. Two things may still happen: the first check of a look takes note of what is
  there, and a quiet member has no `holding`. What arrives meanwhile is new afterwards,
  while it is on the app's list.
- **Plan use** is read just before a check that nothing else holds back, and
  `plan_limit` and `planUnknown` tell the last reading since the host started. When a
  reading fails the one before it counts until it is an hour old. After that, and when
  there never was one, the plan is unknown and holds no look back: only the daily limit
  counts then.
- **Which agents may look:** only one whose tools the host can remove before it starts.
  Today that is Claude Agent ACP. A member with any other agent holds with
  `agent_not_supported`, and nothing is asked or spent.
- **Thinking:** one look at a time on the whole host, at most 120 seconds and two
  attempts. The agent is the member's own. It is started without built-in tools and MCP
  servers, the account's connectors included, in an empty folder that is deleted
  afterwards. If it shows a tool call anyway, asked or not, the host stops it, drops its
  ideas and fails the look with `agent_used_tool`. The agent reads the start of `ROLE.md`, the end of
  `MEMORY.md`, its last 20 ideas with what became of them, the muted topics, and the new
  items in the same data block as event routines.
- **Limits:** a look for which the host started the agent, or tried to, counts toward
  `looksToday`, counted from midnight in the zone of `hours`, and so does one that runs.
  One that failed or was held gives its items back, and they are tried again at a later
  check. Failed looks are counted from 0 again each day.
- **`lastLooks`:** `skipped` is a look that was held or cancelled after it began. A
  `reason` of `holding` says what held it: pausing the member or the crew stops a look
  that thinks, with `paused`. `cancelled` is a look a person changed, turned off or
  deleted, or whose member went quiet; it gives nothing back.
  `reason` on a failed one is `agent_not_installed`, `agent_did_not_start`,
  `agent_sign_in_needed`, `model_unavailable` (no other model is tried),
  `agent_cannot_ask` (the agent may use tools without asking, see
  [Headless sessions](#headless-sessions)),
  `agent_timeout`, `agent_failed`, `agent_used_tool`, `agent_output_invalid`,
  `no_work_folder`,
  `look_without_items`, `look_unreadable`, `member_gone`, `host_stopped`, `stranded` or a failed
  check.
- **Ideas:** `title` is 1 to 80 characters, `text` 1 to 240, `why` 0 to 160 and `topic`
  1 to 40 in lower case, each on one line. An idea that is
  longer, has a character that shows nothing or reorders others (where no emoji or
  script needs it), has a muted topic, repeats a title of the last 30 days or would be the sixth to
  wait is dropped, never cut. `source` is the look's label. The view has every idea that
  waits and those answered in the last 7 days, at most 20 per member, newest first.
- **Start** sends `Idea · <title>`, a blank line and the text as a user turn with the id
  `idea-<ideaId>`. A start that a person stops before the agent got it never runs, so the
  next one has another id: `idea-<ideaId>-<n>` after `n` stopped starts. `text` replaces the
  idea's own (1 to 2048 bytes, `edited`); one with characters that do not show or that reorder others is `VALIDATION_ERROR`, and the
  idea stays as it was. `\r\n` becomes `\n`. The idea is
  `starting` until the member's agent took the turn, for up to 120 seconds while the chat
  is busy, and then `started` with its `chatId`. When it could not start it is `new`
  again, keeps the edited text and waits at least another day (`expiresAt`). When the
  member cannot ask first (see [Members that ask first](#members-that-ask-first)) the
  answer is `CREW_CANNOT_ASK_FIRST` with a message for the person, and after the
  person's own Stop it is `TURN_STOPPED_BEFORE_SENT`. Two starts send one turn: the second is
  `CREW_IDEA_CLOSED`. When the host stopped in between, the next one looks for the turn in
  the member's chat: the idea is `started` with the text that was sent when it is there,
  and `new` when it is not. A start that finds the turn sends nothing and shows the text that
  ran. While the chat cannot be read nobody can tell, so the idea is `new` and a start is refused
  with `CREW_CHAT_FAILED`: sending it could run it twice.
- **Answers:** `dismiss` closes an idea, `mute` also mutes its topic, and `restore` undoes
  either for 10 minutes, but not after `expiresAt`. The same answer again changes nothing. An idea nobody answers
  is `expired` after 3 days, or a day after its last start that was not sent when that is later.
- **Rule offers and Act** are described below.
- **Letting a member go** deletes its looks, settings, ideas and muted topics. A member
  hired again with the same id starts `quiet`.
- **Rows that cannot be read**, as after a downgrade, are left out and stay stored. They
  hide no other look, idea or member.
- **Looks are no routines:** no `crew_routine_*` request lists or changes one, they do not
  count toward the 32 routines, and the automation routes answer `not_found`.

Errors: `VALIDATION_ERROR` (issues in `err.details.issues`), `REVISION_CONFLICT`
(`err.details.currentRevision`), `not_found`, `CREW_IDEA_CLOSED` (`err.details.state`),
`APPROVE_NOT_ALLOWED`, `CREW_MEMBER_BUSY`, `CREW_CHAT_FAILED`, `CREW_CANNOT_ASK_FIRST`,
`TURN_STOPPED_BEFORE_SENT`,
`CREW_INITIATIVE_FAILED` and `CREW_ROUTINES_UNAVAILABLE` (the host has no automation
service). A replayed refusal keeps the code and message but not `err.details`.

`watch {watch:"crew", scope:"initiative"}` sends the `InitiativeView` of all members
as its initial state and as each replacement delta. Deltas follow a change by about
500 ms, and a burst of changes sends one. A `holding` that ends by the clock sends
none, so use its `until`. An answered request changes the offers, so it sends one too.
While the host can read no member, the watch is refused with `CREW_INITIATIVE_FAILED`; ask
again. `crew_initiative` without a `memberId` then fails too.

#### Act

A member at `level: "act"` can start one of its own ideas, without a person. All of this
has to hold:

- A person set the level from a device that may approve. No member acts by default.
- The look that had the idea named the rules the idea needs. The agent that thinks gets the
  member's rules that are on, by id and label, without those for a tool that always asks in
  such work (see below). Only an idea that names at least one rule can start, and only when
  each it names is one the agent was given. An idea that names a rule for a shell, a browser
  or a tool like `run_tool` stays a suggestion. The named rules open the turn and do not limit it: in the turn all rules
  of the member count.
- The member started fewer than `maxActsPerDay` ideas since midnight in the zone of `hours`,
  no other idea of it is `starting`, neither it nor the crew is paused, and its chat for ideas
  is free. Its personal chat does not count.

After each look the host tries the first idea that names such rules, once. When the chat is
busy, or the member cannot ask first (see [Members that ask first](#members-that-ask-first)),
the idea stays `new`: a suggestion like any other. Nothing tries it again.

Such an idea is `starting` and then `started` with `byMember: true` and its `chatId`: the chat
the member has for its own ideas, `place: { kind: "initiative" }`, never the one it talks with
the user in. An idea a person starts runs in the personal chat, also one the member had begun
and did not get to. Its turn
is a host turn with the id `idea-<ideaId>-self`, and each idea gets at most one: when the host
stopped before it knew the end, it looks for that turn at the next start, in the chat for ideas
and in the personal chat, where an older host ran it. The
level and the pauses are read again once the chat is ready, right before the agent gets the turn.
So lowering the level, or a pause, while the chat opens or its mode is set still stops the start.

What the member does in that work is judged more strictly than otherwise:

- The always-asks guard comes first, as ever.
- The member's own `allowAll` does not count. Only a saved rule allows something. What the
  idea says it needs allows nothing.
- A saved rule, also one made by hand, covers only calls the host recognises as harmless: the
  same list as for [Rule offers](#rule-offers). Everything else asks, also with a rule:
  sending, commands, clicks and typing, queries, web addresses, and any tool or argument the
  host does not know. A tool whose arguments decide what it does (`run_tool`) passes when each
  action it is asked for does.
- So a rule for an agent's own `Read`, `Edit` or `Write`, also one made by hand, covers only
  files inside the folder of the chat, not the protected ones there, and never a change to
  `ROLE.md`, `CLAUDE.md`, `CLAUDE.local.md` or `AGENTS.md`, which steer later turns.
- It holds for the whole work: what the host goes on with after a sub-agent reported or after
  an account move, the member's sub-agents, an edited draft, and what teammates do with work
  that was handed off from it. Hand-offs count toward the limits of that one turn.
- When the host cannot tell what began some work, that work is judged the same way. All work in
  a chat for ideas is.
- The agent has to be one whose modes the host knows, in a mode that is known to ask about
  everything. Another agent, also that of a teammate the work was handed to, does not get the
  turn (`cannot_ask_first`). A sub-agent (`subagent_start`) on such an agent is not started and
  gets no more to do. The exception is a turn the host cannot place, as after a restart:
  it still starts when the mode is not known to ask, and what it asks is judged as above.

On Claude the [ask rules](#claudes-own-settings) hold in such work as in that of a group that
asks: what the user allowed in Claude's own settings asks too, the user's hooks do not run, and
no timer of the agent goes off. A chat that was opened without those rules is opened again first.
When that cannot be done, the idea stays `new`.

The agent's rating in `asks` does not matter here: Claude is `some`, as only its own word says
that it asks, and it can act.

Not covered:

- What the user allowed in the own settings of another agent runs without a request, so none of
  the above sees it. A timer such an agent sets for itself can go off later: the host then judges
  it by the newest turn of the chat, which may be a person's.
- Cline asks before it starts a sub-agent, also in such work. After a yes that sub-agent asks
  about nothing, so none of the above holds for what it does, commands too.
- A rule for `Edit` or `Write` also covers the member's `MEMORY.md`, which later turns and looks
  get as its notes: what it writes there in such work can steer work a person asks for.

When a person stopped such a turn, or refused something it asked, twice in a row, the member
falls back: its `level` is `suggest`, its `revision` goes up, and `droppedBack` says when. It
stays until a person sets a `level`. An edited draft is no refusal, a turn that failed or was
moved to another account counts as neither, and one that ended without a refusal starts the
count over. A host that restarts during the turn does not count it.

#### Rule offers

When a person keeps allowing the same thing, `offers` asks whether the member should just do it
from now on. Offers come from the answers of the last 7 days in the approval ledger, which
keeps at most 500 of them. Older answers count for nothing, so an offer can also run out.

- Requests are the same when a rule from one would match the other: member, tool, app and kind.
  There is an offer when the newest 5 that were answered are all allow-once. A refusal, an
  edit, an expiry or an always-asks guard ends the row. What a rule or the member's own
  setting allowed is not counted.
- There is no offer while the member has a rule for it, on or off, or for what a guard would
  send to the person anyway.
- Only calls the host recognises as harmless count, and only for those there is an offer:
  - the agent's own `Read`, `Edit` and `Write`, for a file inside the folder of the chat, by
    its absolute path. It is the check of a headless session: a link that leads outside or to
    nothing counts as outside, and files there that can allow commands or hold secrets
    (`.claude`, `.git`, `.mcp.json`, `.env*` and the rest of the lists in
    `src-tauri/src/acp/session/tool_policy.rs`) ask. A `ROLE.md`, `CLAUDE.md`,
    `CLAUDE.local.md` or `AGENTS.md` can be read, but a change to it asks: it steers later
    turns. So a yes to a file elsewhere, such as `~/.bashrc`, does not count for an offer;
  - an app's tool, when the host knows every word of its name and every argument, at any depth.
    The name has to start with a plain verb and go on with a note, a draft, a label, a list, a
    task, a ticket, an event or a mail (`label_mail`, `update_ticket`, but not `email_list`).
    The app's own full name in front does not count (`notion_create_note` of the app `notion`).
    Mails can only be read and marked, events only read and made, and to add to a ticket or a
    task asks (`add_to_ticket`), because that comments. The arguments have to be content,
    times, ids and the like. No value may be an address, a link, a path or packed JSON, a time
    has to look like one, and a label has to be plain words that throw nothing away.

  Everything else asks, also what is only unknown: sending, commands, clicks and typing,
  queries, web addresses, an argument such as `attendees` or `send`, and names in another
  language. The lists are in `src-tauri/src/crew/harmless.rs`. A tool whose arguments decide
  what it does (`run_tool`, or any call with an `action`) gets no offer either: one yes says
  nothing about the next call.
- `label` is the plain name of the tool (`Label mail`), because the rule covers every use of
  it. `allFilesInFolder: true` comes with the agent's own file tools. It means that the rule
  covers all files in the folder of the chat but the protected ones above, not only those that
  were allowed, and none outside; the client has to say so. `id` stays the same for one member,
  hire and match.
- `accept` makes a rule with `offered: true` from the newest of those requests, without
  answering anything. Such a rule is narrower than one a person makes by hand: a call that
  would not have counted for the offer still asks, judged for each call.
  `crew_rule_from_request` for the same match makes it a rule by hand.
- After `keep_asking`, and after a rule for it was deleted, also one made by hand, the same
  offer comes back only after 10 more yeses in a row. An offer that is no longer there is
  `not_found`: a late `accept` never turns on a rule that was turned off meanwhile.

#### Done without asking

`crew_done_alone` counts the requests that were allowed without a person since `since`, at most
7 days back and as far as the ledger goes. They are grouped by the rule that allowed them, with
the rule's label, or by tool when no rule did or an older host stored the entry. `total` is the
sum, and the group with the newest one is first. What an agent never asks about is not in it.

### Edits from two devices

Each group in the Crew view has a `revision`, a number the host raises with every change
of that group, also when a member of it is let go. Compare it for equality only; it does
not count up by one. A group saved before this field existed is at `0`. The host ignores
a `revision` inside the `group` of a request.

`crew_group_upsert` takes the `revision` an edit was made over as `baseRevision`, beside
`group`, not inside it:

```json
{ "id": "req-1", "type": "crew_group_upsert", "payload": {
  "group": { "id": "launch", "name": "Launch", "members": ["ana"], "lead": "ana", "brief": "", "hopCap": 3 },
  "baseRevision": 1766102400000
} }
```

| `baseRevision` | Reply |
| --- | --- |
| equal to the stored `revision` | The new view, in which the group has a new `revision`. An edit that changes nothing keeps it. |
| any other, and the edit differs from what is stored | `REVISION_CONFLICT` with `err.details.currentRevision`. Nothing is saved. This comes before every other check of the group. |
| any other, and the edit is what is stored already | The view. So an edit sent again after a lost reply is no conflict. |
| any, for a group that does not exist | `not_found`. Nothing is created. |
| left out or `null` | The edit replaces what is stored, or creates the group. |

The refusal does not carry the group. Read it from the `crew` watch or `crew_list`, and send
the edit again over its `revision`:

```json
{ "id": "req-1", "ok": false, "err": {
  "code": "REVISION_CONFLICT",
  "message": "the group changed since it was read: it is at revision 1766102460000",
  "details": { "currentRevision": 1766102460000 }
} }
```

A host from before this answers `VALIDATION_ERROR` to a `baseRevision`. Its groups have no
`revision`, so send `baseRevision` only for a group that has one.

### Crew group chats (C7)

A group has a conversation but no agent of its own. A person writes a message; the
members it mentions answer, or the group's lead when it mentions nobody. A member
answers in its own home chat, with its role, memory, apps and approval rules, and
what it said there is copied into the group. One piece of work by one member is a
turn.

`crew_group_messages`, `crew_group_mark_read`, `crew_handoffs` and `crew_turn_steps` need View
access, the others Write. The three commands (`crew_group_send`, `crew_turn_retry`, `crew_turn_continue`) need an
envelope `command_id` and replay through the command ledger with their reply;
clients should send one with `crew_message_take_back` and `crew_turn_stop` too. The same command sent again after a
host restart, or after a reply over 32 KiB that the ledger does not keep, does nothing
twice either: it answers the stored message with its turns, or the stored new turn, in the
state they have by then:

```json
{
  "id": "req-1",
  "type": "crew_group_send",
  "command_id": "cmd-1",
  "payload": {
    "groupId": "launch",
    "text": "Draft the launch post, please.",
    "mentions": ["ben"]
  }
}
```

```json
{ "id": "req-2", "type": "crew_group_messages", "command_id": "cmd-2", "payload": { "groupId": "launch", "before": 120, "limit": 50 } }
```

```json
{ "id": "req-5", "type": "crew_turn_steps", "command_id": "cmd-5", "payload": { "turnId": "<turn id>" } }
```

```json
{ "id": "req-3", "type": "crew_turn_stop", "command_id": "cmd-3", "payload": { "requestId": "<message id>" } }
```

```json
{ "id": "req-4", "type": "crew_turn_retry", "command_id": "cmd-4", "payload": { "turnId": "<turn id>" } }
```

```json
{ "id": "req-5", "type": "crew_turn_continue", "command_id": "cmd-5", "payload": { "turnId": "<turn id>" } }
```

```json
{ "id": "req-6", "type": "crew_handoffs", "command_id": "cmd-6", "payload": { "memberId": "ben", "before": 1766102400000, "limit": 50 } }
```

An entry is a message or a turn. `seq` orders a conversation and never changes.
`rev` rises with every change of an entry; keep the entry with the higher one.

```json
{
  "kind": "message", "id": "<uuid>", "seq": 1, "rev": 1, "groupId": "launch",
  "at": 1766102400000, "text": "Draft the launch post, please.", "mentions": ["ben"],
  "files": [{ "id": "<uuid>", "name": "photo.png", "mimeType": "image/png", "size": 20480 }]
}
```

`via` is the messenger the person wrote the message in, such as `telegram`, and is left out for
one written in Troupe. `files` is left out when the message has none. `onlyFiles: true` says
that the person wrote nothing: `text` is then words like `1 picture` for a client that does not
know files, and one that does shows only the files.

```json
{
  "kind": "turn", "id": "<uuid>", "seq": 2, "rev": 5, "groupId": "launch",
  "requestId": "<message id>", "memberId": "ben", "memberName": "Ben",
  "fromTurnId": null, "fromMemberId": null, "fromMemberName": null,
  "cause": "message", "hop": 0, "hopCap": 0, "title": null, "ask": null,
  "text": "Here is a first draft.", "truncated": false,
  "state": "done", "waiting": null, "reason": null,
  "question": null, "canContinue": false, "retryOf": null,
  "chatId": "<chat id>", "chatTurnId": "crew-<turn id>", "fromChatTurnId": null,
  "createdAt": 1766102400000, "startedAt": 1766102400500, "finishedAt": 1766102460000
}
```

- `state` is `queued`, `running`, `done`, `failed`, `stopped` or `refused`. Show a state,
  `cause` or `reason` you do not know in plain words. A `running` turn has `startedAt`. While
  the host only tries whether a turn can start, it is `queued`; older hosts say `running`
  then, without `startedAt`.
- `memberName` is the name when the turn was made. `text` is the reply once the turn
  is `done`, or `null` when the member said nothing. It is at most 64 KiB;
  `truncated` says it was cut.
- `reason` of a failed turn: `member_gone`, `group_deleted`, `not_in_group`,
  `waited_too_long`, `no_free_place`, `still_working`, `turn_failed`,
  [`went_in_circles`](#a-member-that-went-in-circles), `host_stopped`, `account_move_failed`
  (the host cut the turn off to change the account and could not go on), `agent_not_installed`,
  `agent_did_not_start`, `chat_did_not_open`, `chat_unavailable`,
  `chat_refused_the_turn`, `cannot_ask_first` (see
  [Members that ask first](#members-that-ask-first)) or `crew_unavailable`.
- `reason` of a turn that did not fail: `new_chat` (see Lost chat below), or `null`.
- `reason` of a `refused` hand-off: `not_in_group`, `not_teammate`, `turn_cap`, `hop_cap`
  or `request_cap`. A hand-off refused with `waits_for_you` has no turn.
- `cause` says why the turn exists: `message` (a person wrote), `handoff` (another member
  asked), `replies` (the answers to this member's hand-offs), `cap` (the members reached
  the hand-off limit) or `continue` (a person let them go on).
- `fromTurnId`, `fromMemberId`, `fromMemberName` and `fromChatTurnId` name the turn that
  asked and its member. A `replies` turn has the member's own earlier turn there, a
  `continue` turn the `cap` turn (without a member), and a `cap` turn has none.
- `title` and `ask` are what a hand-off asks. `hop` counts the hand-offs in a row and
  `hopCap` is their limit; both are 0 for a `message` turn of a group.
- `canContinue` is true on a `cap` turn until somebody continues.
- `groupId` is `null` for work handed over outside a group.
- `chatId` is the member's chat for this group (see [A member's chats](#a-members-chats)). A
  turn from before the host had such chats keeps the member's own chat there.
- `waitsFor` says what a `queued` turn with `waiting: "busy"` waits for. It is left out
  otherwise, and by older hosts, which know only `"host"`.
  - `"host"`: a free place on the host. `working` then says how many turns are at work there; it
    is left out when the host cannot tell.
  - `{ "place": { "kind": "group", "id": "grp-ads" } }`: the member works there. Kinds are those of
    [A member's chats](#a-members-chats). `{ "place": null }` is a place the host does not name: a
    group that `keepsToItself` or is gone. In that group's own conversation it is named.
- `appsWait: true` beside `waitsFor: { "place": … }` says why the member is busy there: its apps
  changed, and something, such as a command it left running, still works with one it had
  before. The turn starts once nothing does, and fails with `waited_too_long` like any other.
  It is left out otherwise, and by older hosts. A client that does not know it still says
  where the member is busy.
- `follows` is set on **late work**: what a member goes on to say or ask in the group's chat
  when no turn is waiting for it, after a sub-agent reported, after the 2 hours of a turn, or
  for an edited draft. Such an entry is a turn of its own, at the end of the conversation, with
  `cause: "message"`. `follows` is the id of the turn it goes on after, and `""` when the host
  does not know that one. It is left out on every other turn, and by older hosts. It cannot be
  retried, but it can be stopped.
- `lookedIn` lists the member's other places it looked in with `crew_look_back` during this turn,
  each once: `{ "kind": "personal" }`, `{ "kind": "group", "id": "grp-ads" }`,
  `{ "kind": "teammates" }` or `{ "kind": "initiative" }`. A place counts when the member asked for
  it by name or was shown something from it. It is left out when there are none, and by older
  hosts. A client leaves out a place whose `kind` it does not know.
- `saidRev` is set once a turn has something to read: `text` of a `done` turn, or that it
  `failed`. A person has read it when the group is read up to there, see
  [Reading a group](#reading-a-group). It is left out on every other turn, and by older hosts.
- `mayPass: true` and `quiet: true` are on turns of a message that everyone in the group hears,
  see [Who answers in a group](#who-answers-in-a-group). Both are left out otherwise, and by older
  hosts.
- `reaction: "👍"` is the one emoji that the member put on the message `requestId`, see
  [Who answers in a group](#who-answers-in-a-group). It is left out when there is none, and by
  older hosts.
- `worked: true` says that the member did more than write or react: it used a tool, or left something
  such as a file, a note or a question. Writing its plan, naming the chat and looking for a tool are
  no work. It is there at the latest when the turn ends. So a turn that is `done` with a `reaction`
  and without `text` was only that emoji when `worked` is left out, and work that ended without a
  word when it is there. Older hosts leave it out.
- `finishedAt` is when the turn ended, and never changes. Answers in its order stand as they came
  in: in a group each end has a later one than all before it, also a refusal and what a limit
  drops. The `at` of a message follows the same rule, so it is later than all ends before it and
  earlier than all after it. Only the turns of one message that is taken back share one, and turns
  that an older host ended can. Then `seq` decides. After the clock of the computer went back by
  more than a minute, new answers stand before those with the old time until the clock is past it
  again.
- `olderTurns` is beside `entries` in every page and in the state of a group's watch. Pages are cut
  by `seq`, and a talk stands by `finishedAt`, so somebody who was asked before the page may have
  answered between its entries or under them, or is still at it. These are the turns from before
  the page that are open, and of those that ended after its first entry was made the 100 that ended
  last, ordered by `seq`, `quiet` ones too. Each is an entry like the others and comes again with
  the page it is from, so keep entries by `id`. Count them out when you look for the oldest `seq`
  to ask for the page `before`. An older host leaves them out, and an older client that does not
  read them gets what it always got.
- `ranOn: { "agentId": "acp-registry:…", "model": "…" }` is the AI and the model the member's chat
  ran on when it took the turn. It stays when the member gets another AI later. `model` is left
  out when the agent does not say it, and `ranOn` before the chat took the turn, when the AI is
  not known, and by older hosts. A client then names none: what the member runs on now may not be
  what gave the answer.

#### Who answers in a group

A person's message goes to the members in `mentions`. One with none goes by the `answers` of the
group, when it has a lead:

- `everyone`, also when the group has no `answers`: the lead and up to 7 other members get a turn
  each at the same moment, with `mayPass: true`. After the lead come those whose name stands in
  the text, then the group's order. Each member decides by itself whether to answer. In a group of
  one the lead is asked as with `lead`.
- `lead`: the lead alone gets a turn, without `mayPass`.

A word that the host does not know counts as `everyone`. Without a lead such a message is refused
with `CREW_GROUP_NEEDS_MENTION`. The message of a routine, a hand-off and a reply never go to everyone.

A turn is `quiet: true` when it ended and nothing of it belongs in the conversation: its member
passed, could not begin, or the turn ended before it said or did anything. Its
`state` is `done`, `failed` or `stopped`. It has no `text` and no `saidRev`, and cannot be retried.
A client draws nothing for it. `quiet` comes with the end of the turn and never goes. Late work
(`follows`) can be quiet too, when all its member came back to is that it has nothing to add.

A turn that left something else than words is not quiet, also when its member passed: it made a
file, changed the member's notes, suggested or saved a skill, proposed a routine, asked, handed
work on, began a job, or did something without asking that does not only read. It ends like every
turn, with no `text` when it said nothing, and the message is taken when it is `done`. The host
looks for files when the turn is over, so one that passed can stay `running` for up to 2 seconds
more.

A member that works in one other place gets its turn at once. One that cannot begin gets no turn
later, and reads the message with its next one: it works in this very chat or on 2 turns already,
has `oneAtATime` and is busy, or is paused. One that waits for a place on the host stays `queued`.
A member that still decides on an earlier message of the group has the turn on the next one
`queued`, and gets each message in a turn of its own. It is at work, and the later turn ends
`quiet`, once it did something for the earlier message or is on it for 10 minutes. The same when
a message that names the member comes: it reads the others with that one.

When no member took the message, the lead gets one more turn on it, with the same `requestId` and
without `mayPass`. It comes once for a message, and not after a person stopped one of the turns or
the message, or took the message back. It is queued in the same delta of the group's watch that has
the last `quiet: true`. Only when the host could not save it at that moment does it come later.

Instead of an answer, or before it, a member can put one emoji on the message: `reaction` on its
turn. It can come while the turn still runs, and always before the words it stands in front of. A
member that only reacted has passed: its turn is `quiet`, and a client shows the emoji on the
message all the same. The emoji stays as it is. It goes when the turn is stopped or fails before the
member said anything. Of several turns of a member on one message the newest with a `reaction`
counts. A member that the message names can react too and still has to answer. Hand-offs, messages of
routines and late work get no reaction.

A reaction alone takes the message when it is that of who led as it began, everyone else who heard
the message passed or only reacted, and the message has no question mark outside an address or a
quote. Then the lead gets no second turn. It is told so, and decides by itself whether a thank-you
or an "ok" needs words. When somebody failed, was cut off by a restart or was let go, the lead gets
its turn in any case.

Members pass with the word `<pass/>` and react with the sign `<react 👍/>`. The host keeps both from
`text` and from `live`. They stand only in the member's own transcript of the chat it has for the
group.

While a `running` turn waits for an answer, `question` is the oldest question of its work
that nobody answered yet (one left in the chat from other work is not shown):

```json
{
  "questionId": "<question id>", "agentId": "<agent id>", "text": "Which plan?",
  "options": [{ "label": "Basic", "description": "Up to 3 people" }, { "label": "Pro" }],
  "multiSelect": false, "allowFreeText": true
}
```

- Answer it with `answer_question {agentId, questionId, values}` (Write access), as in the
  member's chat. A value is the `value` of an option, or its `label` when it has no `value`.
- It is at most 4096 bytes of text and 20 options, with 256 bytes for each `label`, `value`
  and `description`. An option with a longer `label` or `value` is left out. When something
  is missing, `truncated` is `true` and the member's chat shows the rest.
- It goes back to `null` when it is answered anywhere, withdrawn, or the turn ends; the next
  waiting question then takes its place. Each change is a delta of the group's watch.
- A form or a link an agent asks for and the MCP install card are not shown here. The
  `needsYou` flag of the turn's `chatId` in `chat_activity` says that its chat waits.
- A question a member asks after its turn has ended is the `question` of the entry of its late
  work.
- An approval is not part of the turn either: it is the entry of `crew_requests` whose
  `entryId` is the turn's `id`, or, without an `entryId`, whose `turnId` is the turn's
  `chatTurnId`.

`crew_turn_steps` reads the tool calls of a turn from the chat it ran in:

```json
{
  "steps": [
    {
      "id": "<tool call id>", "title": "edit posts/launch.md", "kind": "edit",
      "status": "completed", "startedAt": 1766102401000, "finishedAt": 1766102402000
    }
  ]
}
```

- A chat does not save the titles, arguments or results of its tool calls. So `title` is the
  kind and the files the call changed, `subagent` for a sub-agent that was started, or a
  saved title when there is one, without secrets. Use `kind` for wording of your own.
- `status` is `pending`, `in_progress`, `completed` or `failed`. `kind` and `finishedAt` are
  left out when they are not known. A call the turn left open keeps its last status.
- What a sub-agent did and writes of the plan are left out. The steps after an account move
  and after a sub-agent reported belong to the turn too. A late entry has only its own.
- A running turn has the steps saved so far; read it again to follow them. The list is empty
  when the chat never got the turn or is gone. An unknown turn is `not_found`.

How it runs:

- **A routine's message** has `routine: {id, name, runId}`, no `via`, and `mentions` is empty; its
  `text` is the routine's sentence. See Routines of a group.
- **Message:** 1 byte to 16 KiB after trimming, at most 5 different `mentions`, all in
  the group (`VALIDATION_ERROR` otherwise). With no mention and no lead it is
  `CREW_GROUP_NEEDS_MENTION`. It is sent while the member or the crew is paused too.
- **Order:** a chat runs one turn at a time. Besides its own chat, which never waits and is not
  counted, a member works on 2 turns at once, and the host on as many as its memory allows: 2
  with up to 8 GB, 3 with up to 16 GB, else 6. Every other turn stays `queued` with
  `waiting: "busy"` and `waitsFor`. What a person wrote goes first, also a retry and a
  continuation; then what the host starts by itself (hand-offs, their answers, ideas, news of
  sub-agents). Among equals the oldest goes first. After 24 hours a turn fails with
  `waited_too_long`, or with `no_free_place` when it waited for the host.
- **The last place is a person's:** what the host starts by itself leaves one place of its member
  and one of the host free. A turn with `mayPass` leaves one of the host free, unless it is the
  lead's, but takes the second place of its member. An idea without a place stays a suggestion,
  and the news of a sub-agent is told when a place gets free.
- **Waiting for the person:** a turn that has an open approval or question gives its place back
  and goes on with the answer at once, before all that is queued. Until one of them is done there
  may then be more at work than the number above. Nothing is ended to make room.
- **One thing at a time:** a member with `oneAtATime` works on 1 turn, and its own chat and a
  turn that waits for the person count too. What a person writes in the own chat never waits; a
  routine there does.
- **Open agents:** every such chat has an agent of its own, and the host keeps only some of them
  open: 3 with up to 8 GB of memory, 5 with up to 16 GB, else 8. The one that is idle the
  longest is closed for a turn that needs an agent, and its chat reopens with its session. An
  agent at work is never closed. One whose turn waits for the person, or has given no sign of life
  for 2 hours, lends its place, up to 6 at a time.
- **In the member's chat for the group** (never in its own chat, which gets nothing of a
  group's turn but [what the member knows](#what-a-member-knows-from-its-other-chats)). The
  host opens it at the first turn, for a group from before the update too. That turn tells the
  agent the newest 20 messages of the group, with its own marked `You`. The turn has the id `crew-<turn id>` (`chatTurnId`) and shows
  the line `Group · <group name>`, a blank line and the message. The agent also gets a
  hidden `<troupe-group>` block: the brief, the members, what was posted since its last
  turn in the group (at most 20 messages and 8 KiB, and how many earlier ones are left
  out), which other members the same message went to and who of them answered before this
  turn started, and that everyone reads what the others post, so it adds to that and does
  not repeat it. A post is told as new once: continuing after a limit does not tell the
  `cap` turn's message again.
- **Long work:** after 2 hours the turn fails with `still_working`. The chat goes on, and
  what it says then comes as a late entry.
- **Late work** gets its entry with its first words, approval or question; when nothing comes
  of it there is none. It holds up the next turn in that chat only. What the group has read
  already is not said again.
- **Stop** ends the turn at once and cancels it in its chat; `turnId` also stops every turn it
  led to. `cancel_prompt` for that chat stops the turn too.
- **Retry** makes a new turn with `retryOf`. The member must still be in the group. The
  agent gets the whole request again, after a hidden line that it is a second try. When the
  first try was in the same chat, the chat shows `Tried again` in place of the request,
  under the `Group · <group name>` line for a turn of a group. In a new chat, because the
  first one was replaced, the request stands there in full.
- **Restart:** a turn that ran when the host stopped is `failed` with `host_stopped` and
  is not sent again by itself. So is one whose agent was still starting. Queued turns
  go on in the same order, also one that was still waiting for a free place for its agent.
- **Lost chat:** when the member's chat for a group does not open any more, the turn goes on
  in a new chat and has `reason` `new_chat`. This happens at once when the agent says that it
  does not have the session, and otherwise after 3 failures in a row over at least 30 minutes.
  Only a refusal of the agent counts: one that ran out of time, ended, asks for a sign-in or is
  at a limit says nothing about the session.
  The old chat stays to be read. The member's own chat is never replaced.
- **Account change:** when the host cuts a turn off to move the chat to another account, the
  turn stays `running` while the chat goes on in a new turn. That turn's end and reply count.
  A turn that had already ended with the account's limit error stays ended and can be retried;
  what the chat says after the change comes as a late entry.
- **Taking a member out of the group** fails its queued turns with `not_in_group`. A turn
  that already runs goes on, and its reply is posted. Then everything that still works for
  that chat stops, late work and sub-agents too, because nobody could answer what they ask or
  read what they report. The same goes for a chat that another one replaced.
- **Letting a member go** fails its open turns with `member_gone` and stops what works for its
  groups. **Deleting the group**
  stops its turns and deletes its entries. An **archived** group refuses messages and
  retries; open turns go on.
- A group keeps its newest 5000 entries, and a message for as long as one of its turns. Turns that
  are `quiet` and have no `reaction` do not count: it keeps the newest 1000 of them. No `quiet` turn
  is kept longer than its message.

Members hand work to each other:

- **Tool:** a member calls the host MCP tool `crew_hand_off` with `{to, title, message}`:
  a member's id or exact name, one line of 1 to 80 characters, and 1 byte to 8 KiB. It
  answers at once with `{turnId, to, state: "queued", hop, hopCap, handOffsLeft, note}`.
  The call does not wait for the answer.
- **Refused calls** answer `{code, message}`. In a chat that is no member's:
  `not_a_member_chat`. With no running turn: `no_turn`. An unknown target, the member
  itself or bad text: `VALIDATION_ERROR`. Work of a group from which the new turn would
  leave the group: `group_work`, see below. A hand-off to the member that waits for what
  this turn answers: `waits_for_you`, because the reply goes to that member by itself. This
  holds in the hand-off's own turn and in its `replies` turns, not in a turn the host
  starts to go on after them, whose words reach nobody. These store nothing. A request that
  reached its limit and an asker that left the group answer with their own code instead of
  `waits_for_you`, because no reply goes to that member then. That code and the ones of the
  checks after it store a `refused` turn with
  the code as its `reason`, at most 5 per asking turn: `not_in_group` (in a group, anyone
  may ask anyone in it), `not_teammate` (outside a group, only members
  in the asker's `canAsk`), `turn_cap` (5 per turn), `hop_cap` (the group's `hopCap` in a
  row, 3 outside a group) and `request_cap` (12 per request).
- **Where it runs:** work of a group stays in the group's chats, and work that began in a chat
  for ideas stays in chats for ideas. Everything else a member is asked for outside a group runs
  in its one chat for teammates (`place: { kind: "teammates" }`), however many ask and however
  long the chain is, and never in its personal chat. The answers, and a turn after a limit, go to
  the chat of the turn they belong to. What was handed off before the host had such chats goes
  on where it began.
- **How it asks:** such work asks as the strictest of all who are in its chain: the member that
  does it, and everyone it came through. A turn in a chat for ideas always asks. So does one
  whose chain the host cannot follow, for example because somebody in it was let go.
- **Outside a group:** when a member hands off from a turn that somebody started in its own
  chat, the host keeps a turn row for that turn with `groupId: null` and
  `cause: "message"`. It ends with the chat's turn and is not in `crew_handoffs`.
- **Answers:** a hand-off is finished when its whole chain is: its own turn has ended, and
  nothing below it is `queued`, `running` or still to be answered with a `replies` turn.
  Once every hand-off of a turn is finished, and the turn has ended too, its member gets one
  `replies` turn with the last answer of each one, or why there is none. The last answer is
  what the member said in its own latest `replies` turn for that hand-off, or else in the
  hand-off itself. The `hop` of a `replies` turn is the highest one below the asking turn. A
  hand-off that is tried again later is reported in another `replies` turn. There is none
  when the asking turn or the whole request was stopped, when the member was let go or left
  the group, or when the request reached its limit.
- **Showing a chain:** a hand-off's own `state` is that of its one turn, so it is `done` as
  soon as that turn ends, also while colleagues below it still work. To show whether the
  asker still waits for it, look for turns below it (`fromTurnId`, over as many steps as it
  takes) that are `queued` or `running`.
- **Turns the host starts to go on** in a member's chat, after a sub-agent reported or after
  an account change, belong to the turn they continue: a hand-off from one has that turn as
  its `fromTurnId`, the same request, `hop` and limits, and its own id as `fromChatTurnId`.
  When the host does not know that turn any more, because it restarted since, a hand-off is
  refused with `no_turn`.
- **A group's work stays in the group.** A hand-off counts for the chat's newest work. It is
  refused with `group_work` when the turn is for a group and that newest work is not in the
  same group:
  - the host started the turn after a group's sub-agent reported, and the chat has done work
    outside that group since. This happens only in a member's own chat, with work a group
    began there before the host had chats for groups. After another turn of the same group the hand-off is allowed
    and counts for that newer turn;
  - the turn hands over an edited draft of a group's turn. When the host cannot tell whose
    draft it was, the code is `no_turn`.

  While a sub-agent of a group's turn runs inside the member's own agent, hand-offs outside
  that group are refused with the same code, because the host cannot tell which of the two
  calls the tool. They work again once the sub-agent has ended. When its end is never
  reported, they work again once the member's agent process stops.

  The host cannot see two ways out of the group:
  - a sub-agent of an agent that does not report its sub-agents (recent Claude and Codex
    adapters do), when it calls the tool while the user talks to the member about something
    else;
  - the member's own agent, when it goes on, by itself or in a turn that is not the
    group's, with what a finished sub-agent or a background command of the group's turn
    brought. Such a hand-off counts for the turn the chat runs.
- **Limit:** a call refused with `hop_cap` or `request_cap` ends the queued hand-offs and
  replies of the request as `stopped`. Turns that run go on. Then one `cap` turn goes to
  the group's lead, or to the member with the request's first turn, in the chat of that turn. It
  tells the user what
  is unclear and cannot hand off. When the user stops the rest of the request first, there is
  no `cap` turn.
- **Retry at a limit:** the hand-offs and `replies` of a request at its limit cannot be
  retried until somebody continues, and the `cap` turn cannot be retried after that.
- **`crew_turn_continue`** allows `hopCap` more hand-offs in a row (3 outside a group) and
  12 more in all, and queues one `continue` turn for the member of the `cap` turn. Once per
  limit: after that it is `CREW_TURN_STATE`.
- **Pause:** hand-offs, `replies` and `cap` turns wait while the member or the crew is
  paused. A `continue` turn is a person's and runs.
- **Stop:** stopping a turn, here or in the member's chat, stops everything it handed off.
  A turn the host started to go on with a stopped or ended turn is cancelled as well; it
  does not count in `stopped`.
  The host cutting a turn off to change the account is not a stop: what it handed off goes on.
- **In the member's chat** the first line is `From <asker> · <group>` for a hand-off (then
  the title and the message), and `Replies · <group>` for the answers and for a reached
  limit (then one line per answer). Outside a group it is `From <asker>` and
  `Replies · <names>`. A `continue` turn has the `Group · <group>` line. What other members
  answered is in hidden `<troupe-teammate name="…" title="…">` blocks, at most 8 KiB each
  and 32 KiB together; what the host says about hand-offs is in `<troupe-hand-offs>`. That
  says for the answers whether the user has read them: in a group yes, outside one no.

Errors: `VALIDATION_ERROR`, `not_found` (group, turn or request),
`CREW_FILE_NOT_FOUND` (see [Files in a group](#files-in-a-group)), `CREW_GROUP_NEEDS_MENTION`, `CREW_GROUP_ARCHIVED`, `CREW_TURN_STATE` (a retry of a turn
that is not `failed` or `stopped`, of one with `follows`, of one from a member's own chat, or
at a limit as above;
a continue of a turn without `canContinue`), `CREW_READ_ONLY`, `CREW_WRITE_FAILED` and
`CREW_ROOMS_UNAVAILABLE` (the host could not open its conversations, or, for a message, a
retry or a continue, it could not yet save the end of the turns that a restart cut off; it
tries again every 30 seconds). A host that saves no chat history could not keep a member's
answer: it refuses messages, retries, continues and hand-offs with it too, and keeps queued
turns for a host that does.

`watch {watch:"crew", scope:"groups"}` sends every group as its initial state and as each
replacement delta:

```json
{
  "groups": [
    {
      "groupId": "launch", "running": 1, "lastAt": 1766102400000,
      "last": { "memberId": null, "line": "Draft the launch post, please." },
      "unread": false, "readRev": 6, "saidRev": 5,
      "routineEnded": {
        "runId": "run-7", "id": "plan", "name": "Plan for the week", "at": 1766102300000,
        "how": "done"
      }
    }
  ],
  "handoffsRev": 0,
  "unseen": []
}
```

`unseen` are the talks with words from the messenger that nobody has seen in Troupe, see
[What was written there and not seen here](#what-was-written-there-and-not-seen-here).
`handoffsRev` is another number after a hand-off or a reached limit was stored or changed;
read `crew_handoffs` again then. A burst of changes is one delta, at most one every 500 ms.

`running` counts the turns that run. `last` is the newest message or reply, one line of at
most 160 characters, with `memberId: null` for a person and for a routine. When a routine posted it, it has
`routine: true` as well, which is left out otherwise, also for the answer to a routine: don't
show these words as the person's own. A group with no messages has no `last` and `lastAt: 0`.
`unread`, `readRev` and `saidRev` are how far the group was read, see
[Reading a group](#reading-a-group). An older host leaves them out, and so does one that could
not read its mark: say nothing about a group then. `routineEnded` is the run of a routine of
the group that ended last, with `how` one of `done`, `failed` and `stopped`. One that failed has
the `reason` of its turn too, so a notice of the app does not say of `went_in_circles` that
something went wrong, and with that one `times`. A group that keeps to itself has none, and one in which no run ended yet has
none either.

`watch {watch:"crew", scope:"group:<groupId>"}` starts with the newest 50 entries,
`{groupId, entries, hasMore, olderTurns, canTakeBack, takesFiles, takesNewTopic, live}`. A delta is `{groupId, entries}` with only new and
changed entries, and `removed` when a message was taken back. When the group is deleted the watch ends with one last delta
`{groupId, entries: [], deleted: true}`. An unknown group is `not_found`. One made with the id of
a deleted group is empty from the start, also while the old entries could not be deleted yet.

`live` is what the running turns have said so far. A turn's entry has no `text` until the turn
ends, so show these words in its place until then:

- In the state it is `[{turnId, text}]` with every running turn that has words, and `[]` when
  none has. A host without it leaves it out.
- In a delta it is `[{turnId, from, text}]` with only what is new. Cut the words you have to
  `from` UTF-16 units and put `text` behind them. `from: 0` replaces them all, and with an empty
  `text` there are none any more.

The words are the member's own since its last tool call, which is what `text` will be if the
turn ends there. Thinking, tool output and what a sub-agent says are never in it. The last word
is held back until it is whole, and nothing more is sent once the words hold something that
looks like a secret. All turns of a group share one delta, at most one every 50 ms, with
`entries: []` for a client that does not know `live`. When the entry of a turn is no longer
`running`, drop its words: the host sends no `live` for that. The words are never stored.

#### Files in a group

The state of the `group:<groupId>` scope has `takesFiles: true` on a host that takes files. One
that leaves it out refuses `files` and does not know `crew_group_file`.

Each file goes to the host first, in parts, and the message then names the files:

```json
{
  "id": "req-8", "type": "crew_group_file",
  "payload": {
    "groupId": "launch", "fileId": "<uuid>", "name": "photo.png",
    "mimeType": "image/png", "size": 2202010, "offset": 524286, "data": "<base64>"
  }
}
```

```json
{ "id": "req-8", "ok": true, "payload": { "received": 1048572 } }
```

```json
{
  "id": "req-9", "type": "crew_group_send", "command_id": "cmd-9",
  "payload": { "groupId": "launch", "text": "", "mentions": [], "files": ["<uuid>"] }
}
```

A file is not one frame, because everything a client sends goes through one socket in order. On
a slow line a frame of 10 MB would hold up every request behind it, pings too. Over a relay the
host closes the channel when more is sent behind a frame that takes all the room there is for
what waits, and then the whole file would have to go again.

- `size` is the bytes of the whole file, `offset` where this part begins, and `data` the base64
  of this part. A part may hold 524,286 bytes, which are 699,048 characters: a client can cut
  the base64 of the whole file there and needs to encode nothing again. Smaller parts are fine.
- Send the next part after the answer to the one before, from `received` on. That is how many
  bytes from the start the host has, whatever the client thought before.
- A part the host has already changes nothing, and one that begins after `received` is not kept.
  So any part sent again asks how far the file is, and after a lost link the client goes on from
  the answer.
- `file` is in the reply once the host has all of it, and again in the reply to every later
  request with that `fileId`, whatever its `offset`.
- An empty file is one part with `size: 0` and `data: ""`.
- `VALIDATION_ERROR` keeps nothing of the part: for more than 10 MB, for a part that is too large
  or goes past `size`, for an id of a file of another group, and for another `size` than the one
  the file began with. An archived group is `CREW_GROUP_ARCHIVED`.
- The host forgets the parts of a file when the next one does not come within an hour, and when
  it restarts. `received` is then 0, and the client begins anew under the same id.
- `fileId` is a UUID in lower case that the client makes for this send. The same one again
  stores nothing twice.
- A file may hold 10 MB, and a message may have 8 of them. `text` may be empty when there is one.
- The host reads the size and the type from the bytes. `mimeType` starts with `image/` only when
  the bytes are a picture. `name` is a label: the host drops folders, control characters and what
  a file name may not have, and shortens a long one. Show the name it answers.
- `CREW_FILE_NOT_FOUND` for `crew_group_send` means that one of the files is not here, or went
  with another message. Send them again under new ids.
- At most 64 files and 200 MB wait for messages in one group, those on their way included. The
  oldest go first when another one begins. One message has at most 8 files and 80 MB, so a client
  does not push out what it just sent for the same message.
- A file that no message has a day after a client last sent it is deleted. One that was sent goes with its message:
  when it is taken back, when its group is deleted, and when the oldest entries of a long
  conversation go. While a turn that was given it runs it stays on the host, but is no longer
  served.

`GET /fs/group-file?group=<groupId>&file=<fileId>` answers the bytes, with `offset` and `length`
for one window as in `GET /fs/raw`, behind the same sign-in. Only a file that a message of that
group has is found. A picture has its own type; everything else is `application/octet-stream`
with `Content-Disposition: attachment`.

Every member that is asked gets a copy in its home folder, `groups/<groupId>/files/`. Its name
there has only letters, digits, `.`, `-` and `_`, because an agent puts it into a shell; the
member is told the name the person gave it too. An agent that takes pictures gets those of the message with its prompt: each one that holds at
most 3,932,160 bytes (5 MiB in base64), and at most 15 MB together, the first ones first. The
service behind an agent refuses more, and the turn with it. The rest is only in the folder, and
the member is told so. A member that is asked later is told
of the files of the messages it missed and gets copies of the newest 8. A hand-off brings the files
of the message it is about. A copy the member changed is its own and is never deleted.

#### Reading a group

The host keeps one mark for each group, `readRev`: everything up to that `rev` was read, on any
device. It is saved, so it holds after a host restart. `saidRev` is the newest `saidRev` of the
group's turns, 0 when no member has said anything, and `unread` is `saidRev > readRev`.

```json
{ "id": "req-8", "type": "crew_group_mark_read", "payload": { "groupId": "launch", "rev": 12 } }
```

- `rev` is the highest `saidRev` the person has had in view. The mark only moves forward, so an
  older `rev`, or the same one again, changes nothing. It never goes past the newest thing that
  was said or posted.
- The reply `{ "groupId": "launch", "readRev": 12 }` is the mark as it stands, and every
  watcher of `groups` gets it. It needs View access only, like `mark_chat_read`. An unknown
  group is `not_found`; an archived one can be read.
- A person's own message is never unread, and posting one moves the mark up to it: who writes in
  a group has read it. That holds for all their devices.
- A member who works, waits, or asks makes nothing unread. Nor does a turn that was stopped or
  refused, or that ended without words.
- What a group held when the host learned to keep the mark counts as read.
- A turn is new when its `saidRev` is above `readRev`. A client puts its "New" line above the
  first one, by the mark it had before it told the host that the group was read.

#### Taking a message back

```json
{
  "id": "req-7", "type": "crew_message_take_back", "command_id": "cmd-7",
  "payload": { "groupId": "launch", "messageId": "<message id>" }
}
```

It ends in one of two ways, however often and from however many devices it is asked:

- `{ "takenBack": true, "readBy": [] }`: nobody has read it. The message and the turns
  that waited on it are out of the conversation, and no member is ever told about it. The
  `command_id` that sent the message posts nothing any more, also after a host restart.
  `crew_group_send` with it answers `{ "entries": [] }`, or its first reply again while the
  host still has that one, so ignore entries that are known to be gone.
- `{ "takenBack": false, "readBy": [{ "memberId": "ben", "memberName": "Ben" }] }`: these
  members were given it, with a turn of its own or with what is new in the group. Nothing
  changes. `crew_turn_stop` with the message's id as `requestId` stops the work on it, and
  the message stays.

A member who had a turn that started after the message was posted has read it, also when that
turn failed or was stopped. One who still has the message to answer for the first time has not,
and a turn that ended before it had a `startedAt` told nobody anything. An id that is no message
of the group is `not_found`.

The delta of the `group:<groupId>` scope then has `removed`, the ids of the entries that are
gone; drop them and take no older copy of them. Its `entries` are the same turns as `stopped`,
for a client that does not know `removed`. The state of the scope has `canTakeBack: true`; a
host without this command leaves it out.

### Work until it is done

A member that ends its answer with parts of the job missing can go on by itself, round after
round, until they are all there. A round is a turn the host starts. The job, a *work*, is a state
of one answer: its card stands under the turn `turnId` of `chatId` and changes in place. In a
group `turnId` is the `chatTurnId` of the group's turn. The types are in
`crates/troupe-protocol/src/ws/works.rs`.

`watch {watch:"crew", scope:"works"}` starts with `{works: CrewWork[]}`: every work that is not
over and the newest 50 that are, the oldest first. A delta is `{works, removed}` with the works
that are new or changed and the ids of those that went with their group. Of two with one `id` the
higher `rev` counts. Older hosts refuse the scope as `unsupported`. Watch it only when the client
draws the card: the host remembers for good that somebody did, and offers from then on. A
connection without write access may watch and does not count, because it cannot press.

```json
{
  "id": "work-1", "rev": 47, "memberId": "bima", "chatId": "chat-bima", "turnId": "turn-1",
  "goal": "Five suppliers for Gayo beans", "total": 5,
  "parts": [
    { "text": "Koperasi Gayo Mandiri", "done": true, "found": "seen",
      "proof": "https://example.com/gayo-mandiri", "doneAt": 1766966460000 },
    { "text": "Price list", "done": false, "found": "missing", "proof": "prices.xlsx" },
    { "text": "Third supplier", "done": false }
  ],
  "state": "working", "phase": "round", "rounds": 3, "roundsMax": 10,
  "roundTurns": ["crew-5b0c…", "crew-77aa…", "crew-9e31…"],
  "workedMs": 300000, "workingSince": 1766966800000,
  "answers": ["stop"], "createdAt": 1766966400000
}
```

| `state` | What it means | `answers` |
| --- | --- | --- |
| `offered` | Nothing starts until a person says yes. | `go_on`, `no` |
| `working` | Rounds follow each other. `phase` says what goes on now and is left out between two rounds. | `stop` |
| `waiting` | It goes on by itself at `nextAt`: the member waits for something (`said`), or with `why: "ai_limit"` the AI's limit has to pass. | `look_now`, `stop`; only `stop` at an AI limit, and while a press would begin nothing: the member or the crew is paused, the group is put away, or what it handed to others is still open |
| `halted` | It stands still for `why`: `limit`, `stuck` (with `inCircles: true` when the member [went in circles](#a-member-that-went-in-circles), else three rounds brought nothing new), `cannot`, `asks`, `ai_limit`, `failed`, `restarted` or `hand_offs`. | `go_on`, `stop`; only `stop` for `asks`, which the person's next message answers, and for `hand_offs`, which `crew_turn_continue` lets go on |
| `ended` | It is over for `why`: `done`, `stopped`, `declined`, `left` (the member was let go or is no longer in the group), `replaced` or `chat_gone`. | `go_on` after `stopped`, `declined` and `replaced`, else none |

- **How far:** done parts of `total`, or of all `parts` when there is no `total`. Never more than
  that (`CrewWork::progress`).
- **Proof:** `found` is what the host saw of it: `seen`, `unchecked` (it is only the member's
  word) or `missing` (the file is not there or empty, and the part is not done). It is left out on
  a part the member never called done. `seen` is a file in the member's home folder that is not
  older than the work, or links that a tool of the member took or gave in that time. The host opens
  no link itself, and says nothing of a file outside the home folder.
- **Time:** `workedMs` is time at work. While `workingSince` is there, add the time since then.
  Time in which the round waited for a place, for the person, or only for a sub-agent that goes on
  after its reply does not count. The host saves it every 5 minutes. `why: "limit"`
  with `rounds` below `roundsMax` means that the 3 hours are used up.
- **`chatId`** of a group's work becomes another chat when the member gets a new one there, with
  another AI for example. The turns before that are in the old one.
- **`roundTurns`** are the turns of the chat that were rounds, the oldest first. A round is in it
  before its message is in the chat, where that message has the id `turn:<turn id>`. A round done
  again after an error is a turn of its own. One that was still waiting when a person's message went
  first is taken out again.
- **`words`** are the person's own words that started the work without a press. The host found
  them in what the person wrote for that turn, whatever their case, spaces and quotation marks.
- **Tool:** the member tells of a work with the host MCP tool `crew_until_done`: `{goal, total?,
  parts: [{text, done, proof?}], next, why?, look_again_in?, user_said?}`. The answer is `{state,
  done, total, round, rounds, notThere, notOpened, leftOut, note}`, or `{code, message}` when
  nothing changed. Without words of the person in `user_said` it can only offer a work and report
  on one, neither start, shrink nor stop it. A message of a word or two counts only to stop it, or
  to give a work that goes on a smaller `total`. The message has to hold that number, in digits or
  as an English word from "two" to "twenty", and no other one. A number that may be something else
  does not count: "3 more", "not 3", "at 3", "3 pm", "$3", nor the same in Indonesian. It changes
  nothing else: no goal, no part, and nothing that is offered or stands still. Work a teammate handed on is `not_yours`, a member's
  own idea is `not_here`, and until a client has watched `works` it is `not_shown`, and no member is
  told to use it. Only a session that runs in a member's home has the tool, as with
  `crew_skill_save`.
- **A stop by the person**, with `stop`, in words, or with the chat's own Stop while a round runs,
  also stops the sub-agents that `turnId` and the rounds started: started with `subagent_start`,
  waiting as a task, or inside the member's own agent where that one lets the host stop them. What
  they reported and nobody read, and what they still report, starts no turn. A sub-agent of
  another turn of the chat works on. The same goes for each teammate the work was handed to, at any
  depth and also when its turn ended: its turn, its sub-agents and what it does late for that turn
  stop, and it posts nothing more of it. What a person asked that teammate beside the work goes on,
  also a work of its own. A stop of one turn that ends no work leaves the sub-agents alone.
- **A paused member or crew** starts no round. The work stays `working` or `waiting`; the Crew view
  says who is paused. One that waits takes no `look_now` until then, and keeps its `nextAt`.
- **Push and unread:** while another round follows, the end of a turn of the work sends no push and
  makes neither the chat nor the group unread. Once none follows, the work does both, once: a push
  `turn-finished` when it is over, and `question-waiting` when it is `halted` or ends as
  `chat_gone`, also in a group. The `eventId` of that push is `<id>:<rev>` of the work as it is
  then, not the id of a turn: one turn can halt a work and end it, and both are heard. A stop by the
  person sends none, also when a sub-agent of the last round ends later. In a group only the turn
  `turnId` and the rounds wait for that. What the member answers there in between makes the group
  unread at once and sends no push, as every turn of a group. While the member or the crew is paused no
  round follows, so an answer to the person in the member's own chat is told at once too, with the
  id of that turn. The work itself tells nothing until it ends or is `halted`. The `prompt_complete` of
  each round is sent as ever: a client that notifies on its own has to leave out the turns of a work
  that is `working`, and the turn that made it `waiting`, and tells the end or the halt from the
  change of the work. An answer to the person that leaves the work as it was is told like any other:
  the work comes again with a higher `rev` then, and with the same `state`, `why`, `said` and
  `nextAt`. The React app draws no works, so it leaves out every turn the host began for a member
  (`crew-<uuid>`).
- **A restart of the host:** the work reads first what its chat saved. A turn that ended before the
  host did counts as it ended. One that was cut off is never sent again: when the host closed in
  order and all steps of that turn only read or searched, or were refused, the next round goes on and
  the member is told of the break. After any other step, and when that cannot be told, for example
  after a crash or with a clock that was set back, the work is `halted` with `restarted`. The
  `interrupted` record of the turn says which it was: `atClose` is `true` when the host closed in
  order and had saved every record of the turn. It is `false` when a record was lost, on a full disk
  for example, when another writer began the turn, and when a later start wrote it. One without
  `atClose` counts as a crash.
- **The AI's limit:** when the host knows when the chat goes on by itself, the work is `waiting` until
  then with `why: "ai_limit"`, and what the chat goes on with is the same round. While the host
  still reads the accounts or moves the chat to another one, the work stays as it is and nothing is
  told, for 10 minutes at most. Otherwise it is `halted` with `ai_limit`, and goes on when its chat
  does or the person presses `go_on`. It is also `halted` once a person cancels that the chat goes
  on (`set_claude_resume`, `set_codex_resume` or `set_antigravity_resume` with `at: null`).
- **Words of a newer host:** `state`, `phase`, `why`, `found` and `answers` may hold more than is
  listed here. Show such a work as one that stands still, with how far it is and the buttons in
  `answers`.

`crew_work_answer` is a press on the card. `rev` is the one of the card that was pressed. When the
work changed since, or takes that answer no more, nothing happens and the answer is
`CREW_WORK_CHANGED` with the work as it is in `err.details.work`: of two devices that press at
once the first one wins. `stop` is the exception. It ends the work at any `rev`, and one that is
over answers as it is.

```json
{
  "id": "req-1", "type": "crew_work_answer", "command_id": "cmd-1",
  "payload": { "workId": "work-1", "rev": 41, "answer": "go_on", "rounds": 10 }
}
```

- `rounds` is 5, 10 or 25, counted from here on, and only read with `go_on`. Without it a work gets
  10, or keeps what is left of the rounds it had. Each `go_on` allows 3 more hours of work, and more
  hand-offs when the work was stopped at their limit before anyone was told of it.
- A chat has one work that is `working` or `waiting`. `go_on` on another one is
  `CREW_WORK_OTHER_RUNS` with the one that goes on in `err.details.work`. A new offer and `go_on`
  end the others that nobody answered, as `replaced`.
- The same command sent again, also after a host restart, starts nothing twice. A stop that comes
  again after a later `go_on` stops nothing.
- An offer or a halted work that nobody answers for 7 days ends as `declined`.
- Errors: `VALIDATION_ERROR`, `not_found`, `CREW_WORK_CHANGED`, `CREW_WORK_OTHER_RUNS`,
  `CREW_READ_ONLY`, `CREW_WRITE_FAILED` and `CREW_ROOMS_UNAVAILABLE`.

A group's turn that is a round has `workId`.

### Writing with the crew from a messenger

A person can write with the crew from Telegram on the phone. The host reads there itself; no server of Troupe is in between. One contact, one messenger and one person for each host.

An older host answers the three requests and the watch scope with `unsupported`. A client shows then that the computer needs an update.

`watch {watch: "crew", scope: "messenger"}` sends `{messenger}` as its state and with every delta. View-only connections may watch it.

```json
{
  "messenger": {
    "rev": 1766966460000, "state": "on", "kind": "telegram",
    "contact": { "name": "Kopi Arunika crew", "username": "kopi_arunika_crew_bot" },
    "person": { "name": "Dina", "username": "dina_kopi" },
    "since": 1766966455000, "tells": true
  }
}
```

| `state` | Means | What helps |
|---|---|---|
| `none` | Nothing is connected. `kind`, `contact`, `person` and `since` are absent. | `crew_messenger_connect` with a key |
| `hello` | The key is good, and nobody said hello yet. `person` is absent. | the hello, or a new code |
| `on` | `person` can write with the crew. | |
| `refused` | The messenger does not take the key any more. | a new key |
| `elsewhere` | Another computer, or a service, reads what comes in. The host stopped reading and does not begin again by itself. | `crew_messenger_connect` without a key |
| `blocked` | The person blocked the contact in the messenger. The host goes on reading and says `on` once it is unblocked. | unblocking there |
| `no_key` | The host cannot read the key it kept: its keychain does not answer, or the key is gone. While the keychain does not answer it is asked again every minute. | waiting, or a new key |
| `no_line` | No connection for 10 minutes. `since` says since when. It goes on by itself. | |
| `turned_off` | The administrator's policy is `off`: the host reads nothing there. `kind`, `contact` and `person` are there when something is connected, so it can be disconnected. | the administrator |

- `rev` is higher for each later change, also after a restart. A reply and a delta may cross: of two the higher one counts.
- `since` is epoch ms. Except in `no_line` it says since when `person` is connected.
- A word for `state` that a client does not know is a connection that does not work.

**Connecting.** The key that the person pasted goes in `key`, also as the whole message that it stands in. The host asks the messenger whether it is good before anything is changed: when it refuses, or cannot be asked, what was connected before stays so.

```json
{ "id": "req-1", "type": "crew_messenger_connect", "payload": { "kind": "telegram", "key": "<key>" } }
```

```json
{
  "messenger": { "rev": 1766966400000, "state": "hello", "kind": "telegram", "contact": { "name": "Kopi Arunika crew", "username": "kopi_arunika_crew_bot" }, "tells": true },
  "code": { "link": "https://t.me/kopi_arunika_crew_bot?start=K7QM3XPD", "typed": "K7QM3XPD", "until": 1766967000000 }
}
```

- The first private message with the code makes its sender the one who may write. The code works once, and until `until`, which is 10 minutes away. It is only in this answer: not in the watch, which view-only devices read too, and it is gone when the host is started again.
- Without `key` the host uses the one it keeps. While nobody is connected that gives a new code, and the old one ends. With a person it gives no code: it takes the contact back from another computer, and tries again after any other trouble.
- A new key for the same contact keeps the person and what waits. Another contact begins from nothing.
- While `state` is `hello` the host reads only until the code ends.
- To end a connection with somebody else ("That's not me"), disconnect and make a new key in the messenger: whoever has the key can still write as the contact.
- `crew_messenger_disconnect` succeeds also when nothing is connected. `keyLeft: true` says that the host's keychain did not give the key up; then only a new key made in the messenger ends the old one for sure. `goesOn: true` says that work which was begun from there is not over: it goes on, and is stopped in its chat. After the answer the host takes the buttons off the messages there that were still open, as many as it can in a few seconds.

| Error | Means |
|---|---|
| `VALIDATION_ERROR` | `kind` is not known, `key` has no key in it, or the payload has another form. The messenger was not asked. |
| `CREW_MESSENGER_KEY_REFUSED` | The messenger does not know the key. |
| `CREW_MESSENGER_IN_USE` | A service already uses the contact. The host changes nothing there. |
| `CREW_MESSENGER_NO_LINE` | The messenger could not be asked right now. |
| `CREW_MESSENGER_NOT_CONNECTED` | No `key` was given and none is kept, or `crew_messenger_set` while nothing is connected. |
| `CREW_MESSENGER_NO_KEY` | The keychain did not give the kept key. A new one can be given. |
| `CREW_MESSENGER_UNAVAILABLE` | The host's records of the messenger cannot be read, for example since a newer Troupe wrote them. The watch scope answers this too. |
| `CREW_WRITE_FAILED` | The host could not save. |
| `REMOTE_POLICY_OFF`, `REMOTE_POLICY_VIEW_ONLY` | An administrator turned remote access off, or allows looking only. Only `crew_messenger_connect` and `tells: true` answer this. |
| `APPROVE_NOT_ALLOWED` | See [Devices that may not approve](#devices-that-may-not-approve). |

Under the policy `off` the host does not read there (`turned_off`). Under `view-only` nothing that is written there reaches the crew.

The host keeps its records of the messenger in `crew-messenger.sqlite`. The file is made when somebody connects for the first time; until then the state is `none`, `crew_messenger_disconnect` succeeds and `crew_messenger_set` answers `CREW_MESSENGER_NOT_CONNECTED`.

The key is in no answer, error or log line, and no error or log line holds a name or what somebody wrote. Somebody else who writes to the contact gets no answer and is not kept or counted.

#### What reaches the crew

Each message goes to one teammate's own chat or to one group. Nothing asks an AI for whom it is. The first of these that is true counts:

1. It answers a message there: whoever that was from or for, in the same place.
2. It begins with the name of a teammate or a group.
3. There is only one teammate.
4. It goes on with the one the person wrote to last, less than 12 hours ago, when nobody else was shown there since.
5. Otherwise the person is asked "For whom is this?" with the names as buttons.

A group that keeps to itself takes nothing from there.

- **It is an ordinary turn of the chat**, with the text as the person wrote it. Its `user_prompt` and the user message of `get_session_payload` have `via: "telegram"`, and so has the entry of a message to a group.
- **It asks first**, whatever the teammate or the group is set to, in the work it hands on and in a job that begins or changes with it too. A saved rule counts, but none for a command. A teammate whose AI cannot ask first takes no work from there.
- **Only what the person typed proves anything** (what a member learns, what starts a job). What they forwarded or quoted, or another program put in for them, stands in the text with `> ` before each line.
- **An address typed there stays new**, in a message and in an answer to a question. For that answer the host knows whom the person named, so it still says when something goes elsewhere. But the address gets a finding ("New here: … You wrote it in Telegram."), and is not among [the addresses Troupe knows](#the-addresses-troupe-knows) before a yes to it in Troupe.
- **Once.** The turn id is made of the contact and the number of the message, so the same message never begins two turns. That holds also after a week without news, when the messenger may count from another number: the host then asks for all there is, and leaves out what it had. A message that waited goes on after a restart; a turn that was cut off does not, and the person is told.
- **One at a time.** What comes while the teammate works is one turn after that, a paragraph for each message. What waited for a day is given up, and the person is told.
- **Files** up to 10 MB lie in `phone/` of the teammate's home folder.

#### What was written there and not seen here

Whoever has the phone and not the computer could leave an order there for later work, which nobody there asks about. So words from the messenger are unseen until a person looked at them in Troupe. Work knows which unseen words it was told, and while one of them is still unseen it asks first, whatever the member or its group is set to: a routine, a round of a job, a turn of a group, one the person types. As in a turn from there a rule counts, but none for a command.

- **Which words:** a message, and an answer that the person typed there into a question. An answer that was offered and pressed is no new text. A typed answer is noted before the agent gets it. When it cannot be noted it does not count, and the person is told so there.
- **Who:** the member the words were for, each member that begins a turn in the group they stand in, and each member that is handed work by one of these or gets an answer back from one, over any number of hands.
- **When:** it is judged at each request. A look has work that runs go on without asking, and words that come in the middle of a turn have it ask from then on. Two things stay to the end of the work: work that began in the messenger asks, and an agent that takes its permissions only at the start of a turn keeps those it began with. A request that waits already stays.
- **Which are unseen:** `unseen` in the `groups` scope of the `crew` watch lists the talks, `{memberId, rev, messages}` for a member's own chat, whichever that is now, and `{groupId, rev, messages}`. `messages` are those that nobody has seen up to `rev`, the oldest first: the id of the entry in a group, `turn:<turnId>` or `steer:answer-<questionId>` in a member's own chat, also when it stands in a chat from before the member went on with another AI. A long list comes in parts, each with the `rev` of its last message, and the next part follows the look at this one. An older host leaves `messages` out.
- **A look:** `crew_talk_seen` with `{memberId, rev}` or `{groupId, rev}` ends it for all who were told of these words. It answers `{"seen": true}` when nothing unseen is left in the talk, else `false`. More words give the talk a higher `rev`, and a request with an older one leaves those that came after it unseen. A client sends it only when a person did something in its window after the talk was listed with that `rev`, and had the beginning and the end of each of these messages in view, at once or one after the other. `mark_chat_read` and `crew_group_mark_read` go out from a window with nobody there, so they do not count, and neither does what the messenger or the host marks as read. A client draws all the words of such a message and hides none, for example a comment in Markdown. The host never takes a part of a `user_prompt` with a `via` for a frame of Troupe, such as a hand-over, and takes out the signs nobody can see before a message is stored. A device that may not approve gets the refusal it gets for an answer.
- **It stays** over a restart, and after the messenger is disconnected. It goes with the member that is let go and with the group that is deleted. A message that never became a turn leaves nothing in a member's own chat. When the host cannot read which words are unseen, the member asks.
- **Nothing else changes:** such a turn is not from the messenger. What is told there, and whose answers go there, stays as it is.
- `unseen` of an `ApprovalRequest` (`{memberId}` or `{groupId}`) is there when the member would have done it without asking after a look at that talk, and at no other time.
- **Skills:** a skill, or a change of one, waits for a yes in Troupe when it comes up in a turn from the messenger or after an answer that was typed there (`why: "fromPhone"`), and while its member knows of unseen words (`why: "unseenWords"`).

```json
{ "id": "req-2", "type": "crew_talk_seen", "payload": { "memberId": "mia", "rev": 41 } }
```

#### What goes back to the phone

Whatever a teammate answers to a message from there is sent there as an answer to that message, with the teammate's name over it, or "Mia in Shop" for a group. Of a group the last answer of each one it was for comes when nobody works on that message any more. What a teammate says later for the same message, because a sub-agent reported or the limit of its AI passed, comes too. No AI is asked for any of it.

- **What stays.** An answer with something like a password or a key in it is not sent, and a sentence says so. A group that keeps to itself never sends, also not what waited when it began to. Files come along when the answer links them and they really lie in the teammate's home: up to 5, each up to 50 MB, none that is hidden, holds a password, has the name of a file with keys, is a program or something else than its name says, is the teammate's notes or is of such a group. The file is looked at again when it goes.
- **How it looks.** Up to 4,096 characters are a plain message. A longer one, or one with a table or code, goes out in blocks. What is too long for that comes as its beginning with the whole answer as a file. An answer with an address of the internet in it is always plain: only for that one the messenger can be told to fetch no preview.
- **Order and doubt.** One goes after the other, and each cause is told once. What waits is tried for a day. When the line breaks before the messenger's answer, the message is sent again: it may come twice, and never not at all.
- **While somebody works** the messenger shows that they write, for two minutes, and then a line with **Stop**. Nothing is shown for a message that waits.
- **After more than 10 minutes** without the messenger, the first thing said is from when to when the computer was off or had no connection, when messages came in that time.
- **It counts as read.** The chat or the group is marked as read up to an answer once that arrived, unless the chat had something unread before it.

Under `off` nothing is sent.

#### What comes there without being asked for

While `tells` is on, three things come that nobody asked for there: a job that is over or stands still, what a routine brought, and what the crew asks the person. A job says it with the words of its card, and all its rounds are one message. What was typed in Troupe is answered in Troupe. A job that the person began there is an answer to them: it comes at once, also when `tells` is off.

- **It waits 30 seconds.** What was read or answered in Troupe by then does not come, and neither does what was switched off, or is from somebody who was let go since. A request that was only looked at still waits for its answer, so it comes. News that are 10 minutes old when they can go, because the computer slept or had no line, say from when they are. After 12 hours they are not told any more.
- **One thing rings.** For what was written there the messenger rings, and the push waits: it goes only when the messenger cannot bring the answer, or did not within 30 seconds. For everything else the push goes at once. When a phone gets that push, the message there makes no sound. A phone is a device whose name has "iPhone" or "Android" in it. Of the routines one rings in 10 minutes.
- **It does not count as read.** An answer to what was written there does. News stay unread until the person opens them in Troupe or writes back to that teammate.

#### What can be answered there

What the crew asks the person comes there as a message, with buttons as far as these rules allow. They count when the message is made, and again at the press or the typed answer. Where one does not allow it, the message says "To say yes, open Troupe." or "To answer, open Troupe.".

- **A question** has its answers as buttons, and takes the person's next words, only when the work asks before it acts anyway: the teammate or the place asks first, or the work was begun from the messenger. In work that was not begun there it has none either while the teammate has a rule that is on and can match a command, whatever its label says. One with signs in it that nobody sees has none.
- **A yes to a message that is to be sent** stands there only when all of it can be read there. It has to say who gets it, by a name or an address: the id of a channel, a talk or a message is neither, nor is `user_id`, the mailbox it goes from, and then the message says "Troupe can't see who gets this.". It says so also when a name stands beside the id of a channel, a chat, a conversation or a group. No other id may be in the call: no field whose name ends in "id", "key", "ref" or "uuid", no number, and no text that is no word, such as "U1234567890", at any depth. Let through are the thread and the message that is answered (`thread_id`, `in_reply_to`, `references`, `reply_to…`, and `message_id` when the name of the tool says "reply") and `user_id: "me"`. Numbers and signs in the words of the message, its subject or its title are none. Nothing may go along: no file, no path or address of one, and no id of something that was uploaded.
- **No yes stands under words that could be taken for Troupe's.** Every name of a field, at any depth, is made of ASCII letters, digits, spaces, `_`, `-` and `.`, and neither such a name nor the title of the request nor the name of its app or tool has "Troupe" in it, also not in letters that look like it.
- **A change of a file** never has a yes there. Of the file only the name and the number of lines that change leave the computer, not the text and not the folder. Every other request goes there whole, also a command, which never has a yes there either.

### Devices that may not approve

A signed full-control device whose approving is off keeps write access, but the host refuses with `APPROVE_NOT_ALLOWED` a change that lets an agent act with fewer questions. It refuses before anything is saved and does not record the refusal in the command ledger, so the same `command_id` works once approving is on. Changes that make approval stricter, or leave it alone, stay open.

| Where | Refused | Still allowed |
|---|---|---|
| `crew_rule_set_enabled` | `enabled: true` | `enabled: false`, and `crew_rule_delete` |
| `crew_rule_offer_answer` | `accept` | `keep_asking` |
| `crew_initiative_set` | `level` becomes `act`; a higher `maxActsPerDay`; another zone in `hours` while the member acts | every other setting, and a lower one |
| `crew_member_upsert` | `approvals` becomes `allowAll`; the brain's mode or approval options ask less; a member that already allows everything loses its mode, or moves to another agent without one, where the host does not know the agent's start mode; a member moves to an agent whose start mode never asks and that mode is set by name; another entry in `mcpServers` for a member that already allows everything or has an enabled rule; another project in `worksIn`, whose folder the agent then opens | every other edit, and `approvals: "ask"` |
| `crew_member_open_chat` | `goOn` with an agent that asks less, by the rule of `crew_member_upsert` | without `goOn`, and an agent that asks as much |
| `crew_folder_add` | always, because many agents read in such a folder without asking | |
| `crew_folder_remove` | `undone: true` | without it |
| `crew_projects_set` | an id that is not in the list yet: the folder of the project opens with every session | taking some away, another order |
| `crew_group_upsert` | `approvals` becomes `allowAll`, also on a new group | every other edit, and `approvals: "ask"` |
| `subagent_settings_set` | a profile becomes `allowAll`, or its mode or approval options ask less, compared with the profile it replaces (a disabled profile counts as asking; the start mode of another agent is no excuse when it never asks); `enabled: true` while an enabled profile is `allowAll` or its mode asks less than its agent's start mode | every other edit |
| `set_mode`, `set_config_option` | a mode or approval option that asks less | one that asks as much or more, and options that are not about approval |
| `connect.link`, `POST /connect/link` | always | `connect.unlink`, `connect.settings` |
| `crew_messenger_connect` | always | `crew_messenger_disconnect` |
| `crew_messenger_set` | `tells: true` | `tells: false` |
| `devices.forget` | a removed or rejected device whose approving is explicitly off | every other removed or rejected device |
| `POST /host/troupe-mcp/settings` | `allowApprovals` turned on; `enabled` turned on while `allowApprovals` is saved on | turning either off, `port` |
| `POST /host/browser-policy/*`, `POST /host/comu/policy/*` | `add_origin`, `add_preapproval`, `add_app`; `set_ask_before_*` with `enabled: false`; Computer Use `set_enabled` with `enabled: true` | every other operation |
| `POST /api/automations/{id}/approve`, `POST /api/automation-runs/{run_id}/approval` | always | the other automation routes |

A mode is compared with the looser of two: the current mode (of the chat, member or profile), and the mode a new chat of that agent starts in. So such a device can go from Plan back to Codex `agent`, which any new Codex chat gives it. The levels, from strict to loose:

| Level | Modes |
|---|---|
| Asks | `default`, `plan`, `ask`, `read-only`, OpenCode `troupe-ask`, and any mode the host does not know |
| Asks except for a fixed kind of action | Claude `acceptEdits`, Devin and Antigravity `accept-edits`, Codex `workspace-write` |
| The agent reviews its own requests | Claude and Antigravity `auto`, Codex and Cursor `agent`, Devin `smart` |
| Never asks | `bypassPermissions`, Devin `bypass`, `agent-full-access`, Goose `auto`, OpenCode `build` and `plan`, and ids that contain `bypass`, `yolo`, `full-access`, `auto-approve` or `dangerous` |

New chats start in `agent` for Codex and Cursor, in `accept-edits` for Devin and in `build` for OpenCode. The host does not know where any other agent starts: Claude starts in the `permissions.defaultMode` of the user's own settings, which may be `bypassPermissions`, and Antigravity starts in `auto` where its sandbox allows that. There, such a device is held to a mode that asks. A chat or profile with no mode set still starts where its agent starts. One exception: an OpenCode sub-agent profile with `approvals: "ask"` and no mode starts in `troupe-ask`.

For a crew member set to "Ask me first" the start mode does not count, in `crew_member_upsert` nor in its home chat: the host puts that chat in a mode that asks, so such a device cannot choose Codex `agent` for it. Nor can it leave the mode open on an agent the host knows no asking mode of. A mode the host does not know is logged when such a device sets it.

Such a device can still pair, approve and promote devices, but it cannot give them approving: the host stores approving explicitly off on a device it pairs or raises to full control. The host itself, or a device that may approve, can turn it on with `device_set_can_approve`. Raising a device that approves already to full control again changes nothing. Setting a device to view-only and back to full control from a device that may not approve does leave its approving off.

The setting belongs to one device key, and the same person signing in to Troupe Connect from a new browser profile gets a new key. So while any Troupe Connect device on the host has approving explicitly off, a newly enrolled Troupe Connect device also starts with it explicitly off, whatever its access. A removed (revoked) device still counts until its record is deleted, or a device could remove itself and sign in again. Only the host or a device that may approve can delete such a record. A device that signs in with a key the host already knows keeps its own setting.

The owner can always turn approving back on from the host computer, with no other device's help:

```
troupe-server devices list
troupe-server devices can-approve <id> on|off [--state-dir <path>]
```

`devices list` shows the current state (`CAN APPROVE`, or `canApprove` with `--json`). The command uses the owner-only control path (`POST /server/devices/can-approve` with `{deviceId, canApprove}`, direct loopback plus the host-local proof, standalone server only). When no server is running, it edits the saved registry. It refuses a device that is unknown, removed, not approved yet, or a compatibility record. On a view-only device the setting is saved and takes effect with full control. To make new Troupe Connect sign-ins approve again, turn it on for every Troupe Connect device that has it off, or delete the removed ones.

The host itself is never held back, including its own app on a signed connection that also proves the host-local credential. Legacy shared-token connections keep their write-only behavior.

Not covered yet:

- **Host shell access.** Full control includes the terminal, file writes and custom agent launch commands, which can change the same settings on disk or run the command above. Use view-only access to rule that out.
- **A device paired with a code, then signed in to Troupe Connect.** Only devices that joined through Troupe Connect count for the rule above, so turning off a paired device does not affect a later sign-in with the owner's account.
- **An older view-only Troupe Connect device.** If it was view-only because the host did not let devices make changes, a later sign-in can raise it to full control, and an unset setting then follows that access.
- **The shared access token.** A device enrolled with it follows its access. Whoever holds the token can already use a legacy connection, which this setting does not cover.

### A member's chats

A member can have several chats. Each is for one place, and the place of a chat never changes.

- `chats` on a member of the Crew view lists them as `{ chatId, place, ended }`. `place` is `{ kind: "personal" }`, `{ kind: "group", id }`, `{ kind: "teammates" }` (what other members hand to it outside a group) or `{ kind: "initiative" }` (what it looks for by itself). A client leaves out a chat whose `kind` it does not know.
- The personal chat is in the list when the member has one. The member's `chatId` stays and is that chat.
- `ended: true` means that the chat takes no new turn: the member left the group, or its agent changed. It can still be read, and a turn that began before goes on. When the member comes back to the group, the same chat goes on.
- `retainedChats` lists the chats of members who were let go. `place` says what a chat was for; without one it is the personal chat. `name`, `avatar` and `picture` are the member's when it was let go, and `leftAt` is that time (epoch ms). For a member that an older host let go there is no `name` or `avatar`, and the title of the chat still says who it was.
- A `chats` list or a `place` that is not there means an older host. Its members have only the personal chat.
- The host owns all of this. A `chats` in a `crew_member_upsert` is ignored.
- No chat list has a chat that is not the personal one, also after a restart and after the member was let go. Opened by its id it says `metadata.crew: true`. It is never `unread`, and no push says that it finished, except for a work that is over or halted ("Work until it is done"). A push for an approval or a question in it is titled with who works where, as in "Raka in Shop team", "Raka for teammates" or "Raka on ideas".
- Only the host writes in a chat that is not the personal one. `send_prompt`, `steer_prompt`, `record_agent_switch`, `delete_session` and `delete_agent_session` are refused with `not_the_personal_chat`, and the thread tools other chats use do not reach it. Its approvals and questions can be answered, and `cancel_prompt` works.
- An ended chat takes no turn, the host's own included (`CREW_CHAT_ENDED`). When the last turn the group waits for has ended, what still works for the chat is stopped, its sub-agents included.
- A chat for a place opens with the account that was picked for the member's own chat, and with the apps, model, thinking and mode the member has then.

What is changed for the member later counts in all its chats, each at its next turn. A turn that runs keeps what it began with.

- **Model and `brain.configOptions`**: the host sets what changed since the chat was given it, before the turn, and nothing when nothing changed. `crew-given.json` in its data dir keeps what each chat was given, so this holds after a restart. An option the agent refuses is not tried again until it changes. While the chat has to ask, an option that decides about approval is only made stricter.
- **What was picked in the chat itself** (`set_model`, `set_config_option`) stays until that same option is changed for the member afterwards. A client that sets the value the chat had, as after a reopen, picked nothing.
- **`mcpServers`**: an agent reads the list when it opens a session, so the host opens the session again before the turn. Claude does that in place. Another agent is closed once it does nothing, at the latest before the turn, and that `send_prompt` is refused with `not_found` ("session does not belong to the supplied live agent"), as for any chat whose agent stopped: open the chat again and send again. While the agent still works in the background it is not closed; a turn is then refused if an app was taken away, and runs without the new one if an app was added. Refused in a chat for a group, it waits in the queue (`waiting: "busy"`) and is tried again. `load_session` and `resume_session` open a member's chat with the member's list, whatever list the client sends.
- **Account**: the one picked in the personal chat (`set_chat_claude_account`, `set_chat_codex_account`, `set_chat_antigravity_account`) goes to the member's other chats. An account the host moves a chat to at a limit stays with that chat.
- **`brain.agentId`**: a chat for a group is replaced by a new one. The personal chat goes on with the agent it began with, and gets no model or option of the other one.
- When the group of a chat is deleted, the reply does not wait for the chat. The host stops its agent, or ends only this chat on an agent that has others too, and deletes it in the background. It goes on with that after a restart. Until then the chat is in no `chats` or `retainedChats` list, and what its agent still asks for goes to the user. A group made later with the same id starts with new chats.
- While a chat is opened, moved, ended or deleted the host knows it as the member's, so the member's approval policy holds from its first tool call. In a chat of a member who was let go every request goes to the user, also one of a sub-agent whose own profile approves by itself. That does not end with later turns in the member's old personal chat: the host cannot tell there whether a sub-agent is for a new message or goes on with the member's work, so it rather asks too often. A new quick chat follows the profile.
- An older host does not know these chats. When it writes `crew.json` it drops `placeChats` and what `retainedChats` says beyond the folder, so such a chat stands among the quick chats from then on, also after the host is updated again, and the member gets a new chat for the place. An older host also runs the turns of a group in the member's own chat again, and takes what the chat for the group was told as known there. So the member does not know what the group said in the meantime; the group still shows it.

### Members that ask first

An agent may start in a mode that acts without asking. It then sends no permission request, so no rule, guard or question sees the action. So before every turn of a member whose `approvals` is `ask`, whoever starts the turn, the host sets the mode of its home chat (for groups, see [below](#groups-that-ask-first)):

1. The mode chosen for the member (`brain.mode`, or a `mode` entry in `brain.configOptions`), when the chat offers it. A mode that is known to never ask does not count here: "Ask me first" wins over it, however it was chosen, also when a hire copied it from a sub-agent profile. The choice stays saved and counts again on `allowAll`.
2. Otherwise the best mode the chat offers that asks. One in which the agent acts after a yes comes before one in which it changes nothing at all.
3. Otherwise, the strictest one that asks for some things.
4. Otherwise none: the turn is refused.

The host judges a mode by its agent, because names differ: `auto` approves everything in Goose and reviews itself in Claude. It never moves a chat from a mode it does not know to one that is known to act unasked. When it knows no asking mode and does not know the current one, it leaves the chat alone and does not say how much the member asks.

A mode counts as asking, or as read-only, only when that is known for shell commands too, not just for edits. A mode called `plan` is not enough. To pick a mode the host goes by the agent's source, its recorded sessions or its own description. To say that a member asks first (`level: first`) or is `readOnly`, the agent's own description is not enough, and its sub-agents have to ask too. The host goes only by the modes agents ship with: it does not see what a user changed about them in the agent's settings.

| Agent | Mode with nothing chosen | What the member does | `level` in the view |
| --- | --- | --- | --- |
| Codex | `read-only` | acts after a yes | `first` |
| Goose | `approve` | acts after a yes | `first` |
| Cline | `act` | acts after a yes, but its sub-agents ask about nothing | `some` |
| Kilo | `ask` | only answers | `first`, `readOnly` |
| nca | `plan` | only plans | `first`, `readOnly` |
| Claude, Antigravity | `default` | acts after a yes, by the agent's own word | `some` |
| Cursor, Devin | `ask` | only answers, by the agent's own word | `some` |
| GitHub Copilot | its own | not known. A chat in `autopilot` is refused | not in the view |
| OpenCode | `troupe-ask` | acts after a yes | `first` |
| Pi | `default` | acts after a yes, but the sub-agents of an extension ask about nothing | `some` |

- **OpenCode** runs shell commands unasked in `build`, in `plan`, which refuses edits only, and in modes a user made, unless the user's OpenCode settings say otherwise. So every mode of it counts as never asking, except `troupe-ask`. The host adds that mode to OpenCode 2.6 and later. An older OpenCode has no such mode, and its turns that must ask are refused. A custom agent entry that runs OpenCode counts as OpenCode.
- **Cline** asks before it starts a sub-agent. After one yes that sub-agent runs every tool unasked, commands too, and no rule or guard sees them.
- **Pi** asks about nothing itself. The host's adapter adds the modes, with Pi 0.99 or later and Node.js; without them its only mode is `fullAccess`, and a turn that must ask is refused. Extensions of the user run their own code unasked. One that starts sub-agents asks before it starts one; each is a Pi of its own, and no rule or guard sees what it does.
- **Project settings of Pi in a member's home** (`.pi` and `.agents/skills`) stay off unless Pi's own trust list or its `defaultProjectTrust` says otherwise. Nobody is asked to trust a home.
- **`first` means: except for what the user allowed.** Goose and Codex save an "always allow" and do not ask about it again in later chats either.
- **Saved Antigravity rules** (`toolPermission` and allow rules in `antigravity-cli/settings.json` and in the shared `config` folder) apply in every mode. When they let tools run unasked, or cannot be read, a turn that must ask first and a headless run are refused.
- **`plan` of Claude, Cursor, Antigravity and GitHub Copilot** is not claimed: nothing shows that commands ask there. A member with no mode chosen leaves it for the mode above.
- **An agent that is not in the table** gets a mode whose name says that it asks, or keeps its own. The view does not say that such a member asks.

A chosen mode that asks about less than everything still counts, such as Claude `acceptEdits` or Codex `agent`. The view then says `some`, or nothing when the host cannot judge the mode.

What reaches an open chat, always at its next turn:

- **Another mode chosen for the member**: the chat gets it, for `allowAll`, and for `ask` unless it is known to never ask.
- **`ask`**: the chat goes to the mode above. The mode is set at each turn, because an agent that reopened a chat, or took it over on another account, picks its own mode again.
- **`allowAll`**: the chat gets back the mode it had before the host made it stricter. A chat the host did not make stricter keeps the mode it is in. When the agent does not take that mode, or takes it and reports another one, or when the host cannot read the chat's modes, the turn still runs in the mode the chat is in, `asks.ownModeNotSet` says so, and the host tries again at the next turn.
- **The agent refuses the chosen mode for a new chat**: the chat counts as being in the mode it reports. The host tries the chosen one again at the next turn. Until then `asks.ownModeNotSet` says so for `allowAll`, and a turn that must ask is refused.
- **The mode chosen for the member is removed**: the chat goes back to the mode it had before that choice, for `allowAll`, or to the mode above, for `ask`. A removed choice never comes back.
- **A mode picked in the chat itself**: a stricter one stays. A looser one lasts until the next turn of a member that asks; to keep it, choose it for the member. No client says so in the chat yet.

A turn that runs, what is steered into it, and the work an agent goes on with after its turn keep the mode they started in.

The host keeps which mode it set and which one the chat had before in `crew-modes.json` in its data dir, also the one from before the mode chosen for the member, for the home chats of current members. Without the file a chat stays as strict as it is.

A turn that must ask is refused, and nothing is sent or recorded, in these cases:

- The agent has no mode that asks at least for some things. This holds for an OpenCode older than 2.6, whatever mode is chosen.
- The chat is in a mode that never asks, and the host cannot tell whether another one that it offers does.
- The agent does not take the mode within 10 seconds, or then reports that it is in a looser one, or in one the host does not know.
- The chat reports an option that turns every question off, such as `auto_approve` of Cline, also when that option was chosen for the member. The message then says to turn it off in the member's settings too.
- The modes cannot be read.
- An option that turns every question off comes on when the host sets the mode.
- Claude's session has to be reopened with ask rules, and it still runs something or does not reopen (see [Claude's own settings](#claudes-own-settings)).

A chat whose record names no modes still runs: some agents offer none. The host then does not say how much it asks. Who hears about a refusal:

- `send_prompt`, `crew_idea_start` and `crew_routine_ask` answer `CREW_CANNOT_ASK_FIRST` with a message for the user.
- A turn in a group and a routine fail with the reason `cannot_ask_first`. For a group's turn that a person began, by a message or by letting the members go on after the hand-off limit, that reason is all: the member's chat gets no message, so the client says it at the turn.
- When the host started the turn (a routine, a group's turn that a hand-off, its answers or the hand-off limit began, a continuation after an account move, a sub-agent wake), when it was an edited draft, or when the connection that sent it is gone, the chat gets an `acp:agent_error` with that message.
- The updates of a refused wake are kept. The host sends them after the chat's next turn, or when another sub-agent of the chat reports.
- An edited draft is not given up when the reason may pass: the agent did not switch, its modes could not be read, or Claude's session was not reopened. The chat hears it once and the host tries again, at least once a minute, for the 24 hours an edit has.

`asks` in the Crew view:

```json
{
  "members": { "ana": { "level": "some", "mode": "acceptEdits", "hooksOff": true } },
  "agents": {
    "claude-acp": { "level": "some", "mode": "default", "hooksOff": true },
    "kilo": { "level": "first", "mode": "ask", "readOnly": true },
    "opencode": { "level": "never", "mode": "build" }
  },
  "groups": {
    "ops": {
      "ana": { "level": "some", "mode": "default", "hooksOff": true },
      "dev": { "level": "some", "mode": "ask", "readOnly": true }
    }
  },
  "ownModeNotSet": { "ben": { "mode": "default", "wanted": "bypassPermissions" } },
  "hooksStillOff": ["ben"]
}
```

- `level` is `first` (it asks before it changes anything), `some` (it changes some things unasked, or only its own word says that it asks first) or `never`. What the user allowed in the agent's own settings still runs unasked in every mode, except on Claude (see [Claude's own settings](#claudes-own-settings)).
- `readOnly` means the agent only answers or plans in this mode. It changes nothing, also when the user agrees. It is left out where only the agent's own word says so. It follows from the agent and the mode, not from the mode's name.
- `hooksOff` means that the hooks from the user's own Claude settings do not run in a chat that asks, also hooks that refuse a command. Tell the user where they choose to be asked, and in such a chat. It is `true` or left out, and depends on the agent, not on the mode: when `agents` has it, it also holds for a member of that agent that is on `ask` and not in `members`. It says nothing about the member's turns on `allowAll`, where the hooks run.
- `hooksStillOff` holds the ids of members on `allowAll` whose own turns run without those hooks for now: their chat asked before and could not be opened again, mostly because something it started still runs. The host tries again at each turn. It is left out when there is none.
- `members` holds the members whose `approvals` is `ask`, by id: what the last turn showed, or before one since the host started, what the member's settings say. A member that is not there but is set to `ask` is not known: do not say that it asks.
- `agents` holds what a new member with no mode chosen gets, by the agent's registry id without `acp-registry:`. `never` there means that its turns are refused. An agent that is not there is not known.
- `groups` holds, by group id and member id, how much each member asks in the turns of a group whose `approvals` is `ask`, also a member that is on `allowAll` itself. A group on `allowAll` is not there. A member that is not there is not known: do not say that it asks. `never` means that the group's turns of that member are refused. `readOnly` is set here also where only the agent's own word says so: the member only answers in that group.
- `ownModeNotSet` holds the members on `allowAll` whose chat did not get the member's own mode back. `mode` is the mode the chat stays in (left out when not known), `wanted` the one it should have. It is left out when there is none.
- A host without `asks` does not set the mode, so on it "Ask me first" is not a promise. On a host without `asks.groups` the same holds for groups.

#### Claude's own settings

Claude asks the host only when it decides to ask. What the user allowed in Claude's own settings files (an allow rule, a hook that allows, a command in Claude's sandbox) runs without a request, so the host cannot ask the user, apply an approval rule or refuse.

For a chat that has to ask, the host therefore sends ask rules in `_meta.claudeCode.options.settings`, the same on `session/new`, `session/load` and `session/resume`. They cover commands, web pages and searches, apps, tools that publish, send or remove something (`Artifact`, `Projects`, `ClaudeDesign`, `SendMessage`, `SendUserFile`, `SendFeedback`, `ShareOnboardingGuide`, `RemoteTrigger`, `ExitWorktree`), workflows and, unless the mode is `acceptEdits` or `auto`, edits of files. In Claude an ask rule wins over an allow rule and over a hook that allows the call. A `PermissionRequest` hook could still answer the question before the user does, so the user's hooks do not run in these chats. The user's instructions, skills, apps and rules that refuse still count, and the user's sandbox stays on. The CI job "Claude asks first" checks this with the pinned Claude adapter, and fails when Claude offers a tool that nobody has judged yet. Once a week it also runs the newest adapter, for information.

- **Who gets them**: a chat of a member whose `approvals` is `ask`, the chat of any member for a turn of a group whose `approvals` is `ask`, and a sub-agent started with `subagent_start` in the work of such a group. The same goes for work a member began [by itself](#act). A member's chat that is reopened while the host cannot tell what its work is for gets them too. A chat that is no member's is opened as before.
- **Timers**: every chat of a member, also one on "Just do it", and the sub-agents it starts with `subagent_start` are opened without Claude's own timers (`CronCreate`, `ScheduleWakeup`, `/loop`). Work a timer starts later would count for the newest turn of the chat, whoever set it. Timers that were set before do not go off there either, also saved ones. A member uses routines.
- **The mode `auto`**: Claude judges its own calls there, but an ask rule still wins, so commands, web pages and apps ask. Edits in the folder of the chat run unasked, as in `acceptEdits`.
- **What it costs**: Claude asks before every command, also one that only reads, such as `ls`. An approval rule of the member can answer. No hook of the user runs, also none that would refuse a call.
- **The rule changes while the chat is open**: Claude reads the rules only when a session starts. Before the next turn that has to ask, the host reopens the session in place with the new rules, and sets its model and other options again. The history stays. This also goes for a change from `acceptEdits` to `default`: an edit that the user allowed in Claude's own settings would run unasked otherwise, and the host cannot see whether there is such a rule. When something the agent started still runs in the background, a reopen would stop it, so the turn is refused with `CREW_CANNOT_ASK_FIRST` until that is done. The message names up to three running commands, says when a sub-agent runs, and tells the user to wait or to use "Reload this chat". The same code comes when Claude does not reopen the session; the next turn then reopens it whatever it needs. It also comes while the chat is being closed, while another agent opens it, or while an earlier reopen, of a turn that was stopped, is still on its way.
- **Back to "Just do it"**: the user's hooks must run there, so the chat of such a member is opened without ask rules, also when the member is in a group that asks, and goes back to that before its next own turn. When that is not possible, the turn runs all the same, the host answers the requests itself, and `asks.hooksStillOff` says so.
- **What a change costs**: a member on "Just do it" that takes turns with a group that asks is reopened at each change, once before the group's turn and once before its own. Claude starts a new process for it, the user's `SessionStart` hooks run again when hooks run, and apps connect again. The conversation, the model, the mode and the options stay.
- **A sub-agent** started before the group asked is not reopened. It gets no work of that group; the member has to start a new one.

Not covered: hooks that the administrator of the machine set in Claude's managed settings, edits of files in the modes `acceptEdits` and `auto`, and other agents, whose own settings may also allow things unasked and which may have timers.

#### Groups that ask first

A group whose `approvals` is `ask` overrules the member's own setting for the work it began. The host then sets an asking mode before:

- a turn of the group;
- a turn that goes on with such a turn: a sub-agent wake, a continuation after an account move, an edited draft;
- the member's own turn (a message, an idea, a routine request or a routine) while a sub-agent that runs inside the agent (native) still works for the group, because the two share one mode;
- a turn of which the host cannot tell what it goes on with, or whose group it cannot read.

A wake for the member's own sub-agent is the member's own turn. Updates of sub-agents that work for different groups, or for a group and the member, go in one wake each.

In these turns only a mode that asks about everything counts. Another one chosen for the member, such as Claude `acceptEdits`, gives way to the agent's asking mode; an agent that has none gets the strictest one it has (`some`), and the turn is refused when that never asks. The member's own mode and choice stay saved, and come back at its next turn that is not for such a group. The refusal names the group and never tells the user to change the member's setting.

A member's home chat cannot start a worker chat: `start_chat` answers `quick_chat` there. So no part of such work goes on in a chat with a mode of its own.

A sub-agent started with `subagent_start` in such work gets an asking mode too, whatever its profile says. When it cannot, when its agent takes the switch and reports a mode that asks less, or when one of its options turns every question off, it does not start, or does not get the follow-up, and the member hears why. What counts is what its agent reports at that moment, not what the profile asked for.

While a chat, or a sub-agent started with `subagent_start`, works for such a group, a device that may not approve cannot loosen its mode (see [Devices that may not approve](#devices-that-may-not-approve)).

Not covered:

- Outside such a group, sub-agents a member starts with `subagent_start` run in the mode of their own profile.
- A native sub-agent runs in the mode of its parent unless its agent definition names another one, as Claude's agent files can (`permissionMode`). The host does not see that, so such a sub-agent may act unasked in the work of a group that asks. On Claude the [ask rules](#claudes-own-settings) hold for what a sub-agent does too.
- A member or a sub-agent whose session names no modes still runs, and the host cannot tell whether it asks.
- The host goes by what the agent reports before it answers a switch. A switch with no report, or with a late one, counts as done, and a false report can keep a member in the asking mode or hide one that asks less.
- Without the store of the groups the host cannot tell what a member's chat works for. A turn that goes on with earlier work then asks, also when that work was the member's own, and a device that may not approve cannot loosen the mode of any member's chat.
- What the member's agent does by itself after its turn, such as after a background command, counts for that turn. The host notices it only when the agent shows text or a tool call. A request of a native sub-agent that comes before that, and before the message that gave it the work, is judged by its earlier work.
- What a background command of a turn brings has no turn of its own, and the member's agent may go on with it in a later one. So while such a command runs, and until the end of the next turn after it ended, a request in that chat asks when the turn that left the command running did, whatever the running turn is for. What a sub-agent reported to that turn does not go on with the command. When the host lost what the turn was for in a restart, the request asks, and a rule that covers it lets it through, except in a chat for teammates, where the work may be one that a member began by itself. The mode is the running turn's: in one that does something unasked the agent sends the host no request for that, so there is nothing to ask about.
- When a sub-agent [reported other work](#act), the member's own requests ask. The mode of the running turn stays as it is, and the next turn takes the member's own mode. In a mode that does something unasked, such as Claude `acceptEdits`, the agent sends the host no request for that, so there is nothing to ask about.
- A request of the chat itself that reaches the host before the report is judged by the turn alone.
- A report counts until the end of the next turn. What the agent still does with it after that is judged by the turn that runs then.
- A report that the agent does not show counts only once the sub-agent ends, or not at all when the agent does not report its sub-agents. For a sub-agent started with `subagent_start` it counts when the member's chat reads the result, or gets a wake for it; not when only a sub-agent of the chat reads it.
- A wake for a sub-agent whose chat turn is not known, such as one an older host started before an update, asks, whatever the chat did since.

A client tells two of these next to the group's setting: "Ask me first" does not hold back a sub-agent whose own definition sets a mode, nor an agent that names no modes.

The host does not change an approval option other than the mode. It refuses the turn when one turns every question off, and does not notice one that only asks less.

### Headless sessions

A headless session has no chat and nobody who answers a question. The host answers its permission requests from a list of allowed tools, so that list holds only while the agent asks. Two things run in one: an `agent` step of an automation, and a [look](#crew-initiative-c8) of a crew member.

After the host selected the model, and again before each prompt, it puts the session in the best mode that asks about everything, by the same table and with the same check as for a member. The mode the agent starts in does not count. A mode that asks about some things only, or that the host does not know, is not enough here: the session has no view that could say so.

A list of allowed tools needs more than a member does: nobody reads the request, so the agent also has to name the right kind of tool in it. `acp/headless.rs` has the rule per agent, apart from the table for members.

| Agent | Mode of a headless session | Tools of a step it runs with |
| --- | --- | --- |
| Claude, Antigravity | `default`: it asks by the agent's own word | any |
| Codex | `read-only` | any, but `other` and `fetch` only together with `execute`. It runs commands that read unasked, over the whole disk, also with an empty list. The user's own Codex settings count too, see below |
| Cline | `act` | any but `other`. Its sub-agents ask about nothing, and it reports the start of one as `think` or `other` |
| Cursor, Devin | `ask`: it only answers, by the agent's own word | any but `edit` and `execute` |
| Kilo | `ask`: it edits nothing | only with `execute`, and not with `edit`. It reads, searches, fetches and runs commands that only read unasked, whatever the list says |
| nca | `plan`: it only answers | any but `edit` and `execute` |
| OpenCode | `troupe-run`, an agent of the host's own that has only the allowed tools | any. OpenCode 2.6 or later; an older one, or one whose agent is not in effect at a prompt, gets none |
| Pi | `default`, which the adapter holds to the allowed tools | any. Pi 0.99 or later with Node.js; without them none |
| Goose | none | none. It reports every tool as `other`, a command too, and does not ask about what was always allowed in an earlier chat |
| GitHub Copilot | none | none |
| Another agent | the best mode whose name says that it asks (`plan`, in which it only answers, when there is no other) | any; in `plan` and `dontAsk`, any but `edit` and `execute`; none when no name says that it asks |

The agent gets no prompt either when it does not take the mode, when it then reports one that asks less, or when an option turns every question off, before the switch or after it. The step then fails with `agent_failed: the agent did not get the work, because it may use tools without asking: …` and the cause, or with `agent_failed: the agent did not get the work, because it only answers in its <mode> mode, …`, which names the tools to turn off; a look fails with `agent_cannot_ask`. An agent whose session names no modes runs as it is, and the host cannot tell whether it asks. An agent added by hand is judged by the names of its modes only, also when it is one of the agents above.

Codex settings that count in every step, whatever its list says, also with no tools:

- **Commands allowed for good** ("Don't ask again for commands that start with…", `rules/*.rules` in the Codex home). They run unasked, outside the sandbox and with network access, so one such as `curl` can send files out.
- **MCP servers in the user's `config.toml`.** They load beside those of the step, so an empty `mcp_servers` does not mean that there are none. A tool that its server marks as read-only (`readOnlyHint`) runs unasked, and so does one the user always allowed, which Codex stores in the same file (`approval_mode = "approve"`).
- **The project's own `.codex` folder**, with its rules and servers. codex-acp trusts a folder for the session unless a trust level is recorded for it.

Codex has a web search of its own that is on by default and never asks. With a ChatGPT login it also loads the apps connected to that account, and their tools follow the same rule as those of an MCP server. Without `execute` the host turns both off: it starts codex-acp with `"web_search": "disabled"` and `"features": {"apps": false, "connectors": false}` (one switch, under its new and its old name) in the JSON of `CODEX_CONFIG`, and keeps the rest of that value. It counts above the user's and the project's Codex config, but not above a managed config of the old kind (`managed_config.toml`). A value that is not a JSON object, or whose `features` is not one, fails the step before the agent starts. With `execute` the search and the apps are as the user has them. That goes for `fetch` too, which Codex gets only together with `execute`. Only headless sessions start this way.

Claude gets no [ask rules](#claudes-own-settings) here and needs none. A headless session loads none of the user's or the project's Claude settings files, so nothing that was allowed there, no hook and no sandbox lets a tool run unasked, and of its built-in tools Claude has only those on the list. What the administrator of the machine set in Claude's managed settings still counts, also an allow rule.

### Crew approvals (B9)

These host commands use the existing `/ws` request/reply envelopes on both
carriers. They are shared by desktop, shared-live, standalone and Rune clients.
Read commands require View access. All five mutations require Write access and
a valid envelope `command_id` (the client API calls it `commandId`); replay uses the command ledger.

| Request | Payload | Reply payload |
| --- | --- | --- |
| `crew_requests` | `{}` | `{requests: ApprovalRequest[]}` |
| `crew_request_edit` | `{requestId, text}` | `{requests: ApprovalRequest[]}` |
| `crew_request_check` | `{requestId}` | `{requests: ApprovalRequest[]}` |
| `crew_rules` | `{}` | `{rules: ApprovalRule[]}` |
| `crew_rule_set_enabled` | `{ruleId, enabled}` | `{rules: ApprovalRule[]}` |
| `crew_rule_delete` | `{ruleId}` | `{rules: ApprovalRule[]}` |
| `crew_rule_from_request` | `{requestId, label?}` | `{rule: ApprovalRule}` |
| `crew_always_asks` | `{}` | `[{id, label}]` |
| `crew_addresses` | `{query?, after?}` | `{addresses: KnownAddress[], total, next?}` |
| `crew_address_forget` | `{address, undone?}` | `{total}` |

`watch {watch:"crew", scope:"requests"}` sends the same `{requests}` as its
initial state and each replacement delta, with the existing watch revisions.
Changes publish only at permission lifecycle boundaries. Scope `routines` is
described under Crew routines, `initiative` under Crew initiative, `skills` under
[What a member knows how to do](#what-a-member-knows-how-to-do), `remembered` under
[What a member remembers](#what-a-member-remembers), `made` under
[What a member made](#what-a-member-made), `works` under
[Work until it is done](#work-until-it-is-done), and `messenger` under
[Writing with the crew from a messenger](#writing-with-the-crew-from-a-messenger). The unscoped `crew`
watch continues to publish the Crew view, now schema 2 with `rules` in
`crew.json`. Version 1 records load with an empty rules list.

Using a rule changes its `uses` and `lastUsedAt` in memory and publishes nothing.
`crew_rules` answers the counts of this moment; the Crew view has those of its last
published change. The host saves them with the next change of the crew, else at most
every 30 seconds, and when it stops; a crash loses the uses since the last save. The
entry of each automatic decision in `crew-requests.json` is still written before the
agent gets its answer, and without it the user is asked. A request that offers no
`allow_once` option is never decided for the user: it is asked, and no use is counted.

`ApprovalRequest` has `requestId`, `agentId`, `sessionId` (chat root), optional
`turnId`, nullable `memberId`, `createdAt` (epoch ms), `toolCallId`, nullable `kind`, `title`, nullable
`toolName`, nullable `mcpServer`, ACP `options`, `preview`, nullable `draft`,
optional `before` and `alsoChanged` (the earlier draft, see below),
nullable `alwaysAsks`, optional `ruleId` (the rule that allowed an `auto_allowed` one; absent when
the member's own setting did, and from older hosts), optional `unseen` (the talk with words from the
messenger that it waits for a look at), `state`, and nullable
`answer`, and optional `resolvedAt` (expiry/answer ordering time). State is `pending | answered | expired | auto_allowed`. Answer is
`{optionId: string|null, at, deviceId: string|null, deviceName: string|null,
edited: boolean, checkAt?: number, followUp?: "queued" | "delivered" | "not_delivered"}`; `checkAt`
is when the member was asked to look again, only with a no, and `followUp` is present only on
edits and checks.
The call of an app's tool has the same `toolName` (`mcp__<server>__<tool>`), `mcpServer` and
`kind` (`other`) whichever agent makes it. Codex's adapter reports it as `execute`, with
`{server, tool, arguments}` as its input, and the host knows it by `_meta.is_mcp_tool_call`. Its
permission request has no input, so for a crew member the host puts the arguments of the call into
`toolCall.rawInput` of `acp:permission_request`, unless they were too long to keep whole. When
two calls of one app run at once, that adapter can't tell which one its request is for: then
`toolName` and `mcpServer` are null, `title` is Codex's own question, and `findings` says that
nobody could read it.
A pending request may also have `findings`, `moreFindings`, `people`, `needsScreen`, `canCheck`
and `lookedAgain`: what is strange in it. Each is left out when it says nothing, and all are gone with the answer. They are
never saved and never logged. `findings` holds at most 8 of `{kind, about, value?, says}`, the
most important first: `kind` is `alike | elsewhere | link | account | amount | new | short |
unread`, `about` (what to look at) is `to | words | amount | all`, `value` is the address, link or
amount as it stands in the request, absent when there are several or it may be a secret, and `says`
is the whole sentence for the person. Show `says` unchanged, also for a `kind` you do not know.
`unread` with `all` stands alone: the host no longer has what the call was asked with, so it can't
say what is in it.
`moreFindings` counts those that had no room, and `people` how many get it when the host could
count them. `needsScreen: true` means that a yes counts only where the whole card is seen, not
from a notification, a messenger or an MCP client of the host. It is there for findings and for
files that have to be looked at. A request without `findings` was not found to be safe, so
never say that it was checked.
`canCheck: true` means that `crew_request_check` can be sent for it: it has a finding, a member and
an answer that refuses it once. It is absent when the member looked at every one of its findings
before in this chat; `lookedAgain` is then the sentence that says so ("Mia looked again and still
uses it."), to show unchanged. The host knows that until it stops. An older host sends neither.

The host looks before it tells anybody of the request, in what the call itself has as arguments,
or in those of its last update when the request has none. For that it keeps the arguments of the
newest 16 calls of a driver in memory, each up to 256 KB of text. It compares with what the user
wrote, what something was allowed to go to, and what the member's tools gave. It opens no address
and asks no service. Commands, reads and calls that go to nobody are not looked into. When
looking fails, the request goes on as if nothing was found, and every other guard still counts.
A yes makes known what was in the request, also one that a rule or the member's setting gave.
A no teaches nothing.
`title` is redacted before it is stored and capped at 200 characters: a
command (`Bash` or kind `execute`) keeps only its leading command words
(`git push …`); elsewhere URL credentials, URL query strings, token-like
words, `name=value` pairs with secret-like names and the word after
`Bearer`/`Basic`/`Token` become `[redacted]`. A command that lost anything, the
folder of its program too, ends in `…`. A rule created without a label
uses this redacted title. `preview` is empty without an input, else JSON with the
shape of it and never a word: for an object a list of `{fieldBytes, value}`, where
a text reads `[text: N bytes]`, then `{"…": "N more fields"}` for those that did not
fit, then `{"hidden": N}` for the fields left out because their name sounds like a
credential. It counts the fields of the input itself: inside a field, one with such a name is
left out without a word, so say that everything is shown only when every field is text.
Hosts older than that last entry leave those out and say nothing, so
without it a client must not claim that it shows everything. Device identity comes from the authenticated principal and
name from the host registry. Answers without device identity remain supported.
The list contains pending entries first, then at most 50 resolved entries,
newest first. The separate schema 1 `crew-requests.json` ledger is readable by
its owner only (Unix mode `0600`), uses atomic
replacement and keeps resolved entries for 7 days, at most 500 of them (the newest 50 also
longer); boot expires pending responders.
The ledger never gates a permission card: when a write
fails the entry is kept in memory, still published to watchers, and the card is
delivered. A ledger file that cannot be parsed or has an unknown version is
moved to `crew-requests.json.corrupt-<ms>-<n>.bak`, and one that cannot be read
is moved to `crew-requests.json.unreadable-<ms>`; a fresh, writable ledger then
starts. A request whose turn ended before its entry was written is expired
right after the write. Turn cancellation, completion and driver shutdown
also expire exactly the drained request ids. When that write takes longer than
the 5 seconds a stopped turn gets to end, the turn ends first and the entry says
`pending` until the write is done; no answer can allow it any more.
Preview contains only argument shapes and sizes (never free text values), drops
obvious secret fields, and is bounded to 2048 UTF-8 bytes. It is always valid
JSON, or empty when the call reported no input. An object lists at most 12
fields; the ones left out there, or to keep the size limit, are counted by one
trailing `{"…": "N more fields"}` entry (`"1 more field"` for one).

`turnId` is the turn that began the work the agent asked in. In a group's turn and in a
hand-off it is `crew-<turn id>`, the turn's `chatTurnId`, so a client can show the request
in the group. It stays that turn:

- when the host goes on with the work in a turn of another name, after a sub-agent reported
  or after an account move;
- for what the agent still does in its chat after the turn ended, until other work begins there;
- for a sub-agent, native or `subagent_start`, that was started in the turn, whatever the
  chat does by then. When the member is let go meanwhile, one of a group that asks keeps
  asking, also with a profile that approves everything. When it gets more to do:
  - One that works for no group counts from then on for the turn that gives it more, when that
    is for a group, "Just do it" or not, or goes on with work the member began
    [by itself](#act).
  - One that works for a group or in such work keeps counting for it when the member's own
    chat gives it more.
  - A `subagent_start` one that still works for one of them takes nothing that is for another
    (`busy`).
  - A native one takes any work. The host learns who gave it from the message the agent
    reports: the chat, or another sub-agent, also one that did not start it.
    - One that still runs may do both, so it asks while any of its works asks. Each is judged
      when a request comes, so a change of a group's `approvals` counts at once. `turnId` is
      that of the stricter work when the message came: work begun alone or that the host cannot
      place, then a group that asks, then the rest.
    - One that runs again after it was done counts for the work of the sender, unless it would
      then no longer ask.
    - When the agent names no sender, the host goes by the chat and by the sub-agent that
      started this one, and the stricter of the two counts. The same goes for one the host lost
      sight of while it worked, together with what it did until then. So it may ask once too
      often.
    - Claude does not report a message to a sub-agent that still runs, but shows the call that
      sent it. When that names no sub-agent by its id, or one that the host does not know, it
      counts for each one that is not known to be done, and for the chat.
    - One that a `subagent_start` one started counts for the work of that one.
    - None of this changes whom the sender works for.
  - A `subagent_start` one that was done counts for the turn that gives it more, whatever that
    is for;
- in the turn that delivers an edited draft (`crew_request_edit`) or asks to look again
  (`crew_request_check`).

A request of a native sub-agent can reach the host before the message that gave it the work.
So it also asks while the chat runs a turn that asks, or while another native sub-agent of the
chat works in one, whatever its own work is. Work begun alone is judged as such there too. The
`turnId` stays that of its own work.

A sub-agent of the chat may report work that is not for the turn the chat runs, and the chat
may go on with it. So the chat's own requests ask too, from such a report on, while any work
that was reported asks. A report is a message to the chat, the end of a native sub-agent, also
one whose end the host only assumes, or the result of a `subagent_start` one that the chat
reads. This holds for the rest of that turn, for what the agent does by itself after it, and
for the next turn, because the agent may hear of an end only then. The `turnId` stays that of
the chat's turn. What the chat gives a sub-agent meanwhile is judged in the same way. A report
of the member's own work, or of a group on "Just do it", adds no question.

`permission_request` keeps the id of the turn the chat runs. When the host restarted since
the work began, `turnId` names the turn that goes on with it, which is no group's.
It is left out when the host knows of no turn, and by older hosts.

`entryId` is the id of the group's entry that shows the request, when that is not the one of
`turnId`: what a member asks in late work (`follows`) stands at the entry of that work. It is
left out otherwise, after a restart, for what was resolved a while ago, and by older hosts. Go
by `turnId` then.

`draft` is the exact message a member's tool is about to send, or `null`. It is
never redacted and never cut, so a client may seed an editor with it as it is.
It is set only when all of these hold; when the host is unsure it is `null`:

- The request belongs to a member (`memberId`; this includes the member's
  sub-agents) and is `pending`. Other chats and auto-allowed calls have none.
- The tool's kind is `other` or `fetch`, and its name says it sends a message:
  a word such as `send`, `reply`, `post`, or `add`/`create` with `comment` or
  `message`. Names that also delete, write files, run commands, type, fill a
  form, or read or update something are excluded, and so are tools of browser,
  terminal and file apps. Agents report `other` for every MCP tool, so the kind
  alone says nothing. An agent that reports no tool name gets no drafts.
- The permission request itself carries the input. Text from earlier streamed
  updates of the call is never used, because it can be partial.
- The input has a nonblank text field named `text`, `body`, `message`, `content`,
  `reply`, `caption` or `comment`, in that order, at the top level and then one
  level deep. Text beside a file path (`path`, `file`, `filename`, `filepath`,
  `uri`) counts only for a comment or review tool, and `content` never does.
- The text is at most 8192 UTF-8 bytes (the edit limit) and a check finds nothing
  in it that looks like a credential.
- All pending drafts together stay within 64 KiB as JSON; a request that would
  go over it has none.

`draft` lives in host memory only. It is never written to the ledger, is no longer
sent when the request is answered or expires, and is gone after a restart. The host
keeps the text of the last 50 requests to compare the next one with, and forgets those
of a chat that is deleted. It is sent
only in the `requests` scope of the crew watch and in the replies that return
`{requests}`, both of which need View access. It is never logged, and push
notifications never include it.

`before` stands beside `draft` when the host is sure that the person had an earlier version of this
same message before them. It is what they last saw or wrote of it, exact as `draft` is, and an older
host never sends it. All of these hold:

- Both requests are from the same chat, use the same tool, and go to the same place. The same place
  means the same people, accounts, channel, thread or message that is answered. When the call names
  none, as a public post does, nothing besides the words and the files may differ.
- The earlier one was refused on its card, at most 24 hours ago. One that ran out was perhaps never
  read, and one refused from a notification, a messenger or an MCP client was not read there, so
  neither counts. One that was let through is done, and what comes later is another message.
- It is the same message: the request is of the turn that hands over the person's edit or asks to
  look again, or at least half of its words were in the earlier one. When that is true of two
  earlier ones, there is no `before`.

After an edit `before` is the person's own version. `alsoChanged: true` means that something besides
the words differs too, such as the subject, a time or the name of a file. It is left out otherwise,
and says nothing of a file that has the same name and other contents.

`before` is as private as `draft`: in memory, never in the ledger, never logged, not sent any more
after the answer, and gone after a restart. No text that may hold a secret is one. All of them together
stay within 32 KiB as JSON. Which words are new is worked out by the client, with `changed` of
`crates/troupe-crew-words`, which the host uses for the last point of the list too.

`alwaysAsks` is the `crew_always_asks` id of the guard that sent the request to
the user, or `null` when no guard fired (including requests without a member,
which the guard does not check). When several guards fire, the first of
`delete`, `payments`, `mass_messaging`, `public_posting`, `unassigned_app`, `check_first` and
`unverified` is named. `check_first` means that the request has `findings`; one that another
guard sent may have some too. `unassigned_app` means the host knows the app and the member was not
given it. When the host cannot tell (the app is not in its registry, an assigned
entry is gone or cannot be started, or the names do not match) it is
`unverified`, which also covers a missing tool, input, title or kind, a mode
switch, and a request without an allow-once option.
Hosts older than these fields omit `draft` and `alwaysAsks`.

`ApprovalRule` has `id`, `memberId`, `label`, `match: {toolName?, mcpServer?,
kind?}`, `createdAt`, nullable `createdByDevice`, `uses`, nullable `lastUsedAt`,
`enabled`, and `offered: true` when it came from a [rule offer](#rule-offers).
`unanswered: true` marks a rule that is saved, switched off, for an answer that has not
counted yet. When the host stops before it does, the rule goes at the next start. Older
hosts keep it, switched off.
At least one of toolName or mcpServer is required. All supplied match fields and
the member must match. Labels contain 1–512 UTF-8 bytes.
Rule creation from a pending request saves the rule first (or re-enables an
existing matching one) and only then answers `allow_once`; it never sends
`allow_always`. If the rule cannot be saved (`CREW_READ_ONLY`, the 1000-rule
cap, `CREW_WRITE_FAILED`) the request is not answered.

When a rule is turned on, by a request, an offer or `crew_rule_set_enabled`, the host also
answers `allow_once` to the member's requests that already wait and that the rule covers,
by every check a new request passes: one that names an `alwaysAsks` guard, or that is not
harmless in work the member began by itself, goes on waiting. Each becomes `auto_allowed`
with the rule's id in `ruleId`, and clients get `acp:permission_resolved` for it. The reply
does not wait for that.

Editing requires nonblank text of at most 8192 UTF-8 bytes and a pending id.
It answers `reject_once` (or cancel), records `edited:true`, then queues a user
follow-up through shared prompt admission on the same chat with the exact prefix
`Use this version instead of what you drafted:\n\n`, with `followUp:"queued"`.
The host keeps trying for 24 hours after the answer while the chat is busy, has no
running agent, moves to another account or refuses the turn, and sends the edits of one chat in the order they
were answered. The edit of a group's draft goes to the chat that wrote the draft, and what
comes of it is a late entry in the group. A turn that a group or a routine starts in the same chat waits for
the edit, unless the chat refused it. The outcome is recorded as
`followUp:"delivered"` once the chat took the message, or `"not_delivered"` when the
24 hours are over or the chat was deleted. It gives an edit up at once, and says so in the
chat, when the member cannot ask first and that does not pass by itself (see
[Members that ask first](#members-that-ask-first)) or when someone stops the chat before
the agent got the message.
While it is queued the text is kept in `crew-requests.json`, never in a reply or a
watch, and it is removed with the outcome. After a host restart the host sends it
when the chat is open again, under the same turn id, so a chat that already took it
does not run it twice; it does not open the chat for it. A text that looks like it
holds a credential is sent too, but never written to disk, so after a restart that
edit is `not_delivered`. The same goes for an edit whose text could not be saved,
for example on a full disk: it is queued and sent, but a restart before the next
successful save loses it. An edit whose chat no longer exists at start is
`not_delivered` as well. A copy of an unreadable `crew-requests.json` that the host
set aside is removed after 24 hours when it holds edited text or cannot be read, also
while the host keeps running. Unknown or
non-pending ids and invalid fields return `VALIDATION_ERROR`.

A check (`crew_request_check`) goes the way of an edit, with other words. In this order the host
saves that it is wanted, answers `reject_once`, and queues the turn. So one no and one turn come of
it, also when two devices press, when the request is refused elsewhere in that moment, or when the
host stops between two of the steps: once it is saved, whatever ends the wait but a yes is the no
of the check, and gets `checkAt` and `followUp:"queued"`. After a yes that came first there is no
turn, and the command fails. The turn names what to look at ("the address
orders@roaster-pay.example"), never a known address, a rule or that the host looks for such things,
and tells the member not to send it in another way. The chat shows it as the user's message,
"Check this first: ...". The host does not count its words as something the user wrote, so the same
address is new the next time too. `crew-requests.json` gets the kinds of the things alone ("the
address"), and after a restart the turn says no more. The turn's id is
`crew-edit-<requestId>~<checkAt>`; a client must not send that message again as the user's own.
Only a check that is `not_delivered` can be sent for again: it gets a new `checkAt` and a new turn.
In a group or a hand-off the answer comes back where the request was made, as with an edit. It is
refused when the member is not in the crew any more.

Host auto-approval checks the fixed guard before rules and member AllowAll.
Deletes (see below), unassigned MCP apps, payment tools or titles (tool name or original,
unredacted title containing pay, payment, payout, refund, charge, invoice,
checkout, subscription, transfer, purchase, billing or send_money, also in the path
that a tool for a whole app takes: `stripe_api_write` with `/v1/refunds`), more than
ten recipients, public posts (see below), something that is new or looks wrong
(`check_first`), missing tool, input, title or kind,
mode switches, and missing allow-once options always reach the user. Recipients are summed across the
list fields of one object (`to`, `cc`, `bcc`, `recipients*`, `emails`,
`phone_numbers`, `users`, `members`, `contacts`, `attendees`, `participants`,
`channels` and similar, any case), counting array items and comma- or
semicolon-separated entries. Kind `other` is auto-allowed only by a rule whose
`match.kind` is `other`, or by member AllowAll. The guard also applies to a
member's sub-agent children (native or `subagent_start`): the member is resolved
through the child's chat, its parent session and its root chat.

A group's `approvals: "ask"` holds for all work its turns begin (see `turnId`): a member
with `allowAll` then asks too, also after an account move, once the turn is over, and in
the sub-agents it started there, while the user talks to the member about something else.
It asks as well when the host does not know what began the work, when it cannot read what
the group says, and when the request behind an edited draft is gone. A saved rule still
allows what it matches. `allowAll` on a group changes nothing, so a member that asks still
asks. The host judges only what an agent asks about, so it also keeps the agent in a mode
that asks (see [Groups that ask first](#groups-that-ask-first)). Two limits:

- What the agent does in its own chat counts for the newest work there. A background command
  a group's turn left running follows the user's own turn once the user writes to the member.
- Outside a group nobody asks for others: a member that asks can hand work to a teammate on
  `allowAll`, which then acts without asking. `canAsk` of the member says whom it may ask.
  The same holds in a group on `allowAll`, where every member may ask every other one and
  `canAsk` does not count.

Eight of the host's own MCP tools, `crew_hand_off`, `crew_until_done`, `crew_routine_propose`,
`crew_look_back`, `crew_projects`, `crew_skill_read`, `crew_skill_save` and `crew_note_change`, are allowed once without the user,
before the guard, and leave no entry in `crew_requests`. Each checks the member itself, and the
work the first three start is judged again. This needs an
allow-once option and a call the host can place at its own server, which only Claude's
adapter lets it do: `_meta.claudeCode` of the request has the `toolName`
`mcp__troupe__<tool>` and the `mcpServer` `{name: "troupe", source: "dynamic"}`, a server the
client gave the session. One of that name from the user's own Claude settings has another
source and asks. On every other agent the host answers the eight tools as it answers every
tool. The name `troupe` is the host's: a server a client or the user's list gives under it is
left out of the session.

Some agents decide by a tool's marks (its MCP `annotations`) whether they ask at all. In a
mode that asks, Codex asks for a tool without `readOnlyHint: true` unless both
`destructiveHint` and `openWorldHint` are `false`. So the host marks its own tools for what
they do. A test holds the marks of each one and names what it touches
(`host_mcp/child/tool_marks_tests.rs`):

- `start_chat`, `send_to_chat`, `subagent_start`, `subagent_send`, `subagent_task_create`,
  `subagent_stop` and `subagent_task_cancel` reach another agent and `mcp_install` brings in a
  server, so they are open-world and Codex asks. In its `agent` mode, where new chats start, its
  own reviewer answers instead of the user and can refuse the call. `agent-full-access` asks for
  nothing. The MCP server other AI apps connect to marks `start_thread`, `send_to_thread`,
  `cancel_thread` and `respond_approval` the same way.
- Three tools reach another agent too, but stay closed, so Codex does not ask. `crew_hand_off`:
  the host decides about each hand-off itself, by the limits and by whom the member may ask, and
  the teammate's own setting and its group's say whether the work asks. `message_parent`: it
  talks inside work the user allowed when it started, and a question would hold up a sub-agent
  nobody watches. `subagent_answer`: it answers a sub-agent this agent started, and the user has
  the same question on a card.
- `crew_look_back`, `crew_projects` and `crew_skill_read` only read, so Codex does not ask for them either.
- `crew_until_done` is closed: it changes a card in the member's own chat, and only the user's
  words or a press let the member go on.
- `crew_note_change` is closed: it changes one line of the member's own notes, keeps what the
  user wrote, and the user sees the change under the answer and can take it back.
- `crew_skill_save` is closed: it changes nothing but the member's own skills, and the user sees
  each change and can take it back.
- `crew_routine_propose` is closed, so Codex does not ask for it: the routine does not run
  until the user turns it on.
- The canvas tools other than `export` are closed. So the host refuses what would reach past the
  canvas through `run_command`, `batch` or `key` (`host_mcp/canvas_policy.rs`). An export with a
  `path` goes through the `export` tool, which is destructive because it can replace a file.

A call is a delete when its kind is `delete`, or its tool name says so: a verb
such as `delete`, `remove`, `trash`, `purge`, `clear`, `empty` or `discard`,
`cancel` with an event or a message, or a move to the trash or to deleted items.
Taking a mark off something (`remove_label`, `remove_reaction`), listing or
restoring from the trash, `undelete`, and drag and drop are not deletes. An
ambiguous name such as `delete_label` asks. The same check reads the arguments
of generic tools, but only fields that hold an action or a tool name (`action`,
`operation`, `method`, `tool`, `tool_name`, `tool_slug`, `function` and similar,
at any depth, and `name` beside `arguments`), never free text.
The host cannot recognize a delete that shows only elsewhere: in SQL, code or
plain-language instructions, in arguments sent as a JSON string, in other fields
(adding a `TRASH` label, `{"deleted": true}`), in an update that blanks the
content, or in a tool or action whose name does not say it.

A call posts publicly when its tool name, or an action in the arguments of a
generic tool, says it publishes to an audience: `publish`, a new post, tweet or
reel (`create_post`, `LINKEDIN_CREATE_POST`), or `post`/`share` of an update,
status or story. An action is read together with the tool's name: `manage_posts`
with `{action: "create"}`. A name with several operations asks when one of them
posts (`create_post_and_send_message`). A message to a person, a channel or a
thread, a comment, an HTTP `post_request`, a draft, and reading or removing a post
are not public posts.

When the tool's name or its MCP server names a public network (LinkedIn, YouTube,
Reddit and similar), it is the other way around: every call counts as a public
post unless it is clearly a read or a direct message. A read starts with a word
such as `get`, `list` or `search` and has no posting word. So a comment, a draft,
a like and an unknown name ask there too, and so does `manage` without an action
or with any action but a read or a direct message. An action does not excuse a
tool whose name says something else (`reply` with `{action: "get"}`). The host
cannot recognize a post on a network it does not know whose name does not say it.

Guard summaries are cached under the original ACP session before child traffic
is re-addressed to its root. Sparse requests also recover their title and
redacted preview from this cache. Context is released with child routes and
limited to 4096 calls per driver; evicted context requires confirmation.
MCP assignment checks resolve stored registry ids
and aliases to the server names exposed to the agent.
The public-posting category is role guidance; its general semantics cannot be
recognized reliably by the host. `crew_always_asks` exposes the seven fixed
categories and their settings labels. Ordinary answers continue through
`respond_permission` and its existing first-response-wins rendezvous.

#### The files a request would send

A pending request whose call sends or posts may have `files`, at most 10 of
`{id, name, kind, state, size?, changed?, at?}`, and `moreFiles` for how many had no room. They are
never saved and never logged, and gone with the answer. An older host sends neither.

- `kind` is `picture | pdf | file`. `name` is a label without folders. Paths and addresses that the
  call has for the file and that the name does not tell stand behind it: `menu.png
  (/home/mia/menu.png, https://kopiarunika.example/a.png)`.
- `state` is `reading` (the host still looks), `ready` (there is a copy to show), `unreadable` (it
  is missing, closed to clients, no picture although the call says so, given as a number from an
  earlier upload, there was no room for a copy, or the call has two places for it or the file itself
  beside a place, so nobody knows which one the app takes), `online` (its address is on the internet, where
  the host does not look), `tooBig` (over 10 MB) or `nameOnly` (no picture and no PDF, or not known
  to be one).
- `at` is the path or address as the call has it, for `unreadable`, `online` and `tooBig`. It is
  absent when it may hold a secret. Show it; never send it to the host.
- `changed: true` means that it is not the file that was shown first.

`GET /fs/request-file?request=<requestId>&file=<fileId>` answers the bytes of one that is `ready`,
with `offset` and `length` as in `GET /fs/raw`, behind the same sign-in, for view-only devices too.
What is served is the host's own copy, and only while the request waits. A PDF comes with
`Content-Disposition: attachment`. The copies hold 40 MB together, and none outlives the host.

A yes counts for the files that were shown. The host reads those that are `ready` again before it
takes the answer. Those that are `tooBig` or `nameOnly` and have a `size` it tells from another file
by their size and the time they were written:

- Another file: `CREW_FILE_CHANGED`. The request still waits and shows the new file under a new
  `id`. The third time the file is `unreadable`.
- A file that cannot be read any more, or not within 3 seconds: `CREW_FILE_UNREADABLE`. The request
  still waits and the file is `unreadable`.
- The next yes to an `unreadable` file counts, and one to an `online` file does at once. While a file is `reading` a
  yes counts too.

`seenFiles` has the ids of all `files` on the card that was answered. When the request has others by
now, because another device's yes brought them, the yes is `CREW_FILE_CHANGED`. Without `seenFiles`
the host cannot tell that. A no always counts. A yes that a rule gives reads no file.

A yes from where no card is seen, to a request with `needsScreen`, is `CREW_NEEDS_SCREEN` inside the
host: a notification answers `PUSH_ANSWER_INVALID_ACTION`, and the tool of an MCP client
`answer_in_troupe`.

When the call is done the host looks once more. If a file is another one by then, the answered
request has `changedAfterYes`, a whole sentence to show unchanged ("The picture was changed after
you said yes. Check the post."). The host knows that until it stops.

#### The addresses Troupe knows

A new address is one of the things that get a request `findings`. An address is known
after the user wrote it in Troupe, or after they allowed something to it. One that they
typed in a messenger is not. `crew_addresses` lists
those of which the host has the text. It does not have it of a phone number or an
account the user only typed, which can be a code, nor of anything that looks like a
secret, so these are neither listed nor counted.

`KnownAddress` has `address`, `how: "wrote" | "went"` (the user wrote it, or something
was sent to it), `lastAt` (epoch ms), `onlyIn` with the ids of the groups it is from
when it is from nowhere else and each of them keeps to itself, and `stays: true` on a
site at which a mail address is known as well. `onlyIn` and `stays` are left out when
they say nothing. `query` finds a part of an address in any case, and the digits of a
phone number however it is written. `total` counts all listed addresses, whatever the
query. `next` is there when more follow; it goes back as `after` with the same query,
and means nothing else. An address that is used between two pages moves to the top, so a
page never has one twice, but a client can have it from an earlier page.

`crew_address_forget` takes one `address`, as the list has it, out of all the host
knows, and saves that before it answers. One that is not known is no error. A site stays
known while a mail address there is, so its row says `stays` before and the mail address
has to go too. What is taken out while the host still reads the old chats for the first
time is not learned from them again; for that the file `crew-addresses.json` keeps
hashes until that reading is done. `undone: true` puts the address back with its `how`
and its time. The host keeps what was taken out in memory only, for 10 minutes and at
most 20 of them, and drops it when a group is made or deleted; after that the answer is
`not_found`. Sent twice, either way does nothing more.

Neither request, nor an address, nor a query is in a log or in an error text. The
command ledger is in memory; it has a digest of `address` and `undone`, and the answer
`{total}`.

---

_Generated using BMAD Method `document-project` workflow_
