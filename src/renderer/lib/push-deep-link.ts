import { getAcpTransport } from './acp-transport'
import { isSamePageOrigin, resolveSelectedSavedHost } from './active-host-route'
import { chatOpenAsked } from './chat-open-timing'
import { getActiveHostId } from './host-context'
import { logFrontendError } from './log-api'
import { offlineChatCache } from './offline-chat-cache'
import { openAgentChatInOwnProject } from './open-agent-chat'
import { planRouteRace } from './route-racer'
import { navigateToChatSession, navigateToWorkspaceRoot } from './router-navigate'
import { normalizeRouteUrl, type SavedHost, savedHostsStore } from './saved-hosts'

export const LAST_HOST_ID_STORAGE_KEY = 'troupe.lastHostId'
/**
 * Maximum time to wait for live host authentication before falling back to an
 * already-cached local chat when the browser reports online but the host is
 * unreachable (powered off, tunnel 502, stalled handshake).
 */
export const HOST_AUTH_OFFLINE_FALLBACK_MS = 3_000

export interface PendingOfflineCachedChat {
  hostId: string
  chatId: string
}

let pendingOfflineCachedChat: PendingOfflineCachedChat | null = null
const pendingOfflineCachedChatListeners = new Set<() => void>()

export function getPendingOfflineCachedChat(): PendingOfflineCachedChat | null {
  return pendingOfflineCachedChat
}

export function subscribePendingOfflineCachedChat(listener: () => void): () => void {
  pendingOfflineCachedChatListeners.add(listener)
  return () => {
    pendingOfflineCachedChatListeners.delete(listener)
  }
}

export function requestOfflineCachedChatOpen(hostId: string, chatId: string): void {
  if (!hostId || hostId === 'local' || !chatId) return
  if (pendingOfflineCachedChat?.hostId === hostId && pendingOfflineCachedChat.chatId === chatId) {
    return
  }
  pendingOfflineCachedChat = { hostId, chatId }
  for (const listener of pendingOfflineCachedChatListeners) listener()
}

export function clearPendingOfflineCachedChat(hostId?: string, chatId?: string): void {
  if (!pendingOfflineCachedChat) return
  if (hostId && pendingOfflineCachedChat.hostId !== hostId) return
  if (chatId && pendingOfflineCachedChat.chatId !== chatId) return
  pendingOfflineCachedChat = null
  for (const listener of pendingOfflineCachedChatListeners) listener()
}

/** Persist the last authenticated host id for this origin so offline deep links can match it. */
export function rememberLastHostId(hostId: string): void {
  if (!hostId || typeof window === 'undefined') return
  try {
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, hostId)
  } catch {
    // Storage unavailable (private mode, quota); live host id still works.
  }
}

export interface PushDeepLinkTarget {
  hostId: string | null
  chatId: string | null
}

export type PushDeepLinkOutcome =
  | 'opened-cached'
  | 'opened-host'
  | 'navigated'
  | 'offline-missing'
  | 'switched-host'
  | 'host-mismatch'
  | 'pending-host'
  | 'no-chat'

export interface PushDeepLinkDeps {
  getAuthenticatedHostId: () => string | null
  getStoredHostId: () => string | null
  findSavedHostIdForOrigin: (origin: string) => Promise<string | null>
  findSavedHostRouteUrl: (hostId: string, excludeOrigin: string) => Promise<string | null>
  navigateToSavedHost: (url: string) => void
  origin: string
  isOnline: () => boolean
  hasCachedSession: (chatId: string, hostId?: string | null) => boolean | Promise<boolean>
  openCachedChat: (chatId: string, hostId?: string | null) => void
  navigateToChat: (chatId: string) => void
  openHostHome: () => void
}

/** Parse `?host=<hostId>&chat=<chatId>` from a location search string. */
export function parsePushDeepLinkFromSearch(search: string): PushDeepLinkTarget | null {
  if (!search) return null
  const params = new URLSearchParams(search)
  const hostId = params.get('host')?.trim() || null
  const chatId = params.get('chat')?.trim() || null
  if (!hostId && !chatId) return null
  return { hostId, chatId }
}

/**
 * Parse a `troupe:push-navigate` postMessage from `public/sw.js`.
 * Never trusts any absolute URL — only structured ids or a same-origin relative path.
 */
export function parsePushDeepLinkMessage(data: unknown): PushDeepLinkTarget | null {
  if (!data || typeof data !== 'object') return null
  const record = data as Record<string, unknown>
  if (record.type !== 'troupe:push-navigate') return null

  let hostId =
    typeof record.hostId === 'string' && record.hostId.trim().length > 0
      ? record.hostId.trim()
      : null
  let chatId =
    typeof record.chatId === 'string' && record.chatId.trim().length > 0
      ? record.chatId.trim()
      : null

  if ((!hostId || !chatId) && typeof record.url === 'string') {
    const raw = record.url
    if (raw.startsWith('/') && !raw.startsWith('//') && !raw.includes('\\')) {
      try {
        const base =
          typeof window !== 'undefined' && window.location?.origin
            ? window.location.origin
            : 'https://troupe.invalid'
        const resolved = new URL(raw, base)
        if (resolved.origin === base && resolved.search) {
          const parsed = parsePushDeepLinkFromSearch(resolved.search)
          hostId = hostId ?? parsed?.hostId ?? null
          chatId = chatId ?? parsed?.chatId ?? null
        }
      } catch {
        // Malformed URL — ignore.
      }
    }
  }

  if (!hostId && !chatId) return null
  return { hostId, chatId }
}

/** Remove consumed `host`/`chat` deep-link params from `window.location.search`. */
export function stripPushDeepLinkParamsFromUrl(): void {
  if (typeof window === 'undefined' || !window.location.search) return
  const params = new URLSearchParams(window.location.search)
  if (!params.has('host') && !params.has('chat')) return
  params.delete('host')
  params.delete('chat')
  const nextSearch = params.toString()
  const nextUrl = `${window.location.pathname}${nextSearch ? `?${nextSearch}` : ''}${window.location.hash}`
  try {
    window.history.replaceState(window.history.state, '', nextUrl)
  } catch {
    // History API may be restricted in sandboxed contexts.
  }
}

/**
 * Pick the best navigable route origin for `host` that differs from `excludeOrigin`,
 * delegating route ordering to `planRouteRace` (preferring HTTPS routes, then the
 * most recent successful network hint, then direct `tailnet`/`lan` routes).
 */
export function pickSavedHostRouteUrl(
  host: SavedHost | null,
  excludeOrigin: string
): string | null {
  if (!host || host.archived) return null
  const excluded = normalizeRouteUrl(excludeOrigin)
  const distinctRoutes = host.routes.filter((route) => {
    const normalized = normalizeRouteUrl(route.url)
    return normalized !== null && normalized !== excluded
  })
  if (distinctRoutes.length === 0) return null

  const lastSuccessfulUrl =
    host.networkHints?.find((hint) => {
      const normalized = normalizeRouteUrl(hint.routeUrl)
      return normalized !== null && normalized !== excluded
    })?.routeUrl ?? null

  const httpsPlan = planRouteRace(distinctRoutes, {
    pageProtocol: 'https:',
    lastSuccessfulUrl
  })
  if (httpsPlan.candidates.length > 0) {
    return httpsPlan.candidates[0].route.url
  }

  const anyPlan = planRouteRace(distinctRoutes, {
    pageProtocol: 'http:',
    lastSuccessfulUrl
  })
  return anyPlan.candidates[0]?.route.url ?? null
}

/** Build a validated deep-link URL on a saved host's normalized route origin. */
export function buildSavedHostDeepLinkUrl(
  routeOrigin: string,
  hostId: string,
  chatId: string | null
): string | null {
  const normalized = normalizeRouteUrl(routeOrigin)
  if (!normalized) return null
  let url = `${normalized}/?host=${encodeURIComponent(hostId)}`
  if (chatId) {
    url += `&chat=${encodeURIComponent(chatId)}`
  }
  return url
}

export async function resolveStoredHostId(
  deps: Pick<PushDeepLinkDeps, 'getStoredHostId' | 'findSavedHostIdForOrigin' | 'origin'>
): Promise<string | null> {
  const stored = deps.getStoredHostId()
  if (stored) return stored

  if (deps.origin) {
    try {
      const matched = await deps.findSavedHostIdForOrigin(deps.origin)
      if (matched) return matched
    } catch {
      // Saved-hosts store unavailable; fall through to pending host state.
    }
  }
  return null
}

export async function resolveCurrentHostId(
  deps: Pick<
    PushDeepLinkDeps,
    | 'getAuthenticatedHostId'
    | 'getStoredHostId'
    | 'findSavedHostIdForOrigin'
    | 'origin'
    | 'isOnline'
  >
): Promise<string | null> {
  const live = deps.getAuthenticatedHostId()
  if (live) return live

  // Online clients must wait for the socket handshake to confirm the real host
  // identity; trusting pre-auth stored ids can consume/strip a deep link for a
  // stale host or ping-pong when an origin was reassigned to a different host.
  if (deps.isOnline()) return null

  return resolveStoredHostId(deps)
}

/**
 * Fallback for the host-down / unreachable-tunnel case while `navigator.onLine`
 * is still true: uses stored/saved host identity ONLY to open an already-cached
 * chat for the matching host, without consuming cross-host targets or stripping
 * deep-link params before live authentication succeeds.
 */
export async function handleOfflineCachedDeepLinkFallback(
  target: PushDeepLinkTarget,
  deps: PushDeepLinkDeps
): Promise<'opened-cached' | 'pending-host'> {
  if (deps.getAuthenticatedHostId()) return 'pending-host'
  if (!target.chatId) return 'pending-host'

  const storedHostId = await resolveStoredHostId(deps)
  if (target.hostId) {
    if (!storedHostId || storedHostId !== target.hostId) return 'pending-host'
  }
  const resolvedHostId = target.hostId ?? storedHostId

  const hasCached = await deps.hasCachedSession(target.chatId, resolvedHostId)
  if (!hasCached) return 'pending-host'
  // Live authentication may have won while awaiting durable offline cache lookup.
  if (deps.getAuthenticatedHostId()) return 'pending-host'

  void logFrontendError({
    level: 'info',
    source: 'push-deep-link',
    message: `Host unreachable while online; opening cached chat ${target.chatId} from stored host state`
  })
  deps.openCachedChat(target.chatId, resolvedHostId)
  deps.navigateToChat(target.chatId)
  return 'opened-cached'
}

/**
 * Resolve the target host first — navigating to a distinct saved route when the
 * deep link names another saved host — then open the target chat, or open the
 * host home when the deep link is host-only (e.g. `device-paired`).
 * Offline: opens the cached session immediately if present in memory.
 */
export async function handlePushDeepLink(
  target: PushDeepLinkTarget,
  deps: PushDeepLinkDeps
): Promise<PushDeepLinkOutcome> {
  if (!target.hostId && !target.chatId) return 'no-chat'

  if (target.hostId) {
    const currentHostId = await resolveCurrentHostId(deps)
    if (!currentHostId) return 'pending-host'
    if (currentHostId !== target.hostId) {
      const currentOrigin = normalizeRouteUrl(deps.origin)
      let routeOrigin: string | null = null
      try {
        routeOrigin = await deps.findSavedHostRouteUrl(target.hostId, deps.origin)
      } catch {
        routeOrigin = null
      }
      const normalizedTarget = routeOrigin ? normalizeRouteUrl(routeOrigin) : null
      const destination =
        normalizedTarget && normalizedTarget !== currentOrigin
          ? buildSavedHostDeepLinkUrl(normalizedTarget, target.hostId, target.chatId)
          : null
      if (destination) {
        void logFrontendError({
          level: 'info',
          source: 'push-deep-link',
          message: `Push deep link targets saved host ${target.hostId}; navigating to saved route`
        })
        deps.navigateToSavedHost(destination)
        return 'switched-host'
      }
      void logFrontendError({
        level: 'info',
        source: 'push-deep-link',
        message:
          'Push deep link targets another host without a distinct saved route; refusing to open target'
      })
      return 'host-mismatch'
    }
  }

  if (!target.chatId) {
    deps.openHostHome()
    return 'opened-host'
  }

  const resolvedHostId = target.hostId ?? (await resolveCurrentHostId(deps))
  if (await deps.hasCachedSession(target.chatId, resolvedHostId)) {
    deps.openCachedChat(target.chatId, resolvedHostId)
    deps.navigateToChat(target.chatId)
    return 'opened-cached'
  }

  if (!deps.isOnline()) {
    void logFrontendError({
      level: 'info',
      source: 'push-deep-link',
      message: `Push deep link for chat ${target.chatId} arrived offline and no cached session is loaded`
    })
    deps.navigateToChat(target.chatId)
    return 'offline-missing'
  }

  deps.navigateToChat(target.chatId)
  return 'navigated'
}

export function createBrowserPushDeepLinkDeps(
  hasInMemorySession: (chatId: string) => boolean,
  chatCache: Pick<typeof offlineChatCache, 'get'> = offlineChatCache
): PushDeepLinkDeps {
  const getStoredHostId = (): string | null => {
    const active = getActiveHostId()
    if (active && active !== 'local') return active
    if (typeof window === 'undefined') return null
    try {
      return window.localStorage.getItem(LAST_HOST_ID_STORAGE_KEY)
    } catch {
      return null
    }
  }

  return {
    getAuthenticatedHostId: () => getAcpTransport().getAuthenticatedHostId?.() ?? null,
    getStoredHostId,
    findSavedHostIdForOrigin: async (origin: string) => {
      const normalized = normalizeRouteUrl(origin)
      if (!normalized) return null
      if (isSamePageOrigin(normalized)) {
        const selected = await resolveSelectedSavedHost()
        return selected && !selected.archived ? selected.id : null
      }
      const hosts = await savedHostsStore().listHosts()
      const matched = hosts.find(
        (host) =>
          !host.archived && host.routes.some((route) => normalizeRouteUrl(route.url) === normalized)
      )
      return matched?.id ?? null
    },
    findSavedHostRouteUrl: async (hostId: string, excludeOrigin: string) => {
      try {
        const host = await savedHostsStore().getHost(hostId)
        return pickSavedHostRouteUrl(host, excludeOrigin)
      } catch {
        return null
      }
    },
    navigateToSavedHost: (url: string) => {
      if (typeof window !== 'undefined') {
        window.location.assign(url)
      }
    },
    origin: typeof window !== 'undefined' ? window.location.origin : '',
    isOnline: () => (typeof navigator === 'undefined' ? true : navigator.onLine !== false),
    hasCachedSession: async (chatId: string, hostId?: string | null) => {
      if (hasInMemorySession(chatId)) return true
      const effectiveHostId = hostId && hostId !== 'local' ? hostId : getStoredHostId()
      if (!effectiveHostId || effectiveHostId === 'local') return false
      try {
        return (await chatCache.get(effectiveHostId, chatId)) !== null
      } catch {
        return false
      }
    },
    openCachedChat: (chatId: string, hostId?: string | null) => {
      const effectiveHostId = hostId && hostId !== 'local' ? hostId : getStoredHostId()
      if (
        effectiveHostId &&
        effectiveHostId !== 'local' &&
        !getAcpTransport().getAuthenticatedHostId?.()
      ) {
        requestOfflineCachedChatOpen(effectiveHostId, chatId)
      }
      if (hasInMemorySession(chatId) || getAcpTransport().getAuthenticatedHostId?.()) {
        openAgentChatInOwnProject(chatId, 'push-deep-link')
      }
    },
    navigateToChat: (chatId: string) => {
      chatOpenAsked(chatId)
      navigateToChatSession(chatId)
    },
    openHostHome: () => {
      navigateToWorkspaceRoot()
    }
  }
}
