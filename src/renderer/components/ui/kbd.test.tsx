import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { Kbd } from './kbd'

describe('Kbd', () => {
  it('draws mod as ⌘ on a Mac and Ctrl elsewhere, from one key list', () => {
    const { rerender, container } = render(<Kbd keys={['mod', 'k']} platform="mac" />)
    const glyphs = () => container.querySelector('kbd > [aria-hidden="true"]')
    expect(glyphs()?.textContent).toBe('⌘K')
    expect(screen.getByText('Command K')).toHaveClass('sr-only')

    rerender(<Kbd keys={['mod', 'k']} platform="other" />)
    expect(glyphs()?.textContent).toBe('CtrlK')
    expect(screen.getByText('Control K')).toHaveClass('sr-only')
  })

  it('spaces a combo tight on a Mac and wider elsewhere', () => {
    const { container, rerender } = render(<Kbd keys="mod+shift+p" platform="mac" />)
    expect(container.querySelector('kbd > [aria-hidden="true"]')).toHaveClass('gap-px')
    rerender(<Kbd keys="mod+shift+p" platform="other" />)
    expect(container.querySelector('kbd > [aria-hidden="true"]')).toHaveClass('gap-0.75')
  })

  it('takes a label the shortcut formatter made', () => {
    render(<Kbd keys="⇧⌘P" platform="mac" />)
    expect(screen.getByText('Shift Command P')).toBeInTheDocument()
  })

  it('draws a chip with a hairline edge and a bottom lip, or the Rail keycap', () => {
    const { container, rerender } = render(<Kbd keys="esc" />)
    const kbd = () => container.querySelector('kbd')
    expect(kbd()).toHaveClass('border', 'border-b-2', 'border-border', 'bg-control-fill', 'h-4.5')
    rerender(<Kbd keys="esc" surface="keycap" size="md" />)
    expect(kbd()).toHaveClass('keycap', 'h-5.5')
    expect(kbd()).not.toHaveClass('border-b-2')
  })

  it('shows a key that reads as drawn once, with no hidden copy', () => {
    const { container } = render(<Kbd keys="tab" />)
    expect(container.querySelector('kbd')?.textContent).toBe('Tab')
  })

  it('shows children as one plain key, and nothing when empty', () => {
    const { container, rerender } = render(<Kbd>1–4</Kbd>)
    expect(container.querySelector('kbd')?.textContent).toBe('1–4')
    rerender(<Kbd keys={[]} />)
    expect(container.querySelector('kbd')).toBeNull()
  })
})
