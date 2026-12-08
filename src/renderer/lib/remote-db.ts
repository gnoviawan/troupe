import { logFrontendError } from './log-api'

export const REMOTE_DB_NAME = 'troupe-remote-v1'
export const REMOTE_DB_VERSION = 3

let openPromise: Promise<IDBDatabase> | null = null
let openFactory: IDBFactory | null = null

/**
 * Single opener for the shared remote IndexedDB database (`troupe-remote-v1`, v3).
 * Creates any missing store among `hosts`, `keys`, and `chats` without deleting
 * or recreating existing stores so v1/v2 records survive upgrades in any order.
 */
export function openRemoteDb(): Promise<IDBDatabase> {
  if (typeof indexedDB === 'undefined') {
    return Promise.reject(new Error('IndexedDB is unavailable'))
  }
  if (openPromise && openFactory === indexedDB) return openPromise

  let request: IDBOpenDBRequest
  try {
    request = indexedDB.open(REMOTE_DB_NAME, REMOTE_DB_VERSION)
  } catch (error) {
    void logFrontendError({
      level: 'warn',
      source: 'remote-db',
      message: `Failed to open remote IndexedDB: ${
        error instanceof Error ? error.message : String(error)
      }`
    })
    return Promise.reject(error)
  }

  const factory = indexedDB
  const opened = new Promise<IDBDatabase>((resolve, reject) => {
    request.onupgradeneeded = () => {
      const db = request.result
      if (!db.objectStoreNames.contains('hosts')) {
        db.createObjectStore('hosts', { keyPath: 'id' })
      }
      if (!db.objectStoreNames.contains('keys')) {
        db.createObjectStore('keys')
      }
      if (!db.objectStoreNames.contains('chats')) {
        db.createObjectStore('chats', { keyPath: ['hostId', 'chatId'] })
      }
    }

    request.onerror = () => {
      if (openPromise === opened) {
        openPromise = null
        openFactory = null
      }
      const error = request.error ?? new Error('Remote IndexedDB open failed')
      void logFrontendError({
        level: 'warn',
        source: 'remote-db',
        message: `Remote IndexedDB open failed: ${error.message}`
      })
      reject(error)
    }

    request.onblocked = () => {
      if (openPromise === opened) {
        openPromise = null
        openFactory = null
      }
      try {
        request.result?.close()
      } catch {
        // request.result throws InvalidStateError while the open request is pending.
      }
      void logFrontendError({
        level: 'warn',
        source: 'remote-db',
        message: 'Remote IndexedDB upgrade blocked by another open connection'
      })
      reject(new Error('Remote IndexedDB upgrade blocked'))
    }

    request.onsuccess = () => {
      const db = request.result
      db.onversionchange = () => {
        if (openPromise === opened) {
          openPromise = null
          openFactory = null
        }
        db.close()
      }
      db.onclose = () => {
        if (openPromise === opened) {
          openPromise = null
          openFactory = null
        }
      }
      resolve(db)
    }
  })

  openPromise = opened
  openFactory = factory
  void opened.catch(() => {
    if (openPromise === opened) {
      openPromise = null
      openFactory = null
    }
  })
  return opened
}

/** Test seam: close and forget any memoised connection between tests. */
export function __resetRemoteDbForTesting(): void {
  const current = openPromise
  openPromise = null
  openFactory = null
  if (current) {
    void current.then(
      (db) => {
        try {
          db.close()
        } catch {
          // Ignore close errors on stubbed or already-closed handles.
        }
      },
      () => undefined
    )
  }
}
