import { getActiveHostId } from './host-context'
import { lastSuccessfulRouteUrl, planRouteRace } from './route-racer'
import { normalizeRouteUrl, type SavedHost, savedHostsStore } from './saved-hosts'
import { isTauriContext } from './tauri-context'

let activeHostBase: { hostId: string; url: string } | null = null

/** Record the winning HTTP(S) base URL for `hostId` during this page session. */
export function setActiveHostBaseUrl(hostId: string, baseUrl: string | null): void {
  if (!hostId || hostId === 'local' || !baseUrl) {
    if (!hostId || activeHostBase?.hostId === hostId) activeHostBase = null
    return
  }
  const normalized = normalizeRouteUrl(baseUrl)
  if (!normalized) return
  activeHostBase = { hostId, url: normalized }
}

/** Synchronous base URL if a winning route for the active remote host is known. */
export function getActiveHostBaseUrl(): string | null {
  if (isTauriContext()) return null
  const activeId = getActiveHostId()
  if (activeId === 'local') return null
  if (activeHostBase?.hostId === activeId) return activeHostBase.url
  return null
}

/** Resolve the saved host that this web page should connect to. */
export async function resolveSelectedSavedHost(): Promise<SavedHost | null> {
  if (isTauriContext()) return null
  const activeId = getActiveHostId()
  if (activeId !== 'local') {
    return savedHostsStore().getHost(activeId)
  }
  if (typeof window === 'undefined') return null
  const origin = normalizeRouteUrl(window.location.origin)
  if (!origin) return null
  const hosts = await savedHostsStore().listHosts()
  return (
    hosts.find(
      (host) =>
        !host.archived && host.routes.some((route) => normalizeRouteUrl(route.url) === origin)
    ) ?? null
  )
}

/** Pick the preferred permitted HTTP(S) base URL for the active remote host. */
export async function resolveActiveHostBaseUrl(epoch?: number): Promise<string | null> {
  if (isTauriContext()) return null
  const activeId = getActiveHostId()
  if (activeId === 'local') return null
  if (activeHostBase?.hostId === activeId) return activeHostBase.url
  const host = await savedHostsStore().getHost(activeId)
  if (!host) return null
  const pageProtocol = typeof window === 'undefined' ? undefined : window.location.protocol
  const plan = planRouteRace(host.routes, {
    pageProtocol,
    lastSuccessfulUrl: epoch === undefined ? null : lastSuccessfulRouteUrl(host, epoch)
  })
  const first = plan.candidates[0]?.route.url ?? null
  if (first) activeHostBase = { hostId: activeId, url: first }
  return first
}

/** Convert an HTTP(S) base URL into a WebSocket URL on `pathname`. */
export function wsUrlForBaseUrl(baseUrl: string, pathname: '/ws' | '/terminal/ws'): string | null {
  const normalized = normalizeRouteUrl(baseUrl)
  if (!normalized) return null
  const url = new URL(normalized)
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
  url.pathname = pathname
  url.search = ''
  url.hash = ''
  return url.toString()
}

/** Resolve the WebSocket URL for the active saved host, falling back to `fallbackUrl`. */
export async function resolveActiveHostWsUrl(
  pathname: '/ws' | '/terminal/ws',
  fallbackUrl: string,
  epoch?: number
): Promise<string> {
  const base = await resolveActiveHostBaseUrl(epoch)
  if (!base) return fallbackUrl
  return wsUrlForBaseUrl(base, pathname) ?? fallbackUrl
}

/** True when `url` (http/https/ws/wss) matches `window.location.origin`. */
export function isSamePageOrigin(url: string): boolean {
  if (typeof window === 'undefined' || !window.location?.origin) return true
  const pageOrigin = normalizeRouteUrl(window.location.origin)
  if (!pageOrigin) return true
  const targetOrigin = normalizeRouteUrl(url)
  return targetOrigin !== null && targetOrigin === pageOrigin
}

/** Test seam: clear the cached winning route URL between tests. */
export function __resetActiveHostRouteForTesting(): void {
  activeHostBase = null
}
