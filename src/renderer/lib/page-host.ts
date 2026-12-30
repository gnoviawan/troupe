/**
 * The page host: the Troupe host that served this web page.
 *
 * A page served by host X always talks to X over the page's own origin. After
 * the first same-origin handshake the active host id moves from `'local'` to
 * X's real id (storage namespaces need it), so route resolution must treat
 * `activeHostId === pageHostId` exactly like `'local'`. Otherwise X's saved
 * Connect relay route wins the race and the tab rides the relay to itself.
 *
 * The hosted web app (`app.usetroupe.dev`) and the desktop shell have no page
 * host.
 */
import { getActiveHostId } from './host-context'
import { isTauriContext } from './tauri-context'
import { isHostedWebClient } from './troupe-connect/hosted-mode'

const STORAGE_KEY = 'troupe.pageHostId'
const HEALTH_TIMEOUT_MS = 2_000

function hasPageHost(): boolean {
  return typeof window !== 'undefined' && !isTauriContext() && !isHostedWebClient()
}

function restoredPageHostId(): string | null {
  if (!hasPageHost()) return null
  try {
    return window.sessionStorage.getItem(STORAGE_KEY)
  } catch {
    return null
  }
}

let pageHostId: string | null = restoredPageHostId()
let healthLookup: Promise<void> | null = null

function sameOrigin(url: string): boolean {
  try {
    const target = new URL(url)
    const page = new URL(window.location.origin)
    const targetProtocol =
      target.protocol === 'wss:' ? 'https:' : target.protocol === 'ws:' ? 'http:' : target.protocol
    return targetProtocol === page.protocol && target.host === page.host
  } catch {
    return false
  }
}

function recordPageHost(hostId: string, via: 'handshake' | 'health'): void {
  if (!hasPageHost() || !hostId || hostId === 'local' || hostId === pageHostId) return
  pageHostId = hostId
  try {
    window.sessionStorage.setItem(STORAGE_KEY, hostId)
  } catch {
    /* The in-memory value still serves this page. */
  }
  void import('./log-api').then(({ logFrontendError }) =>
    logFrontendError({
      level: 'info',
      source: 'page-host',
      message: `page host is ${hostId} (via ${via}); it stays on the page origin`
    })
  )
}

/** The host id that served this page, once known. Null on desktop and hosted web. */
export function getPageHostId(): string | null {
  return hasPageHost() ? pageHostId : null
}

/** True when `hostId` is the host that served this page. */
export function isPageHost(hostId: string | null | undefined): boolean {
  return !!hostId && hostId !== 'local' && hostId === pageHostId && hasPageHost()
}

/** True when the active host is reached over the page origin: `'local'` or the page host. */
export function isActiveHostOnPage(): boolean {
  const active = getActiveHostId()
  return active === 'local' || isPageHost(active)
}

/** The page origin when `hostId` is the page host, for the route-race backstop. */
export function pageOriginForHost(hostId: string): string | null {
  return isPageHost(hostId) ? window.location.origin : null
}

/** Record the page host when a socket on the page's own origin authenticates as `hostId`. */
export function notePageOriginHandshake(socketUrl: string | null, hostId: string | null): void {
  if (!socketUrl || !hostId || !hasPageHost() || !sameOrigin(socketUrl)) return
  recordPageHost(hostId, 'handshake')
}

/**
 * Learn the page host from the page origin's public `/health` when a tab
 * restores a remote-looking active host id (tabs saved before the page host
 * was recorded). Resolves once; never throws.
 */
export function ensurePageHostKnown(): Promise<void> {
  if (pageHostId || getActiveHostId() === 'local' || !hasPageHost()) return Promise.resolve()
  healthLookup ??= lookUpPageHost()
  return healthLookup
}

async function lookUpPageHost(): Promise<void> {
  const controller = new AbortController()
  let timer: ReturnType<typeof setTimeout> | undefined
  const timeout = new Promise<null>((resolve) => {
    timer = setTimeout(() => {
      controller.abort()
      resolve(null)
    }, HEALTH_TIMEOUT_MS)
  })
  try {
    const body = await Promise.race([
      fetch(`${window.location.origin}/health`, { method: 'GET', signal: controller.signal }).then(
        (res) => (res.ok ? (res.json() as Promise<{ hostId?: unknown } | null>) : null)
      ),
      timeout
    ])
    if (typeof body?.hostId === 'string' && body.hostId) recordPageHost(body.hostId, 'health')
  } catch {
    /* Not a Troupe host page, or offline: saved routes stay in charge. */
  } finally {
    clearTimeout(timer)
  }
}

/** Test seam. */
export function __resetPageHostForTesting(): void {
  pageHostId = null
  healthLookup = null
  try {
    window.sessionStorage.removeItem(STORAGE_KEY)
  } catch {
    /* ignore */
  }
}

/** Test seam: simulate a reload that restores the stored page host. */
export function __reloadPageHostForTesting(): void {
  pageHostId = restoredPageHostId()
  healthLookup = null
}
