import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { clearDeviceCredential, flagDeviceTrustRefusal } = vi.hoisted(() => ({
  clearDeviceCredential: vi.fn(async (_hostId: string) => {}),
  flagDeviceTrustRefusal: vi.fn()
}))
vi.mock('../device-credential-store', () => ({
  loadDeviceCredential: vi.fn(async () => ({
    deviceId: 'device-1',
    credential: 'cred-1',
    publicSpki: 'device-spki',
    hostPublicSpki: 'host-spki'
  })),
  saveDeviceCredential: vi.fn(async () => {}),
  clearDeviceCredential,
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
  flagDeviceTrustRefusal,
  getWebAuthGateState: () => ({ status: 'ok', submitting: false })
}))

import {
  __resetActiveRemoteRouteForTesting,
  getActiveRemoteAuthHeaders,
  setActiveRemoteDeviceSession,
  setActiveRemoteRoute
} from '../active-remote-route'
import { getJson, RELAY_ADMISSION_UNKNOWN_CODE } from '../ipc/http'
import { writeStoredConnectSession } from '../troupe-connect/session-cache'

const RELAY = { url: 'https://connect.example', kind: 'relay' as const }
const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status })
const ok = () => json(200, { success: true, data: 'contents' })
const e2eeOnly = () => json(403, { success: false, code: 'E2EE_ONLY', error: 'E2EE only' })

const fetchMock = vi.fn<typeof fetch>()
const calls = (part: string) =>
  fetchMock.mock.calls.filter(([input]) => String(input).includes(part))

function adopt(route: { url: string; kind: 'relay' | 'tunnel' }): void {
  setActiveRemoteRoute({ hostId: 'host-1', hostPublicSpki: 'host-spki', route })
}

function signIn(token: string): void {
  writeStoredConnectSession({ connectUrl: 'https://connect.example', sessionToken: token })
}

beforeEach(() => {
  __resetActiveRemoteRouteForTesting()
  writeStoredConnectSession(null)
  fetchMock.mockReset()
  clearDeviceCredential.mockClear()
  flagDeviceTrustRefusal.mockClear()
  vi.stubGlobal('fetch', fetchMock)
})

afterEach(() => {
  __resetActiveRemoteRouteForTesting()
  writeStoredConnectSession(null)
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('relay E2EE-only verdict recovery', () => {
  it('asks the relay again after a refusal, so E2EE-only turned off reopens file actions', async () => {
    vi.useFakeTimers()
    let e2ee = true
    fetchMock.mockImplementation(async (input) =>
      String(input).endsWith('/health') ? (e2ee ? e2eeOnly() : ok()) : ok()
    )
    adopt(RELAY)
    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({ code: 'E2EE_ONLY' })

    e2ee = false
    await vi.advanceTimersByTimeAsync(31_000)
    expect(await getJson('/fs/read?path=b.txt')).toEqual({ success: true, data: 'contents' })
    expect(calls('/fs/read')).toHaveLength(1)
  })
})

describe('relay probe after an expired Connect session', () => {
  it('answers UNAUTHORIZED after a 401 probe and probes again as soon as the user signs in', async () => {
    signIn('tcs_expired')
    fetchMock.mockImplementation(async (input, init) => {
      if (!String(input).endsWith('/health')) return ok()
      const auth = new Headers(init?.headers).get('X-Troupe-Connect-Authorization')
      return auth === 'Bearer tcs_fresh' ? ok() : json(401, { code: 'UNAUTHORIZED' })
    })
    adopt(RELAY)
    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({
      success: false,
      code: 'UNAUTHORIZED'
    })
    expect(await getJson('/fs/read?path=b.txt')).toMatchObject({ code: 'UNAUTHORIZED' })

    signIn('tcs_fresh')
    expect(await getJson('/fs/read?path=c.txt')).toEqual({ success: true, data: 'contents' })
  })

  it('lifts the probe back-off when the route changes', async () => {
    let reachable = false
    fetchMock.mockImplementation(async (input) => {
      if (!String(input).endsWith('/health')) return ok()
      if (!reachable) throw new TypeError('network down')
      return ok()
    })
    adopt(RELAY)
    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({
      code: RELAY_ADMISSION_UNKNOWN_CODE
    })

    reachable = true
    adopt({ url: 'https://host.example.ts.net', kind: 'tunnel' })
    adopt(RELAY)
    expect(await getJson('/fs/read?path=b.txt')).toEqual({ success: true, data: 'contents' })
  })
})

describe('device trust refused on remote HTTP', () => {
  const revoked = () => json(401, { success: false, code: 'DEVICE_REVOKED', error: 'revoked' })

  it('drops the device trust on a DEVICE_REVOKED reply instead of minting again', async () => {
    fetchMock.mockImplementation(async (input) =>
      String(input).includes('/fs/read') ? revoked() : ok()
    )
    adopt({ url: 'https://host.example.ts.net', kind: 'tunnel' })
    setActiveRemoteDeviceSession('host-1', 'old-session', Date.now() + 600_000)

    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({ code: 'DEVICE_REVOKED' })
    expect(clearDeviceCredential).toHaveBeenCalledWith('host-1')
    expect(flagDeviceTrustRefusal).toHaveBeenCalledWith('DEVICE_REVOKED', 'remote-http')
    expect(getActiveRemoteAuthHeaders().Authorization).toBeUndefined()
    expect(calls('/api/auth/session')).toHaveLength(0)
  })

  it('drops the device trust when the session mint is refused as DEVICE_REVOKED', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input)
      if (url.endsWith('/api/auth/session/challenge')) return revoked()
      return json(401, { success: false, code: 'UNAUTHORIZED', error: 'expired' })
    })
    adopt({ url: 'https://host.example.ts.net', kind: 'tunnel' })

    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({ code: 'UNAUTHORIZED' })
    expect(clearDeviceCredential).toHaveBeenCalledWith('host-1')
    expect(flagDeviceTrustRefusal).toHaveBeenCalledWith('DEVICE_REVOKED', 'remote-device-session')
  })

  it("leaves the new host's session and the auth gate alone on a late refusal from the old host", async () => {
    fetchMock.mockImplementation(async (input) => {
      if (!String(input).includes('/fs/read')) return ok()
      // The user switches to host B while host A's request is in flight.
      setActiveRemoteRoute({
        hostId: 'host-2',
        hostPublicSpki: 'host-2-spki',
        route: { url: 'https://b.example.ts.net', kind: 'tunnel' }
      })
      setActiveRemoteDeviceSession('host-2', 'b-session', Date.now() + 600_000)
      return revoked()
    })
    adopt({ url: 'https://host.example.ts.net', kind: 'tunnel' })

    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({ code: 'DEVICE_REVOKED' })
    expect(clearDeviceCredential).toHaveBeenCalledWith('host-1')
    expect(clearDeviceCredential).not.toHaveBeenCalledWith('host-2')
    expect(flagDeviceTrustRefusal).not.toHaveBeenCalled()
    expect(getActiveRemoteAuthHeaders().Authorization).toBe('Bearer b-session')
  })
})
