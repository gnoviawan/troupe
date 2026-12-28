import { afterEach, describe, expect, test } from 'bun:test'
import {
  generateP256KeyPair,
  hostAttestationTranscript,
  hostRelayAuthTranscript,
  signP256Transcript
} from './crypto'
import { fakeRelayState, installFakeWebSocketPair } from './hibernation-fake'
import {
  INTERNAL_CLIENT_ADDRESS_HEADER,
  INTERNAL_CLIENT_CLASS_HEADER,
  RELAY_BEARER_SUBPROTOCOL_PREFIX,
  RELAY_SUBPROTOCOL,
  relayAddressKey
} from './relay-client-auth'
import {
  HostRelayRoom,
  RELAY_ANONYMOUS_BUDGET,
  RELAY_ANONYMOUS_PER_ADDRESS_BUDGET,
  RELAY_CLIENT_OPEN_WINDOW_MS,
  RELAY_SESSION_BUDGET,
  type RelayClientOrigin,
  type RelaySocketLike
} from './relay-room'
import { type RunningConnectServer, startConnectServer } from './server'
import workerEntry, { RelayHostRoom, type WorkerEnv } from './worker'

/**
 * Pairing without GitHub reaches a host through the relay on a channel with no
 * Connect session: the edge cannot see the pairing code (it rides inside the
 * E2EE channel) and the host gates the channel. These tests pin what the edge
 * enforces: separate budgets for session and anonymous channels, a per-address
 * limit on anonymous ones, and refusal of every unauthenticated plaintext HTTP use.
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

const anon = (address: string): RelayClientOrigin => ({ clientClass: 'anonymous', address })
const SESSION: RelayClientOrigin = { clientClass: 'session', address: '198.51.100.1' }

/** Fill the anonymous budget from distinct addresses so no per-address limit trips first. */
function fillAnonymous(room: HostRelayRoom, nowMs: number): string[] {
  const ids: string[] = []
  for (let i = 0; i < RELAY_ANONYMOUS_BUDGET.maxOpen; i++) {
    const id = room.attachClient(recordingSocket(), '/ws', undefined, nowMs, anon(`203.0.113.${i}`))
    expect(id).toBeTruthy()
    ids.push(id!)
  }
  return ids
}

describe('relay client admission (pairing over the relay)', () => {
  test('a client that fails a send at backpressure is closed, reported to the host, and its later frames refused (#2844 review)', () => {
    const { room, host } = onlineRoom()
    const client = recordingSocket()
    client.send = () => {
      throw new Error('backpressure')
    }
    const channelId = room.attachClient(client, '/ws', 'spki-pair-host', 1_000, anon('203.0.113.7'))
    expect(channelId).toBeTruthy()
    expect(room.openClientChannels('anonymous')).toBe(1)
    host.sent.length = 0

    room.onHostMessage(JSON.stringify({ type: 'ws_frame', channelId, data: 'x', binary: false }))
    expect(client.closed).toEqual([{ code: 1013, reason: 'client too slow' }])
    expect(host.sent.map((f) => JSON.parse(f))).toEqual([{ type: 'ws_close', channelId }])
    expect(room.openClientChannels('anonymous')).toBe(0)

    // The ended channel no longer reaches the host, even without a slot.
    room.onClientMessage(channelId!, '{"type":"e2ee_msg","seq":1,"ct":"opaque"}')
    room.detachClient(channelId!)
    expect(host.sent).toHaveLength(1)
  })

  test('an anonymous client channel to an online host opens and carries only opaque frames', () => {
    const { room, host } = onlineRoom()
    const client = recordingSocket()
    const channelId = room.attachClient(client, '/ws', 'spki-pair-host', 1_000, anon('203.0.113.9'))
    expect(channelId).toBeTruthy()
    expect(JSON.parse(host.sent[0]!)).toEqual({ type: 'ws_open', channelId, target: '/ws' })

    room.onClientMessage(channelId!, '{"type":"e2ee_msg","seq":0,"ct":"opaque"}')
    const forwarded = JSON.parse(host.sent[1]!) as { type: string; data: string }
    expect(forwarded.type).toBe('ws_frame')
    expect(forwarded.data).toBe('{"type":"e2ee_msg","seq":0,"ct":"opaque"}')
  })

  test('caps open anonymous channels per host and frees a slot when the host closes one', () => {
    const { room } = onlineRoom()
    const ids = fillAnonymous(room, 1_000)
    expect(room.clientAdmission(2_000, anon('192.0.2.50'))).toBe('too_many_channels')
    const refused = recordingSocket()
    expect(room.attachClient(refused, '/ws', undefined, 2_000, anon('192.0.2.50'))).toBeNull()
    expect(refused.closed).toEqual([{ code: 1013, reason: 'too many channels' }])

    // The host closing an idle unauthenticated channel (its auth deadline) frees the slot.
    room.onHostMessage(JSON.stringify({ type: 'ws_close', channelId: ids[0] }))
    expect(room.openClientChannels('anonymous')).toBe(RELAY_ANONYMOUS_BUDGET.maxOpen - 1)
    expect(
      room.attachClient(recordingSocket(), '/terminal/ws', undefined, 2_001, anon('192.0.2.50'))
    ).toBeTruthy()
  })

  test('an anonymous flood cannot take the session budget: the owner still gets in', () => {
    const { room } = onlineRoom()
    fillAnonymous(room, 1_000)
    expect(room.clientAdmission(1_500, anon('192.0.2.77'))).toBe('too_many_channels')

    expect(room.clientAdmission(1_500, SESSION)).toBe('ok')
    for (let i = 0; i < RELAY_SESSION_BUDGET.maxOpen; i++) {
      expect(room.attachClient(recordingSocket(), '/ws', undefined, 1_500, SESSION)).toBeTruthy()
    }
    expect(room.clientAdmission(1_600, SESSION)).toBe('too_many_channels')
    expect(room.openClientChannels('anonymous')).toBe(RELAY_ANONYMOUS_BUDGET.maxOpen)
  })

  test('idle anonymous channels from one address stop at the per-address cap; other addresses still open', () => {
    const { room } = onlineRoom()
    const attacker = anon('203.0.113.66')
    for (let i = 0; i < RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpen; i++) {
      // Idle: opened and never sending a frame.
      expect(
        room.attachClient(recordingSocket(), '/ws', undefined, 1_000 + i, attacker)
      ).toBeTruthy()
    }
    const refused = recordingSocket()
    expect(room.attachClient(refused, '/ws', undefined, 1_100, attacker)).toBeNull()
    expect(refused.closed).toEqual([{ code: 1013, reason: 'too many channels for this address' }])
    expect(room.clientAdmission(1_100, attacker)).toBe('address_too_many_channels')

    expect(room.clientAdmission(1_100, anon('198.51.100.20'))).toBe('ok')
    expect(room.openClientChannels('anonymous')).toBe(RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpen)
  })

  test('rate-limits anonymous opens per address and per host within the window', () => {
    const { room } = onlineRoom()
    const start = 10_000
    const one = anon('203.0.113.1')
    for (let i = 0; i < RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpensPerWindow; i++) {
      const id = room.attachClient(recordingSocket(), '/ws', undefined, start + i, one)
      expect(id).toBeTruthy()
      // Close at once: the window counts opens, not open channels.
      room.detachClient(id!)
    }
    expect(room.clientAdmission(start + 100, one)).toBe('address_rate_limited')

    for (
      let i = RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpensPerWindow;
      i < RELAY_ANONYMOUS_BUDGET.maxOpensPerWindow;
      i++
    ) {
      const id = room.attachClient(
        recordingSocket(),
        '/ws',
        undefined,
        start + i,
        anon(`192.0.2.${i}`)
      )
      expect(id).toBeTruthy()
      room.detachClient(id!)
    }
    const refused = recordingSocket()
    expect(
      room.attachClient(refused, '/ws', undefined, start + 500, anon('192.0.2.250'))
    ).toBeNull()
    expect(refused.closed).toEqual([{ code: 1013, reason: 'rate limited' }])
    expect(room.clientAdmission(start + 500, SESSION)).toBe('ok')

    // Once the window slides past the first opens, new channels are admitted again.
    const later = start + RELAY_CLIENT_OPEN_WINDOW_MS + 1_000
    expect(room.clientAdmission(later, one)).toBe('ok')
    expect(room.attachClient(recordingSocket(), '/ws', undefined, later, one)).toBeTruthy()
  })

  test('limits are per host: a flood on one host leaves another host reachable', () => {
    const flooded = onlineRoom('flooded-host').room
    fillAnonymous(flooded, 5_000)
    expect(flooded.clientAdmission(5_000, anon('192.0.2.1'))).toBe('too_many_channels')
    const other = onlineRoom('other-host').room
    expect(
      other.attachClient(recordingSocket(), '/ws', undefined, 5_000, anon('192.0.2.1'))
    ).toBeTruthy()
  })

  test('a refused open is not counted, and a host disconnect releases every slot', () => {
    const room = new HostRelayRoom('offline-host')
    for (let i = 0; i < RELAY_ANONYMOUS_BUDGET.maxOpensPerWindow + 5; i++) {
      expect(
        room.attachClient(recordingSocket(), '/ws', undefined, 1_000, anon('192.0.2.9'))
      ).toBeNull()
    }
    const host = recordingSocket()
    room.attachHost(host, null)
    expect(room.clientAdmission(1_000, anon('192.0.2.9'))).toBe('ok')

    room.attachClient(recordingSocket(), '/ws', undefined, 1_000, SESSION)
    room.attachClient(recordingSocket(), '/ws', undefined, 1_000, anon('192.0.2.9'))
    room.detachHost(host)
    expect(room.openClientChannels('session')).toBe(0)
    expect(room.openClientChannels('anonymous')).toBe(0)
  })
})

/** Fake Workers `WebSocketPair`: each pair's server side records its listeners. */
/** Status of a DO upgrade: Bun refuses to build a 101 Response, so a throw means "admitted". */
async function doUpgradeStatus(room: RelayHostRoom, path: string, headers: Record<string, string>) {
  const res = await room
    .fetch(
      new Request(`https://relay.internal${path}`, {
        headers: { Upgrade: 'websocket', ...headers }
      })
    )
    .catch(() => null)
  return res === null ? 101 : res.status
}

describe('worker edge: relay client classification', () => {
  function workerWithStubs(sessionOk: (token: string) => boolean) {
    const forwarded: Request[] = []
    const env: WorkerEnv = {
      CONTROL_PLANE: {
        idFromName: (n: string) => n,
        get: () => ({
          fetch: async (req: Request) => {
            const url = new URL(req.url)
            if (url.pathname.startsWith('/__internal/host-key/')) {
              return Response.json({ hostId: 'h1', publicSpki: 'spki-h1' })
            }
            if (url.pathname === '/__internal/authorize-relay-channel') {
              const body = (await req.json()) as { hostId: string; token: string }
              return Response.json({ ok: body.hostId === 'h1' && sessionOk(body.token) })
            }
            return new Response('unexpected', { status: 500 })
          }
        })
      },
      RELAY_ROOMS: {
        idFromName: (n: string) => n,
        get: () => ({
          fetch: async (req: Request) => {
            forwarded.push(req)
            return new Response('ok')
          }
        })
      }
    } as unknown as WorkerEnv
    return { env, forwarded }
  }

  test('stamps anonymous + CF-Connecting-IP and overwrites client-forged internal headers', async () => {
    const { env, forwarded } = workerWithStubs(() => true)
    await workerEntry.fetch(
      new Request('https://connect.usetroupe.dev/v1/relay/h1/ws', {
        headers: {
          Upgrade: 'websocket',
          'CF-Connecting-IP': '203.0.113.7',
          [INTERNAL_CLIENT_CLASS_HEADER]: 'session',
          [INTERNAL_CLIENT_ADDRESS_HEADER]: '10.0.0.1'
        }
      }),
      env
    )
    expect(forwarded[0]!.headers.get(INTERNAL_CLIENT_CLASS_HEADER)).toBe('anonymous')
    expect(forwarded[0]!.headers.get(INTERNAL_CLIENT_ADDRESS_HEADER)).toBe('203.0.113.7')
  })

  test('keys IPv6 clients by their /64 and leaves IPv4 as is (#2844 review)', async () => {
    expect(relayAddressKey('203.0.113.7')).toBe('203.0.113.7')
    expect(relayAddressKey('2001:db8:1:2:aaaa::1')).toBe('2001:db8:1:2::/64')
    expect(relayAddressKey('2001:0DB8:0001:0002:ffff:ffff:ffff:fffe')).toBe('2001:db8:1:2::/64')
    expect(relayAddressKey('2001:db8::1')).toBe('2001:db8:0:0::/64')
    expect(relayAddressKey('[2001:db8:1:2::9]')).toBe('2001:db8:1:2::/64')
    expect(relayAddressKey('fe80::1%eth0')).toBe('fe80:0:0:0::/64')
    expect(relayAddressKey('::ffff:198.51.100.4')).toBe('198.51.100.4')
    expect(relayAddressKey('2001:db8:1:3::1')).not.toBe(relayAddressKey('2001:db8:1:2::1'))
    expect(relayAddressKey('')).toBe('unknown')
    expect(relayAddressKey(null)).toBe('unknown')

    // The edge stamps the /64, so a client rotating addresses in its /64 shares one budget.
    const { env, forwarded } = workerWithStubs(() => false)
    for (const ip of ['2001:db8:1:2::1', '2001:db8:1:2:dead:beef:0:7']) {
      await workerEntry.fetch(
        new Request('https://connect.usetroupe.dev/v1/relay/h1/ws', {
          headers: { Upgrade: 'websocket', 'CF-Connecting-IP': ip }
        }),
        env
      )
    }
    expect(forwarded.map((r) => r.headers.get(INTERNAL_CLIENT_ADDRESS_HEADER))).toEqual([
      '2001:db8:1:2::/64',
      '2001:db8:1:2::/64'
    ])
  })

  test('a valid owner session in the subprotocol or header is admitted as session; a bad one stays anonymous', async () => {
    const { env, forwarded } = workerWithStubs((t) => t === 'tcs_good')
    const open = (headers: Record<string, string>) =>
      workerEntry.fetch(
        new Request('https://connect.usetroupe.dev/v1/relay/h1/terminal/ws', {
          headers: { Upgrade: 'websocket', 'CF-Connecting-IP': '198.51.100.4', ...headers }
        }),
        env
      )
    await open({
      'Sec-WebSocket-Protocol': `${RELAY_SUBPROTOCOL}, ${RELAY_BEARER_SUBPROTOCOL_PREFIX}tcs_good`
    })
    await open({ 'X-Troupe-Connect-Authorization': 'Bearer tcs_good' })
    await open({
      'Sec-WebSocket-Protocol': `${RELAY_SUBPROTOCOL}, ${RELAY_BEARER_SUBPROTOCOL_PREFIX}tcs_forged`
    })
    expect(forwarded.map((r) => r.headers.get(INTERNAL_CLIENT_CLASS_HEADER))).toEqual([
      'session',
      'session',
      'anonymous'
    ])
    // The bearer header never reaches the relay room.
    expect(forwarded[1]!.headers.get('X-Troupe-Connect-Authorization')).toBeNull()
  })

  test('the relay room DO enforces the per-address cap and keeps the session budget free', async () => {
    const restore = installFakeWebSocketPair()
    try {
      const room = new RelayHostRoom(fakeRelayState('do-host'))
      expect(await doUpgradeStatus(room, '/v1/relay/do-host/host', {})).toBe(101)

      const anonHeaders = (address: string) => ({
        [INTERNAL_CLIENT_CLASS_HEADER]: 'anonymous',
        [INTERNAL_CLIENT_ADDRESS_HEADER]: address
      })
      for (let i = 0; i < RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpen; i++) {
        expect(
          await doUpgradeStatus(room, '/v1/relay/do-host/ws', anonHeaders('203.0.113.5'))
        ).toBe(101)
      }
      expect(await doUpgradeStatus(room, '/v1/relay/do-host/ws', anonHeaders('203.0.113.5'))).toBe(
        429
      )
      expect(await doUpgradeStatus(room, '/v1/relay/do-host/ws', anonHeaders('203.0.113.6'))).toBe(
        101
      )

      for (let i = 0; i < RELAY_ANONYMOUS_BUDGET.maxOpen; i++) {
        await doUpgradeStatus(room, '/v1/relay/do-host/ws', anonHeaders(`192.0.2.${i}`))
      }
      expect(await doUpgradeStatus(room, '/v1/relay/do-host/ws', anonHeaders('192.0.2.200'))).toBe(
        429
      )
      expect(
        await doUpgradeStatus(room, '/v1/relay/do-host/ws', {
          [INTERNAL_CLIENT_CLASS_HEADER]: 'session',
          [INTERNAL_CLIENT_ADDRESS_HEADER]: '192.0.2.200'
        })
      ).toBe(101)
    } finally {
      restore()
    }
  })
})

describe('live Connect server: relay admission', () => {
  let srv: RunningConnectServer | null = null
  let now = 1_800_000_000_000

  afterEach(() => {
    srv?.stop()
    srv = null
  })

  async function login(server: RunningConnectServer, devLogin: string, devUserId: number) {
    const res = await fetch(`${server.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ devLogin, devUserId })
    })
    expect(res.status).toBe(200)
    return (await res.json()) as { sessionToken: string; user: { githubUserId: number } }
  }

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
    const auth = await login(srv, 'pair-owner', 4242)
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
    return { server: srv, wsBase, hostWs, ownerToken: auth.sessionToken }
  }

  function upgrade(
    server: RunningConnectServer,
    hostId: string,
    extra: Record<string, string> = {}
  ) {
    return fetch(`${server.url}/v1/relay/${hostId}/ws`, {
      headers: {
        Upgrade: 'websocket',
        Connection: 'Upgrade',
        'Sec-WebSocket-Key': btoa('0123456789abcdef'),
        'Sec-WebSocket-Version': '13',
        ...extra
      }
    })
  }

  test('admits a session-less /ws channel, refuses plaintext HTTP, and answers 429 past the anonymous cap', async () => {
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
    const room = server.runtime.relayHub.room(hostId)
    expect(room.openClientChannels('anonymous')).toBe(1)

    // Every other unauthenticated relay use stays refused at the edge.
    const plaintext = await fetch(`${server.url}/v1/relay/${hostId}/health`)
    expect(plaintext.status).toBe(401)
    expect(((await plaintext.json()) as { code: string }).code).toBe('UNAUTHORIZED')

    // Fill the anonymous budget directly, then the next anonymous upgrade is refused before it opens.
    for (let i = 1; i < RELAY_ANONYMOUS_BUDGET.maxOpen; i++) {
      expect(
        room.attachClient(recordingSocket(), '/ws', undefined, now, anon(`192.0.2.${i}`))
      ).toBeTruthy()
    }
    const refused = await upgrade(server, hostId)
    expect(refused.status).toBe(429)
    expect(refused.headers.get('Retry-After')).toBe('30')

    pairing.close()
    hostWs.close()
  })

  test("the owner's Connect session (subprotocol) still opens a channel while anonymous slots are exhausted", async () => {
    const hostId = 'relay-owner-host'
    const { server, wsBase, hostWs, ownerToken } = await bootLinkedOnlineHost(hostId)
    const room = server.runtime.relayHub.room(hostId)
    for (let i = 0; i < RELAY_ANONYMOUS_BUDGET.maxOpen; i++) {
      room.attachClient(recordingSocket(), '/ws', undefined, now, anon(`192.0.2.${i}`))
    }
    expect((await upgrade(server, hostId)).status).toBe(429)

    // Someone else's session is not the owner's: still anonymous, still refused.
    const stranger = await login(server, 'stranger', 777)
    expect(
      (
        await upgrade(server, hostId, {
          'X-Troupe-Connect-Authorization': `Bearer ${stranger.sessionToken}`
        })
      ).status
    ).toBe(429)

    const owner = new WebSocket(`${wsBase}/v1/relay/${hostId}/ws`, [
      RELAY_SUBPROTOCOL,
      `${RELAY_BEARER_SUBPROTOCOL_PREFIX}${ownerToken}`
    ])
    await new Promise<void>((resolve, reject) => {
      owner.onopen = () => resolve()
      owner.onerror = () => reject(new Error('owner channel refused'))
    })
    // The edge selects the plain subprotocol and never echoes the bearer.
    expect(owner.protocol).toBe(RELAY_SUBPROTOCOL)
    for (let i = 0; i < 50 && room.openClientChannels('session') === 0; i++) await Bun.sleep(10)
    expect(room.openClientChannels('session')).toBe(1)

    owner.close()
    hostWs.close()
  })
})
