import { afterEach, describe, expect, test } from 'bun:test'
import {
  generateP256KeyPair,
  hostAttestationTranscript,
  hostRelayAuthTranscript,
  signP256Transcript
} from './crypto'
import {
  HostRelayRoom,
  RELAY_CLIENT_MAX_OPEN_CHANNELS,
  RELAY_CLIENT_MAX_OPENS_PER_WINDOW,
  RELAY_CLIENT_OPEN_WINDOW_MS,
  type RelaySocketLike
} from './relay-room'
import { type RunningConnectServer, startConnectServer } from './server'

/**
 * Pairing without GitHub reaches a host through the relay on an
 * unauthenticated client channel: the edge cannot see the pairing code (it
 * rides inside the E2EE channel) and the host gates the channel. These tests
 * pin what the edge still enforces: per-host admission limits for those
 * channels, and refusal of every unauthenticated plaintext HTTP use.
 */

function recordingSocket(): RelaySocketLike & {
  sent: string[]
  closed: Array<{ code?: number; reason?: string }>
} {
  const sent: string[] = []
  const closed: Array<{ code?: number; reason?: string }> = []
  return {
    sent,
    closed,
    send: (data) => sent.push(typeof data === 'string' ? data : '<binary>'),
    close: (code, reason) => closed.push({ code, reason })
  }
}

function onlineRoom(hostId = 'pair-host'): {
  room: HostRelayRoom
  host: ReturnType<typeof recordingSocket>
} {
  const room = new HostRelayRoom(hostId)
  const host = recordingSocket()
  room.attachHost(host, 'spki-pair-host')
  return { room, host }
}

describe('relay client admission (pairing over the relay)', () => {
  test('an unauthenticated client channel to an online host opens and carries only opaque frames', () => {
    const { room, host } = onlineRoom()
    const client = recordingSocket()
    const channelId = room.attachClient(client, '/ws', 'spki-pair-host', 1_000)
    expect(channelId).toBeTruthy()
    expect(JSON.parse(host.sent[0]!)).toEqual({ type: 'ws_open', channelId, target: '/ws' })

    room.onClientMessage(channelId!, '{"type":"e2ee_msg","seq":0,"ct":"opaque"}')
    const forwarded = JSON.parse(host.sent[1]!) as { type: string; data: string }
    expect(forwarded.type).toBe('ws_frame')
    expect(forwarded.data).toBe('{"type":"e2ee_msg","seq":0,"ct":"opaque"}')
  })

  test('caps concurrently open client channels per host and frees a slot on close', () => {
    const { room } = onlineRoom()
    const ids: string[] = []
    for (let i = 0; i < RELAY_CLIENT_MAX_OPEN_CHANNELS; i++) {
      const id = room.attachClient(recordingSocket(), '/ws', undefined, 1_000 + i)
      expect(id).toBeTruthy()
      ids.push(id!)
    }
    expect(room.clientAdmission(2_000)).toBe('too_many_channels')
    const refused = recordingSocket()
    expect(room.attachClient(refused, '/ws', undefined, 2_000)).toBeNull()
    expect(refused.closed).toEqual([{ code: 1013, reason: 'too many channels' }])

    room.detachClient(ids[0]!)
    expect(room.attachClient(recordingSocket(), '/terminal/ws', undefined, 2_001)).toBeTruthy()
  })

  test('rate-limits client channel opens per host within the window', () => {
    const { room } = onlineRoom()
    const start = 10_000
    for (let i = 0; i < RELAY_CLIENT_MAX_OPENS_PER_WINDOW; i++) {
      const id = room.attachClient(recordingSocket(), '/ws', undefined, start + i)
      expect(id).toBeTruthy()
      // Close at once: the window counts opens, not open channels.
      room.detachClient(id!)
    }
    const refused = recordingSocket()
    expect(room.attachClient(refused, '/ws', undefined, start + 500)).toBeNull()
    expect(refused.closed).toEqual([{ code: 1013, reason: 'rate limited' }])
    expect(room.clientAdmission(start + 500)).toBe('rate_limited')

    // Once the window slides past the first opens, new channels are admitted again.
    const later = start + RELAY_CLIENT_OPEN_WINDOW_MS + 1
    expect(room.clientAdmission(later)).toBe('ok')
    expect(room.attachClient(recordingSocket(), '/ws', undefined, later)).toBeTruthy()
  })

  test('limits are per host: a flood on one host leaves another host reachable', () => {
    const flooded = onlineRoom('flooded-host').room
    for (let i = 0; i < RELAY_CLIENT_MAX_OPENS_PER_WINDOW; i++) {
      const id = flooded.attachClient(recordingSocket(), '/ws', undefined, 5_000)
      flooded.detachClient(id!)
    }
    expect(flooded.clientAdmission(5_000)).toBe('rate_limited')
    const other = onlineRoom('other-host').room
    expect(other.attachClient(recordingSocket(), '/ws', undefined, 5_000)).toBeTruthy()
  })

  test('a refused open is not counted against the window', () => {
    const room = new HostRelayRoom('offline-host')
    for (let i = 0; i < RELAY_CLIENT_MAX_OPENS_PER_WINDOW + 5; i++) {
      expect(room.attachClient(recordingSocket(), '/ws', undefined, 1_000)).toBeNull()
    }
    room.attachHost(recordingSocket(), null)
    expect(room.clientAdmission(1_000)).toBe('ok')
  })
})

describe('live Connect server: relay admission', () => {
  let srv: RunningConnectServer | null = null
  let now = 1_800_000_000_000

  afterEach(() => {
    srv?.stop()
    srv = null
  })

  async function bootLinkedOnlineHost(hostId: string) {
    now = 1_800_000_000_000
    srv = await startConnectServer({
      now: () => now,
      config: {
        connectPublicUrl: '',
        appPublicUrl: 'http://localhost:5173',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        teamMaxHosts: 50,
        enableDevAuth: true
      }
    })
    srv.runtime.config.connectPublicUrl = srv.url
    const login = await fetch(`${srv.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ devLogin: 'pair-owner', devUserId: 4242 })
    })
    expect(login.status).toBe(200)
    const auth = (await login.json()) as { sessionToken: string; user: { githubUserId: number } }
    const keys = await generateP256KeyPair()
    const link = await fetch(`${srv.url}/v1/hosts/link`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${auth.sessionToken}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({
        hostId,
        displayName: 'Relay-only host',
        publicSpki: keys.publicSpki,
        timestampMs: now,
        signature: await signP256Transcript(
          keys.privatePkcs8,
          hostAttestationTranscript(hostId, auth.user.githubUserId, now)
        ),
        e2eeOnly: true,
        routes: [],
        repos: []
      })
    })
    expect(link.status).toBe(200)

    const wsBase = srv.url.replace('http://', 'ws://')
    const sig = await signP256Transcript(keys.privatePkcs8, hostRelayAuthTranscript(hostId, now))
    const hostWs = new WebSocket(
      `${wsBase}/v1/relay/${hostId}/host?ts=${now}&sig=${encodeURIComponent(sig)}`
    )
    await new Promise<void>((resolve, reject) => {
      hostWs.onopen = () => resolve()
      hostWs.onerror = () => reject(new Error('host relay socket failed to open'))
    })
    return { server: srv, wsBase, hostWs }
  }

  test('admits a session-less /ws channel, refuses plaintext HTTP, and answers 429 past the per-host cap', async () => {
    const hostId = 'relay-pair-host'
    const { server, wsBase, hostWs } = await bootLinkedOnlineHost(hostId)
    const opened: string[] = []
    hostWs.onmessage = (ev) => {
      const frame = JSON.parse(String(ev.data)) as { type: string; channelId?: string }
      if (frame.type === 'ws_open' && frame.channelId) opened.push(frame.channelId)
    }

    // A signed-out pairing device: no Connect session, no Authorization header.
    const pairing = new WebSocket(`${wsBase}/v1/relay/${hostId}/ws`)
    await new Promise<void>((resolve, reject) => {
      pairing.onopen = () => resolve()
      pairing.onerror = () => reject(new Error('pairing channel refused'))
    })
    for (let i = 0; i < 50 && opened.length === 0; i++) await Bun.sleep(10)
    expect(opened.length).toBe(1)

    // Every other unauthenticated relay use stays refused at the edge.
    const plaintext = await fetch(`${server.url}/v1/relay/${hostId}/health`)
    expect(plaintext.status).toBe(401)
    expect(((await plaintext.json()) as { code: string }).code).toBe('UNAUTHORIZED')

    // Fill the per-host channel budget directly, then the next upgrade is refused before it opens.
    const room = server.runtime.relayHub.room(hostId)
    for (let i = 1; i < RELAY_CLIENT_MAX_OPEN_CHANNELS; i++) {
      expect(room.attachClient(recordingSocket(), '/ws')).toBeTruthy()
    }
    const refused = await fetch(`${server.url}/v1/relay/${hostId}/ws`, {
      headers: {
        Upgrade: 'websocket',
        Connection: 'Upgrade',
        'Sec-WebSocket-Key': btoa('0123456789abcdef'),
        'Sec-WebSocket-Version': '13'
      }
    })
    expect(refused.status).toBe(429)
    expect(refused.headers.get('Retry-After')).toBe('30')

    pairing.close()
    hostWs.close()
  })
})
