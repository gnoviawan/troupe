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

describe('Rune web wasm download', () => {
  test('the page preloads the wasm under the URL and mode the boot fetch uses', () => {
    const head = html.slice(0, html.indexOf('<script type="module">'))
    const preload = head.match(/<link rel="preload" href="([^"]+)" as="fetch" crossorigin>/)?.[1]
    const boot = html.match(/wasm: \(\) => fetch\(new URL\('([^']+)', import\.meta\.url\)\)/)?.[1]
    expect(preload).toBe('./app_bg.wasm')
    expect(boot).toBe('./app_bg.wasm')
    // A plain fetch() is cors with same-origin credentials, which is what a `crossorigin`
    // preload asks for, so the browser hands the boot fetch the preloaded response.
    const page = 'https://host.example/rune/?host=h1&chat=c1'
    expect(new URL(preload ?? '', page).href).toBe('https://host.example/rune/app_bg.wasm')
    expect(new URL(boot ?? '', page).href).toBe('https://host.example/rune/app_bg.wasm')
  })
})

describe('Rune web boot failure fallback', () => {
  const { bootFallback, RUNE_BOOT_FALLBACK_URL } = new Function(
    `${block('bootFallback')}\nreturn { bootFallback, RUNE_BOOT_FALLBACK_URL }`
  )() as {
    bootFallback: (options: {
      start: () => Promise<unknown>
      navigate: (url: string) => void
      timeoutMs?: number
      setTimer?: (callback: () => void, ms: number) => unknown
      clearTimer?: (timer: unknown) => void
      raf?: (callback: () => void) => void
      isHidden?: () => boolean
    }) => void
    RUNE_BOOT_FALLBACK_URL: string
  }
  const FALLBACK_URL = '/?ui=react&fallback=1'
  const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

  test('the fallback is the session-only React choice', () => {
    expect(RUNE_BOOT_FALLBACK_URL).toBe(FALLBACK_URL)
  })

  test('a wasm that throws sends the browser to the classic client', async () => {
    const visited: string[] = []
    bootFallback({
      start: () => Promise.reject(new Error('wasm init failed')),
      navigate: (url) => visited.push(url)
    })
    await settle()
    expect(visited).toEqual([FALLBACK_URL])
  })

  test('a slow wasm download does not start the first-frame watchdog', async () => {
    const visited: string[] = []
    const timers: Array<{ callback: () => void; ms: number }> = []
    let finishDownload: () => void = () => {}
    bootFallback({
      start: () =>
        new Promise<void>((resolve) => {
          finishDownload = resolve
        }),
      navigate: (url) => visited.push(url),
      setTimer: (callback, ms) => {
        timers.push({ callback, ms })
        return timers.length
      },
      clearTimer: () => {},
      raf: () => {},
      isHidden: () => false
    })
    await settle()
    expect(timers).toEqual([])
    finishDownload()
    await settle()
    expect(timers.map((timer) => timer.ms)).toEqual([15000])
    expect(visited).toEqual([])
  })

  test('no first frame within 15 s sends the browser to the classic client', async () => {
    const visited: string[] = []
    const timers: Array<{ callback: () => void; ms: number }> = []
    bootFallback({
      start: () => Promise.resolve(),
      navigate: (url) => visited.push(url),
      setTimer: (callback, ms) => {
        timers.push({ callback, ms })
        return timers.length
      },
      clearTimer: () => {},
      raf: () => {}, // never paints
      isHidden: () => false
    })
    await settle()
    expect(timers).toHaveLength(1)
    expect(timers[0]!.ms).toBe(15000)
    expect(visited).toEqual([])
    timers[0]!.callback()
    expect(visited).toEqual([FALLBACK_URL])
  })

  test('a frame after start clears the watchdog', async () => {
    const visited: string[] = []
    const frames: Array<() => void> = []
    let cleared = 0
    bootFallback({
      start: () => Promise.resolve(),
      navigate: (url) => visited.push(url),
      setTimer: () => 1,
      clearTimer: () => {
        cleared += 1
      },
      raf: (callback) => frames.push(callback),
      isHidden: () => false
    })
    await settle()
    expect(frames).toHaveLength(1)
    frames.shift()!() // the first frame schedules the second
    expect(frames).toHaveLength(1)
    frames.shift()!()
    expect(cleared).toBe(1)
    expect(visited).toEqual([])
  })

  test('a hidden tab re-arms the watchdog instead of falling back', async () => {
    const visited: string[] = []
    const timers: Array<() => void> = []
    let hidden = true
    bootFallback({
      start: () => Promise.resolve(),
      navigate: (url) => visited.push(url),
      setTimer: (callback) => {
        timers.push(callback)
        return timers.length
      },
      clearTimer: () => {},
      raf: () => {},
      isHidden: () => hidden
    })
    await settle()
    timers.shift()!() // hidden: re-arm
    expect(visited).toEqual([])
    expect(timers).toHaveLength(1)
    hidden = false
    timers.shift()!() // visible with no frame: fall back
    expect(visited).toEqual([FALLBACK_URL])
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
    get version() {
      return version
    },
    setFailWrite(err: Error | undefined) {
      failWrite = err
    },
    open(_name: string, requestedVersion?: number) {
      const req: Record<string, unknown> = {}
      const db = {
        version: 0,
        objectStoreNames: {
          contains: (name: string) => stores.has(name)
        },
        createObjectStore: (name: string) => {
          if (!stores.has(name)) stores.set(name, new Map())
        },
        close: () => {},
        transaction: (storeName: string, mode: string) => {
          const map = stores.get(storeName)
          // Real IndexedDB throws NotFoundError synchronously for a store the
          // database does not have; auto-creating one here would hide missing
          // stores that a skipped upgrade left behind.
          if (!map) {
            const err = new Error(
              `Failed to execute 'transaction' on 'IDBDatabase': One of the specified object stores was not found.`
            )
            err.name = 'NotFoundError'
            throw err
          }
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
        // Real IndexedDB: `open(name)` with no version is treated as the current
        // version (1 for a brand-new database), so it never throws VersionError
        // and still runs onupgradeneeded on first creation.
        const effectiveVersion = requestedVersion ?? Math.max(version, 1)
        if (effectiveVersion < version) {
          const err = new Error(
            `The requested version (${effectiveVersion}) is less than the existing version (${version}).`
          )
          err.name = 'VersionError'
          req.error = err
          ;(req.onerror as (() => void) | undefined)?.()
          return
        }
        req.result = db
        db.version = effectiveVersion
        if (effectiveVersion > version) {
          version = effectiveVersion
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
      putAsync: (hostJson: string) => Promise<boolean>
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
      getJson: (hostId: string, chatId: string) => string | null
      remove: (hostId: string, chatId: string) => boolean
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
        saveAsync: (hostId: string, metadataJson: string) => Promise<boolean> | null
        clearAsync: (hostId: string) => Promise<boolean>
      }
      const keyA = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      const keyB = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      await expect(
        dev.saveAsync('host-alpha', JSON.stringify({ ...keyA, credential: 'cred-a' }))
      ).resolves.toBe(true)
      await expect(
        dev.saveAsync('host-beta', JSON.stringify({ ...keyB, credential: 'cred-b' }))
      ).resolves.toBe(true)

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

  test('deviceBridge saveAsync reports a saved device key only after IndexedDB commits', async () => {
    const idb = makeFakeIndexedDb()
    const prevIdb = globalThis.indexedDB
    const prevDevice = (globalThis as Record<string, unknown>).TROUPE_DEVICE
    try {
      ;(globalThis as Record<string, unknown>).indexedDB = idb
      await bridges.installDeviceBridge()
      const dev = (globalThis as Record<string, unknown>).TROUPE_DEVICE as {
        snapshotJson: () => string
        takeKeyJson: () => string | null
        saveAsync: (hostId: string, metadataJson: string) => Promise<boolean> | null
      }
      expect(dev.saveAsync('host-alpha', 'not json')).toBeNull()
      expect(dev.saveAsync('host-alpha', JSON.stringify({ publicSpki: 'unknown-key' }))).toBeNull()

      const key = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      idb.setFailWrite(new Error('idb locked'))
      await expect(
        dev.saveAsync('host-alpha', JSON.stringify({ ...key, credential: 'cred-a' }))
      ).rejects.toThrow('idb locked')
      expect(idb.stores.get('keys')?.has('"host-alpha"')).toBe(false)
      const afterFail = JSON.parse(dev.snapshotJson()) as { records: Record<string, unknown> }
      expect(afterFail.records['host-alpha']).toBeUndefined()

      idb.setFailWrite(undefined)
      const pending = dev.saveAsync('host-alpha', JSON.stringify({ ...key, credential: 'cred-a' }))
      expect(idb.stores.get('keys')?.has('"host-alpha"')).toBe(false)
      await expect(pending).resolves.toBe(true)
      expect(idb.stores.get('keys')?.has('"host-alpha"')).toBe(true)
      const afterOk = JSON.parse(dev.snapshotJson()) as {
        records: Record<string, { credential?: string }>
      }
      expect(afterOk.records['host-alpha']?.credential).toBe('cred-a')
    } finally {
      ;(globalThis as Record<string, unknown>).indexedDB = prevIdb
      ;(globalThis as Record<string, unknown>).TROUPE_DEVICE = prevDevice
    }
  })

  test('deviceBridge clear during an in-flight save keeps the cleared record and key gone', async () => {
    const idb = makeFakeIndexedDb()
    const prevIdb = globalThis.indexedDB
    const prevDevice = (globalThis as Record<string, unknown>).TROUPE_DEVICE
    try {
      ;(globalThis as Record<string, unknown>).indexedDB = idb
      await bridges.installDeviceBridge()
      const dev = (globalThis as Record<string, unknown>).TROUPE_DEVICE as {
        snapshotJson: () => string
        takeKeyJson: () => string | null
        saveAsync: (hostId: string, metadataJson: string) => Promise<boolean> | null
        clear: (hostId: string) => void
        clearAsync: (hostId: string) => Promise<boolean>
        sign: (publicSpki: string, transcript: string) => Promise<string | null>
      }
      const records = () =>
        (JSON.parse(dev.snapshotJson()) as { records: Record<string, unknown> }).records

      const keyA = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      await dev.saveAsync('host-alpha', JSON.stringify({ ...keyA, credential: 'cred-a' }))
      const inFlight = dev.saveAsync(
        'host-alpha',
        JSON.stringify({ ...keyA, credential: 'cred-a2' })
      )
      dev.clear('host-alpha')
      await expect(inFlight).resolves.toBe(true)
      expect(records()['host-alpha']).toBeUndefined()
      await expect(dev.sign(keyA.publicSpki, 'transcript')).resolves.toBeNull()

      const keyB = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      await dev.saveAsync('host-beta', JSON.stringify({ ...keyB, credential: 'cred-b' }))
      const inFlightB = dev.saveAsync(
        'host-beta',
        JSON.stringify({ ...keyB, credential: 'cred-b2' })
      )
      const cleared = dev.clearAsync('host-beta')
      await inFlightB
      await cleared
      expect(records()['host-beta']).toBeUndefined()
      await expect(dev.sign(keyB.publicSpki, 'transcript')).resolves.toBeNull()

      // A save after the clear is remembered again.
      const keyC = JSON.parse(dev.takeKeyJson()!) as { publicSpki: string }
      await dev.saveAsync('host-alpha', JSON.stringify({ ...keyC, credential: 'cred-c' }))
      expect(records()['host-alpha']).toBeDefined()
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
  // A NaN here would make every existingVersion below NaN, which the fake opens without a
  // VersionError, so the drift tests would pass without testing anything.
  if (!Number.isInteger(classicDbVersion) || classicDbVersion < 1) {
    throw new Error('REMOTE_DB_VERSION not found in src/renderer/lib/remote-db.ts')
  }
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

  test('savedHostsBridge reads the hosts the classic client saved at its schema version', async () => {
    const idb = makeFakeIndexedDb({ existingVersion: classicDbVersion })
    const reactHost = {
      id: 'host-alpha',
      displayName: 'React Studio',
      publicSpki: 'spki-alpha',
      routes: [
        {
          url: 'https://alpha.example.com',
          kind: 'tunnel',
          source: 'advertised',
          firstSeenAt: 1,
          lastSeenAt: 2
        }
      ],
      archived: false
    }
    idb.stores.set('hosts', new Map([['"host-alpha"', reactHost]]))
    idb.stores.set('keys', new Map())
    idb.stores.set('chats', new Map())
    const prevHosts = (globalThis as Record<string, unknown>).TROUPE_HOSTS
    try {
      const bridge = await bridges.installSavedHostsBridge({
        indexedDB: idb,
        localStorage: { getItem: () => null, removeItem: () => {} }
      })
      expect(bridge.isMemoryOnly()).toBe(false)
      expect(JSON.parse(bridge.snapshotJson()).hosts['host-alpha']).toEqual(reactHost)
      expect(idb.version).toBe(classicDbVersion)
    } finally {
      ;(globalThis as Record<string, unknown>).TROUPE_HOSTS = prevHosts
    }
  })

  test('offlineChatsBridge reads the chats the classic client cached at its schema version', async () => {
    const idb = makeFakeIndexedDb({ existingVersion: classicDbVersion })
    const payload = JSON.stringify({ metadata: { title: 'Cached' }, messages: [] })
    idb.stores.set('hosts', new Map())
    idb.stores.set('keys', new Map())
    idb.stores.set(
      'chats',
      new Map([
        [
          JSON.stringify(['host-alpha', 'chat-1']),
          { hostId: 'host-alpha', chatId: 'chat-1', json: payload, accessed: 10 }
        ]
      ])
    )
    const bridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })
    expect(bridge.isMemoryOnly()).toBe(false)
    expect(bridge.getJson('host-alpha', 'chat-1')).toBe(payload)
    expect(idb.version).toBe(classicDbVersion)
  })

  // The bridges open `troupe-remote-v1` without pinning a version, so a schema bump
  // React ships later (here: one above the classic client's) cannot fail Rune's open
  // with VersionError. A pinned `idb.open(name, 3)` throws once existingVersion > 3.
  test('savedHostsBridge installs against a database newer than the classic schema version', async () => {
    const idb = makeFakeIndexedDb({ existingVersion: classicDbVersion + 1 })
    idb.stores.set('hosts', new Map())
    idb.stores.set('keys', new Map())
    idb.stores.set('chats', new Map())
    const prevHosts = (globalThis as Record<string, unknown>).TROUPE_HOSTS
    try {
      const bridge = await bridges.installSavedHostsBridge({
        indexedDB: idb,
        localStorage: { getItem: () => null, removeItem: () => {} }
      })
      expect(bridge.isMemoryOnly()).toBe(false)
    } finally {
      ;(globalThis as Record<string, unknown>).TROUPE_HOSTS = prevHosts
    }
  })

  test('offlineChatsBridge installs against a database newer than the classic schema version', async () => {
    const idb = makeFakeIndexedDb({ existingVersion: classicDbVersion + 1 })
    idb.stores.set('hosts', new Map())
    idb.stores.set('keys', new Map())
    idb.stores.set('chats', new Map())
    const bridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })
    expect(bridge.isMemoryOnly()).toBe(false)
  })

  // v0.7.0 React created `troupe-remote-v1` at version 1 with only `hosts`; an
  // unversioned open then skips onupgradeneeded, so the bridges must close and
  // reopen with an explicit upgrade that creates the missing stores, or
  // transaction('keys') throws NotFoundError and the device bridge never installs.
  test('deviceBridge upgrades a v1 database that only has hosts so the device bridge installs', async () => {
    const idb = makeFakeIndexedDb({ existingVersion: 1 })
    idb.stores.set('hosts', new Map())
    await withDeviceBridge(idb, (dev) => {
      expect(dev).toBeDefined()
    })
    expect([...idb.stores.keys()].sort()).toEqual(['chats', 'hosts', 'keys'])
  })

  test('offlineChatsBridge and savedHostsBridge create the missing stores on a v1 database', async () => {
    const v1Db = () => {
      const idb = makeFakeIndexedDb({ existingVersion: 1 })
      idb.stores.set('hosts', new Map())
      return idb
    }
    const prevHosts = (globalThis as Record<string, unknown>).TROUPE_HOSTS
    try {
      const chatsDb = v1Db()
      const chatsBridge = await bridges.installOfflineChatsBridge({ indexedDB: chatsDb })
      expect(chatsBridge.isMemoryOnly()).toBe(false)
      const hostsDb = v1Db()
      const hostsBridge = await bridges.installSavedHostsBridge({
        indexedDB: hostsDb,
        localStorage: { getItem: () => null, removeItem: () => {} }
      })
      expect(hostsBridge.isMemoryOnly()).toBe(false)
      for (const idb of [chatsDb, hostsDb]) {
        expect([...idb.stores.keys()].sort()).toEqual(['chats', 'hosts', 'keys'])
        // A repair upgrade past the classic version would make the classic client's
        // pinned open fail with VersionError.
        expect(idb.version).toBeLessThanOrEqual(classicDbVersion)
      }
    } finally {
      ;(globalThis as Record<string, unknown>).TROUPE_HOSTS = prevHosts
    }
  })

  test('offlineChatsBridge serves a cold read from IndexedDB rows written before install', async () => {
    // Notification deep-link on a fresh page: rows persisted by an earlier
    // session must hydrate `getJson`/`snapshotJson` at install time.
    const idb = makeFakeIndexedDb()
    const payload = JSON.stringify({
      metadata: { title: 'Notification chat' },
      messages: [{ role: 'agent', blocks: [{ type: 'text', text: 'body' }] }]
    })
    idb.stores.set('hosts', new Map())
    idb.stores.set('keys', new Map())
    idb.stores.set(
      'chats',
      new Map([
        [
          JSON.stringify(['host-alpha', 'chat-1']),
          { hostId: 'host-alpha', chatId: 'chat-1', json: payload, accessed: 10 }
        ]
      ])
    )

    const bridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })
    expect(bridge.getJson('host-alpha', 'chat-1')).toBe(payload)
    expect(JSON.parse(bridge.snapshotJson())).toEqual([
      { hostId: 'host-alpha', chatId: 'chat-1', json: payload, accessed: 10 }
    ])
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

  test('savedHostsBridge putAsync commits durably before updating memory and propagates write failures', async () => {
    const idb = makeFakeIndexedDb()
    const prevHosts = (globalThis as Record<string, unknown>).TROUPE_HOSTS
    const NOW = 1_700_000_000_000
    const host = {
      id: 'host-alpha',
      displayName: 'Studio',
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
    try {
      const bridge = await bridges.installSavedHostsBridge({
        indexedDB: idb,
        localStorage: { getItem: () => null, removeItem: () => {} }
      })
      await expect(bridge.putAsync(JSON.stringify(host))).resolves.toBe(true)
      // Memory reflects the record only after the IndexedDB commit resolved.
      const snap = JSON.parse(bridge.snapshotJson()) as {
        hosts: Record<string, Record<string, unknown>>
      }
      expect(snap.hosts['host-alpha']).toEqual(host)
      expect(idb.stores.get('hosts')?.get('"host-alpha"')).toEqual(host)

      // A failed durable write rejects and leaves memory and IDB at the old record.
      idb.setFailWrite(new Error('quota'))
      await expect(
        bridge.putAsync(JSON.stringify({ ...host, displayName: 'Renamed' }))
      ).rejects.toThrow('quota')
      const after = JSON.parse(bridge.snapshotJson()) as {
        hosts: Record<string, Record<string, unknown>>
      }
      expect(after.hosts['host-alpha']?.displayName).toBe('Studio')
      expect(
        (idb.stores.get('hosts')?.get('"host-alpha"') as { displayName: string }).displayName
      ).toBe('Studio')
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

  test('offlineChatsBridge getJson and remove serve the Rune push cache synchronously', async () => {
    const idb = makeFakeIndexedDb()
    const bridge = await bridges.installOfflineChatsBridge({ indexedDB: idb })

    const payload = JSON.stringify({ metadata: { id: 's1', title: 'Cached' }, messages: [] })
    expect(bridge.put('host-1', 's1', payload)).toBe(true)
    expect(bridge.getJson('host-1', 's1')).toBe(payload)
    expect(bridge.getJson('host-1', 'missing')).toBeNull()
    await bridge.flush()
    expect(idb.stores.get('chats')?.has(JSON.stringify(['host-1', 's1']))).toBe(true)

    expect(bridge.remove('host-1', 's1')).toBe(true)
    expect(bridge.getJson('host-1', 's1')).toBeNull()
    await bridge.flush()
    expect(idb.stores.get('chats')?.has(JSON.stringify(['host-1', 's1']))).toBe(false)
  })
})

describe('Rune web push bridge', () => {
  const installPushBridge = new Function(`${block('pushBridge')}\nreturn installPushBridge`)() as (
    global: Record<string, unknown>
  ) => {
    detectJson: () => string
    requestPermission: () => Promise<string>
    existingSubscriptionJson: () => Promise<string | null>
    subscribe: (vapidPublicKey: string, replaceExpectedEndpoint?: string | null) => Promise<string>
    unsubscribe: (expectedEndpoint?: string) => Promise<string>
    onNavigate: (cb: (payloadJson: string) => void) => void
    navigateTo: (url: string) => boolean
    hasCome: (id: string) => boolean
    isShown: (id: string, notice: unknown) => void
  }

  test('one news is one notice, whichever of the push and the page is first', () => {
    let messageHandler: ((event: unknown) => void) | undefined
    const bridge = installPushBridge({
      navigator: {
        serviceWorker: {
          addEventListener: (event: string, fn: (event: unknown) => void) => {
            if (event === 'message') messageHandler = fn
          }
        }
      }
    })
    const comes = (eventId: string) =>
      messageHandler?.({ data: { type: 'troupe:push-received', eventId } })
    let closed = 0
    bridge.isShown('routine-1', { close: () => closed++ })
    comes('routine-2')
    expect(closed).toBe(0)
    expect(bridge.hasCome('routine-2')).toBe(true)
    comes('routine-1')
    expect(closed).toBe(1)
    comes('routine-1')
    expect(closed).toBe(1)
    expect(bridge.hasCome('routine-3')).toBe(false)
  })

  test('detectJson reports secure context, iOS standalone, SW, PushManager and permission without prompting', () => {
    let prompted = false
    const fake: Record<string, unknown> = {
      isSecureContext: true,
      PushManager: function PushManager() {},
      Notification: {
        permission: 'default',
        requestPermission: async () => {
          prompted = true
          return 'granted'
        }
      },
      navigator: {
        userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)',
        standalone: false,
        serviceWorker: {}
      },
      location: { origin: 'https://troupe.example' }
    }
    const bridge = installPushBridge(fake)
    const detected = JSON.parse(bridge.detectJson())
    expect(detected).toEqual({
      secureContext: true,
      isIos: true,
      isStandalone: false,
      serviceWorker: true,
      pushManager: true,
      notification: true,
      permission: 'default',
      origin: 'https://troupe.example'
    })
    expect(prompted).toBe(false)
  })

  test('subscribe registers /sw.js with root scope and returns base64url keys', async () => {
    const registered: Array<{ url: string; scope: string }> = []
    let subscribedOpts: Record<string, unknown> | undefined
    const p256dh = new Uint8Array(65).fill(4)
    const auth = new Uint8Array(16).fill(7)
    const fakeSub = {
      endpoint: 'https://push.example/v1/abc',
      expirationTime: null,
      getKey: (name: string) => (name === 'p256dh' ? p256dh.buffer : auth.buffer),
      unsubscribe: async () => true
    }
    const reg = {
      pushManager: {
        getSubscription: async () => null,
        subscribe: async (opts: Record<string, unknown>) => {
          subscribedOpts = opts
          return fakeSub
        }
      }
    }
    const fake: Record<string, unknown> = {
      isSecureContext: true,
      PushManager: function PushManager() {},
      Notification: {
        permission: 'default',
        requestPermission: async () => 'granted'
      },
      navigator: {
        userAgent: 'Mozilla/5.0 Chrome/130',
        serviceWorker: {
          getRegistration: async () => null,
          register: async (url: string, opts: { scope: string }) => {
            registered.push({ url, scope: opts.scope })
            return reg
          },
          ready: Promise.resolve(reg)
        }
      },
      location: { origin: 'https://troupe.example' }
    }
    const bridge = installPushBridge(fake)
    const reply = JSON.parse(await bridge.subscribe('AQID'))
    expect(registered).toEqual([{ url: '/sw.js', scope: '/' }])
    expect(subscribedOpts?.userVisibleOnly).toBe(true)
    expect(Array.from(subscribedOpts?.applicationServerKey as Uint8Array)).toEqual([1, 2, 3])
    expect(reply.ok).toBe(true)
    expect(reply.origin).toBe('https://troupe.example')
    expect(reply.subscription.endpoint).toBe('https://push.example/v1/abc')
    expect(reply.subscription.keys.p256dh).not.toContain('=')
    expect(reply.subscription.keys.auth).not.toContain('=')
  })

  test('subscribe fails cleanly when notification permission is denied', async () => {
    const fake: Record<string, unknown> = {
      isSecureContext: true,
      PushManager: function PushManager() {},
      Notification: {
        permission: 'default',
        requestPermission: async () => 'denied'
      },
      navigator: {
        userAgent: 'Mozilla/5.0 Chrome/130',
        serviceWorker: {
          getRegistration: async () => null,
          register: async () => {
            throw new Error('must not register when denied')
          }
        }
      },
      location: { origin: 'https://troupe.example' }
    }
    const bridge = installPushBridge(fake)
    const reply = JSON.parse(await bridge.subscribe('AQID'))
    expect(reply.ok).toBe(false)
    expect(reply.code).toBe('denied')
  })

  test('existingSubscriptionJson distinguishes active, confirmed absent, and lookup errors', async () => {
    const p256dh = new Uint8Array(65).fill(5)
    const auth = new Uint8Array(16).fill(9)
    const fakeSub = {
      endpoint: 'https://push.example/v1/existing',
      expirationTime: null,
      getKey: (name: string) => (name === 'p256dh' ? p256dh.buffer : auth.buffer)
    }

    // 1. Active subscription returns ok: true with subscription payload.
    const activeBridge = installPushBridge({
      navigator: {
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: { getSubscription: async () => fakeSub }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })
    const active = JSON.parse((await activeBridge.existingSubscriptionJson()) ?? '')
    expect(active.ok).toBe(true)
    expect(active.origin).toBe('https://troupe.example')
    expect(active.subscription.endpoint).toBe('https://push.example/v1/existing')

    // 2. Confirmed absence returns ok: true with subscription: null.
    const absentBridge = installPushBridge({
      navigator: {
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: { getSubscription: async () => null }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })
    const absent = JSON.parse((await absentBridge.existingSubscriptionJson()) ?? '')
    expect(absent).toEqual({
      ok: true,
      subscription: null,
      origin: 'https://troupe.example'
    })

    // 3. Rejected getSubscription returns ok: false with an error message (never absent).
    const failedBridge = installPushBridge({
      navigator: {
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: {
              getSubscription: async () => {
                throw new Error('storage offline')
              }
            }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })
    const failed = JSON.parse((await failedBridge.existingSubscriptionJson()) ?? '')
    expect(failed).toEqual({
      ok: false,
      message: 'storage offline'
    })

    // 4. Incomplete subscription object returns ok: false rather than confirmed absence.
    const incompleteBridge = installPushBridge({
      navigator: {
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: { getSubscription: async () => ({ endpoint: 'https://push.example/bad' }) }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })
    const incomplete = JSON.parse((await incompleteBridge.existingSubscriptionJson()) ?? '')
    expect(incomplete).toEqual({
      ok: false,
      message: 'Incomplete push subscription'
    })
  })

  test('subscribe replaces an existing subscription when its applicationServerKey differs', async () => {
    const oldKey = new Uint8Array([1, 2, 3, 4])
    const newKey = new Uint8Array([9, 8, 7, 6])
    const newKeyB64 = Buffer.from(newKey).toString('base64url')
    const oldKeyB64 = Buffer.from(oldKey).toString('base64url')
    const p256dh = new Uint8Array(65).fill(3)
    const auth = new Uint8Array(16).fill(5)

    // 1. Mismatched key unsubscribes the old subscription and creates a fresh one.
    let unsubscribed = 0
    let subscribeCalls = 0
    const staleSub = {
      endpoint: 'https://push.example/old',
      options: { applicationServerKey: oldKey.buffer },
      getKey: (name: string) => (name === 'p256dh' ? p256dh.buffer : auth.buffer),
      unsubscribe: async () => {
        unsubscribed += 1
        return true
      }
    }
    const freshSub = {
      endpoint: 'https://push.example/new',
      options: { applicationServerKey: newKey.buffer },
      getKey: (name: string) => (name === 'p256dh' ? p256dh.buffer : auth.buffer)
    }
    const mismatchBridge = installPushBridge({
      isSecureContext: true,
      PushManager: function PushManager() {},
      Notification: { permission: 'granted', requestPermission: async () => 'granted' },
      navigator: {
        userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: {
              getSubscription: async () => staleSub,
              subscribe: async () => {
                subscribeCalls += 1
                return freshSub
              }
            }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })
    // 1a. Mismatched key WITHOUT replaceExisting returns key_mismatch without unsubscribing.
    const blocked = JSON.parse(await mismatchBridge.subscribe(newKeyB64))
    expect(unsubscribed).toBe(0)
    expect(subscribeCalls).toBe(0)
    expect(blocked).toEqual({
      ok: false,
      code: 'key_mismatch',
      endpoint: 'https://push.example/old',
      message: 'Another subscription exists with a different application server key'
    })

    // 1b. Mismatched key WITH a stale expected endpoint refuses to unsubscribe a different endpoint.
    const staleExpected = JSON.parse(
      await mismatchBridge.subscribe(newKeyB64, 'https://push.example/other-tab')
    )
    expect(unsubscribed).toBe(0)
    expect(subscribeCalls).toBe(0)
    expect(staleExpected).toEqual({
      ok: false,
      code: 'key_mismatch',
      endpoint: 'https://push.example/old',
      message: 'The browser push subscription changed before confirmation completed'
    })

    // 1c. Mismatched key WITH matching replaceExpectedEndpoint replaces the subscription cleanly.
    const replaced = JSON.parse(
      await mismatchBridge.subscribe(newKeyB64, 'https://push.example/old')
    )
    expect(unsubscribed).toBe(1)
    expect(subscribeCalls).toBe(1)
    expect(replaced.ok).toBe(true)
    expect(replaced.subscription.endpoint).toBe('https://push.example/new')

    // 1d. Confirmed replacement with unreadable applicationServerKey still unsubscribes and
    // reports subscribe_failed_after_unsubscribe if pushManager.subscribe throws.
    let hiddenUnsub = 0
    const hiddenKeySub = {
      endpoint: 'https://push.example/hidden-old',
      options: {},
      getKey: (name: string) => (name === 'p256dh' ? p256dh.buffer : auth.buffer),
      unsubscribe: async () => {
        hiddenUnsub += 1
        return true
      }
    }
    const hiddenBridge = installPushBridge({
      isSecureContext: true,
      PushManager: function PushManager() {},
      Notification: { permission: 'granted', requestPermission: async () => 'granted' },
      navigator: {
        userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: {
              getSubscription: async () => hiddenKeySub,
              subscribe: async () => {
                throw new Error('push service unavailable')
              }
            }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })
    const partialFail = JSON.parse(
      await hiddenBridge.subscribe(newKeyB64, 'https://push.example/hidden-old')
    )
    expect(hiddenUnsub).toBe(1)
    expect(partialFail).toEqual({
      ok: false,
      code: 'subscribe_failed_after_unsubscribe',
      endpoint: 'https://push.example/hidden-old',
      message: 'push service unavailable'
    })

    // 2. Matching key reuses the existing subscription without unsubscribing.
    let reusedUnsub = 0
    let reusedSubscribe = 0
    const matchingSub = {
      endpoint: 'https://push.example/keep',
      options: { applicationServerKey: oldKey.buffer },
      getKey: (name: string) => (name === 'p256dh' ? p256dh.buffer : auth.buffer),
      unsubscribe: async () => {
        reusedUnsub += 1
        return true
      }
    }
    const matchBridge = installPushBridge({
      isSecureContext: true,
      PushManager: function PushManager() {},
      Notification: { permission: 'granted', requestPermission: async () => 'granted' },
      navigator: {
        userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: {
              getSubscription: async () => matchingSub,
              subscribe: async () => {
                reusedSubscribe += 1
                return freshSub
              }
            }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })
    const kept = JSON.parse(await matchBridge.subscribe(oldKeyB64))
    expect(reusedUnsub).toBe(0)
    expect(reusedSubscribe).toBe(0)
    expect(kept.ok).toBe(true)
    expect(kept.subscription.endpoint).toBe('https://push.example/keep')
  })

  test('push-navigate messages ack via MessageChannel, buffer pre-boot, and ignore untrusted URLs', () => {
    let messageHandler: ((event: unknown) => void) | undefined
    const assigned: string[] = []
    const bridge = installPushBridge({
      navigator: {
        serviceWorker: {
          addEventListener: (event: string, fn: (event: unknown) => void) => {
            if (event === 'message') messageHandler = fn
          }
        }
      },
      location: {
        origin: 'https://troupe.example',
        assign: (url: string) => {
          assigned.push(url)
        }
      }
    })
    expect(messageHandler).toBeDefined()

    // 1. Message before WASM registers onNavigate is acked immediately and buffered.
    const preBootAcks: unknown[] = []
    messageHandler?.({
      data: { type: 'troupe:push-navigate', hostId: 'host-1', chatId: 'chat-7' },
      ports: [{ postMessage: (msg: unknown) => preBootAcks.push(msg) }]
    })
    expect(preBootAcks).toEqual([{ type: 'troupe:push-navigate-ack' }])

    // 2. Same-origin /rune/?host=...&chat=... url fallback parses params; untrusted URL is ignored.
    const urlAcks: unknown[] = []
    messageHandler?.({
      data: { type: 'troupe:push-navigate', url: '/rune/?host=host-2&chat=chat%2F9' },
      ports: [{ postMessage: (msg: unknown) => urlAcks.push(msg) }]
    })
    expect(urlAcks).toEqual([{ type: 'troupe:push-navigate-ack' }])

    const evilAcks: unknown[] = []
    messageHandler?.({
      data: { type: 'troupe:push-navigate', url: 'https://evil.example/?host=host-3&chat=bad' },
      ports: [{ postMessage: (msg: unknown) => evilAcks.push(msg) }]
    })
    expect(evilAcks).toEqual([])

    // 3. Registering onNavigate flushes buffered targets in order, then delivers live messages.
    const delivered: Array<{ hostId: string | null; chatId: string | null }> = []
    bridge.onNavigate((json) => delivered.push(JSON.parse(json)))
    expect(delivered).toEqual([
      { hostId: 'host-1', chatId: 'chat-7' },
      { hostId: 'host-2', chatId: 'chat/9' }
    ])

    const liveAcks: unknown[] = []
    messageHandler?.({
      data: { type: 'troupe:push-navigate', hostId: 'host-4', chatId: 'chat-10' },
      ports: [{ postMessage: (msg: unknown) => liveAcks.push(msg) }]
    })
    expect(liveAcks).toEqual([{ type: 'troupe:push-navigate-ack' }])
    expect(delivered).toEqual([
      { hostId: 'host-1', chatId: 'chat-7' },
      { hostId: 'host-2', chatId: 'chat/9' },
      { hostId: 'host-4', chatId: 'chat-10' }
    ])

    // 4. navigateTo accepts https URLs and rejects javascript: URLs.
    expect(bridge.navigateTo('https://host-b.example/rune/?host=host-b&chat=s1')).toBe(true)
    expect(bridge.navigateTo('javascript:alert(1)')).toBe(false)
    expect(assigned).toEqual(['https://host-b.example/rune/?host=host-b&chat=s1'])
  })

  test('unsubscribe distinguishes skipped endpoint mismatch, false failure, and true success', async () => {
    let unsubCalls = 0
    let unsubResult = true
    let liveSub: { endpoint: string; unsubscribe: () => Promise<boolean> } | null = {
      endpoint: 'https://push.example/ep-2',
      unsubscribe: async () => {
        unsubCalls += 1
        return unsubResult
      }
    }
    const bridge = installPushBridge({
      navigator: {
        serviceWorker: {
          getRegistration: async () => ({
            pushManager: {
              getSubscription: async () => liveSub
            }
          })
        }
      },
      location: { origin: 'https://troupe.example' }
    })

    // Endpoint mismatch preserves the live subscription with skipped: true.
    const mismatch = JSON.parse(await bridge.unsubscribe('https://push.example/ep-1'))
    expect(mismatch).toEqual({ ok: true, unsubscribed: false, skipped: true })
    expect(unsubCalls).toBe(0)

    // Matching endpoint where browser unsubscribe() returns false surfaces ok: false.
    unsubResult = false
    const refused = JSON.parse(await bridge.unsubscribe('https://push.example/ep-2'))
    expect(refused).toEqual({
      ok: false,
      unsubscribed: false,
      skipped: false,
      message: 'Browser refused to remove the push subscription.'
    })
    expect(unsubCalls).toBe(1)

    // Matching endpoint where browser unsubscribe() returns true succeeds.
    unsubResult = true
    const matched = JSON.parse(await bridge.unsubscribe('https://push.example/ep-2'))
    expect(matched).toEqual({ ok: true, unsubscribed: true, skipped: false })
    expect(unsubCalls).toBe(2)

    // Already-absent browser subscription succeeds cleanly.
    liveSub = null
    const absent = JSON.parse(await bridge.unsubscribe('https://push.example/ep-2'))
    expect(absent).toEqual({ ok: true, unsubscribed: true, skipped: false })
  })
})
