/**
 * Writes of shared/lww records while other devices write and replies get lost,
 * against a host that merges as `src-tauri/src/web/store/lww.rs` does.
 */
import type { StoreWatchState } from '@shared/types/web-protocol.types'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { WatchHandlers } from '../acp-transport/watch-client'

const { mockTransport } = vi.hoisted(() => ({
  mockTransport: { watches: undefined as unknown }
}))
vi.mock('../acp-transport', async () => {
  const actual = await vi.importActual<typeof import('../acp-transport')>('../acp-transport')
  return { ...actual, getAcpTransport: () => mockTransport }
})
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

import { __resetCommandJournalForTesting } from '../command-journal'
import { STORE_VALUE_MAX_BYTES } from '../persistence-trim'
import { createWebPersistenceApi, type WebPersistenceApi } from '../web-persistence-api'

type Fields = Record<string, unknown>
interface Request {
  id: string
  type: string
  payload: { key: string; value?: { data: unknown }; baseRevision?: number }
}

const KEY = 'settings/context-bar'

/** One shared record, with the revision of each field. */
class Host {
  record: Fields | null = null
  list: unknown[] | null = null
  revisions: Record<string, number> = {}
  revision = 0
  /** Requests on the wire, oldest first. */
  wire: { socket: FakeSocket; request: Request }[] = []
  /** The newest revision the page was told. */
  told = 0

  set(field: string, value: unknown): void {
    this.revision += 1
    this.record = { ...this.record, [field]: value }
    this.revisions[field] = this.revision
  }

  private write(sent: unknown, base: number): boolean {
    const next = this.revision + 1
    if (Array.isArray(sent)) {
      if (this.revision > base) return JSON.stringify(sent) !== JSON.stringify(this.list)
      this.list = sent
      this.revision = next
      return false
    }
    const incoming = sent as Fields
    const record: Fields = { ...this.record }
    for (const field of new Set([...Object.keys(record), ...Object.keys(incoming)])) {
      const same = field in record === field in incoming && record[field] === incoming[field]
      if (same || (this.revisions[field] ?? 0) > base) continue
      if (field in incoming) record[field] = incoming[field]
      else delete record[field]
      this.revisions[field] = next
      this.revision = next
    }
    this.record = record
    return JSON.stringify(sorted(record)) !== JSON.stringify(sorted(incoming))
  }

  /** Carries out the oldest request; its reply arrives unless `lost`. */
  answer(lost = false): void {
    const call = this.wire.shift()
    if (!call) return
    const { payload, type, id } = call.request
    const merged =
      type === 'store_write' && this.write(payload.value?.data, payload.baseRevision ?? 0)
    if (lost) return
    this.told = this.revision
    const held = this.list ?? this.record
    const value = held === null ? null : { _version: 1, data: held }
    call.socket.emit({ id, ok: true, payload: { value, revision: this.revision, merged } })
  }

  /** The socket drops after the host carried out `carriedOut` of the requests. */
  drop(carriedOut: number): void {
    const sockets = new Set(this.wire.map((call) => call.socket))
    for (let i = 0; i < carriedOut; i++) this.answer(true)
    this.wire = []
    for (const socket of sockets) socket.drop()
  }
}

function sorted(record: Fields): [string, unknown][] {
  return Object.entries(record).sort(([a], [b]) => a.localeCompare(b))
}

let host: Host

class FakeSocket {
  static OPEN = 1
  static CONNECTING = 0
  static CLOSING = 2
  static CLOSED = 3
  readyState = FakeSocket.CONNECTING
  onopen: ((ev: Event) => void) | null = null
  onmessage: ((ev: MessageEvent) => void) | null = null
  onerror: ((ev: Event) => void) | null = null
  onclose: ((ev: CloseEvent) => void) | null = null

  constructor(public url: string) {
    queueMicrotask(() => {
      this.readyState = FakeSocket.OPEN
      this.onopen?.(new Event('open'))
      this.emit({ type: 'auth_required', payload: {} })
    })
  }

  emit(message: unknown): void {
    this.onmessage?.({ data: JSON.stringify(message) } as MessageEvent)
  }

  send(data: string): void {
    const request = JSON.parse(data) as Request
    if (request.type === 'authenticate') this.emit({ id: request.id, ok: true, payload: {} })
    else host.wire.push({ socket: this, request })
  }

  drop(): void {
    this.readyState = FakeSocket.CLOSED
    this.onclose?.({ code: 1006 } as CloseEvent)
  }

  close(): void {}
}

const idle = () => new Promise((resolve) => setTimeout(resolve, 0))

async function settle(): Promise<void> {
  for (let i = 0; i < 30; i++) {
    await idle()
    if (host.wire.length === 0) return
    host.answer()
  }
  throw new Error('it never comes to rest')
}

async function onTheWire(): Promise<void> {
  while (host.wire.length === 0) await idle()
}

/** A live watch; `show` delivers what the host holds. */
function watched(): { show: () => void } {
  let handlers: WatchHandlers<StoreWatchState, StoreWatchState> | undefined
  mockTransport.watches = {
    subscribe: (_name: string, given: typeof handlers) => {
      handlers = given
      return () => undefined
    }
  }
  return {
    show: () =>
      handlers?.onDelta?.({
        exists: true,
        value: { _version: 1, data: host.list ?? host.record }
      } as never)
  }
}

function createApi(): WebPersistenceApi {
  return createWebPersistenceApi({
    url: 'ws://host/ws',
    WebSocketImpl: FakeSocket as unknown as typeof WebSocket,
    deviceId: 'device',
    authToken: () => null
  })
}

async function readFirst(api: WebPersistenceApi, key = KEY): Promise<void> {
  const read = api.read(key)
  await settle()
  await read
}

beforeEach(() => {
  __resetCommandJournalForTesting()
  mockTransport.watches = undefined
  host = new Host()
})

describe('shared/lww writes', () => {
  it("keeps another device's change through every later write", async () => {
    host.set('mine', 1)
    host.set('theirs', 1)
    const api = createApi()
    await readFirst(api)
    host.set('theirs', 2)
    for (const mine of [2, 3, 4]) {
      void api.write(KEY, { mine, theirs: 1 })
      await settle()
      expect(host.record).toEqual({ mine, theirs: 2 })
    }
  })

  it('leaves out a field another device removed', async () => {
    host.set('mine', 1)
    host.set('gone', 1)
    const api = createApi()
    await readFirst(api)
    void api.write(KEY, { mine: 2, gone: 1 })
    await settle()
    host.revision += 1
    host.record = { mine: 2 }
    host.revisions.gone = host.revision
    for (const mine of [3, 4]) {
      void api.write(KEY, { mine, gone: 1 })
      await settle()
    }
    expect(host.record).toEqual({ mine: 4 })
  })

  it('saves the change after a write whose reply was lost', async () => {
    host.set('mine', 1)
    const api = createApi()
    await readFirst(api)
    const lost = api.write(KEY, { mine: 2 })
    await onTheWire()
    host.drop(1)
    expect((await lost).success).toBe(false)
    expect(host.record).toEqual({ mine: 2 })
    void api.write(KEY, { mine: 1 })
    await settle()
    expect(host.record).toEqual({ mine: 1 })
  })

  it('saves what a refused write changed once the record fits', async () => {
    host.set('mine', 1)
    const api = createApi()
    await readFirst(api)
    const big = 'x'.repeat(STORE_VALUE_MAX_BYTES)
    expect(await api.write(KEY, { mine: 2, big })).toMatchObject({ code: 'STORE_VALUE_TOO_LARGE' })
    void api.write(KEY, { mine: 2, big: '' })
    await settle()
    expect(host.record).toEqual({ mine: 2, big: '' })
  })

  it('does not bring a refused field back into a later write', async () => {
    host.set('mine', 1)
    const api = createApi()
    const frames = watched()
    api.watchShared(KEY, () => undefined)
    await readFirst(api)
    const big = 'x'.repeat(STORE_VALUE_MAX_BYTES)
    expect((await api.write(KEY, { mine: 1, big })).success).toBe(false)
    host.set('theirs', 5)
    frames.show()
    const saved = api.write(KEY, { mine: 2, theirs: 5 })
    await settle()
    expect((await saved).success).toBe(true)
    expect(host.record).toEqual({ mine: 2, theirs: 5 })
  })

  it('leaves out a field another device removed while a write failed', async () => {
    host.set('x', 0)
    host.set('y', 0)
    const api = createApi()
    await readFirst(api)
    void api.write(KEY, { x: 1, y: 0 })
    await onTheWire()
    host.drop(0)
    host.revision += 1
    host.record = { y: 0 }
    host.revisions.x = host.revision
    void api.write(KEY, { x: 1, y: 1 })
    await settle()
    expect(host.record).toEqual({ y: 1 })
  })

  it("keeps a choice made after another device's change showed during a debounce", async () => {
    host.set('a', 0)
    host.set('b', 0)
    host.set('c', 0)
    const api = createApi()
    const frames = watched()
    api.watchShared(KEY, () => undefined)
    await readFirst(api)
    void api.write(KEY, { a: 0, b: 1, c: 0 })
    void api.writeDebounced(KEY, { a: 1, b: 1, c: 1 })
    host.set('a', 2)
    await settle()
    frames.show()
    void api.writeDebounced(KEY, { a: 0, b: 1, c: 0 })
    // The page never showed c: 1 again; the change still waits.
    void api.writeDebounced(KEY, { a: 0, b: 2, c: 0 })
    void api.flushPendingWrites()
    await settle()
    expect(host.record).toEqual({ a: 0, b: 2, c: 1 })
  })

  it('counts from the shown record after a debounced write with older changes is refused', async () => {
    host.set('a', 0)
    host.set('big', '')
    const api = createApi()
    const frames = watched()
    api.watchShared(KEY, () => undefined)
    await readFirst(api)
    const refused = api.writeDebounced(KEY, { a: 0, big: 'x'.repeat(STORE_VALUE_MAX_BYTES) })
    host.set('theirs', 5)
    frames.show()
    void api.writeDebounced(KEY, { a: 1, big: '', theirs: 5 })
    void api.flushPendingWrites()
    expect(await refused).toMatchObject({ code: 'STORE_VALUE_TOO_LARGE' })
    void api.write(KEY, { a: 1, big: '', theirs: 5 })
    await settle()
    expect(host.record).toEqual({ a: 1, big: '', theirs: 5 })
  })

  it('counts the changes of debounced writes from before the first of them', async () => {
    host.set('a', 1)
    host.set('b', 1)
    const api = createApi()
    await readFirst(api)
    void api.writeDebounced(KEY, { a: 2, b: 1 })
    void api.writeDebounced(KEY, { a: 2, b: 2 })
    void api.flushPendingWrites()
    await settle()
    expect(host.record).toEqual({ a: 2, b: 2 })
    void api.writeDebounced(KEY, { a: 3, b: 2 })
    void api.write(KEY, { a: 3, b: 3 })
    await settle()
    expect(host.record).toEqual({ a: 3, b: 3 })
  })

  it("lets another device's value stand over a change that could not be sent", async () => {
    host.set('a', 0)
    host.set('b', 0)
    host.set('c', 0)
    const api = createApi()
    await readFirst(api)
    void api.write(KEY, { a: 1, b: 0, c: 0 })
    await onTheWire()
    host.drop(0)
    const unsent = api.write(KEY, { a: 1, b: 1, c: 0 })
    await onTheWire()
    host.drop(0)
    expect((await unsent).success).toBe(false)
    host.set('b', 2)
    void api.write(KEY, { a: 1, b: 1, c: 1 })
    await settle()
    expect(host.record).toEqual({ a: 1, b: 2, c: 1 })
  })

  it('deletes only the record the page has seen', async () => {
    host.set('icon', 'mine')
    const api = createApi()
    await readFirst(api)
    const seen = host.revision
    void api.write(KEY, { icon: 'new' })
    await onTheWire()
    host.drop(0)
    host.set('icon', 'theirs')
    void api.write(KEY, { icon: 'newer' })
    await onTheWire()
    host.answer()
    await onTheWire()
    host.drop(0)
    void api.delete(KEY)
    await onTheWire()
    expect(host.wire[0].request).toMatchObject({
      type: 'store_delete',
      payload: { baseRevision: seen }
    })
  })

  it('leaves a list another device changed after a lost write to the host', async () => {
    host.list = ['a']
    host.revision = 1
    const api = createApi()
    await readFirst(api, 'settings/pinned-commands')
    void api.write('settings/pinned-commands', ['a', 'b'])
    await onTheWire()
    host.drop(0)
    host.list = ['theirs']
    host.revision = 2
    void api.write('settings/pinned-commands', ['a', 'b', 'c'])
    await settle()
    expect(host.list).toEqual(['theirs'])
  })

  describe('the agent list', () => {
    const AGENTS = 'acp/agents'
    type Agent = { id: string; command: string; icon?: string }
    const agent = (id: string, command = id): Agent => ({ id, command })
    /** As the page holds it. */
    const shown = (list: Agent[]): Agent[] => list.map((a) => ({ ...a, icon: a.icon }))
    const theirs = (list: Agent[]): void => {
      host.list = list
      host.revision += 1
    }

    it("puts this page's change over a list another device changed", async () => {
      theirs([agent('a'), agent('b')])
      const api = createApi()
      await readFirst(api, AGENTS)
      const changes: unknown[] = []
      api.onSharedChange?.(AGENTS, (data) => changes.push(data))
      theirs([agent('a'), agent('b', 'moved'), agent('x')])
      let done = false
      const saved = api.write(AGENTS, shown([agent('b')])).then((result) => {
        done = true
        return result
      })
      await onTheWire()
      host.answer()
      await onTheWire()
      expect(done).toBe(false)
      await settle()
      expect((await saved).success).toBe(true)
      expect(host.list).toEqual([agent('b', 'moved'), agent('x')])
      expect(changes).toEqual([[agent('b', 'moved'), agent('x')]])
    })

    it('does not take what the loader filled in for an edit', async () => {
      theirs([agent('a'), agent('b')])
      const api = createApi()
      await readFirst(api, AGENTS)
      const filled = (id: string, command = id) => ({ ...agent(id, command), args: [] })
      api.loadedAs(AGENTS, [filled('a'), filled('b')])
      theirs([agent('a'), agent('b', 'moved')])
      void api.write(AGENTS, [filled('a', 'mine'), filled('b')])
      await settle()
      expect(host.list).toEqual([filled('a', 'mine'), agent('b', 'moved')])
    })

    it('shows this page its own change again when it won over one shown meanwhile', async () => {
      const frames = watched()
      theirs([agent('a')])
      const api = createApi()
      let page: unknown
      api.watchShared(AGENTS, (change) => {
        page = change.exists ? change.data : undefined
      })
      await readFirst(api, AGENTS)
      theirs([agent('a', 'theirs')])
      void api.write(AGENTS, [agent('a', 'mine')])
      await onTheWire()
      frames.show()
      expect(page).toEqual([agent('a', 'theirs')])
      await settle()
      expect(host.list).toEqual([agent('a', 'mine')])
      expect(page).toEqual([agent('a', 'mine')])
    })

    it.each([
      ['removes', [agent('a'), agent('x')], [agent('a')], [agent('a')]],
      ['adds back', [agent('b')], [agent('b'), agent('a')], [agent('b'), agent('a')]]
    ])('%s an agent as the page showed it', async (_, shownNow, wanted, result) => {
      // Another device's change is on this page, but its revision isn't known yet.
      const frames = watched()
      theirs(shownNow.length === 2 ? [agent('a')] : [agent('a'), agent('b')])
      const api = createApi()
      api.watchShared(AGENTS, () => undefined)
      await readFirst(api, AGENTS)
      theirs(shownNow)
      frames.show()
      const saved = api.write(AGENTS, wanted)
      await settle()
      expect((await saved).success).toBe(true)
      expect(host.list).toEqual(result)
    })

    it('leaves out an agent that is removed between two rounds', async () => {
      theirs([agent('a')])
      const api = createApi()
      await readFirst(api, AGENTS)
      theirs([agent('a'), agent('x')])
      void api.write(AGENTS, [agent('a', 'mine')])
      await onTheWire()
      host.answer()
      await onTheWire()
      theirs([agent('a')])
      await settle()
      expect(host.list).toEqual([agent('a', 'mine')])
    })

    it('removes an agent whose stored id has spaces around it', async () => {
      theirs([agent(' a '), agent('b')])
      const api = createApi()
      await readFirst(api, AGENTS)
      api.loadedAs(AGENTS, [agent('a'), agent('b')])
      void api.write(AGENTS, [agent('b')])
      await settle()
      expect(host.list).toEqual([agent('b')])
    })

    it('says so when the second write fails', async () => {
      theirs([agent('a')])
      const api = createApi()
      await readFirst(api, AGENTS)
      theirs([agent('a'), agent('x')])
      const saved = api.write(AGENTS, [])
      await onTheWire()
      host.answer()
      await onTheWire()
      host.drop(0)
      expect((await saved).success).toBe(false)
      expect(host.list).toEqual([agent('a'), agent('x')])
    })

    it('keeps what both devices changed, whichever replies are lost', async () => {
      let seed = 7
      const random = (below: number): number => {
        seed = (seed * 48271) % 2147483647
        return seed % below
      }
      for (let run = 0; run < 150; run++) {
        host = new Host()
        theirs([agent('a'), agent('x')])
        const api = createApi()
        await readFirst(api, AGENTS)
        let page: Agent[] = [agent('a'), agent('x')]
        api.onSharedChange?.(AGENTS, (data) => {
          page = data as Agent[]
        })
        const put = (list: Agent[], id: string, command: string | null): Agent[] => {
          const rest = list.filter((a) => a.id !== id)
          return command === null ? rest : [...rest, agent(id, command)]
        }
        const want: Record<string, string | null> = {}
        for (let step = 0; step < 6; step++) {
          const command = random(4) === 0 ? null : `v${run}.${step}`
          if (random(3) === 0) {
            const id = ['x', 'y'][random(2)]
            theirs(put(host.list as Agent[], id, command))
            want[id] = command
            continue
          }
          const id = ['a', 'b'][random(2)]
          page = put(page, id, command)
          want[id] = command
          const saved = api.write(AGENTS, shown(page))
          if (random(4) === 0) {
            await onTheWire()
            host.drop(random(2))
          }
          await settle()
          await saved
        }
        page = put(page, 'last', 'v')
        const saved = api.write(AGENTS, shown(page))
        await settle()
        expect((await saved).success).toBe(true)
        const held = new Map((host.list as Agent[]).map((a) => [a.id, a.command]))
        for (const [id, command] of Object.entries(want)) {
          expect([run, id, held.get(id) ?? null]).toEqual([run, id, command])
        }
      }
    })
  })

  it("shows another device's change that a write's reply told of first", async () => {
    const frames = watched()
    host.set('mine', 1)
    host.set('theirs', 1)
    const api = createApi()
    const changes: unknown[] = []
    api.watchShared(KEY, (change) => changes.push(change))
    await readFirst(api)
    host.set('theirs', 2)
    void api.write(KEY, { mine: 2, theirs: 1 })
    await settle()
    frames.show()
    expect(changes).toEqual([{ exists: true, data: { mine: 2, theirs: 2 } }])
  })

  it('keeps the newest change of each field whatever is lost', async () => {
    for (let seed = 1; seed <= 3000; seed++) {
      await randomRun(seed)
    }
  }, 60_000)
})

/** Mulberry32. */
function random(seed: number): (below: number) => number {
  let state = seed
  return (below) => {
    state = (state + 0x6d2b79f5) | 0
    let t = Math.imul(state ^ (state >>> 15), 1 | state)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) % below
  }
}

async function randomRun(seed: number): Promise<void> {
  const below = random(seed)
  host = new Host()
  const defaults: Fields = { a: 0, b: 0, theirs: 0 }
  // A frame without a field makes the page show its default, which its next write can't tell
  // from a choice. Only a field that was never stored has that, so a watched record has them all.
  const watching = below(2) === 0
  for (const field of Object.keys(defaults)) if (watching || below(4) > 0) host.set(field, 0)
  const frames = watching ? watched() : null
  const api = createApi()
  let page: Fields = {}
  api.watchShared(KEY, (change) => {
    page = { ...defaults, ...(change.exists ? (change.data as Fields) : {}) }
  })
  await readFirst(api)
  // The page fills in the fields the host lacks.
  page = { ...defaults, ...host.record }
  const expected: Fields = {}
  const contested: Record<string, number> = {}
  let theirs: unknown
  const steps: string[] = []
  const change = (field: string): void => {
    page = { ...page, [field]: steps.length + 1 }
    // Until this page hears of another device's change to the field, the host keeps that.
    if ((contested[field] ?? 0) <= host.told) expected[field] = page[field]
    if (below(2)) void api.write(KEY, page)
    else void api.writeDebounced(KEY, page)
  }
  for (let i = below(25); i >= 0; i--) {
    const step = below(14)
    const field = below(2) ? 'a' : 'b'
    if (step < 5) {
      steps.push(`change ${field}`)
      change(field)
    } else if (step === 5) {
      steps.push('other device')
      theirs = 1000 + i
      host.set('theirs', theirs)
    } else if (step === 6) {
      steps.push(`other device ${field}`)
      host.set(field, 1000 + i)
      delete expected[field]
      contested[field] = host.revision
    } else if (step < 10) {
      steps.push('answer')
      host.answer()
    } else if (step === 12) {
      steps.push('frame')
      if (host.record) frames?.show()
    } else if (step === 13) {
      steps.push('flush')
      void api.flushPendingWrites()
    } else {
      const carriedOut = below(2)
      steps.push(`drop ${carriedOut}`)
      host.drop(carriedOut)
    }
    await idle()
  }
  void api.flushPendingWrites()
  await settle()
  // A failed write is stored with the next one.
  steps.push('change c')
  change('c')
  void api.flushPendingWrites()
  await settle()
  const about = `seed ${seed}${watching ? ' watching' : ''}: ${steps.join(', ')}`
  expect(host.record, about).toMatchObject(expected)
  if (theirs !== undefined) expect(host.record?.theirs, about).toBe(theirs)
}
