import { render } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { AgentProse } from './chat-agent-prose'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

const TEXT = 'First paragraph.\n\nSecond paragraph with a [link](https://example.com).'

function prose(streaming: boolean) {
  return (
    <TooltipProvider>
      <AgentProse text={TEXT} streaming={streaming} reduced linkScope="m1" />
    </TooltipProvider>
  )
}

describe('AgentProse settle', () => {
  // Static mode renders one different tree, so a reply that stopped streaming
  // (each narration → tool boundary, each turn end) rebuilt its whole DOM.
  it('keeps the rendered paragraphs when the stream settles', () => {
    const { container, rerender } = render(prose(true))
    const before = Array.from(container.querySelectorAll('p'))
    expect(before.length).toBe(2)
    rerender(prose(false))
    const after = Array.from(container.querySelectorAll('p'))
    expect(after.length).toBe(2)
    expect(after[0]).toBe(before[0])
    expect(after[1]).toBe(before[1])
  })
})
