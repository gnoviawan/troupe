import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { RailButton, RailTooltip, railButtonClass } from './rail-button'

function renderButton(props: Partial<React.ComponentProps<typeof RailButton>> = {}) {
  const onClick = vi.fn()
  render(
    <TooltipProvider>
      <RailButton
        label="Open canvas"
        aria-label="Open canvas"
        size="base"
        onClick={onClick}
        {...props}
      >
        <span>icon</span>
      </RailButton>
    </TooltipProvider>
  )
  return { onClick, button: screen.getByRole('button', { name: 'Open canvas' }) }
}

describe('RailButton', () => {
  it('runs onClick and uses a Radix tooltip instead of a native title', () => {
    const { onClick, button } = renderButton()

    expect(button).not.toBeDisabled()
    expect(button).not.toHaveAttribute('title')

    fireEvent.click(button)

    expect(onClick).toHaveBeenCalledTimes(1)
  })

  it('does not run onClick when disabled and dims the icon', () => {
    const { onClick, button } = renderButton({ disabled: true })

    expect(button).toBeDisabled()
    expect(button).toHaveAttribute('aria-disabled', 'true')
    expect(button).not.toHaveAttribute('title')
    expect(button.className).toContain('disabled:opacity-40')
    fireEvent.click(button)
    expect(onClick).not.toHaveBeenCalled()
  })

  it('marks a pressed view with the keycap surface and no accent fill', () => {
    const { button } = renderButton({ pressed: true })

    expect(button).toHaveAttribute('aria-pressed', 'true')
    expect(button.className).toContain('keycap')
    expect(button.className).toContain('size-8')
    expect(button.className).not.toMatch(/bg-(secondary|accent|primary)/)
  })

  it('leaves aria-pressed unset when no pressed state is given', () => {
    const { button } = renderButton()

    expect(button).not.toHaveAttribute('aria-pressed')
    expect(button.className).not.toContain('keycap')
  })

  it('renders the badge next to the icon', () => {
    renderButton({ badge: <span data-testid="badge" /> })

    expect(screen.getByTestId('badge')).toBeInTheDocument()
  })
})

describe('railButtonClass', () => {
  it('adds the keycap surface only when active', () => {
    expect(railButtonClass(true, 'base')).toContain('keycap')
    expect(railButtonClass(false, 'base')).not.toContain('keycap')
  })
})

describe('RailTooltip', () => {
  // QA 2026-12-20: on a project row, "More actions" opened to the right over
  // the gear and +, and a move along the row kept it open over them.
  it('closes as the pointer leaves its control on the expanded Rail', async () => {
    render(
      <TooltipProvider delayDuration={0}>
        <RailTooltip label="More actions">
          <button type="button">more</button>
        </RailTooltip>
        <button type="button">gear</button>
      </TooltipProvider>
    )
    const more = screen.getByRole('button', { name: 'more' })
    fireEvent.pointerMove(more, { pointerType: 'mouse' })
    expect(await screen.findByRole('tooltip')).toHaveTextContent('More actions')
    const content = document.querySelector('[data-radix-popper-content-wrapper] > div')
    expect(content).toHaveClass('pointer-events-none')

    fireEvent.pointerLeave(more, { pointerType: 'mouse', clientX: 40, clientY: 0 })
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument()
  })
})
