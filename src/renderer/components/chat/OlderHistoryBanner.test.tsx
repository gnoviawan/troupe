import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { OlderHistoryBanner } from './OlderHistoryBanner'

describe('OlderHistoryBanner', () => {
  it('shows the spinner while an older page loads', () => {
    render(
      <OlderHistoryBanner
        phase="loading"
        atHead={false}
        atLiveEdge={false}
        atTop
        onRetry={vi.fn()}
      />
    )
    expect(screen.getByRole('status')).toHaveTextContent('Loading earlier messages')
  })

  it('shows the start of the chat over its first message', () => {
    render(<OlderHistoryBanner phase="idle" atHead atLiveEdge={false} atTop onRetry={vi.fn()} />)
    expect(screen.getByRole('status')).toHaveTextContent('Start of this chat')
  })

  it('says nothing in the middle of a chat that is read whole', () => {
    const { container } = render(
      <OlderHistoryBanner phase="idle" atHead atLiveEdge={false} atTop={false} onRetry={vi.fn()} />
    )
    expect(container).toBeEmptyDOMElement()
  })

  it('offers try again when the page read fails', () => {
    const onRetry = vi.fn()
    render(
      <OlderHistoryBanner phase="error" atHead={false} atLiveEdge={false} atTop onRetry={onRetry} />
    )
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onRetry).toHaveBeenCalledOnce()
    expect(screen.getByRole('status')).toHaveTextContent('Earlier messages did not load.')
  })

  it('hides the start line while the reader follows the latest row', () => {
    const { container } = render(
      <OlderHistoryBanner phase="idle" atHead atLiveEdge atTop onRetry={vi.fn()} />
    )
    expect(container).toBeEmptyDOMElement()
  })

  it('draws nothing while the reader has not asked for older messages', () => {
    const { container } = render(
      <OlderHistoryBanner phase="idle" atHead={false} atLiveEdge atTop onRetry={vi.fn()} />
    )
    expect(container).toBeEmptyDOMElement()
  })
})
