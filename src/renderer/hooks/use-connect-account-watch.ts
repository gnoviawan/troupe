import { useEffect } from 'react'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useConnectionStatusStore } from '@/stores/connection-status-store'

/** How often a visible, signed-in window re-reads its Connect account. */
export const ACCOUNT_WATCH_MS = 30_000
/** Focus changes and a flapping link never read it more often than this. */
export const ACCOUNT_WATCH_MIN_GAP_MS = 5_000

/**
 * Keep this device's computers current with no panel open (#3461): re-read the account
 * every 30 s while the window is visible, and right away when it is looked at again, the
 * network returns, or the link to a computer drops. Connect closes the relay of a computer
 * that leaves the account, so that drop is how the change arrives without waiting. The
 * Rune twin is `account_watch.rs`.
 */
export function useConnectAccountWatch(): void {
  const signedIn = useTroupeConnectStore((s) => s.session !== null)

  useEffect(() => {
    if (!signedIn) return
    // Launch, sign-in and an open panel read the account themselves.
    let readAt = Date.now()
    let wanted = false
    let timer: ReturnType<typeof setTimeout> | undefined

    const tick = (): void => {
      clearTimeout(timer)
      if (document.visibilityState !== 'visible') return
      const now = Date.now()
      const due = readAt + (wanted ? ACCOUNT_WATCH_MIN_GAP_MS : ACCOUNT_WATCH_MS)
      if (now < due) {
        timer = setTimeout(tick, due - now)
        return
      }
      readAt = now
      // A read on its way may predate the change, so one more follows it.
      wanted = useTroupeConnectStore.getState().loading
      if (!wanted) void useTroupeConnectStore.getState().refresh({ background: true })
      timer = setTimeout(tick, wanted ? ACCOUNT_WATCH_MIN_GAP_MS : ACCOUNT_WATCH_MS)
    }
    const readSoon = (): void => {
      wanted = true
      tick()
    }

    tick()
    window.addEventListener('focus', readSoon)
    window.addEventListener('online', readSoon)
    document.addEventListener('visibilitychange', readSoon)
    const stopReads = useTroupeConnectStore.subscribe((state, prev) => {
      if (state.loading && !prev.loading) readAt = Date.now()
    })
    const stopChannel = useConnectionStatusStore.subscribe((state, prev) => {
      if (prev.controlChannel === 'connected' && state.controlChannel !== 'connected') readSoon()
    })
    return () => {
      clearTimeout(timer)
      window.removeEventListener('focus', readSoon)
      window.removeEventListener('online', readSoon)
      document.removeEventListener('visibilitychange', readSoon)
      stopReads()
      stopChannel()
    }
  }, [signedIn])
}
