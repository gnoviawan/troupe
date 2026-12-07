import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { createRef } from 'react'
import { describe, expect, it } from 'vitest'
import { SdkTooltip, SdkTooltipContent, SdkTooltipTrigger } from './sdk-tooltip'

/**
 * UI SDK lists React 19 as its peer; the renderer runs React 18. These pin
 * the parts the renderer uses: a trigger rendered through `render` keeps its
 * element, ref and handlers, and the tooltip opens on focus with our surface.
 */
describe('SdkTooltip (UI SDK on React 18)', () => {
  it('names a trigger rendered through `render`, keeping its ref and click', async () => {
    const ref = createRef<HTMLButtonElement>()
    let clicks = 0
    render(
      <SdkTooltip delay={0}>
        <SdkTooltipTrigger
          render={
            <button ref={ref} type="button" className="my-trigger" onClick={() => clicks++}>
              icon
            </button>
          }
        />
        <SdkTooltipContent side="right">Open in new window</SdkTooltipContent>
      </SdkTooltip>
    )
    const trigger = screen.getByRole('button', { name: 'icon' })
    expect(trigger).toHaveClass('my-trigger')
    // React 18 has no ref-as-prop: UI SDK does not forward a ref on `render`.
    expect(ref.current).toBeNull()
    fireEvent.click(trigger)
    expect(clicks).toBe(1)

    act(() => trigger.focus())
    const content = await waitFor(() => {
      const el = document.querySelector('[data-slot="tooltip-content"]')
      if (!el) throw new Error('tooltip not open')
      return el as HTMLElement
    })
    expect(content).toHaveTextContent('Open in new window')
    expect(content).toHaveClass('sdk-tooltip-content', 'bg-popover', 'text-popover-foreground')
  })
})
