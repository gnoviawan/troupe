import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  SCROLL_QUIET_MS,
  SCROLL_SETTLE_MAX_MS,
  SCROLL_START_GRACE_MS,
  whenScrollSettled
} from './scroll-settle'

/** A 16ms frame clock: rAF callbacks queue and `advance` runs them, firing due timers. */
function installClock() {
  let now = 0
  let nextId = 1
  const frames = new Map<number, () => void>()
  const timers = new Map<number, { at: number; fn: () => void }>()
  vi.spyOn(performance, 'now').mockImplementation(() => now)
  vi.stubGlobal('requestAnimationFrame', (cb: () => void) => {
    const id = nextId++
    frames.set(id, cb)
    return id
  })
  vi.stubGlobal('cancelAnimationFrame', (id: number) => frames.delete(id))
  vi.spyOn(window, 'setTimeout').mockImplementation(((fn: () => void, ms = 0) => {
    const id = nextId++
    timers.set(id, { at: now + ms, fn })
    return id
  }) as typeof window.setTimeout)
  vi.spyOn(window, 'clearTimeout').mockImplementation(((id: number) => {
    timers.delete(id)
  }) as typeof window.clearTimeout)
  return {
    advance(ms: number, onFrame?: (t: number) => void) {
      const end = now + ms
      while (now < end) {
        now += 16
        for (const [id, t] of [...timers]) {
          if (t.at <= now) {
            timers.delete(id)
            t.fn()
          }
        }
        onFrame?.(now)
        const due = [...frames]
        frames.clear()
        for (const [, cb] of due) cb()
      }
    }
  }
}

describe('whenScrollSettled', () => {
  let scroller: HTMLElement
  let clock: ReturnType<typeof installClock>
  beforeEach(() => {
    scroller = document.createElement('div')
    clock = installClock()
  })
  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('waits out a long smooth scroll instead of a fixed 320ms', () => {
    let settledAt = -1
    let topAtSettle = -1
    const settled = vi.fn(() => {
      settledAt = performance.now()
      topAtSettle = scroller.scrollTop
    })
    whenScrollSettled(scroller, settled)
    // ~860ms of travel over 2,300px: the old fixed wait fired at 320ms, mid-scroll.
    clock.advance(1000, (t) => {
      if (t <= 860) scroller.scrollTop = Math.round((t / 860) * 2300)
    })
    expect(settled).toHaveBeenCalledTimes(1)
    expect(settledAt).toBeGreaterThan(860)
    expect(settledAt).toBeLessThan(SCROLL_SETTLE_MAX_MS)
    expect(topAtSettle).toBeGreaterThan(2250)
  })

  it('does not settle while the offset is still moving', () => {
    const settled = vi.fn()
    whenScrollSettled(scroller, settled)
    clock.advance(600, (t) => {
      scroller.scrollTop = t
    })
    expect(settled).not.toHaveBeenCalled()
  })

  it('settles once the offset has held still for the quiet window', () => {
    const settled = vi.fn()
    whenScrollSettled(scroller, settled)
    clock.advance(64, (t) => {
      scroller.scrollTop = t
    })
    expect(settled).not.toHaveBeenCalled()
    clock.advance(SCROLL_QUIET_MS + 32)
    expect(settled).toHaveBeenCalledTimes(1)
  })

  it('settles on scrollend as soon as the offset has moved', () => {
    const settled = vi.fn()
    whenScrollSettled(scroller, settled)
    clock.advance(48, (t) => {
      scroller.scrollTop = t
    })
    scroller.scrollTop = 900
    scroller.dispatchEvent(new Event('scrollend'))
    expect(settled).toHaveBeenCalledTimes(1)
    clock.advance(2000)
    expect(settled).toHaveBeenCalledTimes(1)
  })

  it('ignores a scrollend that arrives before this scroll has moved', () => {
    const settled = vi.fn()
    whenScrollSettled(scroller, settled)
    scroller.dispatchEvent(new Event('scrollend'))
    expect(settled).not.toHaveBeenCalled()
  })

  it('takes the short path when nothing scrolls (target already in view)', () => {
    const settled = vi.fn()
    whenScrollSettled(scroller, settled)
    clock.advance(SCROLL_START_GRACE_MS - 32)
    expect(settled).not.toHaveBeenCalled()
    clock.advance(64)
    expect(settled).toHaveBeenCalledTimes(1)
  })

  it('gives up at the ceiling when the offset never stops moving', () => {
    const settled = vi.fn()
    whenScrollSettled(scroller, settled)
    clock.advance(SCROLL_SETTLE_MAX_MS + 32, (t) => {
      scroller.scrollTop = t
    })
    expect(settled).toHaveBeenCalledTimes(1)
  })

  it('cancel drops the listener, frame and timer so a stale wait never fires', () => {
    const settled = vi.fn()
    const cancel = whenScrollSettled(scroller, settled)
    cancel()
    scroller.scrollTop = 500
    scroller.dispatchEvent(new Event('scrollend'))
    clock.advance(SCROLL_SETTLE_MAX_MS + 100)
    expect(settled).not.toHaveBeenCalled()
  })
})
