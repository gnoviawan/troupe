import { describe, expect, it } from 'vitest'
import type { SessionPayload } from '@/lib/acp-history-persistence'
import type { ChatMessage } from '../types'
import { olderVisibleRows } from './switch-seam'

function row(id: string, role: 'user' | 'agent', text: string, seq: number): ChatMessage {
  return {
    id,
    role,
    blocks: text ? [{ type: 'text', text }] : [],
    streaming: false,
    timestamp: seq,
    seq
  }
}

function page(messages: ChatMessage[], exhausted?: boolean): SessionPayload {
  return {
    metadata: {
      id: 's',
      agentId: 'agent-1',
      title: 'T',
      cwd: '/work',
      projectId: 'p1',
      createdAt: 0,
      lastActivityAt: 0,
      messageCount: messages.length,
      status: 'active'
    },
    messages,
    exhausted
  }
}

describe('olderVisibleRows', () => {
  it('drops a hidden greeting before it counts the page', () => {
    const messages = [
      row('early', 'user', 'earlier', 1),
      row('h-user', 'user', '', 2),
      row('h-agent', 'agent', 'greeting', 3),
      row('head', 'user', 'now', 4)
    ]
    const wire = JSON.parse(JSON.stringify(page(messages, false))) as SessionPayload
    expect(olderVisibleRows(wire, 'head', 4, 2)?.map((message) => message.id)).toEqual(['early'])
  })
})
