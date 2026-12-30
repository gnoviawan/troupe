import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { PromptSuggestionsEvent } from '../lib/acp-api'
import {
  applyPromptSuggestions,
  offeredPromptSuggestion,
  type PromptSuggestionSession,
  usePromptSuggestionStore
} from './prompt-suggestion-store'

const { logFrontendError } = vi.hoisted(() => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('../lib/log-api', () => ({ logFrontendError }))

function idle(overrides: Partial<PromptSuggestionSession> = {}): PromptSuggestionSession {
  return {
    agentId: 'agent-1',
    latestPromptTurnId: 'turn-1',
    openTurnId: null,
    activeTurn: false,
    status: 'active',
    ...overrides
  } as PromptSuggestionSession
}

function event(texts: string[], agentId = 'agent-1'): PromptSuggestionsEvent {
  return { agentId, sessionId: 'sess-1', suggestions: texts.map((text) => ({ text })) }
}

describe('applyPromptSuggestions', () => {
  it('holds the first non-blank suggestion, stamped with the latest prompt turn', () => {
    const held = applyPromptSuggestions({}, event(['  ', ' Run the tests ', 'Commit']), idle())
    expect(held).toEqual({
      'sess-1': { agentId: 'agent-1', text: 'Run the tests', turnId: 'turn-1' }
    })
  })

  it('withdraws on an empty list', () => {
    const held = applyPromptSuggestions({}, event(['Run the tests']), idle())
    expect(applyPromptSuggestions(held, event([]), idle())).toEqual({})
  })

  it('ignores a list from another agent or for an unknown chat', () => {
    const held = {}
    expect(applyPromptSuggestions(held, event(['x'], 'agent-2'), idle())).toBe(held)
    expect(applyPromptSuggestions(held, event(['x']), undefined)).toBe(held)
  })
})

describe('offeredPromptSuggestion', () => {
  const hold = { agentId: 'agent-1', text: 'Run the tests', turnId: 'turn-1' }

  it('offers the held suggestion on an idle chat', () => {
    expect(offeredPromptSuggestion(hold, idle())).toBe('Run the tests')
  })

  it('offers nothing while a turn runs or the agent works', () => {
    expect(offeredPromptSuggestion(hold, idle({ openTurnId: 'turn-2' }))).toBeNull()
    expect(offeredPromptSuggestion(hold, idle({ activeTurn: true }))).toBeNull()
    expect(offeredPromptSuggestion(hold, idle({ agentWorking: true }))).toBeNull()
  })

  it('offers nothing once the user sent another prompt', () => {
    expect(offeredPromptSuggestion(hold, idle({ latestPromptTurnId: 'turn-2' }))).toBeNull()
  })

  it('offers nothing after the chat moved to another agent', () => {
    expect(offeredPromptSuggestion(hold, idle({ agentId: 'agent-2' }))).toBeNull()
  })
})

describe('usePromptSuggestionStore', () => {
  beforeEach(() => {
    usePromptSuggestionStore.setState({ held: {} })
    logFrontendError.mockClear()
  })

  it('receives, dismisses, and logs counts without the text', () => {
    const store = usePromptSuggestionStore.getState()
    store.receive(event(['Run the tests']), idle())
    expect(usePromptSuggestionStore.getState().held['sess-1']?.text).toBe('Run the tests')
    expect(logFrontendError).toHaveBeenCalledTimes(1)
    const logged = JSON.stringify(logFrontendError.mock.calls)
    expect(logged).not.toContain('Run the tests')

    store.dismiss('sess-1')
    expect(usePromptSuggestionStore.getState().held).toEqual({})
  })
})
