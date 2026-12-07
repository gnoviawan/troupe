import { act, renderHook } from '@testing-library/react'
import type { Editor } from '@tiptap/core'
import { useState } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { ChatMessage } from '@/stores/acp-store'
import { useComposerPromptHistory } from './use-composer-prompt-history'

const { logFrontendError } = vi.hoisted(() => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/log-api', () => ({ logFrontendError }))

/** A one-line composer with the caret on it: every arrow is on an edge line. */
const editor = {
  isDestroyed: false,
  state: { selection: { empty: true, $head: { index: () => 0 } }, doc: { childCount: 1 } },
  view: { endOfTextblock: () => true },
  schema: {
    nodeFromJSON: () => {
      throw new Error('no schema in this test')
    }
  }
} as unknown as Editor

function prompt(id: string, text: string): ChatMessage {
  return { id, role: 'user', blocks: [{ type: 'text', text }], streaming: false, timestamp: 0 }
}

function arrow(key: 'ArrowUp' | 'ArrowDown'): KeyboardEvent {
  return new KeyboardEvent('keydown', { key, cancelable: true })
}

interface Props {
  sessionId: string
  messages: ChatMessage[]
  menuOpen?: boolean
}

function renderHistory(initial: Props) {
  return renderHook(
    ({ sessionId, messages, menuOpen = false }: Props) => {
      const [value, setValue] = useState('')
      const history = useComposerPromptHistory({
        sessionId,
        messages,
        value,
        setValue,
        editorRef: { current: editor },
        scheduleRestoreCaret: vi.fn(),
        menuOpen,
        enabled: true
      })
      return { ...history, value, setValue }
    },
    { initialProps: initial }
  )
}

describe('useComposerPromptHistory', () => {
  beforeEach(() => {
    logFrontendError.mockClear()
  })

  it('ends browsing when the chat changes, even if the new chat shows the same text', () => {
    const { result, rerender } = renderHistory({
      sessionId: 'chat-a',
      messages: [prompt('a1', 'same text'), prompt('a2', 'newest in a')]
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    expect(result.current.value).toBe('same text')
    expect(result.current.position).toEqual({ index: 2, total: 2 })

    rerender({ sessionId: 'chat-b', messages: [prompt('b1', 'only prompt in b')] })

    expect(result.current.position).toBeNull()
    // ArrowDown is the editor's again: chat A's draft does not come back.
    expect(result.current.onHistoryKeyDown(arrow('ArrowDown'))).toBeUndefined()
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    expect(result.current.value).toBe('only prompt in b')
    expect(result.current.position).toEqual({ index: 1, total: 1 })
  })

  it('does not start browsing while a slash or mention menu is open', () => {
    const { result } = renderHistory({
      sessionId: 'chat-a',
      messages: [prompt('a1', 'earlier')],
      menuOpen: true
    })
    act(() => {
      result.current.setValue('/no-such-command')
    })
    let handled: boolean | undefined
    act(() => {
      handled = result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    expect(handled).toBeUndefined()
    expect(result.current.value).toBe('/no-such-command')
  })

  it('keeps walking when a recalled prompt opens the slash menu', () => {
    const { result, rerender } = renderHistory({
      sessionId: 'chat-a',
      messages: [prompt('a1', 'first prompt'), prompt('a2', '/compact')]
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    expect(result.current.value).toBe('/compact')
    // The recalled `/compact` opens the slash menu.
    rerender({
      sessionId: 'chat-a',
      messages: [prompt('a1', 'first prompt'), prompt('a2', '/compact')],
      menuOpen: true
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    expect(result.current.value).toBe('first prompt')
    expect(result.current.position).toEqual({ index: 2, total: 2 })
  })

  it('forgets a browse once an edit ends it, so undoing the edit does not bring it back', () => {
    const { result } = renderHistory({
      sessionId: 'chat-a',
      messages: [prompt('a1', 'hello')]
    })
    act(() => {
      result.current.setValue('draft')
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    expect(result.current.value).toBe('hello')

    act(() => {
      result.current.setValue('hello!')
    })
    act(() => {
      result.current.setValue('hello')
    })

    expect(result.current.position).toBeNull()
    // ArrowDown is the editor's: the old draft does not replace the edit.
    expect(result.current.onHistoryKeyDown(arrow('ArrowDown'))).toBeUndefined()
    expect(result.current.value).toBe('hello')
  })

  it('does not bring a browse back after switching to another chat and back', () => {
    const messagesA = [prompt('a1', 'hello')]
    const { result, rerender } = renderHistory({ sessionId: 'chat-a', messages: messagesA })
    act(() => {
      result.current.setValue('draft in a')
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    expect(result.current.position).toEqual({ index: 1, total: 1 })

    rerender({ sessionId: 'chat-b', messages: [prompt('b1', 'other')] })
    rerender({ sessionId: 'chat-a', messages: messagesA })

    // The composer still shows the recalled prompt, but that browse is over.
    expect(result.current.value).toBe('hello')
    expect(result.current.position).toBeNull()
    expect(result.current.onHistoryKeyDown(arrow('ArrowDown'))).toBeUndefined()
    expect(result.current.value).toBe('hello')
  })

  it('logs where a browse starts and ends without the prompt or draft text', () => {
    const { result } = renderHistory({
      sessionId: 'chat-a',
      messages: [prompt('a1', 'secret prompt text')]
    })
    act(() => {
      result.current.setValue('secret draft text')
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowUp'))
    })
    act(() => {
      result.current.onHistoryKeyDown(arrow('ArrowDown'))
    })

    const messages = logFrontendError.mock.calls.map(([payload]) => payload.message)
    expect(messages).toContain('browse started (session chat-a, 1 prompts)')
    expect(messages).toContain('browse ended (session chat-a, draft restored)')
    expect(messages.join(' ')).not.toMatch(/secret/)
    for (const [payload] of logFrontendError.mock.calls) {
      expect(payload.source).toBe('composer-prompt-history')
    }
  })
})
