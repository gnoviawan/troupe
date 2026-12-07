import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { SubagentUpdate, SubagentUpdateItem } from '@/lib/subagent-update'
import { SubagentUpdateEvent } from './SubagentUpdateEvent'

const { answerQuestion, storeState } = vi.hoisted(() => ({
  answerQuestion: vi.fn(async () => {}),
  storeState: {
    pendingQuestions: {} as Record<string, { questionId: string }>,
    answerQuestion: vi.fn(async () => {})
  }
}))

vi.mock('@/stores/acp-store', () => ({
  useAcpStore: vi.fn((selector: (state: typeof storeState) => unknown) => selector(storeState)),
  useAgentTemplateId: vi.fn(() => null),
  useAgentIcon: vi.fn(() => null)
}))

function item(overrides: Partial<SubagentUpdateItem> = {}): SubagentUpdateItem {
  return {
    kind: 'settled',
    runId: 'run-1',
    title: 'Patch builder',
    agentName: 'Codex',
    state: 'completed',
    excerpt: 'all tests passed',
    ...overrides
  } as SubagentUpdateItem
}

function update(items: SubagentUpdateItem[]): SubagentUpdate {
  return { version: 1, items }
}

function renderEvent(items: SubagentUpdateItem[], promptText = '[Troupe] Sub-agent update.') {
  return render(<SubagentUpdateEvent update={update(items)} promptText={promptText} />)
}

describe('SubagentUpdateEvent', () => {
  beforeEach(() => {
    answerQuestion.mockClear()
    storeState.pendingQuestions = {}
    storeState.answerQuestion = answerQuestion
  })

  it('renders the timeline pill with counts by outcome and kind', () => {
    renderEvent([
      item({ runId: 'done-1', state: 'completed' }),
      item({ runId: 'done-2', state: 'completed' }),
      item({ runId: 'failed', state: 'failed' }),
      item({ runId: 'stopped', state: 'cancelled' }),
      item({ kind: 'message', runId: 'message', text: 'halfway done' }),
      item({
        kind: 'question',
        runId: 'question',
        questionId: 'q-1',
        question: 'Ship it?',
        options: ['Yes']
      })
    ])

    expect(screen.getByText('6 sub-agent updates')).toBeInTheDocument()
    expect(screen.getByText('completed')).toBeInTheDocument()
    expect(screen.getByText('failed')).toBeInTheDocument()
    expect(screen.getByText('stopped')).toBeInTheDocument()
    expect(screen.getByText('asking')).toBeInTheDocument()
    expect(screen.getByText('messaging')).toBeInTheDocument()
  })

  it('uses the singular label for one update and expands to its rows', () => {
    renderEvent([item()])

    expect(screen.getByText('1 sub-agent update')).toBeInTheDocument()
    expect(screen.queryByText('Patch builder')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { expanded: false }))
    expect(screen.getByText('Patch builder')).toBeInTheDocument()
    expect(screen.getByText('Done')).toBeInTheDocument()
    expect(screen.getByText('all tests passed')).toBeInTheDocument()
  })

  it('opens a pending question by default and answers with the chosen option', () => {
    storeState.pendingQuestions = { 'q-1': { questionId: 'q-1' } }
    renderEvent([
      item({
        kind: 'question',
        runId: 'question',
        title: 'Release checker',
        questionId: 'q-1',
        question: 'Ship it?',
        options: ['Yes', 'No']
      })
    ])

    expect(screen.getByText('Release checker')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Yes' }))
    expect(answerQuestion).toHaveBeenCalledWith('q-1', ['Yes'])
  })

  it('marks a settled question as answered', () => {
    renderEvent([
      item({
        kind: 'question',
        runId: 'question',
        questionId: 'q-answered',
        question: 'Ship it?',
        options: ['Yes']
      })
    ])

    fireEvent.click(screen.getByRole('button', { expanded: false }))
    expect(screen.getByText('Answered')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Yes' })).not.toBeInTheDocument()
  })

  it('toggles the recorded prompt text', () => {
    renderEvent([item()], '[Troupe] Sub-agent update.\n\nWorker finished.')

    fireEvent.click(screen.getByRole('button', { expanded: false }))
    fireEvent.click(screen.getByRole('button', { name: 'Show prompt' }))
    expect(screen.getByText(/Worker finished/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Hide prompt' }))
    expect(screen.queryByText(/Worker finished/)).not.toBeInTheDocument()
  })
})
