import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, test } from 'vitest'

// The Rune web page's error reporter, taken out of apps/rune/crates/web/index.html between its
// markers and run against a fake page.
const html = readFileSync(
  fileURLToPath(new URL('../../apps/rune/crates/web/index.html', import.meta.url)),
  'utf8'
)
const block = html.match(/\/\/ BEGIN errorReporter\n([\s\S]*?)\/\/ END errorReporter/)?.[1]
if (!block) throw new Error('errorReporter markers missing from index.html')
const { installErrorReporter, parseErrorFrames } = new Function(
  `${block}\nreturn { installErrorReporter, parseErrorFrames }`
)() as {
  installErrorReporter: (page: Record<string, unknown>) => void
  parseErrorFrames: (stack: string) => unknown[]
}

type Sent = { url: string; headers: Record<string, string>; report: Record<string, unknown> }
type Answer = { status: number; body: unknown }

const HEADERS = { Authorization: 'Bearer session-1' }
const TAKEN: Answer = { status: 200, body: { success: true } }
const LOCATION = 'apps/rune/crates/app/src/chat.rs:211:9'

const ORIGIN = 'https://host.example'

function openPage(
  kept: Map<string, string> | null = new Map(),
  openedAt = 940_000,
  loadType = 'navigate'
) {
  const stored = kept ?? new Map<string, string>()
  const page = new EventTarget() as EventTarget & {
    troupeErrorReporter: { target: (base: string, headers: unknown, computer?: string) => void }
  }
  const sent: Sent[] = []
  const timers: Array<() => void> = []
  const clock = { now: 1_000_000 }
  let answer: () => Promise<Answer> = async () => TAKEN
  installErrorReporter({
    global: page,
    storage: () => ({
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => {
        if (!kept) throw new Error('storage is blocked')
        stored.set(key, value)
      },
      removeItem: (key: string) => stored.delete(key)
    }),
    send: (url: string, headers: Record<string, string>, report: Record<string, unknown>) => {
      sent.push({ url, headers, report })
      return answer()
    },
    uuid: () => crypto.randomUUID(),
    now: () => clock.now,
    origin: ORIGIN,
    openedAt,
    loadType,
    setTimer: (run: () => void) => timers.push(run)
  })
  const raise = (type: string, fields: Record<string, unknown>) =>
    page.dispatchEvent(Object.assign(new Event(type), fields))
  return {
    sent,
    stored,
    clock,
    settle: () => new Promise((resolve) => setTimeout(resolve, 0)),
    answerWith: (next: () => Promise<Answer>) => {
      answer = next
    },
    retry: () => {
      for (const run of timers.splice(0)) run()
    },
    target: (base: string, headers: unknown = HEADERS, computer?: string) =>
      page.troupeErrorReporter.target(base, headers, computer),
    panic: (message: string) =>
      raise('runepanic', { detail: { message, location: LOCATION, phase: 'view', island: null } }),
    error: (message: string) => raise('error', { error: new TypeError(message), message }),
    raise
  }
}

describe('Rune web error reporter', () => {
  test('a panic leaves at once, and the trap that follows it does not', async () => {
    const page = openPage()
    page.target('https://host.example/')
    page.panic('index out of bounds')
    page.error('unreachable')
    page.raise('unhandledrejection', { reason: new Error('unreachable') })
    await page.settle()

    expect(page.sent).toHaveLength(1)
    expect(page.sent[0].url).toBe('https://host.example/log/frontend-error')
    expect(page.sent[0].headers).toEqual(HEADERS)
    expect(page.sent[0].report).toMatchObject({
      client: 'rune-web',
      source: 'rune.panic',
      message: 'index out of bounds',
      location: LOCATION,
      ageMs: 0
    })
    expect(page.stored.size).toBe(0)
  })

  test('a report says how long ago the host served the page that failed', async () => {
    const kept = new Map<string, string>()
    const page = openPage(kept)
    page.error('boom')
    page.clock.now += 5_000

    const reloaded = openPage(kept, 1_004_000)
    reloaded.clock.now = page.clock.now
    reloaded.target(ORIGIN)
    await reloaded.settle()

    expect(reloaded.sent).toHaveLength(1)
    expect(reloaded.sent[0].report).toMatchObject({ ageMs: 5_000, pageAgeMs: 65_000 })
    expect(reloaded.sent[0].report).not.toHaveProperty('openedAt')
  })

  test('a page that another server served names no page age', async () => {
    for (const base of ['https://other.example', `${ORIGIN}/v1/relay/another-computer`]) {
      const page = openPage()
      page.target(base)
      page.error('boom')
      await page.settle()

      expect(page.sent).toHaveLength(1)
      expect(page.sent[0].report.pageAgeMs).toBeUndefined()
    }
  })

  test('a page that Back or a restored tab took from the browser cache names no page age', async () => {
    const page = openPage(new Map(), 940_000, 'back_forward')
    page.target(ORIGIN)
    page.error('boom')
    await page.settle()

    expect(page.sent).toHaveLength(1)
    expect(page.sent[0].report.pageAgeMs).toBeUndefined()
  })

  test('an uncaught error and an unhandled rejection arrive as their own reports', async () => {
    const page = openPage()
    page.target('https://host.example')
    page.error('x is undefined')
    page.raise('unhandledrejection', { reason: 'no answer' })
    await page.settle()

    expect(
      page.sent.map(({ report }) => [report.source, report.errorType, report.message])
    ).toEqual([
      ['window.onerror', 'TypeError', 'x is undefined'],
      ['unhandledrejection', undefined, 'no answer']
    ])
  })

  test('what a browser raises without an error is not reported', async () => {
    const page = openPage()
    page.target('https://host.example')
    page.raise('error', {})
    page.raise('error', { message: 'ResizeObserver loop limit exceeded' })
    page.error('Using exceptions for control flow, do not mind me.')
    await page.settle()

    expect(page.sent).toEqual([])
  })

  test('a failing report is kept, not reported, and goes again with its age and the same id', async () => {
    const page = openPage()
    page.target('https://host.example')
    page.answerWith(() => Promise.reject(new TypeError('Failed to fetch')))
    page.error('boom')
    await page.settle()
    expect(page.sent).toHaveLength(1)
    expect(page.stored.size).toBe(1)

    page.answerWith(async () => TAKEN)
    page.clock.now += 60_000
    page.retry()
    await page.settle()

    expect(page.sent).toHaveLength(2)
    expect(page.sent[1].report).toEqual({
      ...page.sent[0].report,
      ageMs: 60_000,
      pageAgeMs: 120_000
    })
    expect(page.stored.size).toBe(0)
  })

  test('only an answer that can change is worth another try', async () => {
    for (const [answer, kept] of [
      [{ status: 401, body: { success: false, code: 'UNAUTHORIZED' } }, 1],
      [{ status: 503, body: null }, 1],
      [{ status: 200, body: { success: false, code: 'RATE_LIMITED' } }, 1],
      [{ status: 200, body: { success: false, code: 'FORBIDDEN' } }, 0],
      [{ status: 413, body: null }, 0]
    ] as Array<[Answer, number]>) {
      const page = openPage()
      page.target('https://host.example')
      page.answerWith(async () => answer)
      page.error('boom')
      await page.settle()
      expect([answer, page.stored.size]).toEqual([answer, kept])
    }
  })

  test('a crash before the host answered goes to the host of the next start', async () => {
    const crashed = openPage()
    crashed.target('https://host.example', null)
    crashed.panic('boom at boot')
    await crashed.settle()
    expect(crashed.sent).toEqual([])

    const next = openPage(crashed.stored)
    next.clock.now += 5_000
    next.target('https://other.example')
    await next.settle()
    expect(next.sent).toEqual([])
    next.target('https://host.example')
    await next.settle()

    expect(next.sent.map(({ url, report }) => [url, report.message, report.ageMs])).toEqual([
      ['https://host.example/log/frontend-error', 'boom at boot', 5_000]
    ])
  })

  test('a report goes to its computer at any address, and to no other computer', async () => {
    const page = openPage()
    page.target('https://lan.example', null, 'box')
    page.error('boom')
    page.target('https://lan.example', HEADERS, 'other')
    await page.settle()
    expect(page.sent).toEqual([])

    const next = openPage(page.stored)
    next.target('https://relay.example/box', HEADERS, 'box')
    await next.settle()
    expect(next.sent.map((sent) => sent.url)).toEqual([
      'https://relay.example/box/log/frontend-error'
    ])
  })

  test('a report kept under an address goes to that address once its computer has a name', async () => {
    const page = openPage()
    page.target('https://lan.example', null)
    page.error('boom')
    page.target('https://lan.example', HEADERS, 'box')
    await page.settle()
    expect(page.sent.map((sent) => sent.url)).toEqual(['https://lan.example/log/frontend-error'])
  })

  test('a report older than a week is dropped', async () => {
    const page = openPage()
    page.error('boom')
    page.clock.now += 8 * 24 * 60 * 60 * 1000
    page.target('https://host.example')
    await page.settle()

    expect(page.sent).toEqual([])
    expect(page.stored.size).toBe(0)
  })

  test('a page sends each error once and ten errors at most', async () => {
    const page = openPage()
    page.target('https://host.example')
    for (let i = 0; i < 40; i += 1) {
      page.error(`boom ${i % 20}`)
      await page.settle()
    }

    expect(page.sent.map(({ report }) => report.message)).toEqual(
      Array.from({ length: 10 }, (_, i) => `boom ${i}`)
    )
  })

  test('a crash is reported however many errors came before it', async () => {
    const page = openPage()
    page.target('https://host.example')
    for (let i = 0; i < 10; i += 1) page.error(`boom ${i}`)
    page.panic('index out of bounds')
    await page.settle()

    expect(page.sent.at(-1)?.report).toMatchObject({
      source: 'rune.panic',
      message: 'index out of bounds'
    })
  })

  test('errors never push a stored crash out', async () => {
    const crashed = openPage()
    crashed.panic('boom')
    const other = openPage(crashed.stored)
    for (let i = 0; i < 10; i += 1) other.error(`error ${i}`)
    other.target('https://host.example')
    await other.settle()

    expect(other.sent).toHaveLength(5)
    expect(other.sent[0].report.message).toBe('boom')
  })

  test('a report whose clock was set back is dropped', async () => {
    const page = openPage()
    page.panic('boom')
    page.clock.now -= 60 * 60 * 1000
    page.target('https://host.example')
    await page.settle()

    expect(page.sent).toEqual([])
    expect(page.stored.size).toBe(0)
  })

  test('two offline tabs keep each other’s reports', async () => {
    const first = openPage()
    const second = openPage(first.stored)
    first.panic('crash in the first tab')
    second.error('error in the second tab')

    const next = openPage(first.stored)
    next.target('https://host.example')
    await next.settle()

    expect(next.sent.map(({ report }) => report.message)).toEqual([
      'crash in the first tab',
      'error in the second tab'
    ])
    expect(next.stored.size).toBe(0)
  })

  test('a malformed stored entry does not stop the others', async () => {
    const page = openPage()
    page.panic('boom')
    const [report] = JSON.parse(page.stored.get('troupe.rune.unsentErrors') ?? '[]')
    page.stored.set('troupe.rune.unsentErrors', JSON.stringify([null, 7, {}, report]))
    const next = openPage(page.stored)
    next.target('https://host.example')
    await next.settle()

    expect(next.sent.map(({ report }) => report.message)).toEqual(['boom'])
    expect(next.stored.size).toBe(0)
  })

  test('a page without storage still sends its reports once', async () => {
    const page = openPage(null)
    page.error('boom')
    page.target('https://host.example')
    await page.settle()
    page.target('https://host.example')
    await page.settle()

    expect(page.sent).toHaveLength(1)
  })

  test('frames are read from script and WebAssembly stacks', () => {
    const wasm = 'https://host.example/rune/app_bg.wasm'
    expect(
      parseErrorFrames(
        [
          'Error: panic at the disco',
          `    at troupe_app::chat::open (${wasm}:wasm-function[812]:0x1f00)`,
          `    at ${wasm}:wasm-function[9]:0x10`,
          '    at Object.imports.wbg.call (https://host.example/rune/app.js:12:34)'
        ].join('\n')
      )
    ).toEqual([
      { function: 'troupe_app::chat::open', filename: wasm, lineno: undefined, colno: 0x1f00 },
      { function: 'wasm-function[9]', filename: wasm, lineno: undefined, colno: 0x10 },
      {
        function: 'Object.imports.wbg.call',
        filename: 'https://host.example/rune/app.js',
        lineno: 12,
        colno: 34
      }
    ])
    expect(parseErrorFrames(`open@${wasm}:wasm-function[3]:0x2\nmain@app.js:1:2`)).toEqual([
      { function: 'open', filename: wasm, lineno: undefined, colno: 2 }
    ])
  })
})
