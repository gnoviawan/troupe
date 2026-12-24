import { toast } from 'sonner'
import {
  getRemoteRouteConnectHeaders,
  routeEndpointBase,
  setActiveRemoteRoute
} from '../active-remote-route'
import {
  DEVICE_CHALLENGE_WAIT_MS,
  DeviceApprovalRefusal,
  DeviceAuth,
  deviceRefusalKind,
  isPairingCodeRefusal,
  isRouteRaceRefusal,
  PAIRING_LINK_SPENT_DETAIL,
  PAIRING_LINK_SPENT_TITLE,
  pollDeviceApproval,
  validDeviceChallenge
} from '../device-auth'
import { recordDeviceEnrollment, recordDeviceRefusal } from '../device-auth-persist'
import { noteDeviceAuthenticated } from '../device-changes-request'
import { type DeviceChallenge, deviceSecurityState } from '../device-credential'
import {
  canUseDeviceSession,
  hasStoredDeviceCredential,
  recordDeviceChannelMigration,
  resetDeviceMigrationState,
  resolveKnownDeviceHostId,
  trackDeviceHandshake
} from '../device-session'
import { activateAuthenticatedHost, getActiveHostId, switchHost } from '../host-context'
import { isActiveHostOnPage, notePageOriginHandshake } from '../page-host'
import { isTauriContext } from '../tauri-runtime'
import { hasConnectSession } from '../troupe-connect/client'
import { isHostedFleetLobbyActive } from '../troupe-connect/hosted-mode'
import { flagDeviceAuthenticated, flagDeviceRejected, flagDeviceWaiting } from '../web-auth-gate'
/**
 * Web/server ACP transport (Story 1.6): the multiplexed `/ws` client —
 * request/reply by `id`, events with `seq` dedup + gap-fill, cursor
 * reconnect via `subscribe`, reliability tiers from
 * `@shared/types/web-protocol.types`.
 *
 * Error bridge: WS `{ok:false,err:{code,message}}` throws `AcpTransportError`
 * (`.message` is the human string callers already toast).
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
  AuthHost,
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
  Route,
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
  type AcpAuthenticateReply,
  type AcpRuntimePolicy,
  type AddProjectPayload,
  type ChatReadMark,
  type DeleteSessionPayload,
  type HistoryMode,
  type PersistedSessionSummary,
  type RemoveProjectPayload,
  type SessionCursorReply,
  type SessionSnapshotEvent,
  type SessionSubscribeReply,
  type UpdateProjectPayload,
  WS_CANVAS_CALL_FRAME_TYPE,
  WS_CANVAS_LEASE_LOST_FRAME_TYPE,
  WS_ERROR_CODES,
  WS_EVENT_TYPES,
  WS_WATCH_FRAME_TYPE,
  type WsAgentSummary,
  type WsCanvasCallFrame,
  type WsCanvasLeaseLostFrame,
  type WsEvent,
  type WsReply,
  type WsRequest,
  type WsRequestType,
  type WsWatchFrame,
  wsTierOf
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
import { clearHostNeedsPairing, markHostNeedsPairing } from '@/lib/host-pairing-needed'
import { getJson, postJson } from '@/lib/ipc/http'
import { logFrontendError } from '@/lib/log-api'
import {
  ConnectivityEpoch,
  lastSuccessfulRouteUrl,
  planRouteRace,
  ROUTE_MAX_CONCURRENT_PROBES,
  ROUTE_PROBE_TIMEOUT_MS,
  ROUTE_STANDBY_HEALTH_MS,
  type RouteProbe,
  RouteRaceError,
  type RouteRaceWinner,
  RouteSwitchPolicy,
  raceRoutes
} from '@/lib/route-racer'
import { normalizeRouteUrl, type SavedHost, savedHostsStore } from '@/lib/saved-hosts'
import { randomUUID } from '@/lib/uuid'
import { flagWebAuthUnauthorized, getWebAuthGateState } from '@/lib/web-auth-gate'
import { getWebAuthToken } from '@/lib/web-auth-token'
import { buildAuthenticatePayload } from '@/lib/web-client-identity'
import {
  clearProtocolMismatchLatch,
  handleProtocolVersionMismatch
} from '@/lib/web-protocol-reload'
import { webServerMcpProbe } from '@/lib/web-server-api'
import {
  isPageOriginOwnedByAnotherHost,
  isSamePageOrigin,
  resolveSelectedSavedHost,
  setActiveHostBaseUrl,
  wsUrlForBaseUrl
} from '../active-host-route'
import { CanvasGatewayClient } from './canvas-gateway-client'
import { judgeEvent, SyncGate } from './cursor'
import { toWsEventType } from './event-names'
import {
  HOST_GOING_AWAY_CLOSE_CODE,
  HOST_OFFLINE_FAST_PROBE_INTERVAL_MS,
  HOST_OFFLINE_PROBE_INTERVAL_MS,
  HostOfflineMonitor,
  probeHostHealth
} from './host-offline'
import { HOST_SILENCE_LIMIT_MS, HostLiveness } from './liveness'
import {
  PendingPromptCoverage,
  type PendingPromptsHandler,
  pendingPromptCounts,
  readPendingPrompts
} from './pending-permissions'
import {
  type AcpConnectionState,
  type AcpTimeLimitName,
  type AcpTimeLimitsStatus,
  type AcpTransport,
  AcpTransportError,
  type AgentIdleWindowStatus,
  COMMAND_IN_PROGRESS_CODE,
  type CommandCallOptions,
  type EmptySessionDelete,
  parseVisibleAt,
  type ReopenCallOptions,
  type SessionCursor,
  type SubagentSettingsInput,
  type SubagentSettingsView
} from './types'
import { WatchClient } from './watch-client'
import { probeWebSocketRoute, type RouteAuthenticatePayloadFactory } from './ws-route-probe'
import { SessionResyncQueue } from './ws-session-resync'
import { SessionResubscribeRetry, type SessionRetryMode } from './ws-session-retry'
import {
  HANDSHAKE_TIMEOUT_MS,
  jitteredBackoffMs,
  RECONNECT_EXPEDITE_MIN_INTERVAL_MS,
  RECONNECT_STABLE_MS,
  RESUBSCRIBE_TIMEOUT_MS,
  RESUME_PROBE_TIMEOUT_MS,
  requestTimeoutMs,
  SUBSCRIBE_MAX_MS
} from './ws-transport-timing'

// ---------------------------------------------------------------------------
// WS URL + client
// ---------------------------------------------------------------------------

/** Resolve `ws(s)://{host}/ws` — same origin in the web build. */
export function resolveWsUrl(
  locationLike: { protocol: string; host: string } = window.location
): string {
  const proto = locationLike.protocol === 'https:' ? 'wss:' : 'ws:'
  return `${proto}//${locationLike.host}/ws`
}

function isPendingApprovalReply(reply: unknown): boolean {
  if (!reply || typeof reply !== 'object') return false
  const device = (reply as { device?: unknown }).device
  return (
    !!device &&
    typeof device === 'object' &&
    (device as { approval?: unknown }).approval === 'pending'
  )
}

function pendingApprovalCode(reply: unknown): string | undefined {
  const code = (reply as { approvalCode?: unknown } | null)?.approvalCode
  return typeof code === 'string' ? code : undefined
}

/**
 * `authenticate` refusals that halt the channel (token, protocol version,
 * client identity). The handshake path already logs/handles each, so the
 * event-tail isolation must not double-log the rethrow.
 */
function isHandshakeRefusal(err: unknown): boolean {
  return (
    err instanceof AcpTransportError &&
    (err.code === WS_ERROR_CODES.UNAUTHORIZED ||
      err.code === 'AUTH_INVALID_SECRET' ||
      err.code === WS_ERROR_CODES.PROTOCOL_VERSION_MISMATCH ||
      err.code === WS_ERROR_CODES.INVALID_CLIENT_IDENTITY)
  )
}
/**
 * Grace margin added on top of the server turn budget so the server's typed
 * `turn timeout` reply wins the race instead of the client's generic timeout.
 * Rust `CANCEL_GRACE` is 5s (`src-tauri/src/acp/manager.rs`), so 10s leaves
 * headroom for that plus reply latency.
 */
const SEND_PROMPT_GRACE_MS = 10_000
/**
 * Fallback only until the authenticate reply publishes the authoritative policy.
 * Timeout for `send_prompt`, which awaits the full agent turn on the server. The
 * server's default turn (hard-cap + idle) timeout is **unlimited** (the
 * published `turnTimeoutMs` / `promptInactivityTimeoutMs` are `0` to signal
 * unlimited), so once authenticated the client imposes no client-side timer.
 * This fallback only covers the brief pre-auth window (send_prompt requires a
 * session, so it normally never fires pre-auth) with a bounded, setTimeout-safe
 * 1h budget.
 *
 * NOTE: a deployment that sets `TERMUL_ACP_TURN_TIMEOUT_SECS` /
 * `TERMUL_ACP_TURN_IDLE_TIMEOUT_SECS` publishes those bounded values, which the
 * client honours instead of this fallback.
 */
const FALLBACK_SEND_PROMPT_INACTIVITY_MS = 3_600_000

/**
 * Keepalive interval for the host's watchdog. A client-emitted `ping` text
 * request refreshes the server keepalive watchdog (`last_activity`) through
 * proxies that strip WS-level Ping/Pong control frames (Cloudflare tunnels,
 * etc.), so a focused tab no longer false-positive drops at the server's ~75s
 * `PONG_TIMEOUT`. ~30s sits under both the 75s timeout and the 20s Ping
 * interval, so even a single tick keeps a healthy peer alive. The reply is NOT
 * judged: liveness of the host comes from the frames it sends (`liveness.ts`).
 */
const HEARTBEAT_INTERVAL_MS = 30_000

/** Maximum time to wait for a v2 server's `authChallenge` before legacy fallback. */

type Pending = {
  resolve: (value: unknown) => void
  reject: (err: unknown) => void
  /** Inactivity timer; `null` when the server policy is unlimited (no
   * client-side inactivity timer is imposed). */
  timer: ReturnType<typeof setTimeout> | null
  type: WsRequestType
  sessionId?: string
  /** A `subscribe`'s session, whose replay events count as its progress. */
  progressSid?: string
  /** Absolute deadline (epoch-ms) for send_prompt — the inactivity timer never
   * extends past it. `undefined` when the server imposes no hard cap
   * (unlimited) or for non-send_prompt requests. */
  deadline?: number
  /** AD-5: the request carries a `command_id` (an `in_progress` receipt then
   * means "still pending", not a result). */
  commandId?: string
  /** Receives the reply's `visible_at` session seq. */
  onVisibleAt?: (visibleAt: number) => void
}

type EventListener = (payload: unknown, eventSeq?: number) => void

/**
 * CAP-6 / Story 8: the host-resolved catalog shape returned by the WS
 * `list_acp_catalog` request. Mirrors `AcpCatalog` from
 * `@shared/types/acp-catalog.types` but kept local to avoid a cross-module
 * import cycle (acp-transport ↔ acp-catalog-api). The shape is byte-identical.
 */
interface AcpCatalogFromHost {
  host: {
    os: string
    arch: string
    runtimes: {
      npx: boolean
      uvx: boolean
      node: boolean
      bun: boolean
      python3: boolean
      npm?: boolean
      nodeMajor?: number | null
      claudeCli?: boolean
    }
  }
  agents: unknown[]
}

export type SavedHostProvider = () => SavedHost | null | Promise<SavedHost | null>

export interface WsAcpTransportOptions {
  url?: string
  WebSocketImpl?: typeof WebSocket
  /** Saved-host feature input. Undefined resolves the host containing this page origin. */
  savedHost?: SavedHost | null | SavedHostProvider
  /** Test/credential-layer seam: authenticate one probe socket on a route. */
  routeProbe?: RouteProbe<WebSocket>
  /** Payload factory used by the default probe; credentials are added by their owning unit. */
  authenticateRoutePayload?: RouteAuthenticatePayloadFactory
  connectivityEpoch?: ConnectivityEpoch
}

/** Maximum elapsed time before an unreachable selected host enters `host-offline` at boot. */
export const INITIAL_UNREACHABLE_BUDGET_MS = 10_000
/** Maximum failed boot attempts before an unreachable selected host enters `host-offline`. */
export const INITIAL_UNREACHABLE_ATTEMPTS = 2

/**
 * Multiplexed ACP WS client.
 *
 * Per session the cursor is `(logEpoch, lastSeq)`: the epoch identifies the host
 * log incarnation `lastSeq` was issued under. A `stale` subscribe reply (another
 * epoch, or a cursor ahead of the head) installs an atomic snapshot instead of
 * replaying, and the snapshot's epoch + watermark become the new cursor.
 */
export class WsAcpTransport implements AcpTransport {
  private socket: WebSocket | null = null
  private authed = false
  private negotiatedHistoryMode: HistoryMode = 'live_only'
  private runtimePolicy: AcpRuntimePolicy | null = null
  private connecting: Promise<void> | null = null
  private disposed = false
  private reconnectAttempt = 0
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null
  /** Prevent duplicate reconnect notifications while retries are still active. */
  private reconnecting = false
  /** Application-level heartbeat timer (`setInterval`) — cleared on close /
   * dispose / force-reconnect. `null` while no socket is live. */
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null
  /**
   * For each session with a `subscribe` in flight: when its last replay event
   * arrived. Frames for other sessions are not progress for this one.
   */
  private readonly subscribeProgressAt = new Map<string, number>()
  /** Host frames received on this transport, for timeout logs. */
  private inboundFrames = 0
  /** Judges host liveness from received frames (heartbeat included). */
  private readonly liveness = new HostLiveness({
    onSilent: (silentMs) => this.probeSilentHost(silentMs),
    // A hidden tab throttles its timers; the return-from-background probe owns it.
    canJudge: () => typeof document === 'undefined' || document.visibilityState !== 'hidden'
  })
  /** Bound DOM-listener refs so `dispose()` can detach them. */
  private visibilityHandler: (() => void) | null = null
  private focusHandler: (() => void) | null = null
  private blurHandler: (() => void) | null = null
  /**
   * True once the page was hidden or the window blurred since the last return
   * probe. A plain `focus` of a socket that was never away has nothing to
   * revalidate, so it must not ping.
   */
  private awaySinceProbe = false
  private pageShowHandler: (() => void) | null = null
  private resumeHandler: (() => void) | null = null
  private onlineHandler: (() => void) | null = null
  /** Coalesces overlapping foreground/pageshow/resume/online health checks. */
  private resumeValidation: Promise<void> | null = null
  private readonly pending = new Map<string, Pending>()
  private readonly listeners = new Map<string, Set<EventListener>>()
  /** Per-session last contiguous delivered seq. */
  private readonly lastSeq = new Map<string, number>()
  /** Per-session epoch of the host log `lastSeq` belongs to. */
  private readonly logEpochs = new Map<string, string>()
  /** Per-session `headSeq` of the last subscribe/snapshot reply: seqs up to it are replay. */
  private readonly headSeqs = new Map<string, number>()
  /** Holds events that overtake an in-flight subscribe/snapshot reply. */
  private readonly syncGate = new SyncGate()
  /** Sessions we should re-subscribe after reconnect. */
  private readonly subscribed = new Set<string>()
  private readonly resync = new SessionResyncQueue(() => this.emitResyncing())
  private onResyncChange?: (sessionIds: readonly SessionId[]) => void
  /** The resyncing session ids last reported to `onResyncChange`, sorted and joined. */
  private reportedResyncing = ''
  /**
   * The watches (projects, chat-history index, agent roster, project file
   * changes, store keys, terminal sets): frames are routed here from
   * `onMessage`, and every (re)connect resubscribes them.
   */
  readonly watches = new WatchClient({
    request: (type, payload, timeoutMs) => this.request(type, payload, timeoutMs),
    isLive: () => this.isSocketLive()
  })
  /** The canvas gateway's renderer leg: mount reports and forwarded calls. */
  readonly canvas = new CanvasGatewayClient({
    request: (type, payload) => this.request(type, payload),
    isLive: () => this.isSocketLive()
  })
  /** Idempotent prompt_complete turn ids already delivered, scoped by session. */
  private readonly seenTurnIds = new Map<string, Set<string>>()
  private recoveryHandler?: (
    recovery: SessionSnapshotEvent | { sessionId: string; degraded: true },
    reopenGeneration?: number
  ) => Promise<void>
  /**
   * Serializes `handleEvent` dispatch across WebSocket frames. Each frame's
   * events chain onto this tail so a frame that `await`s (e.g. the
   * `subscribeSession` hop in `handleEvent`) cannot yield to a later frame
   * and let a higher `seq` advance `lastSeq` before the earlier event
   * delivers — the ordering `deliverContiguous` assumes from FIFO wire
   * delivery. Replies bypass the queue (they resolve `pending`, they don't
   * sequence events).
   */
  private eventTail: Promise<void> = Promise.resolve()
  private recoveryGenerationProvider?: (sessionId: SessionId) => number
  private reconnectPriorityProvider?: () => SessionId[]
  /** Installs the host's pending prompts a subscribe/snapshot reply carries. */
  private pendingPromptsHandler?: PendingPromptsHandler
  /** Per session and kind, the head below which those lists settle replayed requests. */
  private readonly pendingCoverage = new PendingPromptCoverage()
  private readonly wsUrl: string
  private readonly webSocketCtor: typeof WebSocket
  /**
   * Story 5.3 (AC3): transport-level reconnect listener. Fired `true` when
   * `scheduleReconnect` runs (WS drop detected) and `false` when `reconnect`
   * succeeds (socket re-opened + priority sessions re-subscribed; the rest
   * follow in the background). The store subscribes
   * to flip its `transportReconnecting` flag, which drives the non-blocking
   * `AgentConnectionLamp` overlay in `AgentChatPanel`. Desktop Tauri never
   * uses the WS transport, so the listener stays unset there.
   */
  private onReconnectStateChange?: (reconnecting: boolean, recovered?: boolean) => void
  /**
   * Story 10: coarse connection-health listener (feeds the connection-status
   * store). Fired at `openSocket` start ('connecting', skipped while a
   * reconnect cycle owns the state), on a completed fresh auth handshake ('connected', deferred to
   * `reconnect()` during a reconnect cycle so it only fires after the
   * priority sessions are re-subscribed), and in `scheduleReconnect` ('reconnecting').
   * Stays unset on Tauri desktop.
   */
  private onConnectionStateChange?: (state: AcpConnectionState) => void
  /**
   * Story 10: last emitted connection-health state, tracked so the
   * connection-status store wiring can REPLAY the current value when it
   * registers after states were already emitted (e.g. wiring that lands
   * after boot's 'connected'). Starts at 'connecting': the web client always
   * opens `/ws` at boot, so pre-connect is connecting, not healthy.
   */
  private connectionState: AcpConnectionState = 'connecting'
  /**
   * Issue #907 (F3): the server refused `authenticate` with `unauthorized`.
   * While set, `scheduleReconnect` refuses to re-arm (retrying the same
   * token can only churn) and `connect`/`request` stay dormant until a
   * successful `submitWebAuthToken` lets the next user-driven `connect()`
   * clear it. Cleared by a successful authenticate handshake (the retry
   * after a token fix) so normal reconnect behavior resumes immediately.
   */
  private tokenHalted = false
  /** Fires after `RECONNECT_STABLE_MS` of stable connection to reset the backoff attempt counter. */
  private stableTimer: ReturnType<typeof setTimeout> | null = null
  /** Epoch-ms of the last reconnect attempt start (rate-limits wake expedites). */
  private lastReconnectAttemptAt = 0
  /** Per-session resubscribe retry (CLI-F1): one failing session never tears the socket down. */
  private readonly sessionRetry = new SessionResubscribeRetry({
    run: (sid, mode) => this.retrySessionSubscription(sid, mode),
    onGiveUp: (sid, err) => this.giveUpSessionSubscription(sid, err),
    canRun: () => this.isSocketLive(),
    onChange: () => this.emitResyncing()
  })
  /**
   * AD-15: the host refused `authenticate` with `protocol_version_mismatch`
   * or `invalid_client_identity`. Neither can succeed on retry, so the
   * reconnect loop and `connect()` stay dormant for the rest of the page
   * (a version mismatch reloads the page once via the shared helper).
   */
  private protocolHalted: AcpTransportError | null = null
  /**
   * The host closed the socket with `1001` (it stopped on purpose). While set,
   * no backoff loop runs and `connect()` refuses to open a socket: the slow
   * health probe (or a user retry) clears it once the host answers.
   */
  private hostOffline = false
  private hasAuthenticatedOnce = false
  private firstUnreachableAt: number | null = null
  /**
   * Reconnect retries armed since the host last answered (authenticate reply
   * or a stable connection). Unlike {@link reconnectAttempt} — the backoff
   * ladder position, which only `RECONNECT_STABLE_MS` resets — this counts
   * the unreachable streak the `host-offline` budget gates on. A flapping
   * link that connects, authenticates and drops again inside 20 s resets
   * here on every authenticate, so a reachable host never trips the budget.
   */
  private unreachableAttempts = 0
  private offlineTargetHost: SavedHost | null = null
  /** The saved host the last `openSocket` resolved — kept past authenticate so a
   * mid-session death can still probe every saved route. */
  private selectedSavedHost: SavedHost | null = null
  /**
   * When the current host-unreachable episode began (epoch ms), or null while
   * the host is reachable. Mirrors `firstUnreachableAt` for the remote-host
   * window; entries straight into `host-offline` (a 1001 before the first
   * authenticate, a local/explicit socket) start it at entry. Drives the
   * `/health` probe cadence: fast while the episode is younger than
   * `INITIAL_UNREACHABLE_BUDGET_MS`, slow after.
   */
  private offlineSince: number | null = null
  private currentDirectSocketUrl: string | null = null
  private readonly explicitUrl: boolean
  private readonly hostProbe = new HostOfflineMonitor(
    () => this.onHostAnswered(),
    () => this.hostProbeIntervalMs(),
    () => this.probeOfflineTargetHealth()
  )
  private readonly savedHostProvider: SavedHostProvider
  private readonly routeProbe?: RouteProbe<WebSocket>
  private readonly deviceAuth = new DeviceAuth()
  private authenticatedDeviceId: string | null = null
  private authenticatedDeviceAccess: DeviceAccess | null = null
  private approvalPollGeneration = 0
  private approvalPollAbort: AbortController | null = null
  private deviceChallenge: DeviceChallenge | null = null
  private deviceChallengePin: { hostId: string; publicSpki: string } | null = null
  private deviceChallengeFailure: Error | null = null
  private deviceChallengeAbsent = false
  private readonly deviceChallengeWaiters = new Set<() => void>()
  private authenticateRoutePayload?: RouteAuthenticatePayloadFactory
  private readonly connectivityEpoch: ConnectivityEpoch
  private activeSavedHost: SavedHost | null = null
  private authenticatedHostId: string | null = null
  private readonly hostIdListeners = new Set<(hostId: string | null) => void>()
  private activeRoute: SavedHost['routes'][number] | null = null
  private readonly routeSwitchPolicy = new RouteSwitchPolicy()
  private standbyProbe: {
    route: SavedHost['routes'][number]
    controller: AbortController
    socket: WebSocket | null
    timer: ReturnType<typeof setTimeout> | null
  } | null = null
  private standbyRetryTimer: ReturnType<typeof setTimeout> | null = null

  constructor(opts?: WsAcpTransportOptions) {
    this.explicitUrl = opts?.url !== undefined
    this.wsUrl =
      opts?.url ?? (typeof window !== 'undefined' ? resolveWsUrl() : 'ws://127.0.0.1:8080/ws')
    this.webSocketCtor = opts?.WebSocketImpl ?? WebSocket
    const savedHostOption = opts?.savedHost
    this.savedHostProvider =
      savedHostOption === undefined
        ? opts?.url
          ? () => null
          : resolveSelectedSavedHost
        : typeof savedHostOption === 'function'
          ? (savedHostOption as SavedHostProvider)
          : () => savedHostOption
    this.authenticateRoutePayload = opts?.authenticateRoutePayload
    this.routeProbe = opts?.routeProbe
    this.connectivityEpoch = opts?.connectivityEpoch ?? new ConnectivityEpoch()
  }

  /**
   * Story 5.3 (AC3): register a listener for transport-level reconnect state.
   * Fired `true` on WS drop (before the reconnect timer is set) and `false`
   * on successful reconnect (after the priority sessions are re-subscribed). Does NOT fire
   * on the initial `connect()` — only on reconnect transitions.
   */
  setReconnectListener(listener: (reconnecting: boolean, recovered?: boolean) => void): void {
    this.onReconnectStateChange = listener
  }
  /**
   * Story 10: register the coarse connection-health listener. Unlike
   * `setReconnectListener`, this DOES fire for the initial connect
   * ('connecting' → 'connected') so the StatusBar indicator can show boot
   * progress, not only drop/recovery.
   */
  setConnectionStateListener(listener: (state: AcpConnectionState) => void): void {
    this.onConnectionStateChange = listener
  }
  /**
   * Story 10: the current connection-health state (the last value emitted to
   * the listener). Used by the connection-status store wiring to replay
   * already-emitted states a late-registered listener missed.
   */
  getConnectionState(): AcpConnectionState {
    return this.connectionState
  }

  /**
   * The user's Reconnect. In `host-offline` it opens the socket again through the
   * route race, as opening the host from the Connect list does, instead of waiting
   * on `/health`: a route whose `/health` cannot answer (an edge refusal, a dead
   * tunnel next to a live relay) must not leave the button doing nothing. Inside
   * the quiet unreachable window it probes now and cuts the backoff short.
   */
  retryHostOffline(): void {
    if (this.disposed || this.tokenHalted) return
    if (this.hostOffline) {
      this.hostProbe.stop()
      this.onHostAnswered()
      return
    }
    this.hostProbe.probeNow()
    this.expediteReconnect()
  }

  /** Record + emit a connection-health transition (single funnel so the
   * replayable `connectionState` can never drift from what listeners saw). */
  private emitConnectionState(state: AcpConnectionState): void {
    this.connectionState = state
    this.onConnectionStateChange?.(state)
  }

  /**
   * Terminal token-class refusal: halt the reconnect backoff loop (retrying
   * the same credential can never succeed), close the overlay, and report the
   * channel down so the UI matches the deliberately halted state. Reset the
   * backoff exponent too: recovery goes through the user-driven connect(),
   * so the first post-recovery blip starts from the base delay.
   */
  private invalidateApprovalPoll(): void {
    this.approvalPollGeneration += 1
    this.approvalPollAbort?.abort()
    this.approvalPollAbort = null
  }

  private haltTokenReconnect(source: string): void {
    this.invalidateApprovalPoll()
    this.tokenHalted = true
    this.reconnecting = false
    this.emitResyncing()
    this.reconnectAttempt = 0
    this.unreachableAttempts = 0
    this.onReconnectStateChange?.(false, false)
    this.emitConnectionState('disconnected')
    flagWebAuthUnauthorized(source)
    try {
      this.socket?.close()
    } catch {
      /* ignore — already closing */
    }
  }

  setRecoveryHandler(
    handler: (
      recovery: SessionSnapshotEvent | { sessionId: string; degraded: true },
      reopenGeneration?: number
    ) => Promise<void>
  ): void {
    this.recoveryHandler = handler
  }

  setRecoveryGenerationProvider(provider: (sessionId: SessionId) => number): void {
    this.recoveryGenerationProvider = provider
  }

  setReconnectPriorityProvider(provider: () => SessionId[]): void {
    this.reconnectPriorityProvider = provider
  }

  setResyncListener(listener: (sessionIds: readonly SessionId[]) => void): void {
    this.onResyncChange = listener
  }

  prioritizeResubscribe(sessionId: SessionId): void {
    this.resync.promote(sessionId)
  }

  /**
   * Report the sessions not yet resynced. While the channel is reconnecting
   * every chat already shows it, so none is reported then: the store hears
   * about the background sessions once, as the channel goes live.
   */
  private emitResyncing(): void {
    const ids = this.reconnecting
      ? []
      : [...new Set([...this.resync.sessionIds(), ...this.sessionRetry.sessionIds()])].sort()
    const key = ids.join('\n')
    if (key === this.reportedResyncing) return
    this.reportedResyncing = key
    this.onResyncChange?.(ids)
  }

  setPendingPromptsHandler(handler: PendingPromptsHandler): void {
    this.pendingPromptsHandler = handler
  }

  /**
   * Issue #1595: a `permission_request` is not in the durable log, so neither a
   * snapshot nor a replay from a cursor past it brings it back after a
   * reconnect. A question or elicitation is in the log, but the history
   * watermark drops its replay and nothing marks it answered. The reply's
   * pending lists are the host's truth for all three: hand them to the store
   * and let them settle every request of a listed kind at or below the head.
   */
  private installPendingPrompts(sessionId: string, reply: { headSeq?: number } | undefined): void {
    const prompts = readPendingPrompts(sessionId, reply)
    this.pendingCoverage.note(sessionId, reply?.headSeq, prompts)
    if (
      !prompts.permissions &&
      !prompts.questions &&
      !prompts.elicitations &&
      !prompts.mcpInstalls &&
      !prompts.comuState
    ) {
      return
    }
    const restored = pendingPromptCounts(prompts)
    if (restored) {
      void logFrontendError({
        level: 'info',
        source: 'WsAcpTransport.pendingPrompts',
        message: `Session ${sessionId} restores pending requests from the host: ${restored}`
      })
    }
    this.pendingPromptsHandler?.(sessionId, prompts)
  }

  /**
   * The recovery path's install of a reply's pending prompts, gated like the
   * transcript install: a close/delete/reopen during the round-trip makes the
   * reply stale, and it must not restore prompts into the replaced session.
   * A stale reply also covers no replay (the next subscribe records its own).
   */
  private installRecoveredPendingPrompts(
    sessionId: SessionId,
    reply: { headSeq?: number } | undefined,
    reopenGeneration: number | undefined
  ): void {
    if (
      reopenGeneration !== undefined &&
      this.recoveryGenerationProvider?.(sessionId) !== reopenGeneration
    ) {
      this.pendingCoverage.forget(sessionId)
      void logFrontendError({
        level: 'info',
        source: 'WsAcpTransport.pendingPrompts',
        message: `Session ${sessionId} was reopened during recovery; its stale pending requests are not restored`
      })
      return
    }
    this.installPendingPrompts(sessionId, reply)
  }

  getSessionCursor(sessionId: SessionId): SessionCursor | null {
    const lastSeq = this.lastSeq.get(sessionId)
    if (lastSeq === undefined) return null
    return { lastSeq, logEpoch: this.logEpochs.get(sessionId) ?? null }
  }

  async fetchSessionCursor(sessionId: SessionId): Promise<SessionCursor> {
    // R2: proactively fetch the server watermark (NOT only on a STALE error)
    // so a refreshed transport seeds its cursor before its first subscribe.
    await this.connect()
    const reply = await this.request<SessionCursorReply>('get_session_cursor', { sessionId })
    return { lastSeq: reply?.watermark ?? 0, logEpoch: reply?.logEpoch ?? null }
  }

  seedSessionCursor(sessionId: SessionId, cursor: SessionCursor): void {
    // Seed the in-memory cursor without subscribing so the subsequent
    // `resumeSession`/`subscribeSession` built-in re-subscribe resumes from
    // the server cursor (replays only the gap), not a dead per-instance 0.
    // A zero cursor still names an epoch: keeping the old pair would pair a
    // stale `lastSeq` with a new epoch (or the reverse).
    if (cursor.lastSeq <= 0) {
      this.lastSeq.delete(sessionId)
    } else {
      this.lastSeq.set(sessionId, cursor.lastSeq)
    }
    if (cursor.logEpoch) this.logEpochs.set(sessionId, cursor.logEpoch)
    else this.logEpochs.delete(sessionId)
  }

  /** Forget a session's cursor (its next subscribe starts a fresh log view). */
  private clearCursor(sessionId: string): void {
    this.lastSeq.delete(sessionId)
    this.logEpochs.delete(sessionId)
    this.headSeqs.delete(sessionId)
    this.pendingCoverage.forget(sessionId)
  }

  async connect(): Promise<void> {
    // Disposed first: a torn-down transport is a silent no-op, never a
    // rejection (matches the pre-halt contract for late callers).
    if (this.disposed) return
    if (isHostedFleetLobbyActive()) {
      throw new AcpTransportError('closed', 'no host selected')
    }
    // Issue #907 (F3): while a token-class refusal is outstanding, the
    // channel is deliberately down — the token-entry screen is up and the
    // user has not yet submitted a (possibly new) token. Stay dormant: the
    // first `connect()` AFTER `submitWebAuthToken` accepted a token clears
    // the flag below and reconnects normally.
    if (this.tokenHalted) {
      // The halt only persists while the gate still considers the session
      // unauthorized. A successful token submission flips the gate to 'ok'
      // (web-auth-gate `submitWebAuthToken`), which is the transport's only
      // observable signal that the user supplied a fresh token — clear the
      // halt and let this connect() proceed so the next request() recovers
      // the channel on the spot.
      if (getWebAuthGateState().status === 'ok') {
        this.tokenHalted = false
      } else {
        throw new AcpTransportError(WS_ERROR_CODES.UNAUTHORIZED, 'web auth token rejected')
      }
    }
    // AD-15: protocol mismatch / bad identity never recovers in this page
    // (a reload replaces the transport); keep refusing instead of churning.
    if (this.protocolHalted) throw this.protocolHalted
    // The host stopped on purpose: do not open a socket against it. The health
    // probe reconnects once the host answers.
    if (this.hostOffline) {
      throw new AcpTransportError('closed', 'host is offline')
    }
    this.attachVisibilityListeners()
    if (this.socket?.readyState === WebSocket.OPEN && this.authed) return
    // A device approval poll is watching this open, not yet authenticated
    // socket. Re-racing would close it and restart the poll; the poll closes
    // it after approval so the reconnect authenticates.
    if (
      this.approvalPollAbort &&
      this.socket?.readyState === WebSocket.OPEN &&
      !this.authed &&
      !this.connecting
    ) {
      throw new AcpTransportError('DEVICE_PENDING', 'Device approval pending')
    }
    if (this.connecting) return this.connecting
    this.connecting = this.openSocket()
    if (canUseDeviceSession()) trackDeviceHandshake(this.connecting)
    try {
      await this.connecting
    } finally {
      this.connecting = null
    }
  }

  dispose(): void {
    this.disposed = true
    this.invalidateApprovalPoll()
    this.watches.dispose()
    this.detachVisibilityListeners()
    this.clearHeartbeat()
    this.clearStableTimer()
    this.sessionRetry.cancelAll()
    this.resync.clear()
    this.hostProbe.stop()
    this.clearStandbyMonitor()
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer)
      this.reconnectTimer = null
    }
    for (const [, p] of this.pending) {
      if (p.timer) clearTimeout(p.timer)
      p.reject(new AcpTransportError('closed', 'transport disposed'))
    }
    this.pending.clear()
    this.subscribeProgressAt.clear()
    this.socket?.close()
    this.socket = null
    this.connectivityEpoch.dispose()
  }

  async subscribeSession(
    sessionId: SessionId,
    lastSeq?: number | null,
    force = false
  ): Promise<void> {
    return this.subscribeInternal(sessionId, lastSeq, force)
  }

  /**
   * `subscribeSession` with an optional per-attempt `timeoutMs` override so the
   * reconnect resubscribe pass can bound ONE session's `subscribe` more tightly
   * than the generic request timer (CLI-F1/F3).
   */
  private async subscribeInternal(
    sessionId: SessionId,
    lastSeq?: number | null,
    force = false,
    timeoutMs?: number
  ): Promise<void> {
    await this.connect()
    let cursor = lastSeq
    // Skip no-op re-subscribe when already live-subscribed (sendPrompt path),
    // unless the reconnect pass has not resubscribed this chat yet or its
    // retry waits on a timer (that retry runs now instead).
    if (!force && lastSeq === undefined && this.subscribed.has(sessionId)) {
      const inFlight = this.resync.inFlightFor(sessionId) ?? this.sessionRetry.runNow(sessionId)
      if (inFlight) return inFlight
      if (!this.resync.isOwed(sessionId)) return
      // Subscribe it now, from the cursor the pass would use.
      cursor = this.lastSeq.get(sessionId) ?? 0
    }
    // A claimed chat may hold up the priority pass, so it gets the pass's timeout.
    const owedRun = this.resync.claim(sessionId, () =>
      this.subscribeNow(sessionId, cursor, timeoutMs ?? RESUBSCRIBE_TIMEOUT_MS)
    )
    if (!owedRun) return this.subscribeNow(sessionId, cursor, timeoutMs)
    try {
      await owedRun
    } catch (error) {
      // The pass no longer owes this chat, so a failure here is ours to hand off.
      this.handOffFailedSubscription(sessionId, error)
      throw error
    }
  }

  private async subscribeNow(
    sessionId: SessionId,
    lastSeq: number | null | undefined,
    timeoutMs?: number
  ): Promise<void> {
    // Events can overtake the reply on the wire: hold them until the reply
    // says where the replay ends.
    this.beginSync(sessionId)
    let completed = false
    try {
      await this.requestSubscription(sessionId, lastSeq, timeoutMs)
      completed = true
    } finally {
      this.endSync(sessionId, completed)
    }
  }

  private async requestSubscription(
    sessionId: SessionId,
    lastSeq: number | null | undefined,
    timeoutMs?: number
  ): Promise<void> {
    this.subscribed.add(sessionId)
    const payload: { sessionId: string; lastSeq?: number; logEpoch?: string } = { sessionId }
    if (lastSeq != null) {
      payload.lastSeq = lastSeq
    } else if (lastSeq === undefined && this.lastSeq.has(sessionId)) {
      payload.lastSeq = this.lastSeq.get(sessionId)
    }
    // lastSeq === null → omit field → server live-only (stale recovery).
    // A cursor is only meaningful with the epoch it was issued under.
    const epoch = this.logEpochs.get(sessionId)
    if (payload.lastSeq !== undefined && epoch) payload.logEpoch = epoch
    if ((payload.lastSeq ?? 0) > 0 && !epoch) {
      // A nonzero cursor with no epoch to verify it against cannot be trusted:
      // applying events behind it would drop new ones as duplicates. Skip the
      // replay (the host would stream events we would throw away) and recover
      // instead: a snapshot (which also registers the live subscription) in
      // server history mode, or a live-only subscribe reported as degraded.
      this.clearCursor(sessionId)
      await this.recoverSession(sessionId, timeoutMs)
      return
    }
    let reply: SessionSubscribeReply | undefined
    // A close/delete/reopen during the round-trip makes the reply's approvals stale.
    const reopenGeneration = this.recoveryGenerationProvider?.(sessionId)
    try {
      reply = await this.request<SessionSubscribeReply>('subscribe', payload, timeoutMs)
    } catch (err) {
      if (err instanceof AcpTransportError && err.code === WS_ERROR_CODES.STALE) {
        await this.recoverSession(sessionId, timeoutMs)
        return
      }
      throw err
    }
    this.installRecoveredPendingPrompts(sessionId, reply, reopenGeneration)
    const replyEpoch = reply?.logEpoch
    if (!replyEpoch) return
    if (epoch && epoch !== replyEpoch && this.lastSeq.has(sessionId)) {
      // The host answered under a different log than our cursor (a subscribe
      // sent without the cursor, so the host could not refuse it): `lastSeq`
      // means nothing in it, and applying events behind it would drop new
      // ones as duplicates. Snapshot instead.
      void logFrontendError({
        level: 'info',
        source: 'WsAcpTransport.subscribe',
        message: `Session ${sessionId} log epoch changed under the cursor; installing a snapshot`
      })
      this.clearCursor(sessionId)
      await this.recoverSession(sessionId, timeoutMs)
      return
    }
    this.logEpochs.set(sessionId, replyEpoch)
    // Seqs up to the head are replay (holes allowed); above it they must be
    // contiguous. Without a head the cursor itself is the frontier.
    if (typeof reply?.headSeq === 'number') this.headSeqs.set(sessionId, reply.headSeq)
  }

  /**
   * Stale/degraded recovery for one session: install an atomic server-history
   * snapshot (server history mode) or resubscribe live-only and report the
   * degradation. Used by a `stale` subscribe reply, by a discontinuity in the
   * live stream and by the per-session retry once cursor resubscribes keep
   * failing.
   */
  private async recoverSession(sessionId: SessionId, timeoutMs?: number): Promise<void> {
    // First statement, before any await: events that arrive from here on wait
    // for the snapshot instead of racing it.
    this.beginSync(sessionId)
    let completed = false
    try {
      await this.connect()
      this.subscribed.add(sessionId)
      // Capture the store's reopen generation BEFORE the recovery
      // round-trip: a close/delete/reopen during the await invalidates it
      // and the store rejects the late install so recovery cannot
      // resurrect a torn-down or replaced session.
      const reopenGeneration = this.recoveryGenerationProvider?.(sessionId)
      if (this.negotiatedHistoryMode === 'server') {
        const recovery = await this.request<SessionSnapshotEvent>(
          'recover_session_snapshot',
          { sessionId },
          timeoutMs
        )
        this.lastSeq.set(sessionId, recovery.watermark)
        this.headSeqs.set(sessionId, recovery.headSeq ?? recovery.watermark)
        if (recovery.logEpoch) this.logEpochs.set(sessionId, recovery.logEpoch)
        else this.logEpochs.delete(sessionId)
        this.seenTurnIds.delete(sessionId)
        await this.recoveryHandler?.(recovery, reopenGeneration)
        this.installRecoveredPendingPrompts(sessionId, recovery, reopenGeneration)
        // handle_recover_session_snapshot server-side re-registers the
        // subscription for continued live delivery — no separate subscribe
        // call needed here.
      } else {
        this.clearCursor(sessionId)
        this.seenTurnIds.delete(sessionId)
        const reply = await this.request<SessionSubscribeReply | undefined>(
          'subscribe',
          { sessionId },
          timeoutMs
        )
        if (typeof reply?.headSeq === 'number') this.headSeqs.set(sessionId, reply.headSeq)
        if (reply?.logEpoch) this.logEpochs.set(sessionId, reply.logEpoch)
        this.installRecoveredPendingPrompts(sessionId, reply, reopenGeneration)
        await this.recoveryHandler?.({ sessionId, degraded: true }, reopenGeneration)
      }
      completed = true
      this.resync.settle(sessionId)
    } finally {
      this.endSync(sessionId, completed)
    }
  }

  private beginSync(sessionId: string): void {
    this.syncGate.begin(sessionId, this.lastSeq.get(sessionId) ?? 0)
  }

  /**
   * End one sync level. When the outermost one ends successfully, the held
   * events are judged against the cursor the reply installed. A failed sync
   * drops them (its reply never named a replay boundary; a hole they leave is
   * caught by the next live event or the resubscribe replay) but still acts on
   * a held `gap`.
   */
  private endSync(sessionId: string, completed: boolean): void {
    const result = this.syncGate.end(sessionId)
    if (!result) return
    if (!completed) {
      // A failed sync drops what it held, but a held `gap` is the host's only
      // word that LOSSY events went missing (nothing may follow to expose it):
      // repair it while the socket is up. A dead socket's reconnect pass
      // resubscribes from the cursor, which replays the hole.
      if (this.isSocketLive() && result.held.some((item) => item.kind === 'gap')) {
        this.recoverInBackground(sessionId, 'gap frame during a failed sync')
      }
      return
    }
    if (result.lost) {
      this.recoverInBackground(sessionId, 'the held-event buffer overflowed during a sync')
    }
    for (const item of result.held) {
      if (item.kind === 'gap') {
        // The drop may lie past the head the sync installed, with no later
        // event to expose it: always act on it.
        this.recoverInBackground(sessionId, 'gap frame during a sync')
        continue
      }
      this.applyHeldEvent(sessionId, item.evt, result.floorSeq)
    }
  }

  /**
   * Apply an event held during a sync. A `permission_request` is not in the
   * durable log, so a snapshot never carries it even when its seq is below the
   * snapshot's head: one that arrived during the sync and was not applied before
   * it is still delivered (without a seq, which the store would read as covered
   * by the snapshot) so the user can answer it — unless the reply's pending
   * list already settled it.
   */
  private applyHeldEvent(sessionId: string, evt: WsEvent, floorSeq: number): void {
    const last = this.lastSeq.get(sessionId) ?? 0
    const head = this.headSeqs.get(sessionId) ?? last
    if (
      evt.type === 'permission_request' &&
      !this.pendingCoverage.covers(sessionId, evt) &&
      evt.seq > floorSeq &&
      judgeEvent(last, head, evt.seq) === 'duplicate'
    ) {
      this.emitLocal(evt.type, evt.payload)
      return
    }
    this.applySessionEvent(sessionId, evt)
  }

  /**
   * A discontinuity in the live stream (a skipped seq or a `gap` frame): install
   * a snapshot in the background, one in flight per session. A failure hands the
   * session to its own bounded retry, which degrades it to snapshot + live; it
   * never takes the socket down.
   */
  private recoverInBackground(sessionId: string, reason: string): void {
    if (this.disposed || !this.subscribed.has(sessionId) || this.syncGate.isSyncing(sessionId)) {
      return
    }
    void logFrontendError({
      level: 'info',
      source: 'WsAcpTransport.discontinuity',
      message: `Session ${sessionId} stream is discontinuous (${reason}); installing a snapshot`
    })
    this.recoverSession(sessionId).catch((error) =>
      this.handOffFailedSubscription(sessionId, error)
    )
  }

  /** A subscribe outside the reconnect pass failed: retry it alone, or drop a session the host no longer knows. */
  private handOffFailedSubscription(sessionId: string, error: unknown): void {
    if (this.disposed || !this.subscribed.has(sessionId)) return
    if (error instanceof AcpTransportError && error.code === WS_ERROR_CODES.NOT_FOUND) {
      this.dropObsoleteSession(sessionId)
      return
    }
    if (this.isSocketLive()) this.sessionRetry.schedule(sessionId, error)
    // A dead socket: the reconnect pass resubscribes every session.
  }

  onEvent<T>(eventName: string, callback: (payload: T, eventSeq?: number) => void): () => void {
    const wsType = toWsEventType(eventName)
    let set = this.listeners.get(wsType)
    if (!set) {
      set = new Set()
      this.listeners.set(wsType, set)
    }
    const wrapped: EventListener = (payload, eventSeq) => callback(payload as T, eventSeq)
    set.add(wrapped)
    // Ensure socket is up so events can arrive.
    void this.connect().catch(console.error)
    return () => {
      set?.delete(wrapped)
      if (set && set.size === 0) this.listeners.delete(wsType)
    }
  }

  // --- Desktop-only / short-circuit methods --------------------------------

  async installRegistryBinary(
    _request: InstallAcpRegistryBinaryRequest
  ): Promise<InstallAcpRegistryBinaryOutcome> {
    throw new AcpTransportError('unsupported', 'Registry binary install is desktop-only')
  }

  /**
   * CAP-6 / Story 9: host-owned verified-atomic install. The WS transport
   * routes the install through the authenticated WS connection
   * (`install_acp_agent`), NOT a separate HTTP POST — the server's
   * `handle_install_acp_agent` resolves the agent by id from the trusted
   * catalog, downloads + verifies sha256 + atomically activates. `handleReply`
   * maps the WS reply: success → resolve with the `InstallOutcome` payload
   * `{ command, args }`; failure → reject with `AcpTransportError` carrying
   * the install-specific SCREAMING_SNAKE_CASE code (via
   * `WsReply::err_with_code`, byte-identical to the Tauri `IpcResult.code` +
   * HTTP `IpcBody.code`). The request is `{ agentId }` only; the host resolves
   * everything from the trusted catalog.
   */
  async installAcpAgent(
    agentId: string,
    options?: CommandCallOptions
  ): Promise<InstallAcpRegistryBinaryOutcome> {
    return this.request<InstallAcpRegistryBinaryOutcome>(
      'install_acp_agent',
      { agentId },
      undefined,
      options
    )
  }

  /** `list_acp_catalog`: the host-resolved catalog (see {@link AcpTransport.listCatalog}). */
  async listCatalog(refresh = false): Promise<AcpCatalog> {
    return this.request<AcpCatalog>('list_acp_catalog', { refresh })
  }

  /** `get_acp_agent_overlay`: see {@link AcpTransport.getAgentOverlay}. */
  async getAgentOverlay(): Promise<AcpAgentOverlay> {
    return this.request<AcpAgentOverlay>('get_acp_agent_overlay', {})
  }

  /** `search_mcp_catalog`: one page of the host's MCP catalog (see {@link AcpTransport.searchMcpCatalog}). */
  async searchMcpCatalog(request: McpCatalogSearchRequest): Promise<McpCatalogPage> {
    return this.request<McpCatalogPage>('search_mcp_catalog', request)
  }

  async getMcpCatalogStatus(): Promise<McpCatalogStatus> {
    return this.request<McpCatalogStatus>('get_mcp_catalog_status', {})
  }

  async setMcpCatalogSync(enabled: boolean): Promise<McpCatalogStatus> {
    return this.request<McpCatalogStatus>('set_mcp_catalog_sync', { enabled })
  }

  async describeMcpInstall(request: McpInstallFormRequest): Promise<McpInstallFormReply> {
    return this.request<McpInstallFormReply>('describe_mcp_install', request)
  }

  async planMcpInstall(request: McpInstallPlanRequest): Promise<McpInstallPlanReply> {
    return this.request<McpInstallPlanReply>('plan_mcp_install', request)
  }

  async commitMcpInstall(request: McpInstallCommitRequest): Promise<McpInstallCommitResult> {
    return this.request<McpInstallCommitResult>('commit_mcp_install', request)
  }

  async cancelMcpInstall(request: McpInstallCancelRequest): Promise<Record<string, never>> {
    return this.request<Record<string, never>>('cancel_mcp_install', request)
  }

  async getMcpCatalogIcon(name: string): Promise<McpCatalogIconPayload> {
    return this.request<McpCatalogIconPayload>('get_mcp_catalog_icon', { name })
  }

  /** `set_catalog_opt_in`: persist the host catalog opt-in. */
  async setCatalogOptIn(enabled: boolean): Promise<void> {
    await this.request<unknown>('set_catalog_opt_in', { enabled })
  }

  /**
   * CAP-6 / Story 8: probeRuntime is replaced by the host-resolved catalog.
   * The web client calls `acpCatalogApi.listCatalog()` (the facade) which
   * returns the host's `host.runtimes` block — the web client never probes
   * `@tauri-apps/plugin-os` or PATH locally. This method now returns the
   * host's runtime availability from the catalog; callers that only need the
   * runtime probe (the existing `useAcpAgents` hook) switch to
   * `listCatalog()` instead.
   */
  async probeRuntime(): Promise<AcpRuntimeAvailability> {
    // Delegate to the host-resolved catalog. The WS transport sends a
    // `list_acp_catalog` request; the host probes npx/uvx/node/bun/python3
    // and returns the result. This replaces the fake `{npx:true,uvx:true}`
    // hardcoded stub (CAP-6: the host is the single source of truth).
    try {
      const catalog = await this.request<AcpCatalogFromHost>('list_acp_catalog', {})
      return {
        npx: catalog.host.runtimes.npx,
        uvx: catalog.host.runtimes.uvx
      }
    } catch {
      // Degrade gracefully: if the catalog is unavailable, assume no
      // runtimes (the caller will mark agents as needs-runtime).
      return { npx: false, uvx: false }
    }
  }

  async probeMcpServer(server: McpServerConfig): Promise<ProbeResult> {
    // Web parity: POST /mcp-servers/probe runs the rmcp client on the
    // termul-server host (where stdio commands execute). The route returns
    // `IpcBody<ProbeResult>`; a `success:false` body is a transport/config
    // failure (mapped to AcpTransportError), while `success:true` carries the
    // probe outcome (which may itself be `status:'disconnected'` — that is a
    // successful probe of an unreachable server, NOT a transport failure).
    const res = await webServerMcpProbe.post(server)
    if (!res.success) {
      throw new AcpTransportError(res.code, res.error)
    }
    return res.data as ProbeResult
  }

  async setTurnTimeout(secs: number | null): Promise<void> {
    await this.postTimeLimit('turn', secs)
  }

  async setTurnIdleTimeout(secs: number | null): Promise<void> {
    await this.postTimeLimit('turnIdle', secs)
  }

  async setSessionNewTimeout(secs: number | null): Promise<void> {
    await this.postTimeLimit('sessionNew', secs)
  }

  async setSessionReopenTimeout(secs: number | null): Promise<void> {
    await this.postTimeLimit('sessionReopen', secs)
  }

  /**
   * Save one ACP time limit on the host (`POST /host/acp-time-limits`), where
   * it applies to the next turn or chat start. A `TROUPE_ACP_*` environment
   * variable on the host still wins; the host keeps it and reports
   * `source: 'env'`. A view-only connection cannot change host settings, so its
   * `FORBIDDEN` leaves the limits as they are instead of failing every page
   * load that re-sends the saved choice.
   */
  private async postTimeLimit(limit: AcpTimeLimitName, secs: number | null): Promise<void> {
    const res = await postJson<AcpTimeLimitsStatus>('/host/acp-time-limits', { limit, secs })
    if (!res.success && res.code !== 'FORBIDDEN') {
      throw new AcpTransportError(res.code, res.error)
    }
  }

  async getTimeLimits(): Promise<AcpTimeLimitsStatus> {
    const res = await getJson<AcpTimeLimitsStatus>('/host/acp-time-limits')
    if (!res.success || res.data == null) {
      throw new AcpTransportError(
        res.success ? 'NETWORK_ERROR' : res.code,
        res.success ? 'ACP time limits response had no data' : res.error
      )
    }
    return res.data
  }

  async setAgentIdleWindow(secs: number | null): Promise<void> {
    const res = await postJson<AgentIdleWindowStatus>('/host/agent-idle-window', { secs })
    if (!res.success) {
      throw new AcpTransportError(res.code, res.error)
    }
  }

  async getAgentIdleWindow(): Promise<AgentIdleWindowStatus> {
    const res = await getJson<AgentIdleWindowStatus>('/host/agent-idle-window')
    if (!res.success || res.data == null) {
      throw new AcpTransportError(
        res.success ? 'NETWORK_ERROR' : res.code,
        res.success ? 'agent idle window response had no data' : res.error
      )
    }
    return res.data
  }

  async getSubagentSettings(): Promise<SubagentSettingsView> {
    return this.request<SubagentSettingsView>('subagent_settings_get', {})
  }

  async setSubagentSettings(input: SubagentSettingsInput): Promise<SubagentSettingsView> {
    return this.request<SubagentSettingsView>('subagent_settings_set', input)
  }

  /** `fetch_acp_registry_snapshot`: the host's registry check (desktop: `acp_fetch_registry_snapshot`). */
  fetchRegistrySnapshot(reason: RegistryCheckReason): Promise<AcpRegistrySnapshot> {
    return this.request<AcpRegistrySnapshot>('fetch_acp_registry_snapshot', { reason })
  }

  // --- Agent lifecycle (desktop parity over WS) ----------------------------

  historyMode(): HistoryMode | 'tauri_store' {
    return this.negotiatedHistoryMode
  }

  /**
   * Token presented on `authenticate`: the resolved web auth token, else the
   * legacy `'dev'` placeholder ungated servers accept. The desktop carrier
   * overrides this with `null` (the process boundary is the auth).
   */
  protected authenticateToken(): string | null {
    if (
      !this.explicitUrl &&
      this.currentDirectSocketUrl &&
      !isSamePageOrigin(this.currentDirectSocketUrl)
    ) {
      return null
    }
    return getWebAuthToken() ?? 'dev'
  }

  async listPersistedSessions(): Promise<PersistedSessionSummary[]> {
    return this.request<PersistedSessionSummary[]>('list_persisted_sessions', {})
  }

  async openPersistedSession(sessionId: SessionId, lastSeq = 0): Promise<void> {
    await this.connect()
    this.subscribed.add(sessionId)
    await this.request('open_persisted_session', { sessionId, lastSeq })
  }

  async getSessionPayload(sessionId: SessionId): Promise<SessionPayload | null> {
    try {
      return await this.request<SessionPayload>('get_session_payload', { sessionId })
    } catch (err) {
      // `not_found` → the session is absent from the cache (web shows "chat
      // unavailable"); other errors propagate.
      if (err instanceof AcpTransportError && err.code === 'not_found') return null
      throw err
    }
  }

  async getSessionPayloadTail(sessionId: SessionId, limit: number): Promise<SessionPayload | null> {
    try {
      return await this.request<SessionPayload>('get_session_payload_tail', {
        sessionId,
        limit
      })
    } catch (err) {
      if (err instanceof AcpTransportError && err.code === 'not_found') return null
      throw err
    }
  }

  async getSessionPayloadBefore(
    sessionId: SessionId,
    beforeSeq: number,
    limit: number
  ): Promise<SessionPayload | null> {
    try {
      return await this.request<SessionPayload>('get_session_payload_before', {
        sessionId,
        beforeSeq,
        limit
      })
    } catch (err) {
      if (err instanceof AcpTransportError && err.code === 'not_found') return null
      throw err
    }
  }

  async listClaudeAccounts(): Promise<ClaudeAccountsSnapshot> {
    // A host older than per-chat Accounts sends no `chatAccounts`.
    const reply = await this.request<
      Omit<ClaudeAccountsSnapshot, 'chatAccounts'> & { chatAccounts?: unknown }
    >('list_claude_accounts', {})
    return { ...reply, chatAccounts: stringRecord(reply.chatAccounts) }
  }

  async listClaudeUsage(force = false): Promise<ClaudeAccountUsage[]> {
    const reply = await this.request<{ usage: ClaudeAccountUsage[] }>('list_claude_usage', {
      force
    })
    return reply?.usage ?? []
  }

  async setDefaultClaudeAccount(accountId: string): Promise<void> {
    await this.request('set_default_claude_account', { accountId })
  }

  async setProjectClaudeAccount(
    projectId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean> {
    const reply = await this.request<{ applied?: boolean }>('set_project_claude_account', {
      projectId,
      accountId,
      ...(expectedAccountId ? { expectedAccountId } : {})
    })
    return reply?.applied !== false
  }

  async setChatClaudeAccount(
    projectId: string,
    sessionId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean> {
    const reply = await this.request<{ applied?: boolean }>('set_chat_claude_account', {
      projectId,
      sessionId,
      accountId,
      ...(expectedAccountId ? { expectedAccountId } : {})
    })
    return reply?.applied !== false
  }

  async setClaudeAutoSwitch(enabled: boolean): Promise<void> {
    await this.request('set_claude_auto_switch', { enabled })
  }

  async setClaudeResume(sessionId: string, at: number | null): Promise<void> {
    await this.request('set_claude_resume', { sessionId, at })
  }

  async addClaudeAccount(name: string, options?: CommandCallOptions): Promise<ClaudeAccount> {
    return this.request<ClaudeAccount>('add_claude_account', { name }, undefined, options)
  }

  async renameClaudeAccount(accountId: string, name: string): Promise<void> {
    await this.request('rename_claude_account', { accountId, name })
  }

  async removeClaudeAccount(accountId: string): Promise<RemovedClaudeAccount> {
    const reply = await this.request<{ movedProjectIds?: unknown; movedChatIds?: unknown }>(
      'remove_claude_account',
      { accountId }
    )
    if (!Array.isArray(reply.movedProjectIds)) {
      throw new AcpTransportError(
        'protocol',
        'malformed remove_claude_account reply (missing movedProjectIds)'
      )
    }
    const ids = (list: unknown[]): string[] =>
      list.filter((id): id is string => typeof id === 'string')
    return {
      movedProjectIds: ids(reply.movedProjectIds),
      // A host older than per-chat Accounts sends no `movedChatIds`.
      movedChatIds: Array.isArray(reply.movedChatIds) ? ids(reply.movedChatIds) : []
    }
  }

  async startClaudeLinkLogin(accountId: string): Promise<string> {
    const reply = await this.request<{ url?: unknown }>('start_claude_link_login', { accountId })
    if (typeof reply.url !== 'string') {
      throw new AcpTransportError(
        'protocol',
        'malformed start_claude_link_login reply (missing url)'
      )
    }
    return reply.url
  }

  async finishClaudeLinkLogin(
    accountId: string,
    code: string,
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('finish_claude_link_login', { accountId, code }, undefined, options)
  }

  async cancelClaudeLogin(accountId: string): Promise<boolean> {
    const reply = await this.request<{ cancelled?: boolean }>('cancel_claude_login', {
      accountId
    })
    return reply.cancelled === true
  }

  async listCodexAccounts(): Promise<CodexAccountsSnapshot> {
    await this.connect()
    const reply = await this.request<
      Omit<CodexAccountsSnapshot, 'chatAccounts'> & { chatAccounts?: unknown }
    >('list_codex_accounts', {})
    return { ...reply, chatAccounts: stringRecord(reply.chatAccounts) }
  }

  async listCodexUsage(force = false): Promise<CodexAccountUsage[]> {
    await this.connect()
    const reply = await this.request<{ usage: CodexAccountUsage[] }>('list_codex_usage', { force })
    return reply?.usage ?? []
  }

  async setDefaultCodexAccount(accountId: string): Promise<void> {
    await this.connect()
    await this.request('set_default_codex_account', { accountId })
  }

  async setProjectCodexAccount(
    projectId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean> {
    await this.connect()
    const reply = await this.request<{ applied?: boolean }>('set_project_codex_account', {
      projectId,
      accountId,
      ...(expectedAccountId ? { expectedAccountId } : {})
    })
    return reply?.applied !== false
  }

  async setChatCodexAccount(
    projectId: string,
    sessionId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean> {
    await this.connect()
    const reply = await this.request<{ applied?: boolean }>('set_chat_codex_account', {
      projectId,
      sessionId,
      accountId,
      ...(expectedAccountId ? { expectedAccountId } : {})
    })
    return reply?.applied !== false
  }

  async setCodexAutoSwitch(enabled: boolean): Promise<void> {
    await this.connect()
    await this.request('set_codex_auto_switch', { enabled })
  }

  async setCodexResume(sessionId: string, at: number | null): Promise<void> {
    await this.connect()
    await this.request('set_codex_resume', { sessionId, at })
  }

  async addCodexAccount(name: string, options?: CommandCallOptions): Promise<CodexAccount> {
    await this.connect()
    return this.request<CodexAccount>('add_codex_account', { name }, undefined, options)
  }

  async renameCodexAccount(accountId: string, name: string): Promise<void> {
    await this.connect()
    await this.request('rename_codex_account', { accountId, name })
  }

  async removeCodexAccount(accountId: string): Promise<RemovedCodexAccount> {
    await this.connect()
    const reply = await this.request<{ movedProjectIds?: unknown; movedChatIds?: unknown }>(
      'remove_codex_account',
      { accountId }
    )
    if (!Array.isArray(reply.movedProjectIds)) {
      throw new AcpTransportError(
        'protocol',
        'malformed remove_codex_account reply (missing movedProjectIds)'
      )
    }
    const ids = (list: unknown[]): string[] =>
      list.filter((id): id is string => typeof id === 'string')
    return {
      movedProjectIds: ids(reply.movedProjectIds),
      // A host older than per-chat Accounts sends no `movedChatIds`.
      movedChatIds: Array.isArray(reply.movedChatIds) ? ids(reply.movedChatIds) : []
    }
  }

  async startCodexAccountLogin(
    accountId: string,
    config: AgentConfig,
    options?: CommandCallOptions
  ): Promise<SpawnAgentResult> {
    await this.connect()
    return this.request<SpawnAgentResult>(
      'start_codex_account_login',
      { accountId, config },
      undefined,
      options
    )
  }

  async listAntigravityAccounts(): Promise<AntigravityAccountsSnapshot> {
    await this.connect()
    const reply = await this.request<
      Omit<AntigravityAccountsSnapshot, 'chatAccounts'> & { chatAccounts?: unknown }
    >('list_antigravity_accounts', {})
    return { ...reply, chatAccounts: stringRecord(reply.chatAccounts) }
  }

  async listAntigravityUsage(force = false): Promise<AntigravityAccountUsage[]> {
    await this.connect()
    const reply = await this.request<{ usage: AntigravityAccountUsage[] }>(
      'list_antigravity_usage',
      { force }
    )
    return reply?.usage ?? []
  }

  async checkAntigravityUsage(
    accountId: string,
    config: AgentConfig,
    options?: CommandCallOptions
  ): Promise<AntigravityAccountUsage> {
    await this.connect()
    const reply = await this.request<{ usage: AntigravityAccountUsage }>(
      'check_antigravity_usage',
      { accountId, config },
      undefined,
      options
    )
    return reply.usage
  }

  async setDefaultAntigravityAccount(accountId: string): Promise<void> {
    await this.connect()
    await this.request('set_default_antigravity_account', { accountId })
  }

  async setProjectAntigravityAccount(
    projectId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean> {
    await this.connect()
    const reply = await this.request<{ applied?: boolean }>('set_project_antigravity_account', {
      projectId,
      accountId,
      ...(expectedAccountId ? { expectedAccountId } : {})
    })
    return reply?.applied !== false
  }

  async setChatAntigravityAccount(
    projectId: string,
    sessionId: string,
    accountId: string | null,
    expectedAccountId?: string
  ): Promise<boolean> {
    await this.connect()
    const reply = await this.request<{ applied?: boolean }>('set_chat_antigravity_account', {
      projectId,
      sessionId,
      accountId,
      ...(expectedAccountId ? { expectedAccountId } : {})
    })
    return reply?.applied !== false
  }

  async setAntigravityAutoSwitch(enabled: boolean): Promise<void> {
    await this.connect()
    await this.request('set_antigravity_auto_switch', { enabled })
  }

  async setAntigravityResume(sessionId: string, at: number | null): Promise<void> {
    await this.connect()
    await this.request('set_antigravity_resume', { sessionId, at })
  }

  async addAntigravityAccount(
    name: string,
    options?: CommandCallOptions
  ): Promise<AntigravityAccount> {
    await this.connect()
    return this.request<AntigravityAccount>('add_antigravity_account', { name }, undefined, options)
  }

  async renameAntigravityAccount(accountId: string, name: string): Promise<void> {
    await this.connect()
    await this.request('rename_antigravity_account', { accountId, name })
  }

  async removeAntigravityAccount(accountId: string): Promise<RemovedAntigravityAccount> {
    await this.connect()
    const reply = await this.request<{ movedProjectIds?: unknown; movedChatIds?: unknown }>(
      'remove_antigravity_account',
      { accountId }
    )
    if (!Array.isArray(reply.movedProjectIds)) {
      throw new AcpTransportError(
        'protocol',
        'malformed remove_antigravity_account reply (missing movedProjectIds)'
      )
    }
    const ids = (list: unknown[]): string[] =>
      list.filter((id): id is string => typeof id === 'string')
    return {
      movedProjectIds: ids(reply.movedProjectIds),
      // A host older than per-chat Accounts sends no `movedChatIds`.
      movedChatIds: Array.isArray(reply.movedChatIds) ? ids(reply.movedChatIds) : []
    }
  }

  async startAntigravityAccountLogin(
    accountId: string,
    config: AgentConfig,
    options?: CommandCallOptions
  ): Promise<SpawnAgentResult> {
    await this.connect()
    return this.request<SpawnAgentResult>(
      'start_antigravity_account_login',
      { accountId, config },
      undefined,
      options
    )
  }

  async spawnAgent(
    config: AgentConfig,
    options?: CommandCallOptions,
    projectId?: string | null,
    sessionId?: string | null
  ): Promise<SpawnAgentResult> {
    return this.request<SpawnAgentResult>(
      'spawn_agent',
      { config, projectId: projectId ?? null, sessionId: sessionId ?? null },
      undefined,
      options
    )
  }

  async killAgent(agentId: AgentId): Promise<void> {
    await this.request('kill_agent', { agentId })
  }

  async listAgents(): Promise<AgentId[]> {
    // CAP-11: `list_agents` now returns identity-rich summaries; the legacy
    // id-array consumer contract is preserved by mapping `.id`. A pre-CAP-11
    // server still returns bare id strings — tolerate both shapes.
    const entries = await this.request<Array<WsAgentSummary | string>>('list_agents', {})
    return entries.map((entry) => (typeof entry === 'string' ? entry : entry.id))
  }

  async listAgentDetails(): Promise<WsAgentSummary[]> {
    return this.request<WsAgentSummary[]>('list_agents', {})
  }

  async deleteSession(sessionId: SessionId): Promise<boolean> {
    const payload: DeleteSessionPayload = { sessionId }
    return this.request<boolean>('delete_session', payload)
  }

  async deleteEmptySession(sessionId: SessionId): Promise<EmptySessionDelete> {
    const payload: DeleteSessionPayload = { sessionId, onlyIfEmpty: true }
    let reply: boolean | { deleted?: boolean; kept?: boolean }
    try {
      reply = await this.request<boolean | { deleted?: boolean; kept?: boolean }>(
        'delete_session',
        payload
      )
    } catch (error) {
      // An older host refuses the unknown `onlyIfEmpty` field as `unsupported`.
      // It cannot check, so it gets the plain delete it always had.
      if (!(error instanceof AcpTransportError) || error.code !== 'unsupported') throw error
      return (await this.deleteSession(sessionId)) ? 'deleted' : 'absent'
    }
    if (typeof reply === 'boolean') return reply ? 'deleted' : 'absent'
    if (reply?.kept) return 'kept'
    return reply?.deleted ? 'deleted' : 'absent'
  }

  // --- Host project registry commands --------------------------------------

  async addProject(project: AddProjectPayload): Promise<ProjectSummary> {
    const reply = await this.request<{ project: ProjectSummary }>('add_project', project)
    return reply.project
  }

  async updateProject(
    projectId: string,
    patch: {
      name?: string
      color?: string
      isArchived?: boolean
      path?: string
      cascade?: boolean
    }
  ): Promise<void> {
    const payload: UpdateProjectPayload = { projectId, ...patch }
    await this.request<unknown>('update_project', payload)
  }

  async removeProject(projectId: string, options?: { cascade?: boolean }): Promise<void> {
    const payload: RemoveProjectPayload = {
      projectId,
      ...(options?.cascade ? { cascade: true } : {})
    }
    await this.request<unknown>('remove_project', payload)
  }

  async setDefaultProject(projectId: string): Promise<void> {
    await this.request<unknown>('set_default_project', { projectId })
  }

  // --- WS-mapped session/prompt methods ------------------------------------

  async newSession(
    agentId: AgentId,
    cwd: string,
    mcpServers?: McpServer[],
    options?: {
      ephemeral?: boolean
      promotable?: boolean
      projectId?: string
      worktreePath?: string
      worktreeBranch?: string
      additionalDirectories?: string[]
      kind?: 'quick'
    } & CommandCallOptions
  ): Promise<NewSessionOutcome> {
    // Web/remote: the host stamps `session.projectId` once — the explicit
    // `projectId` when registered (unknown → `not_found`), else the registry
    // project owning `cwd`, else the unassigned sentinel. Worktree fields are desktop-only (CAP-3) and ignored on the WS path —
    // the host-owned durable record keys state isolation on `cwd` regardless.
    const outcome = await this.request<NewSessionOutcome>(
      'create_session',
      {
        agentId,
        // A new quick chat sends no cwd: the host mints its folder. An agent
        // switch in a quick chat sends the chat's folder, which the host keeps.
        ...(options?.kind === 'quick' ? { kind: 'quick', ...(cwd ? { cwd } : {}) } : { cwd }),
        mcpServers,
        ephemeral: options?.ephemeral ?? false,
        // Additive (story 8): sent only when set, so the wire shape is unchanged
        // for every non-promotable create.
        ...(options?.promotable ? { promotable: true } : {}),
        ...(options?.projectId ? { projectId: options.projectId } : {}),
        ...(options?.additionalDirectories?.length
          ? { additionalDirectories: options.additionalDirectories }
          : {})
      },
      undefined,
      options
    )
    if (outcome?.sessionId && !options?.ephemeral) {
      await this.subscribeSession(outcome.sessionId, null)
    }
    return outcome
  }

  async renameSession(sessionId: SessionId, title: string): Promise<{ title?: string | null }> {
    return this.request('rename_session', { sessionId, title })
  }

  async disposeEphemeralSession(
    agentId: AgentId,
    sessionId: SessionId,
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('dispose_ephemeral_session', { agentId, sessionId }, undefined, options)
    this.subscribed.delete(sessionId)
    this.clearCursor(sessionId)
    this.seenTurnIds.delete(sessionId)
  }

  /**
   * Story 8: promote a backend-ephemeral warm-pool session to durable, then
   * subscribe so the first real prompt + its stream reach this client
   * (ephemeral sessions intentionally skip the create-time subscribe).
   */
  async promoteSession(
    agentId: AgentId,
    sessionId: SessionId,
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('promote_session', { agentId, sessionId }, undefined, options)
    // No lastSeq: the already-subscribed guard applies (a re-promote after a
    // reconnect must not force a duplicate live subscribe).
    //
    // A subscribe failure must NOT reject the promotion: the session is
    // already durable on the host, so rejecting would misreport a successful
    // promote (the store would re-mark the session ephemeral and toast
    // "history will not be saved"). Log + resolve instead, and clear the
    // `subscribed` mark subscribeSession optimistically set before its
    // request so the subscription guard does not suppress the retry on the
    // next sendPrompt (or a later re-promote after reconnect).
    try {
      await this.subscribeSession(sessionId)
    } catch (error) {
      this.subscribed.delete(sessionId)
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.promoteSession',
        message: `promote_session succeeded for session ${sessionId} but the live subscribe failed; the next prompt will retry the subscribe: ${String(error)}`
      })
    }
  }

  async loadSession(
    agentId: AgentId,
    sessionId: SessionId,
    cwd: string,
    additionalDirectories?: string[],
    options?: ReopenCallOptions
  ): Promise<SessionReopenOutcome> {
    const { mcpServers, ...call } = options ?? {}
    const outcome = await this.request<SessionReopenOutcome>(
      'load_session',
      {
        agentId,
        sessionId,
        cwd,
        ...(additionalDirectories?.length ? { additionalDirectories } : {}),
        // Present only for a reload. An empty array still asks the host to
        // attach the plan server. Omitted keeps a normal history reopen.
        ...(mcpServers ? { mcpServers } : {})
      },
      undefined,
      call
    )
    await this.subscribeSession(sessionId, this.lastSeq.get(sessionId) ?? 0, true)
    return outcome
  }

  async resumeSession(
    agentId: AgentId,
    sessionId: SessionId,
    cwd: string,
    additionalDirectories?: string[],
    options?: ReopenCallOptions
  ): Promise<SessionReopenOutcome> {
    const { mcpServers, ...call } = options ?? {}
    const outcome = await this.request<SessionReopenOutcome>(
      'resume_session',
      {
        agentId,
        sessionId,
        cwd,
        ...(additionalDirectories?.length ? { additionalDirectories } : {}),
        ...(mcpServers ? { mcpServers } : {})
      },
      undefined,
      call
    )
    await this.subscribeSession(sessionId, this.lastSeq.get(sessionId) ?? 0, true)
    return outcome
  }

  async closeSession(
    agentId: AgentId,
    sessionId: SessionId,
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('close_session', { agentId, sessionId }, undefined, options)
    this.subscribed.delete(sessionId)
    this.clearCursor(sessionId)
  }

  async listSessions(
    agentId: AgentId,
    cwd?: string,
    cursor?: string,
    projectId?: string
  ): Promise<ListSessionsResponse> {
    return this.request<ListSessionsResponse>('list_sessions', {
      agentId,
      cwd,
      cursor,
      projectId
    })
  }

  async registerDiscoveredSession(
    input: {
      sessionId: SessionId
      agentId: AgentId
      cwd: string
      title?: string | null
      updatedAt?: number
      projectId?: string
    },
    options?: CommandCallOptions
  ): Promise<PersistedSessionSummary> {
    return this.request<PersistedSessionSummary>(
      'register_discovered_session',
      input,
      undefined,
      options
    )
  }

  async importAgentSession(
    input: {
      sessionId: SessionId
      agentId: AgentId
      cwd: string
      title?: string | null
      updatedAt?: number
      projectId?: string
    },
    options?: CommandCallOptions
  ): Promise<PersistedSessionSummary> {
    return this.request<PersistedSessionSummary>('import_agent_session', input, undefined, options)
  }

  // CAP-2 (spec-in-chat-agent-switch): durable agent-switch marker — the
  // host records ONE durable record then fans the synthetic event.
  async recordAgentSwitch(
    sessionId: SessionId,
    record: {
      fromConfigId: string
      toConfigId: string
      newSessionId: string
      summaryText: string
    },
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('record_agent_switch', { sessionId, ...record }, undefined, options)
  }

  async markChatRead(
    sessionId: SessionId,
    seq: number,
    logEpoch: string | null
  ): Promise<ChatReadMark> {
    return this.request<ChatReadMark>('mark_chat_read', {
      sessionId,
      seq,
      ...(logEpoch ? { logEpoch } : {})
    })
  }

  async sendPrompt(
    agentId: AgentId,
    sessionId: SessionId,
    text: string,
    turnId?: string,
    displayContent?: ContentBlock[]
  ): Promise<PromptDispatchResult> {
    await this.subscribeSession(sessionId) // no-op if already subscribed
    // The turn-id is minted by the store (`runPromptTurn`) so the optimistic
    // user message can share the same `turn:<turnId>` id as the server's
    // `user_prompt` echo → reliable dedup in `_onUserPrompt` regardless of
    // block differences (issue: the echo rendered a second user bubble because
    // the optimistic id (`newId('msg')`) never matched the echo's `turn:<uuid>`).
    // Fall back to a fresh UUID for callers that omit it (backward-compat / tests).
    const id = turnId ?? randomUUID()
    return this.request<PromptDispatchResult>('send_prompt', {
      agentId,
      sessionId,
      text,
      turnId: id,
      displayContent
    })
  }

  async sendPromptBlocks(
    agentId: AgentId,
    sessionId: SessionId,
    content: ContentBlock[],
    turnId?: string,
    displayContent?: ContentBlock[]
  ): Promise<PromptDispatchResult> {
    await this.subscribeSession(sessionId)
    const id = turnId ?? randomUUID()
    return this.request<PromptDispatchResult>('send_prompt', {
      agentId,
      sessionId,
      content,
      turnId: id,
      displayContent
    })
  }

  async cancelPrompt(agentId: AgentId, sessionId: SessionId): Promise<void> {
    await this.request('cancel_prompt', { agentId, sessionId })
  }

  async steerPrompt(
    agentId: AgentId,
    sessionId: SessionId,
    content: ContentBlock[],
    steerId: string,
    options?: CommandCallOptions
  ): Promise<SteerPromptReply> {
    await this.subscribeSession(sessionId)
    // Ledgered on the host: the frame needs the caller's `command_id`.
    return this.request<SteerPromptReply>(
      'steer_prompt',
      { agentId, sessionId, content, steerId },
      undefined,
      options
    )
  }

  async stopSubagent(
    agentId: AgentId,
    rootSessionId: SessionId,
    subagentId: SubagentId
  ): Promise<SubagentStopOutcome> {
    const reply = await this.request<{ outcome: SubagentStopOutcome }>('stop_subagent', {
      agentId,
      rootSessionId,
      subagentId
    })
    return reply.outcome
  }

  async deleteAgentSession(
    agentId: AgentId,
    sessionId: SessionId,
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('delete_agent_session', { agentId, sessionId }, undefined, options)
  }

  async logout(agentId: AgentId, options?: CommandCallOptions): Promise<void> {
    await this.request('logout_agent', { agentId }, undefined, options)
  }

  async respondElicitation(
    agentId: AgentId,
    requestId: string,
    action: 'accept' | 'decline' | 'cancel',
    // GH-935: `string[]` = multi-select (`multi-enum`) answers.
    content?: Record<string, string | number | boolean | string[]>,
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request(
      'respond_elicitation',
      { agentId, requestId, action, content },
      undefined,
      options
    )
  }

  async setConfigOption(
    agentId: AgentId,
    sessionId: SessionId,
    configId: string,
    valueId: string | boolean
  ): Promise<SessionConfigOption[] | null> {
    return this.request<SessionConfigOption[] | null>('set_config_option', {
      agentId,
      sessionId,
      configId,
      valueId
    })
  }

  async setMode(agentId: AgentId, sessionId: SessionId, modeId: string): Promise<void> {
    await this.request('set_mode', { agentId, sessionId, modeId })
  }

  async setModel(agentId: AgentId, sessionId: SessionId, modelId: string): Promise<void> {
    await this.request('set_model', { agentId, sessionId, modelId })
  }

  async respondPermission(
    agentId: AgentId,
    requestId: string,
    optionId?: string,
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('respond_permission', { agentId, requestId, optionId }, undefined, options)
  }

  async stopBrowserAgent(sessionId: string): Promise<void> {
    await this.request('browser_stop', { sessionId })
  }

  async answerQuestion(
    agentId: AgentId,
    questionId: string,
    values?: string[],
    options?: CommandCallOptions
  ): Promise<void> {
    await this.request('answer_question', { agentId, questionId, values }, undefined, options)
  }

  async answerSecret(questionId: string, sessionId: string, value: string | null): Promise<void> {
    // The card clears the value on submit, so wait out a reconnect's handshake.
    await this.connect()
    await this.request('answer_secret', { questionId, sessionId, value })
  }

  async answerMcpInstall(request: {
    requestId: string
    sessionId: string
    decision: 'decline' | 'preview' | 'approve'
    inputs?: Record<string, string>
    secretValues?: Record<string, string>
    planId?: string | null
    launchDigest?: string | null
  }): Promise<void> {
    await this.request('answer_mcp_install', request)
  }

  /** Agent method auth — distinct from relay `authenticate` token gate. */
  async authenticate(
    agentId: AgentId,
    methodId: string,
    input?: AuthenticateInput,
    options?: CommandCallOptions
  ): Promise<void> {
    // Await the authenticated relay socket before sending — `connect()`
    // resolves only after the WS token-gate handshake completes (openSocket
    // settles on `authed`), so this never fires `authenticate_agent` before
    // the connection is authenticated. Mirrors `fetchSessionCursor`/
    // `subscribeSession` (which `await this.connect()` before `request()`).
    // Routes the ACP agent-advertised `authenticate` method (e.g.
    // `pi_terminal_login`) to the host's `AcpManager::authenticate` over the
    // authenticated WS connection. The host runs the method on the agent
    // process (the provider owns the login UX, often opening its own
    // browser); Troupe never invents a redirect URL or stores credentials.
    await this.connect()
    await this.request('authenticate_agent', { agentId, methodId, ...input }, undefined, options)
  }

  /**
   * Headless ACP auth paste-back: route the pasted loopback redirect URL to
   * the host's `AcpManager::deliver_auth_redirect` over the authenticated WS
   * connection. The host SSRF-guards (http(s) + loopback only) then replays
   * the URL to the agent's callback listener; the reply `{ status }` is the
   * replay's HTTP status.
   */
  async deliverAuthRedirect(
    agentId: AgentId,
    url: string,
    options?: CommandCallOptions
  ): Promise<number> {
    await this.connect()
    const reply = await this.request<{ status: number }>(
      'acp_deliver_auth_redirect',
      { agentId, url },
      undefined,
      options
    )
    // A malformed reply (older/buggy host) must not surface as "HTTP
    // undefined" — fail loudly instead of reporting a bogus status.
    if (typeof reply.status !== 'number') {
      throw new AcpTransportError(
        'protocol',
        'malformed acp_deliver_auth_redirect reply (missing numeric status)'
      )
    }
    return reply.status
  }

  async pushConfig(): Promise<PushConfigReply> {
    await this.connect()
    return this.request<PushConfigReply>('push.config', {})
  }

  async pushSubscribe(payload: PushSubscribePayload): Promise<PushSubscribeReply> {
    await this.connect()
    return this.request<PushSubscribeReply>('push.subscribe', payload)
  }

  async pushUnsubscribe(payload: PushUnsubscribePayload): Promise<PushUnsubscribeReply> {
    await this.connect()
    return this.request<PushUnsubscribeReply>('push.unsubscribe', payload)
  }

  getAuthenticatedHostId(): string | null {
    return this.authenticatedHostId ?? (this.authed ? (this.activeSavedHost?.id ?? null) : null)
  }

  onAuthenticatedHostChange(listener: (hostId: string | null) => void): () => void {
    this.hostIdListeners.add(listener)
    return () => {
      this.hostIdListeners.delete(listener)
    }
  }

  async createPairing(access: DeviceAccess): Promise<PairingCreateReply> {
    return this.request<PairingCreateReply>('pairing.create', { access })
  }

  async listDevices(): Promise<DevicesListReply> {
    return this.request<DevicesListReply>('devices.list', {})
  }

  async approveDevice(
    deviceId: string,
    approvalCode: string,
    access: DeviceAccess
  ): Promise<DevicePublic> {
    return this.request<DevicePublic>('devices.approve', { deviceId, approvalCode, access })
  }

  async rejectDevice(deviceId: string): Promise<DevicesRejectReply> {
    return this.request<DevicesRejectReply>('devices.reject', { deviceId })
  }

  async revokeDevice(deviceId: string): Promise<DevicesRevokeReply> {
    return this.request<DevicesRevokeReply>('devices.revoke', { deviceId })
  }

  async restoreDevice(deviceId: string): Promise<DevicePublic> {
    return this.request<DevicePublic>('devices.restore', { deviceId })
  }

  async forgetDevice(deviceId: string): Promise<DevicesForgetReply> {
    return this.request<DevicesForgetReply>('devices.forget', { deviceId })
  }

  async setDeviceAccess(deviceId: string, access: DeviceAccess): Promise<DevicePublic> {
    return this.request<DevicePublic>('devices.set_access', { deviceId, access })
  }

  async requestDeviceChanges(): Promise<DevicesRequestChangesReply> {
    return this.request<DevicesRequestChangesReply>('devices.request_changes', {})
  }

  getAuthenticatedDeviceId(): string | null {
    return this.authenticatedDeviceId ?? this.deviceAuth.deviceId
  }

  getAuthenticatedDeviceAccess(): DeviceAccess | null {
    return this.authenticatedDeviceAccess
  }

  async cancelPendingDevice(): Promise<void> {
    this.invalidateApprovalPoll()
    await this.deviceAuth.forgetPending()
    this.authenticatedDeviceId = null
    this.authenticatedDeviceAccess = null
    this.haltTokenReconnect('DevicePendingCancelled')
  }

  // --- Internals -----------------------------------------------------------

  private resolveSavedHost(): SavedHost | null | Promise<SavedHost | null> {
    try {
      return this.savedHostProvider()
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.savedHosts',
        message: `saved-host lookup failed; using the page-origin socket path: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
      return null
    }
  }

  async callHostWs<T>(type: string, payload: Record<string, unknown> = {}): Promise<T> {
    await this.connect()
    return this.request<T>(type as WsRequestType, payload)
  }

  /** Race a saved host's routes and adopt the authenticated winning socket. */
  private async openRacedSocket(host: SavedHost): Promise<void> {
    const probe = (
      route: SavedHost['routes'][number],
      signal: AbortSignal,
      hostIdentity: Pick<SavedHost, 'id' | 'publicSpki'>
    ) => this.probeRoute(route, signal, hostIdentity)
    const winner = await raceRoutes<WebSocket>({
      hostId: host.id,
      hostPublicSpki: host.publicSpki,
      routes: host.routes,
      pageProtocol: typeof window === 'undefined' ? undefined : window.location.protocol,
      lastSuccessfulUrl: lastSuccessfulRouteUrl(host, this.connectivityEpoch.current),
      probe,
      close: (socket) => {
        try {
          socket.close()
        } catch {
          // Already closed.
        }
      }
    })
    const ensureWinnerStillOpen = (): void => {
      if (this.disposed || winner.connection.readyState !== WebSocket.OPEN) {
        try {
          winner.connection.close()
        } catch {
          // Already closed.
        }
        throw new AcpTransportError(
          'closed',
          this.disposed
            ? 'transport disposed before the winning route was adopted'
            : 'winning route closed before the transport adopted it'
        )
      }
    }
    ensureWinnerStillOpen()
    if (winner.rawAuthReply && typeof winner.rawAuthReply === 'object') {
      await recordDeviceEnrollment(
        this.deviceAuth,
        winner.rawAuthReply as { credential?: string; device?: { id?: unknown } },
        'WsAcpTransport.openRacedSocket'
      )
    }
    ensureWinnerStillOpen()
    if (isPendingApprovalReply(winner.rawAuthReply)) {
      // Keep the pending socket so the poll can watch it; the reconnect after
      // approval re-races and adopts an authenticated socket.
      this.wireAdoptedSocket(winner.connection)
      this.startDeviceApprovalPoll(pendingApprovalCode(winner.rawAuthReply))
      throw new AcpTransportError('DEVICE_PENDING', 'Device approval pending')
    }
    try {
      this.activateHost(host.id)
    } catch (error) {
      winner.connection.close()
      throw error
    }
    setActiveRemoteRoute({
      hostId: host.id,
      hostPublicSpki: host.publicSpki,
      route: winner.route
    })
    this.activeSavedHost = host
    this.activeRoute = winner.route
    this.offlineTargetHost = null
    setActiveHostBaseUrl(host.id, winner.route.url)
    this.adoptAuthenticatedSocket(winner)
    this.noteWinningRoute(host, winner)
    this.startStandbyMonitor()
  }

  private probeRoute(
    route: SavedHost['routes'][number],
    signal: AbortSignal,
    hostIdentity: Pick<SavedHost, 'id' | 'publicSpki'>
  ): ReturnType<RouteProbe<WebSocket>> {
    if (this.routeProbe) return this.routeProbe(route, signal, hostIdentity)
    if (!this.authenticateRoutePayload) {
      return Promise.reject(new Error('route authentication payload factory unavailable'))
    }
    return probeWebSocketRoute(route, signal, {
      WebSocketImpl: this.webSocketCtor,
      authenticatePayload: this.authenticateRoutePayload,
      expectedHostId: hostIdentity.id,
      expectedPublicSpki: hostIdentity.publicSpki
    })
  }

  /** Close the standby probe without touching the working route. */
  private clearStandbyMonitor(): void {
    if (this.standbyRetryTimer) {
      clearTimeout(this.standbyRetryTimer)
      this.standbyRetryTimer = null
    }
    const probe = this.standbyProbe
    this.standbyProbe = null
    if (!probe) return
    if (probe.timer) clearTimeout(probe.timer)
    probe.controller.abort(new Error('standby route probe superseded'))
    if (probe.socket) {
      probe.socket.onclose = null
      probe.socket.onerror = null
      probe.socket.onmessage = null
      try {
        probe.socket.close()
      } catch {
        // Already closed.
      }
    }
  }

  /**
   * While a tunnel/relay/custom route is carrying the session, prove one direct
   * standby route continuously before voluntarily re-racing onto it. The probe
   * only authenticates and waits; no session mutation is sent on it.
   */
  private standbyCandidateIndex = 0

  private startStandbyMonitor(): void {
    this.clearStandbyMonitor()
    const host = this.activeSavedHost
    const current = this.activeRoute
    if (!host || !current) return
    if (!this.routeProbe && !this.authenticateRoutePayload) return
    if (current.kind !== 'tunnel' && current.kind !== 'relay' && current.kind !== 'custom') return
    const securePage = typeof window !== 'undefined' && window.location.protocol === 'https:'
    const candidates = host.routes.filter(
      (route) =>
        (route.kind === 'lan' || route.kind === 'tailnet') &&
        normalizeRouteUrl(route.url) !== normalizeRouteUrl(current.url) &&
        !(securePage && normalizeRouteUrl(route.url)?.startsWith('http:'))
    )
    const candidate = candidates[this.standbyCandidateIndex % candidates.length]
    if (!candidate) return
    this.scheduleStandbyProbe(candidate, 0)
  }

  private retryNextStandbyRoute(): void {
    this.standbyCandidateIndex += 1
    this.standbyRetryTimer = setTimeout(() => this.startStandbyMonitor(), 1_000)
  }

  private scheduleStandbyProbe(route: SavedHost['routes'][number], delayMs: number): void {
    if (this.standbyRetryTimer) clearTimeout(this.standbyRetryTimer)
    this.standbyRetryTimer = setTimeout(() => {
      this.standbyRetryTimer = null
      this.probeStandbyRoute(route)
    }, delayMs)
  }

  private probeStandbyRoute(route: SavedHost['routes'][number]): void {
    const host = this.activeSavedHost
    if (!host || this.disposed) return
    const controller = new AbortController()
    const probe: {
      route: SavedHost['routes'][number]
      controller: AbortController
      socket: WebSocket | null
      timer: ReturnType<typeof setTimeout> | null
    } = { route, controller, socket: null, timer: null }
    this.standbyProbe = probe
    const authenticationDeadline = setTimeout(() => {
      controller.abort(new Error(`standby route probe timed out after ${ROUTE_PROBE_TIMEOUT_MS}ms`))
    }, ROUTE_PROBE_TIMEOUT_MS)
    void Promise.resolve()
      .then(() => this.probeRoute(route, controller.signal, host))
      .then((result) => {
        clearTimeout(authenticationDeadline)
        if (this.standbyProbe !== probe) {
          try {
            result.connection.close()
          } catch {
            // Already closed.
          }
          return
        }
        if (result.hostId !== host.id) {
          try {
            result.connection.close()
          } catch {
            // Already closed.
          }
          this.routeSwitchPolicy.noteUnhealthy(route.url)
          this.standbyProbe = null
          this.retryNextStandbyRoute()
          return
        }
        probe.socket = result.connection
        this.routeSwitchPolicy.noteHealthy(route.url)
        result.connection.onerror = () => this.noteStandbyFailure(probe)
        result.connection.onclose = () => this.noteStandbyFailure(probe)
        probe.timer = setTimeout(() => this.evaluateStandbyProbe(probe), ROUTE_STANDBY_HEALTH_MS)
      })
      .catch(() => {
        clearTimeout(authenticationDeadline)
        if (this.standbyProbe !== probe) return
        this.routeSwitchPolicy.noteUnhealthy(route.url)
        this.standbyProbe = null
        this.retryNextStandbyRoute()
      })
  }

  private noteStandbyFailure(probe: {
    route: SavedHost['routes'][number]
    timer: ReturnType<typeof setTimeout> | null
  }): void {
    if (this.standbyProbe !== probe) return
    if (probe.timer) clearTimeout(probe.timer)
    this.routeSwitchPolicy.noteUnhealthy(probe.route.url)
    this.standbyProbe = null
    this.retryNextStandbyRoute()
  }

  private evaluateStandbyProbe(probe: {
    route: SavedHost['routes'][number]
    socket: WebSocket | null
    timer: ReturnType<typeof setTimeout> | null
  }): void {
    if (this.standbyProbe !== probe) return
    const host = this.activeSavedHost
    const current = this.activeRoute
    const now = Date.now()
    if (
      !host ||
      !current ||
      !probe.socket ||
      probe.socket.readyState !== WebSocket.OPEN ||
      !this.routeSwitchPolicy.shouldSwitch({
        current,
        candidate: probe.route,
        currentFailed: false,
        now
      })
    ) {
      probe.timer = setTimeout(() => this.evaluateStandbyProbe(probe), 1_000)
      return
    }
    // A voluntary move must not strand or duplicate an in-flight mutation. Wait
    // for an idle channel; failure-driven moves do not use this dwell path.
    if (this.pending.size > 0 || this.connecting || this.reconnecting) {
      probe.timer = setTimeout(() => this.evaluateStandbyProbe(probe), 250)
      return
    }
    this.routeSwitchPolicy.noteVoluntarySwitch(now)
    const decisionRoute = current
    this.clearStandbyMonitor()
    void savedHostsStore()
      .recordRouteSuccess(host.id, probe.route.url, this.connectivityEpoch.current)
      .catch((error: unknown) => {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.savedHosts',
          message: `failed to record a healthy standby route: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
      })
      .finally(() => {
        if (this.disposed) return
        const decisionStillOwnsSocket =
          this.activeRoute === decisionRoute &&
          this.activeSavedHost?.id === host.id &&
          this.isSocketLive()
        if (!decisionStillOwnsSocket) return
        if (this.pending.size > 0 || this.connecting || this.reconnecting) {
          // A mutation arrived while the route hint was being persisted. Never
          // disconnect underneath it; reproving the standby is cheaper than
          // creating an outcome-uncertain mutation.
          this.startStandbyMonitor()
          return
        }
        this.forceReconnect('standby direct route stayed healthy')
      })
  }

  /** Persist route memory and merge advertisements outside the connection hot path. */
  private noteWinningRoute(host: SavedHost, winner: RouteRaceWinner<WebSocket>): void {
    void savedHostsStore()
      .recordRouteSuccess(host.id, winner.route.url, this.connectivityEpoch.current)
      .catch((error: unknown) => {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.savedHosts',
          message: `failed to record the winning host route: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
      })
    if (!winner.advertisedRoutes) return
    void savedHostsStore()
      .mergeRoutes(host.id, winner.advertisedRoutes)
      .then((updated) => {
        if (updated && this.activeSavedHost?.id === updated.id) {
          this.activeSavedHost = updated
          if (!this.standbyProbe && !this.standbyRetryTimer) this.startStandbyMonitor()
        }
      })
      .catch((error: unknown) => {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.savedHosts',
          message: `failed to merge advertised host routes: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
      })
  }

  /**
   * Poll `get_auth_status` on the current socket while the host owner approves
   * this device, then close the socket so the reconnect re-authenticates with
   * the approved credential (approval does not upgrade an open socket).
   */
  private startDeviceApprovalPoll(approvalCode: string | undefined): void {
    this.invalidateApprovalPoll()
    const attemptId = ++this.approvalPollGeneration
    const abortController = new AbortController()
    this.approvalPollAbort = abortController
    const pollSocket = this.socket
    const isAttemptActive = () =>
      !this.disposed && !abortController.signal.aborted && this.approvalPollGeneration === attemptId
    const pauseWithAbort = () =>
      new Promise<void>((resolve) => {
        if (!isAttemptActive()) {
          resolve()
          return
        }
        const onAbort = () => {
          clearTimeout(timer)
          resolve()
        }
        const timer = setTimeout(() => {
          abortController.signal.removeEventListener('abort', onAbort)
          resolve()
        }, 1000)
        abortController.signal.addEventListener('abort', onAbort, { once: true })
      })
    void pollDeviceApproval(
      () => {
        if (!isAttemptActive()) return Promise.reject(new Error('Approval poll cancelled'))
        return this.sendWhenOpen<{ approval: string }>('get_auth_status', {})
      },
      () => {
        if (isAttemptActive()) flagDeviceWaiting(approvalCode)
      },
      pauseWithAbort,
      isAttemptActive
    ).then(
      () => {
        if (!isAttemptActive()) return
        if (this.approvalPollAbort === abortController) {
          this.approvalPollAbort = null
        }
        // The host just answered the poll: the approval wait is not downtime.
        // Start a fresh unreachable budget; the reconnect still authenticates
        // again on a new socket.
        this.firstUnreachableAt = null
        this.unreachableAttempts = 0
        if (pollSocket && this.socket === pollSocket) {
          pollSocket.close()
        } else if (this.socket && !this.authed) {
          this.socket.close()
        }
      },
      async (error) => {
        if (!isAttemptActive()) return
        if (this.approvalPollAbort === abortController) {
          this.approvalPollAbort = null
        }
        if (!(error instanceof DeviceApprovalRefusal)) return
        await recordDeviceRefusal(this.deviceAuth, error.code, 'WsAcpTransport.approvalPoll')
        if (!isAttemptActive()) return
        this.haltTokenReconnect('DeviceApproval')
        if (deviceRefusalKind(error.code) === 'rejected') {
          flagDeviceRejected('DeviceApproval')
        }
      }
    )
  }

  /** Hand an already-authenticated probe socket to the ordinary transport machinery. */
  private adoptAuthenticatedSocket(winner: RouteRaceWinner<WebSocket>): void {
    this.wireAdoptedSocket(winner.connection)
    const reply = (winner.rawAuthReply ?? {}) as {
      device?: { id?: unknown; access?: unknown }
      host?: { displayName?: unknown }
      changesRequested?: unknown
      canRequestChanges?: unknown
      approvalCode?: unknown
    }
    const replyDevice = reply.device
    const displayName = reply.host?.displayName
    this.finishAuthenticatedHandshake(
      {
        // The winner's verified host identity wins over the reply's.
        hostId: winner.hostId,
        ...(typeof displayName === 'string' ? { host: { id: winner.hostId, displayName } } : {}),
        ...(replyDevice && typeof replyDevice === 'object' ? { device: replyDevice } : {}),
        changesRequested: reply.changesRequested,
        canRequestChanges: reply.canRequestChanges,
        approvalCode: reply.approvalCode,
        historyMode: winner.historyMode,
        runtimePolicy: winner.runtimePolicy
      },
      true
    )
  }

  private wireAdoptedSocket(ws: WebSocket): void {
    const old = this.socket
    if (old && old !== ws) {
      old.onclose = null
      old.onerror = null
      old.onmessage = null
      try {
        old.close()
      } catch {
        // Already closed.
      }
    }
    this.socket = ws
    this.authed = false

    ws.onmessage = (ev) => {
      void this.onMessage(String(ev.data)).catch((err) => {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.adoptedSocket',
          message: `adopted route socket handler rejected: ${String(err)}`
        })
      })
    }
    ws.onerror = () => {
      if (this.socket !== ws) return
      this.rejectAllPending('closed', 'WebSocket error')
    }
    ws.onclose = (ev?: { code?: number }) => {
      if (this.socket !== ws) return
      this.socket = null
      this.authed = false
      this.clearStandbyMonitor()
      this.watches.onDisconnected()
      this.clearHeartbeat()
      this.clearStableTimer()
      this.sessionRetry.cancelAll()
      this.resync.clear()
      this.rejectAllPending('closed', 'WebSocket closed')
      if (!this.disposed) {
        if (ev?.code === HOST_GOING_AWAY_CLOSE_CODE) {
          this.offlineTargetHost = this.activeSavedHost
          // Mid-session: a routine restart must not surface the offline
          // screen. Ride the quiet unreachable window — reconnect banner +
          // fast `/health` probes — and let the elapsed budget gate
          // 'host-offline' like any other drop.
          if (this.hasAuthenticatedOnce) {
            this.scheduleReconnect()
          } else {
            this.enterHostOffline()
          }
        } else {
          this.scheduleReconnect()
        }
      }
    }
  }

  private async openSocket(): Promise<void> {
    if (this.disposed) return
    // Story 10: signal 'connecting' only for a fresh (initial or manual)
    // connect — during a reconnect cycle `scheduleReconnect` already fired
    // 'reconnecting' and owns the state until the auth handshake completes.
    if (!this.reconnecting) this.emitConnectionState('connecting')
    const savedHostResolution = this.resolveSavedHost()
    const logLookupFailure = (error: unknown): null => {
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.savedHosts',
        message: `saved-host lookup failed; using the page-origin socket path: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
      return null
    }
    const savedHost =
      savedHostResolution instanceof Promise
        ? await savedHostResolution.catch(logLookupFailure)
        : savedHostResolution
    // Remember the selected host past authenticate: if it dies mid-session the
    // slow probes + manual Reconnect must still see every saved route.
    this.selectedSavedHost = savedHost
    if (!this.hasAuthenticatedOnce && savedHost && !this.explicitUrl && !isActiveHostOnPage()) {
      this.firstUnreachableAt ??= Date.now()
    }
    // Legacy bearer tokens must not be sent to alternate saved addresses: the
    // endpoint's self-asserted challenge cannot prove control of the pinned
    // host key. Until the credential unit injects signing, stay on the
    // configured origin socket rather than entering a race that cannot win.
    if (savedHost && !this.authenticateRoutePayload) {
      const enrolledOrSignedIn =
        (await this.deviceAuth.restore(savedHost.id)) || hasConnectSession()
      // #2840 H3: a relay pairing link races its relay route with the code.
      // The code only rides the E2EE relay, whose handshake proves the pinned
      // host key; a direct route's self-asserted challenge cannot.
      // Until that code enrolls this device, it is the only enrollment
      // method on every route, signed in or not (#2844 review): a direct
      // route racing a Connect grant could replace the relay's credential.
      const relayPairing = this.deviceAuth.hasRelayPairingFor(savedHost.id)
      if (enrolledOrSignedIn || relayPairing) {
        this.authenticateRoutePayload = ({ route, challenge }) => {
          if (relayPairing && !this.deviceAuth.hasCredential && route.kind !== 'relay') {
            throw new Error('A pairing code is only sent over the encrypted relay')
          }
          return this.deviceAuth.payload(
            challenge as DeviceChallenge,
            null,
            true,
            route.kind === 'relay'
          )
        }
      }
    }
    this.deviceChallenge = null
    this.deviceChallengeFailure = null
    this.deviceChallengeAbsent = false
    this.deviceChallengePin = savedHost
      ? { hostId: savedHost.id, publicSpki: savedHost.publicSpki }
      : null
    const canAuthenticateRoutes = !!(this.routeProbe || this.authenticateRoutePayload)
    if (savedHost && savedHost.routes.length > 0 && canAuthenticateRoutes) {
      try {
        await this.openRacedSocket(savedHost)
      } catch (error) {
        const refusal = (error instanceof RouteRaceError ? error.failures : [error]).find(
          (failure): failure is AcpTransportError =>
            failure instanceof AcpTransportError && isRouteRaceRefusal(failure.code)
        )
        if (refusal) {
          await recordDeviceRefusal(
            this.deviceAuth,
            refusal.code,
            'WsAcpTransport.wireAdoptedSocket'
          )
          if (isPairingCodeRefusal(refusal.code)) {
            toast.error(PAIRING_LINK_SPENT_TITLE, {
              id: 'pairing-link-spent',
              description: PAIRING_LINK_SPENT_DETAIL
            })
          }
          const refusalKind = deviceRefusalKind(refusal.code)
          if (
            refusalKind === 'revoked' ||
            refusalKind === 'rejected' ||
            refusalKind === 're-pair'
          ) {
            resetDeviceMigrationState(savedHost.id)
            markHostNeedsPairing(savedHost.id)
          }
          if (refusalKind === 'pending') {
            flagDeviceWaiting()
            throw refusal
          }
          this.reconnecting = false
          this.reconnectAttempt = 0
          this.unreachableAttempts = 0
          this.onReconnectStateChange?.(false, false)
          this.emitConnectionState('disconnected')
          if (
            refusal.code === WS_ERROR_CODES.UNAUTHORIZED ||
            refusal.code === 'AUTH_INVALID_SECRET' ||
            refusalKind === 'revoked' ||
            refusalKind === 'rejected' ||
            refusalKind === 're-pair'
          ) {
            this.tokenHalted = true
            flagWebAuthUnauthorized('WsAcpTransport')
            if (refusalKind === 'rejected') flagDeviceRejected('WsAcpTransport')
          } else {
            this.protocolHalted = refusal
            if (refusal.code === WS_ERROR_CODES.PROTOCOL_VERSION_MISMATCH)
              handleProtocolVersionMismatch('WsAcpTransport')
          }
          throw refusal
        }
        if (!this.disposed) {
          const zeroUsableRoutes = error instanceof RouteRaceError && error.failures.length === 0
          this.handleUnreachableBootOrReconnect(savedHost, zeroUsableRoutes)
        }
        throw error
      }
      return
    }
    this.activeSavedHost = null
    this.activeRoute = null
    if (!this.explicitUrl) setActiveRemoteRoute(null)
    this.clearStandbyMonitor()
    let directSocketUrl = this.wsUrl
    const directTargetHost =
      savedHost && !this.explicitUrl && !isActiveHostOnPage() ? savedHost : null
    if (directTargetHost) {
      this.offlineTargetHost = directTargetHost
      if (directTargetHost.routes.length === 0) {
        if (await isPageOriginOwnedByAnotherHost(directTargetHost.id)) {
          this.enterHostOffline('selected saved host has no usable route from this page')
          throw new AcpTransportError('closed', 'Selected host has no usable route from this page')
        }
      } else {
        const origin =
          typeof window === 'undefined' ? null : normalizeRouteUrl(window.location.origin)
        const matchesOrigin =
          origin !== null &&
          directTargetHost.routes.some((route) => normalizeRouteUrl(route.url) === origin)
        if (!matchesOrigin) {
          const plan = planRouteRace(directTargetHost.routes, {
            pageProtocol: typeof window === 'undefined' ? undefined : window.location.protocol,
            lastSuccessfulUrl: lastSuccessfulRouteUrl(
              directTargetHost,
              this.connectivityEpoch.current
            )
          })
          const target = plan.candidates[0]?.route
          const targetWsUrl = target ? wsUrlForBaseUrl(target.url, '/ws') : null
          if (!targetWsUrl) {
            this.enterHostOffline('selected saved host has no usable route from this page')
            throw new AcpTransportError(
              'closed',
              'Selected host has no usable route from this page'
            )
          }
          directSocketUrl = targetWsUrl
          setActiveHostBaseUrl(directTargetHost.id, target.url)
        }
      }
    }
    this.currentDirectSocketUrl = directSocketUrl
    await new Promise<void>((resolve, reject) => {
      let settled = false
      let authTimer: ReturnType<typeof setTimeout> | null = null
      const settleOk = () => {
        if (settled) return
        settled = true
        if (authTimer) clearTimeout(authTimer)
        resolve()
      }
      const settleErr = (err: Error) => {
        if (settled) return
        settled = true
        if (authTimer) clearTimeout(authTimer)
        reject(err)
      }

      const ws = new this.webSocketCtor(directSocketUrl)
      this.socket = ws
      this.authed = false

      ws.onmessage = (ev) => {
        void this.onMessage(String(ev.data))
          .then(() => {
            if (this.authed) settleOk()
          })
          .catch((err) => {
            try {
              ws.close()
            } catch {
              /* ignore */
            }
            settleErr(err instanceof Error ? err : new AcpTransportError('closed', String(err)))
          })
      }

      ws.onerror = () => {
        if (this.socket !== ws) return
        this.rejectAllPending('closed', 'WebSocket error')
        settleErr(new AcpTransportError('closed', 'WebSocket error'))
      }

      ws.onclose = (ev?: { code?: number }) => {
        if (this.socket !== ws) {
          settleErr(new AcpTransportError('closed', 'superseded WebSocket closed before auth'))
          return
        }
        this.socket = null
        this.authed = false
        this.clearStandbyMonitor()
        this.watches.onDisconnected()
        this.clearHeartbeat()
        this.clearStableTimer()
        this.sessionRetry.cancelAll()
        this.resync.clear()
        this.rejectAllPending('closed', 'WebSocket closed')
        if (!this.disposed) {
          if (ev?.code === HOST_GOING_AWAY_CLOSE_CODE) {
            if (directTargetHost) this.offlineTargetHost = directTargetHost
            // Mid-session on a saved remote host: same quiet window as the
            // raced socket — a routine restart shows the reconnect banner,
            // not the offline screen. Local/explicit sockets keep the
            // announced-stop `host-offline` state (no overlay exists there).
            if (directTargetHost && this.hasAuthenticatedOnce) {
              this.scheduleReconnect()
            } else {
              this.enterHostOffline()
            }
          } else if (directTargetHost && !this.hasAuthenticatedOnce) {
            this.handleUnreachableBootOrReconnect(directTargetHost, false)
          } else {
            this.scheduleReconnect()
          }
        }
        settleErr(new AcpTransportError('closed', 'WebSocket closed before auth'))
      }

      // CLI-F4: one ~10 s budget for upgrade + `authenticate` (not the 60 s
      // request bound). On expiry the stalled socket is discarded (its handlers
      // detached so a late close cannot double-fire) and the normal backoff
      // loop re-arms; the caller of `connect()` gets a typed timeout.
      authTimer = setTimeout(() => {
        if (this.authed || settled) return
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.handshakeTimeout',
          message: `WebSocket upgrade/authenticate did not complete within ${HANDSHAKE_TIMEOUT_MS}ms`
        })
        if (this.socket === ws) {
          this.discardSocket('WebSocket handshake timeout')
          if (!this.disposed) {
            if (directTargetHost && !this.hasAuthenticatedOnce) {
              this.handleUnreachableBootOrReconnect(directTargetHost, false)
            } else {
              this.scheduleReconnect()
            }
          }
        } else {
          try {
            ws.close()
          } catch {
            /* ignore */
          }
        }
        settleErr(new AcpTransportError('timeout', 'WebSocket handshake timed out'))
      }, HANDSHAKE_TIMEOUT_MS)
    })
  }

  private rejectAllPending(code: string, message: string): void {
    for (const [, p] of this.pending) {
      if (p.timer) clearTimeout(p.timer)
      p.reject(new AcpTransportError(code, message))
    }
    this.pending.clear()
    this.subscribeProgressAt.clear()
  }

  /**
   * CAP-3: send an id-less `background`/`foreground` WS control frame so the
   * server extends (background) or resets (foreground, or any normal frame)
   * its keepalive watchdog ceiling. Fire-and-forget — no reply, no
   * request/reply correlation id. Guarded to a live, authenticated socket;
   * never throws (a failed lifecycle signal is harmless — the watchdog closes
   * a dead socket on the next ping tick and the reconnect path engages).
   */
  private sendLifecycleSignal(type: 'background' | 'foreground'): void {
    if (this.disposed) return
    const socket = this.socket
    if (!socket || socket.readyState !== WebSocket.OPEN || !this.authed) return
    try {
      socket.send(JSON.stringify({ type }))
    } catch (err) {
      // Never rethrow out of a browser lifecycle event listener, but emit a
      // durable boundary log (per AGENTS.md) so a dead/closed socket here is
      // observable. Safe context only — no frame payload, secrets, or creds.
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.sendLifecycleSignal',
        message: `failed to send a background/foreground lifecycle signal: ${
          err instanceof Error ? err.message : String(err)
        }`
      })
    }
  }

  /**
   * Attach browser lifecycle listeners so every resume signal validates the
   * application round trip instead of trusting `readyState === OPEN`.
   */
  private attachVisibilityListeners(): void {
    if (this.visibilityHandler || typeof document === 'undefined') return
    const onVisibility = (): void => {
      if (document.visibilityState === 'hidden') {
        this.awaySinceProbe = true
        // CAP-3: signal the server to extend its keepalive watchdog to the
        // 5-min background ceiling before the tab suspends (the OS will
        // throttle/pause this transport's timers).
        this.sendLifecycleSignal('background')
        return
      }
      // CAP-3: signal the server to resume the normal 75s watchdog ceiling
      // (a no-op if the socket is already dead — sendLifecycleSignal guards on
      // readyState === OPEN). Then probe the held socket: the host keeps a
      // backgrounded socket for 300 s after the `background` frame, so there is
      // no hidden-duration cutoff — the probe decides whether to reconnect.
      this.sendLifecycleSignal('foreground')
      this.validateOnResume('visibility return')
    }
    // Every return signal probes the held socket (or cuts a pending backoff
    // short); a reconnect happens only if the probe fails.
    const onFocus = (): void => {
      // Probe on focus only after the page was hidden/blurred since the last
      // probe; a live socket that never left needs no round-trip. A dead or
      // backing-off channel still goes through the full check.
      if (!this.awaySinceProbe && this.isSocketLive() && !this.reconnecting) return
      this.validateOnResume('window focus')
    }
    const onBlur = (): void => {
      this.awaySinceProbe = true
    }
    const onPageShow = (): void => this.validateOnResume('pageshow')
    const onResume = (): void => this.validateOnResume('browser resume')
    const onOnline = (): void => this.validateOnResume('network online')
    this.visibilityHandler = onVisibility
    this.focusHandler = onFocus
    this.blurHandler = onBlur
    this.pageShowHandler = onPageShow
    this.resumeHandler = onResume
    this.onlineHandler = onOnline
    document.addEventListener('visibilitychange', onVisibility)
    // `focus`/`blur` for tab/window backgrounding are window-level events and do
    // NOT bubble — attach to `window`, not `document` (a document-level listener
    // would never fire for window focus changes, making the fallback dead code).
    window.addEventListener('focus', onFocus)
    window.addEventListener('blur', onBlur)
    window.addEventListener('pageshow', onPageShow)
    document.addEventListener('resume', onResume)
    window.addEventListener('online', onOnline)
  }

  /** Detach the visibility/focus listeners (called from {@link dispose}). */
  private detachVisibilityListeners(): void {
    if (this.visibilityHandler && typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.visibilityHandler)
      this.visibilityHandler = null
    }
    if (this.focusHandler && typeof window !== 'undefined') {
      window.removeEventListener('focus', this.focusHandler)
      this.focusHandler = null
    }
    if (this.blurHandler && typeof window !== 'undefined') {
      window.removeEventListener('blur', this.blurHandler)
      this.blurHandler = null
    }
    if (this.pageShowHandler && typeof window !== 'undefined') {
      window.removeEventListener('pageshow', this.pageShowHandler)
      this.pageShowHandler = null
    }
    if (this.resumeHandler && typeof document !== 'undefined') {
      document.removeEventListener('resume', this.resumeHandler)
      this.resumeHandler = null
    }
    if (this.onlineHandler && typeof window !== 'undefined') {
      window.removeEventListener('online', this.onlineHandler)
      this.onlineHandler = null
    }
  }

  /**
   * Every return signal (visibilitychange, focus, pageshow, online, resume)
   * lands here. There is no hidden-duration threshold: the host holds a
   * backgrounded socket for 300 s after the `background` frame, so the held
   * socket is PROBED and replaced only if the probe fails.
   */
  private validateOnResume(reason: string): void {
    if (this.disposed || this.tokenHalted) return
    this.awaySinceProbe = false
    // The host is offline: a wake or network signal asks `/health` at once.
    if (this.hostOffline) {
      this.hostProbe.probeNow()
      return
    }
    // Inside the quiet unreachable window the same signal asks `/health` at
    // once — a fast probe answer cuts the pending backoff short.
    if (this.hostProbe.active) this.hostProbe.probeNow()
    // A pending backoff is cut short by any wake signal (attempt counter kept).
    if (this.expediteReconnect()) return
    // Handshake in flight: bounded by HANDSHAKE_TIMEOUT_MS, nothing to probe.
    if (this.connecting) return
    if (this.reconnecting) {
      // CLI-F3: a resume signal revalidates even in the resubscribe phase when
      // the socket is no longer OPEN, instead of waiting out a request timer.
      if (!this.isSocketLive()) this.forceReconnect(`${reason}: socket not open during resubscribe`)
      return
    }
    if (this.resumeValidation) return
    const validation = this.validateRoundTrip(reason).finally(() => {
      if (this.resumeValidation === validation) this.resumeValidation = null
    })
    this.resumeValidation = validation
  }

  private async validateRoundTrip(reason: string): Promise<void> {
    try {
      if (this.socket?.readyState !== WebSocket.OPEN || !this.authed) {
        throw new AcpTransportError('closed', 'socket is not authenticated and open')
      }
      // Bounded probe: the ping request carries its own short timer, so a
      // silent half-open socket fails within RESUME_PROBE_TIMEOUT_MS.
      await this.probeRoundTrip(reason)
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.resumeValidation',
        message: `${reason}: ACP round-trip validation failed: ${String(error)}`
      })
      this.forceReconnect(`${reason}: health validation failed`)
    }
  }

  /**
   * One bounded `ping`. The host answers frames in order, so behind a long
   * replay the reply can miss its timer while frames keep arriving: a host
   * frame received inside the probe window proves the link is alive, and only
   * a silent window fails the probe.
   */
  private async probeRoundTrip(reason: string): Promise<void> {
    const framesAtStart = this.inboundFrames
    try {
      await this.request<void>('ping', {}, RESUME_PROBE_TIMEOUT_MS)
    } catch (error) {
      const timedOut = error instanceof AcpTransportError && error.code === 'timeout'
      if (!timedOut || this.inboundFrames === framesAtStart || !this.isSocketLive()) throw error
      void logFrontendError({
        level: 'info',
        source: 'WsAcpTransport.liveness',
        message: `${reason}: ping reply is queued, but ${this.inboundFrames - framesAtStart} host frames arrived in the ${RESUME_PROBE_TIMEOUT_MS / 1000}s probe window; the link is alive`
      })
    }
  }

  /**
   * Force a clean reconnect, bypassing the `connect()` fast path that trusts
   * `readyState === OPEN`. Used when a resume probe fails: the socket is
   * half-open (the host or the OS dropped it) and still reports OPEN. Tears
   * down the suspect socket (detaching its handlers so its eventual close does
   * not double-trigger `scheduleReconnect`/`rejectAllPending`), cancels any
   * pending reconnect timer, then reuses `scheduleReconnect()` so the
   * `reconnect()` + cursor-resubscribe + `onReconnectStateChange` machinery
   * runs unchanged.
   */
  private forceReconnect(reason: string): void {
    if (this.disposed || this.hostOffline) return
    // An active reconnect that has already progressed past socket creation
    // with a LIVE socket (resubscribe phase) is re-establishing the channel —
    // don't interfere. A pending timer, an in-flight `connect()` that hasn't
    // opened a socket yet, or a socket that is no longer OPEN in the
    // resubscribe phase (CLI-F3: the OS dropped it without `onclose`) are all
    // safe to replace. The attempt counter is NOT reset here — only
    // `RECONNECT_STABLE_MS` of stable connection resets it.
    if (this.reconnecting && !this.reconnectTimer && !this.connecting && this.isSocketLive()) return
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer)
      this.reconnectTimer = null
    }
    this.discardSocket(reason)
    // Clear any in-flight connect attempt — the old socket is gone, so the
    // pending Promise will reject via the detached handlers. Setting to null
    // allows `connect()` to start a fresh attempt from `scheduleReconnect`.
    this.connecting = null
    this.scheduleReconnect()
  }

  private discardSocket(reason: string): void {
    this.clearStandbyMonitor()
    const old = this.socket
    this.socket = null
    this.authed = false
    this.watches.onDisconnected()
    this.rejectAllPending('closed', reason)
    this.clearHeartbeat()
    this.clearStableTimer()
    this.sessionRetry.cancelAll()
    this.resync.clear()
    if (old) {
      // Detach so the old socket's close does not double-fire scheduleReconnect
      // / rejectAllPending on an already-tearing-down transport.
      old.onclose = null
      old.onerror = null
      old.onmessage = null
      try {
        old.close()
      } catch {
        /* ignore — already closed */
      }
    }
  }

  /**
   * Arm the stability timer for the connection that just authenticated.
   * Only when it fires (the connection survived that long) does the backoff
   * attempt counter reset — a connect that dies seconds later keeps climbing
   * the backoff ladder instead of hammering the host at the base delay.
   */
  private startStableTimer(): void {
    this.clearStableTimer()
    this.stableTimer = setTimeout(() => {
      this.stableTimer = null
      this.reconnectAttempt = 0
    }, RECONNECT_STABLE_MS)
  }

  private clearStableTimer(): void {
    if (this.stableTimer) {
      clearTimeout(this.stableTimer)
      this.stableTimer = null
    }
  }

  /**
   * Start the keepalive and the liveness judge. The periodic `ping` text
   * request lands in the server read loop, which stamps `last_activity` on every
   * inbound frame, so a focused tab no longer false-positive drops at the ~75s
   * `PONG_TIMEOUT` through proxies that strip WS-level Ping/Pong. Its reply is
   * not judged: the host's `heartbeat` frames (any host frame) are. Idempotent:
   * clears any prior timers first. Stopped on close / dispose / force-reconnect.
   */
  private startHeartbeat(): void {
    this.clearHeartbeat()
    this.liveness.start()
    this.heartbeatTimer = setInterval(() => {
      if (this.disposed) return
      if (this.socket?.readyState === WebSocket.OPEN) {
        this.request<void>('ping', {}).catch(() => {
          /* liveness is judged from host frames, not from this reply */
        })
      }
    }, HEARTBEAT_INTERVAL_MS)
  }

  /** Stop the keepalive and the liveness judge (on close / dispose / force-reconnect). */
  private clearHeartbeat(): void {
    if (this.heartbeatTimer) {
      clearInterval(this.heartbeatTimer)
      this.heartbeatTimer = null
    }
    this.liveness.stop()
  }

  /**
   * The host sent no frame for {@link HOST_SILENCE_LIMIT_MS}: probe it with one
   * bounded round trip and replace the socket if the probe fails (half-open
   * link). Shares the resume probe's coalescing.
   */
  private probeSilentHost(silentMs: number): void {
    if (this.disposed || this.resumeValidation || this.connecting || this.reconnecting) return
    const validation = this.validateRoundTrip(
      `no host frame for ${Math.round(silentMs / 1000)}s (limit ${HOST_SILENCE_LIMIT_MS / 1000}s)`
    ).finally(() => {
      if (this.resumeValidation === validation) this.resumeValidation = null
    })
    this.resumeValidation = validation
  }

  private handleUnreachableBootOrReconnect(targetHost: SavedHost, zeroUsableRoutes: boolean): void {
    this.offlineTargetHost = targetHost
    this.firstUnreachableAt ??= Date.now()
    const elapsed = Date.now() - this.firstUnreachableAt
    // The unreachable budget binds every remote connection, not just a first
    // boot: when the host dies mid-session the same 10s window must surface
    // 'host-offline' instead of retrying forever (#2380 v1a). The attempts
    // leg applies only before the first authenticate — a session that already
    // proved the host answers must not be convicted by a routine restart's
    // refused retries; only the elapsed budget gates it. The attempts count
    // only retries since the host last answered — `reconnectAttempt` must not
    // be reused here: it deliberately survives short-lived connections so a
    // flapping link keeps climbing the backoff ladder, and would convict a
    // host that answers every retry.
    const exhaustedBootBudget =
      zeroUsableRoutes ||
      (!this.hasAuthenticatedOnce && this.unreachableAttempts >= INITIAL_UNREACHABLE_ATTEMPTS) ||
      elapsed >= INITIAL_UNREACHABLE_BUDGET_MS
    if (exhaustedBootBudget) {
      this.enterHostOffline('selected saved host is unreachable; probing routes slowly')
    } else {
      if (this.hasAuthenticatedOnce) this.startOfflineProbing()
      this.scheduleReconnect()
    }
  }

  private async probeOfflineTargetHealth(): Promise<boolean> {
    const target = this.offlineTargetHost
    if (!target) return probeHostHealth()
    const plan = planRouteRace(target.routes, {
      pageProtocol: typeof window === 'undefined' ? undefined : window.location.protocol,
      lastSuccessfulUrl: lastSuccessfulRouteUrl(target, this.connectivityEpoch.current)
    })
    // A saved host with no routes was reached over the page origin: probe it
    // there rather than declaring it dead forever. But only when this page is
    // that host's — when another saved host owns the origin (the same
    // `isPageOriginOwnedByAnotherHost` guard `openSocket` applies before it
    // falls back to the origin socket), that host's /health must not count as
    // the target answering.
    if (target.routes.length === 0) {
      if (await isPageOriginOwnedByAnotherHost(target.id)) return false
      return probeHostHealth()
    }
    if (plan.candidates.length === 0) return false
    for (let i = 0; i < plan.candidates.length; i += ROUTE_MAX_CONCURRENT_PROBES) {
      const batch = plan.candidates.slice(i, i + ROUTE_MAX_CONCURRENT_PROBES)
      const results = await Promise.all(
        batch.map((candidate) => {
          // A relay route reaches the host only under `/v1/relay/<hostId>` and with
          // the Connect edge header; its bare origin is the Connect service itself.
          const endpointBase = routeEndpointBase(candidate.route, target.id)
          if (!endpointBase) return Promise.resolve(false)
          const headers = getRemoteRouteConnectHeaders({
            hostId: target.id,
            hostPublicSpki: target.publicSpki,
            route: candidate.route,
            endpointBase
          })
          return probeHostHealth(endpointBase, headers)
        })
      )
      if (results.some(Boolean)) return true
    }
    return false
  }

  /**
   * `/health` probe cadence: fast (1-2 s) while the current outage is younger
   * than `INITIAL_UNREACHABLE_BUDGET_MS`, slow (15 s) after. The fast window
   * catches a routine restart the moment `/health` answers; once the budget
   * has already run out there is nothing to be fast for.
   */
  private hostProbeIntervalMs(): number {
    const since = this.offlineSince
    return since !== null && Date.now() - since < INITIAL_UNREACHABLE_BUDGET_MS
      ? HOST_OFFLINE_FAST_PROBE_INTERVAL_MS
      : HOST_OFFLINE_PROBE_INTERVAL_MS
  }

  /**
   * The remote host is unreachable but the elapsed budget has not run out:
   * keep quiet (the UI sees `reconnecting`, never `host-offline`) and probe
   * `/health` at the fast cadence so a routine restart reconnects at the
   * first answer instead of the next backoff slot.
   */
  private startOfflineProbing(): void {
    this.offlineSince ??= this.firstUnreachableAt ?? Date.now()
    this.offlineTargetHost ??= this.selectedSavedHost
    this.hostProbe.start()
  }

  /**
   * The host closed the socket with `1001`: it stopped on purpose, so a backoff
   * loop would only churn. Hold the reconnect cycle open (chat keeps its
   * "waiting" state and held prompts), report `host-offline`, and ask `/health`
   * at a slow cadence until the host answers.
   */
  private enterHostOffline(
    reason = 'host closed the WebSocket with 1001 (host stopping); probing /health slowly'
  ): void {
    this.hostOffline = true
    if (!this.explicitUrl) setActiveRemoteRoute(null)
    this.offlineSince ??= this.firstUnreachableAt ?? Date.now()
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer)
      this.reconnectTimer = null
    }
    if (!this.reconnecting) {
      this.reconnecting = true
      this.emitResyncing()
      this.onReconnectStateChange?.(true)
    }
    this.emitConnectionState('host-offline')
    void logFrontendError({
      level: 'warn',
      source: 'WsAcpTransport.hostOffline',
      message: reason
    })
    this.hostProbe.start()
  }

  /**
   * `/health` answered. In `host-offline`: leave it and reconnect once. Inside
   * the quiet unreachable window (a mid-session drop or 1001 whose budget has
   * not run out): cut the pending backoff short and reconnect at once.
   */
  private onHostAnswered(): void {
    if (this.disposed) return
    if (!this.hostOffline) {
      if (this.offlineSince !== null) {
        this.offlineSince = null
        this.expediteReconnect()
      }
      return
    }
    this.hostOffline = false
    this.offlineSince = null
    this.lastReconnectAttemptAt = Date.now()
    this.emitConnectionState('reconnecting')
    void this.reconnect()
  }

  private scheduleReconnect(): void {
    // Issue #907 (F3): a token-class refusal must NOT re-arm the backoff
    // loop — every retry would re-send the same refused token forever (the
    // original 8s churn). The flag is cleared by the next successful
    // authenticate, after which normal reconnect behavior resumes.
    if (this.tokenHalted || this.protocolHalted || this.hostOffline) return
    if (this.disposed || this.reconnectTimer) return
    let budgetEdgeMs: number | null = null
    if (getActiveHostId() !== 'local') {
      this.firstUnreachableAt ??= Date.now()
      const elapsed = Date.now() - this.firstUnreachableAt
      if (
        (!this.hasAuthenticatedOnce && this.unreachableAttempts >= INITIAL_UNREACHABLE_ATTEMPTS) ||
        elapsed >= INITIAL_UNREACHABLE_BUDGET_MS
      ) {
        // Authenticate cleared `offlineTargetHost`: restore it from the
        // selected saved host so the slow probes and manual Reconnect cover
        // every saved route, not just the last-answered URL.
        this.offlineTargetHost = this.selectedSavedHost
        this.enterHostOffline('selected host stayed unreachable; probing slowly')
        return
      }
      // Once the socket has authenticated, a routine restart must not surface
      // the offline screen inside the 10 s window: keep the reconnect banner
      // and probe `/health` fast so the channel reconnects at the first
      // answer instead of the next backoff slot.
      if (this.hasAuthenticatedOnce) this.startOfflineProbing()
      budgetEdgeMs = INITIAL_UNREACHABLE_BUDGET_MS - elapsed
    }
    // Exponential backoff with ±25 % jitter. The attempt counter is reset only
    // by `stableTimer` (`RECONNECT_STABLE_MS` of stable connection), never merely on connect.
    let delay = jitteredBackoffMs(this.reconnectAttempt)
    if (budgetEdgeMs !== null) {
      // The elapsed budget is re-checked only when a retry fails — an
      // unclamped 8 s rung would sleep straight past `firstUnreachableAt +
      // 10 s` and surface 'host-offline' at ~15 s. Land one retry just past
      // the budget edge so its failure check convicts on elapsed instead
      // (#2380 v1a).
      delay = Math.min(delay, Math.max(0, budgetEdgeMs) + 50)
    }
    this.reconnectAttempt += 1
    this.unreachableAttempts += 1
    // Story 5.3 (AC3): fire the reconnect listener BEFORE setting the timer so
    // the store can flip `transportReconnecting` immediately — the UI overlay
    // should appear as soon as the WS drop is detected, not after the backoff
    // delay. The listener is a no-op on Tauri desktop (never set).
    if (!this.reconnecting) {
      this.reconnecting = true
      this.emitResyncing()
      this.onReconnectStateChange?.(true)
      // Story 10: coarse health feed — a drop was detected and the backoff
      // loop is engaging. Fired alongside `onReconnectStateChange(true)`.
      this.emitConnectionState('reconnecting')
    }
    this.armReconnectTimer(delay)
  }

  /** Arm (or re-arm) the single backoff timer that runs one reconnect attempt. */
  private armReconnectTimer(delayMs: number): void {
    if (this.reconnectTimer) clearTimeout(this.reconnectTimer)
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null
      this.lastReconnectAttemptAt = Date.now()
      void this.reconnect()
    }, delayMs)
  }

  /**
   * Wake/online/visibility/focus signal during a pending backoff: run the
   * reconnect attempt now instead of waiting out the delay. Does NOT reset the
   * attempt counter (the stability rule owns that) and is rate-limited so
   * a burst of focus events cannot turn into a connect storm. Returns whether
   * a backoff was pending.
   */
  private expediteReconnect(): boolean {
    if (!this.reconnectTimer) return false
    const waitMs = this.lastReconnectAttemptAt + RECONNECT_EXPEDITE_MIN_INTERVAL_MS - Date.now()
    if (waitMs > 0) {
      // Rate-limited — but the signal still earns the earliest allowed slot:
      // re-arm the pending backoff at the limit edge instead of leaving a
      // long delay that a `/health` answer just made moot (#2380 v1a).
      this.armReconnectTimer(waitMs)
      return true
    }
    clearTimeout(this.reconnectTimer)
    this.reconnectTimer = null
    this.lastReconnectAttemptAt = Date.now()
    void this.reconnect()
    return true
  }

  private isSocketLive(): boolean {
    return this.socket?.readyState === WebSocket.OPEN && this.authed
  }

  private dropObsoleteSession(sid: string): void {
    this.subscribed.delete(sid)
    this.clearCursor(sid)
    this.seenTurnIds.delete(sid)
    this.sessionRetry.cancel(sid)
    this.resync.settle(sid)
  }

  private async reconnect(): Promise<void> {
    try {
      await this.connect()
      // A fresh pass owns every session again; drop retries from a prior socket.
      this.sessionRetry.cancelAll()
      const socket = this.socket
      const priority = (this.reconnectPriorityProvider?.() ?? []).filter((sid) =>
        this.subscribed.has(sid)
      )
      this.resync.reset([...priority, ...this.subscribed])
      await this.resubscribeSessions(socket, priority)
      this.reconnecting = false
      this.emitResyncing()
      this.emitConnectionState('connected')
      this.onReconnectStateChange?.(false, true)
      void this.resubscribeInBackground(socket)
    } catch (err) {
      // Story 8 (web honesty): an idle client — no subscribed sessions and no
      // in-flight requests — has nothing to recover, so its reconnect churn
      // (e.g. the server's 75s PONG watchdog killing the idle `/ws` mid-auth,
      // surfacing "WebSocket closed before auth") is benign and must not
      // pollute the warn-level error channel every ~68s forever. Demote to
      // info in exactly that state; a session-bearing or mid-request client
      // keeps the warn — a dropped channel there is a real outage.
      const idle = this.subscribed.size === 0 && this.pending.size === 0
      void logFrontendError({
        level: idle ? 'info' : 'warn',
        source: 'WsAcpTransport.reconnect',
        message: `ACP reconnect failed: ${String(err)}`
      })
      this.discardSocket('reconnect attempt failed')
      this.scheduleReconnect()
    }
  }

  /**
   * A timeout on a socket that still reads OPEN may be a half-open link; probe
   * once so each remaining session doesn't stall another RESUBSCRIBE_TIMEOUT_MS.
   * Rethrows `error` when the probe fails.
   */
  private async probeAfterResubscribeTimeout(sid: string, error: unknown): Promise<void> {
    if (!(error instanceof AcpTransportError) || error.code !== 'timeout') return
    try {
      await this.probeRoundTrip(`resubscribe of ${sid} timed out`)
    } catch (probeError) {
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.reconnect',
        message: `Resubscribe of ${sid} timed out and the socket failed its probe (half-open link): ${String(probeError)}`
      })
      throw error
    }
  }

  /** Resubscribe each listed session this pass still owes, one at a time. */
  private async resubscribeSessions(
    socket: WebSocket | null,
    sids: Iterable<string>
  ): Promise<void> {
    const retryingSessions: string[] = []
    const obsoleteSessions: string[] = []
    try {
      for (const sid of sids) {
        // Without this check the subscribe request would open a new socket
        // itself and resubscribe on it, behind the back of that socket's own pass.
        if (this.socket !== socket || !this.isSocketLive()) {
          throw new AcpTransportError('closed', 'WebSocket lost during the resubscribe pass')
        }
        const claimedByPrompt = this.resync.inFlightFor(sid)
        if (claimedByPrompt) {
          // Its caller hands a failure off; the pass only checks the link.
          const error = await claimedByPrompt.then(
            () => null,
            (err: unknown) => err
          )
          if (this.socket !== socket || !this.isSocketLive()) {
            throw new AcpTransportError('closed', 'WebSocket lost during the resubscribe pass')
          }
          if (error) await this.probeAfterResubscribeTimeout(sid, error)
          continue
        }
        if (!this.subscribed.has(sid)) {
          this.resync.settle(sid)
          continue
        }
        const run = this.resync.claim(sid, () =>
          this.subscribeNow(sid, this.lastSeq.get(sid) ?? 0, RESUBSCRIBE_TIMEOUT_MS)
        )
        if (!run) continue
        try {
          await run
        } catch (error) {
          if (error instanceof AcpTransportError && error.code === WS_ERROR_CODES.NOT_FOUND) {
            this.dropObsoleteSession(sid)
            obsoleteSessions.push(sid)
          } else if (!this.isSocketLive()) {
            throw error
          } else {
            // Armed before the probe so the chat reads as retrying (not live) while
            // it runs; a failed probe tears the socket down, which cancels it.
            retryingSessions.push(sid)
            this.sessionRetry.schedule(sid, error)
            await this.probeAfterResubscribeTimeout(sid, error)
          }
        }
      }
    } finally {
      if (obsoleteSessions.length > 0) {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.reconnect',
          message: `Dropped obsolete ACP subscription session ids: ${obsoleteSessions.join(', ')}`
        })
      }
      if (retryingSessions.length > 0) {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.reconnect',
          message: `ACP subscription recovery deferred to per-session retry for session ids: ${retryingSessions.join(', ')}`
        })
      }
    }
  }

  private async resubscribeInBackground(socket: WebSocket | null): Promise<void> {
    try {
      await this.resubscribeSessions(socket, this.owedSessions())
    } catch (err) {
      // Whoever closed or replaced this socket already scheduled the next reconnect or entered host-offline.
      if (this.socket !== socket) return
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.reconnect',
        message: `ACP background resubscribe failed: ${String(err)}`
      })
      this.discardSocket('background resubscribe failed')
      this.scheduleReconnect()
    }
  }

  /** The owed sessions, front first, read live so a promoted session goes next. */
  private *owedSessions(): Generator<string> {
    for (let sid = this.resync.peek(); sid !== undefined; sid = this.resync.peek()) yield sid
  }

  /** One per-session retry attempt (see {@link SessionResubscribeRetry}). */
  private async retrySessionSubscription(sid: string, mode: SessionRetryMode): Promise<void> {
    if (!this.subscribed.has(sid)) return
    try {
      if (mode === 'cursor') {
        await this.subscribeInternal(sid, this.lastSeq.get(sid) ?? 0, true, RESUBSCRIBE_TIMEOUT_MS)
      } else {
        await this.recoverSession(sid, RESUBSCRIBE_TIMEOUT_MS)
      }
    } catch (error) {
      if (error instanceof AcpTransportError && error.code === WS_ERROR_CODES.NOT_FOUND) {
        this.dropObsoleteSession(sid)
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.reconnect',
          message: `Dropped obsolete ACP subscription session ids: ${sid}`
        })
        return
      }
      throw error
    }
  }

  private giveUpSessionSubscription(sid: string, lastError: unknown): void {
    // Clear the mark so the next explicit subscribe (e.g. the next prompt)
    // re-subscribes instead of being skipped by the already-subscribed guard.
    this.subscribed.delete(sid)
    // Surface it through the store's degraded-recovery flow: this session lost
    // its stream while every other session keeps running.
    void Promise.resolve(
      this.recoveryHandler?.(
        { sessionId: sid, degraded: true },
        this.recoveryGenerationProvider?.(sid)
      )
    ).catch((error) => {
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.sessionResubscribe',
        message: `Reporting degraded session ${sid} failed: ${String(error)}`
      })
    })
    void logFrontendError({
      level: 'warn',
      source: 'WsAcpTransport.sessionResubscribe',
      message: `ACP session ${sid} could not be re-subscribed after bounded retries; the next subscribe will retry: ${String(lastError)}`
    })
  }

  protected expectsDeviceChallenge(): boolean {
    return deviceSecurityState() === 'ready' && typeof indexedDB !== 'undefined'
  }

  private acceptDeviceChallenge(payload: unknown): void {
    if (this.authed || this.deviceChallengeFailure) return
    const challenge = validDeviceChallenge(payload)
    if (!challenge) {
      this.deviceChallengeFailure = new Error('InvalidDeviceChallenge')
    } else if (
      this.deviceChallengePin &&
      (challenge.hostId !== this.deviceChallengePin.hostId ||
        challenge.publicSpki !== this.deviceChallengePin.publicSpki)
    ) {
      this.deviceChallengeFailure = new Error('HostKeyChanged')
    } else {
      this.deviceChallenge = challenge
      this.deviceChallengeAbsent = false
    }
    for (const wake of this.deviceChallengeWaiters) wake()
  }

  private async hasEnrolledCredentialForFallbackCheck(): Promise<boolean> {
    if (this.deviceAuth.hasCredential) return true
    const targetHostId =
      this.deviceChallengePin?.hostId ?? this.activeSavedHost?.id ?? resolveKnownDeviceHostId()
    if (targetHostId) {
      return await this.deviceAuth.restore(targetHostId)
    }
    return await hasStoredDeviceCredential()
  }

  private async waitForDeviceChallenge(): Promise<DeviceChallenge | null> {
    if (this.deviceChallengeFailure) throw this.deviceChallengeFailure
    if (this.deviceChallenge) return this.deviceChallenge
    if (!this.expectsDeviceChallenge()) return null
    const enrolledBeforeWait = await this.hasEnrolledCredentialForFallbackCheck()
    if (this.deviceChallengeFailure) throw this.deviceChallengeFailure
    if (this.deviceChallenge) return this.deviceChallenge
    if (this.deviceChallengeAbsent && !enrolledBeforeWait) return null
    await new Promise<void>((resolve) => {
      let finished = false
      const finish = () => {
        if (finished) return
        finished = true
        clearTimeout(timer)
        this.deviceChallengeWaiters.delete(finish)
        resolve()
      }
      const timer = setTimeout(finish, DEVICE_CHALLENGE_WAIT_MS)
      this.deviceChallengeWaiters.add(finish)
    })
    if (this.deviceChallengeFailure) throw this.deviceChallengeFailure
    if (this.deviceChallenge) return this.deviceChallenge
    if (enrolledBeforeWait || (await this.hasEnrolledCredentialForFallbackCheck())) {
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.handshake',
        message: 'Enrolled device did not receive authChallenge in time; refusing legacy fallback'
      })
      throw new AcpTransportError(
        'DEVICE_CHALLENGE_MISSING',
        'Device authentication challenge did not arrive'
      )
    }
    this.deviceChallengeAbsent = true
    return null
  }

  private async onMessage(raw: string): Promise<void> {
    this.liveness.touch()
    const receivedAt = Date.now()
    this.inboundFrames += 1
    let parsed: unknown
    try {
      parsed = JSON.parse(raw)
    } catch {
      return
    }
    if (!parsed || typeof parsed !== 'object') return
    const obj = parsed as Record<string, unknown>
    if (this.subscribeProgressAt.size > 0) this.noteSubscribeProgress(obj, receivedAt)

    if (!this.authed) {
      if (obj.type === 'authChallenge') {
        this.acceptDeviceChallenge(obj.payload)
        return
      }
      if (obj.type === 'events' && Array.isArray(obj.events)) {
        for (const inner of obj.events) {
          if (inner && typeof inner === 'object') {
            const event = inner as Record<string, unknown>
            if (event.type === 'authChallenge') this.acceptDeviceChallenge(event.payload)
          }
        }
      }
    }

    // Reply frame: has `ok` boolean + `id`
    if (typeof obj.id === 'string' && typeof obj.ok === 'boolean') {
      this.handleReply(obj as unknown as WsReply)
      return
    }

    // Delivery frames carry no seq. Any host frame proves the link is alive.
    if (obj.type === 'heartbeat') return
    if (obj.type === WS_WATCH_FRAME_TYPE) {
      this.watches.handleFrame(obj as unknown as WsWatchFrame)
      return
    }
    if (obj.type === WS_CANVAS_CALL_FRAME_TYPE) {
      this.canvas.handleFrame(obj as unknown as WsCanvasCallFrame)
      return
    }
    if (obj.type === WS_CANVAS_LEASE_LOST_FRAME_TYPE) {
      this.canvas.handleLeaseLost(obj as unknown as WsCanvasLeaseLostFrame)
      return
    }
    if (obj.type === 'gap' && typeof obj.sid === 'string') {
      const gapSid = obj.sid
      // Queued behind the events already received so it lands in wire order.
      this.eventTail = this.eventTail.then(() => this.handleGap(gapSid))
      return
    }

    if (obj.type === 'events' && Array.isArray(obj.events)) {
      const events = obj.events
      // Issue #907: a token-class halt rethrows from `handleEvent` — that
      // rejection must not poison `eventTail` (a rejected tail makes every
      // LATER event chain onto a dead promise, so a recovered socket's
      // auth_required is swallowed). Isolate each batch's failure to that
      // batch: openSocket's onmessage catch still observes it via the
      // returned promise.
      const batch = this.eventTail.then(async () => {
        for (const inner of events) {
          await this.handleEvent(inner as unknown as WsEvent)
        }
      })
      this.eventTail = batch.catch((err) => {
        // Observability: the isolation swallows the rejection so later
        // events chain onto a settled tail; keep the failure visible in the
        // durable log — EXCEPT the #907 token-halt rethrow, which
        // openSocket's onmessage catch observes identically and the
        // reconnect path already logs (avoiding a doubled warn per refusal).
        if (isHandshakeRefusal(err)) return
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.eventTail',
          message: `event batch handler rejected: ${String(err)}`
        })
      })
      return batch
    }

    // Event frame: has `type` + `seq`
    if (typeof obj.type === 'string' && typeof obj.seq === 'number') {
      // Same isolation as the batch branch above: the tail stays settled
      // even when a handler (auth halt) rejects.
      const chained = this.eventTail.then(() => this.handleEvent(obj as unknown as WsEvent))
      this.eventTail = chained.catch((err) => {
        // Same observability + same token-halt dedup as the batch branch.
        if (isHandshakeRefusal(err)) return
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.eventTail',
          message: `event handler rejected: ${String(err)}`
        })
      })
      return chained
    }
  }

  /**
   * The host dropped LOSSY events of `sid` for this connection. Install a
   * snapshot; this is an accelerator (the next event would expose the hole
   * anyway) so a gap for a session being synced is simply judged afterwards.
   */
  private handleGap(sid: string): void {
    if (!this.subscribed.has(sid)) return
    if (this.syncGate.hold(sid, { kind: 'gap' })) return
    this.recoverInBackground(sid, 'host gap frame')
  }

  private handleReply(reply: WsReply): void {
    const pending = this.pending.get(reply.id)
    if (!pending) return
    // `timer` is `number | null`; the guard narrows to a live handle.
    if (pending.timer) clearTimeout(pending.timer)
    this.pending.delete(reply.id)
    if (pending.progressSid) this.subscribeProgressAt.delete(pending.progressSid)
    const visibleAt = parseVisibleAt(reply.visible_at)
    if (reply.ok) {
      // A command resend that finds the first run still going answers
      // `{ receipt: "in_progress" }` (prompts keep it as their ok payload):
      // for any other command that is "still pending", never a result.
      if (
        pending.commandId &&
        pending.type !== 'send_prompt' &&
        isInProgressReceipt(reply.payload)
      ) {
        pending.reject(
          new AcpTransportError(
            COMMAND_IN_PROGRESS_CODE,
            `${pending.type} is still running on the host`,
            visibleAt
          )
        )
        return
      }
      if (visibleAt !== undefined) pending.onVisibleAt?.(visibleAt)
      pending.resolve(reply.payload)
    } else {
      pending.reject(
        new AcpTransportError(
          reply.err.code,
          reply.err.message || reply.err.code,
          visibleAt,
          reply.err.details
        )
      )
    }
  }

  private activateHost(id: string): void {
    if (isTauriContext()) return
    if (activateAuthenticatedHost(id)) return
    this.dispose()
    switchHost(id)
    throw new AcpTransportError('closed', 'Host changed; reloading client')
  }

  private emitAuthenticatedHostId(hostId: string | null): void {
    if (!hostId || this.authenticatedHostId === hostId) return
    this.authenticatedHostId = hostId
    for (const listener of this.hostIdListeners) listener(hostId)
  }

  /** Persist a v2 reply's public host identity and addresses; credentials never enter this store. */
  private noteAuthenticatedHost(auth: unknown): void {
    if (!auth || typeof auth !== 'object') return
    const authenticatedSocket = this.socket
    const reply = auth as { host?: unknown; routes?: unknown }
    const host = reply.host as Partial<AuthHost> | undefined
    if (
      !host ||
      typeof host.id !== 'string' ||
      !host.id ||
      typeof host.displayName !== 'string' ||
      typeof host.publicSpki !== 'string' ||
      typeof host.generation !== 'number'
    ) {
      return
    }
    const routes = Array.isArray(reply.routes) ? (reply.routes as Route[]) : []
    void savedHostsStore()
      .upsertHost(
        {
          id: host.id,
          displayName: host.displayName,
          publicSpki: host.publicSpki,
          generation: host.generation
        },
        routes
      )
      .then((saved) => {
        // A normal page-origin handshake learns the host identity only after
        // the socket is already up. Treat that origin as the active route so a
        // tunnel page can still promote a healthy direct standby in this session;
        // the next reconnect will race the persisted route list from the start.
        if (
          this.activeSavedHost?.id === saved.id ||
          !authenticatedSocket ||
          this.socket !== authenticatedSocket ||
          !this.isSocketLive()
        ) {
          return
        }
        if (typeof window === 'undefined') return
        const origin = normalizeRouteUrl(window.location.origin)
        const active = saved.routes.find((route) => route.url === origin)
        if (!active) return
        this.activeSavedHost = saved
        this.activeRoute = active
        this.startStandbyMonitor()
      })
      .catch((error: unknown) => {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport.savedHosts',
          message: `failed to save the authenticated host identity: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
      })
  }

  /** Post-authentication setup shared by the origin socket and an adopted route winner. */
  private finishAuthenticatedHandshake(
    auth: {
      hostId?: string
      host?: { id?: unknown; displayName?: unknown }
      device?: { id?: unknown; access?: unknown }
      capabilities?: { write?: unknown }
      historyMode?: HistoryMode
      runtimePolicy?: AcpRuntimePolicy
      changesRequested?: unknown
      canRequestChanges?: unknown
      approvalCode?: unknown
    },
    adopted = false,
    authenticatedWithCredential = adopted
  ): void {
    this.invalidateApprovalPoll()
    const explicitHostId = typeof auth.hostId === 'string' && auth.hostId ? auth.hostId : null
    const replyHostId = typeof auth.host?.id === 'string' && auth.host.id ? auth.host.id : null
    const challengeHostId =
      typeof this.deviceChallenge?.hostId === 'string' && this.deviceChallenge.hostId
        ? this.deviceChallenge.hostId
        : null
    const resolvedHostId = explicitHostId ?? replyHostId ?? challengeHostId
    clearHostNeedsPairing(this.activeSavedHost?.id)
    clearHostNeedsPairing(resolvedHostId)
    if (!adopted && !isTauriContext()) {
      if (!resolvedHostId && getActiveHostId() !== 'local') {
        void logFrontendError({
          level: 'warn',
          source: 'WsAcpTransport',
          message: 'Host identity missing from authentication reply; remote namespace refused'
        })
        this.dispose()
        throw new AcpTransportError('closed', 'Host identity missing from authentication reply')
      }
      if (!this.explicitUrl && !this.activeSavedHost) {
        notePageOriginHandshake(this.socket?.url ?? this.currentDirectSocketUrl, resolvedHostId)
      }
      this.activateHost(resolvedHostId ?? 'local')
    }
    if (typeof auth.device?.id === 'string' && auth.device.id.length > 0) {
      this.authenticatedDeviceId = auth.device.id
    }
    if (auth.device?.access === 'full-control' || auth.device?.access === 'view-only') {
      this.authenticatedDeviceAccess = auth.device.access
    } else if (typeof auth.capabilities?.write === 'boolean') {
      this.authenticatedDeviceAccess = auth.capabilities.write ? 'full-control' : 'view-only'
    }
    this.noteAuthenticatedHost(auth)
    if (this.deviceAuth.hasCredential) {
      flagDeviceAuthenticated()
      // A Troupe Connect device opens view-only; show its request to make
      // changes (asking for the code only when this device holds none for
      // this host) or offer Make changes.
      void noteDeviceAuthenticated(auth, () => this.requestDeviceChanges())
    }
    if (authenticatedWithCredential && this.deviceAuth.hasCredential) {
      const activeId = getActiveHostId()
      const deviceHostId =
        this.activeSavedHost?.id ??
        (activeId !== 'local' ? activeId : (this.deviceChallenge?.hostId ?? null))
      void recordDeviceChannelMigration(deviceHostId, 'ws')
    }
    this.negotiatedHistoryMode = auth?.historyMode ?? 'live_only'
    this.runtimePolicy = auth?.runtimePolicy ?? null
    this.authed = true
    this.hasAuthenticatedOnce = true
    this.firstUnreachableAt = null
    this.unreachableAttempts = 0
    this.offlineTargetHost = null
    this.offlineSince = null
    this.hostProbe.stop()
    // Issue #907 (F3): the handshake succeeded — any prior token-class
    // halt is over; normal reconnect semantics resume from here.
    this.tokenHalted = false
    this.protocolHalted = null
    clearProtocolMismatchLatch()
    this.emitAuthenticatedHostId(resolvedHostId)
    // Story 10: the socket is OPEN + the token-gate handshake completed.
    // 'connected' fires here ONLY for a fresh (initial or manual)
    // connect — during a reconnect cycle the state stays 'reconnecting'
    // until `reconnect()` finishes re-subscribing every required
    // session; a resubscription failure must not leave the store
    // believing the channel is healthy while retries continue.
    if (!this.reconnecting) this.emitConnectionState('connected')
    // Start the application-level heartbeat now that the socket is OPEN
    // + authed — it refreshes the server keepalive watchdog through proxies
    // that strip WS-level Ping/Pong so a focused tab stops dropping at ~75s.
    this.startHeartbeat()
    this.startStableTimer()
    // Every watch rebuilds from fresh full state on this socket.
    this.watches.onConnected()
    this.canvas.onConnected()
    // CAP-3: if the tab is already hidden when auth completes (e.g. a
    // reconnect that finished while backgrounded), the hide event fired
    // before we were authed and was a no-op. Re-sync the server's watchdog
    // to the 5-min background ceiling now that this connection is live.
    if (typeof document !== 'undefined' && document.visibilityState === 'hidden') {
      this.sendLifecycleSignal('background')
    }
  }

  private async handleEvent(evt: WsEvent): Promise<void> {
    const eventType = evt.type as string
    if (eventType === 'authChallenge') return
    if (
      eventType === 'device.paired' ||
      eventType === 'device.approved' ||
      eventType === 'device.revoked' ||
      eventType === 'device.enrolled'
    ) {
      this.emitLocal(eventType, evt.payload)
      return
    }
    if (eventType === 'routes.changed') {
      const host = this.activeSavedHost
      const routes = (evt.payload as { routes?: unknown } | undefined)?.routes
      if (host && Array.isArray(routes)) {
        void savedHostsStore()
          .mergeRoutes(host.id, routes as Route[])
          .then((updated) => {
            if (updated && this.activeSavedHost?.id === updated.id) {
              this.activeSavedHost = updated
              if (!this.standbyProbe && !this.standbyRetryTimer) this.startStandbyMonitor()
            }
          })
          .catch((error: unknown) => {
            void logFrontendError({
              level: 'warn',
              source: 'WsAcpTransport.savedHosts',
              message: `failed to merge a routes.changed update: ${
                error instanceof Error ? error.message : String(error)
              }`
            })
          })
      }
      return
    }
    // #907 / CodeQL hardening: validate the event type against the shared
    // protocol registry BEFORE branching on it — the token send is gated by
    // a registry-validated boolean plus connection state, never the raw
    // wire string alone (a malformed/unknown frame cannot trigger auth).
    const isAuthRequiredEvent =
      evt.type === 'auth_required' && (WS_EVENT_TYPES as readonly string[]).includes(evt.type)
    // State-scoped, not string-trusted: the server emits `auth_required` as
    // the FIRST frame on every connection. Honor it only while this socket
    // is unauthenticated — a repeat after a completed handshake is
    // protocol-invalid (the wire string alone never triggers the token send).
    if (isAuthRequiredEvent && !this.authed) {
      // CAP-1 interim gate: present the resolved web auth token (URL #token=
      // fragment → localStorage), falling back to the legacy 'dev' placeholder that
      // ungated servers accept (byte-identical pre-gate behavior). Send
      // directly (socket is already open); do NOT call request()→connect() or
      // we deadlock on the in-flight connect promise.
      try {
        const challenge = await this.waitForDeviceChallenge()
        const auth = await this.sendWhenOpen<AcpAuthenticateReply>(
          'authenticate',
          challenge
            ? await this.deviceAuth.payload(challenge, this.authenticateToken())
            : buildAuthenticatePayload(this.authenticateToken())
        )
        const authenticatedWithCredential =
          Boolean(challenge) && this.deviceAuth.lastHandshakeUsedCredential
        await this.deviceAuth.enrolled(auth)
        if (this.deviceAuth.hasCredential)
          this.authenticateRoutePayload = ({ challenge }) =>
            this.deviceAuth.payload(challenge as DeviceChallenge, null, true)
        if (isPendingApprovalReply(auth)) {
          this.startDeviceApprovalPoll(pendingApprovalCode(auth))
          return
        }
        this.finishAuthenticatedHandshake(auth, false, authenticatedWithCredential)
      } catch (err) {
        if (err instanceof AcpTransportError) {
          await recordDeviceRefusal(this.deviceAuth, err.code, 'WsAcpTransport.handshake')
          const refusalKind = deviceRefusalKind(err.code)
          if (
            refusalKind === 'revoked' ||
            refusalKind === 'rejected' ||
            refusalKind === 're-pair'
          ) {
            resetDeviceMigrationState(this.deviceChallenge?.hostId ?? this.activeSavedHost?.id)
            markHostNeedsPairing(this.activeSavedHost?.id ?? this.deviceChallenge?.hostId)
          }
          if (refusalKind === 'pending') flagDeviceWaiting()
        }
        if (err instanceof Error && err.message === 'HostKeyChanged') {
          this.tokenHalted = true
          flagWebAuthUnauthorized('HostKeyChanged')
          this.socket?.close()
          throw err
        }
        if (
          err instanceof AcpTransportError &&
          (err.code === WS_ERROR_CODES.PROTOCOL_VERSION_MISMATCH ||
            err.code === WS_ERROR_CODES.INVALID_CLIENT_IDENTITY)
        ) {
          // AD-15: a stale protocol / bad identity is permanent for this
          // page — never retried. Version mismatch reloads once (loop
          // latch inside the helper); a bad identity is a plain halt.
          this.protocolHalted = err
          this.reconnecting = false
          this.emitResyncing()
          this.reconnectAttempt = 0
          this.unreachableAttempts = 0
          this.onReconnectStateChange?.(false)
          this.emitConnectionState('disconnected')
          try {
            this.socket?.close()
          } catch {
            /* ignore — already closing */
          }
          if (err.code === WS_ERROR_CODES.PROTOCOL_VERSION_MISMATCH) {
            handleProtocolVersionMismatch('WsAcpTransport')
          } else {
            void logFrontendError({
              level: 'error',
              source: 'WsAcpTransport.handshake',
              message: `authenticate refused (${err.code}); reconnecting is stopped`
            })
          }
          throw err
        }
        // Issue #907 (F3): an `unauthorized` authenticate refusal is a TOKEN
        // problem, not a network one — retrying with the same token can never
        // succeed. Halt the reconnect backoff loop (socket stays closed) and
        // flag the web auth gate so the token-entry screen re-surfaces; the
        // next `request()`→`connect()` after a successful token submission
        // re-establishes the channel normally. The WS transport only exists
        // on web (Tauri uses the IPC transport), and `flagWebAuthUnauthorized`
        // also no-ops on Tauri — desktop semantics stay byte-identical.
        if (
          err instanceof AcpTransportError &&
          (err.code === WS_ERROR_CODES.UNAUTHORIZED ||
            err.code === 'AUTH_INVALID_SECRET' ||
            ['revoked', 'rejected', 're-pair'].includes(deviceRefusalKind(err.code) ?? ''))
        ) {
          this.haltTokenReconnect('WsAcpTransport')
          if (deviceRefusalKind(err.code) === 'rejected') {
            flagDeviceRejected('WsAcpTransport')
          }
          // Rethrow (still inside the halted state): `openSocket`'s
          // `onmessage` catch forwards the refusal to whoever awaited
          // `connect()`, and the WS `onclose` that follows is a no-op —
          // `scheduleReconnect` is guarded by `tokenHalted`, so the churn
          // stops here exactly once.
          throw err
        }
        try {
          this.socket?.close()
        } catch {
          /* ignore */
        }
        throw err instanceof Error ? err : new AcpTransportError('closed', 'authenticate failed')
      }
      this.emitLocal(evt.type, evt.payload)
      return
    }

    // The host sends no event without a session except `auth_required`
    // (handled above): anything else is a protocol violation.
    if (evt.sid == null || evt.seq === 0) {
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.handleEvent',
        message: `dropped an event without a session log position (${String(evt.type)})`
      })
      return
    }

    const sid = evt.sid
    this.refreshPromptActivity(sid)
    this.applySessionEvent(sid, evt)
  }

  /**
   * Apply one session event against the contiguous cursor: a duplicate is
   * dropped, replay (`seq <= headSeq`) and the next live seq are delivered, and
   * a skipped seq is NOT applied — the session installs a snapshot instead of
   * waiting for the missing event.
   */
  private applySessionEvent(sid: string, evt: WsEvent): void {
    if (this.syncGate.hold(sid, { kind: 'event', evt })) return
    const last = this.lastSeq.get(sid) ?? 0
    const verdict = judgeEvent(last, this.headSeqs.get(sid) ?? last, evt.seq)
    if (verdict === 'duplicate') return
    if (verdict === 'gap') {
      this.recoverInBackground(
        sid,
        `seq ${evt.seq} arrived after ${Math.max(last, this.headSeqs.get(sid) ?? 0)}`
      )
      // The event that exposed the hole is judged again once the snapshot is in.
      this.syncGate.hold(sid, { kind: 'event', evt })
      return
    }

    // Idempotent prompt_complete: drop a duplicate turn-id but advance the
    // cursor so the seq pipeline cannot stall.
    if (wsTierOf(evt.type) === 'idempotent' && evt.type === 'prompt_complete') {
      const turnId = extractTurnId(evt.payload)
      if (turnId && this.seenTurnIds.get(sid)?.has(turnId)) {
        this.lastSeq.set(sid, evt.seq)
        return
      }
    }
    this.deliverContiguous(sid, evt)
  }

  private deliverContiguous(sid: string, evt: WsEvent): void {
    this.lastSeq.set(sid, evt.seq)
    if (evt.type === 'prompt_complete') {
      const turnId = extractTurnId(evt.payload)
      if (turnId) {
        let seen = this.seenTurnIds.get(sid)
        if (!seen) {
          seen = new Set()
          this.seenTurnIds.set(sid, seen)
        }
        seen.add(turnId)
      }
    }
    // A replayed approval the reply's pending list settled: the list already
    // restored it if it is still pending, and an answered one stays gone.
    if (this.pendingCoverage.covers(sid, evt)) return
    // Pass the envelope seq through so store handlers can seq-dedupe live
    // events against the authoritative fetched payload (CAP-3 replay
    // contract): events already covered by the payload are dropped.
    this.emitLocal(evt.type, evt.payload, evt.seq)
  }

  private emitLocal(wsType: string, payload: unknown, eventSeq?: number): void {
    const set = this.listeners.get(wsType)
    if (!set) return
    for (const cb of set) {
      try {
        cb(payload, eventSeq)
      } catch (err) {
        console.error('[acp-transport] listener error', err)
      }
    }
  }

  private refreshPromptActivity(sessionId: string): void {
    const serverInactivityMs =
      this.runtimePolicy?.promptInactivityTimeoutMs ?? FALLBACK_SEND_PROMPT_INACTIVITY_MS
    // 0 = server-imposed unlimited inactivity: no inactivity budget is imposed.
    const inactivityMs = serverInactivityMs > 0 ? serverInactivityMs + SEND_PROMPT_GRACE_MS : 0
    for (const [id, pending] of this.pending) {
      if (pending.type !== 'send_prompt' || pending.sessionId !== sessionId) continue
      // Reset the inactivity timer but never extend past the absolute deadline.
      const timerMs = this.computeSendPromptTimerMs(inactivityMs, pending.deadline)
      if (pending.timer) clearTimeout(pending.timer)
      pending.timer =
        timerMs > 0
          ? setTimeout(() => {
              this.pending.delete(id)
              pending.reject(new AcpTransportError('timeout', 'Request send_prompt timed out'))
            }, timerMs)
          : null
    }
  }

  /**
   * Compute the send_prompt inactivity timer, in ms, honouring the server's
   * unlimited (0) sentinels. Returns 0 when both the inactivity budget and the
   * hard-cap deadline are unlimited — the caller then sets no client-side
   * timer (the request waits for a reply / cancel / socket close only).
   */
  private computeSendPromptTimerMs(inactivityMs: number, deadline: number | undefined): number {
    if (inactivityMs > 0) {
      const remaining = deadline != null ? deadline - Date.now() : inactivityMs
      return Math.min(inactivityMs, Math.max(0, remaining))
    }
    if (deadline != null) return Math.max(0, deadline - Date.now())
    return 0
  }

  /** Stamp replay progress for each subscribing session a frame (or `events` batch) carries. */
  private noteSubscribeProgress(obj: Record<string, unknown>, receivedAt: number): void {
    const frames = obj.type === 'events' && Array.isArray(obj.events) ? obj.events : [obj]
    for (const frame of frames) {
      const sid = (frame as { sid?: unknown } | null)?.sid
      if (typeof sid === 'string' && this.subscribeProgressAt.has(sid)) {
        this.subscribeProgressAt.set(sid, receivedAt)
      }
    }
  }

  /**
   * A `subscribe` timer that measures no progress, not total time: the host
   * streams the session's replay before the reply, so it re-arms while that
   * session's events keep arriving and fires after `idleMs` without one, or at
   * {@link SUBSCRIBE_MAX_MS} overall. Frames for other sessions (another chat
   * streaming) and heartbeats are not progress: the reply settles the request.
   */
  private armProgressTimer(
    id: string,
    entry: Pending,
    sessionId: unknown,
    idleMs: number
  ): ReturnType<typeof setTimeout> {
    const startedAt = Date.now()
    const framesAtStart = this.inboundFrames
    const sid = typeof sessionId === 'string' ? sessionId : null
    if (sid) {
      this.subscribeProgressAt.set(sid, 0)
      entry.progressSid = sid
    }
    const fire = (): void => {
      if (this.pending.get(id) !== entry) {
        if (sid) this.subscribeProgressAt.delete(sid)
        return
      }
      const now = Date.now()
      const progressAt = sid ? (this.subscribeProgressAt.get(sid) ?? 0) : 0
      const capLeft = startedAt + SUBSCRIBE_MAX_MS - now
      const idleLeft = progressAt + idleMs - now
      if (progressAt > startedAt && idleLeft > 0 && capLeft > 0) {
        entry.timer = setTimeout(fire, Math.min(idleLeft, capLeft))
        return
      }
      this.pending.delete(id)
      if (sid) this.subscribeProgressAt.delete(sid)
      const elapsedS = Math.round((now - startedAt) / 1000)
      const frames = this.inboundFrames - framesAtStart
      void logFrontendError({
        level: 'warn',
        source: 'WsAcpTransport.subscribe',
        message: `subscribe of ${String(sessionId)} timed out after ${elapsedS}s with ${frames} host frames received (${capLeft > 0 ? `no progress for ${idleMs / 1000}s` : `cap ${SUBSCRIBE_MAX_MS / 1000}s`})`
      })
      entry.reject(new AcpTransportError('timeout', 'Request subscribe timed out'))
    }
    return setTimeout(fire, idleMs)
  }

  private request<T = unknown>(
    type: WsRequestType,
    payload: unknown,
    timeoutOverrideMs?: number,
    command?: CommandCallOptions
  ): Promise<T> {
    // Ensure connected first (unless socket already open — avoids reconnect loops).
    if (this.socket?.readyState === WebSocket.OPEN) {
      return this.sendWhenOpen(type, payload, timeoutOverrideMs, command)
    }
    return this.connect().then(() => this.sendWhenOpen(type, payload, timeoutOverrideMs, command))
  }

  /** Send a request assuming the socket is already OPEN (used during auth handshake). */
  private sendWhenOpen<T = unknown>(
    type: WsRequestType,
    payload: unknown,
    timeoutOverrideMs?: number,
    command?: CommandCallOptions
  ): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const id = randomUUID()
      // `id` is a fresh per-attempt correlation id; `command_id` is the stable
      // AD-5 command id every resend of one command reuses.
      const frame: WsRequest = {
        id,
        type,
        payload,
        ...(command?.commandId ? { command_id: command.commandId } : {})
      }
      const payloadRecord =
        payload && typeof payload === 'object' ? (payload as Record<string, unknown>) : null
      const sessionId =
        type === 'send_prompt' && typeof payloadRecord?.sessionId === 'string'
          ? payloadRecord.sessionId
          : undefined
      const isSendPrompt = type === 'send_prompt'
      const serverInactivityMs = isSendPrompt
        ? (this.runtimePolicy?.promptInactivityTimeoutMs ?? FALLBACK_SEND_PROMPT_INACTIVITY_MS)
        : 0
      const serverHardCapMs = isSendPrompt
        ? (this.runtimePolicy?.turnTimeoutMs ?? FALLBACK_SEND_PROMPT_INACTIVITY_MS)
        : 0
      // 0 = server-imposed unlimited; a non-zero value is the bounded budget
      // plus the grace margin so the server's typed timeout wins the race.
      const inactivityMs = serverInactivityMs > 0 ? serverInactivityMs + SEND_PROMPT_GRACE_MS : 0
      // Absolute ceiling: the inactivity refresh never extends past this
      // deadline so a long-stalled turn still times out despite intermittent
      // activity. `0` (unlimited hard cap) → no absolute deadline.
      const deadline =
        serverHardCapMs > 0 ? Date.now() + serverHardCapMs + SEND_PROMPT_GRACE_MS : undefined
      // `authenticate_agent` is an interactive agent auth flow (the provider
      // may open a browser + wait for the user to sign in) — apply NO
      // client-side timeout (0 = no timer), matching the `send_prompt`
      // unlimited-policy pattern (the host awaits the agent reply
      // indefinitely). A reply, disconnect, or disposal resolves/rejects the
      // pending request.
      const isAuthenticateAgent = type === 'authenticate_agent'
      // Per-request-type table (CLI-F2): each timer is >= the host's own bound
      // for that operation (install, catalog refresh, session open/reopen).
      // `timeoutOverrideMs` lets the reconnect resubscribe pass bound a single
      // `subscribe` more tightly than the generic timer.
      const timerMs = isSendPrompt
        ? this.computeSendPromptTimerMs(inactivityMs, deadline)
        : isAuthenticateAgent
          ? 0
          : (timeoutOverrideMs ?? requestTimeoutMs(type))
      const entry: Pending = {
        resolve: (v) => resolve(v as T),
        reject,
        timer: null,
        type,
        sessionId,
        deadline,
        commandId: command?.commandId,
        onVisibleAt: command?.onVisibleAt
      }
      if (timerMs > 0) {
        entry.timer =
          type === 'subscribe'
            ? this.armProgressTimer(id, entry, payloadRecord?.sessionId, timerMs)
            : setTimeout(() => {
                this.pending.delete(id)
                reject(new AcpTransportError('timeout', `Request ${type} timed out`))
              }, timerMs)
      }
      const timer = entry.timer
      this.pending.set(id, entry)
      if (!this.socket || this.socket.readyState !== WebSocket.OPEN) {
        if (timer) clearTimeout(timer)
        this.pending.delete(id)
        reject(new AcpTransportError('closed', 'WebSocket not open'))
        return
      }
      this.socket.send(JSON.stringify(frame))
      // CAP-3: the host drops its 5-min background ceiling on any normal frame,
      // keepalive pings included. While hidden, re-assert it after every request:
      // a hidden page's timers can be throttled or frozen past 75 s (#2983 lost a
      // relayed socket that way).
      if (this.authed && pageHidden()) this.sendLifecycleSignal('background')
    })
  }
}

function pageHidden(): boolean {
  return typeof document !== 'undefined' && document.visibilityState === 'hidden'
}

/** The host's `{ receipt: "in_progress" }` answer to a resend of a running command. */
/** The string entries of a JSON object; anything else reads as `{}`. */
function stringRecord(value: unknown): Record<string, string> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return {}
  return Object.fromEntries(
    Object.entries(value).filter((entry): entry is [string, string] => typeof entry[1] === 'string')
  )
}

function isInProgressReceipt(payload: unknown): boolean {
  return (
    typeof payload === 'object' &&
    payload !== null &&
    (payload as { receipt?: unknown }).receipt === 'in_progress'
  )
}

function extractTurnId(payload: unknown): string | null {
  if (!payload || typeof payload !== 'object') return null
  const p = payload as Record<string, unknown>
  if (typeof p.turnId === 'string') return p.turnId
  if (typeof p.turn_id === 'string') return p.turn_id
  // No unsafe sessionId:stopReason composite — that collapses distinct turns.
  return null
}
