import { renderHook } from '@testing-library/react'
import { toast } from 'sonner'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { ThreadNote } from '@/lib/thread-notes/note-model'
import {
  _resetHistoryHeadsForTesting,
  type ChatMessage,
  type LoadOlderResult,
  useAcpStore
} from '@/stores/acp-store'
import { noteHistoryHead } from '@/stores/acp-store/history-head'
import {
  _resetThreadNotesForTesting,
  hydrateThreadNotes,
  useThreadNotesStore
} from '@/stores/thread-notes-store'
import { jumpToNote, useNoteSources } from './note-sources'

vi.mock('@/lib/api', () => ({
  persistenceApi: {
    read: vi.fn(() => Promise.resolve({ success: false, code: 'KEY_NOT_FOUND', error: 'none' })),
    write: vi.fn(() => Promise.resolve({ success: true, data: undefined }))
  }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('sonner', () => ({ toast: Object.assign(vi.fn(), { error: vi.fn() }) }))

const CHAT = 'chat-src'

const message = (i: number, text = `message number ${i}`): ChatMessage => ({
  id: `m${i}`,
  role: 'agent',
  blocks: [{ type: 'text', text }],
  streaming: false,
  timestamp: i
})

/** A 50-message tail window (m100..m149) of a longer chat. */
const tail = (): ChatMessage[] => Array.from({ length: 50 }, (_, i) => message(100 + i))

function addNote(sourceMessageId: string, excerpt: string): ThreadNote {
  const note = useThreadNotesStore
    .getState()
    .addExcerptNote({ chatId: CHAT, excerpt, sourceMessageId, sourceRole: 'agent' })
  if (!note) throw new Error('note not added')
  return note
}

const noteNow = (id: string): ThreadNote | undefined =>
  useThreadNotesStore.getState().byChat[CHAT]?.find((n) => n.id === id)

function setMessages(messages: ChatMessage[]): void {
  useAcpStore.setState({ messages: { ...useAcpStore.getState().messages, [CHAT]: messages } })
}

function mockLoadOlder(...results: LoadOlderResult[]): ReturnType<typeof vi.fn> {
  const load = vi.fn(async () => results.shift() ?? 'head')
  useAcpStore.setState({ loadOlderMessages: load })
  return load
}

beforeEach(async () => {
  vi.clearAllMocks()
  _resetThreadNotesForTesting()
  _resetHistoryHeadsForTesting()
  await hydrateThreadNotes(CHAT)
  setMessages(tail())
})

describe('useNoteSources', () => {
  it('keeps a source in older history unloaded while the window is a partial tail', () => {
    const note = addNote('m3', 'an excerpt from far back in this chat')
    const { result } = renderHook(() =>
      useNoteSources(CHAT, useThreadNotesStore.getState().byChat[CHAT] ?? [])
    )
    // 50 messages is under the live window cap, but is not the whole chat.
    expect(result.current.get(note.id)).toEqual({ status: 'unloaded' })
  })

  it('shows the source gone once the window provably starts at the chat head', () => {
    noteHistoryHead(CHAT, 'm100')
    const note = addNote('m3', 'an excerpt from far back in this chat')
    const { result } = renderHook(() =>
      useNoteSources(CHAT, useThreadNotesStore.getState().byChat[CHAT] ?? [])
    )
    expect(result.current.get(note.id)).toEqual({ status: 'gone' })
  })

  it('drops the proof when the head moves (a trim or a prepended page)', () => {
    noteHistoryHead(CHAT, 'm100')
    setMessages(tail().slice(10))
    const note = addNote('m3', 'an excerpt from far back in this chat')
    const { result } = renderHook(() =>
      useNoteSources(CHAT, useThreadNotesStore.getState().byChat[CHAT] ?? [])
    )
    expect(result.current.get(note.id)).toEqual({ status: 'unloaded' })
  })
})

describe('jumpToNote', () => {
  it('pages back until it finds the source, then jumps', async () => {
    const note = addNote('m42', 'an excerpt from far back in this chat')
    const load = vi.fn(async (): Promise<LoadOlderResult> => {
      const current = useAcpStore.getState().messages[CHAT] ?? []
      setMessages([message(42), ...current])
      return 'loaded'
    })
    useAcpStore.setState({ loadOlderMessages: load })
    await jumpToNote(note)
    expect(load).toHaveBeenCalledTimes(1)
    expect(useThreadNotesStore.getState().jumpRequest?.noteId).toBe(note.id)
    expect(noteNow(note.id)?.sourceGone).toBeUndefined()
  })

  it('does not mark the source gone when a load could not run', async () => {
    const note = addNote('m3', 'an excerpt from far back in this chat')
    mockLoadOlder('failed')
    await jumpToNote(note)
    expect(noteNow(note.id)?.sourceGone).toBeUndefined()
    expect(toast.error).toHaveBeenCalledWith('Could not load older messages to find that excerpt.')
  })

  it('does not treat a load that added nothing as the head', async () => {
    const note = addNote('m3', 'an excerpt from far back in this chat')
    // An in-flight load elsewhere, or a page of duplicates: nothing new, not the head.
    const load = mockLoadOlder('loaded', 'loaded', 'head')
    await jumpToNote(note)
    expect(load).toHaveBeenCalledTimes(3)
    expect(noteNow(note.id)?.sourceGone).toBe(true)
    expect(toast).toHaveBeenCalledWith('The message this note came from is no longer in the chat.')
  })

  it('marks the source gone without loading when the head is already loaded', async () => {
    noteHistoryHead(CHAT, 'm100')
    const note = addNote('m3', 'an excerpt from far back in this chat')
    const load = mockLoadOlder()
    await jumpToNote(note)
    expect(load).not.toHaveBeenCalled()
    expect(noteNow(note.id)?.sourceGone).toBe(true)
  })

  it('keeps the source when a load throws', async () => {
    const note = addNote('m3', 'an excerpt from far back in this chat')
    useAcpStore.setState({ loadOlderMessages: vi.fn(() => Promise.reject(new Error('disk'))) })
    await jumpToNote(note)
    expect(noteNow(note.id)?.sourceGone).toBeUndefined()
    expect(toast.error).toHaveBeenCalled()
  })
})
