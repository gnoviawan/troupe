/**
 * Saved remote hosts for the browser client.
 *
 * The store names a host only by its authenticated host identity and keeps
 * address routes beside it. Device credentials and signing keys are not stored
 * here: {@link SavedHost.credentials} is a reference slot for the credential
 * store, never secret material.
 */
import type { AuthHost, Route } from '@shared/types/generated/protocol'
import { normalizeRouteUrl, routeEndpointBase } from './active-remote-route'
import { logFrontendError } from './log-api'
import { openRemoteDb, REMOTE_DB_NAME } from './remote-db'

export { normalizeRouteUrl, routeEndpointBase }

export const SAVED_HOSTS_DB_NAME = REMOTE_DB_NAME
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
  /** True when the user locally renamed this host; preserved across reconnects. */
  customDisplayName?: boolean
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
  /**
   * Store `host` unless a record with its id exists, as one atomic step (one
   * IndexedDB readwrite transaction), and return that existing record or
   * `null` when `host` was stored. Backends without it fall back to a
   * read-then-write that only one tab's mutation queue serializes.
   */
  insertIfAbsent?(host: SavedHost): Promise<unknown | null>
}

const ROUTE_KINDS = new Set<Route['kind']>(['lan', 'tailnet', 'tunnel', 'relay', 'custom'])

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
    (host.customDisplayName === undefined || typeof host.customDisplayName === 'boolean') &&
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
    async insertIfAbsent(host) {
      const existing = hosts.get(host.id)
      if (existing) return clone(existing)
      hosts.set(host.id, clone(host))
      return null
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

async function indexedBackend(): Promise<SavedHostsBackend> {
  await openRemoteDb()
  const transaction = async (mode: IDBTransactionMode) =>
    (await openRemoteDb()).transaction(SAVED_HOSTS_STORE_NAME, mode)
  return {
    async getAll() {
      return requestDone(
        (await transaction('readonly')).objectStore(SAVED_HOSTS_STORE_NAME).getAll()
      )
    },
    async put(host) {
      const tx = await transaction('readwrite')
      tx.objectStore(SAVED_HOSTS_STORE_NAME).put(host)
      await transactionDone(tx)
    },
    async insertIfAbsent(host) {
      // One readwrite transaction: IndexedDB runs overlapping readwrite
      // transactions on a store one at a time, across tabs too, so two tabs
      // cannot both see the id as absent and overwrite each other (#2844 review).
      const tx = await transaction('readwrite')
      const store = tx.objectStore(SAVED_HOSTS_STORE_NAME)
      let existing: unknown = null
      const read = store.get(host.id)
      read.onsuccess = () => {
        existing = read.result ?? null
        if (existing === null) store.put(host)
      }
      await transactionDone(tx)
      return existing
    },
    async delete(id) {
      const tx = await transaction('readwrite')
      tx.objectStore(SAVED_HOSTS_STORE_NAME).delete(id)
      await transactionDone(tx)
    },
    async clear() {
      const tx = await transaction('readwrite')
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

  constructor(private readonly backend: Promise<SavedHostsBackend>) {}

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
      if (existing && existing.publicSpki !== identity.publicSpki)
        throw new HostKeyChanged(identity.id)
      const keepCustomName = existing?.customDisplayName === true
      const host: SavedHost = {
        id: identity.id,
        displayName: keepCustomName ? existing.displayName : identity.displayName,
        ...(keepCustomName ? { customDisplayName: true } : {}),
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

  /**
   * Save a host this device has not saved yet together with one manual route,
   * in a single write, so a failed write never leaves a routeless host behind
   * (#2844 review). A host already saved is returned unchanged with
   * `created: false`: callers that must never alter an existing host rely on that.
   */
  async createHostWithManualRoute(
    identity: AuthHost,
    rawUrl: string,
    kind: Route['kind'],
    now = Date.now()
  ): Promise<{ host: SavedHost; created: boolean } | null> {
    const url = normalizeRouteUrl(rawUrl)
    if (!url) return null
    return this.mutate(async () => {
      const host: SavedHost = {
        id: identity.id,
        displayName: identity.displayName,
        publicSpki: identity.publicSpki,
        routes: [{ url, kind, source: 'manual', firstSeenAt: now, lastSeenAt: now }],
        archived: false
      }
      const backend = await this.backend
      if (backend.insertIfAbsent) {
        const existing = await backend.insertIfAbsent(host)
        if (existing === null) return { host: clone(host), created: true }
        if (isHost(existing)) return { host: clone(this.pruned(existing, now)), created: false }
        // An unreadable record under this id is left alone, never overwritten.
        throw new Error('SavedHostUnreadable')
      }
      const existing = await this.readHost(identity.id, now)
      if (existing) return { host: existing, created: false }
      await this.saveHost(host)
      return { host: clone(host), created: true }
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

  /** Rename a saved host locally on this device. */
  async renameHost(hostId: string, displayName: string): Promise<SavedHost | null> {
    const trimmed = displayName.trim()
    if (!trimmed) return null
    return this.mutate(async () => {
      const host = await this.readHost(hostId, Date.now())
      if (!host) return null
      host.displayName = trimmed
      host.customDisplayName = true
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

  /**
   * Saved computers that came from the Connect server at `connectUrl` and are not in
   * `listed`. Only Connect advertises a relay route, so an advertised one names the server
   * a computer came from. A manual route means the user paired it directly, and it stays.
   * Reads the stored routes, not the pruned ones: an entry left behind for longer than
   * the route TTL still has to be recognized.
   */
  async hostsOffAccount(connectUrl: string, listed: ReadonlySet<string>): Promise<SavedHost[]> {
    const origin = normalizeRouteUrl(connectUrl)
    if (!origin) return []
    return this.mutate(async () => {
      const backend = await this.backend
      return (await backend.getAll())
        .filter(isHost)
        .filter(
          (host) =>
            !listed.has(host.id) &&
            host.routes.some(
              (route) =>
                route.source === 'advertised' && route.kind === 'relay' && route.url === origin
            ) &&
            !host.routes.some((route) => route.source === 'manual')
        )
    })
  }

  async removeHost(hostId: string): Promise<void> {
    return this.mutate(async () => {
      const backend = await this.backend
      await backend.delete(hostId)
    })
  }

  async clear(): Promise<void> {
    return this.mutate(async () => {
      const backend = await this.backend
      await backend.clear()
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
  }
}

export function createSavedHostStore(backend?: SavedHostsBackend): SavedHostsStore {
  return new SavedHostsStore(Promise.resolve(backend ?? memoryBackend()))
}

let sharedStore: SavedHostsStore | null = null

/** Browser-wide saved-host store. Tests get the memory fallback automatically. */
export function savedHostsStore(): SavedHostsStore {
  sharedStore ??= new SavedHostsStore(defaultBackend())
  return sharedStore
}

/** Test seam: every store instance backed by module memory is forgotten. */
export function __resetSavedHostsForTesting(): void {
  sharedStore = null
  fallbackBackend = null
  warnedIndexedFailure = false
}

/** Most recent finite timestamp across routes and network hints, or null. */
export function savedHostLastSeenAt(
  host: Pick<SavedHost, 'routes' | 'networkHints'>
): number | null {
  let latest: number | null = null
  for (const route of host.routes) {
    if (isFiniteTime(route.lastSeenAt) && (latest === null || route.lastSeenAt > latest)) {
      latest = route.lastSeenAt
    }
  }
  for (const hint of host.networkHints ?? []) {
    if (isFiniteTime(hint.lastSuccessAt) && (latest === null || hint.lastSuccessAt > latest)) {
      latest = hint.lastSuccessAt
    }
  }
  return latest
}

export class HostKeyChanged extends Error {
  constructor(readonly hostId: string) {
    super(`Pinned key changed for host ${hostId}; reset and pair again`)
    this.name = 'HostKeyChanged'
  }
}
