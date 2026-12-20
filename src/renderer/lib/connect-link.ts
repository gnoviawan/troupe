import { parseConnectHostUrl } from './host-management'
import { logFrontendError } from './log-api'
import { openerApi } from './tauri-opener-api'

/** Shown when a pasted link is not an http(s) host or pairing link. */
export const CONNECT_LINK_INVALID = 'Enter a valid http:// or https:// host or pairing link.'

/**
 * Open a pasted host or pairing link, the Add host path: the desktop app hands
 * it to the system browser, a web page goes to it. Resolves to the error to
 * show (an invalid link, or the browser that would not open), or `null` once
 * the link is opened.
 */
export async function openConnectLink(raw: string, desktop: boolean): Promise<string | null> {
  const parsed = parseConnectHostUrl(raw)
  if (!parsed) return CONNECT_LINK_INVALID
  // The link's fragment carries the pairing secret: log the origin only.
  void logFrontendError({
    level: 'info',
    source: 'openConnectLink',
    message: `opening a pasted host link (${new URL(parsed).origin})`
  })
  if (desktop) {
    const opened = await openerApi.openUrlWithSystemBrowser(parsed)
    if (!opened.success) {
      void logFrontendError({
        level: 'warn',
        source: 'openConnectLink',
        message: `the system browser did not open the link: ${opened.error}`
      })
      return opened.error || 'Could not open this link in your browser.'
    }
  } else if (typeof window !== 'undefined') window.location.assign(parsed)
  return null
}
