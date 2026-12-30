import { logFrontendError } from './log-api'
import { openRemoteCacheDatabase } from './remote-cache-db'

export const OFFLINE_CHAT_BYTE_BUDGET = 50 * 1024 * 1024
export interface OfflineChat {
  hostId: string
  chatId: string
  json: string
  bytes: number
  accessed: number
}
export interface OfflineChatBackend {
  all(): Promise<OfflineChat[]>
  put(row: OfflineChat): Promise<void>
  delete(hostId: string, chatId: string): Promise<void>
  touch?(hostId: string, chatId: string, accessed: number): Promise<void>
  writeBudgeted?(row: OfflineChat, budget: number, evictAll: boolean): Promise<void>
}
function request<T>(value: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    value.onsuccess = () => resolve(value.result)
    value.onerror = () => reject(value.error)
  })
}
let cachedDatabase: Promise<IDBDatabase> | undefined
async function cacheDatabase(): Promise<IDBDatabase> {
  cachedDatabase ??= openRemoteCacheDatabase()
    .then((db) => {
      const previous = db.onversionchange
      db.onversionchange = (event) => {
        if (previous) previous.call(db, event)
        else db.close()
        cachedDatabase = undefined
      }
      return db
    })
    .catch((error) => {
      cachedDatabase = undefined
      throw error
    })
  return cachedDatabase
}
async function indexedBackend(): Promise<OfflineChatBackend> {
  const db = await cacheDatabase()
  const mutate = (operation: (store: IDBObjectStore) => void): Promise<void> =>
    new Promise((resolve, reject) => {
      const tx = db.transaction('chats', 'readwrite')
      tx.oncomplete = () => resolve()
      tx.onerror = tx.onabort = () => reject(tx.error)
      operation(tx.objectStore('chats'))
    })
  return {
    touch: (hostId, chatId, accessed) =>
      mutate((store) => {
        const read = store.get([hostId, chatId])
        read.onsuccess = () => {
          if (read.result) store.put({ ...read.result, accessed })
        }
      }),
    writeBudgeted: (row, budget, evictAll) =>
      new Promise((resolve, reject) => {
        if (row.bytes > budget) {
          resolve()
          return
        }
        const tx = db.transaction('chats', 'readwrite')
        tx.oncomplete = () => resolve()
        tx.onerror = tx.onabort = () => reject(tx.error)
        const store = tx.objectStore('chats')
        const read = store.getAll()
        read.onsuccess = () => {
          const rows = (read.result as OfflineChat[])
            .filter((r) => r.hostId !== row.hostId || r.chatId !== row.chatId)
            .sort((a, b) => a.accessed - b.accessed)
          let total = rows.reduce((sum, r) => sum + r.bytes, row.bytes)
          for (const victim of rows) {
            if (!evictAll && total <= budget) break
            store.delete([victim.hostId, victim.chatId])
            total -= victim.bytes
          }
          if (row.bytes <= budget) store.put(row)
          else store.delete([row.hostId, row.chatId])
        }
      }),
    all: () => request(db.transaction('chats', 'readonly').objectStore('chats').getAll()),
    put: (row) =>
      mutate((store) => {
        store.put(row)
      }),
    delete: (hostId, chatId) =>
      mutate((store) => {
        store.delete([hostId, chatId])
      })
  }
}

/** Serialized LRU operations keep the total budget consistent across hosts. */
export function createOfflineChatCache(
  backend: () => Promise<OfflineChatBackend> = indexedBackend,
  budget = OFFLINE_CHAT_BYTE_BUDGET
) {
  const memory = new Map<string, OfflineChat>()
  let memoryOnly = false
  let tail = Promise.resolve()
  let clock = 0
  const key = (host: string, chat: string) => JSON.stringify([host, chat])
  const enqueue = <T>(operation: () => Promise<T>): Promise<T> => {
    const result = tail.then(operation)
    tail = result.then(
      () => {},
      () => {}
    )
    return result
  }
  const hasNoStorage = () => backend === indexedBackend && typeof indexedDB === 'undefined'
  const fallback = () => {
    if (!memoryOnly)
      void logFrontendError({
        level: 'warn',
        source: 'offline-chat-cache',
        message: 'Offline chat storage unavailable; using bounded page memory'
      })
    memoryOnly = true
  }
  function pruneMemory() {
    let total = [...memory.values()].reduce((sum, row) => sum + row.bytes, 0)
    for (const row of [...memory.values()].sort((a, b) => a.accessed - b.accessed)) {
      if (total <= budget) break
      memory.delete(key(row.hostId, row.chatId))
      total -= row.bytes
    }
  }
  async function persistUnlocked(row: OfflineChat): Promise<boolean> {
    if (memoryOnly || row.bytes > budget) return false
    try {
      const db = await backend()
      if (db.writeBudgeted) {
        try {
          await db.writeBudgeted(row, budget, false)
        } catch (error) {
          if (
            !(
              error &&
              typeof error === 'object' &&
              'name' in error &&
              error.name === 'QuotaExceededError'
            )
          )
            throw error
          await db.writeBudgeted(row, budget, true)
        }
        return row.bytes <= budget
      }
      const rows = (await db.all())
        .filter((r) => r.hostId !== row.hostId || r.chatId !== row.chatId)
        .sort((a, b) => a.accessed - b.accessed)
      let total = rows.reduce((sum, r) => sum + r.bytes, row.bytes)
      while (total > budget && rows.length) {
        const victim = rows.shift()!
        await db.delete(victim.hostId, victim.chatId)
        total -= victim.bytes
      }
      if (row.bytes > budget) {
        await db.delete(row.hostId, row.chatId)
        return false
      }
      try {
        await db.put(row)
      } catch (error) {
        if (
          !(
            error &&
            typeof error === 'object' &&
            'name' in error &&
            error.name === 'QuotaExceededError'
          )
        )
          throw error
        // Only this disposable cache is evicted; saved hosts and keys stay intact.
        for (const victim of rows) await db.delete(victim.hostId, victim.chatId)
        await db.put(row)
      }
      return true
    } catch {
      fallback()
      return false
    }
  }
  async function persist(row: OfflineChat): Promise<boolean> {
    if (typeof navigator !== 'undefined' && navigator.locks?.request)
      return navigator.locks.request('troupe-offline-chat-budget', () => persistUnlocked(row))
    return persistUnlocked(row)
  }
  return {
    touch(hostId: string, chatId: string): Promise<void> {
      return enqueue(async () => {
        if (memoryOnly) return
        try {
          const db = await backend()
          clock = Math.max(Date.now(), clock + 1)
          if (db.touch) await db.touch(hostId, chatId, clock)
        } catch {
          fallback()
        }
      })
    },
    delete(hostId: string, chatId: string): Promise<void> {
      return enqueue(async () => {
        memory.delete(key(hostId, chatId))
        try {
          await (await backend()).delete(hostId, chatId)
        } catch {
          fallback()
        }
      })
    },
    /**
     * Delete a copy that is not to be kept, and answer whether it is gone. A
     * failure leaves the other chats alone: the caller tries again later.
     */
    evict(hostId: string, chatId: string): Promise<boolean> {
      return enqueue(async () => {
        memory.delete(key(hostId, chatId))
        if (hasNoStorage()) return true
        try {
          await (await backend()).delete(hostId, chatId)
          return true
        } catch {
          return false
        }
      })
    },
    /**
     * Delete every cached chat belonging to `hostId`, leaving other hosts intact.
     * Durable backend failures propagate so callers never report removal as complete
     * while cached chats remain on disk.
     */
    deleteHost(hostId: string): Promise<void> {
      return enqueue(async () => {
        if (!hasNoStorage()) {
          const db = await backend()
          const rows = (await db.all()).filter((row) => row.hostId === hostId)
          for (const row of rows) {
            await db.delete(row.hostId, row.chatId)
          }
        }
        for (const [k, row] of memory.entries()) {
          if (row.hostId === hostId) memory.delete(k)
        }
      })
    },
    /** List cached chats for `hostId` ordered by most recently accessed first. */
    listHost(
      hostId: string
    ): Promise<Array<{ chatId: string; payload: unknown; accessed: number }>> {
      return enqueue(async () => {
        const byChat = new Map<string, OfflineChat>()
        if (!memoryOnly) {
          try {
            const rows = await (await backend()).all()
            for (const row of rows) {
              if (row.hostId === hostId) byChat.set(row.chatId, row)
            }
          } catch {
            fallback()
          }
        }
        for (const row of memory.values()) {
          if (row.hostId === hostId) {
            const existing = byChat.get(row.chatId)
            if (!existing || row.accessed >= existing.accessed) byChat.set(row.chatId, row)
          }
        }
        const results: Array<{ chatId: string; payload: unknown; accessed: number }> = []
        for (const row of [...byChat.values()].sort((a, b) => b.accessed - a.accessed)) {
          try {
            results.push({
              chatId: row.chatId,
              payload: JSON.parse(row.json) as unknown,
              accessed: row.accessed
            })
          } catch {
            // Skip corrupt entries without hiding valid cached chats.
          }
        }
        return results
      })
    },
    put(hostId: string, chatId: string, payload: unknown): Promise<boolean> {
      return enqueue(async () => {
        try {
          const json = JSON.stringify(payload)
          clock = Math.max(Date.now(), clock + 1)
          const row = {
            hostId,
            chatId,
            json,
            bytes: new TextEncoder().encode(json).byteLength,
            accessed: clock
          }
          if (row.bytes > budget) return false
          memory.delete(key(hostId, chatId))
          memory.set(key(hostId, chatId), row)
          pruneMemory()
          return await persist(row)
        } catch {
          fallback()
          return false
        }
      })
    },
    get(hostId: string, chatId: string): Promise<unknown | null> {
      return enqueue(async () => {
        let row = memory.get(key(hostId, chatId))
        if (!row && !memoryOnly) {
          try {
            row = (await (await backend()).all()).find(
              (r) => r.hostId === hostId && r.chatId === chatId
            )
          } catch {
            fallback()
          }
        }
        if (!row) return null
        try {
          const value: unknown = JSON.parse(row.json)
          clock = Math.max(Date.now(), clock + 1)
          row = { ...row, accessed: clock }
          memory.set(key(hostId, chatId), row)
          pruneMemory()
          if (!memoryOnly) {
            try {
              const db = await backend()
              if (db.touch) await db.touch(hostId, chatId, clock)
              else {
                // Re-read durable contents under the budget lock; never write a page's stale row.
                const touch = async () => {
                  const current = (await db.all()).find(
                    (r) => r.hostId === hostId && r.chatId === chatId
                  )
                  if (current) await db.put({ ...current, accessed: clock })
                }
                if (typeof navigator !== 'undefined' && navigator.locks?.request)
                  await navigator.locks.request('troupe-offline-chat-budget', touch)
                else await touch()
              }
            } catch {
              fallback()
            }
          }
          return value
        } catch {
          return null
        }
      })
    }
  }
}
export const offlineChatCache = createOfflineChatCache()
