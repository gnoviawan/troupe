import { isSpliceOf, SWITCH_SPLICE_ID_PREFIX } from '@/lib/session-chain'
import type { ChatMessage } from '@/stores/acp-store'

/**
 * Thread notes: excerpts and freeform notes a user keeps beside one chat
 * (the right panel's Notes view). Pure model helpers shared by the store, the
 * panel, the composer mention and the send. No React, no store.
 */

export const NOTE_COLORS = ['amber', 'violet', 'blue', 'emerald', 'neutral'] as const
export type NoteColor = (typeof NOTE_COLORS)[number]

/** Excerpt notes rotate through these; freeform notes are always `neutral`. */
const EXCERPT_COLOR_ROTATION: readonly NoteColor[] = ['amber', 'violet', 'blue', 'emerald']

export type NoteKind = 'excerpt' | 'freeform'

export interface ThreadNote {
  id: string
  /** The chat (ACP session id) the note belongs to. */
  chatId: string
  kind: NoteKind
  color: NoteColor
  /** Verbatim selected text (excerpt notes only). Read-only. */
  excerpt?: string
  /** The excerpt came from inside one code block. */
  isCode?: boolean
  /** Commentary under the excerpt, or the whole body of a freeform note. Markdown. */
  comment: string
  sourceMessageId?: string
  sourceRole?: 'user' | 'agent'
  /** `You` or the agent's name. */
  sourceAuthor?: string
  /**
   * Where the excerpt sits in the source bubble, counted in non-whitespace
   * characters of its text, so rendering differences in spacing never move it.
   */
  sourceOffset?: { start: number; end: number }
  /** Set once a jump proved the source message is gone (deleted or compacted). */
  sourceGone?: boolean
  createdAt: number
  updatedAt: number
}

export interface ExcerptNoteInput {
  chatId: string
  excerpt: string
  isCode?: boolean
  comment?: string
  sourceMessageId?: string
  sourceRole?: 'user' | 'agent'
  sourceAuthor?: string
  sourceOffset?: { start: number; end: number }
}

/** Longest excerpt kept on a note. A longer selection is cut with an ellipsis. */
export const MAX_EXCERPT_CHARS = 4000
/** Longest comment or freeform body. */
export const MAX_COMMENT_CHARS = 20_000
/** Most notes kept per chat; the oldest drop first. */
export const MAX_NOTES_PER_CHAT = 200

/**
 * The colour after the most recently created excerpt note's colour. On a
 * timestamp tie the higher card wins: new notes go on top.
 */
export function nextExcerptColor(notes: readonly ThreadNote[]): NoteColor {
  let latest: ThreadNote | null = null
  for (const note of notes) {
    if (note.kind !== 'excerpt') continue
    if (!latest || note.createdAt > latest.createdAt) latest = note
  }
  if (!latest) return EXCERPT_COLOR_ROTATION[0]
  const at = EXCERPT_COLOR_ROTATION.indexOf(latest.color)
  return EXCERPT_COLOR_ROTATION[(at + 1) % EXCERPT_COLOR_ROTATION.length]
}

export function clampText(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text
}

/** First non-empty line of the note (comment first for freeform, excerpt first otherwise). */
export function noteTitle(note: Pick<ThreadNote, 'kind' | 'excerpt' | 'comment'>): string {
  const source =
    note.kind === 'excerpt' && note.excerpt ? note.excerpt : note.comment || note.excerpt || ''
  const line = source
    .split('\n')
    .map((l) => l.replace(/^\s*(?:[-*+]\s+)?(?:\[[ xX]?\]\s*)?/, '').trim())
    .find((l) => l.length > 0)
  return line ?? 'Empty note'
}

export function noteKindLabel(note: Pick<ThreadNote, 'kind' | 'isCode'>): string {
  if (note.kind === 'freeform') return 'Note'
  return note.isCode ? 'Code excerpt' : 'Excerpt'
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isOffset(value: unknown): value is { start: number; end: number } {
  return (
    isObject(value) &&
    Number.isInteger(value.start) &&
    Number.isInteger(value.end) &&
    (value.start as number) >= 0 &&
    (value.end as number) >= (value.start as number)
  )
}

/** One persisted note, or null when it is not a note of `chatId`. */
function sanitizeNote(raw: unknown, chatId: string): ThreadNote | null {
  if (!isObject(raw)) return null
  const { id, kind, color, comment, createdAt, updatedAt } = raw
  if (typeof id !== 'string' || id === '' || raw.chatId !== chatId) return null
  if (kind !== 'excerpt' && kind !== 'freeform') return null
  if (typeof color !== 'string' || !(NOTE_COLORS as readonly string[]).includes(color)) return null
  if (typeof comment !== 'string') return null
  if (typeof createdAt !== 'number' || typeof updatedAt !== 'number') return null
  const note: ThreadNote = {
    id,
    chatId,
    kind,
    color: color as NoteColor,
    comment: clampText(comment, MAX_COMMENT_CHARS),
    createdAt,
    updatedAt
  }
  if (kind === 'excerpt') {
    if (typeof raw.excerpt !== 'string' || raw.excerpt.trim() === '') return null
    note.excerpt = clampText(raw.excerpt, MAX_EXCERPT_CHARS)
    if (raw.isCode === true) note.isCode = true
    if (typeof raw.sourceMessageId === 'string') note.sourceMessageId = raw.sourceMessageId
    if (raw.sourceRole === 'user' || raw.sourceRole === 'agent') note.sourceRole = raw.sourceRole
    if (typeof raw.sourceAuthor === 'string') note.sourceAuthor = raw.sourceAuthor
    if (isOffset(raw.sourceOffset)) {
      note.sourceOffset = { start: raw.sourceOffset.start, end: raw.sourceOffset.end }
    }
    if (raw.sourceGone === true) note.sourceGone = true
  }
  return note
}

/** Persisted shape of one chat's notes. */
export interface PersistedThreadNotes {
  version: 1
  notes: ThreadNote[]
}

export function sanitizeThreadNotes(raw: unknown, chatId: string): ThreadNote[] {
  if (!isObject(raw) || !Array.isArray(raw.notes)) return []
  const seen = new Set<string>()
  const notes: ThreadNote[] = []
  for (const entry of raw.notes) {
    const note = sanitizeNote(entry, chatId)
    if (!note || seen.has(note.id)) continue
    seen.add(note.id)
    notes.push(note)
  }
  return retainNewestNotes(notes)
}

/**
 * Keep at most `max` notes, dropping the oldest by `createdAt` (on a tie, the
 * one lower in the panel) and keeping the panel order of the rest. A note
 * the user moved to the bottom is not evicted for being there.
 */
export function retainNewestNotes<T extends Pick<ThreadNote, 'createdAt'>>(
  notes: T[],
  max: number = MAX_NOTES_PER_CHAT
): T[] {
  const excess = notes.length - Math.max(0, max)
  if (excess <= 0) return notes
  const evicted = new Set(
    notes
      .map((note, index) => ({ createdAt: note.createdAt, index }))
      .sort((a, b) => a.createdAt - b.createdAt || b.index - a.index)
      .slice(0, excess)
      .map((entry) => entry.index)
  )
  return notes.filter((_, index) => !evicted.has(index))
}

/**
 * `live` over the record as another window left it. `known` are the ids the
 * record held when this window last read or wrote it: one it holds beyond
 * those was added elsewhere and goes on top, one it lacks was deleted
 * elsewhere. Of two texts the later edit wins.
 */
export function mergeStoredNotes(
  live: readonly ThreadNote[],
  stored: readonly ThreadNote[],
  known: ReadonlySet<string>
): ThreadNote[] {
  const liveIds = new Set(live.map((n) => n.id))
  const theirs = new Map(stored.map((n) => [n.id, n]))
  const added = stored.filter((n) => !known.has(n.id) && !liveIds.has(n.id))
  const kept = live.flatMap((note) => {
    const other = theirs.get(note.id)
    if (!other) return known.has(note.id) ? [] : [note]
    return [other.updatedAt > note.updatedAt ? other : note]
  })
  return [...added, ...kept]
}

/**
 * Where an excerpt note's source message is in the loaded chat. Message ids
 * are not stable forever (a live bubble and its restored twin can carry
 * different ids), so a note whose id no longer matches is re-anchored by its
 * excerpt text before it is called missing.
 */

/** Excerpts shorter than this (letters and digits) never re-anchor by text: too ambiguous. */
const MIN_REANCHOR_CHARS = 8

export type NoteSourceState =
  /** The source message is loaded; `messageId` is its current id. */
  | { status: 'live'; messageId: string }
  /** Not in the loaded window; older history may still hold it. */
  | { status: 'unloaded' }
  /** The source is gone (deleted, compacted, or the chat history no longer has it). */
  | { status: 'gone' }
  /** A freeform note, or an excerpt without a source. */
  | { status: 'none' }

/** Letters and digits only, lowercased: markdown, spacing and punctuation never decide a match. */
function matchKey(text: string): string {
  return text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '')
}

export function messageText(message: Pick<ChatMessage, 'blocks'>): string {
  return message.blocks
    .filter((b) => b.type === 'text')
    .map((b) => b.text ?? '')
    .join('')
}

/**
 * Resolve an excerpt note against the loaded messages. `historyComplete` is
 * true when the loaded messages are the whole chat (nothing older to load),
 * so a note that matches nothing is gone rather than unloaded. `shownIn` is the
 * chat the messages are of: after an agent switch not always the note's own, and
 * then only a copy made from the note's chat can be its source.
 */
export function resolveNoteSource(
  note: Pick<ThreadNote, 'kind' | 'excerpt' | 'sourceMessageId' | 'sourceRole' | 'sourceGone'> &
    Partial<Pick<ThreadNote, 'chatId'>>,
  messages: readonly ChatMessage[] | undefined,
  historyComplete: boolean,
  shownIn: string | undefined = note.chatId
): NoteSourceState {
  if (note.kind !== 'excerpt' || (!note.sourceMessageId && !note.excerpt)) return { status: 'none' }
  if (!messages || messages.length === 0) {
    return note.sourceGone ? { status: 'gone' } : { status: 'unloaded' }
  }
  const { chatId, sourceMessageId } = note
  const own = chatId === shownIn
  // The source was a copy itself: its id names one message in every later chat.
  const ofCopy = sourceMessageId?.startsWith(SWITCH_SPLICE_ID_PREFIX) ?? false
  if (sourceMessageId) {
    if ((own || ofCopy) && messages.some((m) => m.id === sourceMessageId)) {
      return { status: 'live', messageId: sourceMessageId }
    }
    // An agent switch copies the message into the next chat under a spliced id.
    const copy = chatId && messages.find((m) => isSpliceOf(m.id, chatId, sourceMessageId))
    if (copy) return { status: 'live', messageId: copy.id }
  }
  const key = matchKey(note.excerpt ?? '')
  if (key.length >= MIN_REANCHOR_CHARS) {
    for (let i = messages.length - 1; i >= 0; i--) {
      const m = messages[i]
      if (m.role === 'thought') continue
      if (note.sourceRole && m.role !== note.sourceRole) continue
      const copy =
        m.id.includes(`${SWITCH_SPLICE_ID_PREFIX}${chatId}:`) ||
        (ofCopy && m.id.startsWith(SWITCH_SPLICE_ID_PREFIX))
      if (!own && !copy) continue
      if (matchKey(messageText(m)).includes(key)) return { status: 'live', messageId: m.id }
    }
  }
  if (note.sourceGone || historyComplete) return { status: 'gone' }
  return { status: 'unloaded' }
}
