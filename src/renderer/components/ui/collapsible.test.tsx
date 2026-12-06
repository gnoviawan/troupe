import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from './collapsible'

describe('Collapsible', () => {
  it('toggles uncontrolled content and wires the trigger to it', () => {
    render(
      <Collapsible>
        <CollapsibleTrigger>More</CollapsibleTrigger>
        <CollapsibleContent>Details</CollapsibleContent>
      </Collapsible>
    )
    const trigger = screen.getByRole('button', { name: 'More' })
    expect(trigger).toHaveAttribute('type', 'button')
    expect(trigger).toHaveAttribute('aria-expanded', 'false')
    expect(trigger).toHaveAttribute('data-state', 'closed')
    expect(screen.queryByText('Details')).toBeNull()

    fireEvent.click(trigger)
    const content = screen.getByText('Details')
    expect(trigger).toHaveAttribute('aria-expanded', 'true')
    expect(trigger.getAttribute('aria-controls')).toBe(content.id)
    expect(content).toHaveAttribute('data-state', 'open')
  })

  it('reports toggles to a controlled owner and follows its `open`', () => {
    const onOpenChange = vi.fn()
    const { rerender } = render(
      <Collapsible open={false} onOpenChange={onOpenChange}>
        <CollapsibleTrigger>More</CollapsibleTrigger>
        <CollapsibleContent>Details</CollapsibleContent>
      </Collapsible>
    )
    fireEvent.click(screen.getByRole('button'))
    expect(onOpenChange).toHaveBeenCalledWith(true)
    expect(screen.queryByText('Details')).toBeNull()

    rerender(
      <Collapsible open onOpenChange={onOpenChange}>
        <CollapsibleTrigger>More</CollapsibleTrigger>
        <CollapsibleContent>Details</CollapsibleContent>
      </Collapsible>
    )
    expect(screen.getByText('Details')).toBeInTheDocument()
  })

  it('keeps forceMount content rendered while closed, with its own id and hidden', () => {
    render(
      <Collapsible>
        <CollapsibleTrigger aria-controls="mine">More</CollapsibleTrigger>
        <CollapsibleContent forceMount id="mine" hidden>
          Details
        </CollapsibleContent>
      </Collapsible>
    )
    const content = screen.getByText('Details')
    expect(content).toHaveAttribute('id', 'mine')
    expect(content).toHaveAttribute('data-state', 'closed')
    expect(content).toHaveAttribute('hidden')
    expect(screen.getByRole('button', { name: 'More' })).toHaveAttribute('aria-controls', 'mine')
  })

  it('does not toggle when the trigger is disabled or its click is prevented', () => {
    const onOpenChange = vi.fn()
    const { rerender } = render(
      <Collapsible onOpenChange={onOpenChange} disabled>
        <CollapsibleTrigger>More</CollapsibleTrigger>
      </Collapsible>
    )
    expect(screen.getByRole('button')).toBeDisabled()
    rerender(
      <Collapsible onOpenChange={onOpenChange}>
        <CollapsibleTrigger onClick={(event) => event.preventDefault()}>More</CollapsibleTrigger>
      </Collapsible>
    )
    fireEvent.click(screen.getByRole('button'))
    expect(onOpenChange).not.toHaveBeenCalled()
  })

  it('renders the trigger onto its child with asChild', () => {
    render(
      <Collapsible>
        <CollapsibleTrigger asChild>
          <a href="#details">Toggle</a>
        </CollapsibleTrigger>
        <CollapsibleContent>Details</CollapsibleContent>
      </Collapsible>
    )
    const trigger = screen.getByText('Toggle')
    expect(trigger.tagName).toBe('A')
    expect(trigger).toHaveAttribute('aria-expanded', 'false')
    fireEvent.click(trigger)
    expect(screen.getByText('Details')).toBeInTheDocument()
  })
})
