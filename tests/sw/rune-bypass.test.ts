import { describe, expect, it } from 'bun:test'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'

/**
 * The service worker keeps the React offline shell (`/`) and the Rune web
 * client (`/rune`, `/rune/*`) isolated and leaves `?ui=` client switches to
 * the network: the server picks the client from `troupe_ui`, and the React
 * offline shell must never answer a Rune navigation. The real `public/sw.js`
 * runs in a `vm` sandbox with a stubbed `self`, `caches` and `fetch`.
 */

const SW_SOURCE = readFileSync(resolve(import.meta.dir, '../../public/sw.js'), 'utf8')
const ORIGIN = 'https://troupe.example'

type Handler = (event: object) => void

function loadWorker(options?: { runeAvailable?: boolean }) {
  const runeAvailable = options?.runeAvailable ?? true
  const handlers = new Map<string, Handler[]>()
  const store = new Map<string, Response>()
  const keyOf = (input: string | { url: string }) =>
    new URL(typeof input === 'string' ? input : input.url, ORIGIN).href
  const cache = {
    add: async (url: string) => {
      if (url === '/rune/' || url.startsWith('/rune/')) {
        if (!runeAvailable) {
          throw new TypeError('rune unavailable')
        }
        store.set(keyOf(url), new Response('RUNE_SHELL'))
        return
      }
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

describe('public/sw.js isolates the Rune client from the React shell', () => {
  it('never falls back to the React shell for /rune/ when offline', async () => {
    const worker = loadWorker({ runeAvailable: false })
    await worker.fire('install')
    worker.goOffline()
    expect(await (await worker.navigate('/'))?.text()).toBe('REACT_SHELL')

    for (const path of ['/rune/', '/rune', '/rune/index.html', '/rune/app_bg.wasm']) {
      const response = await worker.navigate(path)
      expect(response?.type).toBe('error')
    }
    // The React shell still covers its own offline navigations.
    expect(await (await worker.navigate('/projects/1'))?.text()).toBe('REACT_SHELL')
  })

  it('serves the cached Rune shell for /rune/ offline without ever falling back to React', async () => {
    const worker = loadWorker({ runeAvailable: true })
    await worker.fire('install')
    worker.goOffline()
    expect(await (await worker.navigate('/'))?.text()).toBe('REACT_SHELL')
    expect(await (await worker.navigate('/rune/'))?.text()).toBe('RUNE_SHELL')
    expect(await (await worker.navigate('/rune'))?.text()).toBe('RUNE_SHELL')
    expect(await (await worker.navigate('/rune/?host=h1&chat=c1'))?.text()).toBe('RUNE_SHELL')
  })

  it('sends an offline / navigation to /rune/ when the cached shell is a followed redirect', async () => {
    const worker = loadWorker({ runeAvailable: true })
    await worker.fire('install')
    // The server answers `/` with 307 /rune/ now; cache.add('/') stores the
    // followed response, flagged `redirected`. Browsers refuse a redirected
    // response for a navigation, so the worker must send the browser on.
    // The harness clones cached responses; keep the flag on the clone source.
    const redirected: { redirected: boolean; clone: () => unknown } = {
      redirected: true,
      clone: () => redirected
    }
    worker.store.set(`${ORIGIN}/`, redirected as unknown as Response)
    worker.goOffline()
    const response = await worker.navigate('/')
    expect(response?.status).toBe(302)
    expect(response?.headers.get('location')).toBe('/rune/')
  })

  it('sends an offline / navigation to /rune/ when only the Rune shell is cached', async () => {
    const worker = loadWorker({ runeAvailable: true })
    await worker.fire('install')
    worker.store.delete(`${ORIGIN}/`)
    worker.goOffline()
    const response = await worker.navigate('/')
    expect(response?.status).toBe(302)
    expect(response?.headers.get('location')).toBe('/rune/')
  })

  it('keeps the deep-link query minus the client markers on the offline redirect', async () => {
    const worker = loadWorker({ runeAvailable: true })
    await worker.fire('install')
    worker.store.delete(`${ORIGIN}/`)
    worker.goOffline()
    const response = await worker.navigate('/?host=h1&fallback=1&chat=c1')
    expect(response?.status).toBe(302)
    expect(response?.headers.get('location')).toBe('/rune/?host=h1&chat=c1')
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

  it('caches Rune shell and static assets under /rune/ without touching the React shell entry', async () => {
    const worker = loadWorker({ runeAvailable: true })
    await worker.fire('install')
    await worker.navigate('/rune/')
    await worker.navigate('/rune/app.js', 'cors')
    expect(await worker.store.get(`${ORIGIN}/`)?.clone().text()).toBe('REACT_SHELL')
    expect(await worker.store.get(`${ORIGIN}/rune/`)?.clone().text()).toBe(
      `NETWORK ${ORIGIN}/rune/`
    )
    expect(await worker.store.get(`${ORIGIN}/rune/app.js`)?.clone().text()).toBe(
      `NETWORK ${ORIGIN}/rune/app.js`
    )
  })

  it('keeps one version of each hashed Rune side file', async () => {
    const worker = loadWorker()
    await worker.navigate('/rune/app.js', 'cors')
    await worker.navigate('/rune/mermaid.aaaaaaaaaaaa.wasm', 'cors')
    await worker.navigate('/rune/highlights.wasm', 'cors')
    await worker.navigate('/rune/highlights.aaaaaaaaaaaa.wasm', 'cors')
    await worker.navigate('/rune/highlights.bbbbbbbbbbbb.wasm', 'cors')
    await Bun.sleep(0)
    expect([...worker.store.keys()].filter((key) => key.includes('/rune/')).sort()).toEqual([
      `${ORIGIN}/rune/app.js`,
      `${ORIGIN}/rune/highlights.bbbbbbbbbbbb.wasm`,
      `${ORIGIN}/rune/mermaid.aaaaaaaaaaaa.wasm`
    ])
  })

  it('keeps intercepting React navigations whose path only starts with "rune"', async () => {
    const worker = loadWorker()
    await worker.fire('install')
    worker.goOffline()
    expect(await (await worker.navigate('/runes'))?.text()).toBe('REACT_SHELL')
  })
})
