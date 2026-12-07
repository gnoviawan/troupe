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
