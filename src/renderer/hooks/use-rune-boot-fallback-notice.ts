import { useEffect } from 'react'
import { toast } from 'sonner'

/** Query marker the Rune page adds when its wasm cannot start. */
export const RUNE_BOOT_FALLBACK_PARAM = 'fallback'

/** Whether `search` is the Rune boot-failure hand-off (`?ui=react&fallback=1`). */
export function isRuneBootFallback(search: string): boolean {
  return new URLSearchParams(search).get(RUNE_BOOT_FALLBACK_PARAM) === '1'
}

/**
 * The one-time notice for a browser the Rune web client sent back to the
 * classic client. The server already made that choice session-only, so this
 * only reports it; the marker leaves the address bar so a reload stays quiet.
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
    window.history.replaceState(
      window.history.state,
      '',
      `${url.pathname}${url.search}${url.hash}`
    )
  }, [])
}
