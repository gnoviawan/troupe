import { act, renderHook } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { useOlderHistoryPhase } from './older-history-phase'

describe('useOlderHistoryPhase', () => {
  it('keeps a failed read when the reader leaves that chat and comes back', () => {
    const view = renderHook(({ id }: { id: string }) => useOlderHistoryPhase(id), {
      initialProps: { id: 'chat-a' }
    })
    const setChatA = view.result.current.setPhase
    act(() => setChatA('loading'))

    view.rerender({ id: 'chat-b' })
    const setChatB = view.result.current.setPhase
    act(() => setChatB('loading'))
    expect(view.result.current.phase).toBe('loading')

    view.rerender({ id: 'chat-a' })
    expect(view.result.current.phase).toBe('loading')
    act(() => setChatA('error'))
    expect(view.result.current.phase).toBe('error')

    view.rerender({ id: 'chat-b' })
    expect(view.result.current.phase).toBe('loading')
  })
})
