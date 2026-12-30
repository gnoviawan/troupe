import { isHostedWebClient } from './hosted-mode'

const STORAGE_KEY = 'troupe.connect.pendingHostLinkCode'
const LINK_PATH = '/link'

/**
 * Move a `troupe-server connect` link (`/link?code=…`) out of the address bar
 * into this tab's session storage before anything else runs. The code then
 * never reaches browser history, a Referer header or the GitHub sign-in
 * `redirect_uri`, and it survives the sign-in round trip in this tab.
 */
export function captureHostLinkCode(hosted = isHostedWebClient()): void {
  if (!hosted || typeof window === 'undefined') return
  const { pathname, search, hash } = window.location
  if (pathname.replace(/\/+$/, '') !== LINK_PATH) return
  const code = new URLSearchParams(search).get('code')?.trim()
  if (code) {
    try {
      window.sessionStorage.setItem(STORAGE_KEY, code)
    } catch {
      // Without session storage the link cannot survive sign-in; the lobby opens instead.
    }
  }
  window.history.replaceState(null, '', `/${hash}`)
}

export function readPendingHostLinkCode(): string | null {
  try {
    return window.sessionStorage.getItem(STORAGE_KEY)
  } catch {
    return null
  }
}

export function clearPendingHostLinkCode(): void {
  try {
    window.sessionStorage.removeItem(STORAGE_KEY)
  } catch {
    // Nothing stored.
  }
}
