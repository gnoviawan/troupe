import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { describe, expect, it, vi } from 'vitest'

const SW_PATH = resolve(__dirname, '../../public/sw.js')
const SW_SOURCE = readFileSync(SW_PATH, 'utf8')
const ORIGIN = 'https://troupe.example'

type SwHandler = (event: Record<string, unknown>) => void

function createCaches(fetchMock: (input: unknown) => Promise<Response>) {
  const stores = new Map<string, Map<string, Response>>()
  const keyOf = (input: string | { url: string }) =>
    new URL(typeof input === 'string' ? input : input.url, ORIGIN).href
  return {
    stores,
    open: async (name: string) => {
      let store = stores.get(name)
      if (!store) {
        store = new Map()
        stores.set(name, store)
      }
      const s = store
      return {
        add: async (url: string) => {
          const res = (await fetchMock(url)) as Response
          if (!res.ok) throw new TypeError(`HTTP ${res.status}`)
          s.set(keyOf(url), res)
        },
        match: async (input: string | { url: string }) => s.get(keyOf(input))?.clone(),
        put: async (input: string | { url: string }, res: Response) => {
          s.set(keyOf(input), res)
        },
        keys: async () => [...s.keys()].map((url) => ({ url })),
        delete: async (input: string | { url: string }) => s.delete(keyOf(input))
      }
    },
    keys: async () => [...stores.keys()],
    delete: async (name: string) => stores.delete(name)
  }
}

function loadWorker() {
  const handlers = new Map<string, SwHandler[]>()
  const fetchMock = vi.fn(async (input: unknown): Promise<Response> => {
    const url = typeof input === 'string' ? input : (input as { url: string }).url
    return new Response(`BODY ${url}`, { status: 200 })
  })
  const cachesStub = createCaches(fetchMock)
  const openedWindows: string[] = []
  const shownNotifications: Array<{ title: string; options: Record<string, unknown> }> = []
  let windowClients: Array<Record<string, unknown>> = []

  const selfStub = {
    addEventListener: (type: string, handler: SwHandler) => {
      const list = handlers.get(type) ?? []
      list.push(handler)
      handlers.set(type, list)
    },
    location: { origin: ORIGIN },
    registration: {
      showNotification: vi.fn(async (title: string, options: Record<string, unknown>) => {
        shownNotifications.push({ title, options })
      })
    },
    clients: {
      claim: vi.fn(async () => undefined),
      matchAll: vi.fn(async () => windowClients),
      openWindow: vi.fn(async (url: string) => {
        openedWindows.push(url)
        return null
      })
    },
    skipWaiting: vi.fn()
  }

  const sw = runInNewContext(
    `${SW_SOURCE}\n;({ CACHE_NAME, buildPushDeepLink, parsePushPayload })`,
    {
      self: selfStub,
      caches: cachesStub,
      fetch: fetchMock,
      URL,
      Response,
      Promise,
      AbortSignal,
      MessageChannel,
      setTimeout,
      clearTimeout
    }
  ) as {
    CACHE_NAME: string
    buildPushDeepLink: (hostId: string, chatId: string | null, client?: string) => string
    parsePushPayload: (data: unknown) => Record<string, unknown> | null
  }

  const fire = async (type: string, event: Record<string, unknown>) => {
    const waits: Promise<unknown>[] = []
    const wrapped = { ...event, waitUntil: (p: Promise<unknown>) => waits.push(p) }
    for (const h of handlers.get(type) ?? []) h(wrapped)
    await Promise.all(waits)
  }

  const fireFetch = (req: { url: string; method?: string; mode?: string }) => {
    const request = { method: 'GET', mode: 'cors', ...req }
    let outcome: Promise<Response> | undefined
    const respondWith = vi.fn((p: Promise<Response>) => {
      outcome = p
    })
    const waits: Promise<unknown>[] = []
    for (const h of handlers.get('fetch') ?? []) {
      h({ request, respondWith, waitUntil: (p: Promise<unknown>) => waits.push(p) })
    }
    return { respondWith, waits, outcome: () => outcome }
  }

  return {
    sw,
    fetchMock,
    cachesStub,
    openedWindows,
    shownNotifications,
    setWindowClients: (clients: Array<Record<string, unknown>>) => {
      windowClients = clients
    },
    fire,
    fireFetch
  }
}

describe('public/sw.js Rune offline shell and push deep links', () => {
  it('install precaches /rune/ and its sibling ./app.js and ./app_bg.wasm for offline boot', async () => {
    const worker = loadWorker()
    const runeHtml =
      '<!doctype html><script type="module">import init from "./app.js"; fetch(new URL("./app_bg.wasm", import.meta.url));</script>'
    worker.fetchMock.mockImplementation(async (input) => {
      const url = typeof input === 'string' ? input : (input as { url: string }).url
      if (url === '/rune/' || url === `${ORIGIN}/rune/`) {
        return new Response(runeHtml, { status: 200 })
      }
      if (url === '/rune/app.js' || url === `${ORIGIN}/rune/app.js`) {
        return new Response('export default function init(){}', { status: 200 })
      }
      if (url === '/rune/app_bg.wasm' || url === `${ORIGIN}/rune/app_bg.wasm`) {
        return new Response('WASM_BYTES', {
          status: 200,
          headers: { 'Content-Length': String(12 * 1024 * 1024) }
        })
      }
      return new Response('REACT_SHELL', { status: 200 })
    })

    await worker.fire('install', {})

    // Offline navigation to /rune/?host=host-1&chat=s1 serves cached Rune HTML (never React shell).
    worker.fetchMock.mockRejectedValue(new Error('offline'))
    const nav = worker.fireFetch({
      url: `${ORIGIN}/rune/?host=host-1&chat=s1`,
      mode: 'navigate'
    })
    expect(nav.respondWith).toHaveBeenCalledTimes(1)
    expect(await (await nav.outcome())?.text()).toBe(runeHtml)

    // Offline sibling JS + WASM serve from cache too.
    const js = worker.fireFetch({ url: `${ORIGIN}/rune/app.js`, mode: 'cors' })
    expect(await (await js.outcome())?.text()).toBe('export default function init(){}')

    const wasm = worker.fireFetch({ url: `${ORIGIN}/rune/app_bg.wasm`, mode: 'cors' })
    expect(await (await wasm.outcome())?.text()).toBe('WASM_BYTES')

    // ?ui= client switch still bypasses the worker so the server can set troupe_ui.
    const uiSwitch = worker.fireFetch({ url: `${ORIGIN}/?ui=react`, mode: 'navigate' })
    expect(uiSwitch.respondWith).not.toHaveBeenCalled()

    // Direct navigation to /rune/app.js must NOT overwrite cached /rune/ HTML shell.
    worker.fetchMock.mockImplementation(async (input) => {
      const url = typeof input === 'string' ? input : (input as { url: string }).url
      if (url.endsWith('/rune/app.js')) {
        return new Response('JS_NAV_BODY', { status: 200 })
      }
      return new Response('BAD_GATEWAY', { status: 502 })
    })
    const directJsNav = worker.fireFetch({ url: `${ORIGIN}/rune/app.js`, mode: 'navigate' })
    expect(await (await directJsNav.outcome())?.text()).toBe('JS_NAV_BODY')
    await Promise.all(directJsNav.waits)

    // 502 proxy outage falls back to cached Rune HTML AND cached JS/WASM assets.
    worker.fetchMock.mockResolvedValue(new Response('BAD_GATEWAY', { status: 502 }))
    const outageShell = worker.fireFetch({ url: `${ORIGIN}/rune/?host=host-1`, mode: 'navigate' })
    expect(await (await outageShell.outcome())?.text()).toBe(runeHtml)
    const outageJs = worker.fireFetch({ url: `${ORIGIN}/rune/app.js`, mode: 'cors' })
    expect(await (await outageJs.outcome())?.text()).toBe('JS_NAV_BODY')
    const outageWasm = worker.fireFetch({ url: `${ORIGIN}/rune/app_bg.wasm`, mode: 'cors' })
    expect(await (await outageWasm.outcome())?.text()).toBe('WASM_BYTES')
  })

  it('cold-start notificationclick opens /rune/?host&chat when Rune is the active client', async () => {
    const worker = loadWorker()
    // Cross-origin messages must be ignored and never flip the preferred client.
    await worker.fire('message', {
      origin: 'https://evil.example',
      data: { type: 'troupe:client-ready', client: 'rune' }
    })
    await worker.fire('notificationclick', {
      notification: {
        close: () => {},
        data: { hostId: 'host-check', chatId: 'chat-0' }
      }
    })
    expect(worker.openedWindows).toEqual(['/?host=host-check&chat=chat-0'])
    worker.openedWindows.length = 0

    await worker.fire('message', {
      origin: ORIGIN,
      data: { type: 'troupe:client-ready', client: 'rune' }
    })

    let closed = false
    await worker.fire('notificationclick', {
      notification: {
        close: () => {
          closed = true
        },
        data: {
          hostId: 'host-abc',
          chatId: 'chat/42',
          url: 'https://evil.example/phish'
        }
      }
    })
    expect(closed).toBe(true)
    expect(worker.openedWindows).toEqual(['/rune/?host=host-abc&chat=chat%2F42'])
  })

  it('cold-start notificationclick preserves /?host&chat for React users and acks warm Rune tabs', async () => {
    const worker = loadWorker()
    await worker.fire('message', {
      origin: ORIGIN,
      data: { type: 'troupe:client-ready', client: 'react' }
    })
    await worker.fire('notificationclick', {
      notification: {
        close: () => {},
        data: { hostId: 'host-abc', chatId: 'chat-7' }
      }
    })
    expect(worker.openedWindows).toEqual(['/?host=host-abc&chat=chat-7'])

    // Warm Rune window acks troupe:push-navigate without reload or openWindow.
    const received: unknown[] = []
    const navigate = vi.fn(async () => null)
    const focus = vi.fn(async () => undefined)
    worker.setWindowClients([
      {
        url: `${ORIGIN}/rune/`,
        focused: true,
        visibilityState: 'visible',
        focus,
        navigate,
        postMessage: (msg: unknown, transfer?: MessagePort[]) => {
          received.push(msg)
          transfer?.[0]?.postMessage({ type: 'troupe:push-navigate-ack' })
        }
      }
    ])
    await worker.fire('notificationclick', {
      notification: {
        close: () => {},
        data: { hostId: 'host-abc', chatId: 'chat-9' }
      }
    })
    expect(focus).toHaveBeenCalledTimes(1)
    expect(navigate).not.toHaveBeenCalled()
    expect(worker.openedWindows).toEqual(['/?host=host-abc&chat=chat-7'])
    expect(received).toEqual([
      {
        type: 'troupe:push-navigate',
        hostId: 'host-abc',
        chatId: 'chat-9',
        url: '/rune/?host=host-abc&chat=chat-9'
      }
    ])
  })

  it('push event validates v1 payload, strips payload.url, and sets tag to eventId', async () => {
    const worker = loadWorker()
    await worker.fire('push', {
      data: {
        json: () => ({
          v: 1,
          eventId: 'evt-1',
          hostId: 'host-1',
          chatId: 's1',
          kind: 'permission_needed',
          url: 'https://evil.example/x',
          title: 'Troupe',
          body: 'An agent needs you'
        })
      }
    })
    expect(worker.shownNotifications).toEqual([
      {
        title: 'Troupe',
        options: {
          body: 'An agent needs you',
          tag: 'evt-1',
          data: {
            eventId: 'evt-1',
            hostId: 'host-1',
            chatId: 's1',
            kind: 'permission_needed'
          }
        }
      }
    ])
  })

  it('broadcasts push-received eventId only to same-origin window clients for dedupe', async () => {
    const worker = loadWorker()
    const sameOrigin = { url: `${ORIGIN}/rune/`, postMessage: vi.fn() }
    const foreign = { url: 'https://other.example/', postMessage: vi.fn() }
    worker.setWindowClients([foreign, sameOrigin])

    await worker.fire('push', {
      data: {
        json: () => ({
          v: 1,
          eventId: 'turn-77',
          hostId: 'host-1',
          chatId: 'chat-1',
          kind: 'turn-finished',
          title: 'Troupe',
          body: 'An agent finished'
        })
      }
    })

    expect(sameOrigin.postMessage).toHaveBeenCalledWith({
      type: 'troupe:push-received',
      eventId: 'turn-77'
    })
    expect(foreign.postMessage).not.toHaveBeenCalled()
    expect(worker.shownNotifications).toHaveLength(1)
  })
})
