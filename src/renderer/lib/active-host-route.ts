import {
  __resetActiveHostRouteForTesting,
  getActiveHostBaseUrl,
  isSamePageOrigin,
  setActiveHostBaseUrl
} from './active-host-base'
import { getActiveHostId } from './host-context'
import { ensurePageHostKnown, isPageHost } from './page-host'
import { ensureRelayPairingHost } from './relay-pairing'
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
  await ensurePageHostKnown()
  const activeId = getActiveHostId()
  // The host that served this page is reached like 'local': over the page origin.
  if (activeId !== 'local' && !isPageHost(activeId)) {
    await ensureRelayPairingHost(activeId)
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

/**
 * True when the active remote host has a saved relay route. Such a host is reached
 * only through the control channel's route race, which adopts the relay endpoint
 * (`/v1/relay/<hostId>`) and its end-to-end encryption; the route's bare origin is
 * the Connect service, so a socket must never fall back to it.
 */
export async function activeHostHasRelayRoute(): Promise<boolean> {
  if (isTauriContext()) return false
  await ensurePageHostKnown()
  const activeId = getActiveHostId()
  if (activeId === 'local' || isPageHost(activeId)) return false
  await ensureRelayPairingHost(activeId)
  const host = await savedHostsStore().getHost(activeId)
  return host?.routes.some((route) => route.kind === 'relay') ?? false
}

/** Pick the preferred permitted HTTP(S) base URL for the active remote host. */
export async function resolveActiveHostBaseUrl(epoch?: number): Promise<string | null> {
  if (isTauriContext()) return null
  await ensurePageHostKnown()
  const activeId = getActiveHostId()
  if (activeId === 'local' || isPageHost(activeId)) return null
  const cached = getActiveHostBaseUrl()
  if (cached) return cached
  await ensureRelayPairingHost(activeId)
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

/**
 * True when `window.location.origin` is already a saved route of a different
 * saved host than `activeHostId`, so falling back to the page-origin socket
 * would mistakenly connect to that other host and reload away from the selection.
 */
export async function isPageOriginOwnedByAnotherHost(activeHostId: string): Promise<boolean> {
  if (typeof window === 'undefined' || !window.location?.origin) return false
  const origin = normalizeRouteUrl(window.location.origin)
  if (!origin) return false
  const hosts = await savedHostsStore().listHosts()
  return hosts.some(
    (host) =>
      host.id !== activeHostId &&
      host.routes.some((route) => normalizeRouteUrl(route.url) === origin)
  )
}

/**
 * Resolve the WebSocket URL for the active saved host, falling back to
 * `fallbackUrl` only when no remote saved host is selected or the selected
 * host advertised no routes and no other saved host owns the page origin.
 * Returns `null` when a selected remote host has no usable route from this page.
 */
export async function resolveActiveHostWsUrl(
  pathname: '/ws' | '/terminal/ws',
  fallbackUrl: string,
  epoch?: number
): Promise<string | null> {
  const base = await resolveActiveHostBaseUrl(epoch)
  if (base) return wsUrlForBaseUrl(base, pathname) ?? fallbackUrl
  if (isTauriContext()) return fallbackUrl
  const activeId = getActiveHostId()
  if (activeId === 'local' || isPageHost(activeId)) return fallbackUrl
  const host = await savedHostsStore().getHost(activeId)
  if (!host) return fallbackUrl
  if (host.routes.length > 0) return null
  if (await isPageOriginOwnedByAnotherHost(activeId)) return null
  return fallbackUrl
}
