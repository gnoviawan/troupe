import { afterEach, describe, expect, it, vi } from 'vitest'
import { openRemoteCacheDatabase } from './remote-cache-db'

afterEach(() => vi.unstubAllGlobals())
describe('remote cache schema upgrades', () => {
  for (const existing of [['hosts'], ['hosts', 'keys'], ['hosts', 'chats', 'keys']]) {
    it(`preserves existing ${existing.join(', ')} stores`, async () => {
      const stores = [...existing]
      const createObjectStore = vi.fn((name: string) => {
        stores.push(name)
      })
      const db = {
        objectStoreNames: { contains: (name: string) => stores.includes(name) },
        createObjectStore,
        close: vi.fn()
      }
      const request: { result: typeof db; onupgradeneeded?: () => void; onsuccess?: () => void } = {
        result: db
      }
      const open = vi.fn(() => {
        queueMicrotask(() => {
          request.onupgradeneeded?.()
          request.onsuccess?.()
        })
        return request
      })
      vi.stubGlobal('indexedDB', { open })
      await openRemoteCacheDatabase()
      expect(open).toHaveBeenCalledWith('troupe-remote-v1', 2)
      expect(stores).toContain('hosts')
      expect(stores).toContain('chats')
      if (existing.includes('keys')) expect(stores).toContain('keys')
      expect(createObjectStore).not.toHaveBeenCalledWith('keys')
      if (!existing.includes('chats'))
        expect(createObjectStore).toHaveBeenCalledWith('chats', { keyPath: ['hostId', 'chatId'] })
    })
  }
})
