import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import type { ToolCall } from '@/lib/acp-api'

vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => true }
})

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

import { ToolCallCard } from './ToolCallCard'

const JSON_TEXT = '{"agents":[{"id":"codex"}]}'

function mcp(partial: Partial<ToolCall>): ToolCall {
  return {
    toolCallId: 'mcp-1',
    title: 'troupe: subagent_list_agents',
    kind: 'other',
    status: 'completed',
    ...partial
  }
}

// #2473: a collapsed card does not format its JSON result; opening it does, once per render.
describe('ToolCallCard JSON formatting', () => {
  it('formats a content-block JSON result only once the card opens', () => {
    pretty.calls = 0
    const toolCall = mcp({
      content: [{ type: 'content', content: { type: 'text', text: JSON_TEXT } }]
    })
    const { container, rerender } = render(<ToolCallCard toolCall={toolCall} />)
    rerender(<ToolCallCard toolCall={{ ...toolCall }} />)
    expect(pretty.calls).toBe(0)

    fireEvent.click(screen.getByRole('button'))
    expect(pretty.calls).toBeGreaterThan(0)
    expect(container.querySelector('pre')?.textContent).toBe(
      '{\n  "agents": [\n    {\n      "id": "codex"\n    }\n  ]\n}'
    )
  })

  it('formats a raw-output JSON result only once the card opens', () => {
    pretty.calls = 0
    const { container } = render(<ToolCallCard toolCall={mcp({ rawOutput: JSON_TEXT })} />)
    expect(pretty.calls).toBe(0)

    fireEvent.click(screen.getByRole('button'))
    expect(pretty.calls).toBeGreaterThan(0)
    expect(container.querySelector('pre')?.textContent).toContain('"id": "codex"')
  })
})
