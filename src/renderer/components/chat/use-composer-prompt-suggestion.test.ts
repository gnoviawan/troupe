import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  type PromptSuggestionSession,
  usePromptSuggestionStore
} from '@/stores/prompt-suggestion-store'
import { useComposerPromptSuggestion } from './use-composer-prompt-suggestion'

const { logFrontendError } = vi.hoisted(() => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/log-api', () => ({ logFrontendError }))

const session = {
  id: 'sess-1',
  agentId: 'agent-1',
  latestPromptTurnId: 'turn-1',
  openTurnId: null,
  activeTurn: false,
  status: 'active'
} as PromptSuggestionSession & { id: string }

interface Props {
  empty?: boolean
  busy?: boolean
  menuOpen?: boolean
  browsingHistory?: boolean
  enabled?: boolean
}

function key(name: string, init: KeyboardEventInit = {}): KeyboardEvent {
  return new KeyboardEvent('keydown', { key: name, cancelable: true, ...init })
}

function renderSuggestion(initial: Props = {}) {
  const fill = vi.fn()
  const hook = renderHook(
    ({
      empty = true,
      busy = false,
      menuOpen = false,
      browsingHistory = false,
      enabled = true
    }: Props) =>
      useComposerPromptSuggestion({
        session,
        busy,
        empty,
        menuOpen,
        browsingHistory,
        enabled,
        fill
      }),
    { initialProps: initial }
  )
  return { ...hook, fill }
}

function hold(text = 'Run the tests'): void {
  usePromptSuggestionStore.setState({
    held: { 'sess-1': { agentId: 'agent-1', text, turnId: 'turn-1' } }
  })
}

const held = () => usePromptSuggestionStore.getState().held

describe('useComposerPromptSuggestion', () => {
  beforeEach(() => {
    usePromptSuggestionStore.setState({ held: {} })
    logFrontendError.mockClear()
  })

  it('offers nothing without a held suggestion, and Tab stays the editor’s', () => {
    const { result } = renderSuggestion()
    expect(result.current.suggestion).toBeNull()
    expect(result.current.onSuggestionKeyDown(key('Tab'))).toBeUndefined()
  })

  it('Tab fills the composer with the suggestion and does not send', () => {
    hold()
    const { result, fill } = renderSuggestion()
    expect(result.current.suggestion).toBe('Run the tests')
    const tab = key('Tab')
    let handled: boolean | undefined
    act(() => {
      handled = result.current.onSuggestionKeyDown(tab)
    })
    expect(handled).toBe(true)
    expect(tab.defaultPrevented).toBe(true)
    expect(fill).toHaveBeenCalledWith('Run the tests')
    expect(held()).toEqual({})
  })

  it('leaves Tab to an open menu, Shift+Tab and a modified Tab to the editor', () => {
    hold()
    const { result, rerender, fill } = renderSuggestion()
    expect(result.current.onSuggestionKeyDown(key('Tab', { shiftKey: true }))).toBeUndefined()
    expect(result.current.onSuggestionKeyDown(key('Tab', { ctrlKey: true }))).toBeUndefined()
    rerender({ menuOpen: true })
    expect(result.current.onSuggestionKeyDown(key('Tab'))).toBeUndefined()
    expect(fill).not.toHaveBeenCalled()
  })

  it('Escape dismisses it', () => {
    hold()
    const { result } = renderSuggestion()
    act(() => {
      expect(result.current.onSuggestionKeyDown(key('Escape'))).toBe(true)
    })
    expect(held()).toEqual({})
    expect(result.current.suggestion).toBeNull()
  })

  it('hides while busy, disabled, browsing history, or with a draft', () => {
    hold()
    const { result, rerender } = renderSuggestion({ busy: true })
    expect(result.current.suggestion).toBeNull()
    rerender({ enabled: false })
    expect(result.current.suggestion).toBeNull()
    rerender({ browsingHistory: true, empty: false })
    expect(result.current.suggestion).toBeNull()
    rerender({})
    expect(result.current.suggestion).toBe('Run the tests')
  })

  it('typing into the empty composer dismisses it; a draft already there does not', () => {
    hold()
    const withDraft = renderSuggestion({ empty: false })
    expect(withDraft.result.current.suggestion).toBeNull()
    expect(held()['sess-1']).toBeDefined()
    withDraft.rerender({ empty: true })
    expect(withDraft.result.current.suggestion).toBe('Run the tests')
    withDraft.rerender({ empty: false })
    expect(held()).toEqual({})
  })

  it('logs boundaries without the suggestion text', () => {
    hold()
    const { result } = renderSuggestion()
    act(() => {
      result.current.accept()
    })
    expect(logFrontendError).toHaveBeenCalled()
    expect(JSON.stringify(logFrontendError.mock.calls)).not.toContain('Run the tests')
  })
})
