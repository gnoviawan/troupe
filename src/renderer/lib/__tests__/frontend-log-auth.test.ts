import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  loadDeviceCredential: vi.fn(),
  listDeviceCredentialHostIds: vi.fn(),
  signDeviceChallenge: vi.fn(),
  flagDeviceTrustRefusal: vi.fn()
}))

vi.mock('../device-credential-store', () => ({
  loadDeviceCredential: mocks.loadDeviceCredential,
  saveDeviceCredential: vi.fn(async () => {}),
  clearDeviceCredential: vi.fn(async () => {}),
  listDeviceCredentialHostIds: mocks.listDeviceCredentialHostIds
}))

vi.mock('../device-credential', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../device-credential')>()),
  signDeviceChallenge: mocks.signDeviceChallenge
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

vi.mock('../tauri-runtime', () => ({
  isTauriContext: vi.fn(() => false),
  cleanupTauriListener: vi.fn()
}))

vi.mock('@/lib/web-auth-gate', () => ({
  flagDeviceAuthenticated: vi.fn(),
  flagDeviceTrustRefusal: mocks.flagDeviceTrustRefusal,
  flagDeviceWaiting: vi.fn(),
  flagWebAuthUnauthorized: vi.fn(),
  flagRemotePolicyOff: vi.fn(),
  getWebAuthGateState: () => ({ status: 'ok', submitting: false })
}))

import {
  __resetActiveRemoteRouteForTesting,
  RELAY_CONNECT_AUTH_HEADER,
  setActiveRemoteRoute
} from '../active-remote-route'
import { __resetDeviceSessionsForTesting } from '../device-session'
import { webServerLog } from '../web-server-api'

const CONNECT_SESSION_KEY = 'troupe.connect.session.v1'
const fetchMock = vi.fn<typeof fetch>()

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' }
  })
}

function frontendLogCalls(): Array<[RequestInfo | URL, RequestInit | undefined]> {
  return fetchMock.mock.calls.filter(([input]) => String(input).includes('/log/frontend-error'))
}

function mockHostFetch(logStatus = 200, logCode = 'UNAUTHORIZED'): void {
  fetchMock.mockImplementation(async (input) => {
    const url = String(input)
    if (url.endsWith('/api/auth/session/challenge')) {
      return jsonResponse({ hostId: 'host-1', nonce: 'nonce-1', expiresAt: Date.now() + 60_000 })
    }
    if (url.endsWith('/api/auth/session')) {
      return jsonResponse({ session: 'session-1', expiresAt: Date.now() + 300_000 })
    }
    if (url.includes('/log/frontend-error')) {
      return jsonResponse(
        logStatus === 200
          ? { success: true }
          : { success: false, error: 'Unauthorized', code: logCode },
        logStatus
      )
    }
    if (url.endsWith('/health')) {
      return jsonResponse({ status: 'ok' })
    }
    throw new Error(`unexpected fetch: ${url}`)
  })
}

describe('frontend log authentication', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
    vi.stubGlobal('indexedDB', {})
    localStorage.clear()
    __resetActiveRemoteRouteForTesting()
    __resetDeviceSessionsForTesting()
    mocks.listDeviceCredentialHostIds.mockResolvedValue(['host-1'])
    mocks.loadDeviceCredential.mockResolvedValue({
      deviceId: 'device-1',
      credential: 'cred-1',
      publicSpki: 'device-spki',
      hostPublicSpki: 'host-spki',
      privateKey: {}
    })
    mocks.signDeviceChallenge.mockResolvedValue('signature')
  })

  afterEach(() => {
    __resetActiveRemoteRouteForTesting()
    __resetDeviceSessionsForTesting()
    vi.unstubAllGlobals()
  })

  it('posts a frontend log with the minted device session bearer', async () => {
    mockHostFetch()

    await webServerLog.frontendError({ message: 'boom' })

    const calls = frontendLogCalls()
    expect(calls).toHaveLength(1)
    expect(calls[0]?.[1]?.headers).toMatchObject({ Authorization: 'Bearer session-1' })
    expect(JSON.parse(String(calls[0]?.[1]?.body))).toMatchObject({ client: 'react-web' })
  })

  it('mints the device session before the first frontend log post on a Connect relay', async () => {
    localStorage.setItem(
      CONNECT_SESSION_KEY,
      JSON.stringify({
        connectUrl: 'https://connect.usetroupe.dev',
        sessionToken: 'tcs_new',
        issuerPublicSpki: 'issuer',
        user: null
      })
    )
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://connect.usetroupe.dev', kind: 'relay' }
    })
    mockHostFetch()

    await webServerLog.frontendError({ message: 'boom' })

    const calls = frontendLogCalls()
    expect(calls).toHaveLength(1)
    expect(calls[0]?.[1]?.headers).toMatchObject({
      Authorization: 'Bearer session-1',
      [RELAY_CONNECT_AUTH_HEADER]: 'Bearer tcs_new'
    })
  })

  it('does not post a frontend log again when the log post itself answers 401', async () => {
    mockHostFetch(401)

    await expect(webServerLog.frontendError({ message: 'boom' })).rejects.toThrow('Unauthorized')

    expect(frontendLogCalls()).toHaveLength(1)
  })

  it('reports a device-trust 401 from the log post with the non-logging source', async () => {
    mockHostFetch(401, 'DEVICE_REVOKED')

    await expect(webServerLog.frontendError({ message: 'boom' })).rejects.toThrow('Unauthorized')

    expect(frontendLogCalls()).toHaveLength(1)
    expect(mocks.flagDeviceTrustRefusal).toHaveBeenCalledWith('DEVICE_REVOKED', 'frontend-log')
  })
})
