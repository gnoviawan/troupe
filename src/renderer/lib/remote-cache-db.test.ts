import { afterEach, describe, expect, it, vi } from 'vitest'
import { openRemoteCacheDatabase } from './remote-cache-db'
import { __resetRemoteDbForTesting } from './remote-db'

afterEach(() => {
  __resetRemoteDbForTesting()
  vi.unstubAllGlobals()
})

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
      expect(open).toHaveBeenCalledWith('troupe-remote-v1', 3)
      expect(stores).toContain('hosts')
      expect(stores).toContain('keys')
      expect(stores).toContain('chats')
      for (const name of existing) {
        expect(createObjectStore).not.toHaveBeenCalledWith(name)
        expect(createObjectStore).not.toHaveBeenCalledWith(name, expect.anything())
      }
      if (!existing.includes('keys')) expect(createObjectStore).toHaveBeenCalledWith('keys')
      if (!existing.includes('chats'))
        expect(createObjectStore).toHaveBeenCalledWith('chats', { keyPath: ['hostId', 'chatId'] })
    })
  }
})
