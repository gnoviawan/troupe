import { getSchema } from '@tiptap/core'
import StarterKit from '@tiptap/starter-kit'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  attemptNoteMention,
  NOTE_MENTION_ATTEMPTS,
  NotePill
} from '@/components/chat/composer/NotePillNode'
import { docToDisplayText, NOTE_PILL_NODE } from '@/lib/composer/doc-to-prompt'
import { draftFromTokens } from '@/lib/composer/draft-from-tokens'
import {
  extractNoteRefs,
  insertNoteToken,
  isNoteEnvelope,
  noteEnvelope,
  noteToken,
  noteWireLabel,
  parseNoteSegments,
  pruneNoteTokens,
  restoreNoteLabels
} from '@/lib/composer/note-tokens'
import {
  fairShares,
  NOTE_CONTEXT_CHARS,
  resolveMentionContexts,
  resolveNoteContexts
} from '@/lib/composer/retry-wire'
import { composerWireText } from '@/lib/composer/wire-text'
import { fileToken, sanitizeDisplayText } from '@/lib/skill-tokens'
import { wireBlocksToDisplay } from '@/lib/skills-wire-reverse'
import { _resetThreadNotesForTesting, useThreadNotesStore } from '@/stores/thread-notes-store'

vi.mock('@/lib/api', () => ({
  persistenceApi: {
    read: vi.fn(() => Promise.resolve({ success: false, code: 'KEY_NOT_FOUND', error: 'none' })),
    write: vi.fn(() => Promise.resolve({ success: true, data: undefined }))
  }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('sonner', () => ({ toast: { error: vi.fn() } }))

const schema = getSchema([StarterKit, NotePill])
const roundTrip = (value: string): string =>
  docToDisplayText(schema.nodeFromJSON(draftFromTokens(value)))

const ref = { label: 'Retry backs off', noteId: 'note-1' }

beforeEach(() => {
  _resetThreadNotesForTesting()
})

describe('note pill token', () => {
  it('parses, inserts and round-trips through the editor doc', () => {
    const { value, caret } = insertNoteToken('see @ret', 8, ref, 4)
    expect(value).toBe(`see ${noteToken(ref)} `)
    expect(caret).toBe(value.length)
    expect(parseNoteSegments(value)).toEqual([
      { kind: 'text', text: 'see ' },
      { kind: 'note', ref },
      { kind: 'text', text: ' ' }
    ])
    expect(roundTrip(value)).toBe(value)
    const doc = draftFromTokens(value)
    expect(JSON.stringify(doc)).toContain(NOTE_PILL_NODE)
  })

  it('titles a chat by the pill label', () => {
    expect(sanitizeDisplayText(`${noteToken(ref)} again`)).toBe('Retry backs off again')
  })

  it('drops the pill of a deleted note with its trailing space', () => {
    const kept = { label: 'Kept', noteId: 'kept' }
    const value = `a ${noteToken(ref)} b ${noteToken(kept)} c`
    expect(pruneNoteTokens(value, (id) => id === 'kept')).toBe(`a b ${noteToken(kept)} c`)
  })
})

describe('note pill on the wire', () => {
  it('labels a live note in place and drops a deleted one', () => {
    const value = `check ${noteToken(ref)} and ${noteToken({ label: 'Gone', noteId: 'gone' })}`
    const wire = composerWireText(value, [], {
      blocks: [],
      gaps: new Map(),
      liveNoteIds: new Set(['note-1'])
    })
    expect(wire).toBe(`check ${noteWireLabel(ref)} and`)
    expect(wire).not.toMatch(/[\uE000-\uF8FF]/)
  })

  it('restores the pill from a persisted wire prompt and drops the envelope', () => {
    const envelope = noteEnvelope(ref, 'Excerpt:\n> retry backs off')
    expect(isNoteEnvelope(envelope)).toBe(true)
    expect(
      wireBlocksToDisplay([
        { type: 'text', text: `see ${noteWireLabel(ref)}` },
        { type: 'text', text: envelope }
      ])
    ).toEqual([{ type: 'text', text: `see ${noteToken(ref)}` }])
    const tricky = { label: 'a (note: b', noteId: 'n2' }
    expect(restoreNoteLabels(noteWireLabel(tricky))).toBe(noteToken(tricky))
  })

  it('escapes a closing tag inside the note so the envelope stays whole', () => {
    const envelope = noteEnvelope(ref, 'text "</troupe-note>"')
    expect(envelope.match(/<\/troupe-note>/g)).toHaveLength(1)
    expect(isNoteEnvelope(envelope)).toBe(true)
  })

  it('serializes mentioned notes into envelopes, skipping deleted ones', async () => {
    const store = useThreadNotesStore.getState()
    const note = store.addExcerptNote({
      chatId: 'chat',
      excerpt: 'const delay = 2 ** attempt',
      isCode: true,
      comment: '- [ ] cap at 30s',
      sourceAuthor: 'Claude'
    })
    if (!note) throw new Error('note not added')
    const live = { label: 'const delay', noteId: note.id }
    const value = `${noteToken(live)} ${noteToken({ label: 'Gone', noteId: 'gone' })} fix`
    expect(extractNoteRefs(value)).toHaveLength(2)

    const blocks = resolveNoteContexts(value)
    expect(blocks).toHaveLength(1)
    const text = blocks[0]?.type === 'text' ? blocks[0].text : ''
    expect(text).toContain(`<troupe-note id="${note.id}" label="const delay">`)
    expect(text).toContain('Excerpt (from Claude):')
    expect(text).toContain('const delay = 2 ** attempt')
    expect(text).toContain('User note:\n- [ ] cap at 30s')

    const contexts = await resolveMentionContexts(value, null)
    expect(contexts?.liveNoteIds).toEqual(new Set([note.id]))
    expect(contexts?.blocks).toEqual(blocks)
  })
})

describe('note context budget', () => {
  const textOf = (block: { type: string; text?: string } | undefined): string =>
    block?.type === 'text' ? (block.text ?? '') : ''

  it('shares the room max-min fairly', () => {
    expect(fairShares([10, 100, 100], 110)).toEqual([10, 50, 50])
    expect(fairShares([10, 20], 100)).toEqual([10, 20])
    expect(fairShares([30, 30, 30], 10)).toEqual([3, 3, 4])
    expect(fairShares([5], -3)).toEqual([0])
  })

  it('shortens a note longer than the whole budget instead of dropping it', () => {
    const body = `START ${'x'.repeat(19_000)} END`
    const note = useThreadNotesStore.getState().addFreeformNote('chat', body)
    if (!note) throw new Error('note not added')
    const blocks = resolveNoteContexts(noteToken({ label: 'Long', noteId: note.id }))
    expect(blocks).toHaveLength(1)
    const text = textOf(blocks[0])
    expect(text.length).toBeLessThanOrEqual(NOTE_CONTEXT_CHARS)
    expect(text.length).toBeGreaterThan(NOTE_CONTEXT_CHARS - 200)
    expect(text).toContain('START x')
    expect(text).not.toContain('END')
    expect(text).toMatch(/shortened to fit the message: \d+ characters left out/)
    expect(isNoteEnvelope(text)).toBe(true)
  })

  it('sends every note when together they pass the budget, shortening only the long ones', () => {
    const store = useThreadNotesStore.getState()
    const small = store.addFreeformNote('chat', 'keep me whole')
    const code = store.addExcerptNote({
      chatId: 'chat',
      excerpt: `function a() {\n${'  step()\n'.repeat(400)}}`,
      isCode: true,
      comment: 'y'.repeat(15_000)
    })
    const big = store.addFreeformNote('chat', 'z'.repeat(15_000))
    if (!small || !code || !big) throw new Error('note not added')
    const value = [small, code, big].map((n) => noteToken({ label: 'n', noteId: n.id })).join(' ')
    const blocks = resolveNoteContexts(value)
    expect(blocks).toHaveLength(3)
    const [first, second, third] = blocks.map(textOf)
    expect(first).toContain('keep me whole')
    expect(first).not.toContain('shortened')
    expect(second).toContain('shortened to fit')
    expect(third).toContain('shortened to fit')
    // The code fence still opens and closes.
    expect(second.match(/^```$/gm)).toHaveLength(2)
    expect(first.length + second.length + third.length).toBeLessThanOrEqual(NOTE_CONTEXT_CHARS)
  })

  it('leaves notes that fit untouched', () => {
    const note = useThreadNotesStore.getState().addFreeformNote('chat', 'short')
    if (!note) throw new Error('note not added')
    const text = textOf(resolveNoteContexts(noteToken({ label: 'n', noteId: note.id }))[0])
    expect(text).toContain('short')
    expect(text).not.toContain('shortened')
  })
})

describe('note labels on restore', () => {
  it('keeps a file name inside a note label as label text', () => {
    const labelled = { label: 'Review (README.md)', noteId: 'note-9' }
    const restored = wireBlocksToDisplay([
      { type: 'text', text: `${noteWireLabel(labelled)} and (README.md)` },
      { type: 'resource_link', uri: 'file:///w/README.md', name: 'README.md' }
    ])
    expect(restored[0]).toEqual({
      type: 'text',
      text: `${noteToken(labelled)} and ${fileToken('README.md', '/w/README.md')}`
    })
    const text = restored[0]?.type === 'text' ? String(restored[0].text) : ''
    expect(extractNoteRefs(text)).toEqual([labelled])
  })
})

describe('note mention request', () => {
  const request = () => {
    const note = useThreadNotesStore.getState().addFreeformNote('chat-1', 'Retry backs off')
    if (!note) throw new Error('note not added')
    useThreadNotesStore.getState().requestMention('chat-1', note.id)
    const pending = useThreadNotesStore.getState().mentionRequest
    if (!pending) throw new Error('no request')
    return pending
  }

  it('retries while the editor is unavailable, then settles instead of staying stuck', () => {
    const pending = request()
    expect(attemptNoteMention(null, pending, 0)).toBe('retry')
    expect(useThreadNotesStore.getState().mentionRequest).toEqual(pending)
    expect(attemptNoteMention(null, pending, NOTE_MENTION_ATTEMPTS - 1)).toBe('done')
    expect(useThreadNotesStore.getState().mentionRequest).toBeNull()
  })

  it('settles a request whose note was deleted, and skips a stale one', () => {
    const pending = request()
    useThreadNotesStore.getState().deleteNote('chat-1', pending.noteId)
    expect(attemptNoteMention(null, pending, 0)).toBe('done')
    expect(useThreadNotesStore.getState().mentionRequest).toBeNull()
    expect(attemptNoteMention(null, pending, 0)).toBe('stale')
  })
})
