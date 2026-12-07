/**
 * Note mention pills: notes from the chat's Notes panel that the user
 * mentioned from the composer's @ menu or a note card's @ button.
 *
 * ## Display-string token
 *
 * `\uE010<label>\u001F<noteId>\uE011`. The label is what the pill shows (the
 * note's first line, capped). The token never carries the note body: a send
 * reads the note from the store, so an edit made after the pick still goes out.
 *
 * ## Wire
 *
 * Each pill becomes `(note: <label> [troupe-note:<id>])` where the user placed
 * it, and the note itself rides in a separate `<troupe-note>` envelope block
 * (`resolveNoteContexts` in `lib/composer/retry-wire.ts`). A pill whose note
 * was deleted before the send is dropped from the wire.
 */

export const NOTE_TOKEN_START = '\uE010'
export const NOTE_TOKEN_END = '\uE011'
export const NOTE_TOKEN_SEP = '\u001F'

/** Longest pill label; a longer first line is cut with an ellipsis. */
export const MAX_NOTE_LABEL_CHARS = 40

export interface NoteRef {
  label: string
  noteId: string
}

export type NoteSegment = { kind: 'text'; text: string } | { kind: 'note'; ref: NoteRef }

const ID_RE = /^[A-Za-z0-9_-]{1,64}$/
// Sentinels, the unit separator and brackets (they would end the wire label).
const CONTROL_RE = new RegExp(`[\\uE000-\\uE011${NOTE_TOKEN_SEP}[\\]]`, 'g')

/** A pill-safe one-line label: no sentinels, brackets or line breaks, capped. */
export function noteLabelText(label: string): string {
  const flat = label.replace(CONTROL_RE, '').replace(/\s+/g, ' ').trim()
  const chars = Array.from(flat)
  return chars.length > MAX_NOTE_LABEL_CHARS
    ? `${chars.slice(0, MAX_NOTE_LABEL_CHARS - 1).join('')}…`
    : flat
}

export function isNoteId(id: string): boolean {
  return ID_RE.test(id)
}

export function noteToken(ref: NoteRef): string {
  const label = noteLabelText(ref.label) || 'Note'
  return `${NOTE_TOKEN_START}${label}${NOTE_TOKEN_SEP}${ref.noteId}${NOTE_TOKEN_END}`
}

function decode(inner: string): NoteRef | null {
  const sep = inner.lastIndexOf(NOTE_TOKEN_SEP)
  if (sep <= 0) return null
  const noteId = inner.slice(sep + 1)
  if (!isNoteId(noteId)) return null
  return { label: inner.slice(0, sep), noteId }
}

/** Split a display string into text runs and note pills. Malformed tokens stay text. */
export function parseNoteSegments(value: string): NoteSegment[] {
  if (!value.includes(NOTE_TOKEN_START)) {
    return value.length > 0 ? [{ kind: 'text', text: value }] : []
  }
  const segments: NoteSegment[] = []
  let text = ''
  let i = 0
  while (i < value.length) {
    const start = value.indexOf(NOTE_TOKEN_START, i)
    if (start === -1) break
    const end = value.indexOf(NOTE_TOKEN_END, start + 1)
    if (end === -1) break
    text += value.slice(i, start)
    const ref = decode(value.slice(start + 1, end))
    if (ref === null) {
      text += value.slice(start, end + 1)
    } else {
      if (text.length > 0) segments.push({ kind: 'text', text })
      text = ''
      segments.push({ kind: 'note', ref })
    }
    i = end + 1
  }
  text += value.slice(i)
  if (text.length > 0) segments.push({ kind: 'text', text })
  return segments
}

export function hasNoteTokens(value: string): boolean {
  return (
    value.includes(NOTE_TOKEN_START) &&
    parseNoteSegments(value).some((segment) => segment.kind === 'note')
  )
}

/** Unique refs in pill order. */
export function extractNoteRefs(value: string): NoteRef[] {
  const seen = new Set<string>()
  const refs: NoteRef[] = []
  for (const segment of parseNoteSegments(value)) {
    if (segment.kind !== 'note' || seen.has(segment.ref.noteId)) continue
    seen.add(segment.ref.noteId)
    refs.push(segment.ref)
  }
  return refs
}

/** Splice a pill in place of the `deleteBefore` chars before `caret`, plus a trailing space. */
export function insertNoteToken(
  value: string,
  caret: number,
  ref: NoteRef,
  deleteBefore = 0
): { value: string; caret: number } {
  const start = Math.max(0, Math.min(caret - deleteBefore, value.length))
  const end = Math.max(start, Math.min(caret, value.length))
  const before = value.slice(0, start)
  const token = noteToken(ref)
  return { value: `${before}${token} ${value.slice(end)}`, caret: before.length + token.length + 1 }
}

export function replaceNoteTokensInline(
  value: string,
  label: (ref: NoteRef) => string = (ref) => ref.label
): string {
  if (!value.includes(NOTE_TOKEN_START)) return value
  return parseNoteSegments(value)
    .map((segment) => (segment.kind === 'note' ? label(segment.ref) : segment.text))
    .join('')
}

/**
 * Drop every pill whose note no longer exists, with the space the splicer
 * added after it, so a deleted note never reaches the wire or the bubble.
 */
export function pruneNoteTokens(value: string, exists: (noteId: string) => boolean): string {
  if (!value.includes(NOTE_TOKEN_START)) return value
  const segments = parseNoteSegments(value)
  let out = ''
  let dropSpace = false
  for (const segment of segments) {
    if (segment.kind === 'note') {
      if (exists(segment.ref.noteId)) {
        out += noteToken(segment.ref)
        dropSpace = false
      } else {
        dropSpace = true
      }
      continue
    }
    out += dropSpace && segment.text.startsWith(' ') ? segment.text.slice(1) : segment.text
    dropSpace = false
  }
  return out
}

// A label can itself contain `(note: `, which would end the label early on
// restore. The wire adds one backslash to every `(note\*: ` in the label and
// the restore takes one away, so any label round-trips exactly.
const escapeLabel = (label: string): string => label.replace(/\(note(\\*): /g, '(note\\$1: ')
const unescapeLabel = (label: string): string => label.replace(/\(note\\(\\*): /g, '(note$1: ')

export function noteWireLabel(ref: NoteRef): string {
  return `(note: ${escapeLabel(ref.label)} [troupe-note:${ref.noteId}])`
}

const LABEL_RE = /\(note: ((?:(?!\(note: )[^\n])+?) \[troupe-note:([A-Za-z0-9_-]{1,64})\]\)/g

/** The inverse of {@link noteWireLabel} for a restored chat: each label becomes its pill. */
export function restoreNoteLabels(text: string): string {
  if (!text.includes('[troupe-note:')) return text
  return text.replace(LABEL_RE, (_label, escaped: string, noteId: string) =>
    noteToken({ label: unescapeLabel(escaped), noteId })
  )
}

// ----- Context envelope ------------------------------------------------------

const CLOSE_TAG = '</troupe-note>'
const OPEN_RE = /^<troupe-note id="[A-Za-z0-9_-]{1,64}" label="[^"]*">\n/
const ESCAPES: Record<string, string> = { '&': '&amp;', '"': '&quot;', '<': '&lt;', '>': '&gt;' }
const escapeAttr = (value: string): string => value.replace(/[&"<>]/g, (c) => ESCAPES[c] ?? c)

const ENVELOPE_INTRO = 'A note the user kept from this chat and mentioned in the message.'

export function noteEnvelope(ref: NoteRef, body: string): string {
  const safeBody = body.replaceAll(CLOSE_TAG, '<\\/troupe-note>')
  return `<troupe-note id="${ref.noteId}" label="${escapeAttr(noteLabelText(ref.label))}">\n${ENVELOPE_INTRO}\n${safeBody}\n${CLOSE_TAG}`
}

/** True for a wire block that is a note envelope (dropped when restoring a chat's display). */
export function isNoteEnvelope(text: string): boolean {
  return OPEN_RE.test(text) && text.endsWith(`\n${CLOSE_TAG}`)
}
