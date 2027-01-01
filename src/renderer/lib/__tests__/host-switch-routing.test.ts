import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { HOST_OFFLINE_PROBE_INTERVAL_MS } from '../acp-transport/host-offline'
import {
  type AcpConnectionState,
  INITIAL_UNREACHABLE_BUDGET_MS,
  WsAcpTransport
} from '../acp-transport/ws-transport'
import { __resetActiveHostRouteForTesting } from '../active-host-route'
import { setActiveRemoteRoute } from '../active-remote-route'
import {
  __resetHostAuthenticationForTesting,
  getActiveHostId,
  setActiveHostId
} from '../host-context'
import { selectBestRouteForDesktopBrowser } from '../host-management'
import { getJson, servedPageAgeMs, serverBase } from '../ipc/http'
import { __resetPageHostForTesting, notePageOriginHandshake } from '../page-host'
import { ROUTE_FALLBACK_DELAY_MS } from '../route-racer'
import {
  __resetSavedHostsForTesting,
  createSavedHostStore,
  type SavedHost,
  savedHostsStore
} from '../saved-hosts'
import { __resetServerCapabilityCache } from '../tauri-runtime'
import { authHeader, clearWebAuthToken, setWebAuthToken } from '../web-auth-token'
import { WebStoreSocket } from '../web-persistence-api'
import { WebTerminalClient } from '../web-terminal-api'

// Real signing runs on other threads, in real time, while these tests step a fake clock: on a busy
// machine the clock passed the handshake's limit first.
vi.mock('../device-credential', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../device-credential')>()),
  generateDeviceKey: async () => ({ privateKey: {} as CryptoKey, publicSpki: 'device-spki' }),
  signDeviceChallenge: async () => 'signature'
}))
vi.mock('../device-credential-store', () => {
  const records = new Map<string, unknown>()
  return {
    loadDeviceCredential: vi.fn(async (hostId: string) => records.get(hostId)),
    saveDeviceCredential: vi.fn(async (hostId: string, record: unknown) => {
      records.set(hostId, record)
    }),
    clearDeviceCredential: vi.fn(async (hostId: string) => {
      records.delete(hostId)
    })
  }
})
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/web-auth-gate', () => ({
  flagDeviceAuthenticated: vi.fn(),
  flagDeviceWaiting: vi.fn(),
  flagWebAuthUnauthorized: vi.fn(),
  getWebAuthGateState: () => ({ status: 'ok', submitting: false })
}))
vi.mock('@/lib/web-protocol-reload', () => ({
  handleProtocolVersionMismatch: vi.fn(),
  clearProtocolMismatchLatch: vi.fn()
}))

const originalLocation = window.location
const nextTurn = globalThis.setImmediate

/** Waits until `check` passes, for turns of the event loop and not for time: no clock is involved. */
async function soon(check: () => void): Promise<void> {
  for (let turn = 0; turn < 200; turn += 1) {
    try {
      check()
      return
    } catch {
      await new Promise((resolve) => nextTurn(resolve))
    }
  }
  check()
}

function stubOrigin(href: string): void {
  const url = new URL(href)
  Object.defineProperty(window, 'location', {
    configurable: true,
    value: {
      href: url.href,
      origin: url.origin,
      protocol: url.protocol,
      host: url.host,
      hostname: url.hostname,
      pathname: url.pathname,
      search: url.search,
      hash: url.hash,
      assign: vi.fn(),
      reload: vi.fn()
    }
  })
}

class RecordingWebSocket {
  static readonly CONNECTING = 0
  static readonly OPEN = 1
  static readonly CLOSING = 2
  static readonly CLOSED = 3
  static openedUrls: string[] = []
  static instances: RecordingWebSocket[] = []

  readyState = RecordingWebSocket.OPEN
  onopen: ((ev?: unknown) => void) | null = null
  onmessage: ((ev: { data: string }) => void) | null = null
  onerror: ((ev?: unknown) => void) | null = null
  onclose: ((ev?: { code?: number; reason?: string }) => void) | null = null
  sent: string[] = []

  constructor(readonly url: string) {
    RecordingWebSocket.openedUrls.push(url)
    RecordingWebSocket.instances.push(this)
  }

  send(data: string): void {
    this.sent.push(data)
  }

  close(): void {
    this.readyState = RecordingWebSocket.CLOSED
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  RecordingWebSocket.openedUrls = []
  RecordingWebSocket.instances = []
  __resetActiveHostRouteForTesting()
  __resetHostAuthenticationForTesting()
  __resetSavedHostsForTesting()
  __resetPageHostForTesting()
  __resetServerCapabilityCache()
  stubOrigin('https://host-a.example.com/')
  // Host A served this page: its socket on the page origin authenticated as host A. Without it,
  // which tests ran first decided whether the page-origin /health lookup was still pending.
  notePageOriginHandshake('wss://host-a.example.com/ws', 'host-a')
})

afterEach(() => {
  clearWebAuthToken()
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  __resetActiveHostRouteForTesting()
  __resetHostAuthenticationForTesting()
  __resetSavedHostsForTesting()
  __resetPageHostForTesting()
  // Each route change, the resets above too, asks the page's `/health` whether the server takes
  // writes, and asks again on a timer. Left running, it did so in a later test.
  __resetServerCapabilityCache()
  Object.defineProperty(window, 'location', { configurable: true, value: originalLocation })
})

describe('servedPageAgeMs', () => {
  it('dates the page of the host it came from, by the wall clock', () => {
    const now = vi.spyOn(Date, 'now').mockReturnValue(performance.timeOrigin + 90_000)
    expect(servedPageAgeMs()).toBeCloseTo(90_000, 0)
    now.mockRestore()
  })

  it('is null for a page that Back or a restored tab took from the browser cache', () => {
    const entries = performance.getEntriesByType
    performance.getEntriesByType = () => [{ type: 'back_forward' } as unknown as PerformanceEntry]
    try {
      expect(servedPageAgeMs()).toBeNull()
    } finally {
      performance.getEntriesByType = entries
    }
  })

  it('is null for a host behind a relay path of the page origin', () => {
    setActiveRemoteRoute({
      hostId: 'host-b',
      hostPublicSpki: 'spki',
      route: { kind: 'relay', url: 'https://host-a.example.com' }
    })
    expect(serverBase()).toBe('https://host-a.example.com/v1/relay/host-b')
    expect(servedPageAgeMs()).toBeNull()
    setActiveRemoteRoute(null)
  })
})

describe('saved-host transport routing after switchHost reload', () => {
  it('routes ws-transport, store socket, terminal socket, and serverBase to host B instead of page origin A', async () => {
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-a', displayName: 'Host A', publicSpki: 'spki-a', generation: 1 },
      [{ url: 'https://host-a.example.com', kind: 'tunnel', source: 'advertised' }]
    )
    await store.upsertHost(
      { id: 'host-b', displayName: 'Host B', publicSpki: 'spki-b', generation: 1 },
      [{ url: 'https://host-b.example.com', kind: 'tunnel', source: 'advertised' }]
    )

    // Simulate reload after switchHost('host-b') on a page served by Host A with A's bearer token.
    setWebAuthToken('host-a-secret')
    setActiveHostId('host-b')

    const probedRoutes: string[] = []
    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket,
      routeProbe: async (route, _signal, host) => {
        probedRoutes.push(route.url)
        const ws = new RecordingWebSocket(`${route.url.replace('https:', 'wss:')}/ws`)
        return {
          hostId: host.id,
          connection: ws as unknown as WebSocket,
          historyMode: 'server'
        }
      }
    })

    await transport.connect()

    expect(probedRoutes).toEqual(['https://host-b.example.com'])
    expect(getActiveHostId()).toBe('host-b')
    expect(window.location.reload).not.toHaveBeenCalled()
    expect(serverBase()).toBe('https://host-b.example.com')
    expect(servedPageAgeMs()).toBeNull()
    // Host A's page-origin bearer token must never be sent to Host B REST routes.
    expect(authHeader()).toBeUndefined()
    const fetchMock = vi.fn(
      async () =>
        ({
          ok: true,
          status: 200,
          json: async () => ({ success: true, data: { ok: true } })
        }) as unknown as Response
    )
    vi.stubGlobal('fetch', fetchMock)
    await getJson('/api/status')
    expect(fetchMock).toHaveBeenCalledWith(
      'https://host-b.example.com/api/status',
      expect.objectContaining({ headers: undefined })
    )

    // Store socket (no explicit URL) connects to Host B's /ws without Host A's bearer token,
    // and coalesces concurrent connect() calls into one socket while resolving routes.
    const countBeforeStore = RecordingWebSocket.instances.length
    const storeSocket = new WebStoreSocket({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    const storeConnect = Promise.all([storeSocket.connect(), storeSocket.connect()])
    await soon(() => expect(RecordingWebSocket.instances.length).toBeGreaterThan(countBeforeStore))
    expect(RecordingWebSocket.instances.length).toBe(countBeforeStore + 1)
    const storeWs = RecordingWebSocket.instances.at(-1)!
    expect(storeWs.url).toBe('wss://host-b.example.com/ws')
    storeWs.onopen?.()
    await soon(() => expect(storeWs.sent.length).toBeGreaterThan(0))
    expect(storeWs.sent[0]).not.toContain('host-a-secret')
    const authFrame = JSON.parse(storeWs.sent[0]) as { id: string }
    storeWs.onmessage?.({
      data: JSON.stringify({ id: authFrame.id, ok: true, payload: { host: { id: 'host-b' } } })
    })
    await storeConnect
    storeWs.close()

    // Terminal socket (no explicit URL) connects to Host B's /terminal/ws without Host A's bearer token.
    const countBeforeTerm = RecordingWebSocket.instances.length
    const terminalClient = new WebTerminalClient(
      undefined,
      RecordingWebSocket as unknown as typeof WebSocket
    )
    const termConnect = terminalClient.connect()
    await soon(() => expect(RecordingWebSocket.instances.length).toBeGreaterThan(countBeforeTerm))
    const termWs = RecordingWebSocket.instances.at(-1)!
    expect(termWs.url).toBe('wss://host-b.example.com/terminal/ws')
    termWs.onopen?.()
    await soon(() => expect(termWs.sent.length).toBeGreaterThan(0))
    expect(termWs.sent[0]).not.toContain('host-a-secret')
    const termAuth = JSON.parse(termWs.sent[0]) as { id: string }
    termWs.onmessage?.({
      data: JSON.stringify({
        id: termAuth.id,
        success: true,
        data: { host: { id: 'host-b' } }
      })
    })
    await termConnect
    terminalClient.dispose()
    transport.dispose()

    expect(
      RecordingWebSocket.openedUrls.every((u) => u.startsWith('wss://host-b.example.com/'))
    ).toBe(true)
  })

  it('transitions an unreachable selected host to host-offline within bounded time and probes its routes in the background', async () => {
    vi.useFakeTimers()
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-a', displayName: 'Host A', publicSpki: 'spki-a', generation: 1 },
      [{ url: 'https://host-a.example.com', kind: 'tunnel', source: 'advertised' }]
    )
    await store.upsertHost(
      { id: 'host-b', displayName: 'Host B', publicSpki: 'spki-b', generation: 1 },
      [{ url: 'https://host-b.example.com', kind: 'tunnel', source: 'advertised' }]
    )

    setActiveHostId('host-b')

    let hostBOnline = false
    const probedHealthUrls: string[] = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        probedHealthUrls.push(url)
        if (url.startsWith('https://host-a.example.com/')) {
          return { ok: true, status: 200 } as Response
        }
        if (hostBOnline && url.startsWith('https://host-b.example.com/')) {
          return { ok: true, status: 200 } as Response
        }
        throw new Error('ECONNREFUSED')
      })
    )

    const states: AcpConnectionState[] = []
    let probeCalls = 0
    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket,
      routeProbe: async (route, _signal, host) => {
        probeCalls += 1
        if (!hostBOnline) throw new Error('host unreachable')
        const ws = new RecordingWebSocket(`${route.url.replace('https:', 'wss:')}/ws`)
        return { hostId: host.id, connection: ws as unknown as WebSocket }
      }
    })
    transport.setConnectionStateListener((state) => states.push(state))

    const initialConnect = transport.connect().catch(() => {})
    await vi.advanceTimersByTimeAsync(INITIAL_UNREACHABLE_BUDGET_MS + 5_000)
    await initialConnect

    expect(probeCalls).toBeGreaterThanOrEqual(2)
    expect(transport.getConnectionState()).toBe('host-offline')
    expect(states).toContain('host-offline')

    // Background monitor probes Host B's /health (never Host A's page origin).
    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS)
    expect(probedHealthUrls).toContain('https://host-b.example.com/health')
    expect(probedHealthUrls.some((u) => u.startsWith('https://host-a.example.com/'))).toBe(false)
    expect(transport.getConnectionState()).toBe('host-offline')

    // When Host B comes back, the background probe transitions to reconnecting -> connected.
    hostBOnline = true
    await vi.advanceTimersByTimeAsync(
      HOST_OFFLINE_PROBE_INTERVAL_MS + ROUTE_FALLBACK_DELAY_MS + 500
    )
    expect(transport.getConnectionState()).toBe('connected')

    transport.dispose()
  })

  it('desktop route racing picks the healthy fallback route when routes[0] is unreachable and returns null when all fail', async () => {
    vi.useFakeTimers()
    const hostsStore = createSavedHostStore()
    const host: SavedHost = await hostsStore.upsertHost(
      { id: 'host-b', displayName: 'Cloud Box', publicSpki: 'spki-b', generation: 1 },
      [
        { url: 'http://192.168.1.50:8080', kind: 'lan', source: 'advertised' },
        { url: 'https://beta.example.com', kind: 'tunnel', source: 'advertised' }
      ]
    )

    const probed: string[] = []
    const promise = selectBestRouteForDesktopBrowser(host, {
      epoch: 7,
      hostsStore,
      probe: async (route, _signal, identity) => {
        probed.push(route.url)
        if (route.url === 'http://192.168.1.50:8080') throw new Error('LAN unreachable')
        return { hostId: identity.id, connection: route.url }
      }
    })

    await vi.advanceTimersByTimeAsync(ROUTE_FALLBACK_DELAY_MS + 50)
    const winner = await promise

    expect(probed).toEqual(['http://192.168.1.50:8080', 'https://beta.example.com'])
    expect(winner).toBe('https://beta.example.com')

    // When every route fails, returns null rather than opening a dead routes[0] URL.
    const deadPromise = selectBestRouteForDesktopBrowser(host, {
      epoch: 7,
      hostsStore,
      probe: async () => {
        throw new Error('offline')
      }
    })
    await vi.advanceTimersByTimeAsync(ROUTE_FALLBACK_DELAY_MS + 50)
    expect(await deadPromise).toBeNull()
  })

  it('falls back to the page-origin socket on reload when the active saved host advertised no routes (loopback server)', async () => {
    stubOrigin('http://127.0.0.1:8188/')
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-loopback', displayName: 'Loopback', publicSpki: 'spki-loop', generation: 1 },
      []
    )
    setActiveHostId('host-loopback')

    const routeProbe = vi.fn()
    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket,
      routeProbe
    })

    const connectPromise = transport.connect()
    await soon(() => expect(RecordingWebSocket.instances.length).toBe(1))
    const ws = RecordingWebSocket.instances[0]
    expect(ws.url).toBe('ws://127.0.0.1:8188/ws')
    expect(routeProbe).not.toHaveBeenCalled()

    ws.onopen?.()
    ws.onmessage?.({
      data: JSON.stringify({ sid: null, seq: 0, type: 'auth_required', payload: {} })
    })
    ws.onmessage?.({
      data: JSON.stringify({
        sid: null,
        seq: 0,
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-loopback',
          publicSpki: 'spki-loop',
          carrier: 'ws',
          nonce: 'server-nonce',
          expiresAt: Date.now() + 30_000
        }
      })
    })
    await soon(() => expect(ws.sent.length).toBeGreaterThan(0))
    const authFrame = JSON.parse(ws.sent[0]) as { id: string }
    ws.onmessage?.({
      data: JSON.stringify({
        id: authFrame.id,
        ok: true,
        payload: { host: { id: 'host-loopback' } }
      })
    })
    await connectPromise

    expect(transport.getConnectionState()).toBe('connected')
    transport.dispose()
  })

  it('keeps host B selected and enters host-offline instead of connecting to page host A when B has no usable routes', async () => {
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-a', displayName: 'Host A', publicSpki: 'spki-a', generation: 1 },
      [{ url: 'https://host-a.example.com', kind: 'tunnel', source: 'advertised' }]
    )
    // B has only an http:// route on an https:// page (unusable), and also test zero-route B.
    await store.upsertHost(
      { id: 'host-b', displayName: 'Host B', publicSpki: 'spki-b', generation: 1 },
      [{ url: 'http://192.168.1.99:8080', kind: 'lan', source: 'advertised' }]
    )
    setActiveHostId('host-b')

    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    await expect(transport.connect()).rejects.toThrow()
    expect(transport.getConnectionState()).toBe('host-offline')
    expect(RecordingWebSocket.openedUrls).toEqual([])
    expect(getActiveHostId()).toBe('host-b')
    expect(window.location.reload).not.toHaveBeenCalled()
    transport.dispose()

    const storeSocket = new WebStoreSocket({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    await expect(storeSocket.connect()).rejects.toMatchObject({ code: 'HOST_OFFLINE' })
    expect(RecordingWebSocket.openedUrls).toEqual([])

    const terminalClient = new WebTerminalClient(
      undefined,
      RecordingWebSocket as unknown as typeof WebSocket
    )
    await expect(terminalClient.connect()).rejects.toThrow(
      'Selected host has no usable route from this page'
    )
    expect(RecordingWebSocket.openedUrls).toEqual([])
    terminalClient.dispose()

    // Route-less host B while page origin belongs to host A also stays offline instead of reloading to A.
    await store.upsertHost(
      { id: 'host-c', displayName: 'Host C', publicSpki: 'spki-c', generation: 1 },
      []
    )
    setActiveHostId('host-c')
    const transportC = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    await expect(transportC.connect()).rejects.toThrow()
    expect(transportC.getConnectionState()).toBe('host-offline')
    expect(RecordingWebSocket.openedUrls).toEqual([])
    expect(getActiveHostId()).toBe('host-c')
    transportC.dispose()
  })

  it('a route-less saved host on another host page stays host-offline — that page /health is not its answer (#2380 v1a)', async () => {
    vi.useFakeTimers()
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-a', displayName: 'Host A', publicSpki: 'spki-a', generation: 1 },
      [{ url: 'https://host-a.example.com', kind: 'tunnel', source: 'advertised' }]
    )
    await store.upsertHost(
      { id: 'host-c', displayName: 'Host C', publicSpki: 'spki-c', generation: 1 },
      []
    )
    setActiveHostId('host-c')

    // Host A's /health answers — but host A serves this page's origin, so it
    // must never count as host C answering.
    const fetchMock = vi.fn(async () => ({ ok: true, status: 200 }) as Response)
    vi.stubGlobal('fetch', fetchMock)

    const states: AcpConnectionState[] = []
    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    transport.setConnectionStateListener((state) => states.push(state))
    await expect(transport.connect()).rejects.toThrow()
    expect(transport.getConnectionState()).toBe('host-offline')

    // Several fast probes and one slow cadence later: the page-origin probe
    // was never even attempted for an origin another saved host owns — no
    // 'reconnecting' flip and no churn back through 'host-offline'.
    await vi.advanceTimersByTimeAsync(
      INITIAL_UNREACHABLE_BUDGET_MS + HOST_OFFLINE_PROBE_INTERVAL_MS + 1_000
    )
    expect(fetchMock).not.toHaveBeenCalled()
    expect(states).not.toContain('reconnecting')
    expect(transport.getConnectionState()).toBe('host-offline')
    transport.dispose()
  })

  it('transitions a direct (non-raced) unreachable selected host to host-offline and probes routes beyond the first 3', async () => {
    vi.useFakeTimers()
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-a', displayName: 'Host A', publicSpki: 'spki-a', generation: 1 },
      [{ url: 'https://host-a.example.com', kind: 'tunnel', source: 'advertised' }]
    )
    await store.upsertHost(
      { id: 'host-b', displayName: 'Host B', publicSpki: 'spki-b', generation: 1 },
      [
        { url: 'https://r1.host-b.example.com', kind: 'tunnel', source: 'advertised' },
        { url: 'https://r2.host-b.example.com', kind: 'tunnel', source: 'advertised' },
        { url: 'https://r3.host-b.example.com', kind: 'tunnel', source: 'advertised' },
        { url: 'https://r4.host-b.example.com', kind: 'tunnel', source: 'advertised' }
      ]
    )
    setActiveHostId('host-b')

    const probedHealthUrls: string[] = []
    let fourthOnline = false
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        probedHealthUrls.push(url)
        if (fourthOnline && url === 'https://r4.host-b.example.com/health') {
          return { ok: true, status: 200 } as Response
        }
        throw new Error('ECONNREFUSED')
      })
    )

    class ImmediateCloseWebSocket extends RecordingWebSocket {
      constructor(url: string) {
        super(url)
        queueMicrotask(() => {
          this.onclose?.({ code: 1006 })
        })
      }
    }

    const transport = new WsAcpTransport({
      WebSocketImpl: ImmediateCloseWebSocket as unknown as typeof WebSocket
    })
    const initial = transport.connect().catch(() => {})
    await vi.advanceTimersByTimeAsync(INITIAL_UNREACHABLE_BUDGET_MS + 5_000)
    await initial

    expect(transport.getConnectionState()).toBe('host-offline')

    // Offline monitor probes in batches and reaches the 4th saved route too.
    fourthOnline = true
    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS)
    expect(probedHealthUrls).toContain('https://r4.host-b.example.com/health')

    transport.dispose()
  })

  it('reaches host-offline on the same unreachable budget when the host dies mid-session (#2380 v1a)', async () => {
    vi.useFakeTimers()
    stubOrigin('http://127.0.0.1:8188/')
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-loopback', displayName: 'Loopback', publicSpki: 'spki-loop', generation: 1 },
      []
    )
    setActiveHostId('host-loopback')

    // The offline monitor's /health probes must never hit a real socket.
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new Error('ECONNREFUSED')
      })
    )

    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    const connectPromise = transport.connect()
    await soon(() => expect(RecordingWebSocket.instances.length).toBe(1))
    const ws = RecordingWebSocket.instances[0]
    ws.onopen?.()
    ws.onmessage?.({
      data: JSON.stringify({ sid: null, seq: 0, type: 'auth_required', payload: {} })
    })
    ws.onmessage?.({
      data: JSON.stringify({
        sid: null,
        seq: 0,
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-loopback',
          publicSpki: 'spki-loop',
          carrier: 'ws',
          nonce: 'server-nonce',
          expiresAt: Date.now() + 30_000
        }
      })
    })
    await soon(() => expect(ws.sent.length).toBeGreaterThan(0))
    const authFrame = JSON.parse(ws.sent[0]) as { id: string }
    ws.onmessage?.({
      data: JSON.stringify({
        id: authFrame.id,
        ok: true,
        payload: { host: { id: 'host-loopback' } }
      })
    })
    await connectPromise
    expect(transport.getConnectionState()).toBe('connected')

    // The host dies mid-session: the live socket drops and every reconnect
    // socket closes before it can authenticate. The SAME 10s / 2-attempt
    // budget that gates a cold boot must now move the transport to
    // 'host-offline' — before this fix it retried forever.
    ws.onclose?.({ code: 1006 })
    for (let i = 0; i < 8 && transport.getConnectionState() !== 'host-offline'; i += 1) {
      const before = RecordingWebSocket.instances.length
      await vi.advanceTimersByTimeAsync(3_000)
      for (const inst of RecordingWebSocket.instances.slice(before)) {
        inst.onclose?.({ code: 1006 })
      }
    }

    expect(transport.getConnectionState()).toBe('host-offline')
    transport.dispose()
  })

  it('a flapping link that re-authenticates every drop never trips the mid-session host-offline gate (#2380 v1a)', async () => {
    vi.useFakeTimers()
    stubOrigin('http://127.0.0.1:8188/')
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-flap', displayName: 'Flap', publicSpki: 'spki-flap', generation: 1 },
      []
    )
    setActiveHostId('host-flap')
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new Error('ECONNREFUSED')
      })
    )

    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })

    // Drive one socket through open → auth_required → authChallenge → ok so
    // the transport fully authenticates on it.
    const authenticateInstance = async (ws: RecordingWebSocket): Promise<void> => {
      ws.onopen?.()
      ws.onmessage?.({
        data: JSON.stringify({ sid: null, seq: 0, type: 'auth_required', payload: {} })
      })
      ws.onmessage?.({
        data: JSON.stringify({
          sid: null,
          seq: 0,
          type: 'authChallenge',
          payload: {
            version: 2,
            hostId: 'host-flap',
            publicSpki: 'spki-flap',
            carrier: 'ws',
            nonce: 'server-nonce',
            expiresAt: Date.now() + 30_000
          }
        })
      })
      await soon(() => expect(ws.sent.length).toBeGreaterThan(0))
      const authFrame = JSON.parse(ws.sent[0]) as { id: string }
      ws.onmessage?.({
        data: JSON.stringify({
          id: authFrame.id,
          ok: true,
          payload: { host: { id: 'host-flap' } }
        })
      })
      // The ok reply resolves the async `authenticate` request handler; let its
      // microtask chain reach the auth-success reset before the next drop.
      await vi.advanceTimersByTimeAsync(0)
    }

    const connectPromise = transport.connect()
    await soon(() => expect(RecordingWebSocket.instances.length).toBe(1))
    await authenticateInstance(RecordingWebSocket.instances[0])
    await connectPromise
    expect(transport.getConnectionState()).toBe('connected')

    // The link flaps: every drop is followed by a reconnect that answers the
    // challenge again, all inside the 20s stability window so the backoff
    // ladder's attempt counter keeps climbing past INITIAL_UNREACHABLE_ATTEMPTS.
    // The host-offline gate must count only retries the host never answered —
    // a reachable host may not be convicted by the ladder position.
    // Poll in small steps so each retry socket authenticates the moment it
    // appears — an un-authed socket past the 10s handshake budget is itself
    // counted as an unanswered retry.
    const nextSocket = async (before: number): Promise<RecordingWebSocket[]> => {
      for (let step = 0; step < 48 && RecordingWebSocket.instances.length === before; step += 1) {
        await vi.advanceTimersByTimeAsync(250)
      }
      return RecordingWebSocket.instances.slice(before)
    }

    for (let cycle = 0; cycle < 5; cycle += 1) {
      const dropped = RecordingWebSocket.instances[RecordingWebSocket.instances.length - 1]
      dropped.onclose?.({ code: 1006 })
      const fresh = await nextSocket(RecordingWebSocket.instances.length)
      expect(fresh.length).toBeGreaterThan(0)
      for (const inst of fresh) {
        await authenticateInstance(inst)
      }
      expect(transport.getConnectionState()).not.toBe('host-offline')
    }

    // When the host then genuinely dies (every retry closes unanswered) the
    // same budget still convicts it.
    const deadDrop = RecordingWebSocket.instances[RecordingWebSocket.instances.length - 1]
    deadDrop.onclose?.({ code: 1006 })
    for (let i = 0; i < 8 && transport.getConnectionState() !== 'host-offline'; i += 1) {
      const fresh = await nextSocket(RecordingWebSocket.instances.length)
      for (const inst of fresh) {
        inst.onclose?.({ code: 1006 })
      }
    }
    expect(transport.getConnectionState()).toBe('host-offline')
    transport.dispose()
  })

  it('a mid-session 1001 restart rides the reconnect banner and recovers without the offline screen (#2380 v1a)', async () => {
    vi.useFakeTimers()
    stubOrigin('http://127.0.0.1:8188/')
    const store = savedHostsStore()
    await store.upsertHost(
      {
        id: 'host-restart',
        displayName: 'Restart',
        publicSpki: 'spki-rs',
        generation: 1
      },
      []
    )
    setActiveHostId('host-restart')
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new Error('ECONNREFUSED')
      })
    )

    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    const states: AcpConnectionState[] = []
    transport.setConnectionStateListener((state) => states.push(state))

    const authenticateInstance = async (ws: RecordingWebSocket): Promise<void> => {
      ws.onopen?.()
      ws.onmessage?.({
        data: JSON.stringify({ sid: null, seq: 0, type: 'auth_required', payload: {} })
      })
      ws.onmessage?.({
        data: JSON.stringify({
          sid: null,
          seq: 0,
          type: 'authChallenge',
          payload: {
            version: 2,
            hostId: 'host-restart',
            publicSpki: 'spki-rs',
            carrier: 'ws',
            nonce: 'server-nonce',
            expiresAt: Date.now() + 30_000
          }
        })
      })
      await soon(() => expect(ws.sent.length).toBeGreaterThan(0))
      const authFrame = JSON.parse(ws.sent[0]) as { id: string }
      ws.onmessage?.({
        data: JSON.stringify({
          id: authFrame.id,
          ok: true,
          payload: { host: { id: 'host-restart' } }
        })
      })
      // The ok reply resolves the async `authenticate` request handler; let its
      // microtask chain reach the auth-success reset before the next drop.
      await vi.advanceTimersByTimeAsync(0)
    }

    const connectPromise = transport.connect()
    await soon(() => expect(RecordingWebSocket.instances.length).toBe(1))
    await authenticateInstance(RecordingWebSocket.instances[0])
    await connectPromise
    expect(transport.getConnectionState()).toBe('connected')

    // The host stops on purpose (SIGTERM → Close(1001)). A routine restart
    // must not flash the offline screen: the transport rides the quiet
    // unreachable window on 'reconnecting' while fast /health probes and the
    // socket backoff look for the answer.
    RecordingWebSocket.instances[0].onclose?.({ code: 1001 })
    expect(transport.getConnectionState()).toBe('reconnecting')

    // ~2.5s of refused retries (a restart's ECONNREFUSED window): still no
    // 'host-offline' — the elapsed budget has not run out.
    for (let step = 0; step < 10; step += 1) {
      const before = RecordingWebSocket.instances.length
      await vi.advanceTimersByTimeAsync(250)
      for (const inst of RecordingWebSocket.instances.slice(before)) {
        inst.onclose?.({ code: 1006 })
      }
    }
    expect(transport.getConnectionState()).toBe('reconnecting')
    expect(states).not.toContain('host-offline')

    // The host answers again: the next retry socket authenticates and the
    // session is back — the offline screen never appeared.
    let revived: RecordingWebSocket | undefined
    for (let step = 0; step < 40 && !revived; step += 1) {
      const before = RecordingWebSocket.instances.length
      await vi.advanceTimersByTimeAsync(250)
      revived = RecordingWebSocket.instances.slice(before)[0]
    }
    expect(revived).toBeDefined()
    await authenticateInstance(revived as RecordingWebSocket)
    await vi.advanceTimersByTimeAsync(0)
    expect(transport.getConnectionState()).toBe('connected')
    expect(states).not.toContain('host-offline')
    transport.dispose()
  })

  it('a mid-session 1001 restart on a raced saved-host route rides the reconnect banner and recovers without the offline screen (#2380 v1a)', async () => {
    vi.useFakeTimers()
    vi.spyOn(Math, 'random').mockReturnValue(0.5)
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-raced', displayName: 'Raced', publicSpki: 'spki-rd', generation: 1 },
      [{ url: 'https://raced.example.com', kind: 'tunnel', source: 'advertised' }]
    )
    setActiveHostId('host-raced')

    let hostUp = true
    const probedHealthUrls: string[] = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        probedHealthUrls.push(url)
        if (hostUp && url === 'https://raced.example.com/health') {
          return { ok: true, status: 200 } as Response
        }
        throw new Error('ECONNREFUSED')
      })
    )

    // The path real phones take: the saved host advertises routes and every
    // (re)connect re-races them through the device-credential probe.
    let raceAttempts = 0
    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket,
      routeProbe: async (route, _signal, host) => {
        raceAttempts += 1
        if (!hostUp) throw new Error('host unreachable')
        const ws = new RecordingWebSocket(`${route.url.replace('https:', 'wss:')}/ws`)
        return { hostId: host.id, connection: ws as unknown as WebSocket }
      }
    })
    const states: AcpConnectionState[] = []
    transport.setConnectionStateListener((state) => states.push(state))

    const connectPromise = transport.connect()
    // A lone tunnel route is a delayed fallback candidate — the race only
    // starts it once ROUTE_FALLBACK_DELAY_MS has elapsed.
    await vi.advanceTimersByTimeAsync(ROUTE_FALLBACK_DELAY_MS + 100)
    await connectPromise
    expect(transport.getConnectionState()).toBe('connected')
    const liveSocket = RecordingWebSocket.instances.at(-1)!

    // SIGTERM → Close(1001) on the raced socket: a routine restart must not
    // flash the offline screen — the transport rides the quiet window on
    // 'reconnecting' while the saved routes keep being re-raced and /health
    // is probed fast.
    hostUp = false
    liveSocket.onclose?.({ code: 1001 })
    expect(transport.getConnectionState()).toBe('reconnecting')

    // ~3 s down: the race keeps being retried and refused; the fast /health
    // probes hit the saved route's origin; the offline screen never shows.
    for (let step = 0; step < 12; step += 1) {
      await vi.advanceTimersByTimeAsync(250)
    }
    expect(raceAttempts).toBeGreaterThanOrEqual(2)
    expect(transport.getConnectionState()).toBe('reconnecting')
    expect(states).not.toContain('host-offline')
    expect(probedHealthUrls).toContain('https://raced.example.com/health')

    // The host answers again: the fast /health probe cuts the pending backoff
    // short and the raced route authenticates — the offline screen never ran.
    hostUp = true
    for (let step = 0; step < 40 && transport.getConnectionState() !== 'connected'; step += 1) {
      await vi.advanceTimersByTimeAsync(250)
    }
    expect(transport.getConnectionState()).toBe('connected')
    expect(states).not.toContain('host-offline')
    transport.dispose()
  })

  it('a mid-session 1001 whose restart outlives the unreachable budget reaches host-offline at ~10 s (#2380 v1a)', async () => {
    vi.useFakeTimers()
    // Pin the jitter to the midpoint so the backoff ladder is deterministic:
    // retries land at ~0.5, ~1.5, ~3.5, ~7.5 s — all inside the budget — and
    // the clamped retry lands just past the 10 s edge (an unclamped 8 s rung
    // would sleep to ~15.5 s before the budget is re-checked).
    vi.spyOn(Math, 'random').mockReturnValue(0.5)
    stubOrigin('http://127.0.0.1:8188/')
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-dead', displayName: 'Dead', publicSpki: 'spki-dead', generation: 1 },
      []
    )
    setActiveHostId('host-dead')
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new Error('ECONNREFUSED')
      })
    )

    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    const states: AcpConnectionState[] = []
    transport.setConnectionStateListener((state) => states.push(state))

    const connectPromise = transport.connect()
    await soon(() => expect(RecordingWebSocket.instances.length).toBe(1))
    const ws = RecordingWebSocket.instances[0]
    ws.onopen?.()
    ws.onmessage?.({
      data: JSON.stringify({ sid: null, seq: 0, type: 'auth_required', payload: {} })
    })
    ws.onmessage?.({
      data: JSON.stringify({
        sid: null,
        seq: 0,
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-dead',
          publicSpki: 'spki-dead',
          carrier: 'ws',
          nonce: 'server-nonce',
          expiresAt: Date.now() + 30_000
        }
      })
    })
    await soon(() => expect(ws.sent.length).toBeGreaterThan(0))
    const authFrame = JSON.parse(ws.sent[0]) as { id: string }
    ws.onmessage?.({
      data: JSON.stringify({
        id: authFrame.id,
        ok: true,
        payload: { host: { id: 'host-dead' } }
      })
    })
    await connectPromise
    expect(transport.getConnectionState()).toBe('connected')

    // The host stops on purpose (1001) and does NOT come back inside the
    // window: refused retries pile up until the elapsed budget convicts it —
    // and only then may the offline screen appear. Every socket the retry
    // loop opens is refused promptly (a stalled socket would instead convict
    // the host through its own handshake timeout — a different, also bounded
    // path this test is not about).
    let handled = 1 // instance[0] is the 1001-closed live socket
    const advanceAndRefuse = async (ms: number): Promise<void> => {
      for (let remaining = ms; remaining > 0; remaining -= 250) {
        await vi.advanceTimersByTimeAsync(Math.min(250, remaining))
        for (const inst of RecordingWebSocket.instances.slice(handled)) {
          inst.onclose?.({ code: 1006 })
        }
        handled = RecordingWebSocket.instances.length
      }
    }
    ws.onclose?.({ code: 1001 })
    expect(transport.getConnectionState()).toBe('reconnecting')

    // At ~9.5 s the retries have all been refused but the budget has not run
    // out: still 'reconnecting', never 'host-offline'.
    await advanceAndRefuse(9_500)
    expect(transport.getConnectionState()).toBe('reconnecting')
    expect(states).not.toContain('host-offline')

    // The clamped retry lands just past the 10 s budget edge; its refusal
    // convicts the host at ~10 s, not after another unclamped 8 s rung.
    await advanceAndRefuse(1_000)
    expect(transport.getConnectionState()).toBe('host-offline')
    // The quiet window ran on 'reconnecting' first: 'host-offline' fired only
    // after the budget, never on the 1001 itself.
    const offlineAt = states.indexOf('host-offline')
    expect(offlineAt).toBeGreaterThan(0)
    expect(states.slice(0, offlineAt)).toContain('reconnecting')
    expect(states).not.toContain('disconnected')
    transport.dispose()
  })

  it('a /health answer inside the reconnect rate limit re-arms the retry at the limit edge (#2380 v1a)', async () => {
    vi.useFakeTimers()
    // Pin the jitter: retries land at +0.5 s then +1.5 s, and the next rung
    // is +2 s — far past the 1 s expedite edge this test exercises.
    vi.spyOn(Math, 'random').mockReturnValue(0.5)
    stubOrigin('http://127.0.0.1:8188/')
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-rl', displayName: 'RateLimit', publicSpki: 'spki-rl', generation: 1 },
      []
    )
    setActiveHostId('host-rl')
    let hostUp = false
    const fetchMock = vi.fn(async () => {
      if (!hostUp) throw new Error('ECONNREFUSED')
      return { ok: true, status: 200 } as Response
    })
    vi.stubGlobal('fetch', fetchMock)

    const transport = new WsAcpTransport({
      WebSocketImpl: RecordingWebSocket as unknown as typeof WebSocket
    })
    const states: AcpConnectionState[] = []
    transport.setConnectionStateListener((state) => states.push(state))

    const authenticateInstance = async (ws: RecordingWebSocket): Promise<void> => {
      ws.onopen?.()
      ws.onmessage?.({
        data: JSON.stringify({ sid: null, seq: 0, type: 'auth_required', payload: {} })
      })
      ws.onmessage?.({
        data: JSON.stringify({
          sid: null,
          seq: 0,
          type: 'authChallenge',
          payload: {
            version: 2,
            hostId: 'host-rl',
            publicSpki: 'spki-rl',
            carrier: 'ws',
            nonce: 'server-nonce',
            expiresAt: Date.now() + 30_000
          }
        })
      })
      await soon(() => expect(ws.sent.length).toBeGreaterThan(0))
      const authFrame = JSON.parse(ws.sent[0]) as { id: string }
      ws.onmessage?.({
        data: JSON.stringify({
          id: authFrame.id,
          ok: true,
          payload: { host: { id: 'host-rl' } }
        })
      })
      await vi.advanceTimersByTimeAsync(0)
    }

    const connectPromise = transport.connect()
    await soon(() => expect(RecordingWebSocket.instances.length).toBe(1))
    await authenticateInstance(RecordingWebSocket.instances[0])
    await connectPromise
    expect(transport.getConnectionState()).toBe('connected')

    const refuseNewSockets = async (): Promise<void> => {
      for (const inst of RecordingWebSocket.instances.slice(handled)) {
        inst.onclose?.({ code: 1006 })
      }
      handled = RecordingWebSocket.instances.length
    }
    let handled = 1

    // t=0: 1001. t=+500 ms: first refused retry → the armed rung is 1 s.
    // t=+1500 ms: second refused retry → the armed rung is 2 s (fires ~3500).
    RecordingWebSocket.instances[0].onclose?.({ code: 1001 })
    await vi.advanceTimersByTimeAsync(500)
    await refuseNewSockets()
    await vi.advanceTimersByTimeAsync(1_000)
    await refuseNewSockets()

    // t=+1900 ms: the host answers /health again 400 ms after the last
    // attempt — inside the 1 s expedite limit. The answer must re-arm the
    // pending retry at the limit edge (t≈2500), not drop it on the long rung.
    await vi.advanceTimersByTimeAsync(400)
    hostUp = true
    transport.retryHostOffline()
    await vi.advanceTimersByTimeAsync(0)
    expect(fetchMock).toHaveBeenCalled()

    const beforeEdge = RecordingWebSocket.instances.length
    await vi.advanceTimersByTimeAsync(599) // just short of the limit edge
    expect(RecordingWebSocket.instances.length).toBe(beforeEdge)

    // The re-armed retry fires at the edge and lands on the answering host —
    // ~1 s after the last attempt, not after the remaining ~1.6 s of backoff.
    for (let i = 0; i < 60 && RecordingWebSocket.instances.length === beforeEdge; i += 1) {
      await vi.advanceTimersByTimeAsync(10)
    }
    expect(RecordingWebSocket.instances.length).toBeGreaterThan(beforeEdge)
    await authenticateInstance(RecordingWebSocket.instances.at(-1) as RecordingWebSocket)
    await soon(() => expect(transport.getConnectionState()).toBe('connected'))
    expect(states).not.toContain('host-offline')
    transport.dispose()
  })

  it('desktop /health probe never records a route win for a reply naming a different host (#2380 v1a)', async () => {
    const hostsStore = createSavedHostStore()
    const host: SavedHost = await hostsStore.upsertHost(
      { id: 'host-b', displayName: 'Cloud Box', publicSpki: 'spki-b', generation: 1 },
      [{ url: 'http://192.168.1.50:8080', kind: 'lan', source: 'advertised' }]
    )

    const fetchMock = vi.fn(async (input: RequestInfo | URL): Promise<Response> => {
      expect(String(input)).toBe('http://192.168.1.50:8080/health')
      return new Response(JSON.stringify({ status: 'ok', hostId: 'host-impostor' }), {
        status: 200
      })
    })
    vi.stubGlobal('fetch', fetchMock)

    // A reachable route whose /health names ANOTHER host is not a win —
    // stale DNS or a repurposed port forward must never open a stranger's
    // troupe-server as if it were the saved host.
    expect(await selectBestRouteForDesktopBrowser(host, { epoch: 7, hostsStore })).toBeNull()

    fetchMock.mockImplementation(
      async () => new Response(JSON.stringify({ status: 'ok', hostId: 'host-b' }), { status: 200 })
    )
    expect(await selectBestRouteForDesktopBrowser(host, { epoch: 7, hostsStore })).toBe(
      'http://192.168.1.50:8080'
    )

    // A /health body without a hostId key is a legacy host that predates the
    // field — accepted like a matching id.
    fetchMock.mockImplementation(
      async () => new Response(JSON.stringify({ status: 'ok' }), { status: 200 })
    )
    expect(await selectBestRouteForDesktopBrowser(host, { epoch: 7, hostsStore })).toBe(
      'http://192.168.1.50:8080'
    )

    // An explicit `hostId: null` still fails closed — the host answered but
    // refused to name the pinned id.
    fetchMock.mockImplementation(
      async () => new Response(JSON.stringify({ status: 'ok', hostId: null }), { status: 200 })
    )
    expect(await selectBestRouteForDesktopBrowser(host, { epoch: 7, hostsStore })).toBeNull()

    // A non-JSON 200 is not a troupe answer at all: every troupe-server —
    // legacy ones included — answered a JSON object, so a repurposed port
    // forward serving plain text must not pass as "legacy".
    fetchMock.mockImplementation(async () => new Response('OK', { status: 200 }))
    expect(await selectBestRouteForDesktopBrowser(host, { epoch: 7, hostsStore })).toBeNull()

    // Same for a JSON body that is not an object: an array carries no
    // `hostId` key yet is not a legacy host reply.
    fetchMock.mockImplementation(async () => new Response(JSON.stringify(['ok']), { status: 200 }))
    expect(await selectBestRouteForDesktopBrowser(host, { epoch: 7, hostsStore })).toBeNull()
    fetchMock.mockImplementation(async () => new Response(JSON.stringify('ok'), { status: 200 }))
    expect(await selectBestRouteForDesktopBrowser(host, { epoch: 7, hostsStore })).toBeNull()
  })
})
