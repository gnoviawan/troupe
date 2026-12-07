import {
  attachmentToBlock,
  dedupeAttachmentBlocks,
  guessMimeType
} from '@/components/chat/chat-attachments'
import type { ContentBlock } from '@/lib/acp-api'
import { resolveCanvasContexts } from '@/lib/canvas-mention'
import { noteEnvelope } from '@/lib/composer/note-tokens'
import {
  type ConversationContexts,
  resolveConversationContexts
} from '@/lib/conversation-transcript'
import { logFrontendError } from '@/lib/log-api'
import {
  extractConversationRefs,
  isFolderTokenPath,
  parseFileSegments,
  replaceCommandTokensInline
} from '@/lib/skill-tokens'
import type { FramedSkill } from '@/lib/skills-prompt'
import type { ThreadNote } from '@/lib/thread-notes/note-model'
import { findThreadNote } from '@/stores/thread-notes-store'
import { extractCanvasRefs } from './canvas-tokens'
import { extractNoteRefs } from './note-tokens'
import { serializeSelectionContexts } from './selection-context'
import { composerWireText } from './wire-text'

/**
 * One `resource_link` block per unique mentioned file in a composer value, so
 * the agent gets the real path next to the `(display)` text. Folder mentions
 * ride as text only.
 */
export function fileMentionBlocks(value: string): ContentBlock[] {
  const blocks: ContentBlock[] = []
  const seenPaths = new Set<string>()
  for (const seg of parseFileSegments(
    replaceCommandTokensInline(serializeSelectionContexts(value))
  )) {
    if (seg.kind !== 'file' || isFolderTokenPath(seg.absPath) || seenPaths.has(seg.absPath)) {
      continue
    }
    seenPaths.add(seg.absPath)
    blocks.push(
      attachmentToBlock({
        kind: 'file-ref',
        id: seg.absPath,
        name: seg.display,
        mimeType: guessMimeType(seg.display),
        path: seg.absPath
      })
    )
  }
  return blocks
}

/**
 * Resolve what a composer value's pills point at: each mentioned
 * conversation's transcript, each mentioned canvas layer's summary, read now
 * from `projectId`'s canvas, and each mentioned note, read now from the Notes
 * store. `null` when the value mentions none of them.
 */
export function resolveMentionContexts(
  tokenText: string,
  projectId: string | null | undefined
): Promise<ConversationContexts> | null {
  const conversationRefs = extractConversationRefs(tokenText)
  const canvasRefs = extractCanvasRefs(tokenText)
  const noteRefs = extractNoteRefs(tokenText)
  if (conversationRefs.length === 0 && canvasRefs.length === 0 && noteRefs.length === 0) {
    return null
  }
  return Promise.all([
    conversationRefs.length > 0
      ? resolveConversationContexts(conversationRefs)
      : { blocks: [], gaps: new Map() },
    canvasRefs.length > 0 ? resolveCanvasContexts(projectId, canvasRefs) : null
  ]).then(([conversations, canvas]) => ({
    blocks: [
      ...conversations.blocks,
      ...(canvas?.blocks ?? []),
      ...(noteRefs.length > 0 ? resolveNoteContexts(tokenText) : [])
    ],
    gaps: conversations.gaps,
    ...(canvas ? { canvasGaps: canvas.gaps } : {}),
    ...(noteRefs.length > 0
      ? {
          liveNoteIds: new Set(
            noteRefs.map((ref) => ref.noteId).filter((noteId) => noteExists(noteId))
          )
        }
      : {})
  }))
}

/**
 * The wire blocks for re-sending a user message from its display (token)
 * blocks, built like a fresh composer send: the wire text, the original
 * non-text blocks, a `resource_link` per mentioned file, and the transcript of
 * each mentioned conversation and canvas layer (re-read now; the display holds
 * only the pill). Canvas pills are read from `projectId`'s canvas.
 */
export async function retryWireBlocks(
  displayBlocks: readonly ContentBlock[],
  skills: FramedSkill[],
  projectId?: string | null
): Promise<ContentBlock[]> {
  const tokenText = displayBlocks
    .filter((b) => b.type === 'text')
    .map((b) => b.text ?? '')
    .join('')
  const contexts = (await resolveMentionContexts(tokenText, projectId)) ?? undefined
  const wireText = composerWireText(tokenText, skills, contexts)
  const blocks: ContentBlock[] = wireText.trim() ? [{ type: 'text', text: wireText }] : []
  for (const b of displayBlocks) {
    if (b.type !== 'text') blocks.push(b)
  }
  blocks.push(...fileMentionBlocks(tokenText), ...(contexts?.blocks ?? []))
  return dedupeAttachmentBlocks(blocks)
}

/** Total note characters one send carries across all note pills (a soft cap: see below). */
export const NOTE_CONTEXT_CHARS = 16_000

export function noteExists(noteId: string): boolean {
  return findThreadNote(noteId) !== null
}

/**
 * Split `budget` across items of the given sizes, max-min fair: an item that
 * needs less than an equal share keeps all of it, and what it leaves is shared
 * by the bigger ones. Never more than an item needs.
 */
export function fairShares(sizes: readonly number[], budget: number): number[] {
  const shares = sizes.map(() => 0)
  let left = Math.max(0, budget)
  let remaining = sizes.length
  for (const index of sizes.map((_, i) => i).sort((a, b) => sizes[a] - sizes[b])) {
    const share = Math.min(sizes[index], Math.floor(left / remaining))
    shares[index] = share
    left -= share
    remaining -= 1
  }
  return shares
}

/** `text` cut to `max` characters, an ellipsis marking the cut. */
function clip(text: string, max: number): string {
  if (text.length <= max) return text
  return max <= 0 ? '' : `${text.slice(0, max - 1).trimEnd()}…`
}

/** The envelope body: the excerpt (fenced when it is code), its source, then the commentary. */
function formatNoteBody(note: ThreadNote, excerpt: string, comment: string, cut: number): string {
  const lines: string[] = []
  if (note.kind === 'excerpt' && note.excerpt) {
    lines.push(note.sourceAuthor ? `Excerpt (from ${note.sourceAuthor}):` : 'Excerpt:')
    if (note.isCode) {
      const longest = Math.max(2, ...(excerpt.match(/`+/g) ?? []).map((run) => run.length))
      const fence = '`'.repeat(longest + 1)
      lines.push(fence, excerpt, fence)
    } else {
      lines.push(...excerpt.split('\n').map((line) => `> ${line}`))
    }
  }
  if (comment) {
    if (lines.length > 0) lines.push('', 'User note:')
    lines.push(comment)
  }
  if (cut > 0) {
    lines.push('', `[This note was shortened to fit the message: ${cut} characters left out.]`)
  }
  return lines.join('\n')
}

/**
 * A note's envelope body in at most `limit` characters. A longer note is
 * shortened, never dropped: the excerpt and the comment share the room
 * (fences and labels stay whole), and a closing line says how much was cut.
 */
export function noteEnvelopeBody(note: ThreadNote, limit = Number.POSITIVE_INFINITY): string {
  const excerpt = note.kind === 'excerpt' ? (note.excerpt ?? '') : ''
  const comment = note.comment.trim()
  const full = formatNoteBody(note, excerpt, comment, 0)
  if (full.length <= limit) return full
  const total = excerpt.length + comment.length
  // Room for the text itself: the limit less the labels, fences, quote marks
  // and the closing line. Re-measured, since quoting a cut excerpt can change
  // its line count.
  let room = limit - (formatNoteBody(note, '', '', total).length + excerpt.split('\n').length * 2)
  let body = full
  for (let pass = 0; pass < 4; pass++) {
    const [excerptRoom, commentRoom] = fairShares([excerpt.length, comment.length], room)
    const keptExcerpt = clip(excerpt, excerptRoom)
    const keptComment = clip(comment, commentRoom)
    const cut = total - keptExcerpt.length - keptComment.length
    body = formatNoteBody(note, keptExcerpt, keptComment, Math.max(1, cut))
    if (body.length <= limit || room <= 0) break
    room -= body.length - limit
  }
  return body
}

/**
 * Envelope blocks for the note pills in a composer value, in pill order, one
 * `<troupe-note>` block per mentioned note that still exists, read from the
 * store at send time. Deleted notes are skipped (their pills show as struck
 * out). Every live note is sent: when together they pass
 * `NOTE_CONTEXT_CHARS`, the room is shared fairly and the longer notes are
 * shortened, each saying so (a note is never dropped silently).
 */
export function resolveNoteContexts(tokenText: string): ContentBlock[] {
  const refs = extractNoteRefs(tokenText)
  if (refs.length === 0) return []
  const live: Array<{ ref: (typeof refs)[number]; note: ThreadNote; text: string }> = []
  let missing = 0
  for (const ref of refs) {
    const note = findThreadNote(ref.noteId)
    if (!note) {
      missing += 1
      continue
    }
    live.push({ ref, note, text: noteEnvelope(ref, noteEnvelopeBody(note)) })
  }
  const shares = fairShares(
    live.map((entry) => entry.text.length),
    NOTE_CONTEXT_CHARS
  )
  let shortened = 0
  const blocks: ContentBlock[] = live.map((entry, index) => {
    const share = shares[index] ?? 0
    if (entry.text.length <= share) return { type: 'text', text: entry.text }
    shortened += 1
    const wrapper = noteEnvelope(entry.ref, '').length
    return {
      type: 'text',
      text: noteEnvelope(entry.ref, noteEnvelopeBody(entry.note, share - wrapper))
    }
  })
  if (missing > 0 || shortened > 0) {
    void logFrontendError({
      level: 'info',
      source: 'noteMention',
      message: `note mentions: ${blocks.length} sent (${shortened} shortened to fit), ${missing} deleted`
    })
  }
  return blocks
}
