import { renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useMorphLanded } from './use-morph-landed'

/** jsdom has no DOMMatrix: enough of one for `translate(x, y) scale(s)`. */
class FakeMatrix {
  a = 1
  d = 1
  m41 = 0
  m42 = 0
  constructor(transform: string) {
    const t = /translate\(([-\d.]+)px,\s*([-\d.]+)px\)/.exec(transform)
    if (t) {
      this.m41 = Number(t[1])
      this.m42 = Number(t[2])
    }
    const s = /scale\(([-\d.]+)\)/.exec(transform)
    if (s) this.a = this.d = Number(s[1])
  }
}

interface Box {
  left: number
  top: number
  width: number
  height: number
}

/**
 * Draw `el` the way Motion does: at its final box plus a translate and a scale
 * about the centre. jsdom has no layout, so the drawn rect is stubbed.
 */
function draw(el: HTMLElement, end: Box, t: { x?: number; y?: number; scale?: number } = {}) {
  const { x = 0, y = 0, scale = 1 } = t
  el.style.transform = x || y || scale !== 1 ? `translate(${x}px, ${y}px) scale(${scale})` : 'none'
  const width = end.width * scale
  const height = end.height * scale
  const left = end.left + end.width / 2 + x - width / 2
  const top = end.top + end.height / 2 + y - height / 2
  el.getBoundingClientRect = () => DOMRect.fromRect({ x: left, y: top, width, height })
}

const FRAME_END: Box = { left: 0, top: 600, width: 760, height: 48 }
const ROW_END: Box = { left: 133, top: 611, width: 488, height: 26 }

const tick = () => new Promise((resolve) => setTimeout(resolve, 50))

describe('useMorphLanded', () => {
  let frame: HTMLDivElement
  let row: HTMLDivElement
  beforeEach(() => {
    vi.stubGlobal('DOMMatrixReadOnly', FakeMatrix)
    frame = document.createElement('div')
    frame.setAttribute('data-composer-morph', 'frame')
    row = document.createElement('div')
    frame.append(row)
    document.body.append(frame)
  })
  afterEach(() => {
    frame.remove()
    vi.unstubAllGlobals()
  })

  it('waits while the composer is more than 2px from its final rect', async () => {
    draw(frame, FRAME_END, { y: -40, scale: 1.2 })
    draw(row, ROW_END)
    const { result } = renderHook(() => useMorphLanded(true, { current: row }))
    await tick()
    expect(result.current).toBe(false)
    // 2.5px of travel left on the frame.
    draw(frame, FRAME_END, { y: -2.5 })
    await tick()
    expect(result.current).toBe(false)
    // 1% of scale on a 760px frame is 7.6px of width: still travelling.
    draw(frame, FRAME_END, { scale: 1.01 })
    await tick()
    expect(result.current).toBe(false)
    // 0.4% is 1.5px at each edge but 3px of width: the size counts too.
    draw(frame, FRAME_END, { scale: 1.004 })
    await tick()
    expect(result.current).toBe(false)
  })

  it('lands within 2px of the final rect, before the transform is gone', async () => {
    draw(frame, FRAME_END, { y: -10 })
    draw(row, ROW_END, { x: 4 })
    const { result } = renderHook(() => useMorphLanded(true, { current: row }))
    await tick()
    expect(result.current).toBe(false)
    draw(frame, FRAME_END, { y: -1.5, scale: 1.002 })
    draw(row, ROW_END, { x: 1 })
    await waitFor(() => expect(result.current).toBe(true))
  })

  it('measures the row inside its frame', async () => {
    draw(frame, FRAME_END)
    // The row alone is 6px from its place.
    draw(row, ROW_END, { y: 6 })
    const { result } = renderHook(() => useMorphLanded(true, { current: row }))
    await tick()
    expect(result.current).toBe(false)
    draw(row, ROW_END, { y: 0.5 })
    await waitFor(() => expect(result.current).toBe(true))
  })

  it('resets when the morph ends', async () => {
    const { result, rerender } = renderHook(
      ({ morphing }) => useMorphLanded(morphing, { current: row }),
      { initialProps: { morphing: true } }
    )
    await waitFor(() => expect(result.current).toBe(true))
    rerender({ morphing: false })
    expect(result.current).toBe(false)
  })
})
