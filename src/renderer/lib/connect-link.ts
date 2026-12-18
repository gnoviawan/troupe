import { parseConnectHostUrl } from './host-management'
import { logFrontendError } from './log-api'
import { openerApi } from './tauri-opener-api'

/** Shown when a pasted link is not an http(s) host or pairing link. */
export const CONNECT_LINK_INVALID = 'Enter a valid http:// or https:// host or pairing link.'

/**
 * Open a pasted host or pairing link, the Add host path: the desktop app hands
 * it to the system browser, a web page goes to it. Returns the error to show,
 * or `null` once the link is opened.
 */
export function openConnectLink(raw: string, desktop: boolean): string | null {
  const parsed = parseConnectHostUrl(raw)
  if (!parsed) return CONNECT_LINK_INVALID
  // The link's fragment carries the pairing secret: log the origin only.
  void logFrontendError({
    level: 'info',
    source: 'openConnectLink',
    message: `opening a pasted host link (${new URL(parsed).origin})`
  })
  if (desktop) void openerApi.openUrlWithSystemBrowser(parsed)
  else if (typeof window !== 'undefined') window.location.assign(parsed)
  return null
}
