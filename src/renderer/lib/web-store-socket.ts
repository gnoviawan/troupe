import {
  WS_ERROR_CODES,
  type WsRequest,
  type WsRequestType
} from '@shared/types/web-protocol.types'
import { randomUUID } from '@/lib/uuid'
import { getAcpTransport, resolveWsUrl } from './acp-transport'
import { HOST_GOING_AWAY_CLOSE_CODE, probeHostHealth } from './acp-transport/host-offline'
import type { AcpTransport } from './acp-transport/types'
import { HANDSHAKE_TIMEOUT_MS } from './acp-transport/ws-transport-timing'
import {
  getActiveHostBaseUrl,
  isSamePageOrigin,
  resolveActiveHostBaseUrl,
  resolveActiveHostWsUrl
} from './active-host-route'
import { getActiveRemoteRoute, subscribeActiveRemoteRoute } from './active-remote-route'
import { getAuthRecoveryGeneration } from './auth-recovery-generation'
import { buildDeviceCredentialPayload, SocketChallengeWaiter } from './device-auth'
import {
  canUseDeviceSession,
  handleDeviceSessionRefusal,
  hasStoredDeviceCredential,
  isDeviceTrustErrorCode,
  recordDeviceChannelMigration,
  resolveKnownDeviceHostId
} from './device-session'
import { activateAuthenticatedHost, getActiveHostId, switchHost } from './host-context'
import { ROUTE_CHANGED_CODE } from './ipc/http'
import { logFrontendError } from './log-api'
import { isActiveHostOnPage } from './page-host'
import { normalizeRouteUrl, savedHostsStore } from './saved-hosts'
import { isTauriContext } from './tauri-runtime'
import { isHostedFleetLobbyActive, isHostedWebClient } from './troupe-connect/hosted-mode'
import { flagDeviceWaiting, flagWebAuthUnauthorized } from './web-auth-gate'
import { getWebAuthToken } from './web-auth-token'
import { buildAuthenticatePayload, getDeviceId } from './web-client-identity'
import { clearProtocolMismatchLatch, handleProtocolVersionMismatch } from './web-protocol-reload'

/** Transport-level failure carrying the server's stable error `code`. */
export interface StoreError {
  code: string
  message: string
}

interface PendingRequest {
  resolve: (value: unknown) => void
  reject: (err: StoreError) => void
}

/**
 * Minimal authenticated WS client for the store request types. Speaks only
 * `authenticate` + `store_read` / `store_write` / `store_delete`; replies are
 * matched by correlation id. The connect promise settles only after the
 * `auth_required` → `authenticate` handshake completes.
 */
/**
 * Whether the selected saved host's winning base is one of its relay routes,
 * per (host, base), so a request does not read IndexedDB every time. Cleared
 * when the active remote route changes.
 */
let relayVerdict: { hostId: string; base: string; usesRelay: boolean } | null = null
subscribeActiveRemoteRoute(() => {
  relayVerdict = null
})

/** Test seam: drop the cached per-(host, base) relay verdict between tests. */
export function __resetStoreCarrierVerdictForTesting(): void {
  relayVerdict = null
}

/** How many times one dispatch restarts its carrier choice after a route change. */
const MAX_CARRIER_SELECTIONS = 3

/** The route state a carrier choice depends on: selected host, adopted route, winning base. */
interface CarrierRoute {
  hostId: string
  endpoint: string
  base: string
}

function carrierRouteSnapshot(): CarrierRoute {
  return {
    hostId: getActiveHostId(),
    endpoint: getActiveRemoteRoute()?.endpointBase ?? '',
    base: getActiveHostBaseUrl() ?? ''
  }
}

/**
 * Whether the route moved since `before`. The first route resolution fills an
 * empty base cache; that fill alone is not a change.
 */
function carrierRouteChangedSince(before: CarrierRoute): boolean {
  const now = carrierRouteSnapshot()
  return (
    now.hostId !== before.hostId ||
    now.endpoint !== before.endpoint ||
    (before.base !== '' && now.base !== before.base)
  )
}

function isRouteChanged(err: unknown): boolean {
  return (err as StoreError | null)?.code === ROUTE_CHANGED_CODE
}

export class WebStoreSocket {
  private socket: WebSocket | null = null
  private authed = false
  private _authenticatedDeviceId: string | null = null
  private _authenticatedHostId: string | null = null
  private _authenticatedSignedDevice = false
  /**
   * Monotonic count of successful `authenticate` handshakes on this instance.
   * Lets callers that must re-ask the host after a refusal (e.g. the legacy
   * store migration, refused with `forbidden` while the device is not
   * full-control) retry exactly when this socket has re-authenticated, which
   * is when a changed access grant or policy can be observed.
   */
  private _authEpoch = 0
  private _allowPageToken = false
  private challengeHostId: string | null = null
  private connecting: Promise<void> | null = null
  private cancelOpen: ((err: StoreError) => void) | null = null
  /**
   * AD-15: the host refused `authenticate` with `protocol_version_mismatch` /
   * `invalid_client_identity` (or a host-change reload). Permanent for this page.
   */
  private halted: StoreError | null = null
  /**
   * Generation-scoped halt for device-trust or policy-off refusals so explicit
   * user recovery (re-pair, valid token submit, or policy retry) re-enables
   * connects while still preventing reconnect loops while unrecovered.
   */
  private deviceHalted: { err: StoreError; generation: number } | null = null
  /**
   * The host closed the socket with `1001` (it stopped). This socket has no
   * reconnect loop (every request connects on demand), so the flag only makes
   * the next request ask `GET /health` once instead of opening a doomed socket.
   */
  private hostOffline = false
  private readonly pending = new Map<string, PendingRequest>()
  private readonly wsUrl: string
  private readonly explicitUrl: boolean
  private readonly wsCtor: typeof WebSocket
  private readonly deviceId: string | undefined
  private readonly authToken: () => string | null
  private readonly keepAliveMs: number
  private readonly hasExplicitCarrier: boolean
  private keepAliveTimer: ReturnType<typeof setInterval> | null = null

  constructor(opts?: {
    url?: string
    WebSocketImpl?: typeof WebSocket
    deviceId?: string
    authToken?: () => string | null
    keepAliveMs?: number
  }) {
    this.hasExplicitCarrier = Boolean(opts?.url || opts?.WebSocketImpl)
    this.deviceId = opts?.deviceId
    this.authToken = opts?.authToken ?? (() => getWebAuthToken() ?? 'dev')
    this.keepAliveMs = opts?.keepAliveMs ?? 0
    this.explicitUrl = opts?.url !== undefined
    this.wsUrl =
      opts?.url ?? (typeof window !== 'undefined' ? resolveWsUrl() : 'ws://127.0.0.1:8080/ws')
    this.wsCtor = opts?.WebSocketImpl ?? WebSocket
  }

  get authenticatedDeviceId(): string | null {
    return this._authenticatedDeviceId
  }

  get authenticatedHostId(): string | null {
    return this._authenticatedHostId
  }

  get isSignedDeviceAuth(): boolean {
    return this._authenticatedSignedDevice
  }

  /** Successful `authenticate` handshakes so far on this socket instance. */
  get authEpoch(): number {
    return this._authEpoch
  }

  get allowPageToken(): boolean {
    return this._allowPageToken
  }

  close(): void {
    this.stopKeepAlive()
    const ws = this.socket
    const cancel = this.cancelOpen
    this.socket = null
    this.authed = false
    this._authenticatedDeviceId = null
    this._authenticatedHostId = null
    this._authenticatedSignedDevice = false
    this._allowPageToken = false
    this.challengeHostId = null
    this.cancelOpen = null
    if (ws) {
      ws.onopen = null
      ws.onmessage = null
      ws.onerror = null
      ws.onclose = null
      try {
        ws.close()
      } catch {
        /* already closing */
      }
    }
    const err = { code: 'WS_ERROR', message: 'WebSocket closed' }
    this.rejectAll(err)
    cancel?.(err)
  }

  private activeDeviceHalt(): StoreError | null {
    if (!this.deviceHalted) return null
    if (this.deviceHalted.generation !== getAuthRecoveryGeneration()) {
      this.deviceHalted = null
      return null
    }
    return this.deviceHalted.err
  }

  /**
   * The ACP transport when persistence must ride its socket: on the hosted
   * client, and on any web build whose selected host is reached through a
   * Connect relay (the relay serves `/v1/relay/{hostId}/ws`, never root `/ws`).
   */
  private async sharedCarrier(): Promise<AcpTransport | null> {
    if (this.hasExplicitCarrier) return null
    const hosted = isHostedWebClient()
    if (hosted && isHostedFleetLobbyActive()) {
      throw { code: 'HOST_OFFLINE', message: 'no host selected' } satisfies StoreError
    }
    if (!hosted && !(await this.selectedHostUsesRelay())) return null
    const transport = getAcpTransport()
    return transport.callHostWs ? transport : null
  }

  private async selectedHostUsesRelay(): Promise<boolean> {
    if (isTauriContext()) return false
    const remote = getActiveRemoteRoute()
    if (remote) return remote.route.kind === 'relay'
    const activeId = getActiveHostId()
    if (isActiveHostOnPage()) return false
    const base = normalizeRouteUrl((await resolveActiveHostBaseUrl()) ?? '')
    if (!base) return false
    if (relayVerdict?.hostId === activeId && relayVerdict.base === base) {
      return relayVerdict.usesRelay
    }
    const host = await savedHostsStore().getHost(activeId)
    const usesRelay =
      host?.routes.some(
        (route) => route.kind === 'relay' && normalizeRouteUrl(route.url) === base
      ) ?? false
    if (getActiveHostId() === activeId) relayVerdict = { hostId: activeId, base, usesRelay }
    return usesRelay
  }

  private async connectSharedCarrier(transport: AcpTransport): Promise<void> {
    await transport.connect()
    const hostId = transport.getAuthenticatedHostId?.() ?? null
    const deviceId = transport.getAuthenticatedDeviceId?.() ?? null
    if (
      !this.authed ||
      hostId !== this._authenticatedHostId ||
      deviceId !== this._authenticatedDeviceId
    ) {
      this._authEpoch += 1
    }
    this._authenticatedHostId = hostId
    this._authenticatedDeviceId = deviceId
    this._authenticatedSignedDevice = deviceId !== null
    this._allowPageToken = false
    this.authed = true
  }

  async connect(): Promise<void> {
    const shared = await this.selectCarrier()
    if (shared) return this.connectSharedCarrier(shared)
  }

  /**
   * Pick the carrier and, for the dedicated socket, open it, both from one
   * route snapshot: a route adopted while the socket URL resolves (a relay,
   * whose endpoint serves no root `/ws`) restarts the choice instead of
   * opening the dedicated socket on the new route.
   */
  private async selectCarrier(): Promise<AcpTransport | null> {
    for (let attempt = 1; ; attempt += 1) {
      const snapshot = carrierRouteSnapshot()
      const shared = await this.sharedCarrier()
      if (shared) return shared
      try {
        await this.connectOwnSocket(snapshot)
        return null
      } catch (err) {
        if (!isRouteChanged(err) || attempt >= MAX_CARRIER_SELECTIONS) throw err
        void logFrontendError({
          level: 'info',
          source: 'web-store-socket.selectCarrier',
          message: 'Host route changed while choosing the store carrier; choosing again'
        })
      }
    }
  }

  private async connectOwnSocket(snapshot?: CarrierRoute): Promise<void> {
    if (this.halted) throw this.halted
    const deviceHalt = this.activeDeviceHalt()
    if (deviceHalt) throw deviceHalt
    if (this.socket?.readyState === WebSocket.OPEN && this.authed) return
    if (this.connecting) return this.connecting
    if (this.hostOffline) {
      const base = this.explicitUrl ? null : await resolveActiveHostBaseUrl()
      if (!(await probeHostHealth(base))) {
        throw { code: 'HOST_OFFLINE', message: 'host is offline' } satisfies StoreError
      }
      this.hostOffline = false
      if (this.socket?.readyState === WebSocket.OPEN && this.authed) return
      if (this.connecting) return this.connecting
    }
    const connectPromise =
      this.explicitUrl || isActiveHostOnPage()
        ? this.open(this.wsUrl)
        : resolveActiveHostWsUrl('/ws', this.wsUrl).then((targetUrl) => {
            if (!targetUrl) {
              throw {
                code: 'HOST_OFFLINE',
                message: 'Selected host has no usable route from this page'
              } satisfies StoreError
            }
            if (snapshot !== undefined && carrierRouteChangedSince(snapshot)) {
              throw {
                code: ROUTE_CHANGED_CODE,
                message: 'The host route changed before the store socket opened'
              } satisfies StoreError
            }
            return this.open(targetUrl)
          })
    this.connecting = connectPromise
    try {
      await connectPromise
    } finally {
      if (this.connecting === connectPromise) this.connecting = null
    }
  }

  async request<T>(type: WsRequestType, payload: unknown): Promise<T> {
    // One carrier decision for dispatch: `connect()` would decide again, and a
    // relay adopted in between would leave this request on an unopened socket.
    const shared = await this.selectCarrier()
    if (shared?.callHostWs) {
      return shared.callHostWs<T>(type, (payload ?? {}) as Record<string, unknown>)
    }
    return new Promise<T>((resolve, reject) => {
      const id = randomUUID()
      const frame: WsRequest = { id, type, payload }
      const timer = setTimeout(() => {
        this.pending.delete(id)
        reject({ code: 'WS_TIMEOUT', message: 'store request timed out' })
      }, 15000)
      this.pending.set(id, {
        resolve: (value) => {
          clearTimeout(timer)
          resolve(value as T)
        },
        reject: (err) => {
          clearTimeout(timer)
          reject(err)
        }
      })
      this.socket?.send(JSON.stringify(frame))
    })
  }

  private open(targetUrl: string): Promise<void> {
    return new Promise((resolve, reject) => {
      let settled = false
      let handshakeTimer: ReturnType<typeof setTimeout> | null = null
      const settleOk = () => {
        if (settled) return
        settled = true
        if (this.cancelOpen === settleErr) this.cancelOpen = null
        if (handshakeTimer) clearTimeout(handshakeTimer)
        resolve()
      }
      const settleErr = (err: StoreError) => {
        if (settled) return
        settled = true
        if (this.cancelOpen === settleErr) this.cancelOpen = null
        if (handshakeTimer) clearTimeout(handshakeTimer)
        reject(err)
      }
      this.cancelOpen = settleErr

      const ws = new this.wsCtor(targetUrl)
      this.socket = ws
      this.authed = false
      this._authenticatedDeviceId = null
      this._authenticatedHostId = null
      this._authenticatedSignedDevice = false
      const allowPageToken = this.explicitUrl || isSamePageOrigin(targetUrl)
      this._allowPageToken = allowPageToken
      this.challengeHostId = null
      const challengeWaiter = new SocketChallengeWaiter()
      const acceptChallenge = (payload: unknown) => {
        if (this.socket !== ws || this.authed || !payload || typeof payload !== 'object') return
        const id = (payload as { hostId?: unknown }).hostId
        if (typeof id === 'string' && id.length > 0) this.challengeHostId = id
        challengeWaiter.accept(payload)
      }

      ws.onopen = () => {
        void this.authenticate(
          ws,
          challengeWaiter,
          () => (this.socket === ws ? this.challengeHostId : null),
          allowPageToken
        ).then(() => {
          this.authed = true
          clearProtocolMismatchLatch()
          this.startKeepAlive()
          settleOk()
        }, settleErr)
      }

      ws.onmessage = (ev) => {
        let parsed: unknown
        try {
          parsed = JSON.parse(String(ev.data))
        } catch {
          return
        }
        if (!parsed || typeof parsed !== 'object') return
        const obj = parsed as Record<string, unknown>

        if (obj.type === 'auth_required') return
        if (obj.type === 'authChallenge') {
          if (!this.authed) acceptChallenge(obj.payload)
          return
        }
        if (obj.type === 'events' && Array.isArray(obj.events)) {
          if (!this.authed) {
            for (const inner of obj.events) {
              if (inner && typeof inner === 'object') {
                const event = inner as Record<string, unknown>
                if (event.type === 'authChallenge') acceptChallenge(event.payload)
              }
            }
          }
          return
        }

        // Reply frame: { id, ok, payload | err }.
        if (typeof obj.id === 'string' && typeof obj.ok === 'boolean') {
          const reply = obj as unknown as {
            id: string
            ok: boolean
            payload?: unknown
            err?: { code: string; message: string }
          }
          const pending = this.pending.get(reply.id)
          if (!pending) return
          this.pending.delete(reply.id)
          if (reply.ok) pending.resolve(reply.payload)
          else pending.reject(reply.err ?? { code: 'WS_ERROR', message: 'store request failed' })
        }
      }

      ws.onerror = () => {
        challengeWaiter.cancel()
        if (this.socket === ws) {
          this.rejectAll({ code: 'WS_ERROR', message: 'WebSocket error' })
        }
        settleErr({ code: 'WS_ERROR', message: 'WebSocket error' })
      }

      ws.onclose = (ev?: { code?: number }) => {
        challengeWaiter.cancel()
        if (this.socket === ws) {
          this.stopKeepAlive()
          this.socket = null
          this.authed = false
          this._authenticatedDeviceId = null
          this._authenticatedHostId = null
          this._authenticatedSignedDevice = false
          this._allowPageToken = false
          this.challengeHostId = null
          if (ev?.code === HOST_GOING_AWAY_CLOSE_CODE) this.hostOffline = true
          this.rejectAll({ code: 'WS_ERROR', message: 'WebSocket closed' })
        }
        settleErr({ code: 'WS_ERROR', message: 'WebSocket closed' })
      }

      // D8-F2: one ~10 s budget for upgrade + `authenticate`. Without it a
      // stalled upgrade or an unanswered authenticate leaves `connecting` set
      // forever and every read/write/`flushPendingWrites` joins the hung
      // promise. On expiry the socket is closed and every pending caller
      // (including the authenticate request) settles with `WS_TIMEOUT`.
      handshakeTimer = setTimeout(() => {
        if (settled) return
        challengeWaiter.cancel()
        const err: StoreError = {
          code: 'WS_TIMEOUT',
          message: 'persistence socket handshake timed out'
        }
        void logFrontendError({
          level: 'warn',
          source: 'WebStoreSocket.handshakeTimeout',
          message: `persistence socket upgrade/authenticate did not complete within ${HANDSHAKE_TIMEOUT_MS}ms`
        })
        ws.onopen = null
        ws.onmessage = null
        ws.onerror = null
        ws.onclose = null
        if (this.socket === ws) {
          this.socket = null
          this.authed = false
        }
        try {
          ws.close()
        } catch {
          /* already closing */
        }
        this.rejectAll(err)
        settleErr(err)
      }, HANDSHAKE_TIMEOUT_MS)
    })
  }

  private authenticate(
    ws: WebSocket,
    challengeWaiter: SocketChallengeWaiter,
    getChallengeHostId: () => string | null,
    allowPageToken = true
  ): Promise<void> {
    return new Promise<void>((resolve, reject) => {
      const sendAuthenticate = (
        payload: Record<string, unknown>,
        signedHostId: string | null,
        signedDeviceId: string | null = null
      ): void => {
        if (this.socket !== ws) {
          reject({ code: 'WS_ERROR', message: 'WebSocket closed' })
          return
        }
        const id = randomUUID()
        const frame: WsRequest = { id, type: 'authenticate', payload }
        this.pending.set(id, {
          resolve: (reply) => {
            if (this.socket !== ws) {
              reject({ code: 'WS_ERROR', message: 'WebSocket closed' })
              return
            }
            const replyDevice = (
              reply as { device?: { id?: unknown; approval?: unknown } } | undefined
            )?.device
            if (signedHostId && replyDevice?.approval === 'pending') {
              flagDeviceWaiting()
              try {
                ws.close()
              } catch {
                /* already closing */
              }
              reject({ code: 'DEVICE_PENDING', message: 'device is waiting for approval' })
              return
            }
            const host = (reply as { host?: { id?: string } } | undefined)?.host
            const resolvedHostId =
              (typeof host?.id === 'string' && host.id ? host.id : null) ?? getChallengeHostId()
            if (!isTauriContext() && !resolvedHostId && getActiveHostId() !== 'local') {
              const err = {
                code: 'HOST_ID_REQUIRED',
                message: 'Authenticated server did not identify the selected remote host'
              }
              this.halted = err
              this.authed = false
              this.stopKeepAlive()
              this.socket?.close()
              this.rejectAll(err)
              reject(err)
              return
            }
            if (!isTauriContext() && !activateAuthenticatedHost(resolvedHostId ?? 'local')) {
              const err = { code: 'closed', message: 'Host changed; reloading client' }
              this.halted = err
              void logFrontendError({
                level: 'warn',
                source: 'WebStoreSocket.handshake',
                message: 'Authenticated host changed; stopping persistence transport before reload'
              })
              this.authed = false
              this.stopKeepAlive()
              this.socket?.close()
              this.rejectAll(err)
              switchHost(resolvedHostId ?? 'local')
              reject(err)
              return
            }
            this._authenticatedHostId = resolvedHostId
            this._authenticatedDeviceId =
              typeof replyDevice?.id === 'string' && replyDevice.id.length > 0
                ? replyDevice.id
                : (signedDeviceId ?? this.deviceId ?? getDeviceId())
            this._authenticatedSignedDevice = signedHostId !== null
            this.authed = true
            this._authEpoch += 1
            this.deviceHalted = null
            void recordDeviceChannelMigration(signedHostId, 'ws')
            resolve()
          },
          reject: (err) => {
            reject(err)
            if (this.socket !== ws) return
            if (isDeviceTrustErrorCode(err.code)) {
              void handleDeviceSessionRefusal(getChallengeHostId(), err.code, 'WebStoreSocket')
              if (err.code !== 'DEVICE_PENDING') {
                this.haltDeviceHandshake(err)
              }
            } else if (
              err.code === WS_ERROR_CODES.PROTOCOL_VERSION_MISMATCH ||
              err.code === WS_ERROR_CODES.INVALID_CLIENT_IDENTITY
            ) {
              this.haltHandshake(err)
            }
          }
        })
        ws.send(JSON.stringify(frame))
      }

      // CAP-1 interim gate: present the resolved web auth token (URL #token=
      // fragment → localStorage), falling back to the legacy 'dev' placeholder that
      // ungated servers accept. A carrier that is its own auth boundary (the
      // desktop Channel) passes `authToken: () => null` and presents none. Never
      // send the page origin's legacy bearer token to another saved host's route.
      const legacyToken = allowPageToken ? this.authToken() : null
      if (!canUseDeviceSession()) {
        sendAuthenticate(buildAuthenticatePayload(legacyToken, this.deviceId), null)
        return
      }
      void (async () => {
        try {
          const hasCredential = await hasStoredDeviceCredential()
          if (this.socket !== ws) {
            reject({ code: 'WS_ERROR', message: 'WebSocket closed' })
            return
          }
          if (hasCredential) {
            const challenge = await challengeWaiter.wait()
            if (this.socket !== ws) {
              reject({ code: 'WS_ERROR', message: 'WebSocket closed' })
              return
            }
            if (!challenge) {
              const err: StoreError = {
                code: 'DEVICE_CHALLENGE_MISSING',
                message: 'Device authentication challenge did not arrive'
              }
              reject(err)
              try {
                ws.close()
              } catch {
                /* already closing */
              }
              return
            }
            const knownHostId = resolveKnownDeviceHostId()
            const hasForHost = knownHostId
              ? true
              : await hasStoredDeviceCredential(challenge.hostId)
            if (this.socket !== ws) {
              reject({ code: 'WS_ERROR', message: 'WebSocket closed' })
              return
            }
            if (hasForHost) {
              const signed = await buildDeviceCredentialPayload(challenge, knownHostId)
              if (this.socket !== ws) {
                reject({ code: 'WS_ERROR', message: 'WebSocket closed' })
                return
              }
              if (!signed) {
                const err: StoreError = {
                  code: 'DEVICE_AUTH_FAILED',
                  message: 'Failed to sign device credential challenge'
                }
                reject(err)
                try {
                  ws.close()
                } catch {
                  /* already closing */
                }
                return
              }
              const signedDeviceId = typeof signed.deviceId === 'string' ? signed.deviceId : null
              sendAuthenticate(signed, challenge.hostId, signedDeviceId)
              return
            }
          }
          sendAuthenticate(buildAuthenticatePayload(legacyToken, this.deviceId), null)
        } catch (err) {
          if (this.socket !== ws) {
            reject({ code: 'WS_ERROR', message: 'WebSocket closed' })
            return
          }
          if (err instanceof Error && err.message === 'HostKeyChanged') {
            const refusal = { code: 'HostKeyChanged', message: 'HostKeyChanged' }
            reject(refusal)
            flagWebAuthUnauthorized('HostKeyChanged')
            this.haltDeviceHandshake(refusal)
            return
          }
          reject({ code: 'WS_ERROR', message: err instanceof Error ? err.message : String(err) })
        }
      })()
    })
  }

  /**
   * A carrier with no transport-level pong (the desktop Channel) has the host
   * close a connection that sends no frame for a while. A `ping` request every
   * `keepAliveMs` keeps the idle connection open, so a later write does not race
   * the host closing it.
   */
  private startKeepAlive(): void {
    this.stopKeepAlive()
    if (this.keepAliveMs <= 0) return
    this.keepAliveTimer = setInterval(() => {
      if (this.authed) void this.request('ping', {}).catch(() => undefined)
    }, this.keepAliveMs)
  }

  private stopKeepAlive(): void {
    if (this.keepAliveTimer) clearInterval(this.keepAliveTimer)
    this.keepAliveTimer = null
  }

  private haltDeviceHandshake(err: StoreError): void {
    this.stopKeepAlive()
    this.deviceHalted = { err, generation: getAuthRecoveryGeneration() }
    try {
      this.socket?.close()
    } catch {
      /* already closing */
    }
    if (err.code !== 'REMOTE_POLICY_OFF') {
      void logFrontendError({
        level: 'error',
        source: 'WebStoreSocket.handshake',
        message: `authenticate refused (${err.code}); persistence requests paused until recovery`
      })
    }
  }

  private haltHandshake(err: StoreError): void {
    this.stopKeepAlive()
    this.halted = err
    try {
      this.socket?.close()
    } catch {
      /* already closing */
    }
    if (err.code === WS_ERROR_CODES.PROTOCOL_VERSION_MISMATCH) {
      handleProtocolVersionMismatch('WebStoreSocket')
    } else {
      void logFrontendError({
        level: 'error',
        source: 'WebStoreSocket.handshake',
        message: `authenticate refused (${err.code}); persistence requests are stopped`
      })
    }
  }

  private rejectAll(err: StoreError): void {
    for (const [, p] of this.pending) p.reject(err)
    this.pending.clear()
  }
}
