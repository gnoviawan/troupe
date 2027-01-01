import { PersistenceKeys } from '@shared/types/persistence.types'
import {
  act,
  cleanup,
  createEvent,
  fireEvent,
  render,
  renderHook,
  screen
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { NotesPanel } from '@/components/notes/NotesPanel'
import { jumpToNote, useNoteSources } from '@/components/notes/note-sources'
import { conversationMemberIds } from '@/lib/session-chain'
import { mockAcpSession, mockSessionIndexEntry } from '@/lib/test-utils/acp'
import type { ThreadNote } from '@/lib/thread-notes/note-model'
import { _resetHistoryHeadsForTesting, type ChatMessage, useAcpStore } from '@/stores/acp-store'
import { noteHistoryHead } from '@/stores/acp-store/history-head'
import { useLoadedThreadNotes, useThreadNotes } from '@/stores/conversation-notes'
import { useQuickChatStore } from '@/stores/quick-chat-store'
import { _resetThreadNotesForTesting, useThreadNotesStore } from '@/stores/thread-notes-store'
import { useWorkspaceStore } from '@/stores/workspace-store'

const { read, write, toasts } = vi.hoisted(() => ({
  read: vi.fn(),
  write: vi.fn(),
  toasts: [] as Array<{ action?: { onClick: () => void } }>
}))
vi.mock('@/lib/api', async (original) => ({
  ...(await original<typeof import('@/lib/api')>()),
  persistenceApi: { read, write, writeDebounced: vi.fn(), delete: vi.fn() }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('sonner', () => ({
  toast: Object.assign((_title: string, options: (typeof toasts)[number]) => toasts.push(options), {
    error: vi.fn()
  })
}))

/** What another window saves right before this one's next write of the record arrives. */
let meanwhile: Array<{ chatId: string; notes: ThreadNote[] }>
/** A host from before it checked the revision of these records. */
let oldHost: boolean
let refused: number
/** Writes of a record sent while an earlier one was still on its way. */
let overlaps: number
/** The record as this page last read or wrote it, which is what its writes are made over. */
let seen: Record<string, string | undefined>
/** What the host keeps, by storage key. */
let records: Record<string, { version: 1; notes: ThreadNote[] }>

const note = (chatId: string, id: string, comment: string, at: number): ThreadNote => ({
  id,
  chatId,
  kind: 'freeform',
  color: 'neutral',
  comment,
  createdAt: at,
  updatedAt: at
})
const keep = (chatId: string, ...notes: ThreadNote[]): void => {
  records[PersistenceKeys.threadNotes(chatId)] = { version: 1, notes }
}
const saved = (chatId: string): string[] =>
  records[PersistenceKeys.threadNotes(chatId)]?.notes.map((n) => n.comment) ?? []
const settle = (): Promise<void> =>
  act(async () => void (await new Promise((r) => setTimeout(r, 0))))

/** Show `chatId` beside the Notes panel: in a tab, or in the quick chat view. */
async function shows(chatId: string, quick = false): Promise<void> {
  cleanup()
  const tab = { type: 'agent-chat' as const, id: `chat-${chatId}`, sessionId: chatId }
  useAcpStore.setState({ sessions: { [chatId]: mockAcpSession({ id: chatId, projectId: 'p1' }) } })
  useWorkspaceStore.setState({
    root: {
      type: 'leaf',
      id: 'pane',
      tabs: quick ? [] : [tab],
      activeTabId: quick ? null : tab.id
    },
    activePaneId: 'pane'
  } as never)
  useQuickChatStore.setState({
    view: quick ? { mode: 'chat', sessionId: chatId } : { mode: 'closed' }
  } as never)
  render(<NotesPanel projectId="p1" />)
  await settle()
}

const card = (text: string): HTMLElement => screen.getByText(text).closest('article') as HTMLElement
const cards = (): string[] =>
  screen.queryAllByRole('article').map((el) => el.getAttribute('aria-label') ?? '')
async function press(text: string, label: string): Promise<void> {
  const button = [...card(text).querySelectorAll('button')].find(
    (el) => el.getAttribute('aria-label') === label
  )
  if (!button) throw new Error(`no ${label}`)
  fireEvent.click(button)
  await settle()
}
async function edit(text: string, next: string): Promise<void> {
  await press(text, 'Edit note')
  const field = screen.getByRole('textbox', { name: 'Note' })
  fireEvent.change(field, { target: { value: next } })
  fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true, metaKey: true })
  await settle()
}

const chat = (id: string, continuedFrom?: string, projectId = 'p1') =>
  mockSessionIndexEntry({ id, continuedFrom, projectId })

beforeEach(() => {
  _resetThreadNotesForTesting()
  records = {}
  toasts.length = 0
  meanwhile = []
  oldHost = false
  refused = 0
  overlaps = 0
  const sending = new Set<string>()
  seen = {}
  read.mockReset().mockImplementation(async (key: string) => {
    const data = structuredClone(records[key])
    seen[key] = JSON.stringify(data)
    return data ? { success: true, data } : { success: false, code: 'KEY_NOT_FOUND', error: '-' }
  })
  write.mockReset().mockImplementation(async (key: string, data, opts) => {
    const at = meanwhile.findIndex((w) => PersistenceKeys.threadNotes(w.chatId) === key)
    const other = at === -1 ? undefined : meanwhile.splice(at, 1)[0]
    if (other) keep(other.chatId, ...other.notes)
    if (sending.has(key)) overlaps++
    sending.add(key)
    await Promise.resolve()
    sending.delete(key)
    if (!oldHost && opts?.ifUnchanged && seen[key] !== JSON.stringify(records[key])) {
      refused++
      return { success: false, code: 'STORE_CAS_FAILED', error: 'changed' }
    }
    records[key] = structuredClone(data)
    seen[key] = JSON.stringify(data)
    return { success: true, data: undefined }
  })
  // Switched twice in another window; "apart" has nothing to do with it.
  keep('one', note('one', 'n2', 'second', 2), note('one', 'n1', 'first', 1))
  keep('two', note('two', 'n3', 'third', 3))
  keep('apart', note('apart', 'n9', 'somewhere else', 9))
  useAcpStore.setState({
    sessionIndex: [chat('three', 'two'), chat('two', 'one'), chat('one'), chat('apart')],
    messages: {}
  })
})
afterEach(() => {
  cleanup()
  useQuickChatStore.setState({ view: { mode: 'closed' } })
  useAcpStore.setState({ sessions: {}, sessionIndex: [], messages: {} })
})

describe('the Notes panel after an agent switch', () => {
  it.each([
    false,
    true
  ])('shows the notes of the whole conversation (quick chat: %s)', async (quick) => {
    const before = structuredClone(records)
    await shows('three', quick)
    expect(cards()).toEqual(['third', 'second', 'first'])
    expect(records).toEqual(before)

    const field = screen.getByRole('textbox', { name: 'Add a note' })
    fireEvent.change(field, { target: { value: 'fourth' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    await settle()
    expect(cards()).toEqual(['fourth', 'third', 'second', 'first'])
    // Each note is saved once, with the chat it was written in.
    expect(['one', 'two', 'three'].map(saved)).toEqual([['second', 'first'], ['third'], ['fourth']])

    await shows('apart', quick)
    expect(cards()).toEqual(['somewhere else'])
  })

  it('edits, deletes and brings back a note from before the switch', async () => {
    await shows('three')
    await edit('second', 'second thoughts')
    expect(cards()).toEqual(['third', 'second thoughts', 'first'])
    await press('first', 'Delete note')
    expect(cards()).toEqual(['third', 'second thoughts'])
    expect(saved('one')).toEqual(['second thoughts'])
    act(() => toasts[0]?.action?.onClick())
    await settle()
    expect(cards()).toEqual(['third', 'second thoughts', 'first'])
    expect(saved('one')).toEqual(['second thoughts', 'first'])
    await press('second thoughts', 'Delete note')
    await press('first', 'Delete note')
    expect(cards()).toEqual(['third'])
    expect(saved('one')).toEqual([])
    expect(saved('apart')).toEqual(['somewhere else'])
  })

  it('keeps what an older window did to the ended chat', async () => {
    await shows('three')
    keep('one', note('one', 'n5', 'from the old window', 5), note('one', 'n1', 'first', 1))
    await edit('first', 'first of all')
    // Their note stays, and the one they deleted does not come back.
    expect(saved('one')).toEqual(['from the old window', 'first of all'])
    expect(cards()).toEqual(['third', 'from the old window', 'first of all'])
  })

  it('overwrites nothing when the ended chat cannot be read before a save', async () => {
    await shows('three')
    keep(
      'one',
      note('one', 'n5', 'theirs', 5),
      note('one', 'n2', 'second', 2),
      note('one', 'n1', 'first', 1)
    )
    const before = structuredClone(records)
    read.mockResolvedValueOnce({ success: false, code: 'STORE', error: 'the disk is full' })
    await press('first', 'Delete note')
    expect(records).toEqual(before)
    await press('second', 'Delete note')
    expect(saved('one')).toEqual(['theirs'])
  })

  it('keeps every note when the record of the ended chat is gone', async () => {
    await shows('three')
    delete records[PersistenceKeys.threadNotes('one')]
    await press('first', 'Delete note')
    expect(cards()).toEqual(['third', 'second'])
    expect(saved('one')).toEqual(['second'])
  })

  it('keeps a note whose save failed before the switch', async () => {
    useAcpStore.setState({ sessionIndex: [chat('one')] })
    await shows('one')
    write.mockResolvedValueOnce({ success: false, code: 'STORE', error: 'the disk is full' })
    act(() => void useThreadNotesStore.getState().addFreeformNote('one', 'not saved'))
    await settle()
    expect(saved('one')).toEqual(['second', 'first'])
    useAcpStore.setState({ sessionIndex: [chat('one'), chat('two', 'one')] })
    await shows('two')
    await press('first', 'Delete note')
    expect(saved('one')).toEqual(['not saved', 'second'])
  })

  it('drops an excerpt above the notes from before the switch, where the line shows it', async () => {
    await shows('two')
    const list = screen.getByRole('region', { name: 'Notes in this chat' })
    const payload = JSON.stringify({ chatId: 'two', text: 'dropped', isCode: false, source: null })
    const dataTransfer = {
      types: ['application/x-troupe-note-excerpt'],
      getData: () => payload,
      dropEffect: 'none'
    }
    // The test DOM gives a drag event no place of its own.
    const over = createEvent.dragOver(list, { dataTransfer })
    Object.defineProperty(over, 'clientY', { value: 5000 })
    fireEvent(list, over)
    const lines = [...list.querySelectorAll('li')].map(
      (li) => li.querySelector(':scope > .bg-primary-fill') !== null
    )
    expect(lines).toEqual([false, true, false])
    fireEvent.drop(list, { dataTransfer })
    await settle()
    expect(cards()).toEqual(['third', 'dropped', 'second', 'first'])
  })

  it('mentions a note from before the switch in the chat that goes on', async () => {
    await shows('three')
    await press('first', 'Mention in the composer')
    expect(useThreadNotesStore.getState().mentionRequest).toMatchObject({
      chatId: 'three',
      noteId: 'n1'
    })
    // The composer's own menu offers it too.
    const { result } = renderHook(() => useLoadedThreadNotes('three'))
    expect(result.current.map((n) => n.id)).toEqual(['n3', 'n2', 'n1'])
  })
})

describe('two windows that save notes at once', () => {
  const add = async (...texts: string[]): Promise<void> => {
    act(() => {
      for (const text of texts) useThreadNotesStore.getState().addFreeformNote('two', text)
    })
    await settle()
  }
  const third = note('two', 'n3', 'third', 3)
  beforeEach(() => {
    useAcpStore.setState({ sessionIndex: [chat('two', 'one'), chat('one')] })
  })

  it('keeps both notes, for the chat on screen and for the ended one', async () => {
    await shows('two')
    meanwhile = [{ chatId: 'two', notes: [note('two', 't1', 'theirs', 7), third] }]
    await add('mine')
    expect(saved('two')).toEqual(['theirs', 'mine', 'third'])
    expect(cards()).toEqual(['theirs', 'mine', 'third', 'second', 'first'])
    meanwhile = [
      {
        chatId: 'one',
        notes: [
          note('one', 't2', 'theirs too', 8),
          note('one', 'n2', 'second', 2),
          note('one', 'n1', 'first', 1)
        ]
      }
    ]
    await press('first', 'Delete note')
    expect(saved('one')).toEqual(['theirs too', 'second'])
    expect(refused).toBe(2)
  })

  it('gives up after a few tries, and keeps the note for the next save', async () => {
    await shows('two')
    meanwhile = Array.from({ length: 20 }, (_, i) => ({
      chatId: 'two',
      notes: [note('two', `t${i}`, `theirs ${i}`, 10 + i), third]
    }))
    await add('mine')
    expect(refused).toBeGreaterThan(1)
    expect(refused).toBeLessThan(6)
    expect(cards()).toContain('mine')
    // Only the last failure reaches the user.
    const quiet = write.mock.calls.map(([, , opts]) => opts?.retrying)
    expect(quiet).toEqual([...Array(quiet.length - 1).fill(true), false])
    meanwhile = []
    const [theirs] = saved('two')
    await add('more')
    expect(saved('two')).toEqual(expect.arrayContaining(['more', 'mine', 'third', theirs]))
  })

  it('never collides with itself when notes are written in a row', async () => {
    await shows('two')
    await add('a', 'b', 'c')
    expect(saved('two')).toEqual(['c', 'b', 'a', 'third'])
    expect([refused, overlaps]).toEqual([0, 0])
  })

  it('reads again before it writes over a record it could not read after a conflict', async () => {
    await shows('two')
    meanwhile = [{ chatId: 'two', notes: [note('two', 't1', 'theirs', 7), third] }]
    read.mockResolvedValueOnce({ success: false, code: 'STORE', error: 'the disk is full' })
    await add('mine')
    expect(saved('two')).toEqual(['theirs', 'third'])
    // The page's own next write reads the key again, so its base alone proves nothing.
    seen[PersistenceKeys.threadNotes('two')] = JSON.stringify(
      records[PersistenceKeys.threadNotes('two')]
    )
    await add('more')
    expect(saved('two')).toEqual(['theirs', 'more', 'mine', 'third'])
  })

  it('still saves on an older host', async () => {
    oldHost = true
    await shows('two')
    await add('a')
    await press('first', 'Delete note')
    expect([saved('two'), saved('one')]).toEqual([['a', 'third'], ['second']])
  })
})

describe('an excerpt from before the switch', () => {
  const excerpt: ThreadNote = {
    ...note('one', 'e1', '', 1),
    kind: 'excerpt',
    excerpt: 'hi',
    sourceMessageId: 'm1'
  }
  const said = (id: string, text: string): ChatMessage =>
    ({ id, role: 'user', blocks: [{ type: 'text', text }] }) as ChatMessage
  const sourceIn = async (messages: ChatMessage[]): Promise<unknown> => {
    keep('one', excerpt)
    useAcpStore.setState({ messages: { two: messages } })
    const { result } = renderHook(() => useNoteSources('two', useThreadNotes('two')))
    await settle()
    return result.current.get('e1')
  }

  it('is not taken for a message of the new chat with the same id', async () => {
    const own = said('m1', 'something else')
    expect(await sourceIn([own])).toEqual({ status: 'unloaded' })
    act(() =>
      useAcpStore.setState({ messages: { two: [said('switch-splice:one:m1', 'hi'), own] } })
    )
    const { result } = renderHook(() => useNoteSources('two', useThreadNotes('two')))
    expect(result.current.get('e1')).toEqual({ status: 'live', messageId: 'switch-splice:one:m1' })
  })

  it('is not gone while the chats before the shown one are not loaded', async () => {
    noteHistoryHead('two', 'm1')
    useAcpStore.setState({ agentSwitches: { two: [{ newSessionId: 'two' } as never] } })
    const load = vi.fn(async () => {
      useAcpStore.setState({
        messages: { two: [said('switch-splice:one:m1', 'hi'), said('m1', 'something else')] }
      })
      return 'loaded' as const
    })
    useAcpStore.setState({ loadOlderMessages: load })
    expect(await sourceIn([said('m1', 'something else')])).toEqual({ status: 'unloaded' })
    await act(() => jumpToNote(excerpt, 'two'))
    expect(load).toHaveBeenCalledTimes(1)
    expect(useThreadNotesStore.getState().jumpRequest).toMatchObject({ noteId: 'e1' })
    _resetHistoryHeadsForTesting()
    useAcpStore.setState({ agentSwitches: {} })
  })

  it('leads to the copy of its message, too short to be found by its words', async () => {
    const excerpt: ThreadNote = {
      ...note('one', 'e1', '', 1),
      kind: 'excerpt',
      excerpt: 'hi',
      sourceMessageId: 'm1'
    }
    keep('one', excerpt)
    const copy = 'switch-splice:two:switch-splice:one:m1'
    const message = {
      id: copy,
      role: 'user',
      blocks: [{ type: 'text', text: 'hi' }]
    } as ChatMessage
    useAcpStore.setState({ messages: { three: [message] } })
    const { result } = renderHook(() => {
      const notes = useThreadNotes('three')
      return { notes, sources: useNoteSources('three', notes) }
    })
    await settle()
    expect(result.current.sources.get('e1')).toEqual({ status: 'live', messageId: copy })
    await act(() => jumpToNote(excerpt, 'three'))
    expect(useThreadNotesStore.getState().jumpRequest).toMatchObject({
      chatId: 'three',
      noteId: 'e1'
    })
    // The note keeps the id its own chat has.
    await settle()
    expect(records[PersistenceKeys.threadNotes('one')]?.notes).toEqual([excerpt])
  })
})

describe('conversationMemberIds', () => {
  it('names the conversation from any of its chats, and follows a live switch the index lacks', () => {
    const entries = [
      chat('b', 'a', ''),
      chat('a', undefined, '__unassigned__'),
      chat('x', 'a', 'p2')
    ]
    expect(conversationMemberIds(entries, 'b', [])).toEqual(['a', 'b'])
    expect(conversationMemberIds(entries, 'x', [])).toEqual(['x'])
    expect(conversationMemberIds(entries, 'unknown', [])).toEqual(['unknown'])
    const links = [
      ['d', { sourceId: 'c' }],
      ['c', { sourceId: 'b' }]
    ] as const
    for (const id of ['a', 'b', 'c', 'd']) {
      expect(conversationMemberIds(entries, id, links)).toEqual(['a', 'b', 'c', 'd'])
    }
  })
})
