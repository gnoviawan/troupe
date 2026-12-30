/**
 * Saved-host route choice under the real `/ws` transport: a failed route
 * reconnects through the racer, the session cursor resumes on the winner, and
 * a caller resending an uncertain command uses the same commandId exactly once
 * on the winning route.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('@/lib/web-auth-gate', () => ({
  flagDeviceAuthenticated: vi.fn(),
  flagDeviceRejected: vi.fn(),
  flagDeviceWaiting: vi.fn(),
  flagWebAuthUnauthorized: vi.fn(),
  getWebAuthGateState: () => ({ status: 'ok', submitting: false })
}))
vi.mock('../device-changes-request', () => ({ noteDeviceAuthenticated: vi.fn() }))
vi.mock('@/lib/web-protocol-reload', () => ({
  handleProtocolVersionMismatch: vi.fn(),
  clearProtocolMismatchLatch: vi.fn()
}))

import type { RouteProbe } from '@/lib/route-racer'
import type { SavedHost, SavedHostRoute } from '@/lib/saved-hosts'
import { isOutcomeUncertainError, WsAcpTransport } from '../acp-transport'
import { noteDeviceAuthenticated } from '../device-changes-request'
import {
  __resetHostAuthenticationForTesting,
  getActiveHostId,
  setActiveHostId
} from '../host-context'
import { handlePushDeepLink, parsePushDeepLinkFromSearch } from '../push-deep-link'
import { flagDeviceWaiting } from '../web-auth-gate'
import { AcpTransportError } from './types'

interface Frame {
  id: string
  type: string
  command_id?: string
  payload: Record<string, unknown>
}

interface HostConn {
  routeUrl: string
  received: Frame[]
  closedByClient: boolean
  ended: boolean
  emit(obj: unknown): void
  endByHost(code: number, reason: string): void
}

class FakeHost {
  conns: HostConn[] = []
  hostId?: string
  partialHostId?: string
  challengeHostId?: string
  authPayloads: Array<Record<string, unknown>> = []
  approval = 'pending'
  hold = new Set<string>()
  private held: Array<{ conn: HostConn; id: string; type: string }> = []

  open(
    routeUrl: string,
    wire: { emit(text: string): void; end(code: number, reason: string): void }
  ): HostConn {
    const conn: HostConn = {
      routeUrl,
      received: [],
      closedByClient: false,
      ended: false,
      emit: (obj) => {
        if (!conn.ended) wire.emit(JSON.stringify(obj))
      },
      endByHost: (code, reason) => {
        if (conn.ended) return
        conn.ended = true
        wire.end(code, reason)
      }
    }
    this.conns.push(conn)
    return conn
  }

  greet(conn: HostConn): void {
    if (this.challengeHostId) {
      conn.emit({
        type: 'events',
        events: [
          { sid: null, seq: 0, type: 'auth_required', payload: {} },
          {
            sid: null,
            seq: 0,
            type: 'authChallenge',
            payload: {
              version: 2,
              hostId: this.challengeHostId,
              publicSpki: 'spki-challenge',
              nonce: 'nonce-1',
              carrier: 'ws',
              expiresAt: Date.now() + 30_000
            }
          }
        ]
      })
      return
    }
    conn.emit({ sid: null, seq: 0, type: 'auth_required', payload: {} })
  }

  onFrame(conn: HostConn, text: string): void {
    const frame = JSON.parse(text) as Frame
    conn.received.push(frame)
    if (this.hold.has(frame.type)) {
      this.held.push({ conn, id: frame.id, type: frame.type })
      return
    }
    switch (frame.type) {
      case 'authenticate':
        this.authPayloads.push(frame.payload)
        conn.emit({
          id: frame.id,
          ok: true,
          payload: {
            historyMode: 'live_only',
            ...(this.partialHostId
              ? { host: { id: this.partialHostId } }
              : this.hostId
                ? {
                    host: {
                      id: this.hostId,
                      displayName: 'Host',
                      publicSpki: 'key',
                      generation: 1
                    }
                  }
                : {})
          }
        })
        return
      case 'get_auth_status':
        conn.emit({ id: frame.id, ok: true, payload: { approval: this.approval } })
        return
      case 'subscribe':
        conn.emit({
          id: frame.id,
          ok: true,
          payload: {
            sessionId: frame.payload.sessionId,
            replayed: 0,
            logEpoch: 'epoch-A',
            headSeq: 0
          }
        })
        return
      default:
        conn.emit({ id: frame.id, ok: true, payload: {} })
    }
  }
}

class ProbeSocket {
  readyState = 1
  onopen: ((ev: Event) => void) | null = null
  onmessage: ((ev: { data: string }) => void) | null = null
  onerror: ((ev: Event) => void) | null = null
  onclose: ((ev: { code: number; reason: string; wasClean: boolean }) => void) | null = null
  readonly conn: HostConn

  constructor(
    private readonly host: FakeHost,
    readonly url: string
  ) {
    this.conn = host.open(url, {
      emit: (text) => this.onmessage?.({ data: text }),
      end: (code, reason) => {
        this.readyState = 3
        this.onclose?.({ code, reason, wasClean: true })
      }
    })
    queueMicrotask(() => {
      if (this.readyState === 1) host.greet(this.conn)
    })
  }

  send(text: string): void {
    if (this.readyState !== 1) return
    this.host.onFrame(this.conn, text)
  }

  close(): void {
    if (this.readyState === 3) return
    this.conn.closedByClient = true
    this.conn.ended = true
    this.readyState = 3
    this.onclose?.({ code: 1000, reason: '', wasClean: true })
  }
}

function route(url: string, kind: SavedHostRoute['kind']): SavedHostRoute {
  return { url, kind, source: 'advertised', firstSeenAt: 1, lastSeenAt: 1 }
}

async function until(condition: () => boolean): Promise<void> {
  for (let i = 0; i < 500 && !condition(); i++) await Promise.resolve()
  expect(condition()).toBe(true)
}

describe('WsAcpTransport saved-host routes', () => {
  beforeEach(() => {
    __resetHostAuthenticationForTesting()
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('resumes the cursor and resends a pending commandId exactly once on the winning route', async () => {
    const host = new FakeHost()
    const lan = route('http://192.168.1.20:8080', 'lan')
    const tunnel = route('https://host.example.ts.net', 'tunnel')
    const savedHost: SavedHost = {
      id: 'hostB',
      displayName: 'Host One',
      publicSpki: 'spki-1',
      routes: [lan, tunnel],
      archived: false
    }
    let lanProbes = 0
    const probe: RouteProbe<WebSocket> = async (candidate) => {
      if (candidate.url === lan.url) {
        lanProbes += 1
        if (lanProbes > 1) throw new Error('LAN is unreachable')
      }
      const socket = new ProbeSocket(host, candidate.url)
      return {
        hostId: 'hostB',
        connection: socket as unknown as WebSocket,
        historyMode: 'live_only',
        runtimePolicy: {
          turnTimeoutMs: 0,
          promptInactivityTimeoutMs: 0,
          permissionReconnectGraceMs: 15_000,
          pingIntervalMs: 20_000,
          pongTimeoutMs: 75_000
        }
      }
    }
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: ProbeSocket as unknown as typeof WebSocket,
      savedHost,
      routeProbe: probe
    })

    await transport.connect()
    expect(getActiveHostId()).toBe('hostB')
    expect(host.conns).toHaveLength(1)
    expect(host.conns[0].routeUrl).toBe(lan.url)

    await transport.subscribeSession('s1')
    host.conns[0].emit({ sid: 's1', seq: 1, type: 'user_prompt', payload: { turnId: 't1' } })
    host.conns[0].emit({ sid: 's1', seq: 2, type: 'prompt_complete', payload: { turnId: 't1' } })
    await until(() => transport.getSessionCursor('s1')?.lastSeq === 2)

    let resent: Promise<void> | undefined
    transport.setReconnectListener((reconnecting, recovered) => {
      if (!reconnecting && recovered) {
        resent = transport.closeSession('a1', 's1', { commandId: 'cmd-route-1' })
      }
    })
    host.hold.add('close_session')
    const first = transport.closeSession('a1', 's1', { commandId: 'cmd-route-1' }).catch((e) => e)
    await until(() => host.conns[0].received.some((frame) => frame.type === 'close_session'))
    host.conns[0].endByHost(1012, 'lan dropped')
    expect(isOutcomeUncertainError(await first)).toBe(true)
    host.hold.delete('close_session')

    await vi.advanceTimersByTimeAsync(2_000)
    await until(() => host.conns.length === 2)
    expect(host.conns[1].routeUrl).toBe(tunnel.url)
    await until(() =>
      host.conns[1].received.some(
        (frame) => frame.type === 'subscribe' && frame.payload.sessionId === 's1'
      )
    )

    const resumed = host.conns[1].received.find(
      (frame) => frame.type === 'subscribe' && frame.payload.sessionId === 's1'
    )
    expect(resumed?.payload).toMatchObject({ sessionId: 's1', lastSeq: 2, logEpoch: 'epoch-A' })

    await until(() =>
      host.conns[1].received.some(
        (frame) => frame.type === 'close_session' && frame.command_id === 'cmd-route-1'
      )
    )
    expect(resent).toBeDefined()
    await resent

    const firstRouteSends = host.conns[0].received.filter((frame) => frame.type === 'close_session')
    const winnerSends = host.conns[1].received.filter((frame) => frame.type === 'close_session')
    expect(firstRouteSends.map((frame) => frame.command_id)).toEqual(['cmd-route-1'])
    expect(winnerSends.map((frame) => frame.command_id)).toEqual(['cmd-route-1'])
    expect(winnerSends).toHaveLength(1)
    expect(host.conns[0].ended).toBe(true)
    expect(winnerSends[0].id).not.toBe(firstRouteSends[0].id)

    transport.dispose()
  })

  it('waits for approval on a raced route whose Connect grant is still pending, then adopts the approved socket', async () => {
    const host = new FakeHost()
    host.hostId = 'hostB'
    const lan = route('http://192.168.1.20:8080', 'lan')
    const savedHost: SavedHost = {
      id: 'hostB',
      displayName: 'Host One',
      publicSpki: 'spki-1',
      routes: [lan],
      archived: false
    }
    const probe: RouteProbe<WebSocket> = async (candidate) => {
      const socket = new ProbeSocket(host, candidate.url)
      const pending = host.approval === 'pending'
      return {
        hostId: 'hostB',
        connection: socket as unknown as WebSocket,
        historyMode: 'live_only',
        rawAuthReply: {
          host: { id: 'hostB' },
          device: { id: 'device-1', approval: pending ? 'pending' : 'approved' },
          ...(pending ? { approvalCode: 'ABC-123' } : {})
        }
      }
    }
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: ProbeSocket as unknown as typeof WebSocket,
      savedHost,
      routeProbe: probe
    })

    await expect(transport.connect()).rejects.toMatchObject({ code: 'DEVICE_PENDING' })
    expect(flagDeviceWaiting).toHaveBeenCalledWith('ABC-123')
    await vi.advanceTimersByTimeAsync(1_000)
    await until(() => host.conns[0].received.some((frame) => frame.type === 'get_auth_status'))
    expect(host.conns[0].closedByClient).toBe(false)

    // A second connect() while approval is pending keeps the polled socket
    // instead of re-racing, closing it and restarting the poll.
    const waitingFlags = vi.mocked(flagDeviceWaiting).mock.calls.length
    await expect(transport.connect()).rejects.toMatchObject({ code: 'DEVICE_PENDING' })
    await vi.advanceTimersByTimeAsync(0)
    expect(host.conns).toHaveLength(1)
    expect(host.conns[0].closedByClient).toBe(false)
    expect(vi.mocked(flagDeviceWaiting).mock.calls.length).toBe(waitingFlags)

    host.approval = 'approved'
    await vi.advanceTimersByTimeAsync(1_000)
    await until(() => host.conns[0].closedByClient)
    await vi.advanceTimersByTimeAsync(5_000)
    await until(() => host.conns.length === 2)
    await transport.connect()
    expect(getActiveHostId()).toBe('hostB')
    expect(transport.getConnectionState()).toBe('connected')
    expect(transport.getAuthenticatedDeviceId()).toBe('device-1')

    transport.dispose()
  })

  it('hands the change-request fields and host name of an adopted route to the device store', async () => {
    const host = new FakeHost()
    host.hostId = 'hostB'
    host.approval = 'approved'
    const savedHost: SavedHost = {
      id: 'hostB',
      displayName: 'Host One',
      publicSpki: 'spki-1',
      routes: [route('http://192.168.1.20:8080', 'lan')],
      archived: false
    }
    const probe: RouteProbe<WebSocket> = async (candidate) => ({
      hostId: 'hostB',
      connection: new ProbeSocket(host, candidate.url) as unknown as WebSocket,
      historyMode: 'live_only',
      rawAuthReply: {
        host: { id: 'hostB', displayName: 'Studio Mac' },
        device: { id: 'device-1', access: 'view-only', approval: 'approved' },
        canRequestChanges: true,
        changesRequested: false
      }
    })
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: ProbeSocket as unknown as typeof WebSocket,
      savedHost,
      routeProbe: probe
    })
    // A restored credential: the only case that announces the device.
    ;(transport as unknown as { deviceAuth: { record: unknown } }).deviceAuth.record = {
      deviceId: 'device-1',
      credential: 'cred-1'
    }
    try {
      await transport.connect()
      expect(noteDeviceAuthenticated).toHaveBeenCalledWith(
        expect.objectContaining({
          hostId: 'hostB',
          host: { id: 'hostB', displayName: 'Studio Mac' },
          canRequestChanges: true,
          changesRequested: false
        }),
        expect.any(Function)
      )
    } finally {
      transport.dispose()
      setActiveHostId('local')
    }
  })

  it('reconnects after a slow approval instead of counting the wait as host downtime', async () => {
    setActiveHostId('hostB')
    const host = new FakeHost()
    host.hostId = 'hostB'
    const savedHost: SavedHost = {
      id: 'hostB',
      displayName: 'Host One',
      publicSpki: 'spki-1',
      routes: [route('http://192.168.1.20:8080', 'lan')],
      archived: false
    }
    const probe: RouteProbe<WebSocket> = async (candidate) => {
      const socket = new ProbeSocket(host, candidate.url)
      const pending = host.approval === 'pending'
      return {
        hostId: 'hostB',
        connection: socket as unknown as WebSocket,
        historyMode: 'live_only',
        rawAuthReply: {
          host: { id: 'hostB' },
          device: { id: 'device-1', approval: pending ? 'pending' : 'approved' },
          ...(pending ? { approvalCode: 'ABC-123' } : {})
        }
      }
    }
    // No explicit URL: the page-origin client that starts the unreachable clock.
    const transport = new WsAcpTransport({
      WebSocketImpl: ProbeSocket as unknown as typeof WebSocket,
      savedHost,
      routeProbe: probe
    })
    const states: string[] = []
    transport.setConnectionStateListener((state) => states.push(state))
    try {
      await expect(transport.connect()).rejects.toMatchObject({ code: 'DEVICE_PENDING' })
      // The owner approves well past the 10 s unreachable budget.
      await vi.advanceTimersByTimeAsync(12_000)
      host.approval = 'approved'
      await vi.advanceTimersByTimeAsync(1_000)
      await until(() => host.conns[0].closedByClient)
      await vi.advanceTimersByTimeAsync(5_000)
      await until(() => host.conns.length === 2)
      await transport.connect()
      expect(transport.getConnectionState()).toBe('connected')
      expect(states).not.toContain('host-offline')
    } finally {
      transport.dispose()
      setActiveHostId('local')
    }
  })

  it.each([
    'DEVICE_REVOKED',
    'DEVICE_PENDING',
    'protocol_version_mismatch',
    'unauthorized'
  ])('halts saved-host reconnects on %s', async (code) => {
    const probe = vi
      .fn<RouteProbe<WebSocket>>()
      .mockRejectedValue(new AcpTransportError(code, 'refused'))
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      savedHost: {
        id: 'refused',
        displayName: 'Host',
        publicSpki: 'key',
        archived: false,
        routes: [route('https://refused.example', 'lan')]
      },
      routeProbe: probe
    })
    await expect(transport.connect()).rejects.toMatchObject({ code })
    await vi.advanceTimersByTimeAsync(60_000)
    expect(probe).toHaveBeenCalledTimes(1)
    transport.dispose()
  })

  it.each(['A', 'B'])('auth for %s keeps only the same host running', async (id) => {
    setActiveHostId('A')
    const host = new FakeHost()
    host.hostId = id
    const originalLocation = window.location
    const reload = vi.fn()
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...originalLocation, reload }
    })
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class extends ProbeSocket {
        constructor(url: string) {
          super(host, url)
        }
      } as unknown as typeof WebSocket
    })
    try {
      if (id === 'A') {
        await transport.connect()
        expect(reload).toHaveBeenCalledTimes(0)
        expect(host.conns[0].closedByClient).toBe(false)
      } else {
        await expect(transport.connect()).rejects.toBeDefined()
        expect(reload).toHaveBeenCalledTimes(1)
        expect(host.conns[0].closedByClient).toBe(true)
        expect(host.conns[0].received.map((frame) => frame.type)).toEqual(['authenticate'])
        expect(sessionStorage.getItem('troupe.activeHostId')).toBe('B')
      }
    } finally {
      transport.dispose()
      Object.defineProperty(window, 'location', { configurable: true, value: originalLocation })
    }
  })

  it('keeps desktop authentication in the local namespace', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', { configurable: true, value: {} })
    const host = new FakeHost()
    host.hostId = 'remote-id'
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class extends ProbeSocket {
        constructor(url: string) {
          super(host, url)
        }
      } as unknown as typeof WebSocket
    })
    try {
      await transport.connect()
      expect(getActiveHostId()).toBe('local')
      expect(host.conns[0].closedByClient).toBe(false)
    } finally {
      transport.dispose()
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
    }
  })

  it('rejects hostless authentication for a restored remote namespace', async () => {
    setActiveHostId('A')
    const host = new FakeHost()
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class extends ProbeSocket {
        constructor(url: string) {
          super(host, url)
        }
      } as unknown as typeof WebSocket
    })
    await expect(transport.connect()).rejects.toMatchObject({
      code: 'closed'
    })
    expect(host.conns[0].closedByClient).toBe(true)
    expect(host.conns[0].received.map((frame) => frame.type)).toEqual(['authenticate'])
    expect(getActiveHostId()).toBe('A')
    transport.dispose()
  })

  it('reloads when host A authenticates after hostless local activation before mount', async () => {
    const firstHost = new FakeHost()
    const secondHost = new FakeHost()
    secondHost.hostId = 'A'
    const originalLocation = window.location
    const reload = vi.fn()
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...originalLocation, reload }
    })
    const localTransport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class extends ProbeSocket {
        constructor(url: string) {
          super(firstHost, url)
        }
      } as unknown as typeof WebSocket
    })
    const remoteTransport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class extends ProbeSocket {
        constructor(url: string) {
          super(secondHost, url)
        }
      } as unknown as typeof WebSocket
    })
    try {
      await localTransport.connect()
      expect(getActiveHostId()).toBe('local')
      expect(reload).toHaveBeenCalledTimes(0)
      await expect(remoteTransport.connect()).rejects.toMatchObject({ code: 'closed' })
      expect(reload).toHaveBeenCalledTimes(1)
      expect(secondHost.conns[0].closedByClient).toBe(true)
      expect(sessionStorage.getItem('troupe.activeHostId')).toBe('A')
    } finally {
      localTransport.dispose()
      remoteTransport.dispose()
      Object.defineProperty(window, 'location', { configurable: true, value: originalLocation })
    }
  })

  it('uses the unchanged page-origin legacy handshake when no host is saved', async () => {
    const host = new FakeHost()
    const routeProbe = vi.fn<RouteProbe<WebSocket>>()
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class OriginSocket extends ProbeSocket {
        constructor(url: string) {
          super(host, url)
        }
      } as unknown as typeof WebSocket,
      routeProbe
    })

    await transport.connect()

    expect(getActiveHostId()).toBe('local')
    expect(host.conns).toHaveLength(1)
    expect(host.conns[0].routeUrl).toBe('ws://origin.test/ws')
    expect(host.authPayloads).toHaveLength(1)
    expect(host.authPayloads[0]).toMatchObject({ token: 'dev' })
    expect(host.authPayloads[0]).not.toHaveProperty('version')
    expect(routeProbe).not.toHaveBeenCalled()
    transport.dispose()
  })

  it('requires a standby LAN to stay healthy for 10 s before voluntarily replacing a tunnel', async () => {
    const host = new FakeHost()
    const lan = route('http://192.168.1.21:8080', 'lan')
    const tunnel = route('https://standby.example.ts.net', 'tunnel')
    const savedHost: SavedHost = {
      id: 'host-standby',
      displayName: 'Standby Host',
      publicSpki: 'spki-standby',
      routes: [lan, tunnel],
      archived: false
    }
    let lanProbeAttempts = 0
    const probe: RouteProbe<WebSocket> = async (candidate) => {
      if (candidate.url === lan.url) {
        lanProbeAttempts += 1
        if (lanProbeAttempts === 1) throw new Error('LAN not up yet')
      }
      const socket = new ProbeSocket(host, candidate.url)
      return {
        hostId: 'host-standby',
        connection: socket as unknown as WebSocket,
        historyMode: 'live_only',
        runtimePolicy: {
          turnTimeoutMs: 0,
          promptInactivityTimeoutMs: 0,
          permissionReconnectGraceMs: 15_000,
          pingIntervalMs: 20_000,
          pongTimeoutMs: 75_000
        }
      }
    }
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: ProbeSocket as unknown as typeof WebSocket,
      savedHost,
      routeProbe: probe
    })

    const connecting = transport.connect()
    await vi.advanceTimersByTimeAsync(300)
    await connecting
    expect(host.conns[0].routeUrl).toBe(tunnel.url)

    // The standby probe starts after the tunnel connects. Before the full
    // 10 s health window it must not disturb the working tunnel.
    await vi.advanceTimersByTimeAsync(9_900)
    expect(host.conns).toHaveLength(2)
    expect(host.conns[1].routeUrl).toBe(lan.url)
    expect(host.conns[0].ended).toBe(false)

    // At 10 s the healthy LAN becomes eligible; the voluntary move goes through
    // the normal reconnect path, so the old tunnel is closed before the racer
    // uses the direct winner.
    await vi.advanceTimersByTimeAsync(200)
    await until(() => host.conns[0].ended)
    await vi.advanceTimersByTimeAsync(700)
    await until(() => host.conns.length >= 3)
    expect(host.conns[2].routeUrl).toBe(lan.url)
    expect(host.conns[0].ended).toBe(true)
    expect(host.conns[1].ended).toBe(true)

    transport.dispose()
  })

  it('rotates past stale LAN to healthy tailnet before replacing a tunnel', async () => {
    const host = new FakeHost()
    const lan = route('http://192.168.1.21:8080', 'lan')
    const tailnet = route('https://tailnet.example', 'tailnet')
    const tunnel = route('https://standby.example.ts.net', 'tunnel')
    const savedHost: SavedHost = {
      id: 'host-standby',
      displayName: 'Standby Host',
      publicSpki: 'spki-standby',
      routes: [lan, tailnet, tunnel],
      archived: false
    }
    let lanProbeAttempts = 0
    const probe: RouteProbe<WebSocket> = async (candidate) => {
      if (candidate.url === lan.url) {
        lanProbeAttempts += 1
        throw new Error('LAN not up yet')
      }
      if (candidate.url === tailnet.url && lanProbeAttempts < 2) throw new Error('not ready')
      const socket = new ProbeSocket(host, candidate.url)
      return {
        hostId: 'host-standby',
        connection: socket as unknown as WebSocket,
        historyMode: 'live_only',
        runtimePolicy: {
          turnTimeoutMs: 0,
          promptInactivityTimeoutMs: 0,
          permissionReconnectGraceMs: 15_000,
          pingIntervalMs: 20_000,
          pongTimeoutMs: 75_000
        }
      }
    }
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: ProbeSocket as unknown as typeof WebSocket,
      savedHost,
      routeProbe: probe
    })

    const connecting = transport.connect()
    await vi.advanceTimersByTimeAsync(300)
    await connecting
    expect(host.conns[0].routeUrl).toBe(tunnel.url)

    // The standby probe starts after the tunnel connects. Before the full
    // 10 s health window it must not disturb the working tunnel.
    await vi.advanceTimersByTimeAsync(10_900)
    expect(host.conns).toHaveLength(2)
    expect(host.conns[1].routeUrl).toBe(tailnet.url)
    expect(host.conns[0].ended).toBe(false)

    // At 10 s the healthy LAN becomes eligible; the voluntary move goes through
    // the normal reconnect path, so the old tunnel is closed before the racer
    // uses the direct winner.
    await vi.advanceTimersByTimeAsync(200)
    await until(() => host.conns[0].ended)
    await vi.advanceTimersByTimeAsync(700)
    await until(() => host.conns.length >= 3)
    expect(host.conns[2].routeUrl).toBe(tailnet.url)
    expect(host.conns[0].ended).toBe(true)
    expect(host.conns[1].ended).toBe(true)

    transport.dispose()
  })

  it('does not race alternate routes until compatible route authentication is injected', async () => {
    const host = new FakeHost()
    const lan = route('http://192.168.1.22:8080', 'lan')
    const savedHost: SavedHost = {
      id: 'host-unraced',
      displayName: 'Unraced Host',
      publicSpki: 'spki-unraced',
      routes: [lan],
      archived: false
    }
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class OriginSocket extends ProbeSocket {
        constructor(url: string) {
          super(host, url)
        }
      } as unknown as typeof WebSocket,
      savedHost
    })

    await transport.connect()

    expect(getActiveHostId()).toBe('local')
    expect(host.conns).toHaveLength(1)
    expect(host.conns[0].routeUrl).toBe('ws://origin.test/ws')
    expect(host.authPayloads).toHaveLength(1)
    expect(host.authPayloads[0]).toMatchObject({ token: 'dev' })
    transport.dispose()
  })

  it('activates challenge hostId on unsigned legacy auth when reply omits host (plain-http LAN parity)', async () => {
    // Plain-http LAN lacks WebCrypto subtle -> deviceSecurityState() === 'secureContextRequired'.
    vi.stubGlobal('crypto', { randomUUID: crypto.randomUUID.bind(crypto) })
    const host = new FakeHost()
    host.challengeHostId = 'lan-host-1'
    const originalLocation = window.location
    const reload = vi.fn()
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...originalLocation, reload }
    })

    try {
      const initial = new WsAcpTransport({
        url: 'ws://192.168.1.20:8080/ws',
        WebSocketImpl: class extends ProbeSocket {
          constructor(url: string) {
            super(host, url)
          }
        } as unknown as typeof WebSocket
      })
      try {
        await initial.connect()
        expect(getActiveHostId()).toBe('lan-host-1')
        expect(reload).toHaveBeenCalledTimes(0)
        expect(host.authPayloads[0]).not.toHaveProperty('version')
      } finally {
        initial.dispose()
      }

      // Restored after reload on the same host: connects cleanly with no throw or reload loop.
      __resetHostAuthenticationForTesting()
      setActiveHostId('lan-host-1')
      const restored = new WsAcpTransport({
        url: 'ws://192.168.1.20:8080/ws',
        WebSocketImpl: class extends ProbeSocket {
          constructor(url: string) {
            super(host, url)
          }
        } as unknown as typeof WebSocket
      })
      try {
        await restored.connect()
        expect(getActiveHostId()).toBe('lan-host-1')
        expect(reload).toHaveBeenCalledTimes(0)
        expect(host.conns[1].closedByClient).toBe(false)
      } finally {
        restored.dispose()
      }

      // Restored on lan-host-1, server challenge now identifies lan-host-2: triggers reload to lan-host-2.
      __resetHostAuthenticationForTesting()
      setActiveHostId('lan-host-1')
      host.challengeHostId = 'lan-host-2'
      const switched = new WsAcpTransport({
        url: 'ws://192.168.1.20:8080/ws',
        WebSocketImpl: class extends ProbeSocket {
          constructor(url: string) {
            super(host, url)
          }
        } as unknown as typeof WebSocket
      })
      try {
        await expect(switched.connect()).rejects.toMatchObject({ code: 'closed' })
        expect(reload).toHaveBeenCalledTimes(1)
        expect(sessionStorage.getItem('troupe.activeHostId')).toBe('lan-host-2')
      } finally {
        switched.dispose()
      }
    } finally {
      vi.unstubAllGlobals()
      Object.defineProperty(window, 'location', { configurable: true, value: originalLocation })
    }
  })

  it('activates host id even when reply carries a partial host object without full v2 metadata', async () => {
    const host = new FakeHost()
    host.partialHostId = 'partial-host-1'
    const originalLocation = window.location
    const reload = vi.fn()
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...originalLocation, reload }
    })

    const initial = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class extends ProbeSocket {
        constructor(url: string) {
          super(host, url)
        }
      } as unknown as typeof WebSocket
    })
    const seenHostIds: Array<string | null> = []
    initial.onAuthenticatedHostChange((id) => seenHostIds.push(id))
    try {
      await initial.connect()
      expect(getActiveHostId()).toBe('partial-host-1')
      expect(initial.getAuthenticatedHostId()).toBe('partial-host-1')
      expect(seenHostIds).toEqual(['partial-host-1'])
      expect(reload).toHaveBeenCalledTimes(0)
    } finally {
      initial.dispose()
    }

    __resetHostAuthenticationForTesting()
    setActiveHostId('other-host')
    const mismatched = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: class extends ProbeSocket {
        constructor(url: string) {
          super(host, url)
        }
      } as unknown as typeof WebSocket
    })
    try {
      await expect(mismatched.connect()).rejects.toMatchObject({ code: 'closed' })
      expect(reload).toHaveBeenCalledTimes(1)
      expect(sessionStorage.getItem('troupe.activeHostId')).toBe('partial-host-1')
    } finally {
      mismatched.dispose()
      Object.defineProperty(window, 'location', { configurable: true, value: originalLocation })
    }
  })

  it('notifies onAuthenticatedHostChange on route-raced authentication so a cold push deep link resolves', async () => {
    const host = new FakeHost()
    const lan = route('http://192.168.1.20:8080', 'lan')
    const tunnel = route('https://host-race.example.ts.net', 'tunnel')
    const savedHost: SavedHost = {
      id: 'host-race-1',
      displayName: 'Raced Host',
      publicSpki: 'spki-race-1',
      routes: [lan, tunnel],
      archived: false
    }
    const probe: RouteProbe<WebSocket> = async (candidate) => {
      const socket = new ProbeSocket(host, candidate.url)
      return {
        hostId: 'host-race-1',
        connection: socket as unknown as WebSocket,
        historyMode: 'live_only'
      }
    }
    const transport = new WsAcpTransport({
      url: 'ws://origin.test/ws',
      WebSocketImpl: ProbeSocket as unknown as typeof WebSocket,
      savedHost,
      routeProbe: probe
    })

    const notifiedHostIds: Array<string | null> = []
    const navigatedChats: string[] = []
    const target = parsePushDeepLinkFromSearch('?host=host-race-1&chat=chat-raced-42')!
    const deps = {
      getAuthenticatedHostId: () => transport.getAuthenticatedHostId(),
      getStoredHostId: () => null,
      findSavedHostIdForOrigin: async () => null,
      findSavedHostRouteUrl: async () => null,
      navigateToSavedHost: vi.fn(),
      origin: 'https://host-race.example.ts.net',
      isOnline: () => true,
      hasCachedSession: () => false,
      openCachedChat: vi.fn(),
      navigateToChat: (chatId: string) => {
        navigatedChats.push(chatId)
      },
      openHostHome: vi.fn()
    }

    try {
      // Cold start before route-race finishes: deep link waits as pending-host.
      expect(transport.getAuthenticatedHostId()).toBeNull()
      const initialOutcome = await handlePushDeepLink(target, deps)
      expect(initialOutcome).toBe('pending-host')
      expect(navigatedChats).toEqual([])

      let resolvedAfterRace: Promise<string> | null = null
      transport.onAuthenticatedHostChange((hostId) => {
        notifiedHostIds.push(hostId)
        if (hostId) {
          resolvedAfterRace = handlePushDeepLink(target, deps)
        }
      })

      await transport.connect()

      expect(transport.getAuthenticatedHostId()).toBe('host-race-1')
      expect(notifiedHostIds).toEqual(['host-race-1'])
      expect(resolvedAfterRace).not.toBeNull()
      expect(await resolvedAfterRace!).toBe('navigated')
      expect(navigatedChats).toEqual(['chat-raced-42'])
    } finally {
      transport.dispose()
    }
  })
})
