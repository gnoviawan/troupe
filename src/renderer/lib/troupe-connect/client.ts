/**
 * Client for Troupe Connect (`connect.usetroupe.dev` / self-hosted) and
 * host-side Troupe Connect operations (`connect.*` over `/ws` + HTTP fallback).
 */

import type {
  ConnectLinkStatus,
  EnsureGithubRepoReply,
  EnsureGithubRepoRequest,
  EphemeralGithubCloneToken,
  GithubReposReply,
  Route
} from '@shared/types/generated/protocol'
import { getAcpTransport } from '@/lib/acp-transport'
import type { DeviceCredential } from '@/lib/device-credential'
import { getJson, postJsonOnce } from '@/lib/ipc/http'
import { randomUUID } from '@/lib/uuid'
import { toBase64Url } from './e2ee-ws'

export const DEFAULT_CONNECT_URL =
  (import.meta.env?.VITE_TROUPE_CONNECT_URL as string | undefined)?.trim() ||
  'https://connect.usetroupe.dev'

const SESSION_STORAGE_KEY = 'troupe.connect.session.v1'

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

export function normalizeConnectServerUrl(raw?: string | null): string {
  const candidate = (raw ?? '').trim().replace(/\/+$/, '')
  if (!candidate) return DEFAULT_CONNECT_URL.replace(/\/+$/, '')
  try {
    const parsed = new URL(candidate)
    return parsed.origin
  } catch {
    return DEFAULT_CONNECT_URL.replace(/\/+$/, '')
  }
}

export function loadPersistedConnectSession(): ConnectPersistedSession | null {
  try {
    const raw = globalThis.localStorage?.getItem(SESSION_STORAGE_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<ConnectPersistedSession>
    if (typeof parsed.sessionToken !== 'string' || !parsed.sessionToken) return null
    return {
      connectUrl: normalizeConnectServerUrl(parsed.connectUrl),
      sessionToken: parsed.sessionToken,
      issuerPublicSpki: typeof parsed.issuerPublicSpki === 'string' ? parsed.issuerPublicSpki : '',
      user: parsed.user ?? null
    }
  } catch {
    return null
  }
}

export function savePersistedConnectSession(session: ConnectPersistedSession | null): void {
  try {
    if (!session) {
      globalThis.localStorage?.removeItem(SESSION_STORAGE_KEY)
      return
    }
    globalThis.localStorage?.setItem(SESSION_STORAGE_KEY, JSON.stringify(session))
  } catch {
    // Ignore storage quota / private browsing errors
  }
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
  const existing = loadPersistedConnectSession()
  const next: ConnectPersistedSession = {
    connectUrl: normalizeConnectServerUrl(
      connectUrlOverride ?? fragmentUrl ?? existing?.connectUrl
    ),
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
 * WebCrypto ECDSA key from `troupe-remote-v1`.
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
  const res = await fetch(`${session.connectUrl}/v1/grants`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${session.sessionToken}`,
      'X-Troupe-Dpop': dpop
    },
    body: JSON.stringify({ hostId })
  })
  if (!res.ok) return null
  const data = (await res.json()) as { connectGrant?: string }
  return typeof data.connectGrant === 'string' ? data.connectGrant : null
}

export class ConnectApiError extends Error {
  constructor(
    message: string,
    readonly code: string,
    readonly details?: Record<string, unknown>
  ) {
    super(message)
    this.name = 'ConnectApiError'
  }
}

async function connectFetchJson<T>(
  connectUrl: string,
  path: string,
  init: RequestInit = {},
  sessionToken?: string | null
): Promise<T> {
  const res = await fetch(`${normalizeConnectServerUrl(connectUrl)}${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(sessionToken ? { Authorization: `Bearer ${sessionToken}` } : {}),
      ...(init.headers ?? {})
    }
  })
  const body = (await res.json().catch(() => ({}))) as Record<string, unknown>
  if (!res.ok) {
    throw new ConnectApiError(
      typeof body.error === 'string' ? body.error : `HTTP ${res.status}`,
      typeof body.code === 'string' ? body.code : 'CONNECT_ERROR',
      typeof body.details === 'object' && body.details !== null
        ? (body.details as Record<string, unknown>)
        : undefined
    )
  }
  return body as T
}

export async function fetchConnectMeta(connectUrl: string): Promise<ConnectMetaReply> {
  return connectFetchJson<ConnectMetaReply>(connectUrl, '/v1/meta', { method: 'GET' })
}

export function buildGithubOAuthStartUrl(
  connectUrl: string,
  redirectUri?: string,
  browserPollId?: string
): string {
  const base = normalizeConnectServerUrl(connectUrl)
  const back = redirectUri ?? (typeof location !== 'undefined' ? location.href : '')
  const url = new URL(`${base}/v1/auth/github/start`)
  if (back) url.searchParams.set('redirect_uri', back)
  if (browserPollId) url.searchParams.set('browser_poll', browserPollId)
  return url.toString()
}

export async function pollDesktopGithubSignIn(
  connectUrl: string,
  pollId: string,
  timeoutMs = 240_000
): Promise<{
  session: ConnectPersistedSession
  entitlement: ConnectEntitlement
}> {
  const normalizedUrl = normalizeConnectServerUrl(connectUrl)
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 1500))
    const data = await connectFetchJson<
      | { status: 'pending' }
      | {
          status: 'authenticated'
          sessionToken: string
          issuerPublicSpki: string
          user: ConnectUserSummary
          entitlement: ConnectEntitlement
        }
    >(normalizedUrl, `/v1/auth/poll/${encodeURIComponent(pollId)}`, { method: 'GET' })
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
  throw new ConnectApiError('GitHub sign-in timed out in browser.', 'OAUTH_TIMEOUT')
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

export async function signOutFromConnect(): Promise<void> {
  const session = loadPersistedConnectSession()
  savePersistedConnectSession(null)
  if (!session) return
  try {
    await connectFetchJson(
      session.connectUrl,
      '/v1/auth/logout',
      { method: 'POST', body: '{}' },
      session.sessionToken
    )
  } catch {
    // Ignore network errors during logout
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

// ---------------------------------------------------------------------------
// Host-side calls (run over /ws across Tauri desktop, LAN, Tunnel, and E2EE
// relay, falling back to HTTP if /ws transport does not expose callHostWs).
// ---------------------------------------------------------------------------

export async function fetchHostConnectStatus(): Promise<ConnectLinkStatus | null> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    try {
      return await transport.callHostWs<ConnectLinkStatus>('connect.status', {})
    } catch {
      // Fall through to HTTP if applicable
    }
  }
  const res = await getJson<ConnectLinkStatus>('/connect/status')
  return res.success ? res.data : null
}

export async function linkThisHostToConnect(input: {
  sessionToken: string
  connectUrl?: string
  displayName?: string
  e2eeOnly?: boolean
  workspaceRoot?: string
}): Promise<ConnectLinkStatus> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<ConnectLinkStatus>('connect.link', input)
  }
  const res = await postJsonOnce<ConnectLinkStatus>('/connect/link', input)
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'LINK_FAILED')
  return res.data
}

export async function unlinkThisHostFromConnect(): Promise<ConnectLinkStatus> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<ConnectLinkStatus>('connect.unlink', {})
  }
  const res = await postJsonOnce<ConnectLinkStatus>('/connect/unlink', {})
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'UNLINK_FAILED')
  return res.data
}

export async function updateThisHostConnectSettings(input: {
  displayName?: string
  e2eeOnly?: boolean
  workspaceRoot?: string
  connectUrl?: string
}): Promise<ConnectLinkStatus> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<ConnectLinkStatus>('connect.settings', input)
  }
  const res = await postJsonOnce<ConnectLinkStatus>('/connect/settings', input)
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'SETTINGS_FAILED')
  return res.data
}

export async function fetchActiveHostGithubRepos(): Promise<GithubReposReply | null> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    try {
      return await transport.callHostWs<GithubReposReply>('connect.github_repos', {})
    } catch {
      return null
    }
  }
  const res = await postJsonOnce<GithubReposReply>('/github/repos', {})
  return res.success ? res.data : null
}

export async function ensureGithubRepoOnActiveHost(
  request: EnsureGithubRepoRequest
): Promise<EnsureGithubRepoReply> {
  const transport = getAcpTransport()
  if (transport.callHostWs) {
    return transport.callHostWs<EnsureGithubRepoReply>(
      'projects.ensure_repo',
      request as unknown as Record<string, unknown>
    )
  }
  const res = await postJsonOnce<EnsureGithubRepoReply>('/projects/ensure-repo', request)
  if (!res.success) throw new ConnectApiError(res.error, res.code ?? 'ENSURE_REPO_FAILED')
  return res.data
}
