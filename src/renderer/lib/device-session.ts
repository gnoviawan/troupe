/**
 * Memory-only HTTP device session manager for web/remote clients.
 *
 * When this browser holds an enrolled device credential for the active host,
 * obtains a 5-minute memory-only bearer via `POST /api/auth/session/challenge`
 * and `POST /api/auth/session` signed with the shared WebCrypto P-256 signer
 * (`signDeviceChallenge`), caches it per host, refreshes it proactively before
 * expiry and once after a 401, and dedupes concurrent refreshes.
 *
 * Returns `null` when no device credential exists so legacy/compatibility
 * browsers keep the shared-token path byte-for-byte unchanged. Never logs
 * tokens, credentials, nonces, signatures, or session bearers.
 */

import { deviceRefusalKind } from './device-auth'
import {
  type DeviceChallenge,
  type DeviceCredential,
  deviceSecurityState,
  signDeviceChallenge
} from './device-credential'
import {
  clearDeviceCredential,
  listDeviceCredentialHostIds,
  loadDeviceCredential,
  saveDeviceCredential
} from './device-credential-store'
import { getActiveHostId } from './host-context'
import { logFrontendError } from './log-api'
import { isTauriContext } from './tauri-runtime'
import { flagDeviceTrustRefusal } from './web-auth-gate'
import { authHeader, setSharedTokenMigrated } from './web-auth-token'

export type DeviceAuthChannel = 'ws' | 'http' | 'terminal'

const ALL_DEVICE_CHANNELS: readonly DeviceAuthChannel[] = ['ws', 'http', 'terminal']

const CHALLENGE_PATH = '/api/auth/session/challenge'
const SESSION_PATH = '/api/auth/session'
const REFRESH_MARGIN_MS = 30_000
const ORIGIN_DISCOVERY_KEY = '__origin__'

interface CachedSession {
  token: string
  expiresAt: number
  refreshAt: number
  hostId: string
  deviceId: string
}

interface HttpChallengeReply {
  hostId: string
  nonce: string
  expiresAt: number
  publicSpki?: string
}

interface HttpSessionReply {
  session: string
  expiresAt: number
}

export class DeviceSessionError extends Error {
  constructor(
    readonly code: string,
    message?: string
  ) {
    super(message ?? code)
    this.name = 'DeviceSessionError'
  }
}

const sessions = new Map<string, CachedSession>()
const inFlight = new Map<string, Promise<string | null>>()
const authenticatedChannels = new Map<string, Set<DeviceAuthChannel>>()
let discoveredOriginHostId: string | null = null
let handlingRefusal = false

function applySharedTokenMigrationFlag(migrated: boolean): void {
  if (typeof setSharedTokenMigrated === 'function') {
    setSharedTokenMigrated(migrated)
  }
}

function originBase(): string {
  if (isTauriContext()) return ''
  if (typeof window === 'undefined' || !window.location) return ''
  return window.location.origin
}

function isEnrolledRecord(
  record: DeviceCredential | undefined
): record is DeviceCredential & { credential: string; deviceId: string } {
  return Boolean(
    record &&
      typeof record.credential === 'string' &&
      record.credential.length > 0 &&
      typeof record.deviceId === 'string' &&
      record.deviceId.length > 0
  )
}

function resolveKnownHostId(explicitHostId?: string): string | null {
  if (explicitHostId && explicitHostId !== 'local') return explicitHostId
  const active = getActiveHostId()
  if (active && active !== 'local') return active
  return discoveredOriginHostId
}

function computeRefreshAt(issuedAt: number, expiresAt: number): number {
  const lifetime = Math.max(0, expiresAt - issuedAt)
  const margin = Math.min(REFRESH_MARGIN_MS, Math.floor(lifetime / 5))
  return expiresAt - margin
}

async function listStoredHostIds(): Promise<string[]> {
  if (typeof listDeviceCredentialHostIds !== 'function') return []
  try {
    return await listDeviceCredentialHostIds()
  } catch {
    return []
  }
}

async function readErrorBody(
  res: Response
): Promise<{ code: string | null; message: string | null }> {
  try {
    const target = typeof res.clone === 'function' ? res.clone() : res
    const body: unknown = await target.json()
    if (body && typeof body === 'object') {
      const record = body as Record<string, unknown>
      const code = typeof record.code === 'string' && record.code.length > 0 ? record.code : null
      const message =
        typeof record.error === 'string' && record.error.length > 0 ? record.error : null
      return { code, message }
    }
  } catch {
    // Non-JSON or unreadable response body.
  }
  return { code: null, message: null }
}

function parseChallengeReply(body: unknown): HttpChallengeReply | null {
  if (!body || typeof body !== 'object') return null
  const record = body as Record<string, unknown>
  if (
    typeof record.hostId !== 'string' ||
    record.hostId.length === 0 ||
    typeof record.nonce !== 'string' ||
    record.nonce.length === 0 ||
    typeof record.expiresAt !== 'number' ||
    !Number.isFinite(record.expiresAt)
  ) {
    return null
  }
  const publicSpki =
    typeof record.publicSpki === 'string' && record.publicSpki.length > 0
      ? record.publicSpki
      : undefined
  return { hostId: record.hostId, nonce: record.nonce, expiresAt: record.expiresAt, publicSpki }
}

function parseSessionReply(body: unknown): HttpSessionReply | null {
  if (!body || typeof body !== 'object') return null
  const record = body as Record<string, unknown>
  if (
    typeof record.session !== 'string' ||
    record.session.length === 0 ||
    typeof record.expiresAt !== 'number' ||
    !Number.isFinite(record.expiresAt)
  ) {
    return null
  }
  return { session: record.session, expiresAt: record.expiresAt }
}

function errorJsonResponse(code: string, message: string): Response {
  const status = code === 'REMOTE_POLICY_OFF' ? 403 : 401
  return new Response(JSON.stringify({ success: false, code, error: message }), {
    status,
    headers: { 'content-type': 'application/json' }
  })
}

export function isDeviceTrustErrorCode(code: string | null): code is string {
  return Boolean(code && (code === 'REMOTE_POLICY_OFF' || deviceRefusalKind(code) !== null))
}

/**
 * Apply side effects for a typed device-trust or administrator policy refusal:
 * drop any cached session, clear the persisted device credential on terminal
 * refusals (`revoked`, `rejected`, `re-pair`), and update the web-auth-gate
 * state without triggering recursive log fetches.
 */
export async function handleDeviceSessionRefusal(
  hostId: string | null,
  code: string,
  source: string
): Promise<boolean> {
  if (!isDeviceTrustErrorCode(code)) return false
  if (hostId) {
    sessions.delete(hostId)
  } else {
    sessions.clear()
  }
  const kind = deviceRefusalKind(code)
  if ((kind === 'revoked' || kind === 'rejected' || kind === 're-pair') && hostId) {
    authenticatedChannels.delete(hostId)
    applySharedTokenMigrationFlag(false)
    if (discoveredOriginHostId === hostId) discoveredOriginHostId = null
    try {
      await clearDeviceCredential(hostId)
    } catch {
      // Ignore storage cleanup errors; gate still flips.
    }
  }
  if (!handlingRefusal) {
    handlingRefusal = true
    try {
      flagDeviceTrustRefusal(code, source)
    } finally {
      handlingRefusal = false
    }
  }
  return true
}

/** Whether this runtime can hold and sign with a browser device credential. */
export function canUseDeviceSession(): boolean {
  return !isTauriContext() && deviceSecurityState() === 'ready' && typeof indexedDB !== 'undefined'
}

/** Synchronous read of a still-fresh cached session for the active host. */
export function getCachedDeviceSession(hostId?: string): string | null {
  const target = resolveKnownHostId(hostId)
  if (!target) return null
  const cached = sessions.get(target)
  if (!cached || Date.now() >= cached.refreshAt) return null
  return cached.token
}

/** Whether this browser has an enrolled device credential (for `hostId` or any host). */
export async function hasStoredDeviceCredential(hostId?: string): Promise<boolean> {
  if (!canUseDeviceSession()) return false
  const known = resolveKnownHostId(hostId)
  if (known) {
    const record = await loadDeviceCredential(known).catch(() => undefined)
    return isEnrolledRecord(record)
  }
  const ids = await listStoredHostIds()
  for (const id of ids) {
    const record = await loadDeviceCredential(id).catch(() => undefined)
    if (isEnrolledRecord(record)) return true
  }
  return false
}

async function requestChallenge(expectedHostId: string | null): Promise<HttpChallengeReply | null> {
  const res = await fetch(`${originBase()}${CHALLENGE_PATH}`, { method: 'POST' })
  if (!res.ok) {
    const { code, message } = await readErrorBody(res)
    if (isDeviceTrustErrorCode(code)) {
      await handleDeviceSessionRefusal(expectedHostId, code, 'device-session')
      throw new DeviceSessionError(code, message ?? code)
    }
    if (!expectedHostId && (res.status === 404 || res.status === 405)) {
      return null
    }
    throw new DeviceSessionError(
      code ?? 'SESSION_CHALLENGE_FAILED',
      message ?? `HTTP ${res.status}`
    )
  }
  const challenge = parseChallengeReply(await res.json().catch(() => null))
  if (!challenge) {
    if (!expectedHostId) return null
    throw new DeviceSessionError('SESSION_CHALLENGE_INVALID', 'Invalid session challenge reply')
  }
  if (expectedHostId && challenge.hostId !== expectedHostId) {
    throw new DeviceSessionError('HostKeyChanged', 'Session challenge host mismatch')
  }
  return challenge
}

async function exchangeChallenge(
  challenge: HttpChallengeReply,
  record: DeviceCredential & { credential: string; deviceId: string }
): Promise<string> {
  const deviceChallenge: DeviceChallenge = {
    version: 2,
    hostId: challenge.hostId,
    publicSpki: challenge.publicSpki ?? record.hostPublicSpki ?? '',
    carrier: 'http',
    nonce: challenge.nonce,
    expiresAt: challenge.expiresAt
  }
  const signature = await signDeviceChallenge(record, deviceChallenge, record.credential)
  const issuedAt = Date.now()
  const res = await fetch(`${originBase()}${SESSION_PATH}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      deviceId: record.deviceId,
      credential: record.credential,
      publicSpki: record.publicSpki,
      signature,
      nonce: challenge.nonce
    })
  })
  if (!res.ok) {
    const { code, message } = await readErrorBody(res)
    if (isDeviceTrustErrorCode(code)) {
      await handleDeviceSessionRefusal(challenge.hostId, code, 'device-session')
      throw new DeviceSessionError(code, message ?? code)
    }
    throw new DeviceSessionError(code ?? 'SESSION_EXCHANGE_FAILED', message ?? `HTTP ${res.status}`)
  }
  const reply = parseSessionReply(await res.json().catch(() => null))
  if (!reply) {
    throw new DeviceSessionError('SESSION_REPLY_INVALID', 'Invalid session reply')
  }
  sessions.set(challenge.hostId, {
    token: reply.session,
    expiresAt: reply.expiresAt,
    refreshAt: computeRefreshAt(issuedAt, reply.expiresAt),
    hostId: challenge.hostId,
    deviceId: record.deviceId
  })
  if (record.migrated) applySharedTokenMigrationFlag(true)
  await markDeviceChannelAuthenticated(challenge.hostId, 'http')
  return reply.session
}

/**
 * Record that `channel` authenticated to `hostId` using a verified v2 device
 * credential. Once all three web channels (`ws`, `http`, `terminal`) have
 * authenticated with a real enrolled credential, clears the legacy shared
 * token from browser storage and stops persisting/sending it.
 *
 * Compatibility/legacy enrollments (no WebCrypto / no enrolled credential)
 * never satisfy this check and keep their shared token intact.
 */
export async function markDeviceChannelAuthenticated(
  hostId: string,
  channel: DeviceAuthChannel
): Promise<boolean> {
  if (!hostId || hostId === 'local' || !canUseDeviceSession()) return false
  const record = await loadDeviceCredential(hostId).catch(() => undefined)
  if (!isEnrolledRecord(record)) return false
  if (record.migrated) {
    applySharedTokenMigrationFlag(true)
  }
  let channels = authenticatedChannels.get(hostId)
  if (!channels) {
    channels = new Set()
    authenticatedChannels.set(hostId, channels)
  }
  channels.add(channel)
  if (!ALL_DEVICE_CHANNELS.every((required) => channels.has(required))) {
    return false
  }
  applySharedTokenMigrationFlag(true)
  if (!record.migrated && typeof saveDeviceCredential === 'function') {
    try {
      await saveDeviceCredential(hostId, { ...record, migrated: true })
    } catch {
      // Non-fatal: shared token is already cleared for this session/storage.
    }
  }
  void logFrontendError({
    level: 'info',
    source: 'device-session',
    message: 'Cleared legacy shared web auth token after all device channels migrated'
  })
  return true
}

/** Forget any cached memory-only session and migration tracking for `hostId` (or all hosts). */
export function clearDeviceSession(hostId?: string): void {
  if (hostId) {
    sessions.delete(hostId)
    authenticatedChannels.delete(hostId)
    if (discoveredOriginHostId === hostId) discoveredOriginHostId = null
  } else {
    sessions.clear()
    authenticatedChannels.clear()
    discoveredOriginHostId = null
  }
}

/** Reset shared-token migration suppression when a host credential is revoked. */
export function resetDeviceMigrationState(hostId?: string): void {
  clearDeviceSession(hostId)
  applySharedTokenMigrationFlag(false)
}

/**
 * Obtain a valid memory-only HTTP session bearer for the active host, or `null`
 * when no enrolled device credential exists. Concurrent refreshes for the same
 * host are coalesced into one challenge/session exchange.
 */
export function getDeviceSession(options?: {
  forceRefresh?: boolean
  failedToken?: string
  hostId?: string
}): Promise<string | null> {
  if (!canUseDeviceSession() || handlingRefusal) {
    return Promise.resolve(null)
  }
  const forceRefresh = options?.forceRefresh === true
  const failedToken = options?.failedToken
  const knownHostId = resolveKnownHostId(options?.hostId)

  if (knownHostId) {
    const cached = sessions.get(knownHostId)
    if (cached && Date.now() < cached.refreshAt) {
      if (!forceRefresh) return Promise.resolve(cached.token)
      if (failedToken && cached.token !== failedToken) return Promise.resolve(cached.token)
    }
    if (forceRefresh && (!failedToken || cached?.token === failedToken)) {
      sessions.delete(knownHostId)
    }
    const existing = inFlight.get(knownHostId)
    if (existing) return existing
    const promise = (async (): Promise<string | null> => {
      const record = await loadDeviceCredential(knownHostId).catch(() => undefined)
      if (!isEnrolledRecord(record)) {
        sessions.delete(knownHostId)
        return null
      }
      const challenge = await requestChallenge(knownHostId)
      if (!challenge) return null
      return await exchangeChallenge(challenge, record)
    })().finally(() => {
      if (inFlight.get(knownHostId) === promise) inFlight.delete(knownHostId)
    })
    inFlight.set(knownHostId, promise)
    return promise
  }

  const existingDiscovery = inFlight.get(ORIGIN_DISCOVERY_KEY)
  if (existingDiscovery) return existingDiscovery
  const promise = (async (): Promise<string | null> => {
    const ids = await listStoredHostIds()
    let anyEnrolled = false
    for (const id of ids) {
      const candidate = await loadDeviceCredential(id).catch(() => undefined)
      if (isEnrolledRecord(candidate)) {
        anyEnrolled = true
        break
      }
    }
    if (!anyEnrolled) return null
    const challenge = await requestChallenge(null)
    if (!challenge) return null
    const record = await loadDeviceCredential(challenge.hostId).catch(() => undefined)
    if (!isEnrolledRecord(record)) return null
    discoveredOriginHostId = challenge.hostId
    return await exchangeChallenge(challenge, record)
  })().finally(() => {
    if (inFlight.get(ORIGIN_DISCOVERY_KEY) === promise) inFlight.delete(ORIGIN_DISCOVERY_KEY)
  })
  inFlight.set(ORIGIN_DISCOVERY_KEY, promise)
  return promise
}

async function fetchWithDeviceSession(
  url: string,
  buildInit: (auth: Record<string, string> | undefined) => RequestInit
): Promise<Response> {
  let session: string | null
  try {
    session = await getDeviceSession()
  } catch (err) {
    if (err instanceof DeviceSessionError) {
      return errorJsonResponse(err.code, err.message)
    }
    throw err
  }
  if (!session) {
    const res = await fetch(url, buildInit(authHeader()))
    if (res.status === 403) {
      const { code } = await readErrorBody(res)
      if (code === 'REMOTE_POLICY_OFF') {
        await handleDeviceSessionRefusal(resolveKnownHostId(), code, 'http')
      }
    }
    return res
  }

  const res = await fetch(url, buildInit({ Authorization: `Bearer ${session}` }))
  if (res.status === 403) {
    const { code } = await readErrorBody(res)
    if (code === 'REMOTE_POLICY_OFF') {
      await handleDeviceSessionRefusal(resolveKnownHostId(), code, 'http')
    }
    return res
  }
  if (res.status !== 401) return res

  const { code } = await readErrorBody(res)
  if (isDeviceTrustErrorCode(code)) {
    await handleDeviceSessionRefusal(resolveKnownHostId(), code, 'http')
    return res
  }

  let refreshed: string | null
  try {
    refreshed = await getDeviceSession({ forceRefresh: true, failedToken: session })
  } catch (err) {
    if (err instanceof DeviceSessionError) {
      return errorJsonResponse(err.code, err.message)
    }
    return res
  }
  if (!refreshed) return res

  const retryRes = await fetch(url, buildInit({ Authorization: `Bearer ${refreshed}` }))
  if (retryRes.status === 401 || retryRes.status === 403) {
    const retryError = await readErrorBody(retryRes)
    if (isDeviceTrustErrorCode(retryError.code)) {
      await handleDeviceSessionRefusal(resolveKnownHostId(), retryError.code, 'http')
    }
  }
  return retryRes
}

/**
 * Fetch a gated HTTP route preferring the per-device session bearer when this
 * browser holds an enrolled device credential, and falling back to the legacy
 * shared token only when no device credential exists. Refreshes once on 401.
 *
 * Keeps a synchronous fast path when device credentials cannot exist so legacy
 * callers and tests see zero extra microtasks or header differences.
 */
export function authorizedFetch(
  url: string,
  buildInit: (auth: Record<string, string> | undefined) => RequestInit
): Promise<Response> {
  if (!canUseDeviceSession() || handlingRefusal) {
    return fetch(url, buildInit(authHeader()))
  }
  return fetchWithDeviceSession(url, buildInit)
}

/**
 * Whether this browser can authenticate a gated HTTP request via either an
 * enrolled device credential or the legacy shared token.
 */
export async function hasHttpAuth(): Promise<boolean> {
  if (canUseDeviceSession() && (await hasStoredDeviceCredential())) return true
  return Boolean(authHeader()?.Authorization)
}

/** @internal Reset all in-memory session caches and dedupe locks for tests. */
export function __resetDeviceSessionsForTesting(): void {
  sessions.clear()
  inFlight.clear()
  authenticatedChannels.clear()
  discoveredOriginHostId = null
  handlingRefusal = false
  applySharedTokenMigrationFlag(false)
}
