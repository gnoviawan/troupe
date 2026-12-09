import { getAcpTransport } from './acp-transport'
import { getActiveHostId } from './host-context'
import { logFrontendError } from './log-api'
import { openAgentChatInOwnProject } from './open-agent-chat'
import { navigateToChatSession, navigateToWorkspaceRoot } from './router-navigate'
import {
  normalizeRouteUrl,
  type SavedHost,
  type SavedHostRoute,
  savedHostsStore
} from './saved-hosts'

export const LAST_HOST_ID_STORAGE_KEY = 'troupe.lastHostId'
/**
 * Maximum time to wait for live host authentication before falling back to an
 * already-cached local chat when the browser reports online but the host is
 * unreachable (powered off, tunnel 502, stalled handshake).
 */
export const HOST_AUTH_OFFLINE_FALLBACK_MS = 3_000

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
  hasCachedSession: (chatId: string) => boolean
  openCachedChat: (chatId: string) => void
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
 * Pick the best navigable route origin for `host` that differs from `excludeOrigin`.
 * Prefers HTTPS routes, then the most recent successful network hint, then direct
 * (`tailnet`/`lan`) routes, then the most recently seen route.
 */
export function pickSavedHostRouteUrl(
  host: SavedHost | null,
  excludeOrigin: string
): string | null {
  if (!host || host.archived) return null
  const excluded = normalizeRouteUrl(excludeOrigin)
  const seen = new Set<string>()
  const candidates: SavedHostRoute[] = []
  for (const route of host.routes) {
    const normalized = normalizeRouteUrl(route.url)
    if (!normalized || normalized === excluded || seen.has(normalized)) continue
    seen.add(normalized)
    candidates.push({ ...route, url: normalized })
  }
  if (candidates.length === 0) return null

  const hintRank = new Map<string, number>()
  for (const hint of host.networkHints ?? []) {
    const normalized = normalizeRouteUrl(hint.routeUrl)
    if (normalized && !hintRank.has(normalized)) {
      hintRank.set(normalized, hintRank.size)
    }
  }

  candidates.sort((a, b) => {
    const aHttps = a.url.startsWith('https:') ? 0 : 1
    const bHttps = b.url.startsWith('https:') ? 0 : 1
    if (aHttps !== bHttps) return aHttps - bHttps

    const aHint = hintRank.get(a.url) ?? Number.POSITIVE_INFINITY
    const bHint = hintRank.get(b.url) ?? Number.POSITIVE_INFINITY
    if (aHint !== bHint) return aHint - bHint

    const aDirect = a.kind === 'tailnet' || a.kind === 'lan' ? 0 : 1
    const bDirect = b.kind === 'tailnet' || b.kind === 'lan' ? 0 : 1
    if (aDirect !== bDirect) return aDirect - bDirect

    return b.lastSeenAt - a.lastSeenAt
  })

  return candidates[0]?.url ?? null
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
  if (!target.chatId || !deps.hasCachedSession(target.chatId)) return 'pending-host'

  if (target.hostId) {
    const storedHostId = await resolveStoredHostId(deps)
    if (!storedHostId || storedHostId !== target.hostId) return 'pending-host'
  }

  void logFrontendError({
    level: 'info',
    source: 'push-deep-link',
    message: `Host unreachable while online; opening cached chat ${target.chatId} from stored host state`
  })
  deps.openCachedChat(target.chatId)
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

  if (deps.hasCachedSession(target.chatId)) {
    deps.openCachedChat(target.chatId)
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
  hasCachedSession: (chatId: string) => boolean
): PushDeepLinkDeps {
  return {
    getAuthenticatedHostId: () => getAcpTransport().getAuthenticatedHostId?.() ?? null,
    getStoredHostId: () => {
      const active = getActiveHostId()
      if (active && active !== 'local') return active
      if (typeof window === 'undefined') return null
      try {
        return window.localStorage.getItem(LAST_HOST_ID_STORAGE_KEY)
      } catch {
        return null
      }
    },
    findSavedHostIdForOrigin: async (origin: string) => {
      const normalized = normalizeRouteUrl(origin)
      if (!normalized) return null
      const hosts = await savedHostsStore().listHosts()
      const matched = hosts.find(
        (host) => !host.archived && host.routes.some((route) => route.url === normalized)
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
    hasCachedSession,
    openCachedChat: (chatId: string) => {
      openAgentChatInOwnProject(chatId, 'push-deep-link')
    },
    navigateToChat: (chatId: string) => {
      navigateToChatSession(chatId)
    },
    openHostHome: () => {
      navigateToWorkspaceRoot()
    }
  }
}
