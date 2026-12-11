/**
 * Tracks the currently adopted remote `SavedHost` and winning `SavedHostRoute`
 * so `serverBase()` (`lib/ipc/http.ts`) and `/terminal/ws`
 * (`lib/web-terminal-api.ts`) follow the active machine seamlessly when hosted
 * on `app.usetroupe.dev` or a cross-origin browser tab.
 *
 * Kept as a leaf module (its only runtime import is the zero-import
 * `troupe-connect/session-cache.ts`) so `remote-db.ts -> log-api.ts ->
 * ipc/http.ts -> active-remote-route.ts` never forms an import cycle.
 */

import type { Route } from '@shared/types/generated/protocol'
import { readStoredConnectSession } from './troupe-connect/session-cache'

export interface MinimalHostRoute {
  url: string
  kind: Route['kind']
}

export interface ActiveRemoteRouteState {
  hostId: string
  hostPublicSpki: string
  route: MinimalHostRoute
  endpointBase: string
}

export const RELAY_CONNECT_AUTH_HEADER = 'X-Troupe-Connect-Authorization'

/**
 * Whether the active relay route forwards plaintext HTTP. An E2EE-only host
 * refuses it at the Connect edge, so workspace HTTP must not be sent there.
 */
export type RelayPlaintextHttp = 'unknown' | 'allowed' | 'refused'

let current: ActiveRemoteRouteState | null = null
let relayPlaintextHttp: RelayPlaintextHttp = 'unknown'
let relayPlaintextHttpAtMs = 0
/**
 * How long an `allowed` verdict stands. The owner can turn E2EE-only on at any
 * time without changing the endpoint, so a positive verdict is re-checked
 * before it can admit plaintext workspace HTTP for long.
 */
export const RELAY_PLAINTEXT_ALLOWED_TTL_MS = 30_000
/**
 * How long a `refused` verdict stands. The owner can also turn E2EE-only off,
 * so the relay is asked again after this instead of refusing until a reload.
 */
export const RELAY_PLAINTEXT_REFUSED_TTL_MS = 30_000
let cachedDeviceSession: { hostId: string; bearer: string; expiresAtMs: number } | null = null
const listeners = new Set<() => void>()

/** Canonical base URL used for route identity: scheme + host + effective port. */
export function normalizeRouteUrl(raw: string): string | null {
  try {
    const url = new URL(raw)
    if (url.protocol === 'ws:') url.protocol = 'http:'
    else if (url.protocol === 'wss:') url.protocol = 'https:'
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null
    if (url.username || url.password) return null
    return url.origin
  } catch {
    return null
  }
}

/**
 * Effective HTTP base URL for reaching `hostId` over `route`. Direct and tunnel
 * routes use their origin directly; `relay` routes expand to
 * `${origin}/v1/relay/${encodeURIComponent(hostId)}`.
 */
export function routeEndpointBase(
  route: Pick<MinimalHostRoute, 'url' | 'kind'>,
  hostId?: string
): string | null {
  const origin = normalizeRouteUrl(route.url)
  if (!origin) return null
  if (route.kind === 'relay') {
    if (!hostId) return null
    return `${origin}/v1/relay/${encodeURIComponent(hostId)}`
  }
  return origin
}

function notifyListeners(): void {
  for (const listener of listeners) {
    listener()
  }
}

export function subscribeActiveRemoteRoute(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function setActiveRemoteRoute(
  input: { hostId: string; hostPublicSpki: string; route: MinimalHostRoute } | null
): void {
  const prevBase = current?.endpointBase ?? null
  const nextBase = input ? routeEndpointBase(input.route, input.hostId) : null
  if (nextBase !== prevBase) {
    relayPlaintextHttp = 'unknown'
    relayProbeBackoff.clear()
  }
  if (!input) {
    current = null
    cachedDeviceSession = null
    if (prevBase !== null) notifyListeners()
    return
  }
  const endpointBase = routeEndpointBase(input.route, input.hostId)
  if (!endpointBase) {
    current = null
    cachedDeviceSession = null
    if (prevBase !== null) notifyListeners()
    return
  }
  if (cachedDeviceSession && cachedDeviceSession.hostId !== input.hostId) {
    cachedDeviceSession = null
  }
  current = { ...input, endpointBase }
  if (prevBase !== endpointBase) notifyListeners()
}

export function setActiveRemoteDeviceSession(
  hostId: string,
  bearer: string,
  expiresAtMs: number
): void {
  cachedDeviceSession = { hostId, bearer, expiresAtMs }
}

export function clearActiveRemoteDeviceSession(): void {
  cachedDeviceSession = null
}

export function getActiveRemoteRoute(): ActiveRemoteRouteState | null {
  return current
}

export function getActiveRelayPlaintextHttp(nowMs = Date.now()): RelayPlaintextHttp {
  if (current?.route.kind !== 'relay') return 'allowed'
  if (relayPlaintextHttp === 'unknown') return 'unknown'
  const ttlMs =
    relayPlaintextHttp === 'allowed'
      ? RELAY_PLAINTEXT_ALLOWED_TTL_MS
      : RELAY_PLAINTEXT_REFUSED_TTL_MS
  return nowMs - relayPlaintextHttpAtMs >= ttlMs ? 'unknown' : relayPlaintextHttp
}

/** True while `route` is still the adopted route (same host and endpoint). */
export function isActiveRemoteRoute(route: ActiveRemoteRouteState): boolean {
  return (
    current === route ||
    (current !== null &&
      current.hostId === route.hostId &&
      current.endpointBase === route.endpointBase)
  )
}

/**
 * The Connect edge header for `route` alone, read from that route rather than
 * whatever route is adopted when a slow exchange gets around to sending.
 */
export function getRemoteRouteConnectHeaders(
  route: ActiveRemoteRouteState
): Record<string, string> {
  const bearer = connectBearerForRelay(route)
  return bearer ? { [RELAY_CONNECT_AUTH_HEADER]: `Bearer ${bearer}` } : {}
}

/** Record the verdict for `endpointBase`; ignored once the route has moved on. */
export function setActiveRelayPlaintextHttp(
  endpointBase: string,
  verdict: Exclude<RelayPlaintextHttp, 'unknown'>,
  nowMs = Date.now()
): void {
  if (current?.endpointBase === endpointBase) {
    relayPlaintextHttp = verdict
    relayPlaintextHttpAtMs = nowMs
  }
  relayProbeBackoff.delete(endpointBase)
}

const RELAY_PROBE_BACKOFF_MIN_MS = 2_000
const RELAY_PROBE_BACKOFF_MAX_MS = 60_000

/** Why the last `/health` probe of a relay was inconclusive. */
export type RelayProbeFailure = 'unreachable' | 'unauthorized'

interface RelayProbeBackoff {
  untilMs: number
  delayMs: number
  failure: RelayProbeFailure
  /** The Connect session the probe carried; signing in again lifts the back-off. */
  sessionToken: string | null
}

const relayProbeBackoff = new Map<string, RelayProbeBackoff>()

function liveRelayProbeBackoff(endpointBase: string, nowMs: number): RelayProbeBackoff | null {
  const entry = relayProbeBackoff.get(endpointBase)
  if (!entry || entry.untilMs <= nowMs) return null
  if (entry.sessionToken !== (readStoredConnectSession()?.sessionToken ?? null)) {
    relayProbeBackoff.delete(endpointBase)
    return null
  }
  return entry
}

/** True while a failed `/health` probe of `endpointBase` is backing off. */
export function relayProbeBackingOff(endpointBase: string, nowMs = Date.now()): boolean {
  return liveRelayProbeBackoff(endpointBase, nowMs) !== null
}

/** Why the probe of `endpointBase` that is still backing off failed, else `null`. */
export function relayProbeFailure(
  endpointBase: string,
  nowMs = Date.now()
): RelayProbeFailure | null {
  return liveRelayProbeBackoff(endpointBase, nowMs)?.failure ?? null
}

/**
 * A probe of `endpointBase` was inconclusive: no reply, or a 401 from the
 * Connect edge (`unauthorized`). Back off, doubling, until a new Connect
 * session or route lifts it.
 */
export function noteRelayProbeUnreachable(
  endpointBase: string,
  nowMs = Date.now(),
  failure: RelayProbeFailure = 'unreachable'
): void {
  const prev = relayProbeBackoff.get(endpointBase)
  const delayMs = prev
    ? Math.min(prev.delayMs * 2, RELAY_PROBE_BACKOFF_MAX_MS)
    : RELAY_PROBE_BACKOFF_MIN_MS
  relayProbeBackoff.set(endpointBase, {
    untilMs: nowMs + delayMs,
    delayMs,
    failure,
    sessionToken: readStoredConnectSession()?.sessionToken ?? null
  })
}

export function getActiveRemoteHttpBase(): string | null {
  return current?.endpointBase ?? null
}

function strictConnectIssuerOrigin(raw: unknown): string | null {
  if (typeof raw !== 'string') return null
  try {
    const url = new URL(raw)
    if (url.username || url.password) return null
    const loopback =
      url.hostname === '127.0.0.1' || url.hostname === 'localhost' || url.hostname === '[::1]'
    if (url.protocol !== 'https:' && !(url.protocol === 'http:' && loopback)) return null
    return url.origin
  } catch {
    return null
  }
}

/**
 * The stored Connect session token, only when `route` is a relay route on the
 * same origin as the issuer that minted it. Saved hosts outlive account and
 * issuer switches, so a relay on another issuer never receives the bearer.
 */
function connectBearerForRelay(route: ActiveRemoteRouteState): string | null {
  if (route.route.kind !== 'relay') return null
  const destination = normalizeRouteUrl(route.endpointBase)
  if (!destination) return null
  const stored = readStoredConnectSession()
  if (!stored) return null
  if (strictConnectIssuerOrigin(stored.connectUrl) !== destination) return null
  return stored.sessionToken
}

/**
 * Build auth headers for an active remote host without ever leaking the page
 * origin's `termul.webAuthToken` across hosts. Relayed HTTP requests attach
 * `X-Troupe-Connect-Authorization` (verified & stripped at the Connect edge).
 */
export function getActiveRemoteAuthHeaders(
  nowMs = Date.now(),
  fallbackHostId?: string
): Record<string, string> {
  const targetHostId = current?.hostId ?? fallbackHostId
  if (!targetHostId) return {}
  const headers: Record<string, string> = {}
  const bearer = current ? connectBearerForRelay(current) : null
  if (bearer) headers[RELAY_CONNECT_AUTH_HEADER] = `Bearer ${bearer}`
  if (
    cachedDeviceSession &&
    cachedDeviceSession.hostId === targetHostId &&
    cachedDeviceSession.expiresAtMs > nowMs + 5_000
  ) {
    headers.Authorization = `Bearer ${cachedDeviceSession.bearer}`
  }
  return headers
}

export function getActiveRemoteWsUrl(subpath: '/ws' | '/terminal/ws'): string | null {
  if (!current) return null
  const url = new URL(current.endpointBase)
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
  url.pathname = `${url.pathname.replace(/\/$/, '')}${subpath}`
  url.search = ''
  url.hash = ''
  return url.toString()
}

export function __resetActiveRemoteRouteForTesting(): void {
  current = null
  relayPlaintextHttp = 'unknown'
  relayPlaintextHttpAtMs = 0
  cachedDeviceSession = null
  relayProbeBackoff.clear()
  // A reset is a route change: listeners clear their per-route caches (the store socket's
  // relay verdict) as they would when the route is cleared.
  notifyListeners()
}
