import type { AuthHost, Route } from '@shared/types/generated/protocol'
import { beforeEach, describe, expect, it } from 'vitest'
import {
  __resetSavedHostsForTesting,
  ADVERTISED_ROUTE_TTL_MS,
  createSavedHostStore,
  mergeAdvertisedRoutes,
  NETWORK_HINT_LIMIT,
  normalizeRouteUrl,
  type SavedHost,
  type SavedHostRoute,
  type SavedHostsBackend
} from './saved-hosts'

const host: AuthHost = {
  id: 'host-1',
  displayName: 'Home box',
  publicSpki: 'spki-1',
  generation: 1
}

function route(url: string, kind: Route['kind'] = 'lan'): Route {
  return { url, kind, source: 'advertised' }
}

function memoryBackend(): SavedHostsBackend & { hosts: Map<string, SavedHost> } {
  const hosts = new Map<string, SavedHost>()
  return {
    hosts,
    async getAll() {
      return [...hosts.values()].map((value) => JSON.parse(JSON.stringify(value)) as SavedHost)
    },
    async put(value) {
      hosts.set(value.id, JSON.parse(JSON.stringify(value)) as SavedHost)
    },
    async delete(id) {
      hosts.delete(id)
    },
    async clear() {
      hosts.clear()
    }
  }
}

describe('saved hosts', () => {
  beforeEach(() => {
    __resetSavedHostsForTesting()
  })

  it('normalizes route base URLs literally', () => {
    expect(normalizeRouteUrl('HTTP://EXAMPLE.COM:80/path?q=1#frag')).toBe('http://example.com')
    expect(normalizeRouteUrl('https://EXAMPLE.COM:443/lan')).toBe('https://example.com')
    expect(normalizeRouteUrl('ws://192.168.1.20:8080/ws')).toBe('http://192.168.1.20:8080')
    expect(normalizeRouteUrl('wss://host.example.com:444/ws')).toBe('https://host.example.com:444')
    expect(normalizeRouteUrl('https://user:secret@example.com')).toBeNull()
    expect(normalizeRouteUrl('not a url')).toBeNull()
  })

  it('persists hosts keyed by host id and refreshes identity fields', async () => {
    const backend = memoryBackend()
    const store = createSavedHostStore(backend)

    await store.upsertHost(host, [route('http://192.168.1.20:8080')], 1_000)
    await store.upsertHost({ ...host, displayName: 'Renamed' }, [], 2_000)

    expect(backend.hosts.size).toBe(1)
    expect(await store.getHost('host-1', 2_000)).toMatchObject({
      id: 'host-1',
      displayName: 'Renamed',
      publicSpki: 'spki-1',
      archived: false
    })
    expect((await store.getHost('host-1', 2_000))?.routes).toHaveLength(1)
  })

  it('merges advertised routes by normalized URL, keeps manual routes, and expires unseen advertisements after 7 days', async () => {
    const store = createSavedHostStore(memoryBackend())
    await store.upsertHost(
      host,
      [route('http://192.168.1.20:8080'), route('https://tunnel.example.com', 'tunnel')],
      10_000
    )
    await store.addManualRoute('host-1', 'https://custom.example.com:8443', 'custom', 11_000)

    const merged = await store.mergeRoutes(
      'host-1',
      [route('HTTP://192.168.1.20:8080/path', 'lan')].filter(
        (r) => normalizeRouteUrl(r.url) !== null
      ),
      20_000
    )
    expect(merged?.routes.map((r) => r.url)).toEqual([
      'http://192.168.1.20:8080',
      'https://tunnel.example.com',
      'https://custom.example.com:8443'
    ])

    expect(merged?.routes.find((r) => r.url === 'http://192.168.1.20:8080')?.lastSeenAt).toBe(
      20_000
    )

    const unchanged = await store.mergeRoutes('host-1', [], 20_000 + ADVERTISED_ROUTE_TTL_MS)
    expect(unchanged?.routes.map((r) => `${r.source}:${r.url}`)).toEqual([
      'advertised:http://192.168.1.20:8080',
      'manual:https://custom.example.com:8443'
    ])

    const expired = await store.mergeRoutes('host-1', [], 20_000 + ADVERTISED_ROUTE_TTL_MS + 1)
    expect(expired?.routes.map((r) => `${r.source}:${r.url}`)).toEqual([
      'manual:https://custom.example.com:8443'
    ])
  })

  it('deduplicates normalized advertised URLs and refreshes their lastSeenAt in place', () => {
    const existing: SavedHostRoute[] = [
      {
        url: 'http://192.168.1.20:8080',
        kind: 'lan',
        source: 'advertised',
        firstSeenAt: 1,
        lastSeenAt: 1
      }
    ]
    const merged = mergeAdvertisedRoutes(
      existing,
      [route('http://192.168.1.20:8080/'), route('ws://192.168.1.20:8080/ws')],
      50
    )
    expect(merged).toEqual([
      {
        url: 'http://192.168.1.20:8080',
        kind: 'lan',
        source: 'advertised',
        firstSeenAt: 1,
        lastSeenAt: 50
      }
    ])
  })

  it('keeps at most 16 network hints and prefers the newest success', async () => {
    const store = createSavedHostStore(memoryBackend())
    await store.upsertHost(host, [], 1)
    for (let index = 0; index < NETWORK_HINT_LIMIT + 2; index++) {
      await store.recordRouteSuccess('host-1', `http://192.168.1.${index}:8080`, 7, 100 + index)
    }

    const saved = await store.getHost('host-1', 118)
    expect(saved?.networkHints).toHaveLength(16)
    expect(saved?.networkHints?.[0]).toEqual({
      epoch: 7,
      routeUrl: 'http://192.168.1.17:8080',
      lastSuccessAt: 117
    })
    expect(saved?.networkHints?.some((hint) => hint.routeUrl === 'http://192.168.1.0:8080')).toBe(
      false
    )
  })

  it('serializes concurrent route and network-hint mutations for one host', async () => {
    const store = createSavedHostStore(memoryBackend())
    await store.upsertHost(host, [route('http://192.168.1.20:8080')], 1_000)

    await Promise.all([
      store.recordRouteSuccess('host-1', 'http://192.168.1.20:8080', 7, 2_000),
      store.mergeRoutes('host-1', [route('https://tunnel.example.com', 'tunnel')], 2_000)
    ])

    const saved = await store.getHost('host-1', 2_000)
    expect(saved?.routes.map((r) => r.url)).toContain('https://tunnel.example.com')
    expect(saved?.networkHints).toEqual([
      { epoch: 7, routeUrl: 'http://192.168.1.20:8080', lastSuccessAt: 2_000 }
    ])
  })
})

it('rejects a changed pinned key without changing the saved host', async () => {
  const store = createSavedHostStore(memoryBackend())
  await store.upsertHost(host)
  const original = await store.getHost(host.id)
  await expect(store.upsertHost({ ...host, publicSpki: 'new-key' })).rejects.toMatchObject({
    name: 'HostKeyChanged'
  })
  expect(await store.getHost(host.id)).toEqual(original)
})
