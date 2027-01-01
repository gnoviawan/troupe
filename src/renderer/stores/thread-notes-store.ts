import { PersistenceKeys } from '@shared/types/persistence.types'
import { create } from 'zustand'
import { persistenceApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import {
  clampText,
  type ExcerptNoteInput,
  MAX_COMMENT_CHARS,
  MAX_EXCERPT_CHARS,
  mergeStoredNotes,
  nextExcerptColor,
  type PersistedThreadNotes,
  retainNewestNotes,
  sanitizeThreadNotes,
  type ThreadNote
} from '@/lib/thread-notes/note-model'
import { randomUUID } from '@/lib/uuid'

const LOG_SOURCE = 'threadNotes'

/** A one-shot request from the Notes panel to a chat surface. A new `nonce` re-applies it. */
export interface NoteRequest {
  chatId: string
  noteId: string
  nonce: number
}

/** A deleted note and where it stood, so the undo toast can put it back in place. */
export interface DeletedNote {
  note: ThreadNote
  index: number
}

interface ThreadNotesState {
  /** Notes per chat, top of the panel first. */
  byChat: Record<string, ThreadNote[]>
  /** Scroll the chat to a note's source and pulse it. */
  jumpRequest: NoteRequest | null
  /** Insert a note pill into the chat's composer. */
  mentionRequest: NoteRequest | null
  addExcerptNote: (input: ExcerptNoteInput, index?: number) => ThreadNote | null
  addFreeformNote: (chatId: string, body: string, index?: number) => ThreadNote | null
  updateNoteComment: (chatId: string, noteId: string, comment: string) => void
  deleteNote: (chatId: string, noteId: string) => DeletedNote | null
  restoreNote: (deleted: DeletedNote) => void
  reorderNote: (chatId: string, noteId: string, toIndex: number) => void
  /** Record a re-anchored source id, or that the source is gone. */
  setNoteSource: (
    chatId: string,
    noteId: string,
    source: { messageId: string } | { gone: true }
  ) => void
  requestJump: (chatId: string, noteId: string) => void
  requestMention: (chatId: string, noteId: string) => void
  /** Drop a handled request (only when it is still the current one). */
  settleRequest: (kind: 'jump' | 'mention', nonce: number) => void
}

const hydrations = new Map<string, Promise<boolean>>()
const hydrated = new Set<string>()
/** The note ids each record held when it was last read or written here. */
const stored = new Map<string, ReadonlySet<string>>()
/** Chats an agent switch ended; see `noteEndedChats`. */
const ended = new Set<string>()
/** Chats whose record another window changed before this one's save arrived. */
const behind = new Set<string>()
/** The last save of each chat, so they run one after another. */
const saves = new Map<string, Promise<void>>()
/** How often one save is tried while other windows keep saving first. */
const MAX_TRIES = 4
let nonce = 0

const idsOf = (notes: readonly ThreadNote[]): ReadonlySet<string> => new Set(notes.map((n) => n.id))

function persist(chatId: string): void {
  // A write before the first read would replace the persisted list: the
  // hydration writes the merged list once it lands.
  if (!hydrated.has(chatId)) return
  const before = saves.get(chatId)
  const run = (before ? before.then(() => save(chatId)) : save(chatId))
    .catch((err: unknown) => {
      void logFrontendError({
        level: 'warn',
        source: LOG_SOURCE,
        message: `Could not save the notes of chat ${chatId}: ${err instanceof Error ? err.message : String(err)}`
      })
    })
    .finally(() => {
      if (saves.get(chatId) === run) saves.delete(chatId)
    })
  saves.set(chatId, run)
}

/**
 * Save the chat's notes as they are now. When another window saved first, its
 * record is merged in and the save tried again. A save that fails leaves the
 * notes here, and the next one saves them too.
 */
async function save(chatId: string): Promise<void> {
  for (let left = MAX_TRIES; left > 0; left--) {
    if (ended.has(chatId) || behind.has(chatId)) await mergeRecord(chatId)
    const notes = useThreadNotesStore.getState().byChat[chatId] ?? []
    const record: PersistedThreadNotes = { version: 1, notes }
    const result = await persistenceApi.write(PersistenceKeys.threadNotes(chatId), record, {
      ifUnchanged: true,
      retrying: left > 1
    })
    if (result.success) {
      stored.set(chatId, idsOf(notes))
      return
    }
    if (result.code !== 'STORE_CAS_FAILED') throw new Error(result.error)
    behind.add(chatId)
  }
  throw new Error('another window kept changing them')
}

/** The record's notes, or null when the chat has none yet. */
async function readRecord(chatId: string): Promise<ThreadNote[] | null> {
  const result = await persistenceApi.read<unknown>(PersistenceKeys.threadNotes(chatId))
  if (result.success) return sanitizeThreadNotes(result.data, chatId)
  if (result.code !== 'KEY_NOT_FOUND') throw new Error(result.error)
  return null
}

/** Read the chat's record again and merge it into the notes here. */
async function mergeRecord(chatId: string): Promise<void> {
  const record = await readRecord(chatId)
  const live = useThreadNotesStore.getState().byChat[chatId] ?? []
  const known = (record && stored.get(chatId)) || new Set<string>()
  const merged = retainNewestNotes(mergeStoredNotes(live, record ?? [], known))
  stored.set(chatId, idsOf(record ?? []))
  behind.delete(chatId)
  useThreadNotesStore.setState((state) => ({ byChat: { ...state.byChat, [chatId]: merged } }))
}

/**
 * An agent switch went on from these chats. Another window may still show one
 * and write to its record, so from now on it is read again before each save.
 */
export function noteEndedChats(chatIds: readonly string[]): void {
  for (const chatId of chatIds) ended.add(chatId)
}

function insertAt<T>(list: readonly T[], item: T, index: number | undefined): T[] {
  const at = index === undefined ? 0 : Math.max(0, Math.min(index, list.length))
  return [...list.slice(0, at), item, ...list.slice(at)]
}

export const useThreadNotesStore = create<ThreadNotesState>((set, get) => {
  const update = (chatId: string, fn: (notes: ThreadNote[]) => ThreadNote[]): void => {
    if (!chatId) return
    void hydrateThreadNotes(chatId)
    const current = get().byChat[chatId] ?? []
    const next = fn(current)
    if (next === current) return
    // Over the cap, the oldest note goes, wherever the user has moved it.
    const capped = retainNewestNotes(next)
    set((state) => ({ byChat: { ...state.byChat, [chatId]: capped } }))
    persist(chatId)
  }
  const patch = (chatId: string, noteId: string, fn: (note: ThreadNote) => ThreadNote): void =>
    update(chatId, (notes) => {
      const at = notes.findIndex((n) => n.id === noteId)
      if (at === -1) return notes
      const next = fn(notes[at])
      return next === notes[at] ? notes : notes.map((n, i) => (i === at ? next : n))
    })

  return {
    byChat: {},
    jumpRequest: null,
    mentionRequest: null,

    addExcerptNote: (input, index) => {
      const excerpt = input.excerpt.replace(/\r\n?/g, '\n')
      if (!input.chatId || excerpt.trim() === '') return null
      const now = Date.now()
      const note: ThreadNote = {
        id: randomUUID(),
        chatId: input.chatId,
        kind: 'excerpt',
        color: nextExcerptColor(get().byChat[input.chatId] ?? []),
        excerpt: clampText(excerpt, MAX_EXCERPT_CHARS),
        ...(input.isCode ? { isCode: true } : {}),
        comment: clampText(input.comment ?? '', MAX_COMMENT_CHARS),
        ...(input.sourceMessageId ? { sourceMessageId: input.sourceMessageId } : {}),
        ...(input.sourceRole ? { sourceRole: input.sourceRole } : {}),
        ...(input.sourceAuthor ? { sourceAuthor: input.sourceAuthor } : {}),
        ...(input.sourceOffset ? { sourceOffset: { ...input.sourceOffset } } : {}),
        createdAt: now,
        updatedAt: now
      }
      update(input.chatId, (notes) => insertAt(notes, note, index))
      void logFrontendError({
        level: 'info',
        source: LOG_SOURCE,
        message: `Excerpt note added (${input.isCode ? 'code' : 'text'}, ${excerpt.length} chars)`
      })
      return note
    },

    addFreeformNote: (chatId, body, index) => {
      if (!chatId || body.trim() === '') return null
      const now = Date.now()
      const note: ThreadNote = {
        id: randomUUID(),
        chatId,
        kind: 'freeform',
        color: 'neutral',
        comment: clampText(body.replace(/\r\n?/g, '\n'), MAX_COMMENT_CHARS),
        createdAt: now,
        updatedAt: now
      }
      update(chatId, (notes) => insertAt(notes, note, index))
      void logFrontendError({ level: 'info', source: LOG_SOURCE, message: 'Freeform note added' })
      return note
    },

    updateNoteComment: (chatId, noteId, comment) =>
      patch(chatId, noteId, (note) => {
        const next = clampText(comment.replace(/\r\n?/g, '\n'), MAX_COMMENT_CHARS)
        return next === note.comment ? note : { ...note, comment: next, updatedAt: Date.now() }
      }),

    deleteNote: (chatId, noteId) => {
      const notes = get().byChat[chatId] ?? []
      const index = notes.findIndex((n) => n.id === noteId)
      if (index === -1) return null
      const note = notes[index]
      update(chatId, (list) => list.filter((n) => n.id !== noteId))
      void logFrontendError({ level: 'info', source: LOG_SOURCE, message: 'Note deleted' })
      return { note, index }
    },

    restoreNote: ({ note, index }) =>
      update(note.chatId, (notes) =>
        notes.some((n) => n.id === note.id) ? notes : insertAt(notes, note, index)
      ),

    reorderNote: (chatId, noteId, toIndex) =>
      update(chatId, (notes) => {
        const from = notes.findIndex((n) => n.id === noteId)
        if (from === -1) return notes
        const rest = notes.filter((n) => n.id !== noteId)
        const at = Math.max(0, Math.min(toIndex > from ? toIndex - 1 : toIndex, rest.length))
        if (at === from) return notes
        return insertAt(rest, notes[from], at)
      }),

    setNoteSource: (chatId, noteId, source) =>
      patch(chatId, noteId, (note) => {
        if ('gone' in source) return note.sourceGone ? note : { ...note, sourceGone: true }
        if (note.sourceMessageId === source.messageId && !note.sourceGone) return note
        const { sourceGone: _gone, ...rest } = note
        return { ...rest, sourceMessageId: source.messageId }
      }),

    requestJump: (chatId, noteId) => set({ jumpRequest: { chatId, noteId, nonce: ++nonce } }),
    requestMention: (chatId, noteId) => set({ mentionRequest: { chatId, noteId, nonce: ++nonce } }),
    settleRequest: (kind, requestNonce) =>
      set((state) => {
        const key = kind === 'jump' ? 'jumpRequest' : 'mentionRequest'
        return state[key]?.nonce === requestNonce ? { [key]: null } : state
      })
  }
})

/**
 * Load a chat's persisted notes once, merged under any added this run (live
 * notes stay on top). Idempotent; resolves false when the read failed (the
 * next call reads again, and nothing is written until a read succeeds).
 */
export function hydrateThreadNotes(chatId: string): Promise<boolean> {
  if (!chatId) return Promise.resolve(false)
  const existing = hydrations.get(chatId)
  if (existing) return existing
  // Through a resolved promise: a persistence layer that throws synchronously
  // lands in the catch below like a failed read.
  const run = Promise.resolve()
    .then(() => readRecord(chatId))
    .then((record) => {
      const persisted = record ?? []
      hydrated.add(chatId)
      stored.set(chatId, idsOf(persisted))
      const live = useThreadNotesStore.getState().byChat[chatId] ?? []
      const liveIds = new Set(live.map((n) => n.id))
      const merged = retainNewestNotes([...live, ...persisted.filter((n) => !liveIds.has(n.id))])
      useThreadNotesStore.setState((state) => ({ byChat: { ...state.byChat, [chatId]: merged } }))
      if (live.length > 0) persist(chatId)
      return true
    })
    .catch((err: unknown) => {
      hydrations.delete(chatId)
      void logFrontendError({
        level: 'warn',
        source: LOG_SOURCE,
        message: `Could not read the notes of chat ${chatId}: ${err instanceof Error ? err.message : String(err)}`
      })
      return false
    })
  hydrations.set(chatId, run)
  return run
}

/** A note by id across every loaded chat. */
export function findThreadNote(noteId: string): ThreadNote | null {
  for (const notes of Object.values(useThreadNotesStore.getState().byChat)) {
    const note = notes.find((n) => n.id === noteId)
    if (note) return note
  }
  return null
}

/** Test-only: forget what was read and every note. */
export function _resetThreadNotesForTesting(): void {
  hydrations.clear()
  hydrated.clear()
  stored.clear()
  ended.clear()
  behind.clear()
  saves.clear()
  nonce = 0
  useThreadNotesStore.setState({ byChat: {}, jumpRequest: null, mentionRequest: null })
}
