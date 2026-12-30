import { useEffect } from 'react'
import { toast } from 'sonner'

/** Query marker the Rune page adds when its wasm cannot start. */
export const RUNE_BOOT_FALLBACK_PARAM = 'fallback'

/** The server's client choice. `?ui=react` alone sets the year-long React cookie. */
const UI_PARAM = 'ui'

/** Whether `search` is the Rune boot-failure hand-off (`?ui=react&fallback=1`). */
export function isRuneBootFallback(search: string): boolean {
  return new URLSearchParams(search).get(RUNE_BOOT_FALLBACK_PARAM) === '1'
}

/**
 * The one-time notice for a browser the Rune web client sent back to the
 * classic client. The server already made that choice session-only, so this
 * only reports it. Both `ui` and the marker leave the address bar: a reload or
 * a restored tab sending `?ui=react` would make the choice sticky for a year.
 * Mounted once at both app roots.
 */
export function useRuneBootFallbackNotice(): void {
  useEffect(() => {
    if (typeof window === 'undefined' || !isRuneBootFallback(window.location.search)) return
    toast.error('Rune could not start in this browser', {
      description: 'You are on the classic client for this session.',
      duration: 8000
    })
    const url = new URL(window.location.href)
    url.searchParams.delete(RUNE_BOOT_FALLBACK_PARAM)
    url.searchParams.delete(UI_PARAM)
    window.history.replaceState(window.history.state, '', `${url.pathname}${url.search}${url.hash}`)
  }, [])
}
