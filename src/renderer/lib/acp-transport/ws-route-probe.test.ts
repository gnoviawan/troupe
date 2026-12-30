import { describe, expect, it } from 'vitest'
import type { SavedHostRoute } from '@/lib/saved-hosts'
import { probeWebSocketRoute, socketUrlForRoute } from './ws-route-probe'

function route(url: string, kind: SavedHostRoute['kind'] = 'lan'): SavedHostRoute {
  return { url, kind, source: 'advertised', firstSeenAt: 1, lastSeenAt: 1 }
}

class ScriptSocket {
  static instances: ScriptSocket[] = []
  readyState = 1
  onmessage: ((ev: { data: string }) => void) | null = null
  onerror: ((ev: Event) => void) | null = null
  onclose: ((ev: { code: number }) => void) | null = null
  sent: Array<Record<string, unknown>> = []
  closed = false

  constructor(readonly url: string) {
    ScriptSocket.instances.push(this)
  }

  send(text: string): void {
    this.sent.push(JSON.parse(text) as Record<string, unknown>)
  }

  emit(frame: unknown): void {
    this.onmessage?.({ data: JSON.stringify(frame) })
  }

  close(): void {
    this.closed = true
    this.readyState = 3
  }
}

describe('route socket probe', () => {
  it.each([
    'DEVICE_REVOKED',
    'DEVICE_PENDING',
    'protocol_version_mismatch',
    'unauthorized'
  ])('preserves authentication refusal %s', async (code) => {
    ScriptSocket.instances = []
    const probing = probeWebSocketRoute(
      route('https://host.example'),
      new AbortController().signal,
      {
        WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
        expectedHostId: 'host-1',
        expectedPublicSpki: 'k',
        authenticatePayload: () => ({ version: 2, signature: 'signed' })
      }
    )
    const socket = ScriptSocket.instances[0]
    socket.emit({
      type: 'authChallenge',
      payload: {
        version: 2,
        hostId: 'host-1',
        nonce: 'n',
        carrier: 'ws',
        expiresAt: 1,
        publicSpki: 'k'
      }
    })
    await new Promise((resolve) => setTimeout(resolve, 0))
    socket.emit({ id: socket.sent[0].id, ok: false, err: { code, message: 'refused' } })
    await expect(probing).rejects.toMatchObject({ name: 'AcpTransportError', code })
    expect(socket.closed).toBe(true)
  })

  it('maps a saved base route to its multiplexed socket URL', () => {
    expect(socketUrlForRoute(route('http://192.168.1.20:8080'))).toBe('ws://192.168.1.20:8080/ws')
    expect(socketUrlForRoute(route('https://host.example.ts.net/path'))).toBe(
      'wss://host.example.ts.net/ws'
    )
  })

  it('waits for authChallenge, passes it to the payload factory, and returns the authed socket', async () => {
    ScriptSocket.instances = []
    const challenge = {
      version: 2,
      hostId: 'host-1',
      nonce: 'n',
      carrier: 'ws',
      expiresAt: 1,
      publicSpki: 'k'
    }
    const probe = probeWebSocketRoute(
      route('http://192.168.1.20:8080'),
      new AbortController().signal,
      {
        WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
        expectedHostId: 'host-1',
        expectedPublicSpki: 'k',
        authenticatePayload: ({ challenge: seen }) => {
          expect(seen).toEqual(challenge)
          return { version: 2, signature: 'signed' }
        }
      }
    )
    const socket = ScriptSocket.instances[0]

    socket.emit({ sid: null, seq: 0, type: 'auth_required', payload: {} })
    expect(socket.sent).toEqual([])
    socket.emit({ sid: null, seq: 0, type: 'authChallenge', payload: challenge })
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(socket.sent).toHaveLength(1)
    expect(socket.sent[0].type).toBe('authenticate')
    expect(socket.sent[0].payload).toEqual({ version: 2, signature: 'signed' })

    socket.emit({
      id: socket.sent[0].id,
      ok: true,
      payload: {
        host: { id: 'host-1', displayName: 'Host', publicSpki: 'k', generation: 1 },
        routes: [{ kind: 'lan', source: 'advertised', url: 'http://192.168.1.20:8080' }],
        historyMode: 'live_only'
      }
    })
    await expect(probe).resolves.toMatchObject({
      hostId: 'host-1',
      historyMode: 'live_only',
      advertisedRoutes: [{ kind: 'lan', source: 'advertised', url: 'http://192.168.1.20:8080' }]
    })
    expect(socket.closed).toBe(false)
  })

  it('unwraps the exact batched auth_required/authChallenge server frame', async () => {
    ScriptSocket.instances = []
    const challenge = {
      version: 2,
      hostId: 'host-1',
      nonce: 'n',
      carrier: 'ws',
      expiresAt: 1,
      publicSpki: 'k'
    }
    const probe = probeWebSocketRoute(
      route('http://192.168.1.20:8080'),
      new AbortController().signal,
      {
        WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
        expectedHostId: 'host-1',
        expectedPublicSpki: 'k',
        authenticatePayload: ({ challenge: seen }) => {
          expect(seen).toEqual(challenge)
          return { version: 2, signature: 'signed' }
        }
      }
    )
    const socket = ScriptSocket.instances[0]

    socket.emit({
      type: 'events',
      events: [
        { sid: null, seq: 0, type: 'auth_required', payload: {} },
        { sid: null, seq: 0, type: 'authChallenge', payload: challenge }
      ]
    })
    await new Promise((resolve) => setTimeout(resolve, 0))

    expect(socket.sent).toHaveLength(1)
    expect(socket.sent[0].type).toBe('authenticate')
    socket.emit({
      id: socket.sent[0].id,
      ok: true,
      payload: { host: { id: 'host-1', displayName: 'Host', publicSpki: 'k', generation: 1 } }
    })
    await expect(probe).resolves.toMatchObject({ hostId: 'host-1' })
  })

  it('rejects a reply that omits the host identity and closes that probe', async () => {
    ScriptSocket.instances = []
    const probe = probeWebSocketRoute(
      route('http://192.168.1.20:8080'),
      new AbortController().signal,
      {
        WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
        expectedHostId: 'host-1',
        authenticatePayload: () => ({ version: 2 })
      }
    )
    const socket = ScriptSocket.instances[0]
    socket.emit({
      type: 'authChallenge',
      payload: {
        version: 2,
        hostId: 'host-1',
        nonce: 'n',
        carrier: 'ws',
        expiresAt: 1,
        publicSpki: 'k'
      }
    })
    await new Promise((resolve) => setTimeout(resolve, 0))
    socket.emit({ id: socket.sent[0].id, ok: true, payload: { historyMode: 'live_only' } })

    await expect(probe).rejects.toThrow('authenticated route did not report a host id')
    expect(socket.closed).toBe(true)
  })

  it('does not send authentication material when the challenge names a different host', async () => {
    ScriptSocket.instances = []
    const probe = probeWebSocketRoute(
      route('http://192.168.1.20:8080'),
      new AbortController().signal,
      {
        WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
        expectedHostId: 'host-1',
        expectedPublicSpki: 'k',
        authenticatePayload: () => ({ version: 2, signature: 'signed' })
      }
    )
    const socket = ScriptSocket.instances[0]
    socket.emit({
      type: 'authChallenge',
      payload: {
        version: 2,
        hostId: 'host-2',
        nonce: 'n',
        carrier: 'ws',
        expiresAt: 1,
        publicSpki: 'k'
      }
    })

    await expect(probe).rejects.toThrow(
      'route auth challenge did not match the pinned host identity'
    )
    expect(socket.sent).toEqual([])
    expect(socket.closed).toBe(true)
  })

  it('rejects a pre-aborted probe before opening a socket', async () => {
    ScriptSocket.instances = []
    const controller = new AbortController()
    controller.abort(new Error('cancelled before start'))

    await expect(
      probeWebSocketRoute(route('http://192.168.1.20:8080'), controller.signal, {
        WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
        expectedHostId: 'host-1',
        authenticatePayload: () => ({ version: 2 })
      })
    ).rejects.toThrow('cancelled before start')
    expect(ScriptSocket.instances).toHaveLength(0)
  })

  it('rejects an authenticated reply whose host public key does not match the pin', async () => {
    ScriptSocket.instances = []
    const challenge = {
      version: 2,
      hostId: 'host-1',
      nonce: 'n',
      carrier: 'ws',
      expiresAt: 1,
      publicSpki: 'k'
    }
    const probe = probeWebSocketRoute(
      route('http://192.168.1.20:8080'),
      new AbortController().signal,
      {
        WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
        expectedHostId: 'host-1',
        expectedPublicSpki: 'k',
        authenticatePayload: () => ({ version: 2 })
      }
    )
    const socket = ScriptSocket.instances[0]
    socket.emit({ type: 'authChallenge', payload: challenge })
    await new Promise((resolve) => setTimeout(resolve, 0))
    socket.emit({
      id: socket.sent[0].id,
      ok: true,
      payload: { host: { id: 'host-1', displayName: 'Host', publicSpki: 'other', generation: 1 } }
    })

    await expect(probe).rejects.toThrow('authenticated route reported a different host public key')
    expect(socket.closed).toBe(true)
  })
})
