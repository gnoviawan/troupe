/**
 * ACP transport contract (Story 1.6): the shared error surface +
 * {@link AcpTransport} interface implemented by the multiplexed `/ws` client
 * (`./ws-transport`) and its desktop subclass over the Tauri IPC Channel
 * (`./desktop-transport`).
 */

import type { AcpAgentOverlay, AcpCatalog } from '@shared/types/acp-catalog.types'
import type {
  AntigravityAccount,
  AntigravityAccountsSnapshot,
  AntigravityAccountUsage,
  RemovedAntigravityAccount
} from '@shared/types/antigravity-accounts.types'
import type {
  ClaudeAccount,
  ClaudeAccountsSnapshot,
  ClaudeAccountUsage,
  RemovedClaudeAccount
} from '@shared/types/claude-accounts.types'
import type {
  CodexAccount,
  CodexAccountsSnapshot,
  CodexAccountUsage,
  RemovedCodexAccount
} from '@shared/types/codex-accounts.types'
import type {
  DeviceAccess,
  DevicePublic,
  DevicesForgetReply,
  DevicesListReply,
  DevicesRejectReply,
  DevicesRequestChangesReply,
  DevicesRevokeReply,
  PairingCreateReply,
  PushConfigReply,
  PushSubscribePayload,
  PushSubscribeReply,
  PushUnsubscribePayload,
  PushUnsubscribeReply,
  SteerPromptReply
} from '@shared/types/generated/protocol'
import type {
  McpCatalogIconPayload,
  McpCatalogPage,
  McpCatalogSearchRequest,
  McpCatalogStatus
} from '@shared/types/mcp-catalog.types'
import type {
  McpInstallCancelRequest,
  McpInstallCommitRequest,
  McpInstallCommitResult,
  McpInstallFormReply,
  McpInstallFormRequest,
  McpInstallPlanReply,
  McpInstallPlanRequest
} from '@shared/types/mcp-install.types'
import type { SubagentId, SubagentStopOutcome } from '@shared/types/subagent'
import type { ProjectSummary } from '@shared/types/web-projects.types'
import {
  type AddProjectPayload,
  type ChatReadMark,
  type HistoryMode,
  type PersistedSessionSummary,
  type ProjectBusyDetails,
  type SessionSnapshotEvent,
  WS_ERROR_CODES,
  type WsAgentSummary
} from '@shared/types/web-protocol.types'
import type {
  AcpRegistrySnapshot,
  AgentConfig,
  AgentId,
  AuthenticateInput,
  ContentBlock,
  InstallAcpRegistryBinaryOutcome,
  InstallAcpRegistryBinaryRequest,
  ListSessionsResponse,
  McpServer,
  McpServerConfig,
  NewSessionOutcome,
  ProbeResult,
  PromptDispatchResult,
  RegistryCheckReason,
  SessionConfigOption,
  SessionId,
  SessionReopenOutcome,
  SpawnAgentResult
} from '@/lib/acp-api'
import type { SessionPayload } from '@/lib/acp-history-persistence'
import type { AcpRuntimeAvailability } from '@/lib/agents/supported-acp-agents'
import type { CanvasGatewayClient } from './canvas-gateway-client'
import type { PendingPromptsHandler } from './pending-permissions'
import type { WatchClient } from './watch-client'

/**
 * What the user reads for a host `outcome_unknown` (the spec label): the host no
 * longer knows whether the command took effect, and will not run it again.
 */
export const OUTCOME_UNKNOWN_MESSAGE = 'Outcome unknown — check whether it took effect'

/** Thrown on WS (and mapped) failures — callers may toast `.message`. */
export class AcpTransportError extends Error {
  readonly code: string
  /**
   * The session seq at which the host's reply became visible (`visible_at`),
   * when the reply carried one. Absent on transport-local failures.
   */
  readonly visibleAt?: number
  /** The host's structured context for the code: the bound entities of a `project_busy` refusal. */
  readonly details?: ProjectBusyDetails

  constructor(code: string, message: string, visibleAt?: number, details?: ProjectBusyDetails) {
    super(code === WS_ERROR_CODES.OUTCOME_UNKNOWN ? OUTCOME_UNKNOWN_MESSAGE : message)
    this.name = 'AcpTransportError'
    this.code = code
    if (visibleAt !== undefined) this.visibleAt = visibleAt
    if (details !== undefined) this.details = details
  }
}

/**
 * Local code for "the first run of this command is still going" — the `/ws`
 * `{ receipt: "in_progress" }` payload. The command is neither accepted nor rejected: it stays pending.
 */
export const COMMAND_IN_PROGRESS_CODE = 'command_in_progress'
/**
 * Local code for a `command_accepted` verdict: the command ran, its
 * result is not retained. Resolves the command as accepted without a payload.
 */
export const COMMAND_ACCEPTED_CODE = 'command_accepted'

/** Optional trailing bag on the ledgered mutating transport methods. */
export interface CommandCallOptions {
  /**
   * Client-minted command id (AD-5): set on the frame (`/ws`) or passed as the
   * `commandId` argument (Tauri) so the host can dedupe a same-id resend.
   */
  commandId?: string
  /** Called with the host's `visible_at` session seq when the reply carries one. */
  onVisibleAt?: (visibleAt: number) => void
}

/**
 * Options for `session/load` and `session/resume`.
 * `mcpServers` carries the reopen's MCP list. It stays on this bag so a
 * normal reopen still passes command options as the fifth argument.
 */
export type ReopenCallOptions = CommandCallOptions & {
  /**
   * The MCP servers to attach on this reopen. The store defaults it to the
   * user's configured servers for every reopen (#1420); Reload this chat sends
   * an explicit list. An empty array still asks the host to attach the plan
   * server. Omitted means no client MCP list and no host plan server.
   */
  mcpServers?: McpServer[]
}

/** `visible_at` is a session seq; anything else on the wire is ignored. */
export function parseVisibleAt(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : undefined
}

export function isTransientAcpTransportError(error: unknown): error is AcpTransportError {
  return (
    error instanceof AcpTransportError &&
    (error.code === 'closed' || error.code === 'timeout' || error.code === 'agent_crashed')
  )
}

/**
 * A command failed in a way that says nothing about whether the host accepted
 * it: the socket dropped / timed out (transient), the local client refused to
 * connect (`unauthorized` — the token-halt state), the host no longer knows
 * the outcome (`outcome_unknown`) or is still running the first attempt
 * (`command_in_progress`). Such a command stays pending / pending-reconcile and
 * is never reported as rejected; only any OTHER code is an explicit host
 * rejection.
 */
export function isOutcomeUncertainError(error: unknown): error is AcpTransportError {
  return (
    isTransientAcpTransportError(error) ||
    (error instanceof AcpTransportError &&
      (error.code === WS_ERROR_CODES.UNAUTHORIZED ||
        error.code === WS_ERROR_CODES.OUTCOME_UNKNOWN ||
        error.code === COMMAND_IN_PROGRESS_CODE))
  )
}

/**
 * Story 10: coarse connection-health states for the WS channels (control
 * `/ws` and terminal `/terminal/ws` share the union). Feeds the global
 * connection-status store + StatusBar indicator. `connecting` = initial
 * connect in flight; `connected` = socket open + authed; `reconnecting` =
 * drop detected, backoff retry in progress; `disconnected` = gave up (the
 * terminal channel exhausts its retry budget; the control channel retries
 * forever and never reaches this state); `host-offline` = the host stopped on
 * purpose (`Close(1001)`): no backoff loop runs, a slow health probe or a user
 * retry decides when to reconnect.
 */
export type AcpConnectionState =
  | 'connecting'
  | 'connected'
  | 'reconnecting'
  | 'disconnected'
  /** The host closed the socket with `1001` (it stopped); no reconnect loop runs. */
  | 'host-offline'

/**
 * A session replay cursor. `lastSeq` is only meaningful against the host log
 * incarnation `logEpoch` names (`null` when the host did not report one).
 */
export interface SessionCursor {
  lastSeq: number
  logEpoch: string | null
}

/** Live idle-chat window reported by the host. */
export interface AgentIdleWindowStatus {
  secs: number
  source: 'default' | 'setting' | 'env' | 'operator'
}

/** The four ACP time limits a host lets a client set (`POST /host/acp-time-limits`). */
export type AcpTimeLimitName = 'turn' | 'turnIdle' | 'sessionNew' | 'sessionReopen'

/** One limit in force on the host. `secs` is `null` for no limit. */
export interface AcpTimeLimitStatus {
  secs: number | null
  /** `env`: an operator `TROUPE_ACP_*` variable; `setting`: a client's choice. */
  source: 'default' | 'setting' | 'env'
}

/** The ACP time limits the host uses now. */
export type AcpTimeLimitsStatus = Record<AcpTimeLimitName, AcpTimeLimitStatus>

/**
 * How the host treats a sub-agent's tool permission requests: `ask` waits
 * for the user in the chat, `allowAll` picks the request's allow-once
 * option (never allow-always).
 */
export type SubagentApprovals = 'ask' | 'allowAll'

/**
 * One sub-agent profile as stored: what `subagent_start`'s `agent` names.
 * `id` is 1 to 64 characters of `[A-Za-z0-9._:-]`, unique ignoring case;
 * an agent's default profile keeps the agent's key as its id. `agentId`
 * is the listing key of the agent it launches. `mode` and `configOptions`
 * (ACP session config option id to value) apply after the model at start.
 */
export interface SubagentProfile {
  id: string
  agentId: string
  enabled: boolean
  model: string | null
  mode: string | null
  configOptions: Record<string, string>
  approvals: SubagentApprovals
  /** Up to 1000 characters; `null` is no note. */
  description: string | null
}

/**
 * A profile in the settings view. `agentName` is `null` when its agent is
 * not installed. `implicit` marks an agent's synthesized default profile,
 * which is stored only once upserted.
 */
export interface SubagentProfileView extends SubagentProfile {
  agentName: string | null
  implicit: boolean
}

/**
 * The orchestrator's settings view (`subagent_settings_get` reply):
 * `{ enabled, maxRunning, maxDepth, profiles }`. `profiles` lists the
 * stored profiles in the user's order, then each untouched agent's
 * implicit default.
 */
export interface SubagentSettingsView {
  enabled: boolean
  maxRunning: number
  maxDepth: number
  profiles: SubagentProfileView[]
  /** @deprecated Always empty, kept for 0.5.x clients; the host drops it in 0.7.0. */
  agents?: readonly never[]
}

/**
 * A `subagent_settings_set` call: every field optional, an omitted field
 * keeps its value. Applied in order: `deleteProfiles` (idempotent), then
 * `upsertProfiles` (`previousId` renames a stored or implicit profile and
 * must exist). The reply is the new full view.
 */
export interface SubagentSettingsInput {
  enabled?: boolean
  maxRunning?: number
  maxDepth?: number
  upsertProfiles?: Array<{ previousId?: string; profile: SubagentProfile }>
  deleteProfiles?: string[]
}

/** How the empty-chat discard ended on the host. */
export type EmptySessionDelete = 'deleted' | 'kept' | 'absent'

export interface AcpTransport {
  /** Generic host `/ws` request bridge used by Troupe Connect and ensure-repo across desktop, LAN, and E2EE relay. */
  callHostWs?<T>(type: string, payload?: Record<string, unknown>): Promise<T>
  installRegistryBinary(
    request: InstallAcpRegistryBinaryRequest
  ): Promise<InstallAcpRegistryBinaryOutcome>
  /**
   * Host-owned verified-atomic install (`install_acp_agent`). Every carrier
   * sends it over `/ws`. The request is `{ agentId }` only; the host resolves
   * everything from the trusted catalog.
   */
  installAcpAgent(
    agentId: string,
    options?: CommandCallOptions
  ): Promise<InstallAcpRegistryBinaryOutcome>
  /**
   * Host-resolved ACP catalog (`list_acp_catalog`): OS/arch/runtime
   * availability plus per-agent status. `refresh` bypasses the host's TTL.
   * Failures throw {@link AcpTransportError} carrying the host's
   * SCREAMING_SNAKE_CASE code (`ACP_CATALOG_UNAVAILABLE`, `CATALOG_LOAD_FAILED`).
   */
  listCatalog(refresh?: boolean): Promise<AcpCatalog>
  /**
   * Persist the host-side catalog opt-in (`set_catalog_opt_in`) that gates the
   * CDN registry augmentation. Failures throw {@link AcpTransportError}.
   */
  setCatalogOptIn(enabled: boolean): Promise<void>
  /**
   * Troupe's registry overlay presentation (`get_acp_agent_overlay`): display
   * names, logos and brand colours. The host refreshes a copy older than an
   * hour before it answers. Failures throw {@link AcpTransportError}.
   */
  getAgentOverlay(): Promise<AcpAgentOverlay>
  /**
   * One page of the host-owned MCP catalog (`search_mcp_catalog`). Failures
   * throw {@link AcpTransportError} carrying the host's code (`VALIDATION_ERROR`).
   */
  searchMcpCatalog(request: McpCatalogSearchRequest): Promise<McpCatalogPage>
  getMcpCatalogStatus(): Promise<McpCatalogStatus>
  setMcpCatalogSync(enabled: boolean): Promise<McpCatalogStatus>
  /**
   * The MCP install flow (spine AD-5) over the `/ws` requests
   * `describe_mcp_install`, `plan_mcp_install`, `commit_mcp_install` and
   * `cancel_mcp_install`. The host binds a plan to this connection. Failures
   * throw {@link AcpTransportError} carrying the host's code
   * (`VALIDATION_ERROR`, `MCP_PLAN_*`, `MCP_CATALOG_NOT_FOUND`,
   * `MCP_IMPORT_INVALID`).
   */
  describeMcpInstall(request: McpInstallFormRequest): Promise<McpInstallFormReply>
  planMcpInstall(request: McpInstallPlanRequest): Promise<McpInstallPlanReply>
  commitMcpInstall(request: McpInstallCommitRequest): Promise<McpInstallCommitResult>
  cancelMcpInstall(request: McpInstallCancelRequest): Promise<Record<string, never>>
  getMcpCatalogIcon(name: string): Promise<McpCatalogIconPayload>
  probeRuntime(): Promise<AcpRuntimeAvailability>
  /**
   * The four ACP time-limit setters apply the choice on the host. Desktop:
   * the in-process override. Web: `POST /host/acp-time-limits`. A
   * `TROUPE_ACP_*` environment variable on the host wins over the choice.
   */
  setTurnTimeout(secs: number | null): Promise<void>
  setTurnIdleTimeout(secs: number | null): Promise<void>
  setSessionNewTimeout(secs: number | null): Promise<void>
  setSessionReopenTimeout(secs: number | null): Promise<void>
  /**
   * How long an idle agent chat stays open. `null` clears the App Preferences
   * override. The desktop command updates the live reaper. The web transport
   * ignores the call: the server window comes from its flag or env var.
   */
  setAgentIdleWindow(secs: number | null): Promise<void>
  /**
   * The window the host is using now. `source` is `env`, `operator`,
   * `setting`, or `default`.
   */
  getAgentIdleWindow(): Promise<AgentIdleWindowStatus>
  /**
   * The ACP time limits the host uses now and who set each. The desktop has
   * no server to ask, so its transport throws `unsupported`.
   */
  getTimeLimits(): Promise<AcpTimeLimitsStatus>
  /**
   * The orchestrator's sub-agent settings (`subagent_settings_get`), a read
   * every carrier shares. Failures throw {@link AcpTransportError}
   * (`unsupported` until the host lands the route).
   */
  getSubagentSettings(): Promise<SubagentSettingsView>
  /**
   * Change the sub-agent settings (`subagent_settings_set`, convergent): the
   * omitted fields keep their values; the reply is the new full view.
   */
  setSubagentSettings(input: SubagentSettingsInput): Promise<SubagentSettingsView>
  fetchRegistrySnapshot(reason: RegistryCheckReason): Promise<AcpRegistrySnapshot>
  /**
   * On-demand MCP client probe (Troupe's own rmcp client connection — NOT the
   * agent's). Stateless: takes the renderer-supplied wire config, opens a fresh
   * rmcp client, calls `initialize` + `tools/list`, then closes. Desktop↔web
   * parity: on web the probe runs on the termul-server host via
   * `POST /mcp-servers/probe`. Never logs env/header values, tokens, or
   * credentials. The probe never throws on a disconnected server — it returns
   * `ProbeResult { status: 'disconnected', error }`; only transport/parse
   * failures throw `AcpTransportError`.
   */
  probeMcpServer(server: McpServerConfig): Promise<ProbeResult>
  /** Claude Accounts of the host (ADR-0004); secret-free. */
  listClaudeAccounts(): Promise<ClaudeAccountsSnapshot>
  /** Usage of every Account; host-cached 5 min, `force` reuses reads under 60 s. */
  listClaudeUsage(force?: boolean): Promise<ClaudeAccountUsage[]>
  setDefaultClaudeAccount(accountId: string): Promise<void>
  /**
   * `null` returns the Project to the Default Account. With
   * `expectedAccountId` the host applies the choice only while the Project
   * still uses that Account. Resolves whether the choice applied.
   */
  setProjectClaudeAccount(
    projectId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean>
  /**
   * The chat's own Account; `null` makes the chat follow its Project again.
   * With `expectedAccountId` the host applies the choice only while the chat
   * resolves to that Account (chat, then Project, then Default). Resolves
   * whether the choice applied.
   */
  setChatClaudeAccount(
    projectId: string,
    sessionId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean>
  setClaudeAutoSwitch(enabled: boolean): Promise<void>
  /** The host continues the chat at `at` (epoch ms) after its limit resets; `null` cancels. */
  setClaudeResume(sessionId: string, at: number | null): Promise<void>
  /** Add a signed-out Account; a same-id resend answers with the first one. */
  addClaudeAccount(name: string, options?: CommandCallOptions): Promise<ClaudeAccount>
  renameClaudeAccount(accountId: string, name: string): Promise<void>
  /**
   * Remove an Account and resolve the ids of the Projects that moved to the
   * Default Account; `[]` when it was already gone.
   */
  removeClaudeAccount(accountId: string): Promise<RemovedClaudeAccount>
  /**
   * Start a link sign-in for one Account and resolve the Claude sign-in link.
   * A sign-in already running for the Account stops.
   */
  startClaudeLinkLogin(accountId: string): Promise<string>
  /**
   * Hand the code the Claude page showed to the link sign-in. Rejects with
   * `claude_login_code_incomplete` while the sign-in still waits for the
   * whole code, and `claude_login_busy` while it still checks an earlier
   * code; any other rejection ended the sign-in.
   */
  finishClaudeLinkLogin(
    accountId: string,
    code: string,
    options?: CommandCallOptions
  ): Promise<void>
  /** Stop a browser or link sign-in; `false` when none was running. */
  cancelClaudeLogin(accountId: string): Promise<boolean>
  /** Codex Accounts of the host; secret-free. ChatGPT logins only. */
  listCodexAccounts(): Promise<CodexAccountsSnapshot>
  /**
   * Plan windows of every Codex Account. Cached 5 minutes on the host.
   * `force` still reuses a read younger than 60 seconds.
   */
  listCodexUsage(force?: boolean): Promise<CodexAccountUsage[]>
  setDefaultCodexAccount(accountId: string): Promise<void>
  /**
   * `null` returns the Project to the Default Account. With
   * `expectedAccountId` the host applies the choice only while the Project
   * still uses that Account. Resolves whether the choice applied.
   */
  setProjectCodexAccount(
    projectId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean>
  /**
   * `null` makes the chat follow its Project again. With `expectedAccountId`
   * the host applies the choice only while the chat still runs on that Account.
   */
  setChatCodexAccount(
    projectId: string,
    sessionId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean>
  setCodexAutoSwitch(enabled: boolean): Promise<void>
  /** Continue the chat at `at` (epoch ms), or cancel with `null`. */
  setCodexResume(sessionId: string, at: number | null): Promise<void>
  /** Add a signed-out Account; a same-id resend answers with the first one. */
  addCodexAccount(name: string, options?: CommandCallOptions): Promise<CodexAccount>
  renameCodexAccount(accountId: string, name: string): Promise<void>
  /**
   * Remove an Account. `movedProjectIds` are the Projects that now follow the
   * Default Account. `movedChatIds` are the chats that had it as their own and
   * now follow their Project. Both are empty when it was already gone.
   */
  removeCodexAccount(accountId: string): Promise<RemovedCodexAccount>
  /**
   * Spawn the Codex agent with this Account's home. The caller then
   * authenticates it with `chat-gpt` or `chat-gpt-device-code`.
   */
  startCodexAccountLogin(
    accountId: string,
    config: AgentConfig,
    options?: CommandCallOptions
  ): Promise<SpawnAgentResult>
  /** Antigravity Accounts of the host; secret-free. Google logins only. */
  listAntigravityAccounts(): Promise<AntigravityAccountsSnapshot>
  /** The last usage check of each Antigravity Account, in list order. Never starts a check. */
  listAntigravityUsage(force?: boolean): Promise<AntigravityAccountUsage[]>
  checkAntigravityUsage(
    accountId: string,
    config: AgentConfig,
    options?: CommandCallOptions
  ): Promise<AntigravityAccountUsage>
  setDefaultAntigravityAccount(accountId: string): Promise<void>
  /**
   * `null` returns the Project to the Default Account. With
   * `expectedAccountId` the host applies the choice only while the Project
   * still uses that Account. Resolves whether the choice applied.
   */
  setProjectAntigravityAccount(
    projectId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean>
  /**
   * `null` makes the chat follow its Project again. With `expectedAccountId`
   * the host applies the choice only while the chat still runs on that Account.
   */
  setChatAntigravityAccount(
    projectId: string,
    sessionId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean>
  setAntigravityAutoSwitch(enabled: boolean): Promise<void>
  /** Continue the chat at `at` (epoch ms), or cancel with `null`. */
  setAntigravityResume(sessionId: string, at: number | null): Promise<void>
  /** Add a signed-out Account; a same-id resend answers with the first one. */
  addAntigravityAccount(name: string, options?: CommandCallOptions): Promise<AntigravityAccount>
  renameAntigravityAccount(accountId: string, name: string): Promise<void>
  /**
   * Remove an Account. `movedProjectIds` are the Projects that now follow the
   * Default Account. `movedChatIds` are the chats that had it as their own and
   * now follow their Project. Both are empty when it was already gone.
   */
  removeAntigravityAccount(accountId: string): Promise<RemovedAntigravityAccount>
  /**
   * Spawn the Antigravity agent with this Account's home. The caller then
   * authenticates it with `oauth-personal` or `oauth-business`.
   */
  startAntigravityAccountLogin(
    accountId: string,
    config: AgentConfig,
    options?: CommandCallOptions
  ): Promise<SpawnAgentResult>
  /**
   * `projectId` selects the Claude Account of a managed Claude agent;
   * `sessionId`, the existing chat the agent opens, selects that chat's own.
   */
  spawnAgent(
    config: AgentConfig,
    options?: CommandCallOptions,
    projectId?: string | null,
    sessionId?: string | null
  ): Promise<SpawnAgentResult>
  killAgent(agentId: AgentId): Promise<void>
  listAgents(): Promise<AgentId[]>
  /**
   * CAP-11: identity-rich agent summaries (`{ id, name, configId?, namespace?,
   * capabilities, ownsSession? }`): the `list_agents` reply. `listAgents` keeps
   * returning bare ids.
   * `ownsSession` (issue #837) is the agent's owned-session set — current
   * servers always send it; older servers omit it (treated as unknown/none).
   */
  listAgentDetails?(): Promise<WsAgentSummary[]>
  /**
   * CAP-11: permanently delete a host-persisted session (WS `delete_session`).
   * Server-mode only; desktop history delete flows through `acp_history_delete`
   * (`acpHistoryApi.delete`). Boolean contract (finding 6): resolves `true`
   * when the record was deleted, `false` when it was already absent
   * (idempotent no-op); genuine errors reject. Older servers report an
   * unknown id as `AcpTransportError` (`not_found`) — callers treat that as
   * the same idempotent success.
   */
  deleteSession?(sessionId: SessionId): Promise<boolean>
  /**
   * The empty-chat discard (#2529): `delete_session` with `onlyIfEmpty`. The
   * host deletes the record only while it has no messages. `'kept'` means
   * another client sent to it first, so it stays; `'deleted'` and `'absent'`
   * both leave no record.
   */
  deleteEmptySession?(sessionId: SessionId): Promise<EmptySessionDelete>
  /** Chat rename (project or quick). Sets the host `LocalAlias` title. */
  renameSession?(sessionId: SessionId, title: string): Promise<{ title?: string | null }>
  newSession(
    agentId: AgentId,
    cwd: string,
    mcpServers?: McpServer[],
    options?: {
      ephemeral?: boolean
      /**
       * Story 8: the ephemeral session may later be promoted to durable via
       * `promoteSession` — the host keeps the plan-MCP injection it would
       * otherwise skip for ephemeral sessions. Ignored for non-ephemeral
       * creates; older servers ignore the unknown field (additive).
       */
      promotable?: boolean
      projectId?: string
      /** Worktree path + branch (CAP-3) — desktop-only; ignored on the WS path. */
      worktreePath?: string
      worktreeBranch?: string
      additionalDirectories?: string[]
      /** `quick` asks the host to mint the folder. Omit cwd in that case. */
      kind?: 'quick'
    } & CommandCallOptions
  ): Promise<NewSessionOutcome>
  loadSession(
    agentId: AgentId,
    sessionId: SessionId,
    cwd: string,
    additionalDirectories?: string[],
    options?: ReopenCallOptions
  ): Promise<SessionReopenOutcome>
  resumeSession(
    agentId: AgentId,
    sessionId: SessionId,
    cwd: string,
    additionalDirectories?: string[],
    options?: ReopenCallOptions
  ): Promise<SessionReopenOutcome>
  deleteAgentSession(
    agentId: AgentId,
    sessionId: SessionId,
    options?: CommandCallOptions
  ): Promise<void>
  logout(agentId: AgentId, options?: CommandCallOptions): Promise<void>
  respondElicitation(
    agentId: AgentId,
    requestId: string,
    action: 'accept' | 'decline' | 'cancel',
    // GH-935: `string[]` = multi-select (`multi-enum`) answers; both
    // transports forward the map verbatim to the host.
    content?: Record<string, string | number | boolean | string[]>,
    options?: CommandCallOptions
  ): Promise<void>
  closeSession(agentId: AgentId, sessionId: SessionId, options?: CommandCallOptions): Promise<void>
  disposeEphemeralSession(
    agentId: AgentId,
    sessionId: SessionId,
    options?: CommandCallOptions
  ): Promise<void>
  /**
   * Story 8: promote a backend-ephemeral warm-pool session to durable
   * (registers persistence metadata + clears the ephemeral mark server-side),
   * then (web) subscribe so subsequent turns stream to this client.
   * Idempotent for already-durable sessions.
   */
  promoteSession?(
    agentId: AgentId,
    sessionId: SessionId,
    options?: CommandCallOptions
  ): Promise<void>
  listSessions(
    agentId: AgentId,
    cwd?: string,
    cursor?: string,
    projectId?: string
  ): Promise<ListSessionsResponse>
  registerDiscoveredSession(
    input: {
      sessionId: SessionId
      agentId: AgentId
      cwd: string
      title?: string | null
      updatedAt?: number
      projectId?: string
    },
    options?: CommandCallOptions
  ): Promise<PersistedSessionSummary>
  /**
   * Copy a session another client created (for example a Claude Code chat)
   * into the durable chat history: the host registers it, captures the
   * history the agent replays and closes the agent session. WS:
   * `import_agent_session`. Rejects with code `duplicate` when the session is
   * already in the history.
   */
  importAgentSession(
    input: {
      sessionId: SessionId
      agentId: AgentId
      cwd: string
      title?: string | null
      updatedAt?: number
      projectId?: string
    },
    options?: CommandCallOptions
  ): Promise<PersistedSessionSummary>
  /**
   * CAP-2 (spec-in-chat-agent-switch): durably record an agent-switch
   * marker. Host is the sole author — one `agent_switch` record that the
   * relay numbers, persists and delivers live under the same seq. WS:
   * `record_agent_switch`. Throws on a host write failure (no partial state).
   */
  recordAgentSwitch(
    sessionId: SessionId,
    record: {
      fromConfigId: string
      toConfigId: string
      newSessionId: string
      summaryText: string
    },
    options?: CommandCallOptions
  ): Promise<void>
  sendPrompt(
    agentId: AgentId,
    sessionId: SessionId,
    text: string,
    turnId?: string,
    /**
     * Display-side content persisted as the durable `user_prompt` record in
     * place of `text`/`content` (spec-agent-switch-separator-redesign): the
     * switch handoff wires `summary + --- + draft` to the agent but only the
     * draft belongs in the replayed transcript. Absent → the wire content is
     * persisted verbatim.
     */
    displayContent?: ContentBlock[]
  ): Promise<PromptDispatchResult>
  sendPromptBlocks(
    agentId: AgentId,
    sessionId: SessionId,
    content: ContentBlock[],
    turnId?: string,
    displayContent?: ContentBlock[]
  ): Promise<PromptDispatchResult>
  cancelPrompt(agentId: AgentId, sessionId: SessionId): Promise<void>
  /**
   * Send `content` into the session's running turn (`_session/steering`).
   * `injected`: the agent took it and the host records a `user_steer` event.
   * `promptRequired`: no turn was running; send it as a prompt instead.
   * Rejects with `unsupported` for an agent without steering.
   */
  steerPrompt(
    agentId: AgentId,
    sessionId: SessionId,
    content: ContentBlock[],
    steerId: string,
    options?: CommandCallOptions
  ): Promise<SteerPromptReply>
  /**
   * Stop one subagent of chat `rootSessionId`. Rejects with `not_found` (no
   * such agent or subagent) or `unsupported` (the agent offers no stop for it).
   */
  stopSubagent(
    agentId: AgentId,
    rootSessionId: SessionId,
    subagentId: SubagentId
  ): Promise<SubagentStopOutcome>
  setConfigOption(
    agentId: AgentId,
    sessionId: SessionId,
    configId: string,
    valueId: string | boolean
  ): Promise<SessionConfigOption[] | null>
  setMode(agentId: AgentId, sessionId: SessionId, modeId: string): Promise<void>
  setModel(agentId: AgentId, sessionId: SessionId, modelId: string): Promise<void>
  respondPermission(
    agentId: AgentId,
    requestId: string,
    optionId?: string,
    options?: CommandCallOptions
  ): Promise<void>
  answerQuestion(
    agentId: AgentId,
    questionId: string,
    values?: string[],
    options?: CommandCallOptions
  ): Promise<void>
  /** Credential card answer. The value goes to the host keychain and is never journaled. */
  answerSecret(questionId: string, sessionId: string, value: string | null): Promise<void>
  /** Chat MCP install decision. `secretValues` stay off the command journal. */
  answerMcpInstall(request: {
    requestId: string
    sessionId: string
    decision: 'decline' | 'preview' | 'approve'
    inputs?: Record<string, string>
    secretValues?: Record<string, string>
    planId?: string | null
    launchDigest?: string | null
  }): Promise<void>
  /** Stop agent browsing for a session until the user's next message. */
  stopBrowserAgent(sessionId: string): Promise<void>
  /** Agent ACP auth (methodId) — NOT the WS relay token gate. */
  authenticate(
    agentId: AgentId,
    methodId: string,
    input?: AuthenticateInput,
    options?: CommandCallOptions
  ): Promise<void>
  /**
   * Headless ACP auth paste-back (spec-acp-terminal-auth): deliver a
   * user-pasted loopback OAuth redirect URL to the agent's callback listener
   * on the host. The host validates http(s) + loopback-only before fetching
   * (SSRF guard) and returns the replay's HTTP status. WS:
   * `acp_deliver_auth_redirect`.
   */
  deliverAuthRedirect(agentId: AgentId, url: string, options?: CommandCallOptions): Promise<number>
  /**
   * Host project registry commands (`add_project`, `update_project`,
   * `remove_project`, `set_default_project`), the same on every carrier. Each
   * is idempotent by project id and has no `commandId`; the result reaches the
   * renderer through the `projects` watch. A remove or archive that finds live
   * sessions or terminals bound to the project throws an
   * {@link AcpTransportError} with code `project_busy` and `details` listing
   * them; the same call with `cascade: true` makes the host stop them first.
   */
  addProject(project: AddProjectPayload): Promise<ProjectSummary>
  updateProject(
    projectId: string,
    patch: {
      name?: string
      color?: string
      isArchived?: boolean
      path?: string
      cascade?: boolean
    }
  ): Promise<void>
  removeProject(projectId: string, options?: { cascade?: boolean }): Promise<void>
  setDefaultProject(projectId: string): Promise<void>
  /**
   * Device trust administration (`pairing.create`, `devices.*`), shared by
   * both the browser WebSocket and the desktop IPC Channel carrier.
   */
  createPairing?(access: DeviceAccess): Promise<PairingCreateReply>
  listDevices?(): Promise<DevicesListReply>
  approveDevice?(
    deviceId: string,
    approvalCode: string,
    access: DeviceAccess
  ): Promise<DevicePublic>
  rejectDevice?(deviceId: string): Promise<DevicesRejectReply>
  revokeDevice?(deviceId: string): Promise<DevicesRevokeReply>
  /** `devices.restore`: undo a removal; the device comes back view-only. */
  restoreDevice?(deviceId: string): Promise<DevicePublic>
  /** `devices.forget`: delete a removed or rejected device's record. */
  forgetDevice?(deviceId: string): Promise<DevicesForgetReply>
  /** `devices.set_access`: change an approved device's access. */
  setDeviceAccess?(deviceId: string, access: DeviceAccess): Promise<DevicePublic>
  /**
   * `devices.request_changes`: THIS approved view-only Troupe Connect device
   * asks to make changes and gets the six-digit code to show (the open
   * request's own code when it asks again).
   */
  requestDeviceChanges?(): Promise<DevicesRequestChangesReply>
  /** Server-assigned id of this client's paired device when authenticated as one. */
  getAuthenticatedDeviceId?(): string | null
  /** Effective access granted to this authenticated device (`full-control` or `view-only`). */
  getAuthenticatedDeviceAccess?(): DeviceAccess | null
  /** Forget this browser's pending device credential and halt approval polling. */
  cancelPendingDevice?(): Promise<void>
  /**
   * The watches (projects, chat-history index, agent roster, project file
   * changes, store keys, terminal sets), on every carrier: the desktop speaks
   * `/ws` over its Channel too.
   */
  readonly watches?: WatchClient
  /**
   * The canvas gateway's renderer leg (mount reports, forwarded agent canvas
   * calls), on every carrier.
   */
  readonly canvas?: CanvasGatewayClient
  /**
   * Tell the host this surface read `sessionId` up to `seq` (the newest turn
   * end it showed) of the log incarnation `logEpoch`. Resolves to the shared
   * marker as it stands; the chat's `chat_activity` record turns read on every
   * surface when it moves. WS: `mark_chat_read`.
   */
  markChatRead?(sessionId: SessionId, seq: number, logEpoch: string | null): Promise<ChatReadMark>
  historyMode?(): HistoryMode | 'tauri_store'
  listPersistedSessions?(): Promise<PersistedSessionSummary[]>
  openPersistedSession?(sessionId: SessionId, lastSeq?: number): Promise<void>
  /** Web/remote: fetch the full stored transcript for a session (server mode). */
  getSessionPayload?(sessionId: SessionId): Promise<SessionPayload | null>
  /** Tail-first variant of `getSessionPayload`: fetches only the last `limit` messages. */
  getSessionPayloadTail?(sessionId: SessionId, limit: number): Promise<SessionPayload | null>
  /**
   * The next older page of a transcript. Messages at or before `beforeSeq`,
   * including that anchor and at most `limit` messages before it.
   */
  getSessionPayloadBefore?(
    sessionId: SessionId,
    beforeSeq: number,
    limit: number
  ): Promise<SessionPayload | null>
  /**
   * `eventSeq` is the server envelope seq of a per-session event (web only —
   * absent on Tauri IPC and on agent-level/relay frames). It lets store
   * handlers drop events already covered by the authoritative fetched payload
   * (CAP-3 replay contract).
   */
  onEvent<T>(eventName: string, callback: (payload: T, eventSeq?: number) => void): () => void
  /** Web: open socket + placeholder authenticate. No-op on Tauri. */
  connect(): Promise<void>
  /** Web: subscribe to a session with cursor for reconnect/gap-fill. */
  subscribeSession?(sessionId: SessionId, lastSeq?: number | null, force?: boolean): Promise<void>
  /**
   * Story 5.3 (AC3): register a listener for transport-level reconnect state.
   * The second argument is only meaningful when `reconnecting` is `false`:
   * `true` = the channel genuinely recovered (open, authed, priority
   * sessions re-subscribed);
   * `false` = the cycle ended WITHOUT recovery (token-class halt), so
   * nothing may assume the host is reachable.
   * Only on the WS transport — absent on Tauri IPC (desktop). The store
   * checks for the method before calling it.
   */
  setReconnectListener?(listener: (reconnecting: boolean, recovered?: boolean) => void): void
  /**
   * Story 10: register a listener for coarse connection-health state (feeds
   * the global StatusBar indicator via the connection-status store). Only on
   * the WS transport — absent on Tauri IPC (desktop). Fires 'connecting' at
   * initial socket open, 'connected' once the auth handshake completes, and
   * 'reconnecting' when the backoff loop engages after a drop. Distinct from
   * `setReconnectListener` (boolean, session-overlay semantics): this one
   * also covers the initial connect.
   */
  setConnectionStateListener?(listener: (state: AcpConnectionState) => void): void
  /**
   * Story 10: the transport's current connection-health state (the last
   * value the listener saw, or the initial 'connecting'). The
   * connection-status store wiring replays it on registration so states
   * emitted before wiring are reflected. Only on the WS transport.
   */
  getConnectionState?(): AcpConnectionState
  /**
   * Ask the host `GET /health` now while the state is `host-offline`, and
   * reconnect when it answers. No-op in any other state. Only on the WS transport.
   */
  retryHostOffline?(): void
  setRecoveryHandler?(
    handler: (
      recovery: SessionSnapshotEvent | { sessionId: string; degraded: true },
      reopenGeneration?: number
    ) => Promise<void>
  ): void
  /**
   * Register a provider for the store's per-session reopen generation. The
   * transport captures it BEFORE the recovery round-trip and threads it to
   * the recovery handler so a late snapshot cannot install over a session
   * that was torn down or replaced mid-recovery. WS only.
   */
  setRecoveryGenerationProvider?(provider: (sessionId: SessionId) => number): void
  getSessionCursor?(sessionId: SessionId): SessionCursor | null
  /** R2: fetch the server-authoritative replay watermark for a session
   * (without subscribing). Used by the refresh-resume hook to seed a fresh
   * transport's `lastSeq` BEFORE the first `subscribeSession` so the
   * reload-gap events replay instead of running live-only. Desktop: absent
   * (Tauri IPC resumes via `session/load` replay — no WS cursor). */
  fetchSessionCursor?(sessionId: SessionId): Promise<SessionCursor>
  /** R2: seed the in-memory `lastSeq` from a server watermark without
   * subscribing (WS only). Call before `resumeSession` so its built-in
   * re-subscribe uses the server cursor, not a dead per-instance 0. */
  seedSessionCursor?(sessionId: SessionId, cursor: SessionCursor): void
  /**
   * Sessions a reconnect resubscribes before it reports the channel live.
   * Every other subscribed session resubscribes after that, in the background.
   */
  setReconnectPriorityProvider?(provider: () => SessionId[]): void
  /**
   * Sessions whose stream is not resynced since the last reconnect: still
   * queued for the background resubscribe, being resubscribed, or waiting on a
   * per-session retry. Fired with the full sorted list whenever it changes.
   */
  setResyncListener?(listener: (sessionIds: readonly SessionId[]) => void): void
  /** Resubscribe this session next if the running reconnect pass still owes it. */
  prioritizeResubscribe?(sessionId: SessionId): void
  /**
   * Issue #1595: register the installer for the host's still-pending
   * approvals, questions and elicitations a `subscribe` / snapshot reply
   * carries (each list authoritative for the session: a request not listed
   * was answered or released).
   */
  setPendingPromptsHandler?(handler: PendingPromptsHandler): void
  /** Web Push: fetch the host's VAPID public key for this approved device. WS only. */
  pushConfig?(): Promise<PushConfigReply>
  /** Web Push: register or update this device's push subscription on the host. WS only. */
  pushSubscribe?(payload: PushSubscribePayload): Promise<PushSubscribeReply>
  /** Web Push: remove one of this device's push subscriptions on the host. WS only. */
  pushUnsubscribe?(payload: PushUnsubscribePayload): Promise<PushUnsubscribeReply>
  /** Remote host id reported by the authenticated handshake, if known. WS only. */
  getAuthenticatedHostId?(): string | null
  /** Subscribe to authenticated host identity updates. WS only. */
  onAuthenticatedHostChange?(listener: (hostId: string | null) => void): () => void
  dispose(): void
}
