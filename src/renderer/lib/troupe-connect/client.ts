/**
 * Client for Troupe Connect (`connect.usetroupe.dev` / self-hosted). Host-side
 * `connect.*` operations live in `host-calls.ts`.
 */

import type { EphemeralGithubCloneToken, Route } from '@shared/types/generated/protocol'
import type { DeviceCredential } from '@/lib/device-credential'
import { getJson, postJsonOnce } from '@/lib/ipc/http'
import { logFrontendError } from '@/lib/log-api'
import { randomUUID } from '@/lib/uuid'
import {
  type ConnectHttpInit,
  type ConnectHttpReply,
  ConnectTransportError,
  connectHttp
} from './connect-http'
import { toBase64Url } from './e2ee-ws'
import { readStoredConnectSession, writeStoredConnectSession } from './session-cache'

const FALLBACK_CONNECT_URL = 'https://connect.usetroupe.dev'

export const DEFAULT_CONNECT_URL =
  (import.meta.env?.VITE_TROUPE_CONNECT_URL as string | undefined)?.trim() || FALLBACK_CONNECT_URL

const OAUTH_ORIGIN_STORAGE_KEY = 'troupe.connect.oauthOrigin.v1'

export interface ConnectUserSummary {
  githubUserId: number
  githubLogin: string
  avatarUrl: string | null
}

export interface ConnectEntitlement {
  plan: 'free' | 'pro' | 'team' | string
  maxHosts: number
  activeHosts: number
}

export interface ConnectPersistedSession {
  connectUrl: string
  sessionToken: string
  issuerPublicSpki: string
  user: ConnectUserSummary | null
}

export interface FleetHostRecord {
  hostId: string
  displayName: string
  publicSpki: string
  e2eeOnly: boolean
  online: boolean
  relayConnected: boolean
  lastSeenAtMs: number
  managedHostname: string | null
  routes: Route[]
  repos: string[]
}

export interface PendingHeadlessHostRequest {
  requestId: string
  code: string
  hostId: string
  displayName: string
  createdAtMs: number
  expiresAtMs: number
}

export interface ConnectFleetReply {
  user: ConnectUserSummary
  entitlement: ConnectEntitlement
  issuerPublicSpki: string
  hosts: FleetHostRecord[]
  pendingRequests: PendingHeadlessHostRequest[]
}

export interface ConnectRemoteRepo {
  fullName: string
  owner: string
  name: string
  defaultBranch: string
  private: boolean
  description?: string | null
}

export interface ConnectMetaReply {
  connectPublicUrl: string
  appPublicUrl: string
  issuerPublicSpki: string
  defaultMaxHosts: number
  proMaxHosts: number
  devAuthEnabled: boolean
}

function parseSafeConnectOrigin(raw?: string | null): string | null {
  const candidate = (raw ?? '').trim().replace(/\/+$/, '')
  if (!candidate) return null
  try {
    const parsed = new URL(candidate)
    if (parsed.username || parsed.password) return null
    const isHttps = parsed.protocol === 'https:'
    const isLoopbackHttp =
      parsed.protocol === 'http:' &&
      (parsed.hostname === '127.0.0.1' ||
        parsed.hostname === 'localhost' ||
        parsed.hostname === '[::1]')
    if (!isHttps && !isLoopbackHttp) return null
    return parsed.origin
  } catch {
    return null
  }
}

export function normalizeConnectServerUrl(raw?: string | null): string {
  return (
    parseSafeConnectOrigin(raw) ??
    parseSafeConnectOrigin(DEFAULT_CONNECT_URL) ??
    FALLBACK_CONNECT_URL
  )
}

export function buildConnectApiUrl(connectUrl: string, apiPath: `/v1/${string}`): string {
  const base = new URL(normalizeConnectServerUrl(connectUrl))
  const target = new URL(apiPath, base)
  if (target.origin !== base.origin || !target.pathname.startsWith('/v1/')) {
    throw new Error('Invalid Troupe Connect API path')
  }
  return target.href
}

export function loadPersistedConnectSession(): ConnectPersistedSession | null {
  const stored = readStoredConnectSession()
  if (!stored) return null
  return {
    connectUrl: normalizeConnectServerUrl(
      typeof stored.connectUrl === 'string' ? stored.connectUrl : null
    ),
    sessionToken: stored.sessionToken,
    issuerPublicSpki: typeof stored.issuerPublicSpki === 'string' ? stored.issuerPublicSpki : '',
    user: (stored.user as ConnectUserSummary | null | undefined) ?? null
  }
}

export function savePersistedConnectSession(session: ConnectPersistedSession | null): void {
  writeStoredConnectSession(session)
}

/** Consume `#connect_session=<tcs_...>` when returning from GitHub OAuth redirect. */
export function consumeConnectSessionFragment(
  connectUrlOverride?: string
): ConnectPersistedSession | null {
  if (typeof location === 'undefined' || !location.hash) return null
  const params = new URLSearchParams(location.hash.slice(1))
  const token = params.get('connect_session')
  if (!token) return null
  const fragmentUrl = params.get('connect_url')
  params.delete('connect_session')
  params.delete('connect_url')
  const rest = params.toString()
  history.replaceState(null, '', `${location.pathname}${location.search}${rest ? `#${rest}` : ''}`)
  let pendingOrigin: string | null = null
  try {
    pendingOrigin = globalThis.sessionStorage?.getItem(OAUTH_ORIGIN_STORAGE_KEY) ?? null
    globalThis.sessionStorage?.removeItem(OAUTH_ORIGIN_STORAGE_KEY)
  } catch {
    // Ignore sessionStorage errors
  }
  const existing = loadPersistedConnectSession()
  const trustedOrigin = normalizeConnectServerUrl(
    connectUrlOverride ?? pendingOrigin ?? existing?.connectUrl ?? DEFAULT_CONNECT_URL
  )
  if (fragmentUrl && normalizeConnectServerUrl(fragmentUrl) !== trustedOrigin) {
    return null
  }
  const next: ConnectPersistedSession = {
    connectUrl: trustedOrigin,
    sessionToken: token,
    issuerPublicSpki: existing?.issuerPublicSpki ?? '',
    user: existing?.user ?? null
  }
  savePersistedConnectSession(next)
  return next
}

export function hasConnectSession(): boolean {
  return loadPersistedConnectSession() !== null
}

/**
 * Sign a P-256 DPoP proof (`X-Troupe-Dpop`) using the device's non-extractable
 * WebCrypto ECDSA key from `remote-db`.
 */
export async function signConnectDpopHeader(
  record: DeviceCredential,
  method: string,
  path: string,
  nowMs = Date.now()
): Promise<string> {
  const claims = {
    jti: randomUUID(),
    htm: method.toUpperCase(),
    htu: path,
    iat: nowMs,
    publicSpki: record.publicSpki
  }
  const encodedClaims = toBase64Url(new TextEncoder().encode(JSON.stringify(claims)))
  const transcript = `troupe-connect-dpop-v1\n${encodedClaims}`
  const sig = await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' },
    record.privateKey,
    new TextEncoder().encode(transcript)
  )
  return `${encodedClaims}.${toBase64Url(new Uint8Array(sig))}`
}

/**
 * Mint a 5-minute DPoP-bound `AccountEnrollmentGrant` (`connectGrant`) for
 * enrolling this browser/phone on `hostId` without scanning a QR code.
 */
export async function requestConnectEnrollmentGrant(
  record: DeviceCredential,
  hostId: string
): Promise<string | null> {
  const session = loadPersistedConnectSession()
  if (!session) return null
  const dpop = await signConnectDpopHeader(record, 'POST', '/v1/grants')
  const res = await sendConnectRequest(session.connectUrl, '/v1/grants', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${session.sessionToken}`,
      'X-Troupe-Dpop': dpop
    },
    body: JSON.stringify({ hostId })
  })
  if (!res.ok) return null
  const data = (res.json ?? {}) as { connectGrant?: string }
  return typeof data.connectGrant === 'string' ? data.connectGrant : null
}

export class ConnectApiError extends Error {
  constructor(
    message: string,
    readonly code: string,
    readonly details?: Record<string, unknown>,
    readonly status?: number
  ) {
    super(message)
    this.name = 'ConnectApiError'
  }
}

/**
 * One Connect API request: `fetch` on the web, the host command on the Tauri
 * desktop, whose CSP blocks the Connect origin (#2806). A host transport
 * failure surfaces as `ConnectApiError` with the host's code.
 */
async function sendConnectRequest(
  connectUrl: string,
  path: `/v1/${string}`,
  init: ConnectHttpInit
): Promise<ConnectHttpReply> {
  const url = buildConnectApiUrl(connectUrl, path)
  try {
    return await connectHttp(url, normalizeConnectServerUrl(connectUrl), path, init)
  } catch (err) {
    if (err instanceof ConnectTransportError) {
      throw new ConnectApiError(err.message, err.code)
    }
    throw err
  }
}

async function connectFetchJson<T>(
  connectUrl: string,
  path: `/v1/${string}`,
  init: ConnectHttpInit,
  sessionToken?: string | null
): Promise<T> {
  const res = await sendConnectRequest(connectUrl, path, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(sessionToken ? { Authorization: `Bearer ${sessionToken}` } : {}),
      ...(init.headers ?? {})
    }
  })
  const body = (res.json !== null && typeof res.json === 'object' ? res.json : {}) as Record<
    string,
    unknown
  >
  if (!res.ok) {
    throw new ConnectApiError(
      typeof body.error === 'string' ? body.error : `HTTP ${res.status}`,
      typeof body.code === 'string' ? body.code : 'CONNECT_ERROR',
      typeof body.details === 'object' && body.details !== null
        ? (body.details as Record<string, unknown>)
        : undefined,
      res.status
    )
  }
  return body as T
}

export async function fetchConnectMeta(connectUrl: string): Promise<ConnectMetaReply> {
  return connectFetchJson<ConnectMetaReply>(connectUrl, '/v1/meta', { method: 'GET' })
}

/** The issuer the OAuth callback will trust from session storage, as it reads it. */
function readPendingOAuthIssuer(): string | null {
  try {
    return globalThis.sessionStorage?.getItem(OAUTH_ORIGIN_STORAGE_KEY) ?? null
  } catch {
    return null
  }
}

export function buildGithubOAuthStartUrl(
  connectUrl: string,
  redirectUri?: string,
  pollTicket?: string
): string {
  const base = normalizeConnectServerUrl(connectUrl)
  try {
    globalThis.sessionStorage?.setItem(OAUTH_ORIGIN_STORAGE_KEY, base)
  } catch {
    // Checked below through what the callback will read.
  }
  // A failed write can leave an older sign-in's issuer behind, which the
  // callback would trust over this one; drop it.
  if (readPendingOAuthIssuer() !== base) {
    try {
      globalThis.sessionStorage?.removeItem(OAUTH_ORIGIN_STORAGE_KEY)
    } catch {
      // Checked below.
    }
  }
  // The redirect callback trusts only the stored issuer, else the saved
  // session's, else the default (`consumeConnectSessionFragment`), never the
  // fragment alone. A desktop poll sign-in has no callback to trust.
  if (!pollTicket) {
    const callbackIssuer = normalizeConnectServerUrl(
      readPendingOAuthIssuer() ?? loadPersistedConnectSession()?.connectUrl ?? DEFAULT_CONNECT_URL
    )
    if (callbackIssuer !== base) {
      throw new ConnectApiError(
        `This browser blocked session storage, so sign-in to ${base} could not finish. Allow site storage and try again.`,
        'OAUTH_ORIGIN_UNAVAILABLE'
      )
    }
  }
  const back = redirectUri ?? (typeof location !== 'undefined' ? location.href : '')
  const url = new URL('/v1/auth/github/start', base)
  if (back) url.searchParams.set('redirect_uri', back)
  if (pollTicket) url.searchParams.set('poll_ticket', pollTicket)
  return url.toString()
}

export async function startDesktopGithubSignInPoll(
  connectUrl: string,
  setupTimeoutMs = 15_000
): Promise<{
  pollId: string
  pollSecret: string
  startUrl: string
  expiresAtMs: number
}> {
  const normalizedUrl = normalizeConnectServerUrl(connectUrl)
  // A stalled setup would leave the sign-in button disabled with no browser
  // opened; the deadline covers the request and reading its body.
  const signal = AbortSignal.timeout(setupTimeoutMs)
  let created: {
    pollId: string
    pollSecret: string
    startTicket: string
    expiresAtMs: number
  }
  try {
    created = await connectFetchJson(normalizedUrl, '/v1/auth/poll', {
      method: 'POST',
      body: '{}',
      signal,
      timeoutMs: setupTimeoutMs
    })
  } catch (err) {
    if (signal.aborted && !(err instanceof ConnectApiError)) {
      throw new ConnectApiError('Troupe Connect did not answer. Try again.', 'OAUTH_SETUP_TIMEOUT')
    }
    throw err
  }
  const startUrl = buildGithubOAuthStartUrl(normalizedUrl, undefined, created.startTicket)
  return {
    pollId: created.pollId,
    pollSecret: created.pollSecret,
    startUrl,
    expiresAtMs: created.expiresAtMs
  }
}

/** A poll failure worth retrying: no HTTP answer, or a server error. */
function isTransientPollError(err: unknown): boolean {
  if (err instanceof ConnectApiError) return (err.status ?? 0) >= 500
  return err instanceof TypeError
}

/**
 * Wait `ms` before the next poll, or less when the page becomes visible
 * again: a page coming back from the GitHub tab checks at once instead of
 * waiting out a timer the browser throttled while it was hidden.
 */
function waitForNextPoll(ms: number): Promise<void> {
  return new Promise((resolve) => {
    const doc = typeof document !== 'undefined' ? document : null
    const done = (): void => {
      clearTimeout(timer)
      doc?.removeEventListener('visibilitychange', onVisible)
      resolve()
    }
    const onVisible = (): void => {
      if (doc?.visibilityState === 'visible') done()
    }
    const timer = setTimeout(done, ms)
    doc?.addEventListener('visibilitychange', onVisible)
  })
}

type DesktopGithubPollReply =
  | { status: 'pending' }
  | { status: 'failed'; error?: string; code?: string }
  | {
      status: 'authenticated'
      sessionToken: string
      issuerPublicSpki: string
      user: ConnectUserSummary
      entitlement: ConnectEntitlement
    }

export async function pollDesktopGithubSignIn(
  connectUrl: string,
  pollId: string,
  pollSecret: string,
  timeoutMs = 240_000,
  intervalMs = 1500
): Promise<{
  session: ConnectPersistedSession
  entitlement: ConnectEntitlement
}> {
  const normalizedUrl = normalizeConnectServerUrl(connectUrl)
  const deadline = Date.now() + timeoutMs
  const timedOut = () =>
    new ConnectApiError('GitHub sign-in timed out in browser.', 'OAUTH_TIMEOUT')
  while (Date.now() < deadline) {
    await waitForNextPoll(intervalMs)
    const remainingMs = deadline - Date.now()
    if (remainingMs <= 0) break
    const signal = AbortSignal.timeout(remainingMs)
    let data: DesktopGithubPollReply
    try {
      data = await connectFetchJson<DesktopGithubPollReply>(
        normalizedUrl,
        `/v1/auth/poll/${encodeURIComponent(pollId)}`,
        {
          method: 'GET',
          headers: {
            'X-Troupe-Poll-Secret': pollSecret
          },
          signal,
          timeoutMs: remainingMs
        }
      )
    } catch (err) {
      if (signal.aborted && !(err instanceof ConnectApiError)) throw timedOut()
      // A dropped connection or a server hiccup (a phone switching apps
      // while GitHub is open) is retried until the deadline, as Rune does.
      if (isTransientPollError(err)) continue
      throw err
    }
    if (data.status === 'failed') {
      throw new ConnectApiError(
        data.error || 'GitHub sign-in failed in browser.',
        data.code || 'OAUTH_FAILED'
      )
    }
    if (data.status === 'authenticated') {
      const session: ConnectPersistedSession = {
        connectUrl: normalizedUrl,
        sessionToken: data.sessionToken,
        issuerPublicSpki: data.issuerPublicSpki,
        user: data.user
      }
      savePersistedConnectSession(session)
      return { session, entitlement: data.entitlement }
    }
  }
  throw timedOut()
}

export async function signInWithTokenOrDev(
  connectUrl: string,
  input: { githubToken?: string; devLogin?: string; devUserId?: number }
): Promise<{
  session: ConnectPersistedSession
  entitlement: ConnectEntitlement
}> {
  const normalizedUrl = normalizeConnectServerUrl(connectUrl)
  const data = await connectFetchJson<{
    sessionToken: string
    issuerPublicSpki: string
    user: ConnectUserSummary
    entitlement: ConnectEntitlement
  }>(normalizedUrl, '/v1/auth/token-login', {
    method: 'POST',
    body: JSON.stringify(input)
  })
  const session: ConnectPersistedSession = {
    connectUrl: normalizedUrl,
    sessionToken: data.sessionToken,
    issuerPublicSpki: data.issuerPublicSpki,
    user: data.user
  }
  savePersistedConnectSession(session)
  return { session, entitlement: data.entitlement }
}

const LOGOUT_TIMEOUT_MS = 5_000

/** Clears the local session, then revokes it on the server within `timeoutMs`. */
export async function signOutFromConnect(timeoutMs = LOGOUT_TIMEOUT_MS): Promise<void> {
  const session = loadPersistedConnectSession()
  savePersistedConnectSession(null)
  if (!session) return
  try {
    await connectFetchJson(
      session.connectUrl,
      '/v1/auth/logout',
      { method: 'POST', body: '{}', signal: AbortSignal.timeout(timeoutMs), timeoutMs },
      session.sessionToken
    )
  } catch (err) {
    // Local sign-out already happened; record the server-side failure without
    // the token or the response body.
    const reason =
      err instanceof ConnectApiError
        ? `${err.code}${err.status !== undefined ? ` (HTTP ${err.status})` : ''}`
        : err instanceof Error
          ? err.name
          : 'unknown error'
    void logFrontendError({
      level: 'warn',
      source: 'troupe-connect.signOut',
      message: `Troupe Connect logout request to ${session.connectUrl} failed: ${reason}`
    })
  }
}

export async function fetchConnectFleet(
  session: ConnectPersistedSession
): Promise<ConnectFleetReply> {
  return connectFetchJson<ConnectFleetReply>(
    session.connectUrl,
    '/v1/fleet',
    { method: 'GET' },
    session.sessionToken
  )
}

export async function fetchConnectGithubRepos(
  session: ConnectPersistedSession
): Promise<ConnectRemoteRepo[]> {
  const data = await connectFetchJson<{ repos?: ConnectRemoteRepo[] }>(
    session.connectUrl,
    '/v1/github/repos',
    { method: 'GET' },
    session.sessionToken
  )
  return Array.isArray(data.repos) ? data.repos : []
}

export async function mintRepoCloneToken(
  session: ConnectPersistedSession,
  repoFullName: string
): Promise<{ token: EphemeralGithubCloneToken; cloneBaseUrl?: string }> {
  const data = await connectFetchJson<{
    token: string
    expiresAtMs: number
    cloneBaseUrl?: string
  }>(
    session.connectUrl,
    '/v1/github/repo-token',
    {
      method: 'POST',
      body: JSON.stringify({ repoFullName })
    },
    session.sessionToken
  )
  return {
    token: { token: data.token, expiresAtMs: data.expiresAtMs },
    cloneBaseUrl: data.cloneBaseUrl
  }
}

export async function approveHeadlessHostRequest(
  session: ConnectPersistedSession,
  requestId: string,
  code: string
): Promise<void> {
  await connectFetchJson(
    session.connectUrl,
    `/v1/host-requests/${encodeURIComponent(requestId)}/approve`,
    {
      method: 'POST',
      body: JSON.stringify({ code: code.trim() })
    },
    session.sessionToken
  )
}

export interface HostLinkCodePreview {
  hostId: string
  displayName: string
  expiresAtMs: number
  targetGithubLogin: string | null
}

/** What a `troupe-server connect` link would add. Read-only: it never links. */
export async function lookupHostLinkCode(
  session: ConnectPersistedSession,
  code: string
): Promise<HostLinkCodePreview> {
  return connectFetchJson<HostLinkCodePreview>(
    session.connectUrl,
    '/v1/host-link-codes/lookup',
    { method: 'POST', body: JSON.stringify({ code }) },
    session.sessionToken
  )
}

export async function redeemHostLinkCode(
  session: ConnectPersistedSession,
  code: string
): Promise<{ hostId: string; displayName: string }> {
  return connectFetchJson<{ hostId: string; displayName: string }>(
    session.connectUrl,
    '/v1/host-link-codes/redeem',
    { method: 'POST', body: JSON.stringify({ code }) },
    session.sessionToken
  )
}

export async function deleteConnectFleetHost(
  session: ConnectPersistedSession,
  hostId: string
): Promise<void> {
  await connectFetchJson(
    session.connectUrl,
    `/v1/hosts/${encodeURIComponent(hostId)}`,
    { method: 'DELETE' },
    session.sessionToken
  )
}
