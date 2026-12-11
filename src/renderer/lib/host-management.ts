import { clearDeviceCredential } from './device-credential-store'
import { hostKey } from './host-context'
import { logFrontendError } from './log-api'
import { offlineChatCache } from './offline-chat-cache'
import {
  ConnectivityEpoch,
  lastSuccessfulRouteUrl,
  type RouteProbe,
  raceRoutes
} from './route-racer'
import {
  type SavedHost,
  type SavedHostRoute,
  type SavedHostsStore,
  savedHostsStore
} from './saved-hosts'

export const LOCAL_HOST_ID = 'local'
export const LOCAL_HOST_LABEL = 'This computer'
export const OFFLINE_SAVED_CHATS_LABEL = 'Offline - showing saved chats'
export const DESKTOP_LOCAL_ONLY_NOTE =
  'This window always shows This computer. Saved remote hosts open in your browser (sign in there if prompted).'

export interface OfflineCachedMessage {
  role: 'user' | 'agent'
  content: string
}

export interface OfflineCachedChatSummary {
  chatId: string
  title: string
  updatedAt: number | null
  messageCount: number
  preview: string
  messages: OfflineCachedMessage[]
}

export type HostRemovalStep = 'chats' | 'credential' | 'storage' | 'host'

export class HostRemovalError extends Error {
  constructor(
    readonly step: HostRemovalStep,
    message: string,
    readonly cause?: unknown
  ) {
    super(message)
    this.name = 'HostRemovalError'
  }
}

export interface RemoveHostDeps {
  hostsStore?: SavedHostsStore
  chatCache?: Pick<typeof offlineChatCache, 'deleteHost'>
  clearCredential?: (hostId: string) => Promise<void>
  localStorageRef?: Storage | null
  sessionStorageRef?: Storage | null
}

function defaultStorage(kind: 'localStorage' | 'sessionStorage'): Storage | null {
  try {
    return typeof window === 'undefined' ? null : window[kind]
  } catch {
    return null
  }
}

/**
 * Remove only the storage keys namespaced to `hostId` from localStorage and
 * sessionStorage. Never touches un-namespaced local data or other hosts' keys.
 * When `strict` is true, storage errors throw instead of being swallowed.
 */
export function clearHostNamespacedStorage(
  hostId: string,
  storages?: { local?: Storage | null; session?: Storage | null },
  options: { strict?: boolean } = {}
): void {
  if (!hostId || hostId === LOCAL_HOST_ID) return
  const prefix = hostKey('', hostId)
  const local = storages?.local !== undefined ? storages.local : defaultStorage('localStorage')
  const session =
    storages?.session !== undefined ? storages.session : defaultStorage('sessionStorage')

  for (const storage of [local, session]) {
    if (!storage) continue
    try {
      const keysToRemove: string[] = []
      for (let i = 0; i < storage.length; i += 1) {
        const key = storage.key(i)
        if (key?.startsWith(prefix)) keysToRemove.push(key)
      }
      for (const key of keysToRemove) storage.removeItem(key)
    } catch (error) {
      if (options.strict) {
        throw new HostRemovalError(
          'storage',
          'Could not clear local browser storage for this host. The host was kept so you can try again.',
          error
        )
      }
    }
  }

  if (session) {
    try {
      if (session.getItem('troupe.activeHostId') === hostId) {
        session.removeItem('troupe.activeHostId')
      }
    } catch (error) {
      if (options.strict) {
        throw new HostRemovalError(
          'storage',
          'Could not clear active host selection from session storage. The host was kept so you can try again.',
          error
        )
      }
    }
  }
}

/**
 * Remove a saved host's cached chats, device credential, namespaced storage,
 * and finally its saved host record. Deletes the host record LAST so a failed
 * cleanup never leaves orphaned credentials/chats behind a "removed" host.
 */
export async function removeSavedHostData(
  hostId: string,
  deps: RemoveHostDeps = {}
): Promise<void> {
  if (!hostId || hostId === LOCAL_HOST_ID) return
  const store = deps.hostsStore ?? savedHostsStore()
  const cache = deps.chatCache ?? offlineChatCache
  const clearCred = deps.clearCredential ?? clearDeviceCredential

  try {
    await cache.deleteHost(hostId)
  } catch (error) {
    void logFrontendError({
      level: 'warn',
      source: 'host-management',
      message: `Failed to delete cached chats while removing host: ${
        error instanceof Error ? error.message : String(error)
      }`
    })
    throw new HostRemovalError(
      'chats',
      'Could not remove cached chats for this host. The host was kept so you can try again.',
      error
    )
  }

  const skipDefaultCredWithoutIdb =
    deps.clearCredential === undefined && typeof indexedDB === 'undefined'
  if (!skipDefaultCredWithoutIdb) {
    try {
      await clearCred(hostId)
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'host-management',
        message: `Failed to clear device credential while removing host: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
      throw new HostRemovalError(
        'credential',
        'Could not remove the device credential for this host. The host was kept so you can try again.',
        error
      )
    }
  }

  clearHostNamespacedStorage(
    hostId,
    {
      local: 'localStorageRef' in deps ? deps.localStorageRef : undefined,
      session: 'sessionStorageRef' in deps ? deps.sessionStorageRef : undefined
    },
    { strict: true }
  )

  try {
    await store.removeHost(hostId)
  } catch (error) {
    void logFrontendError({
      level: 'warn',
      source: 'host-management',
      message: `Failed to delete saved host record: ${
        error instanceof Error ? error.message : String(error)
      }`
    })
    throw new HostRemovalError('host', 'Could not delete the saved host record. Try again.', error)
  }

  void logFrontendError({
    level: 'info',
    source: 'host-management',
    message: 'Removed saved host and its local cache'
  })
}

function extractBlockText(block: unknown): string {
  if (!block || typeof block !== 'object') return ''
  const item = block as Record<string, unknown>
  if (typeof item.text === 'string' && item.text.trim()) return item.text.trim()
  if (item.type === 'resource_link' && typeof item.name === 'string' && item.name.trim()) {
    return item.name.trim()
  }
  if (item.type === 'resource' && item.resource && typeof item.resource === 'object') {
    const resource = item.resource as Record<string, unknown>
    if (typeof resource.text === 'string' && resource.text.trim()) return resource.text.trim()
  }
  return ''
}

function extractMessageText(message: Record<string, unknown>): string {
  // Real cached ChatMessage records store ContentBlock[] under `blocks`.
  if (Array.isArray(message.blocks)) {
    const parts = message.blocks.map(extractBlockText).filter(Boolean)
    return parts.join('\n').trim()
  }
  // Legacy fallback for synthetic/older records carrying `content`.
  const content = message.content
  if (typeof content === 'string') return content.trim()
  if (Array.isArray(content)) {
    return content.map(extractBlockText).filter(Boolean).join('\n').trim()
  }
  return ''
}

export function extractOfflineChatSummary(
  chatId: string,
  payload: unknown,
  accessed: number
): OfflineCachedChatSummary {
  const record = payload && typeof payload === 'object' ? (payload as Record<string, unknown>) : {}
  const metadata =
    record.metadata && typeof record.metadata === 'object'
      ? (record.metadata as Record<string, unknown>)
      : {}
  const rawTitle = typeof metadata.title === 'string' ? metadata.title.trim() : ''
  const updatedAt =
    typeof metadata.lastActivityAt === 'number' && Number.isFinite(metadata.lastActivityAt)
      ? metadata.lastActivityAt
      : typeof metadata.updatedAt === 'number' && Number.isFinite(metadata.updatedAt)
        ? metadata.updatedAt
        : Number.isFinite(accessed)
          ? accessed
          : null

  const messages: OfflineCachedMessage[] = []
  if (Array.isArray(record.messages)) {
    for (const item of record.messages) {
      if (!item || typeof item !== 'object') continue
      const msg = item as Record<string, unknown>
      if (msg.handoffBoundary === true) continue
      // Skip internal 'thought' blocks so the offline transcript shows user and agent turns.
      if (msg.role === 'thought') continue
      const role: OfflineCachedMessage['role'] | null =
        msg.role === 'user'
          ? 'user'
          : msg.role === 'agent' || msg.role === 'assistant'
            ? 'agent'
            : null
      if (!role) continue
      const content = extractMessageText(msg)
      if (!content) continue
      messages.push({ role, content })
    }
  }

  const lastMessage = messages.at(-1)?.content ?? ''
  return {
    chatId,
    title: rawTitle || chatId,
    updatedAt,
    messageCount: messages.length,
    preview: lastMessage,
    messages
  }
}

export async function loadOfflineHostChats(
  hostId: string,
  cache: Pick<typeof offlineChatCache, 'listHost'> = offlineChatCache
): Promise<OfflineCachedChatSummary[]> {
  if (!hostId || hostId === LOCAL_HOST_ID) return []
  const rows = await cache.listHost(hostId)
  return rows.map((row) => extractOfflineChatSummary(row.chatId, row.payload, row.accessed))
}

/** Validate a pasted host or pairing URL before navigating to it. */
export function parseConnectHostUrl(raw: string): string | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  try {
    const parsed = new URL(trimmed)
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null
    if (parsed.username || parsed.password) return null
    return parsed.href
  } catch {
    return null
  }
}

let desktopEpoch: ConnectivityEpoch | null = null
function currentDesktopEpoch(): number {
  desktopEpoch ??= new ConnectivityEpoch()
  return desktopEpoch.current
}

async function probeRouteHealth(
  route: SavedHostRoute,
  signal: AbortSignal,
  host: Pick<SavedHost, 'id' | 'publicSpki'>
): Promise<{ hostId: string; connection: string }> {
  if (typeof fetch !== 'function') throw new Error('fetch unavailable')
  const res = await fetch(`${route.url}/health`, {
    method: 'GET',
    cache: 'no-store',
    signal
  })
  if (!res.ok) throw new Error(`route health returned ${res.status}`)
  // A host that reports a DIFFERENT id (or an explicit null) must never win:
  // stale DNS or a repurposed port forward must not open in the browser as if
  // it were the saved host (#2380 v1a). A JSON OBJECT with no `hostId` key at
  // all is a legacy host that predates the field — accept it like a matching
  // id. A non-JSON 200 (or a JSON scalar/array) is not a troupe answer at all
  // — every troupe-server, legacy included, answered a JSON object — so it
  // must not be accepted as "legacy" (#2380 v1a).
  const body = (await res.json().catch(() => null)) as unknown
  const record =
    body !== null && typeof body === 'object' && !Array.isArray(body)
      ? (body as Record<string, unknown>)
      : null
  const hostId =
    record === null
      ? ''
      : !('hostId' in record)
        ? host.id
        : typeof record.hostId === 'string'
          ? record.hostId
          : ''
  return { hostId, connection: route.url }
}

/**
 * Race a saved host's routes using the standard route-racer ordering (last
 * successful + direct LAN/tailnet first, tunnel/custom after 250ms, 3s timeout)
 * to pick the best reachable URL for opening in the desktop system browser.
 * Returns null if no route is reachable.
 */
export async function selectBestRouteForDesktopBrowser(
  host: SavedHost,
  options: {
    epoch?: number
    probe?: RouteProbe<string>
    hostsStore?: SavedHostsStore
    fallbackDelayMs?: number
    probeTimeoutMs?: number
  } = {}
): Promise<string | null> {
  if (host.routes.length === 0) return null
  const epoch = options.epoch ?? currentDesktopEpoch()
  try {
    const winner = await raceRoutes<string>({
      hostId: host.id,
      hostPublicSpki: host.publicSpki,
      routes: host.routes,
      lastSuccessfulUrl: lastSuccessfulRouteUrl(host, epoch),
      probe: options.probe ?? probeRouteHealth,
      fallbackDelayMs: options.fallbackDelayMs,
      probeTimeoutMs: options.probeTimeoutMs
    })
    const store = options.hostsStore ?? savedHostsStore()
    void store.recordRouteSuccess(host.id, winner.route.url, epoch).catch(() => {})
    return winner.route.url
  } catch {
    return null
  }
}
