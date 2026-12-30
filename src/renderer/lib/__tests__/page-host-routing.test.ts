import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { WsAcpTransport } from '../acp-transport/ws-transport'
import { __resetActiveHostRouteForTesting, resolveActiveHostWsUrl } from '../active-host-route'
import { setActiveRemoteRoute } from '../active-remote-route'
import {
  __resetHostAuthenticationForTesting,
  getActiveHostId,
  setActiveHostId
} from '../host-context'
import { serverBase } from '../ipc/http'
import { __reloadPageHostForTesting, __resetPageHostForTesting } from '../page-host'
import { __resetSavedHostsForTesting, savedHostsStore } from '../saved-hosts'
import { clearWebAuthToken } from '../web-auth-token'
import { WebStoreSocket } from '../web-persistence-api'
import { WebTerminalClient } from '../web-terminal-api'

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

const PAGE = 'https://termul.example.com'
const RELAY = 'https://connect.usetroupe.dev'
const originalLocation = window.location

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
  static instances: RecordingWebSocket[] = []

  readyState = RecordingWebSocket.OPEN
  onopen: ((ev?: unknown) => void) | null = null
  onmessage: ((ev: { data: string }) => void) | null = null
  onerror: ((ev?: unknown) => void) | null = null
  onclose: ((ev?: { code?: number; reason?: string }) => void) | null = null
  sent: string[] = []

  constructor(readonly url: string) {
    RecordingWebSocket.instances.push(this)
  }

  send(data: string): void {
    this.sent.push(data)
  }

  close(): void {
    this.readyState = RecordingWebSocket.CLOSED
  }
}

const WS = RecordingWebSocket as unknown as typeof WebSocket

/** Save a host with a relay route and nothing on the page origin, as the web fleet sync did. */
async function saveRelayHost(id: string, routes = [{ url: RELAY, kind: 'relay' as const }]) {
  await savedHostsStore().upsertHost(
    { id, displayName: id, publicSpki: `spki-${id}`, generation: 1 },
    routes.map((route) => ({ ...route, source: 'advertised' as const }))
  )
}

/** Open a WsAcpTransport and finish a same-origin challenge handshake as `hostId`. */
async function connectSameOrigin(transport: WsAcpTransport, hostId: string): Promise<string> {
  const before = RecordingWebSocket.instances.length
  const connecting = transport.connect()
  await vi.waitFor(() => expect(RecordingWebSocket.instances.length).toBe(before + 1))
  const ws = RecordingWebSocket.instances[before]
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
        hostId,
        publicSpki: `spki-${hostId}`,
        carrier: 'ws',
        nonce: 'server-nonce',
        expiresAt: Date.now() + 30_000
      }
    })
  })
  await vi.waitFor(() => expect(ws.sent.length).toBeGreaterThan(0))
  const authFrame = JSON.parse(ws.sent[0]) as { id: string }
  ws.onmessage?.({
    data: JSON.stringify({ id: authFrame.id, ok: true, payload: { host: { id: hostId } } })
  })
  await connecting
  return ws.url
}

async function openTerminalUrl(): Promise<string> {
  const before = RecordingWebSocket.instances.length
  const client = new WebTerminalClient(undefined, WS)
  const connecting = client.connect().catch(() => {})
  await vi.waitFor(() => expect(RecordingWebSocket.instances.length).toBe(before + 1))
  const url = RecordingWebSocket.instances[before].url
  client.dispose()
  void connecting
  return url
}

async function openStoreUrl(): Promise<string> {
  const before = RecordingWebSocket.instances.length
  const socket = new WebStoreSocket({ WebSocketImpl: WS })
  const connecting = socket.connect().catch(() => {})
  await vi.waitFor(() => expect(RecordingWebSocket.instances.length).toBe(before + 1))
  const url = RecordingWebSocket.instances[before].url
  socket.close()
  void connecting
  return url
}

/** A reload: the module state resets, sessionStorage survives. */
function reloadTab(activeHostId: string): void {
  __resetHostAuthenticationForTesting()
  __resetActiveHostRouteForTesting()
  setActiveHostId(activeHostId)
  __reloadPageHostForTesting()
}

beforeEach(() => {
  vi.clearAllMocks()
  RecordingWebSocket.instances = []
  window.sessionStorage.clear()
  __resetActiveHostRouteForTesting()
  __resetHostAuthenticationForTesting()
  __resetSavedHostsForTesting()
  __resetPageHostForTesting()
  stubOrigin(`${PAGE}/`)
  vi.stubGlobal(
    'fetch',
    vi.fn(async () => {
      throw new Error('no network in this test')
    })
  )
})

afterEach(() => {
  clearWebAuthToken()
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
  __resetActiveHostRouteForTesting()
  __resetHostAuthenticationForTesting()
  __resetSavedHostsForTesting()
  __resetPageHostForTesting()
  window.sessionStorage.clear()
  Object.defineProperty(window, 'location', { configurable: true, value: originalLocation })
})

describe('a page served by host H stays on the page origin for H', () => {
  it('after the same-origin handshake, H resolves to the page origin even with a saved relay route', async () => {
    await saveRelayHost('host-h')
    const routeProbe = vi.fn()
    const first = new WsAcpTransport({ WebSocketImpl: WS, routeProbe })

    expect(await connectSameOrigin(first, 'host-h')).toBe('wss://termul.example.com/ws')
    expect(getActiveHostId()).toBe('host-h')

    await expect(resolveActiveHostWsUrl('/ws', 'wss://termul.example.com/ws')).resolves.toBe(
      'wss://termul.example.com/ws'
    )
    expect(serverBase()).toBe('https://termul.example.com')
    expect(await openStoreUrl()).toBe('wss://termul.example.com/ws')
    expect(await openTerminalUrl()).toBe('wss://termul.example.com/terminal/ws')

    // A second transport (a reconnect) never races the relay route.
    const second = new WsAcpTransport({ WebSocketImpl: WS, routeProbe })
    expect(await connectSameOrigin(second, 'host-h')).toBe('wss://termul.example.com/ws')
    expect(routeProbe).not.toHaveBeenCalled()
    first.dispose()
    second.dispose()
  })

  it('a reload with sessionStorage activeHostId = H stays same-origin', async () => {
    await saveRelayHost('host-h')
    const first = new WsAcpTransport({ WebSocketImpl: WS })
    await connectSameOrigin(first, 'host-h')
    first.dispose()

    reloadTab('host-h')
    const routeProbe = vi.fn(async () => {
      throw new Error('the relay route was probed')
    })
    const transport = new WsAcpTransport({ WebSocketImpl: WS, routeProbe })
    expect(await connectSameOrigin(transport, 'host-h')).toBe('wss://termul.example.com/ws')
    expect(transport.getConnectionState()).toBe('connected')
    expect(routeProbe).not.toHaveBeenCalled()
    expect(await openTerminalUrl()).toBe('wss://termul.example.com/terminal/ws')
    transport.dispose()
  })

  it('a tab saved before the fix (activeHostId = H, page host unknown) recovers through /health', async () => {
    await saveRelayHost('host-h')
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      if (String(input) === 'https://termul.example.com/health') {
        return { ok: true, status: 200, json: async () => ({ hostId: 'host-h' }) } as Response
      }
      throw new Error(`unexpected fetch ${String(input)}`)
    })
    vi.stubGlobal('fetch', fetchMock)
    reloadTab('host-h')

    await expect(resolveActiveHostWsUrl('/ws', 'wss://termul.example.com/ws')).resolves.toBe(
      'wss://termul.example.com/ws'
    )
    const routeProbe = vi.fn()
    const transport = new WsAcpTransport({ WebSocketImpl: WS, routeProbe })
    expect(await connectSameOrigin(transport, 'host-h')).toBe('wss://termul.example.com/ws')
    expect(routeProbe).not.toHaveBeenCalled()
    expect(fetchMock).toHaveBeenCalledWith('https://termul.example.com/health', expect.anything())
    transport.dispose()
  })

  it('switching to another saved host G from that page uses G routes', async () => {
    await saveRelayHost('host-h')
    await saveRelayHost('host-g', [{ url: 'https://g.example.net', kind: 'tunnel' }])
    const first = new WsAcpTransport({ WebSocketImpl: WS })
    await connectSameOrigin(first, 'host-h')
    first.dispose()

    reloadTab('host-g')
    await expect(resolveActiveHostWsUrl('/ws', 'wss://termul.example.com/ws')).resolves.toBe(
      'wss://g.example.net/ws'
    )
    const probed: string[] = []
    const transport = new WsAcpTransport({
      WebSocketImpl: WS,
      routeProbe: async (route, _signal, host) => {
        probed.push(route.url)
        const ws = new RecordingWebSocket(`${route.url.replace('https:', 'wss:')}/ws`)
        return { hostId: host.id, connection: ws as unknown as WebSocket, historyMode: 'server' }
      }
    })
    await transport.connect()
    expect(probed).toEqual(['https://g.example.net'])
    expect(getActiveHostId()).toBe('host-g')
    transport.dispose()
  })

  it('hosted web (no page host) keeps racing the saved relay route', async () => {
    vi.stubEnv('VITE_TROUPE_HOSTED_WEB', 'true')
    stubOrigin('https://app.usetroupe.dev/')
    await saveRelayHost('host-h')
    setActiveHostId('host-h')

    await expect(resolveActiveHostWsUrl('/ws', 'wss://app.usetroupe.dev/ws')).resolves.toBe(
      'wss://connect.usetroupe.dev/ws'
    )
    const probed: string[] = []
    const transport = new WsAcpTransport({
      WebSocketImpl: WS,
      routeProbe: async (route, _signal, host) => {
        probed.push(route.url)
        const ws = new RecordingWebSocket('wss://connect.usetroupe.dev/v1/relay/host-h/ws')
        return { hostId: host.id, connection: ws as unknown as WebSocket, historyMode: 'server' }
      }
    })
    await transport.connect()
    expect(probed).toEqual(['https://connect.usetroupe.dev'])
    transport.dispose()
  })
})

describe('the terminal channel on a relay host follows the route the control channel adopts', () => {
  const RELAY_TERMINAL_WS = 'wss://connect.usetroupe.dev/v1/relay/host-h/terminal/ws'

  /** The Connect edge: its own /health is public; the host behind it is down. */
  function stubConnectEdge(): string[] {
    const asked: string[] = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (url: string) => {
        asked.push(url)
        if (url === `${RELAY}/health`) return new Response('{"ok":true}', { status: 200 })
        return new Response('{"code":"HOST_OFFLINE"}', { status: 503 })
      })
    )
    return asked
  }

  async function hostedRelayHost(): Promise<void> {
    vi.stubEnv('VITE_TROUPE_HOSTED_WEB', 'true')
    stubOrigin('https://app.usetroupe.dev/')
    await saveRelayHost('host-h')
    setActiveHostId('host-h')
  }

  function adoptRelayRoute(): void {
    setActiveRemoteRoute({
      hostId: 'host-h',
      hostPublicSpki: 'spki-host-h',
      route: { url: RELAY, kind: 'relay' }
    })
  }

  it('waits for the relay route instead of dialling the Connect origin', async () => {
    await hostedRelayHost()
    stubConnectEdge()
    const client = new WebTerminalClient(undefined, WS)
    const connecting = client.connect().catch(() => {})
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(RecordingWebSocket.instances.map((ws) => ws.url)).toEqual([])

    adoptRelayRoute()
    await vi.waitFor(() => expect(RecordingWebSocket.instances.length).toBe(1))
    expect(RecordingWebSocket.instances[0].url).toBe(RELAY_TERMINAL_WS)
    client.dispose()
    void connecting
  })

  it('offline Reconnect reaches the host once the control channel adopts the relay route again', async () => {
    await hostedRelayHost()
    const asked = stubConnectEdge()
    const client = new WebTerminalClient(undefined, WS)
    const states: string[] = []
    client.setConnectionStateListener((state) => states.push(state))
    const internals = client as unknown as {
      trackers: Map<string, { lastSeq: number; exited: boolean; refCount: number; claim: string }>
      enterHostOffline(): void
    }
    internals.trackers.set('t1', { lastSeq: 0, exited: false, refCount: 1, claim: 'claim-t1' })
    internals.enterHostOffline()
    expect(states.at(-1)).toBe('host-offline')

    // The edge's public /health would have counted as the host answering.
    client.retryHostOffline()
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(asked).toEqual([])
    expect(RecordingWebSocket.instances).toEqual([])
    expect(states.at(-1)).toBe('host-offline')

    adoptRelayRoute()
    await vi.waitFor(() => expect(RecordingWebSocket.instances.length).toBe(1))
    expect(RecordingWebSocket.instances[0].url).toBe(RELAY_TERMINAL_WS)
    expect(states.slice(-2)).toEqual(['reconnecting', 'connecting'])
    client.dispose()
  })
})
