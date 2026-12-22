import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { BackgroundCommand } from '@/lib/acp-api'
import { useToolCallRevealStore } from '@/stores/tool-call-reveal-store'
import { BackgroundCommandRow } from './BackgroundCommandRow'

vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => true }
})

const command: BackgroundCommand = {
  toolCallId: 'toolu_bg',
  title: 'Watch checks',
  command: 'gh pr checks --watch',
  startedAtMs: Date.now() - 5_000,
  state: 'running'
}

describe('BackgroundCommandRow', () => {
  beforeEach(() => {
    useToolCallRevealStore.setState({ target: null })
  })

  it('marks a running command with the spinner mark, not amber', () => {
    render(<BackgroundCommandRow sessionId="s1" command={command} />)
    const row = screen.getByRole('button', { name: /Watch checks/ })
    expect(row).toHaveTextContent('Running')
    expect(row).toHaveTextContent('gh pr checks --watch')
    expect(row.querySelector('[data-status-mark="running"] .tm-comet')).not.toBeNull()
    expect(row.querySelector('.text-warning')).toBeNull()
    expect(row.querySelector('.bg-warning')).toBeNull()
  })

  it('shows an ended command muted, without a mark or a spinner', () => {
    render(
      <BackgroundCommandRow
        sessionId="s1"
        command={{ ...command, state: 'ended', endedAtMs: Date.now() }}
      />
    )
    const row = screen.getByRole('button', { name: /Watch checks/ })
    expect(row).toHaveTextContent('Ended')
    expect(row.querySelector('.tm-comet')).toBeNull()
    expect(row.querySelector('[data-status-mark]')).toHaveAttribute('data-status-mark', 'none')
    expect(screen.getByText('Watch checks')).toHaveClass('text-muted-foreground')
  })

  it('falls back to the command line, then "Command", for a title', () => {
    const { rerender } = render(
      <BackgroundCommandRow sessionId="s1" command={{ ...command, title: '' }} />
    )
    expect(screen.getByText('gh pr checks --watch', { selector: 'span.text-sm' })).toBeVisible()
    rerender(
      <BackgroundCommandRow sessionId="s1" command={{ ...command, title: '', command: '' }} />
    )
    expect(screen.getByText('Command')).toBeVisible()
  })

  it('asks the chat to reveal its tool card, after running onOpen', () => {
    const onOpen = vi.fn()
    render(<BackgroundCommandRow sessionId="s1" command={command} onOpen={onOpen} />)
    fireEvent.click(screen.getByRole('button', { name: /Watch checks/ }))
    expect(onOpen).toHaveBeenCalledOnce()
    expect(useToolCallRevealStore.getState().target).toMatchObject({
      sessionId: 's1',
      toolCallId: 'toolu_bg'
    })
  })
})
