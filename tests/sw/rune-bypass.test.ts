import { describe, expect, it } from 'bun:test'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'

/**
 * The service worker must leave the Rune web client (`/rune`, `/rune/*`) and
 * the `?ui=` client switch to the network: the server picks the client from
 * the `troupe_ui` cookie, and the React offline shell must never answer a
 * Rune navigation. The real `public/sw.js` runs in a `vm` sandbox with a
 * stubbed `self`, `caches` and `fetch`.
 */

const SW_SOURCE = readFileSync(resolve(import.meta.dir, '../../public/sw.js'), 'utf8')
const ORIGIN = 'https://troupe.example'

type Handler = (event: object) => void

function loadWorker() {
  const handlers = new Map<string, Handler[]>()
  const store = new Map<string, Response>()
  const keyOf = (input: string | { url: string }) =>
    new URL(typeof input === 'string' ? input : input.url, ORIGIN).href
  const cache = {
    add: async (url: string) => {
      store.set(keyOf(url), new Response('REACT_SHELL'))
    },
    match: async (input: string | { url: string }) => store.get(keyOf(input))?.clone(),
    put: async (input: string | { url: string }, response: Response) => {
      store.set(keyOf(input), response)
    },
    keys: async () => [...store.keys()].map((url) => ({ url })),
    delete: async (input: string | { url: string }) => store.delete(keyOf(input))
  }
  let online = true
  const fetchCalls: string[] = []
  const fetchStub = async (input: unknown): Promise<Response> => {
    const url = typeof input === 'string' ? input : (input as { url: string }).url
    fetchCalls.push(url)
    if (!online) {
      throw new TypeError('offline')
    }
    return new Response(`NETWORK ${url}`)
  }
  runInNewContext(SW_SOURCE, {
    self: {
      addEventListener: (type: string, handler: Handler) => {
        handlers.set(type, [...(handlers.get(type) ?? []), handler])
      },
      location: { origin: ORIGIN },
      clients: { claim: async () => undefined },
      skipWaiting: () => undefined
    },
    caches: {
      open: async () => cache,
      keys: async () => ['termul-pwa-test'],
      delete: async () => true
    },
    fetch: fetchStub,
    URL,
    Response,
    Promise,
    AbortSignal
  })

  const fire = async (type: 'install' | 'activate') => {
    const waits: Promise<unknown>[] = []
    for (const handler of handlers.get(type) ?? []) {
      handler({ waitUntil: (p: Promise<unknown>) => waits.push(p) })
    }
    await Promise.all(waits)
  }

  /** Dispatch a fetch; resolves to the worker's answer, or null when it left the request alone. */
  const navigate = async (path: string, mode = 'navigate'): Promise<Response | null> => {
    let answer: Promise<Response> | null = null
    for (const handler of handlers.get('fetch') ?? []) {
      handler({
        request: { url: `${ORIGIN}${path}`, method: 'GET', mode },
        respondWith: (p: Promise<Response>) => {
          answer = p
        },
        waitUntil: () => undefined
      })
    }
    return answer ? await answer : null
  }

  return {
    fire,
    navigate,
    store,
    fetchCalls,
    goOffline: () => {
      online = false
    }
  }
}

describe('public/sw.js leaves the Rune client to the network', () => {
  it('does not answer /rune/ from cache when offline, even with the React shell cached', async () => {
    const worker = loadWorker()
    await worker.fire('install')
    worker.goOffline()
    expect(await (await worker.navigate('/'))?.text()).toBe('REACT_SHELL')

    for (const path of ['/rune/', '/rune', '/rune/index.html', '/rune/app_bg.wasm']) {
      expect(await worker.navigate(path)).toBeNull()
    }
    // The React shell still covers its own offline navigations.
    expect(await (await worker.navigate('/projects/1'))?.text()).toBe('REACT_SHELL')
  })

  it('does not intercept ?ui= switch navigations', async () => {
    const worker = loadWorker()
    await worker.fire('install')
    for (const path of ['/?ui=rune', '/?ui=react', '/?debug=1&ui=rune']) {
      expect(await worker.navigate(path)).toBeNull()
    }
    worker.goOffline()
    expect(await worker.navigate('/?ui=rune')).toBeNull()
  })

  it('never stores a Rune response', async () => {
    const worker = loadWorker()
    await worker.fire('install')
    const before = [...worker.store.keys()]
    await worker.navigate('/rune/')
    await worker.navigate('/rune/app.js', 'cors')
    expect([...worker.store.keys()]).toEqual(before)
    expect([...worker.store.keys()].some((key) => key.includes('/rune'))).toBe(false)
  })

  it('keeps intercepting React navigations whose path only starts with "rune"', async () => {
    const worker = loadWorker()
    await worker.fire('install')
    worker.goOffline()
    expect(await (await worker.navigate('/runes'))?.text()).toBe('REACT_SHELL')
  })
})
