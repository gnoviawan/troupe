/**
 * Desktop transport for the Connect control plane (#2806): the Tauri webview's
 * CSP blocks `fetch` to the Connect origin, so every Connect request goes
 * through the host `connect_http_request` command there, while web keeps `fetch`.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { mockInvoke, mockIsTauriContext, mockFetch, logFrontendError } = vi.hoisted(() => ({
  mockInvoke: vi.fn(),
  mockIsTauriContext: vi.fn(() => true),
  mockFetch: vi.fn(),
  logFrontendError: vi.fn(async () => {})
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mockInvoke }))
vi.mock('@/lib/tauri-context', () => ({ isTauriContext: mockIsTauriContext }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: mockIsTauriContext }))
vi.mock('@/lib/log-api', () => ({ logFrontendError }))

import {
  ConnectApiError,
  fetchConnectFleet,
  pollDesktopGithubSignIn,
  requestConnectEnrollmentGrant,
  savePersistedConnectSession,
  signOutFromConnect,
  startDesktopGithubSignInPoll
} from './client'

const CONNECT = 'https://connect.example.test'
const session = {
  connectUrl: CONNECT,
  sessionToken: 'tcs_secret',
  issuerPublicSpki: '',
  user: null
}

function hostReply(status: number, body: unknown) {
  return {
    success: true,
    data: {
      status,
      headers: { 'content-type': 'application/json' },
      body: typeof body === 'string' ? body : JSON.stringify(body)
    }
  }
}

function lastRequest(): Record<string, unknown> {
  const call = mockInvoke.mock.calls.at(-1)
  expect(call?.[0]).toBe('connect_http_request')
  return (call?.[1] as { request: Record<string, unknown> }).request
}

beforeEach(() => {
  vi.clearAllMocks()
  mockIsTauriContext.mockReturnValue(true)
  vi.stubGlobal('fetch', mockFetch)
  mockFetch.mockRejectedValue(new TypeError('Failed to fetch'))
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  savePersistedConnectSession(null)
})

describe('Connect client on the Tauri desktop', () => {
  it('creates the GitHub sign-in poll through the host, not fetch', async () => {
    mockInvoke.mockResolvedValueOnce(
      hostReply(201, {
        pollId: 'p1',
        pollSecret: 'ps',
        startTicket: 't1',
        expiresAtMs: 123
      })
    )
    const created = await startDesktopGithubSignInPoll(CONNECT)
    expect(mockFetch).not.toHaveBeenCalled()
    const request = lastRequest()
    expect(request).toMatchObject({
      connectUrl: CONNECT,
      path: '/v1/auth/poll',
      method: 'POST',
      body: '{}',
      headers: { 'Content-Type': 'application/json' }
    })
    // The host deadline outlives the caller's so the caller's timeout decides.
    expect(request.timeoutMs).toBeGreaterThanOrEqual(15_000)
    expect(created.pollId).toBe('p1')
    expect(created.pollSecret).toBe('ps')
    expect(created.startUrl).toContain('poll_ticket=t1')
  })

  it('sends the poll secret header when polling', async () => {
    vi.useFakeTimers()
    mockInvoke.mockResolvedValueOnce(
      hostReply(200, {
        status: 'authenticated',
        sessionToken: 'tcs_new',
        issuerPublicSpki: 'spki',
        user: { githubUserId: 1, githubLogin: 'me', avatarUrl: null },
        entitlement: { plan: 'free', maxHosts: 3, activeHosts: 0 }
      })
    )
    const pending = pollDesktopGithubSignIn(CONNECT, 'p/1', 'ps', 60_000, 10)
    await vi.advanceTimersByTimeAsync(20)
    const result = await pending
    expect(result.session.sessionToken).toBe('tcs_new')
    expect(lastRequest()).toMatchObject({
      path: '/v1/auth/poll/p%2F1',
      method: 'GET',
      headers: { 'Content-Type': 'application/json', 'X-Troupe-Poll-Secret': 'ps' }
    })
    expect(mockFetch).not.toHaveBeenCalled()
  })

  it('maps an HTTP error reply to ConnectApiError with the server code', async () => {
    savePersistedConnectSession(session)
    mockInvoke.mockResolvedValueOnce(
      hostReply(401, { error: 'Session expired', code: 'SESSION_EXPIRED' })
    )
    const err = await fetchConnectFleet(session).catch((e: unknown) => e)
    expect(err).toBeInstanceOf(ConnectApiError)
    expect(err).toMatchObject({ code: 'SESSION_EXPIRED', status: 401, message: 'Session expired' })
    expect(lastRequest()).toMatchObject({
      path: '/v1/fleet',
      method: 'GET',
      headers: { Authorization: 'Bearer tcs_secret' }
    })
  })

  it('surfaces a host transport failure as ConnectApiError', async () => {
    mockInvoke.mockResolvedValueOnce({
      success: false,
      error: 'Could not connect to Troupe Connect',
      code: 'CONNECT_HTTP_NETWORK'
    })
    const err = await startDesktopGithubSignInPoll(CONNECT).catch((e: unknown) => e)
    expect(err).toBeInstanceOf(ConnectApiError)
    expect(err).toMatchObject({
      code: 'CONNECT_HTTP_NETWORK',
      message: 'Could not connect to Troupe Connect'
    })
  })

  it('keeps the caller deadline when the host never answers', async () => {
    mockInvoke.mockReturnValueOnce(new Promise(() => {}))
    const err = await startDesktopGithubSignInPoll(CONNECT, 20).catch((e: unknown) => e)
    expect(err).toMatchObject({ code: 'OAUTH_SETUP_TIMEOUT' })
  })

  it('revokes the session on logout through the host', async () => {
    savePersistedConnectSession(session)
    mockInvoke.mockResolvedValueOnce(hostReply(200, { ok: true }))
    await signOutFromConnect()
    expect(lastRequest()).toMatchObject({
      connectUrl: CONNECT,
      path: '/v1/auth/logout',
      method: 'POST',
      headers: { Authorization: 'Bearer tcs_secret' }
    })
    expect(mockFetch).not.toHaveBeenCalled()
    expect(logFrontendError).not.toHaveBeenCalled()
  })

  it('mints an enrollment grant through the host with the DPoP header', async () => {
    savePersistedConnectSession(session)
    const keys = (await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
      'sign',
      'verify'
    ])) as CryptoKeyPair
    mockInvoke.mockResolvedValueOnce(hostReply(200, { connectGrant: 'grant-1' }))
    const grant = await requestConnectEnrollmentGrant(
      { privateKey: keys.privateKey, publicSpki: 'spki' } as never,
      'host-1'
    )
    expect(grant).toBe('grant-1')
    const request = lastRequest()
    expect(request).toMatchObject({
      path: '/v1/grants',
      method: 'POST',
      body: JSON.stringify({ hostId: 'host-1' })
    })
    const headers = request.headers as Record<string, string>
    expect(headers.Authorization).toBe('Bearer tcs_secret')
    expect(headers['X-Troupe-Dpop']).toMatch(/^[\w-]+\.[\w-]+$/)
    expect(mockFetch).not.toHaveBeenCalled()
  })
})

describe('Connect client on the web', () => {
  it('keeps using fetch', async () => {
    mockIsTauriContext.mockReturnValue(false)
    mockFetch.mockResolvedValueOnce(
      new Response(
        JSON.stringify({ pollId: 'p1', pollSecret: 'ps', startTicket: 't1', expiresAtMs: 1 }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    )
    await startDesktopGithubSignInPoll(CONNECT)
    expect(mockInvoke).not.toHaveBeenCalled()
    expect(mockFetch).toHaveBeenCalledWith(
      `${CONNECT}/v1/auth/poll`,
      expect.objectContaining({ method: 'POST' })
    )
  })
})
