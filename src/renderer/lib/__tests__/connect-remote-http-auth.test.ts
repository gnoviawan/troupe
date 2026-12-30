import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// `enrolled.value = false` models a device whose `/ws` enrollment has not landed yet.
const enrolled = vi.hoisted(() => ({ value: true }))

vi.mock('../device-credential-store', () => ({
  loadDeviceCredential: vi.fn(async () =>
    enrolled.value
      ? {
          deviceId: 'device-1',
          credential: 'cred-1',
          publicSpki: 'device-spki',
          hostPublicSpki: 'host-spki'
        }
      : undefined
  ),
  saveDeviceCredential: vi.fn(async () => {}),
  clearDeviceCredential: vi.fn(async () => {}),
  listStoredHostIds: vi.fn(async () => [])
}))
vi.mock('../device-credential', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../device-credential')>()),
  signDeviceChallenge: vi.fn(async () => 'signature')
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
// A transport without a socket call: these cover the plaintext gate alone
// (`connect-e2ee-socket-http.test.ts` covers workspace HTTP over the socket).
vi.mock('../acp-transport', () => ({ getAcpTransport: () => ({}) }))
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
import {
  __resetDeviceSessionsForTesting,
  SESSION_EXCHANGE_TIMEOUT_MS,
  trackDeviceHandshake
} from '../device-session'
import { getJson, RELAY_ADMISSION_UNKNOWN_CODE } from '../ipc/http'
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

describe('remote device-session exchange that cannot finish', () => {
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

  it.each([
    ['a 403 without E2EE_ONLY', 403, { success: false, code: 'FORBIDDEN' }],
    ['a relay 5xx', 503, { success: false, code: 'HOST_OFFLINE' }],
    ['an unreadable 403', 403, 'not json']
  ])('sends no workspace body while admission is unknown after %s, probing once', async (_label, status, body) => {
    adoptRelay(status, body)
    markHealthBaseline()
    for (const path of ['a.txt', 'b.txt', 'c.txt']) {
      expect(await getJson(`/fs/read?path=${path}`)).toMatchObject({
        success: false,
        code: RELAY_ADMISSION_UNKNOWN_CODE
      })
    }
    expect(healthCalls()).toBe(1)
    expect(readCalls()).toBe(0)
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
    for (const path of ['a.txt', 'b.txt', 'c.txt']) {
      expect(await getJson(`/fs/read?path=${path}`)).toMatchObject({
        code: RELAY_ADMISSION_UNKNOWN_CODE
      })
    }
    expect(healthCalls()).toBe(1)
    expect(readCalls()).toBe(0)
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

describe('remote HTTP bound to one route snapshot', () => {
  const fetchMock = vi.fn<typeof fetch>()
  const calls = (part: string) =>
    fetchMock.mock.calls.filter(([input]) => String(input).includes(part)).map(([i]) => String(i))

  beforeEach(() => {
    __resetActiveRemoteRouteForTesting()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
    localStorage.clear()
  })

  afterEach(() => {
    __resetActiveRemoteRouteForTesting()
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('sends nothing and reports ROUTE_CHANGED when another route is adopted during the relay check', async () => {
    // The relay check and the capability refresh both probe /health.
    const healthAnswers: Array<(res: Response) => void> = []
    fetchMock.mockImplementation(async (input) => {
      const url = String(input)
      if (url === 'https://connect.example/v1/relay/host-1/health') {
        return new Promise<Response>((resolve) => {
          healthAnswers.push(resolve)
        })
      }
      if (url.endsWith('/health')) return new Promise<Response>(() => {})
      return new Response(JSON.stringify({ success: true, data: 'contents' }), { status: 200 })
    })
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://connect.example', kind: 'relay' }
    })
    const pending = getJson('/fs/read?path=a.txt')
    await vi.waitFor(() => expect(calls('/v1/relay/host-1/health')).toHaveLength(2))
    setActiveRemoteRoute({
      hostId: 'host-2',
      hostPublicSpki: 'host-spki-2',
      route: { url: 'https://host-2.example.ts.net', kind: 'tunnel' }
    })
    for (const answer of healthAnswers) {
      answer(new Response(JSON.stringify({ ok: true }), { status: 200 }))
    }
    expect(await pending).toMatchObject({ success: false, code: 'ROUTE_CHANGED' })
    expect(calls('/fs/read')).toHaveLength(0)
  })

  it('does not join or publish a device-session exchange started for another route', async () => {
    let answerChallengeA: (res: Response) => void = () => {}
    fetchMock.mockImplementation(async (input) => {
      const url = String(input)
      if (url === 'https://a.example/api/auth/session/challenge') {
        return new Promise<Response>((resolve) => {
          answerChallengeA = resolve
        })
      }
      if (url === 'https://b.example/api/auth/session/challenge') {
        return new Promise<Response>(() => {})
      }
      if (url === 'https://a.example/api/auth/session') {
        return new Response(JSON.stringify({ session: 'sess-a', expiresAt: Date.now() + 600_000 }))
      }
      if (url.endsWith('/health')) return new Promise<Response>(() => {})
      return new Response(JSON.stringify({ success: false, error: 'no', code: 'UNAUTHORIZED' }), {
        status: 401
      })
    })
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://a.example', kind: 'tunnel' }
    })
    void getJson('/fs/read')
    await vi.waitFor(() => expect(calls('a.example/api/auth/session/challenge')).toHaveLength(1))

    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://b.example', kind: 'tunnel' }
    })
    void getJson('/fs/list')
    await vi.waitFor(() => expect(calls('b.example/api/auth/session/challenge')).toHaveLength(1))

    answerChallengeA(
      new Response(JSON.stringify({ nonce: 'n', expiresAt: Date.now() + 60_000 }), { status: 200 })
    )
    await vi.waitFor(() => expect(calls('a.example/api/auth/session')).toHaveLength(2))
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(getActiveRemoteAuthHeaders().Authorization).toBeUndefined()
  })

  function relayWith(answer: { health: () => Response; read: () => Response }): void {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input)
      if (url.endsWith('/health')) return answer.health()
      return answer.read()
    })
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://connect.example', kind: 'relay' }
    })
  }
  const e2eeOnly = () =>
    new Response(JSON.stringify({ success: false, code: 'E2EE_ONLY', error: 'E2EE only' }), {
      status: 403
    })
  const ok = () =>
    new Response(JSON.stringify({ success: true, data: 'contents' }), { status: 200 })

  it('re-checks an allowed relay verdict so E2EE-only turned on later keeps workspace HTTP local', async () => {
    vi.useFakeTimers()
    let e2ee = false
    relayWith({ health: () => (e2ee ? e2eeOnly() : ok()), read: ok })
    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({ success: true })
    expect(calls('/fs/read')).toHaveLength(1)

    e2ee = true
    await vi.advanceTimersByTimeAsync(31_000)
    expect(await getJson('/fs/read?path=b.txt')).toMatchObject({ code: 'E2EE_ONLY' })
    expect(calls('/fs/read')).toHaveLength(1)
  })

  it('stops sending once a real request is refused as E2EE_ONLY', async () => {
    relayWith({ health: ok, read: e2eeOnly })
    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({ code: 'E2EE_ONLY' })
    expect(await getJson('/fs/read?path=b.txt')).toMatchObject({ code: 'E2EE_ONLY' })
    expect(calls('/fs/read')).toHaveLength(1)
  })
})

describe('remote HTTP sends a device session first', () => {
  const fetchMock = vi.fn<typeof fetch>()
  const apiAuth: Array<string | undefined> = []
  const challengeCalls = () =>
    fetchMock.mock.calls.filter(([input]) => String(input).endsWith('/session/challenge')).length

  beforeEach(() => {
    __resetActiveRemoteRouteForTesting()
    __resetDeviceSessionsForTesting()
    enrolled.value = true
    apiAuth.length = 0
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input)
      if (url.endsWith('/health')) return new Response(JSON.stringify({ ok: true }))
      if (url.endsWith('/api/auth/session/challenge')) {
        return new Response(
          JSON.stringify({ hostId: 'host-1', nonce: 'n-1', expiresAt: Date.now() + 30_000 })
        )
      }
      if (url.endsWith('/api/auth/session')) {
        return new Response(
          JSON.stringify({ session: 'remote-sess-1', expiresAt: Date.now() + 300_000 })
        )
      }
      const authorization = (init?.headers as Record<string, string> | undefined)?.Authorization
      apiAuth.push(authorization)
      if (!authorization) {
        return new Response(JSON.stringify({ success: false, error: 'no', code: 'UNAUTHORIZED' }), {
          status: 401
        })
      }
      return new Response(JSON.stringify({ success: true, data: [] }))
    })
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://host.example.ts.net', kind: 'tunnel' }
    })
  })

  afterEach(() => {
    __resetActiveRemoteRouteForTesting()
    __resetDeviceSessionsForTesting()
    enrolled.value = true
    vi.unstubAllGlobals()
  })

  it('waits for the /ws handshake that enrolls the device, then sends the first request with a session', async () => {
    enrolled.value = false
    let finishHandshake: () => void = () => {}
    trackDeviceHandshake(
      new Promise<void>((resolve) => {
        finishHandshake = resolve
      })
    )

    const pending = worktreeApi.list('/repo')
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(apiAuth).toEqual([])

    enrolled.value = true
    finishHandshake()
    expect(await pending).toMatchObject({ success: true })
    expect(apiAuth).toEqual(['Bearer remote-sess-1'])
  })

  it('re-mints after a 401 when the device enrolled after the request went out unauthenticated', async () => {
    // No handshake tracked yet: the request starts a tick before the /ws connect registers.
    enrolled.value = false
    const api = fetchMock.getMockImplementation()
    fetchMock.mockImplementation(async (input, init) => {
      const res = await api?.(input, init)
      if (res?.status === 401) enrolled.value = true
      return res as Response
    })

    expect(await worktreeApi.list('/repo')).toMatchObject({ success: true })
    expect(apiAuth).toEqual([undefined, 'Bearer remote-sess-1'])
    expect(challengeCalls()).toBe(1)
  })

  it('re-mints after a 401 when the pre-send challenge hit a transient relay error', async () => {
    const api = fetchMock.getMockImplementation()
    let challengeFailures = 1
    fetchMock.mockImplementation(async (input, init) => {
      if (String(input).endsWith('/api/auth/session/challenge') && challengeFailures > 0) {
        challengeFailures -= 1
        return new Response('bad gateway', { status: 502 })
      }
      return (await api?.(input, init)) as Response
    })

    expect(await getJson('/server/config')).toMatchObject({ success: true })
    expect(apiAuth).toEqual([undefined, 'Bearer remote-sess-1'])
    expect(challengeCalls()).toBe(2)
  })

  it('mints a session before the first request instead of after a credential=none 401', async () => {
    expect(await getJson('/server/config')).toMatchObject({ success: true })
    expect(apiAuth).toEqual(['Bearer remote-sess-1'])
    expect(challengeCalls()).toBe(1)
  })
})
