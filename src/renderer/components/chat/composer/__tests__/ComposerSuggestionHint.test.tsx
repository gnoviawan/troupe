import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { ComposerSuggestionHint } from '../ComposerSuggestionHint'

describe('ComposerSuggestionHint (#2967)', () => {
  it('draws [suggestion …] [Tab] on one line, the key hidden from screen readers', () => {
    const { container } = render(
      <ComposerSuggestionHint suggestion="Run the tests" phone={false} onAccept={vi.fn()} />
    )
    const hint = container.querySelector('[data-composer-suggestion-hint]')
    const text = screen.getByText('Run the tests')
    expect(text.className).toContain('truncate')
    const key = container.querySelector('kbd')
    expect(key?.textContent).toBe('Tab')
    expect(key?.closest('[aria-hidden="true"]')).not.toBeNull()
    // The key follows the text, on the same row.
    expect(hint?.firstElementChild).toBe(text)
    expect(screen.getByText('Suggestion: Run the tests. Press Tab to use it.')).toBeTruthy()
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('on the phone the key is a Use button that fills the composer', () => {
    const onAccept = vi.fn()
    render(<ComposerSuggestionHint suggestion="Run the tests" phone onAccept={onAccept} />)
    const use = screen.getByRole('button', { name: 'Use suggestion' })
    expect(use.textContent).toBe('Use')
    fireEvent.click(use)
    expect(onAccept).toHaveBeenCalledTimes(1)
    expect(screen.getByText('Suggestion: Run the tests. Use it with the Use button.')).toBeTruthy()
  })
})
