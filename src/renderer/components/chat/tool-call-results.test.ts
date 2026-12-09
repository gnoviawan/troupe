import { describe, expect, it } from 'vitest'
import type { ToolCall } from '@/lib/acp-api'
import { askUserAnswer } from './tool-call-results'

const askUser = (partial: Partial<ToolCall>): ToolCall =>
  ({
    toolCallId: 'ask-1',
    title: 'mcp__troupe__ask_user',
    kind: 'other',
    status: 'completed',
    rawOutput: { answers: ['Yes'] },
    ...partial
  }) as ToolCall

// #2473: host data can hold a `content` that is not a list, or a null entry. Reading it must not
// throw; the raw output answers instead, as Rust `tool_results.rs` does.
describe('askUserAnswer', () => {
  it('falls back to the raw output when content is not a list', () => {
    const call = askUser({ content: { type: 'content' } as unknown as ToolCall['content'] })
    expect(askUserAnswer(call)).toEqual({ answers: ['Yes'], freeText: null, cancelled: false })
  })

  it('skips a null content entry and reads the raw output', () => {
    const call = askUser({ content: [null] as unknown as ToolCall['content'] })
    expect(askUserAnswer(call)).toEqual({ answers: ['Yes'], freeText: null, cancelled: false })
  })

  it('still reads an answer from a text block first', () => {
    const call = askUser({
      content: [
        null,
        { type: 'content', content: { type: 'text', text: '{"answers":["No"]}' } }
      ] as unknown as ToolCall['content'],
      rawOutput: { answers: ['Yes'] }
    })
    expect(askUserAnswer(call)?.answers).toEqual(['No'])
  })
})
