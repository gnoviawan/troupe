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
import { type ChatMessage, useAcpStore } from '@/stores/acp-store'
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
  read.mockReset().mockImplementation(async (key: string) => {
    const data = structuredClone(records[key])
    return data ? { success: true, data } : { success: false, code: 'KEY_NOT_FOUND', error: '-' }
  })
  write.mockReset().mockImplementation(async (key: string, data) => {
    records[key] = structuredClone(data)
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

describe('an excerpt from before the switch', () => {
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
