import { expect, it, vi } from 'vitest'

const { open, connections } = vi.hoisted(() => {
  const connections: Array<{
    close: ReturnType<typeof vi.fn>
    onversionchange: (() => void) | null
  }> = []
  const open = vi.fn(async () => {
    const db = {
      close: vi.fn(),
      onversionchange: null as (() => void) | null,
      transaction: () => ({
        objectStore: () => ({
          getAll: () => {
            const request = { result: [], onsuccess: null as (() => void) | null }
            queueMicrotask(() => request.onsuccess?.())
            return request
          }
        })
      })
    }
    connections.push(db)
    return db
  })
  return { open, connections }
})
vi.mock('./remote-cache-db', () => ({ openRemoteCacheDatabase: open }))
vi.mock('./log-api', () => ({ logFrontendError: vi.fn() }))

import { createOfflineChatCache } from './offline-chat-cache'

it('reuses the connection and opens a fresh one after a schema upgrade closes it', async () => {
  const cache = createOfflineChatCache()
  expect(await cache.get('A', 'c1')).toBeNull()
  expect(await cache.get('B', 'c1')).toBeNull()
  expect(open).toHaveBeenCalledTimes(1)
  connections[0].onversionchange?.()
  expect(connections[0].close).toHaveBeenCalledTimes(1)
  expect(await cache.get('A', 'c1')).toBeNull()
  expect(open).toHaveBeenCalledTimes(2)
})
