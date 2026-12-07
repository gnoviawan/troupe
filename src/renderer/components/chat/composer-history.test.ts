import { describe, expect, it } from 'vitest'
import type { ChatMessage } from '@/stores/acp-store'
import {
  PROMPT_HISTORY_IDLE,
  promptHistoryFromMessages,
  stepPromptHistory
} from './composer-history'

function msg(id: string, role: ChatMessage['role'], text: string): ChatMessage {
  return { id, role, blocks: [{ type: 'text', text }], streaming: false, timestamp: 0 }
}

describe('promptHistoryFromMessages', () => {
  it('lists user prompts newest first', () => {
    const messages = [
      msg('1', 'user', 'first'),
      msg('2', 'agent', 'reply'),
      msg('3', 'user', 'second')
    ]
    expect(promptHistoryFromMessages(messages)).toEqual(['second', 'first'])
  })

  it('joins the text blocks of one message and skips other block types', () => {
    const message: ChatMessage = {
      id: '1',
      role: 'user',
      blocks: [
        { type: 'text', text: 'look at ' },
        { type: 'image', data: 'x', mimeType: 'image/png' },
        { type: 'text', text: 'this' }
      ],
      streaming: false,
      timestamp: 0
    }
    expect(promptHistoryFromMessages([message])).toEqual(['look at this'])
  })

  it('skips prompts without text and collapses consecutive repeats', () => {
    const messages = [
      msg('1', 'user', 'again'),
      msg('2', 'user', '   '),
      msg('3', 'user', 'again'),
      msg('4', 'thought', 'hmm'),
      msg('5', 'user', 'other'),
      msg('6', 'user', 'again')
    ]
    expect(promptHistoryFromMessages(messages)).toEqual(['again', 'other', 'again'])
  })
})

describe('stepPromptHistory', () => {
  const entries = ['newest', 'middle', 'oldest']

  it('does nothing on older when there is no history', () => {
    expect(stepPromptHistory(PROMPT_HISTORY_IDLE, [], 'older', 'draft')).toBeNull()
  })

  it('does nothing on newer while not browsing', () => {
    expect(stepPromptHistory(PROMPT_HISTORY_IDLE, entries, 'newer', 'draft')).toBeNull()
  })

  it('saves the draft and loads the newest prompt on the first older step', () => {
    expect(stepPromptHistory(PROMPT_HISTORY_IDLE, entries, 'older', 'my draft')).toEqual({
      state: { index: 0, draft: 'my draft' },
      text: 'newest'
    })
  })

  it('walks to older prompts and stops at the oldest', () => {
    const second = stepPromptHistory({ index: 0, draft: 'd' }, entries, 'older', 'newest')
    expect(second).toEqual({ state: { index: 1, draft: 'd' }, text: 'middle' })
    const atOldest = stepPromptHistory({ index: 2, draft: 'd' }, entries, 'older', 'oldest')
    expect(atOldest).toEqual({ state: { index: 2, draft: 'd' }, text: null })
  })

  it('walks back to newer prompts and then restores the draft', () => {
    expect(stepPromptHistory({ index: 2, draft: 'd' }, entries, 'newer', 'oldest')).toEqual({
      state: { index: 1, draft: 'd' },
      text: 'middle'
    })
    expect(stepPromptHistory({ index: 0, draft: 'd' }, entries, 'newer', 'newest')).toEqual({
      state: PROMPT_HISTORY_IDLE,
      text: 'd'
    })
  })

  it('clamps an index left past the end by a shorter history', () => {
    expect(stepPromptHistory({ index: 5, draft: 'd' }, entries, 'older', 'x')).toEqual({
      state: { index: 2, draft: 'd' },
      text: 'oldest'
    })
  })
})
