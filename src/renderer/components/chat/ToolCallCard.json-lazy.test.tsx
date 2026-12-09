import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import type { ToolCall } from '@/lib/acp-api'

// #2473: the card formats a JSON result only once it opens, and only again when the result
// changes. The spy wraps the real pretty-printer, so the rendered text is also checked.
const pretty = vi.hoisted(() => ({ calls: 0 }))

vi.mock('./tool-call-format', async () => {
  const actual = await vi.importActual<typeof import('./tool-call-format')>('./tool-call-format')
  return {
    ...actual,
    prettyJsonResult: (text: string) => {
      pretty.calls += 1
      return actual.prettyJsonResult(text)
    }
  }
})

vi.mock('@/hooks/use-mcp-server-icons', () => ({
  useMcpServerIcons: () => ({ byId: () => undefined, byName: () => undefined })
}))

vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => true }
})

import { ToolCallCard } from './ToolCallCard'

const mcp = (partial: Partial<ToolCall>): ToolCall => ({
  toolCallId: 'mcp-1',
  title: 'troupe: subagent_list_agents',
  kind: 'other',
  status: 'completed',
  ...partial
})

describe('ToolCallCard JSON results', () => {
  it('formats a text block result only once the card opens', () => {
    pretty.calls = 0
    const call = mcp({
      content: [{ type: 'content', content: { type: 'text', text: '{"agents":[{"id":"codex"}]}' } }]
    })
    const { container, rerender } = render(<ToolCallCard toolCall={call} />)
    rerender(<ToolCallCard toolCall={{ ...call }} />)
    expect(pretty.calls).toBe(0)

    fireEvent.click(screen.getByRole('button'))
    expect(pretty.calls).toBe(1)
    expect(container.querySelector('pre')?.textContent).toBe(
      '{\n  "agents": [\n    {\n      "id": "codex"\n    }\n  ]\n}'
    )

    rerender(<ToolCallCard toolCall={{ ...call }} />)
    expect(pretty.calls).toBe(1)
  })

  it('formats a raw output result only once the card opens', () => {
    pretty.calls = 0
    const call = mcp({ rawOutput: '{"ok":true}' })
    const { container } = render(<ToolCallCard toolCall={call} />)
    expect(pretty.calls).toBe(0)

    fireEvent.click(screen.getByRole('button'))
    expect(pretty.calls).toBe(1)
    expect(container.querySelector('pre')?.textContent).toBe('{\n  "ok": true\n}')
  })
})
