/**
 * Saved remote hosts for the browser client.
 *
 * The store names a host only by its authenticated host identity and keeps
 * address routes beside it. Device credentials and signing keys are not stored
 * here: {@link SavedHost.credentials} is a reference slot for the credential
 * store, never secret material.
 */
import type { AuthHost, Route } from '@shared/types/generated/protocol'
import { logFrontendError } from './log-api'

export const SAVED_HOSTS_DB_NAME = 'troupe-remote-v1'
export const SAVED_HOSTS_STORE_NAME = 'hosts'
export const ADVERTISED_ROUTE_TTL_MS = 7 * 24 * 60 * 60 * 1000
export const NETWORK_HINT_TTL_MS = 30 * 24 * 60 * 60 * 1000
export const NETWORK_HINT_LIMIT = 16

export type SavedRouteSource = Route['source'] | 'manual'

export interface SavedHostRoute extends Omit<Route, 'source'> {
  source: SavedRouteSource
  /** Epoch ms when this client first learned the route. */
  firstSeenAt: number
  /** Epoch ms when the host last advertised it (manual routes: when added). */
  lastSeenAt: number
}

/** A reference to credential material owned by the credential store. */
export interface SavedHostCredentialSlot {
  /** Opaque key in the credential store; never the credential itself. */
  credentialRef?: string
}

export interface RouteNetworkHint {
  /** Browser network identity epoch (session-scoped) the success belongs to. */
  epoch: number
  /** Normalized base URL of the route that authenticated. */
  routeUrl: string
  lastSuccessAt: number
}

export interface SavedHost {
  id: string
  displayName: string
  publicSpki: string
  routes: SavedHostRoute[]
  archived: boolean
  credentials?: SavedHostCredentialSlot
  networkHints?: RouteNetworkHint[]
}

export interface SavedHostsBackend {
  getAll(): Promise<unknown[]>
  put(host: SavedHost): Promise<void>
  delete(id: string): Promise<void>
  clear(): Promise<void>
}

const ROUTE_KINDS = new Set<Route['kind']>(['lan', 'tailnet', 'tunnel', 'custom'])

/** Canonical base URL used for route identity: scheme + host + effective port. */
export function normalizeRouteUrl(raw: string): string | null {
  try {
    const url = new URL(raw)
    if (url.protocol === 'ws:') url.protocol = 'http:'
    else if (url.protocol === 'wss:') url.protocol = 'https:'
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null
    if (url.username || url.password) return null
    return url.origin
  } catch {
    return null
  }
}

function isFiniteTime(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

function normalizeRoute(route: Route, now: number): SavedHostRoute | null {
  const url = normalizeRouteUrl(route.url)
  if (!url || !ROUTE_KINDS.has(route.kind)) return null
  return { url, kind: route.kind, source: 'advertised', firstSeenAt: now, lastSeenAt: now }
}

function isSavedRoute(value: unknown): value is SavedHostRoute {
  if (!value || typeof value !== 'object') return false
  const route = value as Record<string, unknown>
  return (
    typeof route.url === 'string' &&
    normalizeRouteUrl(route.url) === route.url &&
    ROUTE_KINDS.has(route.kind as Route['kind']) &&
    (route.source === 'advertised' || route.source === 'manual') &&
    isFiniteTime(route.firstSeenAt) &&
    isFiniteTime(route.lastSeenAt)
  )
}

function isNetworkHint(value: unknown): value is RouteNetworkHint {
  if (!value || typeof value !== 'object') return false
  const hint = value as Record<string, unknown>
  return (
    Number.isFinite(hint.epoch) &&
    typeof hint.routeUrl === 'string' &&
    isFiniteTime(hint.lastSuccessAt)
  )
}

function isHost(value: unknown): value is SavedHost {
  if (!value || typeof value !== 'object') return false
  const host = value as Record<string, unknown>
  return (
    typeof host.id === 'string' &&
    host.id.length > 0 &&
    typeof host.displayName === 'string' &&
    typeof host.publicSpki === 'string' &&
    Array.isArray(host.routes) &&
    host.routes.every(isSavedRoute) &&
    typeof host.archived === 'boolean' &&
    (host.networkHints === undefined ||
      (Array.isArray(host.networkHints) && host.networkHints.every(isNetworkHint)))
  )
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}

/** Merge route advertisements into an existing ordered route list. */
export function mergeAdvertisedRoutes(
  existing: readonly SavedHostRoute[],
  advertised: readonly Route[],
  now: number
): SavedHostRoute[] {
  const incoming = new Map<string, SavedHostRoute>()
  for (const route of advertised) {
    const normalized = normalizeRoute(route, now)
    if (normalized) incoming.set(normalized.url, normalized)
  }

  const merged: SavedHostRoute[] = []
  const seen = new Set<string>()
  for (const route of existing) {
    const url = normalizeRouteUrl(route.url)
    if (!url || seen.has(url)) continue
    seen.add(url)
    const advertisedRoute = incoming.get(url)
    if (advertisedRoute) {
      merged.push({
        ...route,
        url,
        kind: advertisedRoute.kind,
        lastSeenAt: now
      })
      continue
    }
    if (route.source === 'advertised' && now - route.lastSeenAt > ADVERTISED_ROUTE_TTL_MS) continue
    merged.push({ ...route, url })
  }

  for (const route of incoming.values()) {
    if (!seen.has(route.url)) merged.push(route)
  }
  return merged
}

function pruneHints(
  hints: readonly RouteNetworkHint[] | undefined,
  now: number
): RouteNetworkHint[] {
  const fresh = (hints ?? []).filter(
    (hint): hint is RouteNetworkHint =>
      isNetworkHint(hint) && now - hint.lastSuccessAt <= NETWORK_HINT_TTL_MS
  )
  fresh.sort((a, b) => b.lastSuccessAt - a.lastSuccessAt)
  return fresh.slice(0, NETWORK_HINT_LIMIT)
}

function memoryBackend(): SavedHostsBackend {
  const hosts = new Map<string, SavedHost>()
  return {
    async getAll() {
      return [...hosts.values()].map((host) => clone(host))
    },
    async put(host) {
      hosts.set(host.id, clone(host))
    },
    async delete(id) {
      hosts.delete(id)
    },
    async clear() {
      hosts.clear()
    }
  }
}

function requestDone<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error ?? new Error('IndexedDB request failed'))
  })
}

function transactionDone(transaction: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve()
    transaction.onerror = () =>
      reject(transaction.error ?? new Error('IndexedDB transaction failed'))
    transaction.onabort = () =>
      reject(transaction.error ?? new Error('IndexedDB transaction aborted'))
  })
}

async function openDatabase(): Promise<IDBDatabase> {
  const request = indexedDB.open(SAVED_HOSTS_DB_NAME, 1)
  request.onupgradeneeded = () => {
    const db = request.result
    if (!db.objectStoreNames.contains(SAVED_HOSTS_STORE_NAME)) {
      db.createObjectStore(SAVED_HOSTS_STORE_NAME, { keyPath: 'id' })
    }
  }
  return requestDone(request)
}

async function indexedBackend(): Promise<SavedHostsBackend> {
  const db = await openDatabase()
  const transaction = (mode: IDBTransactionMode) => db.transaction(SAVED_HOSTS_STORE_NAME, mode)
  return {
    async getAll() {
      return requestDone(transaction('readonly').objectStore(SAVED_HOSTS_STORE_NAME).getAll())
    },
    async put(host) {
      const tx = transaction('readwrite')
      tx.objectStore(SAVED_HOSTS_STORE_NAME).put(host)
      await transactionDone(tx)
    },
    async delete(id) {
      const tx = transaction('readwrite')
      tx.objectStore(SAVED_HOSTS_STORE_NAME).delete(id)
      await transactionDone(tx)
    },
    async clear() {
      const tx = transaction('readwrite')
      tx.objectStore(SAVED_HOSTS_STORE_NAME).clear()
      await transactionDone(tx)
    }
  }
}

let fallbackBackend: SavedHostsBackend | null = null
let warnedIndexedFailure = false

async function defaultBackend(): Promise<SavedHostsBackend> {
  if (typeof indexedDB === 'undefined') {
    fallbackBackend ??= memoryBackend()
    return fallbackBackend
  }
  try {
    return await indexedBackend()
  } catch (error) {
    if (!warnedIndexedFailure) {
      warnedIndexedFailure = true
      void logFrontendError({
        level: 'warn',
        source: 'saved-hosts',
        message: `IndexedDB unavailable; saved hosts are kept in memory for this page: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    }
    fallbackBackend ??= memoryBackend()
    return fallbackBackend
  }
}

export class SavedHostsStore {
  private mutationQueue: Promise<unknown> = Promise.resolve()

  constructor(
    private readonly backend: Promise<SavedHostsBackend>,
    private readonly shared = false
  ) {}

  /** Serialize read-modify-write host mutations for one store instance. */
  private mutate<T>(operation: () => Promise<T>): Promise<T> {
    const run = this.mutationQueue.then(operation)
    this.mutationQueue = run.then(
      () => undefined,
      () => undefined
    )
    return run
  }

  private async readHosts(now: number): Promise<SavedHost[]> {
    const backend = await this.backend
    const hosts = (await backend.getAll()).filter(isHost).map((host) => this.pruned(host, now))
    return clone(hosts)
  }

  private async readHost(id: string, now: number): Promise<SavedHost | null> {
    return (await this.readHosts(now)).find((host) => host.id === id) ?? null
  }

  async listHosts(now = Date.now()): Promise<SavedHost[]> {
    return this.mutate(() => this.readHosts(now))
  }

  async getHost(id: string, now = Date.now()): Promise<SavedHost | null> {
    return this.mutate(() => this.readHost(id, now))
  }

  /** Create or refresh a host from an authenticated host identity. */
  async upsertHost(
    identity: AuthHost,
    advertised: readonly Route[] = [],
    now = Date.now()
  ): Promise<SavedHost> {
    return this.mutate(async () => {
      const existing = await this.readHost(identity.id, now)
      const host: SavedHost = {
        id: identity.id,
        displayName: identity.displayName,
        publicSpki: identity.publicSpki,
        routes: mergeAdvertisedRoutes(existing?.routes ?? [], advertised, now),
        archived: existing?.archived ?? false,
        ...(existing?.credentials ? { credentials: existing.credentials } : {}),
        ...(existing?.networkHints ? { networkHints: existing.networkHints } : {})
      }
      await this.saveHost(host)
      return clone(host)
    })
  }

  /** Merge one `routes.changed` set for a host already pinned by identity. */
  async mergeRoutes(
    hostId: string,
    advertised: readonly Route[],
    now = Date.now()
  ): Promise<SavedHost | null> {
    return this.mutate(async () => {
      const host = await this.readHost(hostId, now)
      if (!host) return null
      host.routes = mergeAdvertisedRoutes(host.routes, advertised, now)
      await this.saveHost(host)
      return clone(host)
    })
  }

  /** Add or refresh a caller-supplied route. Manual routes never expire. */
  async addManualRoute(
    hostId: string,
    rawUrl: string,
    kind: Route['kind'] = 'custom',
    now = Date.now()
  ): Promise<SavedHost | null> {
    const url = normalizeRouteUrl(rawUrl)
    if (!url) return null
    return this.mutate(async () => {
      const host = await this.readHost(hostId, now)
      if (!host) return null
      const index = host.routes.findIndex((route) => route.url === url)
      const manual: SavedHostRoute = {
        url,
        kind,
        source: 'manual',
        firstSeenAt: index >= 0 ? host.routes[index].firstSeenAt : now,
        lastSeenAt: now
      }
      if (index >= 0) host.routes[index] = manual
      else host.routes.push(manual)
      await this.saveHost(host)
      return clone(host)
    })
  }

  async setArchived(hostId: string, archived: boolean): Promise<SavedHost | null> {
    return this.mutate(async () => {
      const host = await this.readHost(hostId, Date.now())
      if (!host) return null
      host.archived = archived
      await this.saveHost(host)
      return clone(host)
    })
  }

  /** Remember which route authenticated on this connectivity epoch. */
  async recordRouteSuccess(
    hostId: string,
    rawUrl: string,
    epoch: number,
    now = Date.now()
  ): Promise<SavedHost | null> {
    const url = normalizeRouteUrl(rawUrl)
    if (!url) return null
    return this.mutate(async () => {
      const host = await this.readHost(hostId, now)
      if (!host) return null
      const hints = pruneHints(host.networkHints, now).filter(
        (hint) => !(hint.epoch === epoch && hint.routeUrl === url)
      )
      hints.unshift({ epoch, routeUrl: url, lastSuccessAt: now })
      host.networkHints = pruneHints(hints, now)
      await this.saveHost(host)
      return clone(host)
    })
  }

  async removeHost(hostId: string): Promise<void> {
    return this.mutate(async () => {
      const backend = await this.backend
      await backend.delete(hostId)
      if (this.shared) removeSharedHostCacheEntry(hostId)
    })
  }

  async clear(): Promise<void> {
    return this.mutate(async () => {
      const backend = await this.backend
      await backend.clear()
      if (this.shared) replaceSharedHostCache([])
    })
  }

  private pruned(host: SavedHost, now: number): SavedHost {
    return {
      ...host,
      routes: mergeAdvertisedRoutes(host.routes, [], now),
      networkHints: pruneHints(host.networkHints, now)
    }
  }

  private async saveHost(host: SavedHost): Promise<void> {
    const backend = await this.backend
    await backend.put(host)
    if (this.shared) upsertSharedHostCacheEntry(host)
  }
}

const SHARED_HOST_CACHE_STORAGE_KEY = 'troupe.remote.savedHostsCache.v1'

function hasIndexedDb(): boolean {
  try {
    return typeof indexedDB !== 'undefined'
  } catch {
    return false
  }
}

function readInitialSharedHostCache(): SavedHost[] | null {
  try {
    if (!hasIndexedDb()) {
      // The memory fallback is empty for a fresh page; tests still get a cache
      // write-through once they save a host.
      if (typeof localStorage === 'undefined') return []
    }
    if (typeof localStorage === 'undefined') return null
    const raw = localStorage.getItem(SHARED_HOST_CACHE_STORAGE_KEY)
    if (!raw) return hasIndexedDb() ? null : []
    const parsed = JSON.parse(raw) as unknown
    return Array.isArray(parsed) ? parsed.filter(isHost).map((host) => clone(host)) : []
  } catch {
    return hasIndexedDb() ? null : []
  }
}

let sharedHostCache: SavedHost[] | null = readInitialSharedHostCache()
let sharedHostCacheLoad: Promise<void> | null = null
let sharedHostCacheVersion = 0

function persistSharedHostCache(): void {
  sharedHostCacheVersion += 1
  if (typeof localStorage === 'undefined') return
  try {
    localStorage.setItem(SHARED_HOST_CACHE_STORAGE_KEY, JSON.stringify(sharedHostCache ?? []))
  } catch {
    // Never leave an older mirror on disk looking complete after a failed
    // write; the next page must warm from authoritative IndexedDB instead.
    try {
      localStorage.removeItem(SHARED_HOST_CACHE_STORAGE_KEY)
    } catch {
      // Storage removal can be blocked too; IndexedDB remains authoritative.
    }
  }
}

function replaceSharedHostCache(hosts: readonly SavedHost[]): void {
  sharedHostCache = clone([...hosts])
  persistSharedHostCache()
}

function upsertSharedHostCacheEntry(host: SavedHost): void {
  if (sharedHostCache === null) {
    // A cold cache is incomplete: writing only this host would hide the hosts
    // already in IndexedDB. Invalidate any snapshot load that began before
    // this write, then warm the complete snapshot instead.
    sharedHostCacheVersion += 1
    warmSharedHostCache()
    return
  }
  const current = sharedHostCache
  const index = current.findIndex((entry) => entry.id === host.id)
  const next = current.slice()
  if (index >= 0) next[index] = clone(host)
  else next.push(clone(host))
  sharedHostCache = next
  persistSharedHostCache()
}

function removeSharedHostCacheEntry(hostId: string): void {
  if (sharedHostCache === null) {
    sharedHostCacheVersion += 1
    warmSharedHostCache()
    return
  }
  sharedHostCache = sharedHostCache.filter((host) => host.id !== hostId)
  persistSharedHostCache()
}

/**
 * Synchronous non-secret snapshot used at socket creation time. IndexedDB is
 * authoritative; Web Storage is only a write-through mirror so a reload can
 * make its first route choice synchronously. A cold or blocked mirror keeps
 * the historical page-origin behavior rather than delaying unpaired clients.
 */
function warmSharedHostCache(): void {
  if (sharedHostCacheLoad) return
  const loadVersion = sharedHostCacheVersion
  let stale = false
  sharedHostCacheLoad = savedHostsStore()
    .listHosts()
    .then((hosts) => {
      // A write that completed while IndexedDB was being read is newer than
      // that read; never replace the write-through cache with stale data.
      if (loadVersion === sharedHostCacheVersion) replaceSharedHostCache(hosts)
      else stale = true
    })
    .catch(() => {
      // The store itself logs IndexedDB fallback; a failed warm simply means
      // the next connect tries the authoritative store again.
    })
    .finally(() => {
      sharedHostCacheLoad = null
      if (stale) warmSharedHostCache()
    })
}

export function peekSavedHosts(): SavedHost[] {
  if (sharedHostCache !== null) {
    const now = Date.now()
    return clone(
      sharedHostCache.map((host) => ({
        ...host,
        routes: mergeAdvertisedRoutes(host.routes, [], now),
        networkHints: pruneHints(host.networkHints, now)
      }))
    )
  }
  warmSharedHostCache()
  return []
}

export function createSavedHostStore(backend?: SavedHostsBackend): SavedHostsStore {
  return new SavedHostsStore(Promise.resolve(backend ?? memoryBackend()))
}

let sharedStore: SavedHostsStore | null = null

/** Browser-wide saved-host store. Tests get the memory fallback automatically. */
export function savedHostsStore(): SavedHostsStore {
  sharedStore ??= new SavedHostsStore(defaultBackend(), true)
  return sharedStore
}

/** Test seam: every store instance backed by module memory is forgotten. */
export function __resetSavedHostsForTesting(): void {
  sharedStore = null
  fallbackBackend = null
  sharedHostCache = typeof indexedDB === 'undefined' ? [] : null
  if (typeof localStorage !== 'undefined') {
    try {
      localStorage.removeItem(SHARED_HOST_CACHE_STORAGE_KEY)
    } catch {
      // Test cleanup is best-effort when storage itself is blocked.
    }
  }
  sharedHostCacheLoad = null
  warnedIndexedFailure = false
}
