import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { endedState, subagentToolCall } from '@/lib/test-utils/subagent'
import type { ChatMessage } from '@/stores/acp-store'
import type { TimelineItem } from './chat-timeline'
import { TurnActivity } from './TurnActivity'
import type { EnterTracker } from './use-enter-tracker'

vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => true }
})

const enter: EnterTracker = { animate: () => false, staggerIndex: () => 0 }

function narration(id: string, text: string): TimelineItem {
  const message: ChatMessage = {
    id,
    role: 'agent',
    blocks: [{ type: 'text', text }],
    streaming: false,
    timestamp: 0
  }
  return { kind: 'message', key: id, message }
}

function dispatch(id: string, title: string): TimelineItem {
  const tool = subagentToolCall(
    { title, state: endedState() },
    { toolCallId: id, status: 'completed' }
  )
  return { kind: 'tool', key: id, tool }
}

const items: TimelineItem[] = [
  narration('m1', 'I will run two reviewers.'),
  dispatch('d1', 'Review the store'),
  dispatch('d2', 'Review the host'),
  narration('m2', 'Waiting for them.')
]

function turn(active: boolean): React.JSX.Element {
  return (
    <TooltipProvider>
      <TurnActivity
        items={items}
        active={active}
        durationMs={active ? null : 5000}
        attentionRequired={false}
        hasFinalResponse
        enter={enter}
      />
    </TooltipProvider>
  )
}

function subagentCards(): HTMLElement[] {
  return [
    ...document.querySelectorAll<HTMLElement>('[data-subagent-row], [data-turn-subagents]'),
    ...screen.queryAllByRole('button', { name: /subagents?:/ })
  ]
}

describe('TurnActivity subagents', () => {
  it('a settled turn shows no subagent card while folded', () => {
    render(turn(false))
    expect(screen.getByRole('button', { name: 'Worked for 5s' })).toBeInTheDocument()
    expect(screen.queryByText('Waiting for them.')).not.toBeInTheDocument()
    expect(screen.queryByText('Review the store')).not.toBeInTheDocument()
    expect(subagentCards()).toHaveLength(0)
  })

  it('opening the turn shows the narration around the subagents and no card for them', () => {
    render(turn(false))
    fireEvent.click(screen.getByRole('button', { name: 'Worked for 5s' }))
    expect(screen.getByText('I will run two reviewers.')).toBeInTheDocument()
    expect(screen.getByText('Waiting for them.')).toBeInTheDocument()
    expect(screen.queryByText('Review the store')).not.toBeInTheDocument()
    expect(screen.queryByText('Review the host')).not.toBeInTheDocument()
    expect(subagentCards()).toHaveLength(0)
  })

  it('a live turn shows no subagent card either', () => {
    render(turn(true))
    expect(screen.queryByText('Review the store')).not.toBeInTheDocument()
    expect(subagentCards()).toHaveLength(0)
  })
})
