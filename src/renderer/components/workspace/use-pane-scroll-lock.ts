import { type RefObject, useEffect, useRef } from 'react'
import { describeElement } from '@/hooks/use-osk-viewport'
import { logFrontendError } from '@/lib/log-api'

/** One log per burst: scroll events fire per frame while something drives the offset. */
const LOG_COOLDOWN_MS = 1000

/**
 * Keep a clipping wrapper at offset 0 (#2324).
 *
 * The pane body only clips its tabs. As `overflow: hidden` it was still a
 * scroll container: `scrollIntoView`, `focus()` and ProseMirror's caret reveal
 * gave it a `scrollTop` that nothing reset, so every tab in the pane showed
 * shifted up above an empty band. It is `overflow-clip` now, which no API can
 * scroll. This guard covers an engine without `overflow: clip` (WebKit before
 * Safari 16): it puts the offset back and logs what had focus, so the trigger
 * can be read from the log.
 */
export function usePaneScrollLock(
  ref: RefObject<HTMLElement | null>,
  describeContext: () => string
): void {
  const describeRef = useRef(describeContext)
  describeRef.current = describeContext

  useEffect(() => {
    const el = ref.current
    if (!el) return
    let lastLogAt = Number.NEGATIVE_INFINITY

    const onScroll = (): void => {
      const top = el.scrollTop
      const left = el.scrollLeft
      if (top === 0 && left === 0) return
      el.scrollTop = 0
      el.scrollLeft = 0
      const now = performance.now()
      if (now - lastLogAt < LOG_COOLDOWN_MS) return
      lastLogAt = now
      const active = document.activeElement
      const focus =
        active && active !== document.body && active !== document.documentElement
          ? describeElement(active)
          : 'none'
      void logFrontendError({
        level: 'warn',
        source: 'pane-scroll-lock',
        message: `reset clipped pane offset top=${Math.round(top)} left=${Math.round(left)} focus=${focus} ${describeRef.current()}`
      })
    }

    el.addEventListener('scroll', onScroll, { passive: true })
    return () => el.removeEventListener('scroll', onScroll)
  }, [ref])
}
