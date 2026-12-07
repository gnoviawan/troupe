import { useLayoutEffect, useRef } from 'react'
import { COMPOSER_GLIDE_EASE, COMPOSER_GLIDE_MS } from './use-composer-fold'

/** Clips the pill at its right edge only, so content slides in from behind it. */
const CLIP_RIGHT = 'inset(-16px 0px -16px -400px)'

/**
 * A right-aligned composer control whose width changes with `compact` (the
 * model pill: "Opus 4.5" at rest, "Opus 4.5 Medium" open). The pill takes its
 * new width at once, the toolbar glide's start; its content then slides from
 * where it was on the glide's timing, so nothing jumps in one frame. Opening,
 * the new text enters from behind the pill's right edge (clipped, and faded
 * in by `useLabelReveal`). Reduced motion: no slide.
 *
 * It measures only when `compact` flips (and on mount). Between flips a
 * ResizeObserver keeps the last inset current, for a label that changes on
 * its own (another model), so a commit that changes nothing reads no layout:
 * the composer re-renders while a reply streams.
 */
export function useCompactSlide<T extends HTMLElement>(
  compact: boolean,
  reduced: boolean
): React.RefObject<T> {
  const ref = useRef<T>(null)
  /** Content start, measured from the pill's right edge, at the last commit. */
  const insetRef = useRef<number | null>(null)
  const compactRef = useRef(compact)
  const animsRef = useRef<Animation[]>([])

  useLayoutEffect(() => {
    const pill = ref.current
    const first = pill?.firstElementChild
    if (!pill || !first) return
    const changed = compactRef.current !== compact
    compactRef.current = compact
    if (!changed && insetRef.current !== null) return
    // Mid-slide, start from where the content is on screen, not where it was laid out.
    let slid = 0
    if (changed && animsRef.current.length > 0) {
      const transform = getComputedStyle(first).transform
      if (transform && transform !== 'none') slid = new DOMMatrixReadOnly(transform).m41
      for (const a of animsRef.current) a.cancel()
      animsRef.current = []
    }
    const inset = pill.getBoundingClientRect().right - first.getBoundingClientRect().left
    const from = insetRef.current === null ? null : insetRef.current - slid
    insetRef.current = inset
    if (!changed || from === null || reduced || typeof pill.animate !== 'function') return
    const dx = inset - from
    if (Math.abs(dx) < 0.5) return
    const timing = { duration: COMPOSER_GLIDE_MS, easing: COMPOSER_GLIDE_EASE }
    animsRef.current = [
      pill.animate([{ clipPath: CLIP_RIGHT }, { clipPath: CLIP_RIGHT }], timing),
      ...Array.from(pill.children).map((child) =>
        child.animate([{ transform: `translateX(${dx}px)` }, { transform: 'none' }], timing)
      )
    ]
  })

  // Resize observer callbacks run after layout, so reading the boxes there
  // forces nothing. Mid-slide the boxes include the slide's transform, so a
  // resize then is measured once the slide ends (a cancelled slide means a
  // flip, which measures for itself). The observer follows the pill element:
  // a selector that renders nothing at first mounts its pill later.
  const observedRef = useRef<{ pill: T; observer: ResizeObserver } | null>(null)
  const pendingRef = useRef(false)
  useLayoutEffect(() => {
    const pill = ref.current
    if (observedRef.current?.pill === pill) return
    observedRef.current?.observer.disconnect()
    observedRef.current = null
    if (!pill || typeof ResizeObserver === 'undefined') return
    const measure = (): void => {
      const first = pill.firstElementChild
      if (!first) return
      const running = animsRef.current.filter((a) => a.playState === 'running')
      if (running.length > 0) {
        if (pendingRef.current) return
        pendingRef.current = true
        void Promise.all(running.map((a) => a.finished)).then(
          () => {
            pendingRef.current = false
            measure()
          },
          () => {
            pendingRef.current = false
          }
        )
        return
      }
      insetRef.current = pill.getBoundingClientRect().right - first.getBoundingClientRect().left
    }
    const observer = new ResizeObserver(measure)
    observer.observe(pill)
    for (const child of Array.from(pill.children)) observer.observe(child)
    observedRef.current = { pill, observer }
  })

  useLayoutEffect(
    () => () => {
      for (const a of animsRef.current) a.cancel()
      observedRef.current?.observer.disconnect()
      observedRef.current = null
    },
    []
  )

  return ref
}
