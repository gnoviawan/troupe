import { type RefObject, useEffect, useState } from 'react'

/** Within 2px of the final rect (position and size): on screen it has landed. */
const LANDED_PX = 2

interface Box {
  left: number
  top: number
  width: number
  height: number
}

/**
 * Undo one Motion layout transform (translate, then scale about the centre)
 * on a box drawn on screen: where that box sits without it.
 */
function withoutTransform(box: Box, el: HTMLElement): Box {
  const transform = getComputedStyle(el).transform
  if (!transform || transform === 'none') return box
  const m = new DOMMatrixReadOnly(transform)
  const cx = box.left + box.width / 2 - m.m41
  const cy = box.top + box.height / 2 - m.m42
  const width = box.width / m.a
  const height = box.height / m.d
  return { left: cx - width / 2, top: cy - height / 2, width, height }
}

/** Largest gap between two boxes, in px: any edge, or the width or height. */
function gapPx(a: Box, b: Box): number {
  return Math.max(
    Math.abs(a.left - b.left),
    Math.abs(a.top - b.top),
    Math.abs(a.left + a.width - b.left - b.width),
    Math.abs(a.top + a.height - b.top - b.height),
    Math.abs(a.width - b.width),
    Math.abs(a.height - b.height)
  )
}

/**
 * How far the composer still is from its final rect. Motion draws the frame
 * and its row at their final layout boxes plus a transform each, so undoing
 * them gives the target: the frame's own, and the row's inside the frame.
 */
function remainingPx(frame: HTMLElement | null, row: HTMLElement): number {
  const rowNow = row.getBoundingClientRect()
  if (!frame) return gapPx(rowNow, withoutTransform(rowNow, row))
  const frameNow = frame.getBoundingClientRect()
  // Not laid out (hidden, or a test DOM): nothing on screen to wait for.
  if (frameNow.width === 0 || frameNow.height === 0) return 0
  const frameEnd = withoutTransform(frameNow, frame)
  // The row as it would sit in the landed frame, then without its own transform.
  const sx = frameEnd.width / frameNow.width
  const sy = frameEnd.height / frameNow.height
  const rowInFrame = {
    left: frameEnd.left + (rowNow.left - frameNow.left) * sx,
    top: frameEnd.top + (rowNow.top - frameNow.top) * sy,
    width: rowNow.width * sx,
    height: rowNow.height * sy
  }
  return Math.max(gapPx(frameNow, frameEnd), gapPx(rowNow, withoutTransform(rowInFrame, row)))
}

/**
 * True once the first-send morph has visually landed: the composer frame and
 * its row are within 2px of their final rects. Motion's own completion
 * comes later, after the spring's sub-pixel tail; the caller also ends the
 * wait then (`morphing` turns false), whichever comes first.
 */
export function useMorphLanded(morphing: boolean, rowRef: RefObject<HTMLElement>): boolean {
  const [landed, setLanded] = useState(false)
  if (!morphing && landed) setLanded(false)

  useEffect(() => {
    if (!morphing) return
    const row = rowRef.current
    if (!row) return
    const frame = row.closest<HTMLElement>('[data-composer-morph="frame"]')
    let id = requestAnimationFrame(function check() {
      if (remainingPx(frame, row) < LANDED_PX) setLanded(true)
      else id = requestAnimationFrame(check)
    })
    return () => cancelAnimationFrame(id)
  }, [morphing, rowRef])

  return landed
}
