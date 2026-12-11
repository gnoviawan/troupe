import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { transport, hosted } = vi.hoisted(() => ({
  transport: {
    connect: vi.fn(async () => {}),
    callHostWs: vi.fn(async () => ({ ok: true })),
    getAuthenticatedHostId: vi.fn(() => 'host-1' as string | null),
    getAuthenticatedDeviceId: vi.fn(() => 'server-device' as string | null)
  },
  hosted: { value: false }
}))

vi.mock('../acp-transport', () => ({
  getAcpTransport: () => transport,
  resolveWsUrl: () => 'ws://page.test/ws'
}))
vi.mock('../troupe-connect/hosted-mode', () => ({
  isHostedWebClient: () => hosted.value,
  isHostedFleetLobbyActive: () => false
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('../log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

import { __resetActiveRemoteRouteForTesting, setActiveRemoteRoute } from '../active-remote-route'
import { WebStoreSocket } from '../web-store-socket'

const socketCtor = vi.fn()

describe('WebStoreSocket shared ACP carrier', () => {
  beforeEach(() => {
    hosted.value = false
    __resetActiveRemoteRouteForTesting()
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
      vi.fn(() => new Promise(() => {}))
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
})
