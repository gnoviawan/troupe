import { conversationWireLabel } from '@/lib/conversation-envelope'
import type { ConversationContexts } from '@/lib/conversation-transcript'
import {
  replaceCommandTokensInline,
  replaceConversationTokensInline,
  replaceFileTokensInline
} from '@/lib/skill-tokens'
import { type FramedSkill, formatPromptWithSkills } from '@/lib/skills-prompt'
import { canvasRefKey, canvasWireLabel, replaceCanvasTokensInline } from './canvas-tokens'
import { noteWireLabel, replaceNoteTokensInline } from './note-tokens'
import { serializeSelectionContexts } from './selection-context'
import { replaceToolTokensInline } from './tool-tokens'

/**
 * The text the agent receives for a composer value (sentinel-token format).
 * Every pill becomes plain text where the user placed it, so no private-use
 * sentinel reaches the wire. Shared by the composer send and the chat's
 * Retry, which re-frames the last user message from its display text.
 *
 * `contexts` is the resolved conversation transcripts and canvas layers;
 * without it every mentioned conversation is labelled as unavailable, and
 * every canvas pill as the canvas not being open. A note pill whose note is
 * not in `contexts.liveNoteIds` (deleted before the send) is dropped.
 */
export function composerWireText(
  value: string,
  skills: FramedSkill[],
  contexts?: ConversationContexts
): string {
  // Selection contexts become the leading quote blocks first, while a leading
  // command token is still recognizable.
  const withCommands = replaceCommandTokensInline(serializeSelectionContexts(value))
  const plain = replaceConversationTokensInline(
    replaceFileTokensInline(withCommands),
    (title, sessionId) =>
      conversationWireLabel(
        title,
        sessionId,
        contexts === undefined ? 'unavailable' : (contexts.gaps.get(sessionId) ?? null)
      )
  )
  const withCanvas = replaceCanvasTokensInline(plain, (ref) =>
    canvasWireLabel(
      ref,
      contexts?.canvasGaps === undefined
        ? 'closed'
        : (contexts.canvasGaps.get(canvasRefKey(ref)) ?? null)
    )
  )
  const liveNotes = contexts?.liveNoteIds
  const withNotes = replaceNoteTokensInline(withCanvas, (ref) =>
    liveNotes === undefined || liveNotes.has(ref.noteId) ? noteWireLabel(ref) : ''
  )
  return formatPromptWithSkills(skills, replaceToolTokensInline(withNotes))
}
