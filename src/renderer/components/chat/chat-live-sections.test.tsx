import { renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { type ChatMessage, useAcpStore } from '@/stores/acp-store'
import { useLastUserBlocks } from './chat-live-sections'

const user = (id: string, text: string, extra: Partial<ChatMessage> = {}): ChatMessage => ({
  id,
  role: 'user',
  blocks: [{ type: 'text', text }],
  streaming: false,
  timestamp: 1,
  ...extra
})

describe('useLastUserBlocks', () => {
  afterEach(() => useAcpStore.setState({ messages: {} }))

  it('is the prompt that opened the turn, not a message steered into it', () => {
    useAcpStore.setState({
      messages: {
        s1: [
          user('turn:t1', 'matrix hold'),
          { ...user('msg-1', 'Holding'), role: 'agent' },
          user('steer:q-1', 'use staging', { steered: true })
        ]
      }
    })
    const { result } = renderHook(() => useLastUserBlocks('s1', true))
    expect(result.current).toEqual([{ type: 'text', text: 'matrix hold' }])
  })
})
