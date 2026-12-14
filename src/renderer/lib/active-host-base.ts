import { __resetActiveRemoteRouteForTesting } from './active-remote-route'
import { getActiveHostId } from './host-context'
import { isPageHost } from './page-host'
import { isTauriContext } from './tauri-context'

let activeHostBase: { hostId: string; url: string } | null = null

function normalizeBaseOrigin(raw: string): string | null {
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

/** Record the winning HTTP(S) base URL for `hostId` during this page session. */
export function setActiveHostBaseUrl(hostId: string, baseUrl: string | null): void {
  if (!hostId || hostId === 'local' || !baseUrl) {
    if (!hostId || activeHostBase?.hostId === hostId) activeHostBase = null
    return
  }
  const normalized = normalizeBaseOrigin(baseUrl)
  if (!normalized) return
  activeHostBase = { hostId, url: normalized }
}

/** Synchronous base URL if a winning route for the active remote host is known. */
export function getActiveHostBaseUrl(): string | null {
  if (isTauriContext()) return null
  const activeId = getActiveHostId()
  if (activeId === 'local' || isPageHost(activeId)) return null
  if (activeHostBase?.hostId === activeId) return activeHostBase.url
  return null
}

/** True when `url` (http/https/ws/wss) matches `window.location.origin`. */
export function isSamePageOrigin(url: string): boolean {
  if (typeof window === 'undefined' || !window.location?.origin) return true
  const pageOrigin = normalizeBaseOrigin(window.location.origin)
  if (!pageOrigin) return true
  const targetOrigin = normalizeBaseOrigin(url)
  return targetOrigin !== null && targetOrigin === pageOrigin
}

/** Test seam: clear the cached winning route URL between tests. */
export function __resetActiveHostRouteForTesting(): void {
  activeHostBase = null
  __resetActiveRemoteRouteForTesting()
}
