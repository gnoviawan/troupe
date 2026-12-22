/**
 * Shared fetch helpers for the web/remote (`web-*-api.ts`) IPC adapters.
 *
 * In web/remote mode the browser is served by `termul-server` itself, so the
 * same-origin HTTP routes mirror the desktop Tauri commands. Every helper
 * maps transport/parse failures to `IpcResult { success: false, code:
 * 'NETWORK_ERROR' }` so the renderer never sees a thrown exception from the
 * network layer. A non-2xx response carrying a valid `IpcBody` failure (e.g.
 * the web auth gate's 401 UNAUTHORIZED) keeps the server-provided
 * code/message.
 *
 * Ledgered mutations (AD-5/AD-6) are the one choke point here: {@link postJson}
 * sends the routes of {@link LEDGERED_ROUTES} through the command engine
 * (journal, `X-Command-Id`, same-id resend on an uncertain outcome, new id after
 * a definite rejection), so no caller can forget the id the host now requires.
 *
 * Wire verdicts map to the engine codes it classifies:
 *
 * | `IpcResult.code` / terminal reply                 | engine code           | class     |
 * |---------------------------------------------------|-----------------------|-----------|
 * | `NETWORK_ERROR` (lost reply, timeout, bad body)   | `closed`              | uncertain |
 * | `OUTCOME_UNKNOWN`                                 | `outcome_unknown`     | uncertain |
 * | `COMMAND_IN_PROGRESS` (`receipt: "in_progress"`)  | `command_in_progress` | uncertain |
 * | `COMMAND_CONFLICT` / `INVALID_COMMAND_ID`         | same, snake_case      | definite  |
 * | `PRECONDITION_FAILED`                             | `precondition_failed` | definite  |
 * | anything else                                     | the original code     | definite  |
 *
 * Never logs bodies or credentials (the engine logs kinds/ids only).
 */

import {
  COMMAND_ID_HEADER,
  COMMAND_RESULT_CODES,
  IN_PROGRESS_RECEIPT,
  type IpcResult,
  PRECONDITION_FAILED_CODE
} from '@shared/types/ipc.types'
import { WS_ERROR_CODES } from '@shared/types/web-protocol.types'
import { AcpTransportError, COMMAND_IN_PROGRESS_CODE } from '../acp-transport/types'
import { getActiveHostBaseUrl } from '../active-host-base'
import {
  type ActiveRemoteRouteState,
  clearActiveRemoteDeviceSession,
  getActiveRelayPlaintextHttp,
  getActiveRemoteAuthHeaders,
  getActiveRemoteHttpBase,
  getActiveRemoteRoute,
  getRemoteRouteConnectHeaders,
  isActiveRemoteRoute,
  noteRelayProbeUnreachable,
  type RelayPlaintextHttp,
  relayProbeBackingOff,
  relayProbeFailure,
  setActiveRelayPlaintextHttp,
  setActiveRemoteDeviceSession
} from '../active-remote-route'
import { runCommand } from '../command-engine'
import {
  awaitWithAbort,
  deviceFetch,
  handleDeviceSessionRefusal,
  isDeviceTrustErrorCode,
  SESSION_EXCHANGE_TIMEOUT_MS,
  waitForDeviceHandshake
} from '../device-session'
import { pageLoadType } from '../page-load'
import { isTauriContext } from '../tauri-runtime'
import { flagRemotePolicyOff, getWebAuthGateState } from '../web-auth-gate'
import { authHeader } from '../web-auth-token'
import { invokeOverSocket } from './http-bridge'

/**
 * Base URL for the web server. In web/remote mode returns the active saved
 * host's winning route (including Troupe Connect relay endpoint bases) when
 * switched away from the page origin, else `window.location.origin`. Returns
 * the empty string under Tauri (desktop build) so a misconfigured call fails
 * fast rather than hitting a phantom origin.
 */
export function serverBase(): string {
  if (isTauriContext()) return ''
  const remoteBase = getActiveRemoteHttpBase() ?? getActiveHostBaseUrl()
  if (remoteBase) return remoteBase
  if (typeof window === 'undefined' || !window.location) return ''
  return window.location.origin
}

/**
 * How long ago the host behind `serverBase()` served this page, which then has that host's
 * version. Null for a page from elsewhere: another saved host's, or Connect's web app, which
 * reaches a host by a relay path of its own origin. Also null after Back or in a restored tab:
 * the browser then shows its stored copy, which can be from before an update.
 */
export function servedPageAgeMs(): number | null {
  const base = serverBase()
  if (!base || base !== globalThis.location?.origin) return null
  if (pageLoadType() === 'back_forward') return null
  // Not `performance.now()`, which can stop while the computer sleeps.
  return Math.max(0, Date.now() - performance.timeOrigin)
}

/**
 * A typed device-trust refusal (`DEVICE_REVOKED`, `REMOTE_POLICY_OFF`, ...)
 * from a remote host: drop that host's credential so revoked trust is not kept
 * locally. Only while `remote` is still the active route does it also drop the
 * cached session and move the page's auth gate, as `deviceFetch` does; a late
 * refusal from a host switched away from leaves the new host's state alone.
 */
async function noteDeviceTrustRefusal(
  remote: ActiveRemoteRouteState,
  res: Response,
  source: string
): Promise<boolean> {
  if (res.status !== 401 && res.status !== 403) return false
  const body = (await res
    .clone()
    .json()
    .catch(() => null)) as { code?: unknown } | null
  const code = typeof body?.code === 'string' ? body.code : null
  if (!isDeviceTrustErrorCode(code)) return false
  const active = isActiveRemoteRoute(remote)
  if (active) clearActiveRemoteDeviceSession()
  await handleDeviceSessionRefusal(remote.hostId, code, source, { pageScoped: active })
  return true
}

/** The in-flight exchange and the route it mints for; only that route joins it. */
let inFlightDeviceSession: {
  route: ActiveRemoteRouteState
  promise: Promise<DeviceSessionMintOutcome>
} | null = null

type DeviceSessionMintOutcome = 'minted' | 'failed' | 'timed-out'

/**
 * Mint a memory-only device session for the active remote route (a Troupe
 * Connect relay endpoint or a raced direct route to a saved host). The page
 * origin and same-origin saved hosts use `deviceFetch` from `device-session`
 * instead; this path exists because relayed requests also carry the Connect
 * edge header and target the relay endpoint base, not the page origin.
 */
async function mintActiveRemoteDeviceSession(
  signal?: AbortSignal | null,
  route: ActiveRemoteRouteState | null = getActiveRemoteRoute()
): Promise<boolean> {
  return (await mintActiveRemoteDeviceSessionOutcome(signal, route)) === 'minted'
}

async function mintActiveRemoteDeviceSessionOutcome(
  signal?: AbortSignal | null,
  route: ActiveRemoteRouteState | null = getActiveRemoteRoute()
): Promise<DeviceSessionMintOutcome> {
  const remote = route
  if (!remote || !isActiveRemoteRoute(remote)) return 'failed'
  const joined = inFlightDeviceSession
  if (
    joined &&
    joined.route.hostId === remote.hostId &&
    joined.route.endpointBase === remote.endpointBase
  ) {
    return awaitWithAbort(joined.promise, signal)
  }
  const targetHostId = remote.hostId
  const endpointBase = remote.endpointBase
  if (!targetHostId || !endpointBase) return 'failed'

  const controller = new AbortController()
  let deadline: ReturnType<typeof setTimeout> | undefined
  const timedOut = new Promise<DeviceSessionMintOutcome>((resolve) => {
    deadline = setTimeout(() => {
      controller.abort(new Error('Remote device session exchange timed out'))
      resolve('timed-out')
    }, SESSION_EXCHANGE_TIMEOUT_MS)
  })
  const exchange = (async (): Promise<boolean> => {
    try {
      const [{ loadDeviceCredential }, { signDeviceChallenge }] = await Promise.all([
        import('../device-credential-store'),
        import('../device-credential')
      ])
      const record = await loadDeviceCredential(targetHostId)
      if (!record?.credential || !record.deviceId) return false
      const hostPublicSpki = remote.hostPublicSpki ?? record.hostPublicSpki ?? ''
      // Headers for this exchange's route, never a route adopted meanwhile.
      const relayHeaders = getRemoteRouteConnectHeaders(remote)
      const challengeRes = await fetch(`${endpointBase}/api/auth/session/challenge`, {
        method: 'POST',
        headers: relayHeaders,
        signal: controller.signal
      })
      if (!challengeRes.ok) {
        await noteDeviceTrustRefusal(remote, challengeRes, 'remote-device-session')
        return false
      }
      const challengeBody = (await challengeRes.json()) as {
        hostId?: string
        nonce?: string
        expiresAt?: number
      }
      if (!challengeBody.nonce || typeof challengeBody.expiresAt !== 'number') return false
      const signature = await signDeviceChallenge(
        record,
        {
          version: 2,
          hostId: challengeBody.hostId ?? targetHostId,
          publicSpki: hostPublicSpki,
          carrier: 'http',
          nonce: challengeBody.nonce,
          expiresAt: challengeBody.expiresAt
        },
        record.credential
      )
      const sessionRes = await fetch(`${endpointBase}/api/auth/session`, {
        method: 'POST',
        headers: { 'content-type': 'application/json', ...relayHeaders },
        body: JSON.stringify({
          deviceId: record.deviceId,
          credential: record.credential,
          publicSpki: record.publicSpki,
          signature,
          nonce: challengeBody.nonce
        }),
        signal: controller.signal
      })
      if (!sessionRes.ok) {
        await noteDeviceTrustRefusal(remote, sessionRes, 'remote-device-session')
        return false
      }
      const sessionBody = (await sessionRes.json()) as {
        session?: string
        expiresAt?: number
      }
      if (!sessionBody.session || typeof sessionBody.expiresAt !== 'number') return false
      if (controller.signal.aborted) return false
      // A route switch during the exchange discards the result.
      if (!isActiveRemoteRoute(remote)) return false
      setActiveRemoteDeviceSession(targetHostId, sessionBody.session, sessionBody.expiresAt)
      return true
    } catch {
      return false
    }
  })()
  const shared: Promise<DeviceSessionMintOutcome> = Promise.race([
    exchange.then((minted): DeviceSessionMintOutcome => (minted ? 'minted' : 'failed')),
    timedOut
  ]).finally(() => {
    clearTimeout(deadline)
    if (inFlightDeviceSession?.promise === shared) inFlightDeviceSession = null
  })
  inFlightDeviceSession = { route: remote, promise: shared }
  return awaitWithAbort(shared, signal)
}

/**
 * Resolve HTTP auth headers for `serverBase()`. Never forwards the page
 * origin's `termul.webAuthToken` to an alternate host.
 */
export function currentHttpAuthHeaders(): Record<string, string> | undefined {
  if (getActiveRemoteHttpBase()) {
    const headers = getActiveRemoteAuthHeaders()
    return Object.keys(headers).length > 0 ? headers : undefined
  }
  return authHeader()
}

/**
 * Like {@link currentHttpAuthHeaders}, but mints a remote device session first
 * when `ensureDeviceSession` is set and the active remote route has none yet.
 */
export async function resolveRemoteOrLocalAuthHeaders(
  ensureDeviceSession = false
): Promise<Record<string, string> | undefined> {
  if (getActiveRemoteHttpBase()) {
    let headers = getActiveRemoteAuthHeaders()
    if (ensureDeviceSession && !headers.Authorization) {
      await mintActiveRemoteDeviceSession()
      headers = getActiveRemoteAuthHeaders()
    }
    return Object.keys(headers).length > 0 ? headers : undefined
  }
  return authHeader()
}

/** Code the Connect edge answers for plaintext relay HTTP to an E2EE-only host. */
export const E2EE_ONLY_CODE = 'E2EE_ONLY'

let inFlightRelayProbe: { endpointBase: string; promise: Promise<void> } | null = null

/**
 * Ask the relay once, with a bodyless `GET /health`, whether it forwards
 * plaintext HTTP. Only evidence of admission (a 2xx, which the edge returns
 * only after forwarding to the host) records `allowed`, and only a 403
 * `E2EE_ONLY` records `refused`. Everything else (a 401 for an expired Connect
 * session, another 403, a 5xx, an unreadable body, a network error, a
 * timeout) leaves it `unknown` and backs off for that relay until a new
 * Connect session or route; after a 401 requests answer `UNAUTHORIZED`.
 */
async function probeRelayPlaintextHttp(remote: ActiveRemoteRouteState): Promise<void> {
  const endpointBase = remote.endpointBase
  const controller = new AbortController()
  const deadline = setTimeout(() => controller.abort(), SESSION_EXCHANGE_TIMEOUT_MS)
  try {
    const res = await fetch(`${endpointBase}/health`, {
      method: 'GET',
      headers: getRemoteRouteConnectHeaders(remote),
      signal: controller.signal
    })
    if (res.ok) {
      setActiveRelayPlaintextHttp(endpointBase, 'allowed')
      return
    }
    if (res.status === 403) {
      const body = (await res.json().catch(() => null)) as { code?: unknown } | null
      if (body?.code === E2EE_ONLY_CODE) {
        setActiveRelayPlaintextHttp(endpointBase, 'refused')
        return
      }
    }
    noteRelayProbeUnreachable(
      endpointBase,
      Date.now(),
      res.status === 401 ? 'unauthorized' : 'unreachable'
    )
  } catch {
    // Unknown verdict: workspace requests stay local until a probe succeeds.
    noteRelayProbeUnreachable(endpointBase)
  } finally {
    clearTimeout(deadline)
  }
}

/**
 * Whether `remote` admits plaintext workspace requests (paths, file bodies).
 * Non-relay routes are always `allowed`. On a relay, `refused` means an
 * E2EE-only host and `unknown` means no evidence of admission yet; neither
 * sends the body. An `allowed` verdict expires
 * (`RELAY_PLAINTEXT_ALLOWED_TTL_MS`) and an `E2EE_ONLY` refusal of a real
 * request flips it, so turning E2EE-only on is honored without a route change.
 * A `refused` verdict expires too (`RELAY_PLAINTEXT_REFUSED_TTL_MS`), so
 * turning it off is honored as well.
 */
async function relayPlaintextAdmission(
  remote: ActiveRemoteRouteState,
  signal?: AbortSignal | null
): Promise<RelayPlaintextHttp> {
  if (remote.route.kind !== 'relay') return 'allowed'
  const known = getActiveRelayPlaintextHttp()
  if (known !== 'unknown') return known
  const endpointBase = remote.endpointBase
  if (inFlightRelayProbe?.endpointBase !== endpointBase) {
    if (relayProbeBackingOff(endpointBase)) return 'unknown'
    const promise: Promise<void> = probeRelayPlaintextHttp(remote).finally(() => {
      if (inFlightRelayProbe?.promise === promise) inFlightRelayProbe = null
    })
    inFlightRelayProbe = { endpointBase, promise }
  }
  await awaitWithAbort(inFlightRelayProbe.promise, signal)
  return getActiveRelayPlaintextHttp()
}

/** Code for a relay request held back because plaintext admission is not yet known. */
export const RELAY_ADMISSION_UNKNOWN_CODE = 'RELAY_ADMISSION_UNKNOWN'

function relayAdmissionUnknownResponse(): Response {
  return new Response(
    JSON.stringify({
      success: false,
      code: RELAY_ADMISSION_UNKNOWN_CODE,
      error:
        'Could not confirm that the Troupe Connect relay accepts this request yet; try again in a moment'
    }),
    { status: 503, headers: { 'content-type': 'application/json' } }
  )
}

function relayUnauthorizedResponse(): Response {
  return new Response(
    JSON.stringify({
      success: false,
      code: 'UNAUTHORIZED',
      error: 'Sign in to Troupe Connect again to reach this computer through the relay'
    }),
    { status: 401, headers: { 'content-type': 'application/json' } }
  )
}

function e2eeOnlyResponse(): Response {
  return new Response(
    JSON.stringify({
      success: false,
      code: E2EE_ONLY_CODE,
      error:
        'This computer only accepts end-to-end encrypted connections, so file and git actions are unavailable through the Troupe Connect relay'
    }),
    { status: 403, headers: { 'content-type': 'application/json' } }
  )
}

/** Code for a request stopped before dispatch because the active route changed. */
export const ROUTE_CHANGED_CODE = 'ROUTE_CHANGED'

function routeChangedResponse(): Response {
  return new Response(
    JSON.stringify({
      success: false,
      code: ROUTE_CHANGED_CODE,
      error: 'The connection to this computer changed before the request was sent; try again'
    }),
    { status: 503, headers: { 'content-type': 'application/json' } }
  )
}

/** Thrown by {@link fetchServerWithAuth} when `requireSecureTransport` refuses the base. */
export class InsecureTransportError extends Error {
  constructor() {
    super('Refusing to send a secret over plaintext HTTP to a non-loopback host')
    this.name = 'InsecureTransportError'
  }
}

/** HTTPS, or plain HTTP to this machine's loopback address. */
export function isSecureOrLoopbackUrl(raw: string): boolean {
  try {
    const url = new URL(raw, typeof window === 'undefined' ? undefined : window.location.origin)
    return (
      url.protocol === 'https:' ||
      url.hostname === 'localhost' ||
      url.hostname === '127.0.0.1' ||
      url.hostname === '[::1]'
    )
  } catch {
    return false
  }
}

/**
 * Learn E2EE-only from a real request the edge refused, so later ones stay
 * off plaintext. `true` when `res` is that refusal (the host never saw it).
 */
async function noteE2eeOnlyRefusal(
  remote: ActiveRemoteRouteState,
  res: Response
): Promise<boolean> {
  if (res.status !== 403 || remote.route.kind !== 'relay') return false
  const body = (await res
    .clone()
    .json()
    .catch(() => null)) as { code?: unknown } | null
  if (body?.code !== E2EE_ONLY_CODE) return false
  setActiveRelayPlaintextHttp(remote.endpointBase, 'refused')
  return true
}

/**
 * Send a relay request through the encrypted `/ws` socket (`http.invoke`)
 * instead of plaintext HTTP. `null` when this connection cannot carry it.
 */
async function invokeOverRelaySocket(
  remote: ActiveRemoteRouteState,
  path: string,
  buildInit: (headers: Record<string, string> | undefined) => RequestInit,
  signal?: AbortSignal | null
): Promise<Response | null> {
  const res = await invokeOverSocket(path, buildInit(undefined), signal, e2eeOnlyResponse)
  if (res) {
    await noteDeviceTrustRefusal(
      remote,
      res,
      path === '/log/frontend-error' ? 'frontend-log' : 'remote-http-socket'
    )
  }
  return res
}

/**
 * Fetch `path` on `serverBase()`. An active remote route (Connect relay or a
 * raced direct route) uses its own device session plus the Connect edge
 * header and refreshes once on 401; every other target goes through
 * `deviceFetch`, which prefers the page host's device session and falls back
 * to the legacy shared token.
 *
 * The base, the relay verdict and the auth headers all come from one route
 * snapshot: when another route is adopted before the request or its 401 retry
 * goes out, nothing is sent and the reply is a retryable `ROUTE_CHANGED`.
 * `requireSecureTransport` checks that same base, right before dispatch.
 */
export async function fetchServerWithAuth(
  path: string,
  buildInit: (headers: Record<string, string> | undefined) => RequestInit,
  signal?: AbortSignal | null,
  opts?: {
    requireSecureTransport?: boolean
    refreshAuthOn401?: boolean
  }
): Promise<Response> {
  const remote = getActiveRemoteRoute()
  const base = serverBase()
  if (opts?.requireSecureTransport && !isSecureOrLoopbackUrl(`${base}${path}`)) {
    throw new InsecureTransportError()
  }
  if (!remote) {
    return deviceFetch(`${base}${path}`, buildInit, signal, {
      refreshOn401: opts?.refreshAuthOn401,
      trustRefusalSource: path === '/log/frontend-error' ? 'frontend-log' : undefined
    })
  }
  const admission = await relayPlaintextAdmission(remote, signal)
  if (admission !== 'allowed') {
    // Plaintext is refused (E2EE-only) or not confirmed: workspace requests
    // ride the end-to-end encrypted socket instead, never plaintext HTTP.
    if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
    const viaSocket = await invokeOverRelaySocket(remote, path, buildInit, signal)
    if (viaSocket) return viaSocket
    if (admission === 'refused') return e2eeOnlyResponse()
    return relayProbeFailure(remote.endpointBase) === 'unauthorized'
      ? relayUnauthorizedResponse()
      : relayAdmissionUnknownResponse()
  }
  if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
  // A pre-send exchange that hit its deadline is not retried on 401: that would
  // hold the request for a second full deadline. Any other failure (no
  // credential yet, a transient relay error) is retried, since enrollment or
  // the relay may have recovered by the time the 401 comes back.
  let preSendMintTimedOut = false
  if (!getActiveRemoteAuthHeaders().Authorization) {
    // Session first: a `/ws` handshake in flight may be enrolling this device,
    // and a request sent before it lands is refused as `credential=none`.
    await waitForDeviceHandshake(signal)
    if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
    if (!getActiveRemoteAuthHeaders().Authorization) {
      preSendMintTimedOut =
        (await mintActiveRemoteDeviceSessionOutcome(signal, remote)) === 'timed-out'
      if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
    }
  }
  let res = await fetch(`${base}${path}`, buildInit(currentHttpAuthHeaders()))
  if (await noteE2eeOnlyRefusal(remote, res)) {
    // E2EE-only was turned on since the last check; the edge refused this
    // request before the host saw it, so it is safe to send once over the socket.
    if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
    return (await invokeOverRelaySocket(remote, path, buildInit, signal)) ?? res
  }
  if (
    await noteDeviceTrustRefusal(
      remote,
      res,
      path === '/log/frontend-error' ? 'frontend-log' : 'remote-http'
    )
  ) {
    return res
  }
  if (res.status === 401 && opts?.refreshAuthOn401 !== false && !preSendMintTimedOut) {
    if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
    clearActiveRemoteDeviceSession()
    await waitForDeviceHandshake(signal)
    if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
    if (await mintActiveRemoteDeviceSession(signal, remote)) {
      if (!isActiveRemoteRoute(remote)) return routeChangedResponse()
      res = await fetch(`${base}${path}`, buildInit(currentHttpAuthHeaders()))
      await noteDeviceTrustRefusal(
        remote,
        res,
        path === '/log/frontend-error' ? 'frontend-log' : 'remote-http'
      )
    }
  }
  return res
}

/** Shape of the HTTP response body mirroring `IpcResult<T>`. */
export type IpcBody<T> =
  | { success: true; data: T }
  /** A resend while the first run of the `X-Command-Id` is still going (no `data`). */
  | { success: true; receipt: typeof IN_PROGRESS_RECEIPT; data?: undefined }
  | { success: false; error: string; code: string }

/**
 * Map a parsed `IpcBody` (or an NDJSON `result` frame) to an `IpcResult`.
 * `null` when it is not a recognizable body. The in-progress receipt becomes
 * the `COMMAND_IN_PROGRESS` failure: the command is neither accepted nor
 * rejected yet.
 */
export function bodyToResult<T>(body: unknown): IpcResult<T> | null {
  if (typeof body !== 'object' || body === null || !('success' in body)) return null
  if (body.success === false) {
    return 'error' in body &&
      typeof body.error === 'string' &&
      'code' in body &&
      typeof body.code === 'string'
      ? { success: false, error: body.error, code: body.code }
      : null
  }
  if (body.success !== true) return null
  if ('receipt' in body && body.receipt === IN_PROGRESS_RECEIPT) {
    return {
      success: false,
      error: 'The first run of this command is still going',
      code: COMMAND_RESULT_CODES.COMMAND_IN_PROGRESS
    }
  }
  // A unit reply (and a receipt-only replay) carries no `data`.
  const data: unknown = 'data' in body ? body.data : undefined
  return { success: true, data: data as T }
}

/** Map any transport/parse failure to a uniform `IpcResult` failure. */
export function networkError(detail: string): IpcResult<never> {
  return { success: false, error: detail, code: 'NETWORK_ERROR' }
}

/**
 * Parse the `IpcBody<T>` JSON body into `IpcResult<T>`. A non-2xx response can
 * still carry a structured failure body — the web auth gate answers 401 with
 * `{ success: false, code: 'UNAUTHORIZED' }` — so the body is parsed FIRST and
 * a valid server-provided code/message is preserved on any status;
 * NETWORK_ERROR remains the fallback for absent/invalid bodies (and for any
 * transport throw).
 */
export async function parseBody<T>(
  res: Response,
  opts?: { suppressPolicyFlag?: boolean }
): Promise<IpcResult<T>> {
  let body: unknown
  try {
    body = await res.json()
  } catch (err) {
    if (!res.ok) return networkError(`HTTP ${res.status} ${res.statusText}`)
    return networkError(err instanceof Error ? err.message : 'invalid JSON')
  }
  const result = bodyToResult<T>(body)
  // A failure body keeps its server-provided code/message on any status.
  if (result && !result.success) {
    if (result.code === 'REMOTE_POLICY_OFF' && !opts?.suppressPolicyFlag) {
      flagRemotePolicyOff('http')
    }
    return result
  }
  if (!res.ok) {
    return networkError(`HTTP ${res.status} ${res.statusText}`)
  }
  return result ?? networkError('invalid response body')
}

/** GET and return the typed `IpcResult` body (or NETWORK_ERROR). */
export async function getJson<T>(path: string, signal?: AbortSignal): Promise<IpcResult<T>> {
  try {
    const res = await fetchServerWithAuth(
      path,
      (headers) => ({
        method: 'GET',
        headers,
        signal
      }),
      signal
    )
    return await parseBody<T>(res)
  } catch (err) {
    return networkError(err instanceof Error ? err.message : String(err))
  }
}

/** POST once (no engine). A ledgered route sends `commandId` as `X-Command-Id`. */
export async function postJsonOnce<T>(
  path: string,
  body: unknown,
  signal?: AbortSignal,
  commandId?: string
): Promise<IpcResult<T>> {
  const isFrontendLog = path === '/log/frontend-error'
  if (isFrontendLog && getWebAuthGateState().status === 'policy-off') {
    return {
      success: false,
      error: 'Turned off by your administrator',
      code: 'REMOTE_POLICY_OFF'
    }
  }
  try {
    const res = await fetchServerWithAuth(
      path,
      (headers) => ({
        method: 'POST',
        headers: {
          'content-type': 'application/json',
          ...headers,
          ...(commandId ? { [COMMAND_ID_HEADER]: commandId } : {})
        },
        body: JSON.stringify(body),
        signal
      }),
      signal,
      isFrontendLog ? { refreshAuthOn401: false } : undefined
    )
    return await parseBody<T>(res, { suppressPolicyFlag: isFrontendLog })
  } catch (err) {
    return networkError(err instanceof Error ? err.message : String(err))
  }
}

/** PUT JSON and return the typed `IpcResult` body (or NETWORK_ERROR). */
export async function putJson<T>(path: string, body: unknown): Promise<IpcResult<T>> {
  try {
    const res = await fetchServerWithAuth(path, (headers) => ({
      method: 'PUT',
      headers: { 'content-type': 'application/json', ...headers },
      body: JSON.stringify(body)
    }))
    return await parseBody<T>(res)
  } catch (err) {
    return networkError(err instanceof Error ? err.message : String(err))
  }
}

/** DELETE and return the typed `IpcResult` body (or NETWORK_ERROR). */
export async function deleteJson<T>(path: string): Promise<IpcResult<T>> {
  try {
    const res = await fetchServerWithAuth(path, (headers) => ({
      method: 'DELETE',
      headers
    }))
    return await parseBody<T>(res)
  } catch (err) {
    return networkError(err instanceof Error ? err.message : String(err))
  }
}

// --- Ledgered commands -------------------------------------------------------

type IpcFailure = Extract<IpcResult<unknown>, { success: false }>

/** carrier code → engine code. */
const TO_ENGINE_CODE: Readonly<Record<string, string>> = {
  NETWORK_ERROR: 'closed',
  [COMMAND_RESULT_CODES.OUTCOME_UNKNOWN]: WS_ERROR_CODES.OUTCOME_UNKNOWN,
  [COMMAND_RESULT_CODES.COMMAND_IN_PROGRESS]: COMMAND_IN_PROGRESS_CODE,
  [COMMAND_RESULT_CODES.COMMAND_CONFLICT]: WS_ERROR_CODES.COMMAND_CONFLICT,
  [COMMAND_RESULT_CODES.INVALID_COMMAND_ID]: WS_ERROR_CODES.INVALID_COMMAND_ID,
  [COMMAND_RESULT_CODES.PRECONDITION_FAILED]: PRECONDITION_FAILED_CODE
}

/** engine code → carrier code, for the codes a verdict error can carry. */
const TO_CARRIER_CODE: Readonly<Record<string, string>> = {
  closed: 'NETWORK_ERROR',
  timeout: 'NETWORK_ERROR',
  [WS_ERROR_CODES.OUTCOME_UNKNOWN]: COMMAND_RESULT_CODES.OUTCOME_UNKNOWN,
  [COMMAND_IN_PROGRESS_CODE]: COMMAND_RESULT_CODES.COMMAND_IN_PROGRESS,
  [WS_ERROR_CODES.COMMAND_CONFLICT]: COMMAND_RESULT_CODES.COMMAND_CONFLICT,
  [WS_ERROR_CODES.INVALID_COMMAND_ID]: COMMAND_RESULT_CODES.INVALID_COMMAND_ID,
  [PRECONDITION_FAILED_CODE]: COMMAND_RESULT_CODES.PRECONDITION_FAILED
}

/** A failed `IpcResult` carried through the engine as a typed error. */
class IpcFailureError extends AcpTransportError {
  readonly failure: IpcFailure

  constructor(failure: IpcFailure) {
    super(TO_ENGINE_CODE[failure.code] ?? failure.code, failure.error)
    this.failure = failure
  }
}

/** The `IpcResult` failure a verdict error stands for. */
function failureOf(error: AcpTransportError): IpcFailure {
  if (error instanceof IpcFailureError) return error.failure
  return {
    success: false,
    error: error.message,
    code: TO_CARRIER_CODE[error.code] ?? error.code
  }
}

/** Whether `code` is one of the ledger verdict / precondition codes. */
export function isCommandResultCode(code: string): boolean {
  return code in TO_ENGINE_CODE && code !== 'NETWORK_ERROR'
}

/**
 * The error a throwing facade raises for a failed `IpcResult`: a typed
 * {@link AcpTransportError} for the ledger verdicts (`outcome_unknown`,
 * `command_conflict`, `invalid_command_id`, `precondition_failed`), a plain
 * `Error` carrying the host message for everything else.
 */
export function ipcFailureError(failure: { error: string; code: string }): Error {
  if (isCommandResultCode(failure.code)) {
    return new AcpTransportError(TO_ENGINE_CODE[failure.code], failure.error)
  }
  return new Error(failure.error)
}

export interface DomainCommandOptions {
  /** The command kind (the host's class-table name, e.g. `fs_write`). */
  kind: string
  /**
   * What the command acts on (identifiers only, never content): a retry of the
   * same intent finds its unresolved id by `kind` + `entityKey`.
   */
  entityKey: string
  /**
   * Never reuse an unresolved id from an earlier call. For commands whose
   * request carries content the key cannot name (file body, commit message,
   * hunk patch): a later call may be a different request.
   */
  fresh?: boolean
}

/**
 * Run a ledgered command whose carrier answers an `IpcResult` (HTTP routes,
 * terminal carriers, Tauri commands returning `IpcResult`). `send` receives the
 * `commandId` and resolves an `IpcResult`; it may also reject with an
 * {@link AcpTransportError} verdict (a Tauri error-prefix verdict), which is
 * converted back to the matching failure. Other rejections propagate.
 *
 * A lost reply (`NETWORK_ERROR`), `OUTCOME_UNKNOWN` or an in-progress receipt
 * is never a rejection: the id is resent (bounded ladder) and otherwise stays
 * unresolved in the journal; the failure then reaches the caller unchanged.
 */
export async function runIpcCommand<T>(
  options: DomainCommandOptions & {
    send: (commandId: string) => Promise<IpcResult<T>>
    /**
     * Called when the command was accepted: `resent` is true when the host may
     * have answered from its ledger or entity lookup (the id had been sent
     * before — an in-call resend, or an unresolved id from an earlier call).
     */
    onRun?: (run: { resent: boolean }) => void
    /**
     * The caller needs the reply data. When the host only knows the command ran
     * (its reply was too large to keep), report a failure instead of a success
     * with no data.
     */
    needsReply?: boolean
    /** Test seam: resend delays. */
    delaysMs?: readonly number[]
  }
): Promise<IpcResult<T>> {
  try {
    const run = await runCommand<IpcResult<T>>({
      kind: options.kind,
      entityKey: options.entityKey,
      ...(options.fresh ? { fresh: true } : {}),
      ...(options.delaysMs ? { delaysMs: options.delaysMs } : {}),
      send: async (call) => {
        const result = await options.send(call.commandId as string)
        if (result.success) return result
        throw new IpcFailureError(result)
      },
      // The command ran; its reply is not retained.
      ...(options.needsReply
        ? {}
        : { acceptedWithoutResult: () => ({ success: true as const, data: undefined as T }) })
    })
    options.onRun?.({ resent: run.resent })
    return run.result
  } catch (error) {
    if (error instanceof AcpTransportError) return failureOf(error)
    throw error
  }
}

/** The identity of a ledgered route's command (see {@link DomainCommandOptions}). */
interface LedgeredRoute extends Omit<DomainCommandOptions, 'entityKey'> {
  /** What the command acts on, from its request body (identifiers only). */
  entityKey: (body: object) => string
}

const part = (body: object, key: string): string => {
  const value: unknown = Reflect.get(body, key)
  return typeof value === 'string' || typeof value === 'number' ? String(value) : ''
}
/**
 * The key an intent is retried under: its identifying fields as one JSON array,
 * so two different field sets can never collapse into one key (a path can
 * contain any separator character).
 */
export const entityKeyOf = (
  ...fields: ReadonlyArray<string | number | boolean | null | undefined>
) => JSON.stringify(fields.map((field) => field ?? ''))

const pair = (a: string, b: string) => (body: object) => entityKeyOf(part(body, a), part(body, b))

/**
 * The HTTP routes the host ledgers (`X-Command-Id` required), by path. Mirrors
 * `DOMAIN_COMMAND_CLASSES` in `web/command_ledger/http.rs`; `fresh` marks the
 * routes whose body carries content the key cannot name. The ndjson worktree
 * create stream is sent by `web-server-api.ts` through {@link runIpcCommand}.
 */
const LEDGERED_ROUTES: Readonly<Record<string, LedgeredRoute>> = {
  '/fs/write': { kind: 'fs_write', fresh: true, entityKey: (b) => part(b, 'path') },
  '/fs/rename': { kind: 'fs_rename', entityKey: pair('from', 'to') },
  '/fs/copy': { kind: 'fs_copy', entityKey: pair('from', 'to') },
  '/git/stage-hunk': { kind: 'git_stage_hunk', fresh: true, entityKey: pair('cwd', 'path') },
  '/git/unstage-hunk': { kind: 'git_unstage_hunk', fresh: true, entityKey: pair('cwd', 'path') },
  '/git/discard': { kind: 'git_discard', entityKey: pair('cwd', 'path') },
  '/git/commit': { kind: 'git_commit', fresh: true, entityKey: (b) => part(b, 'cwd') },
  '/git/create-branch': {
    kind: 'git_create_branch',
    entityKey: (b) => entityKeyOf(part(b, 'cwd'), part(b, 'branch'), part(b, 'startRef'))
  },
  '/git/stash-save': { kind: 'git_stash_save', fresh: true, entityKey: (b) => part(b, 'cwd') },
  '/git/stash-apply': { kind: 'git_stash_apply', entityKey: pair('cwd', 'index') },
  '/git/stash-pop': { kind: 'git_stash_pop', entityKey: pair('cwd', 'index') },
  '/git/stash-drop': { kind: 'git_stash_drop', entityKey: pair('cwd', 'index') },
  '/worktree/create': { kind: 'worktree_create', entityKey: (b) => worktreeCreateKey(b) },
  '/worktree/rename-branch': {
    kind: 'worktree_rename_branch',
    entityKey: (b) =>
      entityKeyOf(part(b, 'worktreePath'), part(b, 'oldBranch'), part(b, 'newBranch'))
  },
  '/acp/install': { kind: 'install_acp_agent', entityKey: (b) => part(b, 'agentId') }
}

/** The key a worktree create is retried under: every field the host fingerprints. */
export function worktreeCreateKey(body: object): string {
  const flag: unknown = Reflect.get(body, 'isNewBranch')
  return entityKeyOf(
    part(body, 'projectPath'),
    part(body, 'branch'),
    part(body, 'name'),
    part(body, 'targetPath'),
    flag === true,
    part(body, 'startRef')
  )
}

function ledgeredRoute(path: string): LedgeredRoute | null {
  const route = LEDGERED_ROUTES[path]
  return route ?? null
}

/**
 * POST JSON and return the typed `IpcResult` body (or NETWORK_ERROR). A route
 * the host ledgers runs through the command engine: its `X-Command-Id` is
 * minted and journaled before the send and a lost reply is resent under the
 * same id.
 */
export function postJson<T>(
  path: string,
  body: unknown,
  signal?: AbortSignal
): Promise<IpcResult<T>> {
  const route = ledgeredRoute(path)
  if (!route || typeof body !== 'object' || body === null) {
    return postJsonOnce<T>(path, body, signal)
  }
  return runIpcCommand<T>({
    kind: route.kind,
    entityKey: route.entityKey(body),
    ...(route.fresh ? { fresh: true } : {}),
    send: (commandId) => postJsonOnce<T>(path, body, signal, commandId)
  })
}
