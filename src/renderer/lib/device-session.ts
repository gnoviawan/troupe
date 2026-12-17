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

import { getActiveHostBaseUrl } from './active-host-base'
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
/** Upper bound for each challenge/session exchange request so a blackholed host cannot hang callers. */
export const SESSION_EXCHANGE_TIMEOUT_MS = 10_000
const ORIGIN_DISCOVERY_KEY = '__origin__'

interface CachedSession {
  token: string
  expiresAt: number
  refreshAt: number
  hostId: string
  deviceId: string
  /** Normalized HTTP(S) origin (`https://host:port`) that issued this session bearer. */
  origin: string
}

interface SessionBinding {
  token: string
  origin: string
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
const inFlight = new Map<string, Promise<SessionBinding | null>>()
const authenticatedChannels = new Map<string, Set<DeviceAuthChannel>>()
const hostGenerations = new Map<string, number>()
let globalGeneration = 0
let discoveredOriginHostId: string | null = null
let handlingRefusal = false

function hostGeneration(hostId: string): number {
  return hostGenerations.get(hostId) ?? 0
}

function bumpGeneration(hostId?: string | null): void {
  if (hostId) {
    hostGenerations.set(hostId, hostGeneration(hostId) + 1)
    inFlight.delete(hostId)
  } else {
    globalGeneration += 1
    inFlight.clear()
  }
}

function abortError(signal: AbortSignal): Error {
  const reason: unknown = signal.reason
  if (reason instanceof Error) return reason
  return new DOMException('The operation was aborted.', 'AbortError')
}

/**
 * Let one caller abandon its wait on a shared `inFlight` exchange when its own
 * `AbortSignal` fires, without cancelling the exchange for other callers.
 */
export function awaitWithAbort<T>(promise: Promise<T>, signal?: AbortSignal | null): Promise<T> {
  if (!signal) return promise
  if (signal.aborted) return Promise.reject(abortError(signal))
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => {
      reject(abortError(signal))
    }
    signal.addEventListener('abort', onAbort, { once: true })
    promise.then(
      (value) => {
        signal.removeEventListener('abort', onAbort)
        resolve(value)
      },
      (err) => {
        signal.removeEventListener('abort', onAbort)
        reject(err)
      }
    )
  })
}

async function fetchWithTimeout(
  url: string,
  init: RequestInit,
  timeoutMs = SESSION_EXCHANGE_TIMEOUT_MS
): Promise<Response> {
  const controller = new AbortController()
  const timer = setTimeout(() => {
    controller.abort(new Error(`Device session request timed out after ${timeoutMs}ms`))
  }, timeoutMs)
  try {
    return await fetch(url, { ...init, signal: controller.signal })
  } finally {
    clearTimeout(timer)
  }
}

function applySharedTokenMigrationFlag(migrated: boolean): void {
  if (typeof setSharedTokenMigrated === 'function') {
    setSharedTokenMigrated(migrated)
  }
}

function originBase(): string {
  if (isTauriContext()) return ''
  const activeRoute = getActiveHostBaseUrl()
  if (activeRoute) return activeRoute
  if (typeof window === 'undefined' || !window.location) return ''
  return window.location.origin
}

/** Normalize an HTTP(S) URL (absolute or relative to page origin) to its origin. */
function normalizeHttpOrigin(raw: string): string | null {
  if (!raw) return null
  try {
    const base =
      typeof window !== 'undefined' && window.location?.origin ? window.location.origin : undefined
    const parsed = base ? new URL(raw, base) : new URL(raw)
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null
    if (parsed.username || parsed.password) return null
    return parsed.origin
  } catch {
    return null
  }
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

export function resolveKnownDeviceHostId(explicitHostId?: string): string | null {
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
 * invalidate in-flight exchanges via generation bump, drop any cached session,
 * clear the persisted device credential on terminal refusals (`revoked`,
 * `rejected`, `re-pair`), and update the web-auth-gate state without triggering
 * recursive log fetches. `pageScoped: false` (a host the page has switched away
 * from) cleans up that host only and leaves the page's gate state alone.
 */
export async function handleDeviceSessionRefusal(
  hostId: string | null,
  code: string,
  source: string,
  { pageScoped = true }: { pageScoped?: boolean } = {}
): Promise<boolean> {
  if (!isDeviceTrustErrorCode(code)) return false
  bumpGeneration(hostId)
  if (hostId) {
    sessions.delete(hostId)
  } else {
    sessions.clear()
  }
  const kind = deviceRefusalKind(code)
  if ((kind === 'revoked' || kind === 'rejected' || kind === 're-pair') && hostId) {
    authenticatedChannels.delete(hostId)
    if (pageScoped) applySharedTokenMigrationFlag(false)
    if (discoveredOriginHostId === hostId) discoveredOriginHostId = null
    try {
      await clearDeviceCredential(hostId)
    } catch {
      // Ignore storage cleanup errors; gate still flips.
    }
  }
  if (pageScoped && !handlingRefusal) {
    handlingRefusal = true
    try {
      flagDeviceTrustRefusal(code, source)
    } finally {
      handlingRefusal = false
    }
  }
  return true
}

/**
 * How long an HTTP request with no device session waits for a `/ws`
 * handshake still in flight (it may be enrolling this device) before it falls
 * back to the legacy token path. Matches the transport's handshake budget.
 */
export const DEVICE_HANDSHAKE_WAIT_MS = 10_000

const deviceHandshakes = new Set<Promise<void>>()

/**
 * Register a `/ws` connect that may enroll this device. Until it settles,
 * `deviceFetch` waits for it instead of sending a request the host refuses as
 * `credential=none`.
 */
export function trackDeviceHandshake(handshake: Promise<unknown>): void {
  const settled = handshake.then(
    () => undefined,
    () => undefined
  )
  deviceHandshakes.add(settled)
  void settled.then(() => deviceHandshakes.delete(settled))
}

/** Wait (bounded) for in-flight handshakes. `false` when none was in flight. */
export async function waitForDeviceHandshake(signal?: AbortSignal | null): Promise<boolean> {
  if (deviceHandshakes.size === 0) return false
  let timer: ReturnType<typeof setTimeout> | undefined
  const budget = new Promise<void>((resolve) => {
    timer = setTimeout(resolve, DEVICE_HANDSHAKE_WAIT_MS)
  })
  try {
    await awaitWithAbort(Promise.race([Promise.all([...deviceHandshakes]), budget]), signal)
  } finally {
    clearTimeout(timer)
  }
  return true
}

/** Whether this runtime can hold and sign with a browser device credential. */
export function canUseDeviceSession(): boolean {
  return !isTauriContext() && deviceSecurityState() === 'ready' && typeof indexedDB !== 'undefined'
}

/**
 * Synchronous read of a still-fresh cached session for the active host.
 * When `targetUrl` is provided, returns `null` unless `targetUrl`'s origin
 * matches the origin that issued the cached session bearer.
 */
export function getCachedDeviceSession(hostId?: string, targetUrl?: string | null): string | null {
  const target = resolveKnownDeviceHostId(hostId)
  if (!target) return null
  const cached = sessions.get(target)
  if (!cached || Date.now() >= cached.refreshAt) return null
  if (targetUrl !== undefined) {
    const targetOrigin = targetUrl ? normalizeHttpOrigin(targetUrl) : null
    if (!targetOrigin || targetOrigin !== cached.origin) return null
  }
  return cached.token
}

/** Whether this browser has an enrolled device credential (for `hostId` or any host). */
export async function hasStoredDeviceCredential(hostId?: string): Promise<boolean> {
  if (!canUseDeviceSession()) return false
  const known = resolveKnownDeviceHostId(hostId)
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

async function requestChallenge(
  expectedHostId: string | null,
  base: string
): Promise<HttpChallengeReply | null> {
  const res = await fetchWithTimeout(`${base}${CHALLENGE_PATH}`, { method: 'POST' })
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
  record: DeviceCredential & { credential: string; deviceId: string },
  base: string,
  issuingOrigin: string,
  expectedGlobalGen: number,
  expectedHostGen: number
): Promise<SessionBinding | null> {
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
  const res = await fetchWithTimeout(`${base}${SESSION_PATH}`, {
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
  if (
    expectedGlobalGen !== globalGeneration ||
    expectedHostGen !== hostGeneration(challenge.hostId)
  ) {
    return null
  }
  sessions.set(challenge.hostId, {
    token: reply.session,
    expiresAt: reply.expiresAt,
    refreshAt: computeRefreshAt(issuedAt, reply.expiresAt),
    hostId: challenge.hostId,
    deviceId: record.deviceId,
    origin: issuingOrigin
  })
  if (appliesClearedTokenState(record)) applySharedTokenMigrationFlag(true)
  await recordDeviceChannelMigration(challenge.hostId, 'http')
  return { token: reply.session, origin: issuingOrigin }
}

/**
 * Whether the host has confirmed and durably recorded the one-shot legacy
 * device-store migration for this device.
 *
 * Only the host's `store_migrate_legacy_device` reply may set this. A missing
 * legacy shared token is NOT evidence of completion: the token may only ever
 * have been session-cached (private mode / failed localStorage write) or the
 * browser storage may have been cleared, so migration stays pending until the
 * host confirms the copy (or permanently refuses it).
 */
function isLegacyStoreMigrationDone(record: DeviceCredential): boolean {
  return record.legacyStoreMigrated === true
}

/** Apply the "token already cleared" flag only for a host-confirmed migration. */
function appliesClearedTokenState(record: DeviceCredential): boolean {
  return record.migrated === true && record.legacyStoreMigrated === true
}

async function maybeFinalizeSharedTokenMigration(
  hostId: string,
  record: DeviceCredential & { credential: string; deviceId: string }
): Promise<boolean> {
  const channels = authenticatedChannels.get(hostId)
  if (!channels || !ALL_DEVICE_CHANNELS.every((required) => channels.has(required))) {
    return false
  }
  if (!isLegacyStoreMigrationDone(record)) {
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

/**
 * Host refusals that are PERMANENT for this device, and the only ones allowed
 * to write the durable `legacyStoreMigrationRefused` marker:
 *
 * - `STORE_NO_LEGACY_DEVICE`: the host recorded no legacy partition for this
 *   device, so there is nothing this client could ever migrate.
 * - `STORE_LEGACY_ALREADY_CLAIMED`: a different device already claimed the
 *   legacy partition; this device must never claim it.
 *
 * Every other refusal is transient. In particular `forbidden` means the device
 * is not *currently* full-control, which depends on a mutable device grant and
 * on administrator policy, so migration must be retried once access changes.
 */
export const PERMANENT_LEGACY_STORE_MIGRATION_REFUSALS: readonly string[] = [
  'STORE_NO_LEGACY_DEVICE',
  'STORE_LEGACY_ALREADY_CLAIMED'
]

/** Whether `code` is a host-defined permanent legacy-store migration refusal. */
export function isPermanentLegacyStoreMigrationRefusal(code: string | null): boolean {
  return code !== null && PERMANENT_LEGACY_STORE_MIGRATION_REFUSALS.includes(code)
}

/** Whether one-shot legacy device-store migration is already durably recorded in IndexedDB. */
export async function isHostLegacyStoreMigrated(hostId: string | null): Promise<boolean> {
  if (!hostId || hostId === 'local' || !canUseDeviceSession()) return false
  const record = await loadDeviceCredential(hostId).catch(() => undefined)
  return Boolean(record?.legacyStoreMigrated)
}

/** Whether the host permanently refused legacy device-store migration (e.g. no recorded legacy id). */
export async function isHostLegacyStoreMigrationRefused(hostId: string | null): Promise<boolean> {
  if (!hostId || hostId === 'local' || !canUseDeviceSession()) return false
  const record = await loadDeviceCredential(hostId).catch(() => undefined)
  return Boolean(record?.legacyStoreMigrationRefused)
}

/**
 * Durably stop retrying legacy device-store migration after a host-defined
 * PERMANENT refusal (`PERMANENT_LEGACY_STORE_MIGRATION_REFUSALS` only) without
 * marking migration complete and without clearing any stored tokens or
 * credentials. Transient refusals (notably `forbidden`) are never persisted:
 * this returns `false` and writes nothing.
 */
export async function markLegacyStoreMigrationRefused(
  hostId: string | null,
  code: string | null
): Promise<boolean> {
  if (!isPermanentLegacyStoreMigrationRefusal(code)) return false
  if (!hostId || hostId === 'local' || !canUseDeviceSession()) return false
  const record = await loadDeviceCredential(hostId).catch(() => undefined)
  if (!isEnrolledRecord(record)) return false
  if (!record.legacyStoreMigrationRefused && typeof saveDeviceCredential === 'function') {
    await saveDeviceCredential(hostId, { ...record, legacyStoreMigrationRefused: true })
  }
  return true
}

/**
 * Durably record that one-shot eager legacy device-store migration finished
 * for `hostId`, and finalize shared-token clearing if all three web channels
 * (`ws`, `http`, `terminal`) have already authenticated with the credential.
 *
 * Call this ONLY after the host replied `{ done: true }` to
 * `store_migrate_legacy_device`. Nothing else in the client may set the
 * `legacyStoreMigrated` marker: a missing legacy token or a pre-existing v2
 * partition is not proof that the legacy partition was copied.
 */
export async function markLegacyStoreMigrated(hostId: string | null): Promise<boolean> {
  if (!hostId || hostId === 'local' || !canUseDeviceSession()) return false
  const record = await loadDeviceCredential(hostId).catch(() => undefined)
  if (!isEnrolledRecord(record)) return false
  const updated: DeviceCredential & { credential: string; deviceId: string } = {
    ...record,
    legacyStoreMigrated: true
  }
  if (!record.legacyStoreMigrated && typeof saveDeviceCredential === 'function') {
    await saveDeviceCredential(hostId, updated)
  }
  await maybeFinalizeSharedTokenMigration(hostId, updated)
  return true
}

/**
 * Record that `channel` completed v2 device-credential verification for
 * `hostId`. Once all three web channels (`ws`, `http`, `terminal`) have done
 * so with a real enrolled credential AND any needed legacy device-store
 * partition migration has persisted its durable completion marker, clears the
 * legacy shared token from browser storage and stops persisting/sending it.
 *
 * Compatibility/legacy enrollments (no WebCrypto / no enrolled credential)
 * never satisfy this check and keep their shared token intact.
 */
export async function recordDeviceChannelMigration(
  hostId: string | null,
  channel: DeviceAuthChannel
): Promise<boolean> {
  if (!hostId || hostId === 'local' || !canUseDeviceSession()) return false
  const record = await loadDeviceCredential(hostId).catch(() => undefined)
  if (!isEnrolledRecord(record)) return false
  if (appliesClearedTokenState(record)) {
    // Only a host-confirmed migration may drop a later-supplied legacy token.
    applySharedTokenMigrationFlag(true)
  }
  let channels = authenticatedChannels.get(hostId)
  if (!channels) {
    channels = new Set()
    authenticatedChannels.set(hostId, channels)
  }
  channels.add(channel)
  return await maybeFinalizeSharedTokenMigration(hostId, record)
}

/** Forget any cached memory-only session and migration tracking for `hostId` (or all hosts). */
export function clearDeviceSession(hostId?: string): void {
  bumpGeneration(hostId)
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

function getDeviceSessionBinding(options?: {
  forceRefresh?: boolean
  failedToken?: string
  hostId?: string
  signal?: AbortSignal | null
}): Promise<SessionBinding | null> {
  const signal = options?.signal
  if (signal?.aborted) {
    return Promise.reject(abortError(signal))
  }
  if (!canUseDeviceSession() || handlingRefusal) {
    return Promise.resolve(null)
  }
  const forceRefresh = options?.forceRefresh === true
  const failedToken = options?.failedToken
  const knownHostId = resolveKnownDeviceHostId(options?.hostId)
  const base = originBase()
  const expectedOrigin = normalizeHttpOrigin(base) ?? ''

  if (knownHostId) {
    const cached = sessions.get(knownHostId)
    if (
      cached &&
      Date.now() < cached.refreshAt &&
      (!expectedOrigin || cached.origin === expectedOrigin)
    ) {
      if (!forceRefresh) return Promise.resolve({ token: cached.token, origin: cached.origin })
      if (failedToken && cached.token !== failedToken) {
        return Promise.resolve({ token: cached.token, origin: cached.origin })
      }
    }
    if (
      (forceRefresh && (!failedToken || cached?.token === failedToken)) ||
      (cached && expectedOrigin && cached.origin !== expectedOrigin)
    ) {
      sessions.delete(knownHostId)
    }
    const existing = inFlight.get(knownHostId)
    if (existing) return awaitWithAbort(existing, signal)
    const startGlobalGen = globalGeneration
    const startHostGen = hostGeneration(knownHostId)
    const promise = (async (): Promise<SessionBinding | null> => {
      const record = await loadDeviceCredential(knownHostId).catch(() => undefined)
      if (!isEnrolledRecord(record)) {
        sessions.delete(knownHostId)
        return null
      }
      const challenge = await requestChallenge(knownHostId, base)
      if (!challenge) return null
      return await exchangeChallenge(
        challenge,
        record,
        base,
        expectedOrigin,
        startGlobalGen,
        startHostGen
      )
    })().finally(() => {
      if (inFlight.get(knownHostId) === promise) inFlight.delete(knownHostId)
    })
    inFlight.set(knownHostId, promise)
    return awaitWithAbort(promise, signal)
  }

  const existingDiscovery = inFlight.get(ORIGIN_DISCOVERY_KEY)
  if (existingDiscovery) return awaitWithAbort(existingDiscovery, signal)
  const startGlobalGen = globalGeneration
  const promise = (async (): Promise<SessionBinding | null> => {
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
    const challenge = await requestChallenge(null, base)
    if (!challenge) return null
    if (startGlobalGen !== globalGeneration) return null
    const startHostGen = hostGeneration(challenge.hostId)
    const record = await loadDeviceCredential(challenge.hostId).catch(() => undefined)
    if (!isEnrolledRecord(record)) return null
    if (startGlobalGen !== globalGeneration || startHostGen !== hostGeneration(challenge.hostId)) {
      return null
    }
    discoveredOriginHostId = challenge.hostId
    return await exchangeChallenge(
      challenge,
      record,
      base,
      expectedOrigin,
      startGlobalGen,
      startHostGen
    )
  })().finally(() => {
    if (inFlight.get(ORIGIN_DISCOVERY_KEY) === promise) inFlight.delete(ORIGIN_DISCOVERY_KEY)
  })
  inFlight.set(ORIGIN_DISCOVERY_KEY, promise)
  return awaitWithAbort(promise, signal)
}

/**
 * Obtain a valid memory-only HTTP session bearer for the active host, or `null`
 * when no enrolled device credential exists. Concurrent refreshes for the same
 * host are coalesced into one bounded challenge/session exchange; individual
 * callers may cancel their wait via `signal` without cancelling the shared
 * refresh for other callers.
 */
export function getDeviceSession(options?: {
  forceRefresh?: boolean
  failedToken?: string
  hostId?: string
  signal?: AbortSignal | null
}): Promise<string | null> {
  return getDeviceSessionBinding(options).then((binding) => binding?.token ?? null)
}

async function fetchWithDeviceSession(
  url: string,
  buildInit: (auth: Record<string, string> | undefined) => RequestInit,
  signal?: AbortSignal | null,
  options?: { refreshOn401?: boolean; trustRefusalSource?: string }
): Promise<Response> {
  const effectiveSignal = signal ?? buildInit(undefined).signal ?? null
  if (effectiveSignal?.aborted) {
    throw abortError(effectiveSignal)
  }
  const requestOrigin = normalizeHttpOrigin(url)
  const activeOrigin = normalizeHttpOrigin(originBase())
  if (activeOrigin && (!requestOrigin || requestOrigin !== activeOrigin)) {
    // Refuse to attach the active host's bearer (or any bearer) to a URL
    // whose origin does not match the host that issued it.
    return fetch(url, buildInit(undefined))
  }
  let binding: SessionBinding | null
  try {
    binding = await getDeviceSessionBinding({ signal: effectiveSignal })
    if (!binding && (await waitForDeviceHandshake(effectiveSignal))) {
      binding = await getDeviceSessionBinding({ signal: effectiveSignal })
    }
  } catch (err) {
    if (err instanceof DeviceSessionError) {
      return errorJsonResponse(err.code, err.message)
    }
    throw err
  }
  if (!binding) {
    // No enrolled credential for this host: use the legacy shared-token path.
    // Never synthesize an authorization verdict from the current gate state
    // here. User-driven recovery (`retryWebAuthGate`, `submitWebAuthToken`)
    // runs through this same path, so a fabricated `REMOTE_POLICY_OFF` /
    // `DEVICE_REVOKED` from a stale gate would stop "Try again" and legacy
    // token submission from ever reaching a restored host, and the gate could
    // never clear. Only the server's real verdict updates the gate.
    const res = await fetch(url, buildInit(authHeader(requestOrigin)))
    if (res.status === 403) {
      const { code } = await readErrorBody(res)
      if (code === 'REMOTE_POLICY_OFF') {
        await handleDeviceSessionRefusal(
          resolveKnownDeviceHostId(),
          code,
          options?.trustRefusalSource ?? 'http'
        )
      }
    }
    return res
  }

  if (!requestOrigin || !binding.origin || binding.origin !== requestOrigin) {
    return fetch(url, buildInit(undefined))
  }

  const res = await fetch(url, buildInit({ Authorization: `Bearer ${binding.token}` }))
  if (res.status === 403) {
    const { code } = await readErrorBody(res)
    if (code === 'REMOTE_POLICY_OFF') {
      await handleDeviceSessionRefusal(
        resolveKnownDeviceHostId(),
        code,
        options?.trustRefusalSource ?? 'http'
      )
    }
    return res
  }
  if (res.status !== 401) return res

  const { code } = await readErrorBody(res)
  if (isDeviceTrustErrorCode(code)) {
    await handleDeviceSessionRefusal(
      resolveKnownDeviceHostId(),
      code,
      options?.trustRefusalSource ?? 'http'
    )
    return res
  }
  if (options?.refreshOn401 === false) return res

  let refreshed: SessionBinding | null
  try {
    refreshed = await getDeviceSessionBinding({
      forceRefresh: true,
      failedToken: binding.token,
      signal: effectiveSignal
    })
  } catch (err) {
    if (err instanceof DeviceSessionError) {
      return errorJsonResponse(err.code, err.message)
    }
    if (effectiveSignal?.aborted) throw err
    return res
  }
  if (!refreshed || !requestOrigin || !refreshed.origin || refreshed.origin !== requestOrigin) {
    return res
  }

  const retryRes = await fetch(url, buildInit({ Authorization: `Bearer ${refreshed.token}` }))
  if (retryRes.status === 401 || retryRes.status === 403) {
    const retryError = await readErrorBody(retryRes)
    if (isDeviceTrustErrorCode(retryError.code)) {
      await handleDeviceSessionRefusal(
        resolveKnownDeviceHostId(),
        retryError.code,
        options?.trustRefusalSource ?? 'http'
      )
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
export function deviceFetch(
  url: string,
  buildInit: (auth: Record<string, string> | undefined) => RequestInit,
  signal?: AbortSignal | null,
  options?: { refreshOn401?: boolean; trustRefusalSource?: string }
): Promise<Response> {
  if (!canUseDeviceSession() || handlingRefusal) {
    return fetch(url, buildInit(authHeader(normalizeHttpOrigin(url))))
  }
  return fetchWithDeviceSession(url, buildInit, signal, options)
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
  deviceHandshakes.clear()
  authenticatedChannels.clear()
  hostGenerations.clear()
  globalGeneration = 0
  discoveredOriginHostId = null
  handlingRefusal = false
  applySharedTokenMigrationFlag(false)
}
