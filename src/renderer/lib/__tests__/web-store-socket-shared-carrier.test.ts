import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { transport, hosted } = vi.hoisted(() => ({
  transport: {
    connect: vi.fn(async () => {}),
    callHostWs: vi.fn(async () => ({ ok: true })),
    getAuthenticatedHostId: vi.fn(() => 'host-1' as string | null),
    getAuthenticatedDeviceId: vi.fn(() => 'server-device' as string | null)
  },
  hosted: { value: false, sequence: [] as boolean[] }
}))

vi.mock('../acp-transport', () => ({
  getAcpTransport: () => transport,
  resolveWsUrl: () => 'ws://page.test/ws'
}))
vi.mock('../troupe-connect/hosted-mode', () => ({
  isHostedWebClient: () => hosted.sequence.shift() ?? hosted.value,
  isHostedFleetLobbyActive: () => false
}))
const getHost = vi.hoisted(() =>
  vi.fn(async (_id: string) => ({
    id: 'host-2',
    routes: [{ url: 'https://connect.example', kind: 'relay' }]
  }))
)
vi.mock('../saved-hosts', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../saved-hosts')>()),
  savedHostsStore: () => ({ getHost })
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('../log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

import { __resetActiveHostRouteForTesting, setActiveHostBaseUrl } from '../active-host-base'
import { __resetActiveRemoteRouteForTesting, setActiveRemoteRoute } from '../active-remote-route'
import { setActiveHostId } from '../host-context'
import { logFrontendError } from '../log-api'
import { __resetStoreCarrierVerdictForTesting, WebStoreSocket } from '../web-store-socket'

const socketCtor = vi.fn()

describe('WebStoreSocket shared ACP carrier', () => {
  beforeEach(() => {
    hosted.value = false
    hosted.sequence = []
    __resetActiveRemoteRouteForTesting()
    __resetStoreCarrierVerdictForTesting()
    transport.connect.mockClear()
    transport.callHostWs.mockClear()
    transport.getAuthenticatedDeviceId.mockReturnValue('server-device')
    socketCtor.mockReset()
    vi.stubGlobal(
      'WebSocket',
      class {
        static OPEN = 1
        constructor(url: string) {
          socketCtor(url)
        }
        close() {}
      }
    )
    vi.stubGlobal(
      'fetch',
      vi.fn((input: RequestInfo | URL) =>
        // The page origin is not a Troupe host here: its /health lookup fails fast.
        String(input) === `${window.location.origin}/health`
          ? Promise.reject(new Error('not a host page'))
          : new Promise(() => {})
      )
    )
  })

  afterEach(() => {
    __resetActiveRemoteRouteForTesting()
    vi.unstubAllGlobals()
  })

  it('awaits the ACP connection and exposes its authenticated identity on the hosted client', async () => {
    hosted.value = true
    const socket = new WebStoreSocket()
    await socket.connect()
    expect(transport.connect).toHaveBeenCalledTimes(1)
    expect(socket.authenticatedHostId).toBe('host-1')
    expect(socket.authenticatedDeviceId).toBe('server-device')
    expect(socket.isSignedDeviceAuth).toBe(true)
    expect(socket.allowPageToken).toBe(false)
    expect(socket.authEpoch).toBe(1)

    await socket.connect()
    expect(socket.authEpoch).toBe(1)
    transport.getAuthenticatedDeviceId.mockReturnValue('re-enrolled-device')
    await socket.connect()
    expect(socket.authenticatedDeviceId).toBe('re-enrolled-device')
    expect(socket.authEpoch).toBe(2)
  })

  it('rides the ACP socket for a Connect relay route on a non-hosted web build', async () => {
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'https://connect.example', kind: 'relay' }
    })
    const socket = new WebStoreSocket()
    await socket.connect()
    await socket.request('store_read', { key: 'k' })
    expect(transport.callHostWs).toHaveBeenCalledWith('store_read', { key: 'k' })
    expect(socket.authenticatedDeviceId).toBe('server-device')
    expect(socketCtor).not.toHaveBeenCalled()
  })

  it('keeps its own socket for a direct route on a non-hosted web build', async () => {
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'https://host.example.ts.net', kind: 'tunnel' }
    })
    const socket = new WebStoreSocket()
    void socket.connect().catch(() => {})
    await vi.waitFor(() => expect(socketCtor).toHaveBeenCalled())
    expect(transport.connect).not.toHaveBeenCalled()
    socket.close()
  })

  it('sends on its own socket when the shared carrier appears after the dispatch decision', async () => {
    // The dispatch check sees no shared carrier; any later check would see one.
    hosted.sequence = [false]
    hosted.value = true
    const socket = new WebStoreSocket()
    void socket.request('store_read', { key: 'k' }).catch(() => {})
    await vi.waitFor(() => expect(socketCtor).toHaveBeenCalled())
    expect(transport.connect).not.toHaveBeenCalled()
    expect(transport.callHostWs).not.toHaveBeenCalled()
    socket.close()
  })

  it('looks the saved relay route up once per host and base, and again after a route change', async () => {
    getHost.mockClear()
    setActiveHostId('host-2')
    setActiveHostBaseUrl('host-2', 'https://connect.example')
    try {
      const socket = new WebStoreSocket()
      await socket.request('store_read', { key: 'a' })
      await socket.request('store_read', { key: 'b' })
      await socket.request('store_read', { key: 'c' })
      expect(transport.callHostWs).toHaveBeenCalledTimes(3)
      expect(getHost).toHaveBeenCalledTimes(1)

      setActiveRemoteRoute({
        hostId: 'host-2',
        hostPublicSpki: 'spki',
        route: { url: 'https://connect.example', kind: 'relay' }
      })
      setActiveRemoteRoute(null)
      await socket.request('store_read', { key: 'd' })
      expect(getHost).toHaveBeenCalledTimes(2)
    } finally {
      setActiveHostId('local')
    }
  })

  it('restarts the carrier choice when a relay is adopted while it is being made', async () => {
    setActiveHostId('host-2')
    setActiveHostBaseUrl('host-2', 'https://direct.example')
    getHost.mockImplementationOnce(async () => {
      // The transport's route race adopts the relay mid-decision.
      setActiveRemoteRoute({
        hostId: 'host-2',
        hostPublicSpki: 'spki',
        route: { url: 'https://connect.example', kind: 'relay' }
      })
      setActiveHostBaseUrl('host-2', 'https://connect.example')
      return { id: 'host-2', routes: [{ url: 'https://connect.example', kind: 'relay' }] }
    })
    try {
      const socket = new WebStoreSocket()
      await socket.request('store_read', { key: 'k' })
      expect(transport.callHostWs).toHaveBeenCalledWith('store_read', { key: 'k' })
      expect(socketCtor).not.toHaveBeenCalled()
    } finally {
      setActiveHostId('local')
    }
  })

  it('makes one carrier decision on a cold connect to a saved direct host', async () => {
    __resetActiveHostRouteForTesting()
    vi.mocked(logFrontendError).mockClear()
    getHost.mockImplementation(async () => ({
      id: 'host-2',
      routes: [{ url: 'https://direct.example', kind: 'tunnel' }]
    }))
    setActiveHostId('host-2')
    try {
      const socket = new WebStoreSocket()
      void socket.connect().catch(() => {})
      await vi.waitFor(() => expect(socketCtor).toHaveBeenCalled())
      expect(socketCtor).toHaveBeenCalledTimes(1)
      expect(socketCtor).toHaveBeenCalledWith('wss://direct.example/ws')
      expect(vi.mocked(logFrontendError)).not.toHaveBeenCalledWith(
        expect.objectContaining({ source: 'web-store-socket.selectCarrier' })
      )
      socket.close()
    } finally {
      getHost.mockImplementation(async () => ({
        id: 'host-2',
        routes: [{ url: 'https://connect.example', kind: 'relay' }]
      }))
      __resetActiveHostRouteForTesting()
      setActiveHostId('local')
    }
  })
})
