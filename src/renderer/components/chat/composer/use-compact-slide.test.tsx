import { render } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useCompactSlide } from './use-compact-slide'
import { COMPOSER_GLIDE_EASE, COMPOSER_GLIDE_MS } from './use-composer-fold'

/** A right-aligned pill: its right edge stays at 900; the content starts `inset` px left of it. */
let inset = 60
function Pill({ compact, reduced = false }: { compact: boolean; reduced?: boolean }) {
  const ref = useCompactSlide<HTMLButtonElement>(compact, reduced)
  return (
    <button type="button" ref={ref}>
      <span data-part="glyph" />
      <span data-part="name">Opus 4.5</span>
      {compact ? null : <span data-part="effort">Medium</span>}
    </button>
  )
}

describe('useCompactSlide', () => {
  let animate: ReturnType<typeof vi.fn>
  beforeEach(() => {
    animate = vi.fn(() => ({ cancel: vi.fn() }))
    Element.prototype.animate = animate as unknown as Element['animate']
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: Element
    ) {
      if (this.tagName === 'BUTTON') return DOMRect.fromRect({ x: 900 - inset, width: inset })
      return DOMRect.fromRect({ x: 900 - inset, width: 10 })
    })
  })
  afterEach(() => {
    vi.restoreAllMocks()
    delete (Element.prototype as Partial<Element>).animate
    inset = 60
  })

  it('slides the content from where it was when the pill widens on open', () => {
    const { rerender } = render(<Pill compact />)
    expect(animate).not.toHaveBeenCalled()
    inset = 126
    rerender(<Pill compact={false} />)
    const timing = { duration: COMPOSER_GLIDE_MS, easing: COMPOSER_GLIDE_EASE }
    // The pill clips its right edge; each child slides 66px from the right.
    expect(animate).toHaveBeenCalledWith(
      [{ clipPath: expect.stringContaining('inset(') }, { clipPath: expect.any(String) }],
      timing
    )
    const slides = animate.mock.calls.filter(([frames]) => 'transform' in frames[0])
    expect(slides).toHaveLength(3)
    expect(slides[0]?.[0]).toEqual([{ transform: 'translateX(66px)' }, { transform: 'none' }])
  })

  it('slides back from the left when it narrows on fold', () => {
    inset = 126
    const { rerender } = render(<Pill compact={false} />)
    inset = 60
    rerender(<Pill compact />)
    const slides = animate.mock.calls.filter(([frames]) => 'transform' in frames[0])
    expect(slides[0]?.[0]).toEqual([{ transform: 'translateX(-66px)' }, { transform: 'none' }])
  })

  it('does not slide with reduced motion, or on a render that keeps the width state', () => {
    const { rerender } = render(<Pill compact reduced />)
    inset = 126
    rerender(<Pill compact={false} reduced />)
    rerender(<Pill compact={false} reduced />)
    expect(animate).not.toHaveBeenCalled()
  })

  describe('between flips', () => {
    const observers: { callback: () => void; targets: Element[] }[] = []
    const realResizeObserver = globalThis.ResizeObserver
    beforeEach(() => {
      observers.length = 0
      globalThis.ResizeObserver = class {
        targets: Element[] = []
        constructor(callback: () => void) {
          observers.push({ callback, targets: this.targets })
        }
        observe(target: Element) {
          this.targets.push(target)
        }
        disconnect() {
          this.targets.length = 0
        }
        unobserve() {}
      } as unknown as typeof ResizeObserver
    })
    afterEach(() => {
      globalThis.ResizeObserver = realResizeObserver
    })
    const resize = () => {
      for (const o of observers) if (o.targets.length > 0) o.callback()
    }

    function MaybePill({ show, compact }: { show: boolean; compact: boolean }) {
      const ref = useCompactSlide<HTMLButtonElement>(compact, false)
      if (!show) return null
      return (
        <button type="button" ref={ref}>
          <span data-part="name">Opus 4.5</span>
        </button>
      )
    }

    it('observes a pill that mounts after the hook and slides from its resized inset', () => {
      const { rerender } = render(<MaybePill show={false} compact />)
      rerender(<MaybePill show compact />)
      // The label widens between flips; the observer records the new inset.
      inset = 80
      resize()
      inset = 126
      rerender(<MaybePill show compact={false} />)
      const slides = animate.mock.calls.filter(([frames]) => 'transform' in frames[0])
      expect(slides[0]?.[0]).toEqual([{ transform: 'translateX(46px)' }, { transform: 'none' }])
    })

    it('measures a resize that lands mid-slide once the slide finishes', async () => {
      let playState = 'running'
      let finish = () => {}
      const finished = new Promise<void>((resolve) => {
        finish = () => {
          playState = 'finished'
          resolve()
        }
      })
      animate.mockImplementation(() => ({
        cancel: vi.fn(),
        get playState() {
          return playState
        },
        finished
      }))
      const { rerender } = render(<Pill compact />)
      inset = 126
      rerender(<Pill compact={false} />)
      // The label changes while the slide runs: not measurable yet.
      inset = 140
      resize()
      finish()
      await finished
      await Promise.resolve()
      animate.mockClear()
      animate.mockImplementation(() => ({ cancel: vi.fn() }))
      inset = 60
      rerender(<Pill compact />)
      const slides = animate.mock.calls.filter(([frames]) => 'transform' in frames[0])
      expect(slides[0]?.[0]).toEqual([{ transform: 'translateX(-80px)' }, { transform: 'none' }])
    })
  })
})
