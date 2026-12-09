import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { OlderHistoryBanner } from './OlderHistoryBanner'

describe('OlderHistoryBanner', () => {
  it('shows the spinner while an older page loads', () => {
    render(<OlderHistoryBanner phase="loading" atHead={false} onRetry={vi.fn()} />)
    expect(screen.getByRole('status')).toHaveTextContent('Loading earlier messages')
  })

  it('shows the start of the chat when nothing older remains', () => {
    render(<OlderHistoryBanner phase="idle" atHead onRetry={vi.fn()} />)
    expect(screen.getByRole('status')).toHaveTextContent('Start of this chat')
  })

  it('offers try again when the page read fails', () => {
    const onRetry = vi.fn()
    render(<OlderHistoryBanner phase="error" atHead={false} onRetry={onRetry} />)
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onRetry).toHaveBeenCalledOnce()
    expect(screen.getByRole('status')).toHaveTextContent('Earlier messages did not load.')
  })

  it('draws nothing while the reader has not asked for older messages', () => {
    const { container } = render(
      <OlderHistoryBanner phase="idle" atHead={false} onRetry={vi.fn()} />
    )
    expect(container).toBeEmptyDOMElement()
  })
})
