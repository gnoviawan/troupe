import {
  __resetActiveHostRouteForTesting,
  getActiveHostBaseUrl,
  isSamePageOrigin,
  setActiveHostBaseUrl
} from './active-host-base'
import { getActiveHostId } from './host-context'
import { lastSuccessfulRouteUrl, planRouteRace } from './route-racer'
import { normalizeRouteUrl, type SavedHost, savedHostsStore } from './saved-hosts'
import { isTauriContext } from './tauri-context'

export {
  __resetActiveHostRouteForTesting,
  getActiveHostBaseUrl,
  isSamePageOrigin,
  setActiveHostBaseUrl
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
  const cached = getActiveHostBaseUrl()
  if (cached) return cached
  const host = await savedHostsStore().getHost(activeId)
  if (!host) return null
  const pageProtocol = typeof window === 'undefined' ? undefined : window.location.protocol
  const plan = planRouteRace(host.routes, {
    pageProtocol,
    lastSuccessfulUrl: epoch === undefined ? null : lastSuccessfulRouteUrl(host, epoch)
  })
  const first = plan.candidates[0]?.route.url ?? null
  if (first) setActiveHostBaseUrl(activeId, first)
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
