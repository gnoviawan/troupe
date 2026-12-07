/**
 * Waits for a programmatic scroll to land. A smooth `scrollIntoView` takes
 * time in proportion to the distance (about 860ms for 2,300px), so a fixed
 * wait either cuts a long jump short or stalls a short one. This resolves on
 * the first of:
 *
 * - the container's `scrollend` event (where the browser fires it) once the
 *   offset has moved, so the tail of an earlier instant scroll can not end the
 *   wait before this one starts;
 * - its scroll offset holding still for `QUIET_MS` after it has moved, or
 *   after `START_GRACE_MS` with no movement at all (the target was already in
 *   view, or the container is at its end, so no scroll and no `scrollend`);
 * - `maxMs`, so a scroll that never reports can not hold the caller up.
 *
 * Returns a cancel function that drops the listener, frame and timer; after it
 * runs `onSettled` is never called.
 */

/** The offset must hold this long to count as landed. */
export const SCROLL_QUIET_MS = 90
/** A scroll that has not started moving by now is not going to. */
export const SCROLL_START_GRACE_MS = 140
/** Hard ceiling; longer than the longest smooth scroll the browsers run. */
export const SCROLL_SETTLE_MAX_MS = 1100

export function whenScrollSettled(
  scroller: HTMLElement,
  onSettled: () => void,
  maxMs: number = SCROLL_SETTLE_MAX_MS
): () => void {
  let done = false
  let frame = 0
  const startedAt = performance.now()
  let lastTop = scroller.scrollTop
  let lastMoveAt = startedAt
  let moved = false

  const finish = (): void => {
    if (done) return
    stop()
    onSettled()
  }
  const stop = (): void => {
    done = true
    cancelAnimationFrame(frame)
    window.clearTimeout(ceiling)
    scroller.removeEventListener('scrollend', onScrollEnd)
  }
  const sample = (now: number): void => {
    if (scroller.scrollTop === lastTop) return
    lastTop = scroller.scrollTop
    lastMoveAt = now
    moved = true
  }
  const onScrollEnd = (): void => {
    sample(performance.now())
    if (moved) finish()
  }
  const tick = (): void => {
    if (done) return
    const now = performance.now()
    sample(now)
    const still = now - lastMoveAt
    if (moved ? still >= SCROLL_QUIET_MS : now - startedAt >= SCROLL_START_GRACE_MS) {
      finish()
      return
    }
    frame = requestAnimationFrame(tick)
  }

  const ceiling = window.setTimeout(finish, maxMs)
  scroller.addEventListener('scrollend', onScrollEnd)
  frame = requestAnimationFrame(tick)
  return stop
}
