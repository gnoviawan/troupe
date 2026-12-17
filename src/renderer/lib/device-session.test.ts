import { webcrypto } from 'node:crypto'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const credentialRecords = vi.hoisted(() => new Map<string, unknown>())

vi.mock('./device-credential-store', () => ({
  loadDeviceCredential: vi.fn(async (hostId: string) => credentialRecords.get(hostId)),
  saveDeviceCredential: vi.fn(async (hostId: string, record: unknown) => {
    credentialRecords.set(hostId, record)
  }),
  clearDeviceCredential: vi.fn(async (hostId: string) => {
    credentialRecords.delete(hostId)
  }),
  listDeviceCredentialHostIds: vi.fn(async () => Array.from(credentialRecords.keys()))
}))

vi.mock('./log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

vi.mock('./tauri-runtime', () => ({
  isTauriContext: () => false
}))

import { probeHostHealth } from './acp-transport/host-offline'
import { __resetActiveHostRouteForTesting, setActiveHostBaseUrl } from './active-host-base'
import { type DeviceCredential, deviceDigest } from './device-credential'
import {
  __resetDeviceSessionsForTesting,
  clearDeviceSession,
  DEVICE_HANDSHAKE_WAIT_MS,
  deviceFetch,
  getCachedDeviceSession,
  getDeviceSession,
  handleDeviceSessionRefusal,
  SESSION_EXCHANGE_TIMEOUT_MS,
  trackDeviceHandshake
} from './device-session'
import { __resetHostAuthenticationForTesting, setActiveHostId } from './host-context'
import { getJson, postJsonOnce } from './ipc/http'
import {
  _resetWebAuthGateForTesting,
  checkWebAuthGate,
  getWebAuthGateState,
  retryWebAuthGate,
  submitWebAuthToken
} from './web-auth-gate'
import { clearWebAuthToken, setWebAuthToken } from './web-auth-token'

function b64urlToBytes(value: string): Uint8Array {
  return Uint8Array.from(Buffer.from(value, 'base64url'))
}

function bytesToB64url(bytes: ArrayBuffer): string {
  return Buffer.from(new Uint8Array(bytes)).toString('base64url')
}

async function seedCredential(
  hostId: string,
  deviceId: string,
  credential: string,
  hostPublicSpki = 'aG9zdC1zcGtp'
): Promise<DeviceCredential & { publicKey: CryptoKey }> {
  const pair = await webcrypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
    'sign',
    'verify'
  ])
  const publicSpki = bytesToB64url(await webcrypto.subtle.exportKey('spki', pair.publicKey))
  const record: DeviceCredential = {
    privateKey: pair.privateKey,
    publicSpki,
    hostPublicSpki,
    credential,
    deviceId
  }
  credentialRecords.set(hostId, record)
  return { ...record, publicKey: pair.publicKey }
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' }
  })
}

describe('device-session', () => {
  const fetchMock = vi.fn()

  beforeEach(() => {
    vi.clearAllMocks()
    fetchMock.mockReset()
    vi.stubGlobal('crypto', webcrypto)
    vi.stubGlobal('indexedDB', { open: vi.fn() })
    vi.stubGlobal('fetch', fetchMock)
    credentialRecords.clear()
    __resetDeviceSessionsForTesting()
    __resetHostAuthenticationForTesting()
    _resetWebAuthGateForTesting()
    clearWebAuthToken()
    window.localStorage.clear()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
    __resetDeviceSessionsForTesting()
    __resetHostAuthenticationForTesting()
    _resetWebAuthGateForTesting()
    clearWebAuthToken()
  })

  it('returns null without fetching when no device credential exists', async () => {
    setActiveHostId('host-a')
    expect(await getDeviceSession()).toBeNull()
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('returns null without fetching when activeHostId is local and credential store is empty', async () => {
    expect(await getDeviceSession()).toBeNull()
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('exchanges a signed troupe-http-auth-v1 challenge for a session and verifies the ECDSA signature', async () => {
    const seeded = await seedCredential('host-a', 'dev-1', 'cred-secret-1')
    setActiveHostId('host-a')
    const now = Date.now()

    fetchMock
      .mockResolvedValueOnce(
        jsonResponse({ hostId: 'host-a', nonce: 'http-nonce-1', expiresAt: now + 30_000 })
      )
      .mockImplementationOnce(async (_url: string, init?: RequestInit) => {
        const body = JSON.parse(String(init?.body)) as {
          deviceId: string
          credential: string
          publicSpki: string
          signature: string
          nonce: string
        }
        expect(body.deviceId).toBe('dev-1')
        expect(body.credential).toBe('cred-secret-1')
        expect(body.publicSpki).toBe(seeded.publicSpki)
        expect(body.nonce).toBe('http-nonce-1')
        const expectedTranscript = [
          'troupe-http-auth-v1',
          'host-a',
          'http',
          'http-nonce-1',
          await deviceDigest('cred-secret-1'),
          await deviceDigest(seeded.publicSpki)
        ].join('\n')
        const sigBytes = b64urlToBytes(body.signature)
        expect(sigBytes).toHaveLength(64)
        const verified = await webcrypto.subtle.verify(
          { name: 'ECDSA', hash: 'SHA-256' },
          seeded.publicKey,
          sigBytes,
          new TextEncoder().encode(expectedTranscript)
        )
        expect(verified).toBe(true)
        return jsonResponse({ session: 'session-bearer-1', expiresAt: now + 300_000 })
      })

    expect(await getDeviceSession()).toBe('session-bearer-1')
    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(fetchMock.mock.calls[0][0]).toBe(`${window.location.origin}/api/auth/session/challenge`)
    expect(fetchMock.mock.calls[1][0]).toBe(`${window.location.origin}/api/auth/session`)
  })

  it('reuses a cached session within expiry and refreshes proactively before expiry', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(1_000_000)
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')

    let counter = 0
    fetchMock.mockImplementation(async (url: string) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        counter += 1
        return jsonResponse({
          hostId: 'host-a',
          nonce: `nonce-${counter}`,
          expiresAt: Date.now() + 30_000
        })
      }
      return jsonResponse({
        session: `session-${counter}`,
        expiresAt: Date.now() + 300_000
      })
    })

    expect(await getDeviceSession()).toBe('session-1')
    expect(fetchMock).toHaveBeenCalledTimes(2)

    // Still well within 5-minute TTL (260s elapsed; 30s lead margin is at 270s)
    vi.advanceTimersByTime(260_000)
    expect(await getDeviceSession()).toBe('session-1')
    expect(fetchMock).toHaveBeenCalledTimes(2)

    // Inside the 30s pre-expiry refresh window (270s elapsed) -> refreshes
    vi.advanceTimersByTime(10_000)
    expect(await getDeviceSession()).toBe('session-2')
    expect(fetchMock).toHaveBeenCalledTimes(4)

    // After full expiry -> refreshes again
    vi.advanceTimersByTime(301_000)
    expect(await getDeviceSession()).toBe('session-3')
    expect(fetchMock).toHaveBeenCalledTimes(6)
  })

  it('dedupes concurrent session refreshes into a single exchange', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    const now = Date.now()

    let releaseChallenge: ((res: Response) => void) | null = null
    fetchMock
      .mockImplementationOnce(
        () =>
          new Promise<Response>((resolve) => {
            releaseChallenge = resolve
          })
      )
      .mockResolvedValueOnce(jsonResponse({ session: 'shared-session', expiresAt: now + 300_000 }))

    const [p1, p2, p3] = [getDeviceSession(), getDeviceSession(), getDeviceSession()]
    await vi.waitFor(() => expect(releaseChallenge).not.toBeNull())
    releaseChallenge?.(
      jsonResponse({ hostId: 'host-a', nonce: 'deduped-nonce', expiresAt: now + 30_000 })
    )

    expect(await Promise.all([p1, p2, p3])).toEqual([
      'shared-session',
      'shared-session',
      'shared-session'
    ])
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('caches sessions independently per host', async () => {
    await seedCredential('host-a', 'dev-a', 'cred-a')
    await seedCredential('host-b', 'dev-b', 'cred-b')
    const now = Date.now()

    fetchMock.mockImplementation(async (url: string, init?: RequestInit) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        const hostId = fetchMock.mock.calls.length <= 2 ? 'host-a' : 'host-b'
        return jsonResponse({ hostId, nonce: `nonce-${hostId}`, expiresAt: now + 30_000 })
      }
      const body = JSON.parse(String(init?.body)) as { deviceId: string }
      return jsonResponse({ session: `sess-${body.deviceId}`, expiresAt: now + 300_000 })
    })

    setActiveHostId('host-a')
    expect(await getDeviceSession()).toBe('sess-dev-a')
    setActiveHostId('host-b')
    expect(await getDeviceSession()).toBe('sess-dev-b')
    setActiveHostId('host-a')
    expect(await getDeviceSession()).toBe('sess-dev-a')
    expect(fetchMock).toHaveBeenCalledTimes(4)
  })

  it('sends Bearer <session> and never the shared token when a device credential exists, refreshing once on 401', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    const now = Date.now()
    let sessionNum = 0
    const apiAuthHeaders: Array<string | undefined> = []

    fetchMock.mockImplementation(async (url: string, init?: RequestInit) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        sessionNum += 1
        return jsonResponse({ hostId: 'host-a', nonce: `n-${sessionNum}`, expiresAt: now + 30_000 })
      }
      if (url.endsWith('/api/auth/session')) {
        return jsonResponse({ session: `device-sess-${sessionNum}`, expiresAt: now + 300_000 })
      }
      const auth = (init?.headers as Record<string, string> | undefined)?.Authorization
      apiAuthHeaders.push(auth)
      if (auth === 'Bearer device-sess-1') {
        return jsonResponse({ success: false, code: 'AUTH_EXPIRED', error: 'AUTH_EXPIRED' }, 401)
      }
      return jsonResponse({ success: true, data: { ok: true } })
    })

    const res = await deviceFetch(`${window.location.origin}/projects`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    expect(res.ok).toBe(true)
    expect(apiAuthHeaders).toEqual(['Bearer device-sess-1', 'Bearer device-sess-2'])
    for (const [, init] of fetchMock.mock.calls) {
      const headers = (init as RequestInit | undefined)?.headers as
        | Record<string, string>
        | undefined
      expect(headers?.Authorization).not.toBe('Bearer legacy-shared-token')
    }
  })

  it('refreshes at most once on repeated 401 responses', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    const now = Date.now()
    let sessionNum = 0
    let apiCalls = 0

    fetchMock.mockImplementation(async (url: string) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        sessionNum += 1
        return jsonResponse({ hostId: 'host-a', nonce: `n-${sessionNum}`, expiresAt: now + 30_000 })
      }
      if (url.endsWith('/api/auth/session')) {
        return jsonResponse({ session: `device-sess-${sessionNum}`, expiresAt: now + 300_000 })
      }
      apiCalls += 1
      return jsonResponse({ success: false, code: 'UNAUTHORIZED', error: 'Unauthorized' }, 401)
    })

    const res = await deviceFetch(`${window.location.origin}/projects`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    expect(res.status).toBe(401)
    expect(apiCalls).toBe(2)
    expect(sessionNum).toBe(2)
  })

  it('falls back to the shared token when no device credential exists', async () => {
    setWebAuthToken('legacy-shared-token')
    fetchMock.mockResolvedValueOnce(jsonResponse({ success: true, data: [] }))

    const res = await deviceFetch(`${window.location.origin}/projects`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    expect(res.ok).toBe(true)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(fetchMock).toHaveBeenCalledWith(`${window.location.origin}/projects`, {
      method: 'GET',
      headers: { Authorization: 'Bearer legacy-shared-token' }
    })
  })

  it('waits for an in-flight /ws handshake that enrolls the device, then sends a session instead of no credential', async () => {
    setActiveHostId('host-a')
    const now = Date.now()
    const apiAuthHeaders: Array<string | undefined> = []
    fetchMock.mockImplementation(async (url: string, init?: RequestInit) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        return jsonResponse({ hostId: 'host-a', nonce: 'n-1', expiresAt: now + 30_000 })
      }
      if (url.endsWith('/api/auth/session')) {
        return jsonResponse({ session: 'device-sess-1', expiresAt: now + 300_000 })
      }
      apiAuthHeaders.push((init?.headers as Record<string, string> | undefined)?.Authorization)
      return jsonResponse({ success: true, data: [] })
    })
    let finishHandshake: () => void = () => {}
    trackDeviceHandshake(
      new Promise<void>((resolve) => {
        finishHandshake = resolve
      })
    )

    const pending = deviceFetch(`${window.location.origin}/worktree/list`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(apiAuthHeaders).toEqual([])

    await seedCredential('host-a', 'dev-1', 'cred-1')
    finishHandshake()
    expect((await pending).ok).toBe(true)
    expect(apiAuthHeaders).toEqual(['Bearer device-sess-1'])
  })

  it('stops waiting for a stalled handshake after DEVICE_HANDSHAKE_WAIT_MS and uses the token path', async () => {
    vi.useFakeTimers()
    setWebAuthToken('legacy-shared-token')
    fetchMock.mockResolvedValue(jsonResponse({ success: true, data: [] }))
    trackDeviceHandshake(new Promise<void>(() => {}))

    const pending = deviceFetch(`${window.location.origin}/projects`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    await vi.advanceTimersByTimeAsync(DEVICE_HANDSHAKE_WAIT_MS - 1)
    expect(fetchMock).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    expect((await pending).ok).toBe(true)
    expect(fetchMock).toHaveBeenCalledWith(`${window.location.origin}/projects`, {
      method: 'GET',
      headers: { Authorization: 'Bearer legacy-shared-token' }
    })
  })

  it('flips device-trust state and clears credential on DEVICE_REVOKED from REST without retrying or falling back', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    const now = Date.now()

    fetchMock
      .mockResolvedValueOnce(
        jsonResponse({ hostId: 'host-a', nonce: 'n1', expiresAt: now + 30_000 })
      )
      .mockResolvedValueOnce(jsonResponse({ session: 'sess-1', expiresAt: now + 300_000 }))
      .mockResolvedValueOnce(
        jsonResponse({ success: false, code: 'DEVICE_REVOKED', error: 'DEVICE_REVOKED' }, 401)
      )

    const res = await deviceFetch(`${window.location.origin}/projects`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    expect(res.status).toBe(401)
    expect(await res.json()).toEqual({
      success: false,
      code: 'DEVICE_REVOKED',
      error: 'DEVICE_REVOKED'
    })
    expect(fetchMock).toHaveBeenCalledTimes(3)
    expect(credentialRecords.has('host-a')).toBe(false)
    expect(getWebAuthGateState()).toMatchObject({ status: 'unauthorized', reason: 'revoked' })
  })

  it('flips gate to waiting and keeps credential on DEVICE_PENDING from session exchange', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    const now = Date.now()

    fetchMock
      .mockResolvedValueOnce(
        jsonResponse({ hostId: 'host-a', nonce: 'n1', expiresAt: now + 30_000 })
      )
      .mockResolvedValueOnce(
        jsonResponse({ success: false, code: 'DEVICE_PENDING', error: 'DEVICE_PENDING' }, 401)
      )

    const res = await deviceFetch(`${window.location.origin}/projects`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    expect(res.status).toBe(401)
    expect(await res.json()).toEqual({
      success: false,
      code: 'DEVICE_PENDING',
      error: 'DEVICE_PENDING'
    })
    // Did NOT fall back to shared token or call /projects.
    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(credentialRecords.has('host-a')).toBe(true)
    expect(getWebAuthGateState()).toMatchObject({ status: 'waiting', reason: 'pending' })
  })

  it('flips gate to policy-off on REMOTE_POLICY_OFF from REST or session exchange', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')

    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          success: false,
          code: 'REMOTE_POLICY_OFF',
          error: 'Turned off by your administrator'
        },
        403
      )
    )

    const res = await deviceFetch(`${window.location.origin}/projects`, (auth) => ({
      method: 'GET',
      headers: auth
    }))
    expect(res.status).toBe(403)
    expect(await res.json()).toEqual({
      success: false,
      code: 'REMOTE_POLICY_OFF',
      error: 'Turned off by your administrator'
    })
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(credentialRecords.has('host-a')).toBe(true)
    expect(getWebAuthGateState()).toMatchObject({ status: 'policy-off', reason: 'policy-off' })
  })

  it('discovers the active origin hostId from the challenge when activeHostId is local', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    const now = Date.now()

    fetchMock
      .mockResolvedValueOnce(
        jsonResponse({ hostId: 'host-a', nonce: 'n1', expiresAt: now + 30_000 })
      )
      .mockResolvedValueOnce(jsonResponse({ session: 'discovered-sess', expiresAt: now + 300_000 }))

    expect(await getDeviceSession()).toBe('discovered-sess')
    expect(await getDeviceSession()).toBe('discovered-sess')
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('routes getJson and postJsonOnce through device sessions and flips device-trust state on DEVICE_REVOKED', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    const now = Date.now()

    fetchMock.mockImplementation(async (url: string, init?: RequestInit) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        return jsonResponse({ hostId: 'host-a', nonce: 'rest-nonce', expiresAt: now + 30_000 })
      }
      if (url.endsWith('/api/auth/session')) {
        return jsonResponse({ session: 'rest-session-1', expiresAt: now + 300_000 })
      }
      const auth = (init?.headers as Record<string, string> | undefined)?.Authorization
      expect(auth).toBe('Bearer rest-session-1')
      if (url.endsWith('/projects')) {
        return jsonResponse({ success: true, data: { projects: ['p1'] } })
      }
      return jsonResponse({ success: false, code: 'DEVICE_REVOKED', error: 'DEVICE_REVOKED' }, 401)
    })

    const list = await getJson<{ projects: string[] }>('/projects')
    expect(list).toEqual({ success: true, data: { projects: ['p1'] } })

    const write = await postJsonOnce<void>('/fs/mkdir', { path: '/tmp/a' })
    expect(write).toEqual({ success: false, code: 'DEVICE_REVOKED', error: 'DEVICE_REVOKED' })
    expect(credentialRecords.has('host-a')).toBe(false)
    expect(getWebAuthGateState()).toMatchObject({ status: 'unauthorized', reason: 'revoked' })
  })

  it('triggers only one session exchange for concurrent getJson calls', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    const now = Date.now()
    let sessionExchanges = 0

    fetchMock.mockImplementation(async (url: string, init?: RequestInit) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        return jsonResponse({ hostId: 'host-a', nonce: 'c-nonce', expiresAt: now + 30_000 })
      }
      if (url.endsWith('/api/auth/session')) {
        sessionExchanges += 1
        return jsonResponse({ session: 'c-session', expiresAt: now + 300_000 })
      }
      const auth = (init?.headers as Record<string, string> | undefined)?.Authorization
      expect(auth).toBe('Bearer c-session')
      return jsonResponse({ success: true, data: { url } })
    })

    const results = await Promise.all([
      getJson<{ url: string }>('/projects'),
      getJson<{ url: string }>('/shells'),
      getJson<{ url: string }>('/skills')
    ])
    expect(results.every((r) => r.success)).toBe(true)
    expect(sessionExchanges).toBe(1)
  })

  it('lets a cancelled caller abandon a shared in-flight exchange without cancelling concurrent callers', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    const now = Date.now()

    let releaseChallenge: ((res: Response) => void) | null = null
    fetchMock.mockImplementation((url: string) => {
      if (url.endsWith('/api/auth/session/challenge')) {
        return new Promise<Response>((resolve) => {
          releaseChallenge = resolve
        })
      }
      if (url.endsWith('/api/auth/session')) {
        return Promise.resolve(
          jsonResponse({ session: 'shared-after-abort', expiresAt: now + 300_000 })
        )
      }
      return Promise.resolve(jsonResponse({ success: true, data: { ok: true } }))
    })

    const callerA = new AbortController()
    const pA = getJson<{ ok: boolean }>('/fs/read', callerA.signal)
    const pB = getJson<{ ok: boolean }>('/projects')

    await vi.waitFor(() => expect(releaseChallenge).not.toBeNull())
    callerA.abort(new Error('caller-a-timed-out'))

    const resA = await pA
    expect(resA).toEqual({
      success: false,
      code: 'NETWORK_ERROR',
      error: 'caller-a-timed-out'
    })

    releaseChallenge?.(
      jsonResponse({ hostId: 'host-a', nonce: 'abort-nonce', expiresAt: now + 30_000 })
    )
    expect(await pB).toEqual({ success: true, data: { ok: true } })
    expect(getCachedDeviceSession('host-a')).toBe('shared-after-abort')
  })

  it('bounds a stalled session challenge request with SESSION_EXCHANGE_TIMEOUT_MS', async () => {
    vi.useFakeTimers()
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')

    fetchMock.mockImplementationOnce(
      (_url: string, init?: RequestInit) =>
        new Promise<Response>((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => {
            reject(init.signal?.reason ?? new Error('aborted'))
          })
        })
    )

    const resultPromise = getJson<unknown>('/projects')
    await vi.advanceTimersByTimeAsync(SESSION_EXCHANGE_TIMEOUT_MS + 10)
    const result = await resultPromise
    expect(result.success).toBe(false)
    if (!result.success) {
      expect(result.code).toBe('NETWORK_ERROR')
      expect(result.error).toContain('timed out')
    }
  })

  it('discards a late in-flight session reply if the device was revoked or reset before it arrived', async () => {
    await seedCredential('host-a', 'dev-1', 'cred-1')
    setActiveHostId('host-a')
    const now = Date.now()

    let releaseSession: ((res: Response) => void) | null = null
    fetchMock
      .mockResolvedValueOnce(
        jsonResponse({ hostId: 'host-a', nonce: 'late-nonce', expiresAt: now + 30_000 })
      )
      .mockImplementationOnce(
        () =>
          new Promise<Response>((resolve) => {
            releaseSession = resolve
          })
      )

    const pending = getDeviceSession()
    await vi.waitFor(() => expect(releaseSession).not.toBeNull())

    await handleDeviceSessionRefusal('host-a', 'DEVICE_REVOKED', 'test')
    releaseSession?.(jsonResponse({ session: 'stale-revoked-session', expiresAt: now + 300_000 }))

    expect(await pending).toBeNull()
    expect(getCachedDeviceSession('host-a')).toBeNull()

    // Same invariant for explicit clearDeviceSession mid-flight.
    await seedCredential('host-a', 'dev-2', 'cred-2')
    releaseSession = null
    fetchMock
      .mockResolvedValueOnce(
        jsonResponse({ hostId: 'host-a', nonce: 'late-nonce-2', expiresAt: now + 30_000 })
      )
      .mockImplementationOnce(
        () =>
          new Promise<Response>((resolve) => {
            releaseSession = resolve
          })
      )
    const pending2 = getDeviceSession()
    await vi.waitFor(() => expect(releaseSession).not.toBeNull())
    clearDeviceSession('host-a')
    releaseSession?.(jsonResponse({ session: 'stale-cleared-session', expiresAt: now + 300_000 }))
    expect(await pending2).toBeNull()
    expect(getCachedDeviceSession('host-a')).toBeNull()
  })

  it('binds a device session bearer to its issuing host origin and never sends host B bearer to host A', async () => {
    await seedCredential('host-b', 'dev-b', 'cred-b')
    setActiveHostId('host-b')
    setActiveHostBaseUrl('host-b', 'https://host-b.example')
    setWebAuthToken('host-a-legacy-token')
    const now = Date.now()

    try {
      // Mint a live session against host B's origin.
      fetchMock
        .mockResolvedValueOnce(
          jsonResponse({ hostId: 'host-b', nonce: 'nonce-b', expiresAt: now + 30_000 })
        )
        .mockResolvedValueOnce(
          jsonResponse({ session: 'host-b-live-session-bearer', expiresAt: now + 300_000 })
        )
        .mockResolvedValueOnce(jsonResponse({ configured: true }))
        .mockResolvedValueOnce(jsonResponse({ configured: false }))

      // Request targeting host B receives host B's bearer.
      const toHostB = await deviceFetch('https://host-b.example/acp/factory-key', (auth) => ({
        headers: auth
      }))
      expect(toHostB.ok).toBe(true)
      expect(fetchMock).toHaveBeenNthCalledWith(
        1,
        'https://host-b.example/api/auth/session/challenge',
        expect.objectContaining({ method: 'POST' })
      )
      expect(fetchMock).toHaveBeenNthCalledWith(
        2,
        'https://host-b.example/api/auth/session',
        expect.objectContaining({ method: 'POST' })
      )
      expect(fetchMock).toHaveBeenNthCalledWith(3, 'https://host-b.example/acp/factory-key', {
        headers: { Authorization: 'Bearer host-b-live-session-bearer' }
      })

      // Request targeting host A's origin (the page origin) MUST NEVER receive host B's bearer
      // (nor any legacy bearer while host B is active).
      const toHostA = await deviceFetch(`${window.location.origin}/acp/factory-key`, (auth) => ({
        headers: auth
      }))
      expect(toHostA.ok).toBe(true)
      const [hostAUrl, hostAInit] = fetchMock.mock.calls[3] as [string, RequestInit]
      expect(hostAUrl).toBe(`${window.location.origin}/acp/factory-key`)
      expect(hostAInit.headers).toBeUndefined()

      // Cached session lookup with a mismatched origin also returns null.
      expect(getCachedDeviceSession('host-b', 'https://host-b.example')).toBe(
        'host-b-live-session-bearer'
      )
      expect(getCachedDeviceSession('host-b', window.location.origin)).toBeNull()

      // probeHostHealth sends host B's cached session bearer to host B, never to host A.
      fetchMock
        .mockResolvedValueOnce(new Response('', { status: 200 }))
        .mockResolvedValueOnce(new Response('', { status: 200 }))
      expect(await probeHostHealth()).toBe(true)
      expect(fetchMock).toHaveBeenNthCalledWith(
        5,
        'https://host-b.example/health',
        expect.objectContaining({
          headers: { Authorization: 'Bearer host-b-live-session-bearer' }
        })
      )
      expect(await probeHostHealth(window.location.origin)).toBe(true)
      const [probeHostAUrl, probeHostAInit] = fetchMock.mock.calls[5] as [string, RequestInit]
      expect(probeHostAUrl).toBe(`${window.location.origin}/health`)
      expect(probeHostAInit.headers).toBeUndefined()
    } finally {
      __resetActiveHostRouteForTesting()
    }
  })

  // WebCrypto-capable browser (crypto.subtle + indexedDB stubbed above, as on a
  // secure context) with NO enrolled credential. Recovery probes must reach the
  // real host and take their gate verdict from the server, never from the
  // current gate state (d5c review finding: a synthetic `REMOTE_POLICY_OFF` /
  // `DEVICE_REVOKED` short-circuit left the gate unrecoverable).
  describe('web-auth gate recovery without an enrolled credential', () => {
    const projectsPayload = { success: true, data: { projects: [] } }
    const policyOffBody = {
      success: false,
      code: 'REMOTE_POLICY_OFF',
      error: 'Turned off by your administrator'
    }

    it('leaves policy-off when "Try again" reaches a host that restored remote access', async () => {
      setActiveHostId('host-a')
      expect(credentialRecords.size).toBe(0)

      // Boot probe: administrator policy is off, so the host answers 403.
      fetchMock.mockResolvedValueOnce(jsonResponse(policyOffBody, 403))
      checkWebAuthGate()
      await vi.waitFor(() => expect(getWebAuthGateState().status).toBe('policy-off'))
      expect(fetchMock).toHaveBeenCalledTimes(1)

      // Administrator restores remote access: "Try again" must reach the host.
      fetchMock.mockResolvedValueOnce(jsonResponse(projectsPayload))
      expect(await retryWebAuthGate()).toBe('ok')
      expect(fetchMock).toHaveBeenCalledTimes(2)
      const [url, init] = fetchMock.mock.calls[1] as [string, RequestInit]
      expect(url).toBe(`${window.location.origin}/projects`)
      expect(init).toMatchObject({ method: 'GET' })
      expect(init.headers).toBeUndefined()
      expect(getWebAuthGateState()).toMatchObject({ status: 'ok', submitting: false })
    })

    it('stays policy-off from the host 403 when remote access is still off', async () => {
      setActiveHostId('host-a')

      fetchMock.mockResolvedValueOnce(jsonResponse(policyOffBody, 403))
      checkWebAuthGate()
      await vi.waitFor(() => expect(getWebAuthGateState().status).toBe('policy-off'))
      const callsBefore = fetchMock.mock.calls.length
      expect(callsBefore).toBe(1)

      fetchMock.mockResolvedValueOnce(jsonResponse(policyOffBody, 403))
      expect(await retryWebAuthGate()).toBe('policy-off')
      expect(fetchMock).toHaveBeenCalledTimes(2)
      const [url, init] = fetchMock.mock.calls[1] as [string, RequestInit]
      expect(url).toBe(`${window.location.origin}/projects`)
      expect(init).toMatchObject({ method: 'GET' })
      expect(init.headers).toBeUndefined()
      expect(getWebAuthGateState()).toMatchObject({ status: 'policy-off', reason: 'policy-off' })
    })

    it('opens the gate when a valid legacy token is submitted after DEVICE_REVOKED cleared the credential', async () => {
      await seedCredential('host-a', 'dev-1', 'cred-1')
      setActiveHostId('host-a')

      // The host revokes this device; the stored credential is cleared.
      await handleDeviceSessionRefusal('host-a', 'DEVICE_REVOKED', 'test')
      expect(credentialRecords.has('host-a')).toBe(false)
      expect(getWebAuthGateState()).toMatchObject({ status: 'unauthorized', reason: 'revoked' })
      expect(fetchMock).not.toHaveBeenCalled()

      // The operator submits a valid shared (legacy) token: the real fetch
      // carries it and the host's 200 opens the gate.
      fetchMock.mockResolvedValueOnce(jsonResponse(projectsPayload))
      expect(await submitWebAuthToken('legacy-shared-token')).toBe('ok')
      expect(fetchMock).toHaveBeenCalledTimes(1)
      const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit]
      expect(url).toBe(`${window.location.origin}/projects`)
      expect(init).toMatchObject({
        method: 'GET',
        headers: { Authorization: 'Bearer legacy-shared-token' }
      })
      expect(getWebAuthGateState()).toMatchObject({
        status: 'ok',
        submitting: false,
        reason: undefined
      })
    })
  })
})
