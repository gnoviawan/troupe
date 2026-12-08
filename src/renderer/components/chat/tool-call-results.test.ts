import { describe, expect, it } from 'vitest'
import type { ToolCall } from '@/lib/acp-api'
import { askUserAnswer, subagentStartRunId } from './tool-call-results'

function call(title: string, content: unknown, rawOutput?: unknown): ToolCall {
  return {
    toolCallId: 't1',
    title,
    status: 'completed',
    content,
    rawOutput
  } as unknown as ToolCall
}

const ANSWER = { answers: ['main'], free_text: '', cancelled: false }

describe('tool-call-results with malformed content (#2473)', () => {
  it('falls back to rawOutput when content is not an array', () => {
    const toolCall = call('mcp__troupe__ask_user', { type: 'content' }, ANSWER)
    expect(() => askUserAnswer(toolCall)).not.toThrow()
    expect(askUserAnswer(toolCall)).toEqual({ answers: ['main'], freeText: null, cancelled: false })
  })

  it('skips null content items and reads rawOutput', () => {
    const toolCall = call(
      'mcp__troupe__subagent_start',
      [null, { type: 'content', content: null }],
      {
        subagentId: 'run-1'
      }
    )
    expect(() => subagentStartRunId(toolCall)).not.toThrow()
    expect(subagentStartRunId(toolCall)).toBe('run-1')
  })

  it('still reads a well-formed text block first', () => {
    const toolCall = call('mcp__troupe__ask_user', [
      { type: 'content', content: { type: 'text', text: JSON.stringify(ANSWER) } }
    ])
    expect(askUserAnswer(toolCall)?.answers).toEqual(['main'])
  })
})
