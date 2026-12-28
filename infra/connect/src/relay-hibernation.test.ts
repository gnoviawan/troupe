import { afterEach, beforeEach, describe, expect, test } from 'bun:test'
import { fakeRelayState, installFakeWebSocketPair } from './hibernation-fake'
import { INTERNAL_CLIENT_ADDRESS_HEADER, INTERNAL_CLIENT_CLASS_HEADER } from './relay-client-auth'
import { RELAY_ANONYMOUS_BUDGET, RELAY_ANONYMOUS_PER_ADDRESS_BUDGET } from './relay-room'
import workerEntry, { RelayHostRoom, type WorkerEnv } from './worker'

/**
 * Cloudflare evicts an idle room and keeps its sockets. A room built on the
 * same state is the room that wakes for the next event.
 */
describe('relay room across hibernation', () => {
  let restorePair = () => {}
  beforeEach(() => {
    restorePair = installFakeWebSocketPair()
  })
  afterEach(() => restorePair())

  type State = ReturnType<typeof fakeRelayState>

  async function open(room: RelayHostRoom, path: string, headers: Record<string, string> = {}) {
    // Bun refuses to build a 101 Response, so a throw means "admitted".
    const res = await room
      .fetch(
        new Request(`https://relay.internal/v1/relay/h${path}`, {
          headers: { Upgrade: 'websocket', ...headers }
        })
      )
      .catch(() => null)
    return res?.status ?? 101
  }

  const from = (address: string) => ({
    [INTERNAL_CLIENT_CLASS_HEADER]: 'anonymous',
    [INTERNAL_CLIENT_ADDRESS_HEADER]: address
  })
  const frames = (state: State, socket = 0) =>
    state.sockets[socket]!.sent.map((s) => JSON.parse(s) as Record<string, unknown>)
  const online = async (room: RelayHostRoom, spki: string) =>
    (
      (await (
        await room.fetch(new Request(`https://relay.internal/__internal/status?spki=${spki}`))
      ).json()) as { connected: boolean }
    ).connected

  async function connectedRoom() {
    const state = fakeRelayState('h')
    const room = new RelayHostRoom(state)
    await open(room, '/host', { 'x-troupe-host-spki': 'spki-1' })
    await open(room, '/ws', from('203.0.113.5'))
    const channelId = frames(state)[0]!.channelId as string
    return { state, room, channelId }
  }

  test('a woken room still knows its host, its key and its channels, in both directions', async () => {
    const { state, channelId } = await connectedRoom()
    const [host, client] = state.sockets as [State['sockets'][0], State['sockets'][0]]

    const woken = new RelayHostRoom(state)
    expect(await online(woken, 'spki-1')).toBe(true)
    expect(await online(woken, 'other')).toBe(false)

    woken.webSocketMessage(client, 'to-host')
    expect(frames(state).at(-1)).toEqual({
      type: 'ws_frame',
      channelId,
      data: 'to-host',
      binary: false
    })
    woken.webSocketMessage(host, JSON.stringify({ type: 'ws_frame', channelId, data: 'to-client' }))
    expect(client.sent).toEqual(['to-client'])
    expect(frames(state).filter((f) => f.type === 'ws_open')).toHaveLength(1)
  })

  test('a close that wakes the room reaches the other side', async () => {
    const a = await connectedRoom()
    new RelayHostRoom(a.state).webSocketClose(a.state.sockets[1]!, 1000, '')
    expect(frames(a.state).at(-1)).toEqual({ type: 'ws_close', channelId: a.channelId })

    const b = await connectedRoom()
    new RelayHostRoom(b.state).webSocketClose(b.state.sockets[0]!, 1006, '')
    expect(b.state.sockets[1]!.closed).toEqual([{ code: 1012, reason: 'host relay disconnected' }])
  })

  test('a woken room does not take back a superseded host or its late frames', async () => {
    const { state, room } = await connectedRoom()
    await open(room, '/host', { 'x-troupe-host-spki': 'spki-2' })
    await open(room, '/ws', from('203.0.113.5'))
    expect(state.sockets[0]!.closed).toEqual([{ code: 4000, reason: 'superseded' }])

    const woken = new RelayHostRoom(state)
    expect(await online(woken, 'spki-2')).toBe(true)
    const channelId = frames(state, 2)[0]!.channelId as string
    woken.webSocketMessage(state.sockets[0]!, JSON.stringify({ type: 'ws_close', channelId }))
    woken.webSocketClose(state.sockets[0]!, 4000, 'superseded')
    expect(await online(woken, 'spki-2')).toBe(true)
    expect(state.sockets[3]!.closed).toEqual([])
  })

  test('a peer that closed is not restored while its socket lingers', async () => {
    const { state, room } = await connectedRoom()
    room.webSocketClose(state.sockets[0]!, 1000, '')
    expect(await online(new RelayHostRoom(state), 'spki-1')).toBe(false)
  })

  test('hibernation resets neither the open-channel cap nor the open rate of an address', async () => {
    const { state, room } = await connectedRoom()
    for (let i = 1; i < RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpen; i++) {
      expect(await open(room, '/ws', from('203.0.113.5'))).toBe(101)
    }
    expect(await open(new RelayHostRoom(state), '/ws', from('203.0.113.5'))).toBe(429)

    let opens: number = RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpen
    let woken = new RelayHostRoom(state)
    const live = () => state.sockets.slice(1).filter((s) => s.deserializeAttachment() !== null)
    for (; opens < RELAY_ANONYMOUS_PER_ADDRESS_BUDGET.maxOpensPerWindow; opens++) {
      woken.webSocketClose(live()[0]!, 1000, '')
      woken = new RelayHostRoom(state)
      expect(await open(woken, '/ws', from('203.0.113.5'))).toBe(101)
    }
    for (const ws of live()) woken.webSocketClose(ws, 1000, '')
    expect(await open(new RelayHostRoom(state), '/ws', from('203.0.113.5'))).toBe(429)
    expect(await open(new RelayHostRoom(state), '/ws', from('203.0.113.6'))).toBe(101)
    expect(opens).toBeLessThan(RELAY_ANONYMOUS_BUDGET.maxOpensPerWindow)
  })
})

test('host paths dialled on Connect itself end at the edge, with no Durable Object request', async () => {
  const untouched = {
    idFromName: (name: string) => name,
    get: () => {
      throw new Error('billed a Durable Object request')
    }
  }
  const env = { CONTROL_PLANE: untouched, RELAY_ROOMS: untouched } as WorkerEnv
  for (const path of ['/ws', '/terminal/ws']) {
    const res = await workerEntry.fetch(
      new Request(`https://connect.usetroupe.dev${path}`, { headers: { Upgrade: 'websocket' } }),
      env
    )
    expect(res.status).toBe(404)
  }
})
