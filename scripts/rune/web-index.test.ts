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
  }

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

  test('chatCacheBridge preloads troupe-remote-v1 chats store and persists updates', async () => {
    const installChatCacheBridge = new Function(
      `${block('chatCacheBridge')}\nreturn installChatCacheBridge`
    )() as (global: Record<string, unknown>) => Promise<{
      getJson: (hostId: string, chatId: string) => string | null
      put: (hostId: string, chatId: string, payloadJson: string) => boolean
      remove: (hostId: string, chatId: string) => void
    }>

    const stored = new Map<string, Record<string, unknown>>([
      [
        'host-1::s1',
        {
          hostId: 'host-1',
          chatId: 's1',
          json: '{"metadata":{"sessionId":"s1","title":"Cached"}}',
          bytes: 49,
          accessed: 100
        }
      ]
    ])
    const fakeIdb = {
      open: (_name: string, version: number) => {
        expect(version).toBe(3)
        const req: Record<string, unknown> = {}
        queueMicrotask(() => {
          const db = {
            objectStoreNames: { contains: () => true },
            close: () => {},
            transaction: () => {
              const tx: Record<string, unknown> = {
                objectStore: () => ({
                  getAll: () => {
                    const r: Record<string, unknown> = {}
                    queueMicrotask(() => {
                      r.result = [...stored.values()]
                      ;(r.onsuccess as (() => void) | undefined)?.()
                    })
                    return r
                  },
                  put: (row: Record<string, unknown>) => {
                    stored.set(`${row.hostId}::${row.chatId}`, row)
                    queueMicrotask(() => (tx.oncomplete as (() => void) | undefined)?.())
                  },
                  delete: ([h, c]: [string, string]) => {
                    stored.delete(`${h}::${c}`)
                    queueMicrotask(() => (tx.oncomplete as (() => void) | undefined)?.())
                  }
                })
              }
              return tx
            }
          }
          req.result = db
          ;(req.onsuccess as (() => void) | undefined)?.()
        })
        return req
      }
    }

    const fakeGlobal: Record<string, unknown> = { indexedDB: fakeIdb }
    const cache = await installChatCacheBridge(fakeGlobal)
    expect(cache.getJson('host-1', 's1')).toBe('{"metadata":{"sessionId":"s1","title":"Cached"}}')
    expect(cache.getJson('host-2', 's1')).toBeNull()

    expect(cache.put('host-1', 's2', '{"metadata":{"id":"s2","title":"New"}}')).toBe(true)
    expect(cache.getJson('host-1', 's2')).toBe('{"metadata":{"id":"s2","title":"New"}}')
    cache.remove('host-1', 's2')
    expect(cache.getJson('host-1', 's2')).toBeNull()

    // Memory-only mode enforces the 50 MiB budget by evicting oldest entries.
    const memCache = await installChatCacheBridge({})
    const bigA = 'a'.repeat(30 * 1024 * 1024)
    const bigB = 'b'.repeat(30 * 1024 * 1024)
    expect(memCache.put('host-1', 'big-a', bigA)).toBe(true)
    expect(memCache.getJson('host-1', 'big-a')).toBe(bigA)
    expect(memCache.put('host-1', 'big-b', bigB)).toBe(true)
    expect(memCache.getJson('host-1', 'big-a')).toBeNull()
    expect(memCache.getJson('host-1', 'big-b')).toBe(bigB)
  })
})
