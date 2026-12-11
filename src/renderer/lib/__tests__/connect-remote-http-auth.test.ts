import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('../device-credential-store', () => ({
  loadDeviceCredential: vi.fn(async () => ({
    deviceId: 'device-1',
    credential: 'cred-1',
    publicSpki: 'device-spki',
    hostPublicSpki: 'host-spki'
  })),
  saveDeviceCredential: vi.fn(async () => {}),
  clearDeviceCredential: vi.fn(async () => {}),
  listStoredHostIds: vi.fn(async () => [])
}))
vi.mock('../device-credential', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../device-credential')>()),
  signDeviceChallenge: vi.fn(async () => 'signature')
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/web-auth-gate', () => ({
  flagDeviceAuthenticated: vi.fn(),
  flagDeviceWaiting: vi.fn(),
  flagWebAuthUnauthorized: vi.fn(),
  flagRemotePolicyOff: vi.fn(),
  getWebAuthGateState: () => ({ status: 'ok', submitting: false })
}))

import {
  __resetActiveRemoteRouteForTesting,
  getActiveRemoteAuthHeaders,
  RELAY_CONNECT_AUTH_HEADER,
  setActiveRemoteRoute
} from '../active-remote-route'
import { SESSION_EXCHANGE_TIMEOUT_MS } from '../device-session'
import { getJson } from '../ipc/http'
import { worktreeApi } from '../worktree-api'

const CONNECT_SESSION_KEY = 'troupe.connect.session.v1'

function storeConnectSession(connectUrl: string): void {
  localStorage.setItem(
    CONNECT_SESSION_KEY,
    JSON.stringify({ connectUrl, sessionToken: 'tcs_new', issuerPublicSpki: 'issuer', user: null })
  )
}

describe('Connect bearer on relay routes', () => {
  beforeEach(() => {
    __resetActiveRemoteRouteForTesting()
    localStorage.clear()
  })

  it('sends the Connect bearer to a relay on the issuer origin of the stored session', () => {
    storeConnectSession('https://connect.usetroupe.dev')
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'https://connect.usetroupe.dev', kind: 'relay' }
    })
    expect(getActiveRemoteAuthHeaders()[RELAY_CONNECT_AUTH_HEADER]).toBe('Bearer tcs_new')
  })

  it('omits the Connect bearer for a saved relay route on another issuer', () => {
    storeConnectSession('https://connect.usetroupe.dev')
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'https://old-connect.example', kind: 'relay' }
    })
    expect(getActiveRemoteAuthHeaders()).not.toHaveProperty(RELAY_CONNECT_AUTH_HEADER)
  })

  it('omits the Connect bearer when the stored issuer is missing or not https', () => {
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'http://connect.example', kind: 'relay' }
    })
    localStorage.setItem(CONNECT_SESSION_KEY, JSON.stringify({ sessionToken: 'tcs_new' }))
    expect(getActiveRemoteAuthHeaders()).not.toHaveProperty(RELAY_CONNECT_AUTH_HEADER)
    storeConnectSession('http://connect.example')
    expect(getActiveRemoteAuthHeaders()).not.toHaveProperty(RELAY_CONNECT_AUTH_HEADER)
  })

  it('never sends the Connect bearer to a direct route, even on the issuer origin', () => {
    storeConnectSession('https://connect.usetroupe.dev')
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'https://connect.usetroupe.dev', kind: 'tunnel' }
    })
    expect(getActiveRemoteAuthHeaders()).not.toHaveProperty(RELAY_CONNECT_AUTH_HEADER)
  })
})

describe('remote device-session exchange after a 401', () => {
  const fetchMock = vi.fn<typeof fetch>()

  beforeEach(() => {
    vi.useFakeTimers()
    __resetActiveRemoteRouteForTesting()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
    fetchMock.mockImplementation(async (input) => {
      const url = String(input)
      if (url.endsWith('/api/auth/session/challenge')) return new Promise<Response>(() => {})
      return new Response(JSON.stringify({ success: false, error: 'no', code: 'UNAUTHORIZED' }), {
        status: 401
      })
    })
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://host.example.ts.net', kind: 'tunnel' }
    })
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  const challengeCalls = () =>
    fetchMock.mock.calls.filter(([input]) => String(input).endsWith('/session/challenge')).length

  it('gives up on a stalled challenge at the exchange deadline and starts fresh next time', async () => {
    let settled = false
    const first = getJson('/fs/read').then((result) => {
      settled = true
      return result
    })
    await vi.advanceTimersByTimeAsync(SESSION_EXCHANGE_TIMEOUT_MS - 1)
    expect(settled).toBe(false)
    await vi.advanceTimersByTimeAsync(1)
    expect(await first).toMatchObject({ success: false, code: 'UNAUTHORIZED' })
    expect(challengeCalls()).toBe(1)

    const second = getJson('/fs/read')
    await vi.advanceTimersByTimeAsync(SESSION_EXCHANGE_TIMEOUT_MS)
    await second
    expect(challengeCalls()).toBe(2)
  })

  it('lets one caller abort its wait without cancelling the shared exchange for others', async () => {
    const controller = new AbortController()
    const aborted = getJson('/fs/read', controller.signal)
    let otherSettled = false
    const other = getJson('/fs/list').then((result) => {
      otherSettled = true
      return result
    })
    await vi.advanceTimersByTimeAsync(0)
    expect(challengeCalls()).toBe(1)

    controller.abort()
    expect(await aborted).toMatchObject({ success: false, code: 'NETWORK_ERROR' })
    await vi.advanceTimersByTimeAsync(0)
    expect(otherSettled).toBe(false)

    await vi.advanceTimersByTimeAsync(SESSION_EXCHANGE_TIMEOUT_MS)
    expect(await other).toMatchObject({ success: false, code: 'UNAUTHORIZED' })
    expect(challengeCalls()).toBe(1)
  })
})

describe('workspace HTTP on an E2EE-only relay', () => {
  const fetchMock = vi.fn<typeof fetch>()
  const readCalls = () =>
    fetchMock.mock.calls.filter(([input]) => String(input).includes('/fs/read')).length

  function adoptRelay(healthStatus: number, healthBody: unknown): void {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input)
      if (url.endsWith('/health')) {
        return new Response(JSON.stringify(healthBody), { status: healthStatus })
      }
      return new Response(JSON.stringify({ success: true, data: 'contents' }), { status: 200 })
    })
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://connect.example', kind: 'relay' }
    })
  }

  beforeEach(() => {
    __resetActiveRemoteRouteForTesting()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
  })

  afterEach(() => {
    __resetActiveRemoteRouteForTesting()
    vi.unstubAllGlobals()
  })

  it('never sends a file read to a relay that refuses plaintext HTTP and reports E2EE_ONLY', async () => {
    adoptRelay(403, { success: false, code: 'E2EE_ONLY', error: 'E2EE only' })
    expect(await getJson('/fs/read?path=secret.txt')).toMatchObject({
      success: false,
      code: 'E2EE_ONLY'
    })
    expect(await getJson('/fs/read?path=other.txt')).toMatchObject({ code: 'E2EE_ONLY' })
    expect(readCalls()).toBe(0)
  })

  // Adopting a route also primes the server capability with its own `/health`
  // fetch; count only the ones made once requests start.
  let healthBaseline = 0
  const markHealthBaseline = () => {
    healthBaseline = fetchMock.mock.calls.filter(([i]) => String(i).endsWith('/health')).length
  }
  const healthCalls = () =>
    fetchMock.mock.calls.filter(([input]) => String(input).endsWith('/health')).length -
    healthBaseline

  it('probes once when /health answers a non-ok status that is not E2EE_ONLY', async () => {
    adoptRelay(503, { success: false, code: 'HOST_OFFLINE' })
    markHealthBaseline()
    await getJson('/fs/read?path=a.txt')
    await getJson('/fs/read?path=b.txt')
    await getJson('/fs/read?path=c.txt')
    expect(healthCalls()).toBe(1)
    expect(readCalls()).toBe(3)
  })

  it('treats a 403 without E2EE_ONLY as forwarded and probes once', async () => {
    adoptRelay(403, { success: false, code: 'FORBIDDEN' })
    markHealthBaseline()
    await getJson('/fs/read?path=a.txt')
    await getJson('/fs/read?path=b.txt')
    expect(healthCalls()).toBe(1)
    expect(readCalls()).toBe(2)
  })

  it('backs off the probe after a network error instead of probing before every request', async () => {
    fetchMock.mockImplementation(async (input) => {
      if (String(input).endsWith('/health')) throw new TypeError('network down')
      return new Response(JSON.stringify({ success: true, data: 'contents' }), { status: 200 })
    })
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://connect.example', kind: 'relay' }
    })
    markHealthBaseline()
    await getJson('/fs/read?path=a.txt')
    await getJson('/fs/read?path=b.txt')
    await getJson('/fs/read?path=c.txt')
    expect(healthCalls()).toBe(1)
    expect(readCalls()).toBe(3)
  })

  it('never sends a streamed worktree create to an E2EE-only relay', async () => {
    adoptRelay(403, { success: false, code: 'E2EE_ONLY', error: 'E2EE only' })
    const onProgress = vi.fn()
    const result = await worktreeApi.create({
      projectPath: '/project',
      name: 'wt',
      branch: 'chat/wt',
      isNewBranch: true,
      progressId: 'prog-1',
      onProgress
    })
    expect(result).toMatchObject({ success: false, code: 'E2EE_ONLY' })
    expect(
      fetchMock.mock.calls.filter(([input]) => String(input).includes('/worktree/create'))
    ).toHaveLength(0)
  })

  it('sends file reads to a relay that forwards plaintext HTTP', async () => {
    adoptRelay(200, { status: 'ok' })
    expect(await getJson('/fs/read?path=a.txt')).toEqual({ success: true, data: 'contents' })
    expect(readCalls()).toBe(1)
  })
})
