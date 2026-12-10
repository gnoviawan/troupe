import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, test } from 'vitest'

// The Rune web page's check for a software WebGPU adapter (issue #2359), taken out of
// apps/rune/crates/web/index.html between its markers and run against fake `navigator.gpu`s.
const html = readFileSync(
  fileURLToPath(new URL('../../apps/rune/crates/web/index.html', import.meta.url)),
  'utf8'
)
const block = (name: string) => {
  const found = html.match(new RegExp(`// BEGIN ${name}\\n([\\s\\S]*?)// END ${name}`))?.[1]
  if (!found) throw new Error(`${name} markers missing from index.html`)
  return found
}
const loaded = new Function(
  `${block('softwareWebGpu')}\n${block('gateWebGpu')}\n${block('startPage')}\nreturn { softwareWebGpu, gateWebGpu, startPage }`
)() as {
  softwareWebGpu: (gpu: unknown, waitMs: number) => Promise<boolean>
  gateWebGpu: (gpu: unknown, waitMs: number, onSoftware: () => void) => Promise<boolean>
  startPage: (page: {
    init: (opts: { module_or_path: unknown }) => Promise<unknown>
    wasm: () => unknown
    gpu: unknown
    global: Record<string, unknown>
  }) => Promise<void>
}
const { softwareWebGpu, gateWebGpu, startPage } = loaded

const gpuAnswering = (adapter: unknown) => ({ requestAdapter: () => Promise.resolve(adapter) })

describe('Rune web software WebGPU check', () => {
  test('a fallback adapter keeps the page on the CPU', async () => {
    expect(await softwareWebGpu(gpuAnswering({ info: { isFallbackAdapter: true } }), 100)).toBe(
      true
    )
    // Older browsers put the flag on the adapter itself.
    expect(await softwareWebGpu(gpuAnswering({ isFallbackAdapter: true }), 100)).toBe(true)
  })

  test('a hardware adapter keeps Rune on its GPU path', async () => {
    expect(
      await softwareWebGpu(
        gpuAnswering({ info: { isFallbackAdapter: false, vendor: 'nvidia' } }),
        100
      )
    ).toBe(false)
    expect(await softwareWebGpu(gpuAnswering({ info: {} }), 100)).toBe(false)
  })

  test('no WebGPU, no adapter, an error or no answer change nothing', async () => {
    expect(await softwareWebGpu(undefined, 100)).toBe(false)
    expect(await softwareWebGpu({}, 100)).toBe(false)
    expect(await softwareWebGpu(gpuAnswering(null), 100)).toBe(false)
    expect(
      await softwareWebGpu({ requestAdapter: () => Promise.reject(new Error('blocked')) }, 100)
    ).toBe(false)
    const started = Date.now()
    expect(await softwareWebGpu({ requestAdapter: () => new Promise(() => {}) }, 50)).toBe(false)
    expect(Date.now() - started).toBeLessThan(1000)
  })
})

/** A `navigator.gpu` whose adapter answers when the test says so; counts requests. */
function slowGpu() {
  let answer: (adapter: unknown) => void = () => {}
  const answered = new Promise((resolve) => {
    answer = resolve
  })
  const gpu = {
    requests: 0,
    requestAdapter(_options?: unknown) {
      gpu.requests += 1
      return answered
    }
  }
  return { gpu, answer }
}

const tick = () => new Promise((resolve) => setTimeout(resolve, 0))

describe('Rune web startup ordering', () => {
  test('the wasm starts before the adapter answers, and the page does not wait for it', async () => {
    const { gpu, answer } = slowGpu()
    const order: string[] = []
    const global: Record<string, unknown> = {}
    const started = startPage({
      init: async ({ module_or_path }) => {
        order.push(`init:${module_or_path}`)
      },
      wasm: () => {
        order.push('fetch')
        return 'wasm'
      },
      gpu,
      global
    })
    // The probe asked once, the wasm was fetched and init ran, all before any answer.
    expect(gpu.requests).toBe(1)
    await started
    expect(order).toEqual(['fetch', 'init:wasm'])
    expect(global.RUNE_CPU_FIRST).toBeUndefined()
    answer({ info: { isFallbackAdapter: true } })
    await tick()
    // A late software answer still pins the CPU for anything that reads it later.
    expect(global.RUNE_CPU_FIRST).toBe('only')
  })

  test('a page that pinned RUNE_CPU_FIRST is not probed or gated', async () => {
    const { gpu } = slowGpu()
    const request = gpu.requestAdapter
    const global: Record<string, unknown> = { RUNE_CPU_FIRST: 'off' }
    await startPage({ init: async () => {}, wasm: () => null, gpu, global })
    expect(gpu.requests).toBe(0)
    expect(gpu.requestAdapter).toBe(request)
    expect(global.RUNE_CPU_FIRST).toBe('off')
  })

  test("Rune's GPU hand-over waits for the probe and gets no software adapter", async () => {
    const { gpu, answer } = slowGpu()
    let software = 0
    const probe = gateWebGpu(gpu, 1000, () => {
      software += 1
    })
    // Rune asks for the GPU after its first CPU frame, before the probe has answered.
    let handOver: unknown = 'pending'
    const ask = (gpu.requestAdapter as (o: unknown) => Promise<unknown>)({
      powerPreference: 'low-power'
    }).then((adapter) => {
      handOver = adapter
    })
    await tick()
    expect(handOver).toBe('pending')
    answer({ info: { isFallbackAdapter: true } })
    expect(await probe).toBe(true)
    await ask
    expect(handOver).toBeNull()
    expect(software).toBe(1)
    // Only the probe reached the browser.
    expect(gpu.requests).toBe(1)
  })

  test('a hardware adapter reaches Rune unchanged, with its options', async () => {
    const hardware = { info: { isFallbackAdapter: false } }
    const seen: unknown[] = []
    const selves: unknown[] = []
    const gpu = {
      requestAdapter(this: unknown, options?: unknown) {
        selves.push(this)
        seen.push(options)
        return Promise.resolve(hardware)
      }
    }
    const onSoftware = () => {
      throw new Error('not software')
    }
    expect(await gateWebGpu(gpu, 1000, onSoftware)).toBe(false)
    expect(await gpu.requestAdapter({ powerPreference: 'low-power' })).toBe(hardware)
    expect(seen).toEqual([undefined, { powerPreference: 'low-power' }])
    // The browser's request always runs on the real `navigator.gpu`.
    expect(selves).toEqual([gpu, gpu])
  })

  test('an adapter that never answers gives Rune no adapter after the cap', async () => {
    const { gpu } = slowGpu()
    expect(await gateWebGpu(gpu, 50, () => {})).toBe(false)
    const started = Date.now()
    // The browser's own request never answers; the gate stops waiting after the cap and
    // answers null, so Rune stays on its CPU canvas instead of waiting forever.
    const ask = (gpu.requestAdapter as () => Promise<unknown>)()
    const result = await Promise.race([
      ask,
      new Promise((r) => setTimeout(() => r('still waiting'), 1000))
    ])
    expect(result).toBeNull()
    expect(gpu.requests).toBe(2)
    expect(Date.now() - started).toBeLessThan(500)
  })

  test('a frozen navigator.gpu still starts the wasm, with the browser request', async () => {
    let answer: (adapter: unknown) => void = () => {}
    const answered = new Promise((resolve) => {
      answer = resolve
    })
    const request = () => answered
    const gpu = Object.freeze({ requestAdapter: request })
    const order: string[] = []
    const global: Record<string, unknown> = {}
    await startPage({
      init: async ({ module_or_path }) => {
        order.push(`init:${module_or_path}`)
      },
      wasm: () => {
        order.push('fetch')
        return 'wasm'
      },
      gpu,
      global
    })
    expect(order).toEqual(['fetch', 'init:wasm'])
    expect(gpu.requestAdapter).toBe(request)
    // The probe still runs and can pin the CPU.
    answer({ info: { isFallbackAdapter: true } })
    await tick()
    expect(global.RUNE_CPU_FIRST).toBe('only')
  })

  test('a read-only requestAdapter still starts the wasm, with the browser request', async () => {
    const { gpu } = slowGpu()
    const request = gpu.requestAdapter
    Object.defineProperty(gpu, 'requestAdapter', {
      value: request,
      writable: false,
      configurable: false
    })
    const order: string[] = []
    await startPage({
      init: async ({ module_or_path }) => {
        order.push(`init:${module_or_path}`)
      },
      wasm: () => {
        order.push('fetch')
        return 'wasm'
      },
      gpu,
      global: {}
    })
    expect(order).toEqual(['fetch', 'init:wasm'])
    expect(gpu.requestAdapter).toBe(request)
  })

  test('the gate cannot be installed in strict mode either, and startup goes on', async () => {
    const gpu = Object.freeze({ requestAdapter: () => new Promise(() => {}) })
    const strictStart = new Function(
      `'use strict';\n${block('softwareWebGpu')}\n${block('gateWebGpu')}\n${block('startPage')}\nreturn startPage`
    )() as typeof startPage
    const order: string[] = []
    await strictStart({
      init: async () => {
        order.push('init')
      },
      wasm: () => {
        order.push('fetch')
        return null
      },
      gpu,
      global: {}
    })
    expect(order).toEqual(['fetch', 'init'])
  })

  test('no WebGPU leaves nothing to gate', async () => {
    expect(await gateWebGpu(undefined, 50, () => {})).toBe(false)
    expect(await gateWebGpu({}, 50, () => {})).toBe(false)
  })
})

/** Minimal in-memory IndexedDB fake supporting `troupe-remote-v1` v3 stores and fault injection. */
function makeFakeIndexedDb(
  options: { failWrite?: Error; quotaOnce?: boolean; existingVersion?: number } = {}
) {
  const stores = new Map<string, Map<string, unknown>>()
  let version = options.existingVersion ?? 0
  let quotaRemaining = options.quotaOnce ? 1 : 0
  let failWrite: Error | undefined = options.failWrite
  const writes: Array<{ store: string; op: string; key?: unknown }> = []

  const keyStr = (k: unknown) => JSON.stringify(k)
  const recordKey = (storeName: string, value: unknown, explicitKey?: unknown) => {
    if (explicitKey !== undefined) return keyStr(explicitKey)
    if (storeName === 'chats' && value && typeof value === 'object') {
      const row = value as { hostId: string; chatId: string }
      return keyStr([row.hostId, row.chatId])
    }
    if (storeName === 'hosts' && value && typeof value === 'object') {
      return keyStr((value as { id: string }).id)
    }
    return keyStr(value)
  }

  const fakeIdb = {
    stores,
    writes,
    setFailWrite(err: Error | undefined) {
      failWrite = err
    },
    open(_name: string, requestedVersion?: number) {
      const req: Record<string, unknown> = {}
      const db = {
        objectStoreNames: {
          contains: (name: string) => stores.has(name)
        },
        createObjectStore: (name: string) => {
          if (!stores.has(name)) stores.set(name, new Map())
        },
        close: () => {},
        transaction: (storeName: string, mode: string) => {
          const map = stores.get(storeName) ?? new Map<string, unknown>()
          stores.set(storeName, map)
          const staged = new Map(map)
          const tx: Record<string, unknown> = {}
          let aborted = false
          const scheduleCommit = () => {
            queueMicrotask(() => {
              if (aborted) return
              if (mode === 'readwrite' && failWrite) {
                tx.error = failWrite
                ;(tx.onabort as (() => void) | undefined)?.()
                return
              }
              if (mode === 'readwrite' && quotaRemaining > 0 && storeName === 'chats') {
                quotaRemaining -= 1
                const err = new Error('Quota exceeded')
                err.name = 'QuotaExceededError'
                tx.error = err
                ;(tx.onabort as (() => void) | undefined)?.()
                return
              }
              if (mode === 'readwrite') {
                stores.set(storeName, staged)
              }
              ;(tx.oncomplete as (() => void) | undefined)?.()
            })
          }
          let pendingReqs = 0
          let commitScheduled = false
          const maybeScheduleCommit = () => {
            if (pendingReqs === 0 && !commitScheduled) {
              commitScheduled = true
              scheduleCommit()
            }
          }
          const makeReq = <T>(compute: () => T) => {
            pendingReqs += 1
            const r: Record<string, unknown> = {}
            queueMicrotask(() => {
              try {
                r.result = compute()
                ;(r.onsuccess as (() => void) | undefined)?.()
              } catch (error) {
                aborted = true
                r.error = error
                tx.error = error
                ;(r.onerror as (() => void) | undefined)?.()
                ;(tx.onerror as (() => void) | undefined)?.()
              } finally {
                pendingReqs -= 1
                maybeScheduleCommit()
              }
            })
            return r
          }
          tx.objectStore = () => ({
            getAll: () => makeReq(() => [...staged.values()]),
            get: (k: unknown) => makeReq(() => staged.get(keyStr(k))),
            put: (value: unknown, explicitKey?: unknown) => {
              writes.push({ store: storeName, op: 'put', key: explicitKey })
              return makeReq(() => {
                staged.set(recordKey(storeName, value, explicitKey), value)
                return undefined
              })
            },
            delete: (k: unknown) => {
              writes.push({ store: storeName, op: 'delete', key: k })
              return makeReq(() => {
                staged.delete(keyStr(k))
                return undefined
              })
            },
            openCursor: () => {
              const entries = [...staged.entries()]
              let idx = 0
              const r: Record<string, unknown> = {}
              pendingReqs += 1
              const step = () => {
                queueMicrotask(() => {
                  if (idx >= entries.length) {
                    r.result = null
                    ;(r.onsuccess as (() => void) | undefined)?.()
                    pendingReqs -= 1
                    maybeScheduleCommit()
                    return
                  }
                  const [rawKey, value] = entries[idx]!
                  idx += 1
                  r.result = {
                    key: JSON.parse(rawKey),
                    value,
                    continue: step
                  }
                  ;(r.onsuccess as (() => void) | undefined)?.()
                })
              }
              step()
              return r
            }
          })
          return tx
        }
      }
      queueMicrotask(() => {
        if (requestedVersion && requestedVersion < version) {
          const err = new Error(
            `The requested version (${requestedVersion}) is less than the existing version (${version}).`
          )
          err.name = 'VersionError'
          req.error = err
          ;(req.onerror as (() => void) | undefined)?.()
          return
        }
        req.result = db
        if (requestedVersion && requestedVersion > version) {
          version = requestedVersion
          ;(req.onupgradeneeded as (() => void) | undefined)?.()
        }
        ;(req.onsuccess as (() => void) | undefined)?.()
      })
      return req
    }
  }
  return fakeIdb
}

describe('Rune web IndexedDB saved hosts, offline chat cache, and device clearAsync bridges', () => {
  const bridges = new Function(
    `${block('savedHostsBridge')}\n${block('deviceBridge')}\n${block('offlineChatsBridge')}\nreturn { installSavedHostsBridge, installDeviceBridge, installOfflineChatsBridge }`
  )() as {
    installSavedHostsBridge: (options?: {
      indexedDB?: unknown
      localStorage?: { getItem: (k: string) => string | null; removeItem: (k: string) => void }
    }) => Promise<{
      snapshotJson: () => string
      put: (hostJson: string) => boolean
      deleteAsync: (hostId: string) => Promise<boolean>
      flush: () => Promise<void>
      isMemoryOnly: () => boolean
    }>
    installDeviceBridge: () => Promise<void>
    installOfflineChatsBridge: (options?: { budget?: number; indexedDB?: unknown }) => Promise<{
      budget: number
      snapshotJson: () => string
      put: (hostId: string, chatId: string, payloadJson: string) => boolean
      updateSummary: (
        hostId: string,
        chatId: string,
        title: string,
        updatedAt: number | null
      ) => boolean
      touch: (hostId: string, chatId: string) => boolean
      deleteHost: (hostId: string) => Promise<void>
      flush: () => Promise<void>
      isMemoryOnly: () => boolean
    }>
  }

  test('offlineChatsBridge uses shared troupe-remote-v1 v3 chats store with 50 MiB default budget and single-row LRU writes', async () => {
    const idb = makeFakeIndexedDb()
    const defaultBridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })
    expect(defaultBridge.budget).toBe(50 * 1024 * 1024)
    expect([...idb.stores.keys()].sort()).toEqual(['chats', 'hosts', 'keys'])

    const payloadA = JSON.stringify({
      metadata: { title: 'A' },
      messages: [{ role: 'user', blocks: [{ type: 'text', text: 'a'.repeat(40) }] }]
    })
    const payloadB = JSON.stringify({
      metadata: { title: 'B' },
      messages: [{ role: 'user', blocks: [{ type: 'text', text: 'b'.repeat(40) }] }]
    })
    const payloadC = JSON.stringify({
      metadata: { title: 'C' },
      messages: [{ role: 'user', blocks: [{ type: 'text', text: 'c'.repeat(40) }] }]
    })
    const rowBytes = new TextEncoder().encode(payloadA).byteLength

    const small = await bridges.installOfflineChatsBridge({
      indexedDB: idb,
      budget: rowBytes * 2 + 10
    })
    expect(small.put('host-alpha', 'chat-1', payloadA)).toBe(true)
    expect(small.put('host-beta', 'chat-2', payloadB)).toBe(true)
    await small.flush()
    expect(idb.stores.get('chats')?.size).toBe(2)

    // Touch chat-1 so chat-2 becomes the LRU victim when chat-3 exceeds the budget.
    expect(small.touch('host-alpha', 'chat-1')).toBe(true)
    expect(small.put('host-gamma', 'chat-3', payloadC)).toBe(true)
    await small.flush()

    const remainingIds = [...(idb.stores.get('chats')?.values() ?? [])].map(
      (r) => `${(r as { hostId: string }).hostId}:${(r as { chatId: string }).chatId}`
    )
    expect(remainingIds.sort()).toEqual(['host-alpha:chat-1', 'host-gamma:chat-3'])

    // deleteHost removes only the target host's rows and leaves other hosts intact.
    await small.deleteHost('host-alpha')
    const afterDelete = [...(idb.stores.get('chats')?.values() ?? [])].map(
      (r) => `${(r as { hostId: string }).hostId}:${(r as { chatId: string }).chatId}`
    )
    expect(afterDelete).toEqual(['host-gamma:chat-3'])

    // Durable delete failures propagate so host removal keeps the saved-host row for retry.
    idb.setFailWrite(new Error('disk locked'))
    await expect(small.deleteHost('host-gamma')).rejects.toThrow('disk locked')
    expect(idb.stores.get('chats')?.size).toBe(1)
  })

  test('offlineChatsBridge recovers from QuotaExceededError without touching hosts or keys', async () => {
    const idb = makeFakeIndexedDb({ quotaOnce: true })
    const bridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })
    idb.stores.get('hosts')?.set('"host-1"', { id: 'host-1' })
    idb.stores.get('keys')?.set('"host-1"', { publicSpki: 'spki-1' })
    const payload = JSON.stringify({ metadata: { title: 'Recovered' }, messages: [] })
    expect(bridge.put('host-1', 'chat-1', payload)).toBe(true)
    await bridge.flush()

    expect(bridge.isMemoryOnly()).toBe(false)
    expect(idb.stores.get('chats')?.size).toBe(1)
    expect(idb.stores.get('hosts')?.has('"host-1"')).toBe(true)
    expect(idb.stores.get('keys')?.has('"host-1"')).toBe(true)
  })

  test('deviceBridge clearAsync waits for IndexedDB commit and propagates failures without dropping in-memory keys', async () => {
    const idb = makeFakeIndexedDb()
    const prevIdb = globalThis.indexedDB
    const prevDevice = (globalThis as Record<string, unknown>).TROUPE_DEVICE
    try {
      ;(globalThis as Record<string, unknown>).indexedDB = idb
      await bridges.installDeviceBridge()
      const dev = (globalThis as Record<string, unknown>).TROUPE_DEVICE as {
        snapshotJson: () => string
        takeKeyJson: () => string | null
        save: (hostId: string, metadataJson: string) => boolean
        clearAsync: (hostId: string) => Promise<boolean>
      }
      const keyA = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      const keyB = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      expect(dev.save('host-alpha', JSON.stringify({ ...keyA, credential: 'cred-a' }))).toBe(true)
      expect(dev.save('host-beta', JSON.stringify({ ...keyB, credential: 'cred-b' }))).toBe(true)
      await tick()

      // Failing IDB delete rejects and preserves in-memory record so user can retry.
      idb.setFailWrite(new Error('idb locked'))
      await expect(dev.clearAsync('host-alpha')).rejects.toThrow('idb locked')
      const afterFail = JSON.parse(dev.snapshotJson()) as { records: Record<string, unknown> }
      expect(afterFail.records['host-alpha']).toBeDefined()
      expect(afterFail.records['host-beta']).toBeDefined()

      // Succeeding IDB delete commits durably and clears only host-alpha.
      idb.setFailWrite(undefined)
      await expect(dev.clearAsync('host-alpha')).resolves.toBe(true)
      const afterOk = JSON.parse(dev.snapshotJson()) as { records: Record<string, unknown> }
      expect(afterOk.records['host-alpha']).toBeUndefined()
      expect(afterOk.records['host-beta']).toBeDefined()
      expect(idb.stores.get('keys')?.has('"host-alpha"')).toBe(false)
      expect(idb.stores.get('keys')?.has('"host-beta"')).toBe(true)
    } finally {
      ;(globalThis as Record<string, unknown>).indexedDB = prevIdb
      ;(globalThis as Record<string, unknown>).TROUPE_DEVICE = prevDevice
    }
  })

  // React at `/` upgrades the shared database to its version first. A bridge that asks for
  // an older version gets a VersionError, Rune loses its device key, shows the
  // secure-connection notice on loopback and falls back to the legacy token, which the host
  // never lets manage paired devices (#2699).
  const classicDbVersion = Number(
    readFileSync(
      fileURLToPath(new URL('../../src/renderer/lib/remote-db.ts', import.meta.url)),
      'utf8'
    ).match(/export const REMOTE_DB_VERSION = (\d+)/)?.[1]
  )
  const withDeviceBridge = async (
    idb: ReturnType<typeof makeFakeIndexedDb>,
    run: (dev: { snapshotJson: () => string } | undefined) => void
  ) => {
    const prevIdb = globalThis.indexedDB
    const prevDevice = (globalThis as Record<string, unknown>).TROUPE_DEVICE
    try {
      ;(globalThis as Record<string, unknown>).indexedDB = idb
      ;(globalThis as Record<string, unknown>).TROUPE_DEVICE = undefined
      await bridges.installDeviceBridge().catch(() => {})
      run((globalThis as Record<string, unknown>).TROUPE_DEVICE as { snapshotJson: () => string })
    } finally {
      ;(globalThis as Record<string, unknown>).indexedDB = prevIdb
      ;(globalThis as Record<string, unknown>).TROUPE_DEVICE = prevDevice
    }
  }

  test('deviceBridge installs on a page the classic client already opened, so loopback pairing is offered', async () => {
    expect(classicDbVersion).toBeGreaterThan(0)
    await withDeviceBridge(makeFakeIndexedDb({ existingVersion: classicDbVersion }), (dev) => {
      expect(dev).toBeDefined()
    })
  })

  test("deviceBridge keeps the saved device credential after the classic client's upgrade, so paired devices stay manageable", async () => {
    const idb = makeFakeIndexedDb({ existingVersion: classicDbVersion })
    idb.stores.set('hosts', new Map())
    idb.stores.set('chats', new Map())
    idb.stores.set(
      'keys',
      new Map([
        [
          '"host-alpha"',
          { privateKey: {}, publicSpki: 'spki-a', credential: 'cred-a', deviceId: 'dev-a' }
        ]
      ])
    )
    await withDeviceBridge(idb, (dev) => {
      const records = JSON.parse(dev?.snapshotJson() ?? '{"records":{}}').records
      expect(records['host-alpha']).toEqual({
        publicSpki: 'spki-a',
        credential: 'cred-a',
        deviceId: 'dev-a'
      })
    })
  })

  test('savedHostsBridge shares troupe-remote-v1 hosts store with React shape, migrates localStorage once without overwrite, and deletes durably', async () => {
    const idb = makeFakeIndexedDb()
    const prevIdb = globalThis.indexedDB
    const prevHosts = (globalThis as Record<string, unknown>).TROUPE_HOSTS
    const NOW = 1_700_000_000_000
    const fakeLocal = new Map<string, string>()
    const localStorageStub = {
      getItem: (k: string) => fakeLocal.get(k) ?? null,
      removeItem: (k: string) => {
        fakeLocal.delete(k)
      }
    }
    try {
      ;(globalThis as Record<string, unknown>).indexedDB = idb

      // Seed the shared IndexedDB `hosts` store with a React-written SavedHost record.
      const reactAlpha = {
        id: 'host-alpha',
        displayName: 'React Studio',
        publicSpki: 'spki-alpha',
        routes: [
          {
            url: 'https://alpha.example.com',
            kind: 'tunnel',
            source: 'advertised',
            firstSeenAt: NOW,
            lastSeenAt: NOW
          }
        ],
        archived: false
      }
      idb.stores.set('hosts', new Map([[JSON.stringify('host-alpha'), reactAlpha]]))

      // Legacy Rune localStorage holds a stale host-alpha (must NOT overwrite React's)
      // plus host-beta (must migrate into IDB with React's exact SavedHost shape).
      fakeLocal.set(
        'troupe.remoteHosts.v1',
        JSON.stringify({
          hosts: {
            'host-alpha': {
              id: 'host-alpha',
              displayName: 'Stale Legacy Name',
              publicSpki: 'spki-alpha-stale',
              routes: [
                {
                  url: 'https://stale.example.com',
                  kind: 'tunnel',
                  source: 'advertised',
                  firstSeenAt: NOW - 10_000,
                  lastSeenAt: NOW - 5_000
                }
              ],
              archived: false
            },
            'host-beta': {
              id: 'host-beta',
              displayName: 'Migrated Box',
              customDisplayName: true,
              publicSpki: 'spki-beta',
              routes: [
                {
                  url: 'https://beta.example.com/',
                  kind: 'tunnel',
                  source: 'advertised',
                  firstSeenAt: NOW - 2_000,
                  lastSeenAt: NOW - 1_000
                }
              ],
              archived: false,
              credentials: { credentialRef: 'cred-ref-beta' },
              networkHints: [
                { epoch: 2, routeUrl: 'https://beta.example.com', lastSuccessAt: NOW - 500 }
              ]
            }
          }
        })
      )

      const hostsBridge = await bridges.installSavedHostsBridge({
        indexedDB: idb,
        localStorage: localStorageStub
      })

      // Legacy localStorage key is deleted once migration commits.
      expect(fakeLocal.has('troupe.remoteHosts.v1')).toBe(false)

      // Rune sees both React's authoritative host-alpha and migrated host-beta.
      const expectedBeta = {
        id: 'host-beta',
        displayName: 'Migrated Box',
        customDisplayName: true,
        publicSpki: 'spki-beta',
        routes: [
          {
            url: 'https://beta.example.com',
            kind: 'tunnel',
            source: 'advertised',
            firstSeenAt: NOW - 2_000,
            lastSeenAt: NOW - 1_000
          }
        ],
        archived: false,
        credentials: { credentialRef: 'cred-ref-beta' },
        networkHints: [{ epoch: 2, routeUrl: 'https://beta.example.com', lastSuccessAt: NOW - 500 }]
      }
      const snap = JSON.parse(hostsBridge.snapshotJson()) as {
        hosts: Record<string, Record<string, unknown>>
      }
      expect(snap.hosts['host-alpha']).toEqual(reactAlpha)
      expect(snap.hosts['host-beta']).toEqual(expectedBeta)

      // IDB `hosts` store holds per-host records keyed by `id` in React's exact SavedHost shape.
      expect([...(idb.stores.get('hosts')?.keys() ?? [])].sort()).toEqual([
        '"host-alpha"',
        '"host-beta"'
      ])
      expect(idb.stores.get('hosts')?.get('"host-alpha"')).toEqual(reactAlpha)
      expect(idb.stores.get('hosts')?.get('"host-beta"')).toEqual(expectedBeta)

      // Rune puts host-gamma in React's shape (omitting customDisplayName when false).
      const expectedGamma = {
        id: 'host-gamma',
        displayName: 'Rune Added',
        publicSpki: 'spki-gamma',
        routes: [
          {
            url: 'https://gamma.example.com',
            kind: 'tailnet',
            source: 'advertised',
            firstSeenAt: NOW,
            lastSeenAt: NOW
          }
        ],
        archived: false
      }
      expect(hostsBridge.put(JSON.stringify({ ...expectedGamma, customDisplayName: false }))).toBe(
        true
      )
      await hostsBridge.flush()
      expect(idb.stores.get('hosts')?.get('"host-gamma"')).toEqual(expectedGamma)

      // Failing IDB delete rejects and keeps host-alpha intact for retry.
      idb.setFailWrite(new Error('hosts store locked'))
      await expect(hostsBridge.deleteAsync('host-alpha')).rejects.toThrow('hosts store locked')
      const afterFail = JSON.parse(hostsBridge.snapshotJson()) as {
        hosts: Record<string, unknown>
      }
      expect(afterFail.hosts['host-alpha']).toBeDefined()
      expect(idb.stores.get('hosts')?.has('"host-alpha"')).toBe(true)

      // Succeeding IDB delete removes host-alpha from IDB `hosts` and memory, leaving beta & gamma.
      idb.setFailWrite(undefined)
      await expect(hostsBridge.deleteAsync('host-alpha')).resolves.toBe(true)
      expect([...(idb.stores.get('hosts')?.keys() ?? [])].sort()).toEqual([
        '"host-beta"',
        '"host-gamma"'
      ])
    } finally {
      ;(globalThis as Record<string, unknown>).indexedDB = prevIdb
      ;(globalThis as Record<string, unknown>).TROUPE_HOSTS = prevHosts
    }
  })

  test('savedHostsBridge preserves legacy localStorage key when migration write fails', async () => {
    const idb = makeFakeIndexedDb({ failWrite: new Error('disk full') })
    const fakeLocal = new Map<string, string>([
      [
        'troupe.remoteHosts.v1',
        JSON.stringify({
          hosts: {
            'host-legacy': {
              id: 'host-legacy',
              displayName: 'Legacy Host',
              publicSpki: 'spki-legacy',
              routes: [
                {
                  url: 'https://legacy.example.com',
                  kind: 'tunnel',
                  source: 'advertised',
                  firstSeenAt: 1000,
                  lastSeenAt: 2000
                }
              ],
              archived: false
            }
          }
        })
      ]
    ])
    const prevHosts = (globalThis as Record<string, unknown>).TROUPE_HOSTS
    try {
      await bridges.installSavedHostsBridge({
        indexedDB: idb,
        localStorage: {
          getItem: (k: string) => fakeLocal.get(k) ?? null,
          removeItem: (k: string) => {
            fakeLocal.delete(k)
          }
        }
      })
      expect(fakeLocal.has('troupe.remoteHosts.v1')).toBe(true)
    } finally {
      ;(globalThis as Record<string, unknown>).TROUPE_HOSTS = prevHosts
    }
  })

  test('offlineChatsBridge updateSummary preserves full-fidelity SessionPayload fields and skips uncached chats', async () => {
    const idb = makeFakeIndexedDb()
    const bridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })

    const fullPayload = {
      version: 2,
      metadata: {
        id: 'chat-rich',
        projectId: 'proj-1',
        title: 'Original Title',
        lastActivityAt: 1_700_000_000_000
      },
      messages: [
        {
          id: 'm1',
          role: 'assistant',
          content: 'Running checks',
          thoughts: [{ id: 'th-1', text: 'Inspecting workspace' }],
          toolCalls: [
            {
              id: 'tc-1',
              name: 'run_command',
              status: 'completed',
              input: { cmd: 'git status' },
              output: 'clean'
            }
          ]
        }
      ]
    }
    expect(bridge.put('host-alpha', 'chat-rich', JSON.stringify(fullPayload))).toBe(true)
    await bridge.flush()

    // Updating summary metadata patches title + lastActivityAt in place without losing non-text blocks.
    expect(
      bridge.updateSummary('host-alpha', 'chat-rich', 'Renamed Title', 1_700_000_050_000)
    ).toBe(true)
    // Uncached chats are skipped so synthetic summary-only rows are never created in IDB `chats`.
    expect(
      bridge.updateSummary('host-alpha', 'chat-unopened', 'Unopened Summary', 1_700_000_060_000)
    ).toBe(false)
    await bridge.flush()

    expect(idb.stores.get('chats')?.size).toBe(1)
    const storedRow = idb.stores.get('chats')?.get(JSON.stringify(['host-alpha', 'chat-rich'])) as {
      json: string
    }
    const storedPayload = JSON.parse(storedRow.json) as typeof fullPayload
    expect(storedPayload).toEqual({
      ...fullPayload,
      metadata: {
        ...fullPayload.metadata,
        title: 'Renamed Title',
        lastActivityAt: 1_700_000_050_000
      }
    })
  })

  test('offlineChatsBridge put rejects paginated history slices and preserves cached full transcripts', async () => {
    const idb = makeFakeIndexedDb()
    const bridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })

    const fullPayload = {
      version: 2,
      metadata: {
        id: 'chat-paged',
        title: 'Long Session',
        messageCount: 4,
        lastSeq: 4,
        lastActivityAt: 1_700_000_004_000
      },
      messages: [
        { id: 'm1', seq: 1, role: 'user', content: 'Turn 1 question' },
        { id: 'm2', seq: 2, role: 'assistant', content: 'Turn 1 answer' },
        { id: 'm3', seq: 3, role: 'user', content: 'Turn 2 question' },
        { id: 'm4', seq: 4, role: 'assistant', content: 'Turn 2 answer' }
      ]
    }
    expect(bridge.put('host-alpha', 'chat-paged', JSON.stringify(fullPayload))).toBe(true)
    await bridge.flush()

    // Page 2 from get_session_payload_before carries only the older slice and `exhausted: false`.
    const page2Payload = {
      version: 2,
      metadata: {
        id: 'chat-paged',
        title: 'Long Session',
        messageCount: 2,
        lastSeq: 2,
        lastActivityAt: 1_700_000_002_000
      },
      messages: [
        { id: 'm1', seq: 1, role: 'user', content: 'Turn 1 question' },
        { id: 'm2', seq: 2, role: 'assistant', content: 'Turn 1 answer' }
      ],
      exhausted: false
    }
    expect(bridge.put('host-alpha', 'chat-paged', JSON.stringify(page2Payload))).toBe(false)
    expect(bridge.put('host-alpha', 'chat-unseen', JSON.stringify(page2Payload))).toBe(false)
    await bridge.flush()

    expect(idb.stores.get('chats')?.size).toBe(1)
    const storedRow = idb.stores
      .get('chats')
      ?.get(JSON.stringify(['host-alpha', 'chat-paged'])) as {
      json: string
    }
    expect(JSON.parse(storedRow.json)).toEqual(fullPayload)
    const snapshot = JSON.parse(bridge.snapshotJson()) as Array<{
      hostId: string
      chatId: string
      json: string
    }>
    expect(snapshot).toHaveLength(1)
    expect(JSON.parse(snapshot[0].json)).toEqual(fullPayload)
  })
})
