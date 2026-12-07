import { useCallback, useEffect, useRef } from 'react'

/** iOS sheet curve (Vaul): very steep start, gentle settle. */
const SHEET_EASE = 'cubic-bezier(0.32, 0.72, 0, 1)'
/** A drag that does not dismiss snaps back fast; a dismiss leaves fast too. */
const SHEET_SETTLE_MS = 200
/** A move sample older than this at release is a hold, not a flick. */
const STALE_VELOCITY_MS = 100
/** Pull past the rest edge: the surface follows a fifth of the finger. */
const RUBBER_BAND = 0.2

/** Interactive controls inside a sheet header that should not start a drag carry this attribute. */
export const SHEET_DRAG_IGNORE_ATTR = 'data-sheet-drag-ignore'

/** The backdrop rendered just before a sheet's content (`data-sheet-overlay`). */
function overlayOf(content: HTMLElement): HTMLElement | null {
  const prev = content.previousElementSibling
  return prev instanceof HTMLElement && prev.hasAttribute('data-sheet-overlay') ? prev : null
}

/** Read the live rendered X or Y translation (px) so mid-flight catches never jump. */
function readTranslateAxis(el: HTMLElement, axis: 'x' | 'y'): number {
  const transform = getComputedStyle(el).transform || el.style.transform
  if (!transform || transform === 'none') return 0
  if (typeof DOMMatrixReadOnly === 'function') {
    try {
      const matrix = new DOMMatrixReadOnly(transform)
      const value = axis === 'x' ? matrix.m41 : matrix.m42
      if (Number.isFinite(value)) return value
    } catch {
      // Fall through to regex parsing when DOMMatrixReadOnly rejects a string.
    }
  }
  const matrixMatch = transform.match(/matrix(3d)?\(([^)]+)\)/)
  if (matrixMatch) {
    const parts = matrixMatch[2].split(',').map((part) => Number.parseFloat(part.trim()))
    const value = matrixMatch[1]
      ? axis === 'x'
        ? parts[12]
        : parts[13]
      : axis === 'x'
        ? parts[4]
        : parts[5]
    return Number.isFinite(value) ? value : 0
  }
  if (axis === 'x') {
    const match = transform.match(/translate(?:3d|X)\((-?[\d.]+)px/)
    if (match) {
      const value = Number.parseFloat(match[1])
      return Number.isFinite(value) ? value : 0
    }
    return 0
  }
  const match = transform.match(/translate(?:3d|Y)\((?:[^,]+,\s*)?(-?[\d.]+)px/)
  if (match) {
    const value = Number.parseFloat(match[1])
    return Number.isFinite(value) ? value : 0
  }
  return 0
}

/** Move a bottom sheet to `y` and fade the backdrop proportionally. */
function placeBottomSheet(
  content: HTMLElement,
  y: number,
  height: number,
  transition: string
): void {
  content.style.transition = transition
  content.style.transform = y === 0 ? '' : `translate3d(0, ${y}px, 0)`
  const overlay = overlayOf(content)
  if (overlay) {
    overlay.style.transition = transition.replace('transform', 'opacity')
    const progress = Math.min(1, Math.max(0, y / (height || 1)))
    overlay.style.opacity = y <= 0 ? '' : String(1 - progress)
  }
}

/** Move a left drawer to `x` and fade the backdrop proportionally. */
function placeLeftDrawer(content: HTMLElement, x: number, width: number, transition: string): void {
  content.style.transition = transition
  content.style.transform = x === 0 ? '' : `translate3d(${x}px, 0, 0)`
  const overlay = overlayOf(content)
  if (overlay) {
    overlay.style.transition = transition.replace('transform', 'opacity')
    const progress = Math.min(1, Math.max(0, -x / (width || 1)))
    overlay.style.opacity = x >= 0 ? '' : String(1 - progress)
  }
}

/** Clear inline gesture styles after snap-back so a later X/Esc close plays its exit animation. */
function clearSnapBackInlineStyles(content: HTMLElement): void {
  content.style.animation = ''
  content.style.transition = ''
  const overlay = overlayOf(content)
  if (overlay) {
    overlay.style.transition = ''
    overlay.style.opacity = ''
  }
}

/** Movement before a press becomes a bottom-sheet drag, so taps on Back and the handle stay taps. */
const SHEET_DRAG_SLOP_PX = 4
/** Release speed that dismisses a bottom sheet on its own (px/ms, a flick). */
const SHEET_DISMISS_VELOCITY = 0.11

/**
 * Interruptible drag-to-dismiss for a phone bottom sheet: while the finger is
 * down the sheet follows 1:1 (rubber-banding upward at 0.2×) and the backdrop
 * fades with the drag; on release a pull past min(64px, 15% of the sheet) or a
 * downward flick closes the sheet from where it is, else it snaps back.
 * Catching the sheet mid-close or mid-snap-back cancels the settle and resumes
 * 1:1 tracking from its signed live position without treating Radix's entry
 * animation as a drag.
 */
export function useSheetDrag(
  contentRef: React.RefObject<HTMLDivElement>,
  closeRef: React.RefObject<HTMLButtonElement>,
  reduced: boolean
): {
  onPointerDown: (event: React.PointerEvent<HTMLDivElement>) => void
  onClickCapture: (event: React.MouseEvent<HTMLDivElement>) => void
} {
  const drag = useRef<{
    id: number
    startY: number
    baseY: number
    y: number
    lastY: number
    lastT: number
    velocity: number
    dragging: boolean
    height: number
  } | null>(null)
  const dismissTimerRef = useRef<number | null>(null)
  const settleTimerRef = useRef<number | null>(null)
  const swallowTimerRef = useRef<number | null>(null)
  const settlingRef = useRef(false)
  const swallowClick = useRef(false)

  const clearSwallow = useCallback(() => {
    if (swallowTimerRef.current !== null) {
      window.clearTimeout(swallowTimerRef.current)
      swallowTimerRef.current = null
    }
    swallowClick.current = false
  }, [])

  const armSwallow = useCallback(() => {
    clearSwallow()
    swallowClick.current = true
    // Release the suppression after the current turn if no click fires for this release.
    swallowTimerRef.current = window.setTimeout(() => {
      swallowTimerRef.current = null
      swallowClick.current = false
    }, 0)
  }, [clearSwallow])

  const onMove = useCallback(
    (event: PointerEvent) => {
      const state = drag.current
      const content = contentRef.current
      if (!state || !content || event.pointerId !== state.id) return
      const dy = event.clientY - state.startY
      if (!state.dragging) {
        if (Math.abs(dy) < SHEET_DRAG_SLOP_PX) return
        state.dragging = true
        state.height = content.offsetHeight
        content.setAttribute('data-drag-settled', '')
        content.style.animation = 'none'
        ;(event.target as Element | null)?.setPointerCapture?.(event.pointerId)
      }
      const now = event.timeStamp
      const dt = Math.max(1, now - state.lastT)
      state.velocity = (event.clientY - state.lastY) / dt
      state.lastY = event.clientY
      state.lastT = now
      const rawY = state.baseY + dy
      state.y = rawY >= 0 ? rawY : rawY * RUBBER_BAND
      placeBottomSheet(content, state.y, state.height, 'none')
    },
    [contentRef]
  )

  const onUp = useCallback(
    (event: PointerEvent) => {
      const state = drag.current
      const content = contentRef.current
      if (!state || event.pointerId !== state.id) return
      drag.current = null
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
      if (!state.dragging || !content) return
      const cancelled = event.type === 'pointercancel'
      if (!cancelled) {
        armSwallow()
      }
      const velocity = event.timeStamp - state.lastT > STALE_VELOCITY_MS ? 0 : state.velocity
      const threshold = Math.min(64, state.height * 0.15)
      const dismiss =
        !cancelled && (state.y > threshold || (velocity > SHEET_DISMISS_VELOCITY && state.y > 0))
      const settle = reduced ? 'none' : `transform ${SHEET_SETTLE_MS}ms ${SHEET_EASE}`
      if (!dismiss) {
        placeBottomSheet(content, 0, state.height, settle)
        if (reduced) {
          settlingRef.current = false
          clearSnapBackInlineStyles(content)
          return
        }
        settlingRef.current = true
        settleTimerRef.current = window.setTimeout(() => {
          settleTimerRef.current = null
          settlingRef.current = false
          clearSnapBackInlineStyles(content)
        }, SHEET_SETTLE_MS)
        return
      }
      content.setAttribute('data-drag-dismissed', '')
      const overlay = overlayOf(content)
      if (overlay) overlay.style.animation = 'none'
      const close = (): void => {
        dismissTimerRef.current = null
        settlingRef.current = false
        clearSwallow()
        closeRef.current?.click()
      }
      if (reduced) {
        close()
        return
      }
      settlingRef.current = true
      placeBottomSheet(content, state.height, state.height, settle)
      dismissTimerRef.current = window.setTimeout(close, SHEET_SETTLE_MS)
    },
    [armSwallow, clearSwallow, contentRef, closeRef, onMove, reduced]
  )

  useEffect(
    () => () => {
      if (dismissTimerRef.current !== null) {
        window.clearTimeout(dismissTimerRef.current)
        dismissTimerRef.current = null
      }
      if (settleTimerRef.current !== null) {
        window.clearTimeout(settleTimerRef.current)
        settleTimerRef.current = null
      }
      clearSwallow()
      settlingRef.current = false
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    },
    [clearSwallow, onMove, onUp]
  )

  const onPointerDown = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      if (event.button !== 0 || drag.current) return
      if (event.target instanceof Element && event.target.closest(`[${SHEET_DRAG_IGNORE_ATTR}]`)) {
        return
      }
      const content = contentRef.current
      let caught = false
      if (dismissTimerRef.current !== null) {
        window.clearTimeout(dismissTimerRef.current)
        dismissTimerRef.current = null
        caught = true
        content?.removeAttribute('data-drag-dismissed')
      }
      if (settleTimerRef.current !== null) {
        window.clearTimeout(settleTimerRef.current)
        settleTimerRef.current = null
        caught = true
      }
      if (settlingRef.current) {
        settlingRef.current = false
        caught = true
      }
      let baseY = 0
      let liveY = 0
      if (caught && content) {
        liveY = readTranslateAxis(content, 'y')
        // Convert rubber-banded upward offsets back to unscaled drag space so tracking never jumps.
        baseY = liveY < 0 ? liveY / RUBBER_BAND : liveY
        content.setAttribute('data-drag-settled', '')
        content.style.animation = 'none'
        placeBottomSheet(content, liveY, content.offsetHeight, 'none')
      }
      drag.current = {
        id: event.pointerId,
        startY: event.clientY,
        baseY,
        y: liveY,
        lastY: event.clientY,
        lastT: event.timeStamp,
        velocity: 0,
        dragging: caught,
        height: content?.offsetHeight ?? 0
      }
      window.addEventListener('pointermove', onMove)
      window.addEventListener('pointerup', onUp)
      window.addEventListener('pointercancel', onUp)
    },
    [contentRef, onMove, onUp]
  )

  const onClickCapture = useCallback(
    (event: React.MouseEvent<HTMLDivElement>) => {
      if (!swallowClick.current) return
      clearSwallow()
      event.preventDefault()
      event.stopPropagation()
    },
    [clearSwallow]
  )

  return { onPointerDown, onClickCapture }
}

const DRAWER_SWIPE_SLOP_PX = 8
const DRAWER_DISMISS_VELOCITY = 0.15

/**
 * Spatial-consistency swipe-left-to-dismiss for a left drawer: locks axis only
 * when horizontal movement dominates (so vertical list scrolling stays native),
 * tracks 1:1 with linked overlay opacity, rubber-bands rightward pulls, and
 * remains interruptible if caught mid-settle without treating Radix's entry
 * animation as a drag.
 */
export function useDrawerSwipeDismiss(
  contentRef: React.RefObject<HTMLDivElement>,
  onDismiss: () => void,
  reduced: boolean
): {
  onPointerDown: (event: React.PointerEvent<HTMLDivElement>) => void
  onClickCapture: (event: React.MouseEvent<HTMLDivElement>) => void
} {
  const drag = useRef<{
    id: number
    startX: number
    startY: number
    baseX: number
    x: number
    lastX: number
    lastT: number
    velocity: number
    dragging: boolean
    width: number
  } | null>(null)
  const dismissTimerRef = useRef<number | null>(null)
  const settleTimerRef = useRef<number | null>(null)
  const swallowTimerRef = useRef<number | null>(null)
  const settlingRef = useRef(false)
  const swallowClick = useRef(false)
  const onDismissRef = useRef(onDismiss)
  onDismissRef.current = onDismiss
  const onUpRef = useRef<(event: PointerEvent) => void>(() => {})

  const clearSwallow = useCallback(() => {
    if (swallowTimerRef.current !== null) {
      window.clearTimeout(swallowTimerRef.current)
      swallowTimerRef.current = null
    }
    swallowClick.current = false
  }, [])

  const armSwallow = useCallback(() => {
    clearSwallow()
    swallowClick.current = true
    swallowTimerRef.current = window.setTimeout(() => {
      swallowTimerRef.current = null
      swallowClick.current = false
    }, 0)
  }, [clearSwallow])

  const onMove = useCallback(
    (event: PointerEvent) => {
      const state = drag.current
      const content = contentRef.current
      if (!state || !content || event.pointerId !== state.id) return
      const dx = event.clientX - state.startX
      const dy = event.clientY - state.startY
      if (!state.dragging) {
        if (Math.hypot(dx, dy) < DRAWER_SWIPE_SLOP_PX) return
        if (Math.abs(dy) >= Math.abs(dx) || (state.baseX === 0 && dx > 0)) {
          drag.current = null
          window.removeEventListener('pointermove', onMove)
          window.removeEventListener('pointerup', onUpRef.current)
          window.removeEventListener('pointercancel', onUpRef.current)
          return
        }
        state.dragging = true
        state.width = content.offsetWidth
        content.setAttribute('data-drag-settled', '')
        content.style.animation = 'none'
      }
      const now = event.timeStamp
      const dt = Math.max(1, now - state.lastT)
      state.velocity = (event.clientX - state.lastX) / dt
      state.lastX = event.clientX
      state.lastT = now
      const rawX = state.baseX + dx
      state.x = rawX <= 0 ? rawX : rawX * RUBBER_BAND
      placeLeftDrawer(content, state.x, state.width, 'none')
    },
    [contentRef]
  )

  const onUp = useCallback(
    (event: PointerEvent) => {
      const state = drag.current
      const content = contentRef.current
      if (!state || event.pointerId !== state.id) return
      drag.current = null
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
      if (!state.dragging || !content) return
      const cancelled = event.type === 'pointercancel'
      if (!cancelled) {
        armSwallow()
      }
      const velocity = event.timeStamp - state.lastT > STALE_VELOCITY_MS ? 0 : state.velocity
      const threshold = Math.min(80, state.width * 0.2)
      const dismiss =
        !cancelled && (state.x < -threshold || (velocity < -DRAWER_DISMISS_VELOCITY && state.x < 0))
      const settle = reduced ? 'none' : `transform ${SHEET_SETTLE_MS}ms ${SHEET_EASE}`
      if (!dismiss) {
        placeLeftDrawer(content, 0, state.width, settle)
        if (reduced) {
          settlingRef.current = false
          clearSnapBackInlineStyles(content)
          return
        }
        settlingRef.current = true
        settleTimerRef.current = window.setTimeout(() => {
          settleTimerRef.current = null
          settlingRef.current = false
          clearSnapBackInlineStyles(content)
        }, SHEET_SETTLE_MS)
        return
      }
      content.setAttribute('data-drag-dismissed', '')
      const overlay = overlayOf(content)
      if (overlay) overlay.style.animation = 'none'
      const finish = (): void => {
        dismissTimerRef.current = null
        settlingRef.current = false
        clearSwallow()
        onDismissRef.current()
      }
      if (reduced) {
        finish()
        return
      }
      settlingRef.current = true
      placeLeftDrawer(content, -state.width, state.width, settle)
      dismissTimerRef.current = window.setTimeout(finish, SHEET_SETTLE_MS)
    },
    [armSwallow, clearSwallow, contentRef, onMove, reduced]
  )
  onUpRef.current = onUp

  useEffect(
    () => () => {
      if (dismissTimerRef.current !== null) {
        window.clearTimeout(dismissTimerRef.current)
        dismissTimerRef.current = null
      }
      if (settleTimerRef.current !== null) {
        window.clearTimeout(settleTimerRef.current)
        settleTimerRef.current = null
      }
      clearSwallow()
      settlingRef.current = false
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    },
    [clearSwallow, onMove, onUp]
  )

  const onPointerDown = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      if (event.button !== 0 || drag.current) return
      if (
        event.target instanceof Element &&
        event.target.closest(
          `input, textarea, select, [contenteditable="true"], [${SHEET_DRAG_IGNORE_ATTR}]`
        )
      ) {
        return
      }
      const content = contentRef.current
      let caught = false
      if (dismissTimerRef.current !== null) {
        window.clearTimeout(dismissTimerRef.current)
        dismissTimerRef.current = null
        caught = true
        content?.removeAttribute('data-drag-dismissed')
      }
      if (settleTimerRef.current !== null) {
        window.clearTimeout(settleTimerRef.current)
        settleTimerRef.current = null
        caught = true
      }
      if (settlingRef.current) {
        settlingRef.current = false
        caught = true
      }
      let baseX = 0
      let liveX = 0
      if (caught && content) {
        liveX = readTranslateAxis(content, 'x')
        // Convert rubber-banded rightward offsets back to unscaled drag space so tracking never jumps.
        baseX = liveX > 0 ? liveX / RUBBER_BAND : liveX
        content.setAttribute('data-drag-settled', '')
        content.style.animation = 'none'
        placeLeftDrawer(content, liveX, content.offsetWidth, 'none')
      }
      drag.current = {
        id: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        baseX,
        x: liveX,
        lastX: event.clientX,
        lastT: event.timeStamp,
        velocity: 0,
        dragging: caught,
        width: content?.offsetWidth ?? 0
      }
      window.addEventListener('pointermove', onMove)
      window.addEventListener('pointerup', onUp)
      window.addEventListener('pointercancel', onUp)
    },
    [contentRef, onMove, onUp]
  )

  const onClickCapture = useCallback(
    (event: React.MouseEvent<HTMLDivElement>) => {
      if (!swallowClick.current) return
      clearSwallow()
      event.preventDefault()
      event.stopPropagation()
    },
    [clearSwallow]
  )

  return { onPointerDown, onClickCapture }
}
