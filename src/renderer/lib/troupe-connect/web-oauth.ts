/**
 * Web GitHub sign-in for Troupe Connect: which way a browser page signs in.
 *
 * The Connect worker sends the session back (`#connect_session=`) only to its
 * own app address or, on a loopback app or with dev auth, to a loopback page
 * (`isAllowedOAuthRedirect` in `infra/connect/src/oauth.ts`). Any other page,
 * a self-hosted `troupe-server` such as `https://troupe.example.com`, would
 * end up signed in on the app address instead, so it signs in with the poll
 * flow: GitHub opens in a new tab and this page polls for the session.
 */

const LOOPBACK_HOSTS = new Set(['localhost', '127.0.0.1', '[::1]'])

function isLoopbackHostname(hostname: string): boolean {
  return LOOPBACK_HOSTS.has(hostname.toLowerCase())
}

/**
 * True when the Connect worker would redirect a GitHub sign-in back to
 * `pageHref`; mirrors the worker's `isAllowedOAuthRedirect` check.
 */
export function oauthRedirectReturnsTo(
  pageHref: string,
  appPublicUrl: string,
  devAuthEnabled = false
): boolean {
  let page: URL
  try {
    page = new URL(pageHref)
  } catch {
    return false
  }
  if (page.protocol !== 'http:' && page.protocol !== 'https:') return false
  if (page.origin === 'null' || page.username || page.password) return false
  if (pageHref.includes('\\') || page.pathname.startsWith('//')) return false
  let appIsLoopback = false
  try {
    const app = new URL(appPublicUrl)
    if ((app.protocol === 'http:' || app.protocol === 'https:') && app.origin !== 'null') {
      appIsLoopback = isLoopbackHostname(app.hostname)
      if (page.origin === app.origin) {
        const basePath = app.pathname.replace(/\/+$/, '')
        if (!basePath || page.pathname === basePath || page.pathname.startsWith(`${basePath}/`)) {
          return true
        }
      }
    }
  } catch {
    // An unreadable app address allows no app redirect.
  }
  return (
    (devAuthEnabled || appIsLoopback) &&
    page.protocol === 'http:' &&
    isLoopbackHostname(page.hostname)
  )
}

/** The hosted web app, Connect's app address when its meta has not loaded. */
export const DEFAULT_APP_PUBLIC_URL = 'https://app.usetroupe.dev'

/** How this page signs in with GitHub: a redirect, or the poll flow in a new tab. */
export type WebSignInRoute = 'redirect' | 'poll'

/** `webSignInRoute` for the current page and the Connect server's meta (if loaded). */
export function currentPageSignInRoute(
  meta: { appPublicUrl?: string; devAuthEnabled?: boolean } | null | undefined
): WebSignInRoute {
  const href = typeof window !== 'undefined' ? window.location.href : ''
  return webSignInRoute(href, meta?.appPublicUrl || DEFAULT_APP_PUBLIC_URL, meta?.devAuthEnabled)
}

export function webSignInRoute(
  pageHref: string,
  appPublicUrl: string,
  devAuthEnabled = false
): WebSignInRoute {
  return oauthRedirectReturnsTo(pageHref, appPublicUrl, devAuthEnabled) ? 'redirect' : 'poll'
}

/**
 * Open the tab GitHub sign-in will load, now, while the click's user gesture
 * lasts: mobile browsers block a `window.open` made after the poll ticket
 * arrives. `null` when the browser blocked it. The tab is cut off from this
 * page (`opener = null`) once open; it gets its address later.
 */
export function openSignInTab(): Window | null {
  if (typeof window === 'undefined' || typeof window.open !== 'function') return null
  let tab: Window | null = null
  try {
    tab = window.open('about:blank', '_blank')
  } catch {
    return null
  }
  if (!tab) return null
  try {
    tab.opener = null
  } catch {
    // Some browsers keep `opener` read-only; the tab still works.
  }
  return tab
}

/**
 * Send the tab opened by `openSignInTab` to `url`. False when there is no tab
 * or it was closed, so the page offers a "Continue to GitHub" link instead.
 */
export function sendSignInTab(tab: Window | null, url: string): boolean {
  if (!tab || tab.closed) return false
  try {
    tab.location.href = url
    return true
  } catch {
    return false
  }
}

/** Close a sign-in tab that will not be used (the poll could not start). */
export function closeSignInTab(tab: Window | null): void {
  try {
    if (tab && !tab.closed) tab.close()
  } catch {
    // Nothing to close.
  }
}
