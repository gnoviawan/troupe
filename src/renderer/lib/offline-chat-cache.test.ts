import { describe, expect, it, vi } from 'vitest'
import {
  createOfflineChatCache,
  type OfflineChat,
  type OfflineChatBackend
} from './offline-chat-cache'

vi.mock('./log-api', () => ({ logFrontendError: vi.fn() }))
function backend() {
  const rows = new Map<string, OfflineChat>()
  const store: OfflineChatBackend = {
    all: async () => [...rows.values()],
    put: async (row) => {
      rows.set(`${row.hostId}/${row.chatId}`, row)
    },
    delete: async (host, chat) => {
      rows.delete(`${host}/${chat}`)
    }
  }
  return { rows, store }
}
describe('offline chat budget', () => {
  it('uses literal UTF-8 bytes and evicts the least recently accessed chat across hosts', async () => {
    const { rows, store } = backend()
    const cache = createOfflineChatCache(async () => store, 12)
    await cache.put('A', 'c1', 'aaaa') // JSON is 6 bytes
    await cache.put('B', 'c1', 'bbbb') // JSON is 6 bytes
    expect(await cache.get('A', 'c1')).toBe('aaaa')
    await cache.put('B', 'c2', 'cccc')
    expect([...rows.keys()].sort()).toEqual(['A/c1', 'B/c2'])
    expect([...rows.values()].map((row) => row.bytes)).toEqual([6, 6])
    expect(await cache.get('B', 'c1')).toBeNull()
    const reload = createOfflineChatCache(async () => store, 12)
    expect(await reload.get('A', 'c1')).toBe('aaaa')
  })
  it('evicts only chats and retries a quota failure once', async () => {
    const { rows, store } = backend()
    const cache = createOfflineChatCache(async () => store, 100)
    await cache.put('A', 'c1', 'aaaa')
    const put = vi
      .spyOn(store, 'put')
      .mockRejectedValueOnce(new DOMException('full', 'QuotaExceededError'))
    await cache.put('B', 'c1', 'bbbb')
    expect(put).toHaveBeenCalledTimes(2)
    expect([...rows.keys()]).toEqual(['B/c1'])
  })
  it('degrades to memory without throwing after the quota retry fails', async () => {
    const { store } = backend()
    vi.spyOn(store, 'put').mockRejectedValue(new DOMException('full', 'QuotaExceededError'))
    const cache = createOfflineChatCache(async () => store, 100)
    await expect(cache.put('A', 'c1', 'offline')).resolves.toBe(false)
    expect(store.put).toHaveBeenCalledTimes(2)
    expect(await cache.get('A', 'c1')).toBe('offline')
    expect(store.put).toHaveBeenCalledTimes(2)
  })
})

describe('offline snapshot read and admission safety', () => {
  it('rejects a 14-byte snapshot without evicting either 6-byte host history', async () => {
    const { rows, store } = backend()
    const cache = createOfflineChatCache(async () => store, 12)
    await cache.put('A', 'c1', 'aaaa')
    await cache.put('B', 'c1', 'bbbb')
    expect(await cache.put('A', 'c1', 'abcdefghijkl')).toBe(false)
    expect([...rows.keys()]).toEqual(['A/c1', 'B/c1'])
    expect(await cache.get('A', 'c1')).toBe('aaaa')
    expect(await cache.get('B', 'c1')).toBe('bbbb')
    const reload = createOfflineChatCache(async () => store, 12)
    expect(await reload.get('A', 'c1')).toBe('aaaa')
    expect(await reload.get('B', 'c1')).toBe('bbbb')
  })
  it('reading an older page snapshot leaves the newer durable snapshot intact', async () => {
    const { rows, store } = backend()
    const firstTab = createOfflineChatCache(async () => store)
    const secondTab = createOfflineChatCache(async () => store)
    await firstTab.put('A', 'c1', { seq: 10 })
    await secondTab.put('A', 'c1', { seq: 20 })
    expect(await firstTab.get('A', 'c1')).toEqual({ seq: 10 })
    expect(JSON.parse(rows.get('A/c1')!.json)).toEqual({ seq: 20 })
    const reload = createOfflineChatCache(async () => store)
    expect(await reload.get('A', 'c1')).toEqual({ seq: 20 })
  })
})

it('deletes durable data after a transient write failure enters memory fallback', async () => {
  const { rows, store } = backend()
  const cache = createOfflineChatCache(async () => store, 100)
  await cache.put('A', 'c1', 'saved')
  const write = vi.spyOn(store, 'put').mockRejectedValueOnce(new Error('temporary'))
  await cache.put('A', 'c2', 'fallback')
  write.mockRestore()
  await cache.delete('A', 'c1')
  expect([...rows.keys()]).toEqual([])
  expect(await createOfflineChatCache(async () => store, 100).get('A', 'c1')).toBeNull()
})

it('a failed eviction leaves the durable cache in use', async () => {
  const { rows, store } = backend()
  const cache = createOfflineChatCache(async () => store, 100)
  await cache.put('A', 'crew', 'copy')
  vi.spyOn(store, 'delete').mockRejectedValueOnce(new Error('busy'))
  expect(await cache.evict('A', 'crew')).toBe(false)
  expect(await cache.put('A', 'c1', 'aaaa')).toBe(true)
  expect(await cache.evict('A', 'crew')).toBe(true)
  expect([...rows.keys()]).toEqual(['A/c1'])
})

it('touch uses the same increasing recency clock as writes', async () => {
  const { store } = backend()
  const touched: number[] = []
  store.touch = async (_host, _chat, accessed) => {
    touched.push(accessed)
  }
  const now = vi.spyOn(Date, 'now').mockReturnValue(100)
  try {
    const cache = createOfflineChatCache(async () => store, 100)
    await cache.put('A', 'c1', 'one')
    await cache.put('A', 'c2', 'two')
    await cache.touch('A', 'c1')
    expect(touched).toEqual([102])
  } finally {
    now.mockRestore()
  }
})
