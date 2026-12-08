import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('./log-api', () => ({ logFrontendError: vi.fn() }))

import type { DeviceCredential } from './device-credential'
import {
  clearDeviceCredential,
  loadDeviceCredential,
  saveDeviceCredential
} from './device-credential-store'
import { createOfflineChatCache } from './offline-chat-cache'
import { openRemoteCacheDatabase } from './remote-cache-db'
import {
  __resetRemoteDbForTesting,
  openRemoteDb,
  REMOTE_DB_NAME,
  REMOTE_DB_VERSION
} from './remote-db'
import { __resetSavedHostsForTesting, type SavedHost, savedHostsStore } from './saved-hosts'

interface StoreState {
  keyPath: string | string[] | null
  records: Map<string, unknown>
}

interface DbState {
  version: number
  stores: Map<string, StoreState>
  createdStores: Array<{ name: string; options?: IDBObjectStoreParameters }>
  deletedStores: string[]
}

interface FakeConnection {
  version: number
  closed: boolean
  onversionchange: ((event: Event) => void) | null
  onclose: ((event: Event) => void) | null
  objectStoreNames: { contains(name: string): boolean }
  createObjectStore(name: string, options?: IDBObjectStoreParameters): Record<string, never>
  deleteObjectStore(name: string): void
  transaction(storeName: string, mode: IDBTransactionMode): unknown
  close(): void
}

function serializeKey(key: unknown): string {
  return JSON.stringify(key)
}

function extractKey(store: StoreState, value: unknown, explicitKey?: unknown): string {
  if (store.keyPath === null) {
    if (explicitKey === undefined) throw new Error('Out-of-line key required')
    return serializeKey(explicitKey)
  }
  const record = value as Record<string, unknown>
  if (Array.isArray(store.keyPath)) {
    return serializeKey(store.keyPath.map((part) => record[part]))
  }
  return serializeKey(record[store.keyPath])
}

function createFakeIndexedDb(initial?: {
  version: number
  stores: Array<{
    name: string
    keyPath: string | string[] | null
    entries?: Array<{ key?: unknown; value: unknown }>
  }>
}) {
  const databases = new Map<string, DbState>()
  if (initial) {
    const stores = new Map<string, StoreState>()
    for (const def of initial.stores) {
      const store: StoreState = { keyPath: def.keyPath, records: new Map() }
      for (const entry of def.entries ?? []) {
        store.records.set(extractKey(store, entry.value, entry.key), entry.value)
      }
      stores.set(def.name, store)
    }
    databases.set(REMOTE_DB_NAME, {
      version: initial.version,
      stores,
      createdStores: [],
      deletedStores: []
    })
  }

  const connections: FakeConnection[] = []
  let blockNextOpen = false
  let failNextOpen: Error | null = null

  const open = vi.fn((name: string, requestedVersion = 1) => {
    const request: {
      result?: FakeConnection
      error: Error | null
      onupgradeneeded: (() => void) | null
      onsuccess: (() => void) | null
      onerror: (() => void) | null
      onblocked: (() => void) | null
    } = {
      error: null,
      onupgradeneeded: null,
      onsuccess: null,
      onerror: null,
      onblocked: null
    }

    queueMicrotask(() => {
      if (blockNextOpen) {
        blockNextOpen = false
        request.onblocked?.()
        return
      }
      if (failNextOpen) {
        request.error = failNextOpen
        failNextOpen = null
        request.onerror?.()
        return
      }

      let state = databases.get(name)
      if (!state) {
        state = { version: 0, stores: new Map(), createdStores: [], deletedStores: [] }
        databases.set(name, state)
      }
      if (requestedVersion < state.version) {
        request.error = new Error(
          `Requested version (${requestedVersion}) is less than existing (${state.version})`
        )
        request.onerror?.()
        return
      }

      const dbState = state
      const conn: FakeConnection = {
        version: requestedVersion,
        closed: false,
        onversionchange: null,
        onclose: null,
        objectStoreNames: {
          contains: (storeName: string) => dbState.stores.has(storeName)
        },
        createObjectStore: (storeName: string, options?: IDBObjectStoreParameters) => {
          if (dbState.stores.has(storeName)) {
            throw new Error(`Object store ${storeName} already exists`)
          }
          const keyPath = options?.keyPath ?? null
          dbState.stores.set(storeName, { keyPath, records: new Map() })
          dbState.createdStores.push({ name: storeName, options })
          return {}
        },
        deleteObjectStore: (storeName: string) => {
          dbState.stores.delete(storeName)
          dbState.deletedStores.push(storeName)
        },
        transaction: (storeName: string) => {
          if (conn.closed) throw new Error('InvalidStateError: database connection is closed')
          const storeState = dbState.stores.get(storeName)
          if (!storeState) throw new Error(`NotFoundError: missing store ${storeName}`)

          const tx: {
            error: Error | null
            oncomplete: (() => void) | null
            onerror: (() => void) | null
            onabort: (() => void) | null
            objectStore: (requestedStore: string) => unknown
          } = {
            error: null,
            oncomplete: null,
            onerror: null,
            onabort: null,
            objectStore: (requestedStore: string) => {
              const target = dbState.stores.get(requestedStore)
              if (!target) throw new Error(`NotFoundError: missing store ${requestedStore}`)
              const schedule = <T>(compute: () => T) => {
                const req: {
                  result: T | undefined
                  error: Error | null
                  onsuccess: (() => void) | null
                  onerror: (() => void) | null
                } = {
                  result: undefined,
                  error: null,
                  onsuccess: null,
                  onerror: null
                }
                queueMicrotask(() => {
                  try {
                    req.result = compute()
                    req.onsuccess?.()
                    tx.oncomplete?.()
                  } catch (error) {
                    req.error = error instanceof Error ? error : new Error(String(error))
                    tx.error = req.error
                    req.onerror?.()
                    tx.onerror?.()
                  }
                })
                return req
              }
              return {
                get: (key: unknown) => schedule(() => target.records.get(serializeKey(key))),
                getAll: () => schedule(() => [...target.records.values()]),
                put: (value: unknown, key?: unknown) =>
                  schedule(() => {
                    target.records.set(extractKey(target, value, key), value)
                    return key
                  }),
                delete: (key: unknown) =>
                  schedule(() => {
                    target.records.delete(serializeKey(key))
                  }),
                clear: () =>
                  schedule(() => {
                    target.records.clear()
                  })
              }
            }
          }
          return tx
        },
        close: () => {
          conn.closed = true
        }
      }

      request.result = conn
      connections.push(conn)
      if (requestedVersion > dbState.version) {
        dbState.version = requestedVersion
        request.onupgradeneeded?.()
      }
      request.onsuccess?.()
    })

    return request as unknown as IDBOpenDBRequest
  })

  return {
    factory: { open } as unknown as IDBFactory,
    open,
    connections,
    getState: (name = REMOTE_DB_NAME) => databases.get(name),
    blockNextOpen: () => {
      blockNextOpen = true
    },
    failNextOpen: (error: Error) => {
      failNextOpen = error
    }
  }
}

const sampleHost: SavedHost = {
  id: 'host-1',
  displayName: 'Home Box',
  publicSpki: 'spki-1',
  routes: [
    {
      url: 'https://home.example.com',
      kind: 'tunnel',
      source: 'advertised',
      firstSeenAt: 1_000,
      lastSeenAt: 1_000
    }
  ],
  archived: false
}

const sampleCredential = {
  deviceId: 'dev-1',
  credential: 'cred-1',
  publicSpki: 'dev-spki-1',
  privateKey: { type: 'private', extractable: false } as unknown as CryptoKey
} satisfies DeviceCredential

const sampleChat = {
  hostId: 'host-1',
  chatId: 'chat-1',
  json: JSON.stringify({ messages: ['hi'] }),
  bytes: 19,
  accessed: 1_000
}

function walkSourceFiles(dir: string): string[] {
  const results: string[] = []
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name)
    if (entry.isDirectory()) {
      if (entry.name === '__tests__' || entry.name === 'node_modules') continue
      results.push(...walkSourceFiles(full))
    } else if (
      entry.isFile() &&
      (entry.name.endsWith('.ts') || entry.name.endsWith('.tsx')) &&
      !entry.name.endsWith('.test.ts') &&
      !entry.name.endsWith('.test.tsx') &&
      !entry.name.endsWith('.spec.ts')
    ) {
      results.push(full)
    }
  }
  return results
}

describe('remote-db single v3 opener', () => {
  beforeEach(() => {
    __resetRemoteDbForTesting()
    __resetSavedHostsForTesting()
  })

  afterEach(() => {
    __resetRemoteDbForTesting()
    __resetSavedHostsForTesting()
    vi.unstubAllGlobals()
  })

  it('(a) creates a fresh version 3 DB with hosts, keys, and chats stores', async () => {
    const fake = createFakeIndexedDb()
    vi.stubGlobal('indexedDB', fake.factory)

    const db = await openRemoteDb()
    const state = fake.getState()

    expect(fake.open).toHaveBeenCalledWith(REMOTE_DB_NAME, REMOTE_DB_VERSION)
    expect(REMOTE_DB_NAME).toBe('troupe-remote-v1')
    expect(REMOTE_DB_VERSION).toBe(3)
    expect(db.version).toBe(3)
    expect(state?.version).toBe(3)
    expect([...(state?.stores.keys() ?? [])].sort()).toEqual(['chats', 'hosts', 'keys'])
    expect(state?.stores.get('hosts')?.keyPath).toBe('id')
    expect(state?.stores.get('keys')?.keyPath).toBeNull()
    expect(state?.stores.get('chats')?.keyPath).toEqual(['hostId', 'chatId'])
  })

  it('(b) upgrades an existing v2 DB (hosts + keys) to v3, adding chats while keeping saved records', async () => {
    const fake = createFakeIndexedDb({
      version: 2,
      stores: [
        { name: 'hosts', keyPath: 'id', entries: [{ value: sampleHost }] },
        { name: 'keys', keyPath: null, entries: [{ key: 'host-1', value: sampleCredential }] }
      ]
    })
    vi.stubGlobal('indexedDB', fake.factory)

    const db = await openRemoteDb()
    const state = fake.getState()

    expect(db.version).toBe(3)
    expect(state?.version).toBe(3)
    expect(state?.deletedStores).toEqual([])
    expect(state?.createdStores).toEqual([
      { name: 'chats', options: { keyPath: ['hostId', 'chatId'] } }
    ])

    expect(await savedHostsStore().getHost('host-1', 2_000)).toMatchObject({
      id: 'host-1',
      displayName: 'Home Box',
      publicSpki: 'spki-1'
    })
    expect(await loadDeviceCredential('host-1')).toEqual(sampleCredential)

    // The shared connection stays open after device credential reads/writes.
    expect(fake.connections[0].closed).toBe(false)
    const cache = createOfflineChatCache()
    expect(await cache.put('host-1', 'chat-new', { ok: true })).toBe(true)
    expect(await cache.get('host-1', 'chat-new')).toEqual({ ok: true })
  })

  it('(c) upgrades an existing v2 DB (hosts + chats) to v3, adding keys while keeping saved records', async () => {
    const fake = createFakeIndexedDb({
      version: 2,
      stores: [
        { name: 'hosts', keyPath: 'id', entries: [{ value: sampleHost }] },
        { name: 'chats', keyPath: ['hostId', 'chatId'], entries: [{ value: sampleChat }] }
      ]
    })
    vi.stubGlobal('indexedDB', fake.factory)

    const db = await openRemoteDb()
    const state = fake.getState()

    expect(db.version).toBe(3)
    expect(state?.version).toBe(3)
    expect(state?.deletedStores).toEqual([])
    expect(state?.createdStores).toEqual([{ name: 'keys', options: undefined }])

    expect(await savedHostsStore().getHost('host-1', 2_000)).toMatchObject({
      id: 'host-1',
      displayName: 'Home Box'
    })
    expect(state?.stores.get('chats')?.records.get(JSON.stringify(['host-1', 'chat-1']))).toEqual(
      sampleChat
    )

    await saveDeviceCredential('host-1', sampleCredential)
    expect(await loadDeviceCredential('host-1')).toEqual(sampleCredential)
    await clearDeviceCredential('host-1')
    expect(await loadDeviceCredential('host-1')).toBeUndefined()
  })

  it('(d) upgrades an existing v1 DB (hosts only) to v3, creating keys and chats while keeping hosts', async () => {
    const fake = createFakeIndexedDb({
      version: 1,
      stores: [{ name: 'hosts', keyPath: 'id', entries: [{ value: sampleHost }] }]
    })
    vi.stubGlobal('indexedDB', fake.factory)

    const db = await openRemoteDb()
    const state = fake.getState()

    expect(db.version).toBe(3)
    expect(state?.version).toBe(3)
    expect(state?.deletedStores).toEqual([])
    expect(state?.createdStores).toEqual([
      { name: 'keys', options: undefined },
      { name: 'chats', options: { keyPath: ['hostId', 'chatId'] } }
    ])
    expect(await savedHostsStore().getHost('host-1', 2_000)).toMatchObject({
      id: 'host-1',
      displayName: 'Home Box',
      publicSpki: 'spki-1'
    })
  })

  it('memoises the open promise across callers and reopens after versionchange closes the handle', async () => {
    const fake = createFakeIndexedDb()
    vi.stubGlobal('indexedDB', fake.factory)

    const [a, b, c] = await Promise.all([openRemoteDb(), openRemoteDb(), openRemoteCacheDatabase()])
    expect(a).toBe(b)
    expect(b).toBe(c)
    expect(fake.open).toHaveBeenCalledTimes(1)

    fake.connections[0].onversionchange?.(new Event('versionchange'))
    expect(fake.connections[0].closed).toBe(true)

    const reopened = await openRemoteDb()
    expect(reopened).not.toBe(a)
    expect(fake.open).toHaveBeenCalledTimes(2)
  })

  it('rejects on blocked upgrade and clears memoisation so a later attempt succeeds', async () => {
    const fake = createFakeIndexedDb()
    fake.blockNextOpen()
    vi.stubGlobal('indexedDB', fake.factory)

    await expect(openRemoteDb()).rejects.toThrow('Remote IndexedDB upgrade blocked')
    const db = await openRemoteDb()
    expect(db.version).toBe(3)
    expect(fake.open).toHaveBeenCalledTimes(2)
  })

  it('keeps remote-db.ts as the only production module opening troupe-remote-v1', () => {
    const srcRoot = join(process.cwd(), 'src')
    const files = walkSourceFiles(srcRoot)
    const openers: string[] = []
    const dbNameLiterals: string[] = []

    for (const file of files) {
      const content = readFileSync(file, 'utf8')
      const rel = relative(process.cwd(), file).replaceAll('\\', '/')
      if (/\bindexedDB\.open\s*\(/.test(content)) {
        openers.push(rel)
      }
      if (content.includes('troupe-remote-v1')) {
        dbNameLiterals.push(rel)
      }
    }

    expect(openers).toEqual(['src/renderer/lib/remote-db.ts'])
    expect(dbNameLiterals).toEqual(['src/renderer/lib/remote-db.ts'])
  })
})
