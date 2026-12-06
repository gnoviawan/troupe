import type { ChatMessage } from '@/stores/acp-store'

/**
 * Prompt history for the chat composer: ArrowUp/ArrowDown walk the chat's
 * earlier user prompts, the way a shell walks its command history.
 *
 * `index` is the position in the newest-first entry list, or -1 while the
 * user is not browsing. `draft` is the composer text from before the first
 * step, given back when the user walks past the newest entry.
 */
export interface PromptHistoryState {
  index: number
  draft: string
}

export const PROMPT_HISTORY_IDLE: PromptHistoryState = { index: -1, draft: '' }

export type PromptHistoryDirection = 'older' | 'newer'

/**
 * A handled step. `text` is what the composer shows next, or `null` when the
 * key is used but the composer keeps its text (ArrowUp on the oldest entry).
 */
export interface PromptHistoryStep {
  state: PromptHistoryState
  text: string | null
}

/**
 * The chat's user prompts, newest first. Text is joined the same way the
 * message row's Edit action joins it (`ChatMessage.blocksToText`), so skill,
 * file and command tokens come back as composer pills. Prompts without text
 * (an image alone) are skipped, and a prompt sent twice in a row is listed
 * once.
 */
export function promptHistoryFromMessages(
  messages: readonly Pick<ChatMessage, 'role' | 'blocks'>[]
): string[] {
  const entries: string[] = []
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const message = messages[i]
    if (message.role !== 'user') continue
    const text = message.blocks
      .filter((block) => block.type === 'text')
      .map((block) => block.text ?? '')
      .join('')
    if (text.trim().length === 0) continue
    if (entries[entries.length - 1] === text) continue
    entries.push(text)
  }
  return entries
}

/**
 * Apply one ArrowUp (`older`) or ArrowDown (`newer`) step. Returns `null`
 * when the key is not for history, so the editor moves the caret as usual.
 */
export function stepPromptHistory(
  state: PromptHistoryState,
  entries: readonly string[],
  direction: PromptHistoryDirection,
  currentValue: string
): PromptHistoryStep | null {
  const browsing = state.index >= 0
  if (direction === 'older') {
    if (entries.length === 0) return null
    if (!browsing) {
      return { state: { index: 0, draft: currentValue }, text: entries[0] }
    }
    const last = entries.length - 1
    // The list can shrink while browsing (a chat reload); clamp to the oldest.
    if (state.index > last) return { state: { ...state, index: last }, text: entries[last] }
    if (state.index === last) return { state, text: null }
    const index = state.index + 1
    return { state: { ...state, index }, text: entries[index] }
  }
  if (!browsing) return null
  if (state.index === 0) return { state: PROMPT_HISTORY_IDLE, text: state.draft }
  const index = Math.min(state.index, entries.length) - 1
  if (index < 0) return { state: PROMPT_HISTORY_IDLE, text: state.draft }
  return { state: { ...state, index }, text: entries[index] }
}
