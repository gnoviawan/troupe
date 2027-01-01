import type { Virtualizer } from '@tanstack/react-virtual'
import { act, cleanup, renderHook } from '@testing-library/react'
import { toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { openNotesTab, openQuickNotesTab } from '@/components/shell/column-tab-focus'
import { isMobileWebShellViewport } from '@/hooks/use-mobile-web-shell'
import { mockAcpSession, mockSessionIndexEntry } from '@/lib/test-utils/acp'
import { agentReuseKey } from '@/stores/acp-reuse-keys'
import { type AcpState, useAcpStore } from '@/stores/acp-store'
import { useQuickChatStore } from '@/stores/quick-chat-store'
import {
  _resetThreadNotesForTesting,
  hydrateThreadNotes,
  useThreadNotesStore
} from '@/stores/thread-notes-store'
import type { TurnTimelineItem } from '../chat-timeline'
import { useExcerptAuthor, useNoteJump, useSaveExcerptNote } from './use-chat-notes'

const { mockRead, mockWrite, settleWaits } = vi.hoisted(() => ({
  mockRead: vi.fn(),
  mockWrite: vi.fn(),
  settleWaits: [] as Array<{ settled: () => void; cancel: ReturnType<typeof vi.fn> }>
}))

vi.mock('@/lib/api', () => ({ persistenceApi: { read: mockRead, write: mockWrite } }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('sonner', () => ({ toast: Object.assign(vi.fn(), { error: vi.fn() }) }))
vi.mock('@/components/shell/column-tab-focus', () => ({
  openNotesTab: vi.fn(),
  openQuickNotesTab: vi.fn()
}))
vi.mock('@/hooks/use-mobile-web-shell', () => ({ isMobileWebShellViewport: vi.fn(() => false) }))
vi.mock('@/lib/thread-notes/scroll-settle', () => ({
  whenScrollSettled: (_scroller: HTMLElement, settled: () => void) => {
    const wait = { settled, cancel: vi.fn() }
    settleWaits.push(wait)
    return wait.cancel
  }
}))

const CHAT = 'chat-1'
const configs = [{ id: 'cfg-qa', name: 'QA Fake Agent' }] as AcpState['agentConfigs']

function seedRestoredChat(): void {
  // After a reload the session keeps its agentId, but no live agent is mapped
  // to it until the chat is resumed; only the persisted index names the config.
  useAcpStore.setState({
    sessions: { [CHAT]: mockAcpSession({ id: CHAT, agentId: 'agent-stale', projectId: 'p1' }) },
    sessionIndex: [mockSessionIndexEntry({ id: CHAT, agentConfigId: 'cfg-qa' })],
    configToLiveAgent: {},
    agentConfigs: configs
  })
}

beforeEach(async () => {
  vi.clearAllMocks()
  settleWaits.length = 0
  _resetThreadNotesForTesting()
  mockRead.mockReset().mockResolvedValue({ success: false, code: 'KEY_NOT_FOUND', error: 'none' })
  mockWrite.mockReset().mockResolvedValue({ success: true, data: undefined })
  vi.mocked(isMobileWebShellViewport).mockReturnValue(false)
  await hydrateThreadNotes(CHAT)
  seedRestoredChat()
})

afterEach(() => {
  cleanup()
  useQuickChatStore.setState({ view: { mode: 'closed' } })
  useAcpStore.setState({ sessions: {}, sessionIndex: [], configToLiveAgent: {}, agentConfigs: [] })
})

const notesOf = () => useThreadNotesStore.getState().byChat[CHAT] ?? []
const payload = (text = 'saved text') => ({
  text,
  isCode: false,
  source: { messageId: 'm1', role: 'agent' as const, offset: 0 }
})

describe('note author after a reload', () => {
  it('saves the agent name of a restored chat, not "Agent"', () => {
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => result.current?.(payload()))
    expect(notesOf()[0]?.sourceAuthor).toBe('QA Fake Agent')
  })

  it('reads the name at save time when the config list lands after the first render', () => {
    useAcpStore.setState({ agentConfigs: [] })
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => useAcpStore.setState({ agentConfigs: configs }))
    act(() => result.current?.(payload()))
    expect(notesOf()[0]?.sourceAuthor).toBe('QA Fake Agent')
  })

  it('names the live agent, and the user as "You"', () => {
    useAcpStore.setState({
      sessions: { [CHAT]: mockAcpSession({ id: CHAT, agentId: 'agent-live', projectId: 'p1' }) },
      sessionIndex: [],
      configToLiveAgent: { [agentReuseKey('cfg-qa', '/work')]: 'agent-live' }
    })
    const { result } = renderHook(() => useExcerptAuthor(CHAT))
    expect(result.current('agent')).toBe('QA Fake Agent')
    expect(result.current('user')).toBe('You')
  })

  it('still falls back to "Agent" when no config resolves', () => {
    useAcpStore.setState({ sessionIndex: [], agentConfigs: [] })
    const { result } = renderHook(() => useExcerptAuthor(CHAT))
    expect(result.current('agent')).toBe('Agent')
  })
})

describe('which chats keep notes', () => {
  const seed = (live: string | undefined, indexed: string | undefined): void =>
    useAcpStore.setState({
      sessions: { [CHAT]: mockAcpSession({ id: CHAT, projectId: live }) },
      sessionIndex: [mockSessionIndexEntry({ id: CHAT, projectId: indexed })]
    })

  it('takes the project from the session index while the live record names none', () => {
    seed('', 'p1')
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => result.current?.(payload()))
    expect(notesOf()).toHaveLength(1)
    expect(openNotesTab).toHaveBeenCalledWith('p1', { focus: false })
  })

  it('saves in the quick chat view and opens its Notes panel', () => {
    seed('__unassigned__', '__unassigned__')
    useQuickChatStore.setState({ view: { mode: 'chat', sessionId: CHAT } })
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => result.current?.(payload()))
    expect(notesOf()).toHaveLength(1)
    expect(openQuickNotesTab).toHaveBeenCalledOnce()
    expect(openNotesTab).not.toHaveBeenCalled()
  })

  it('confirms with a toast for a quick chat outside the quick chat view', () => {
    seed('__unassigned__', '__unassigned__')
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => result.current?.(payload()))
    expect(notesOf()).toHaveLength(1)
    expect(toast).toHaveBeenCalledWith('Saved to Notes', expect.anything())
    expect(openQuickNotesTab).not.toHaveBeenCalled()
  })

  it('offers no save in a chat nothing is known of', () => {
    seed('', '')
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    expect(result.current).toBeUndefined()
  })
})

describe('save confirmation', () => {
  it('opens the Notes panel without a toast on desktop', () => {
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => result.current?.(payload()))
    expect(openNotesTab).toHaveBeenCalledWith('p1', { focus: false })
    expect(toast).not.toHaveBeenCalled()
  })

  it('confirms with a "Saved to Notes" toast on the phone shell, where there is no panel', () => {
    vi.mocked(isMobileWebShellViewport).mockReturnValue(true)
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => result.current?.(payload()))
    expect(notesOf()).toHaveLength(1)
    expect(toast).toHaveBeenCalledWith(
      'Saved to Notes',
      expect.objectContaining({ duration: 2000 })
    )
    expect(openNotesTab).not.toHaveBeenCalled()
  })

  it('does not confirm a save that failed', () => {
    vi.mocked(isMobileWebShellViewport).mockReturnValue(true)
    const { result } = renderHook(() => useSaveExcerptNote(CHAT))
    act(() => result.current?.(payload('   ')))
    expect(toast).not.toHaveBeenCalled()
    expect(toast.error).toHaveBeenCalled()
  })
})

describe('note jump pulse timing', () => {
  const items = [] as TurnTimelineItem[]
  const virtualizer = { scrollToIndex: vi.fn() } as unknown as Virtualizer<HTMLDivElement, Element>
  let viewport: HTMLDivElement

  beforeEach(() => {
    Element.prototype.scrollIntoView = vi.fn()
    viewport = document.createElement('div')
    viewport.innerHTML =
      '<div data-slot="message-scroller-content"><div data-chat-message-id="m1">saved text</div></div>'
    document.body.append(viewport)
  })
  afterEach(() => viewport.remove())

  const jump = (noteId: string) =>
    act(() => useThreadNotesStore.getState().requestJump(CHAT, noteId))
  const addNote = () => {
    const note = useThreadNotesStore
      .getState()
      .addExcerptNote({ chatId: CHAT, excerpt: 'saved text', sourceMessageId: 'm1' })
    if (!note) throw new Error('note not saved')
    return note.id
  }

  it('holds the pulse until the scroll lands, however long the jump', () => {
    const noteId = addNote()
    const { result } = renderHook(() => useNoteJump(CHAT, items, virtualizer, viewport))
    jump(noteId)
    expect(settleWaits).toHaveLength(1)
    // The smooth scroll is under way (a ~2,300px jump takes ~860ms): no pulse yet.
    expect(result.current).toBeNull()
    act(() => settleWaits[0]?.settled())
    expect(result.current).not.toBeNull()
  })

  it('lands on the copy of a message from before an agent switch', () => {
    const noteId = addNote()
    const copy = `switch-splice:${CHAT}:m1`
    const bubble = viewport.querySelector('[data-chat-message-id]') as HTMLElement
    bubble.dataset.chatMessageId = copy
    const message = { id: copy, role: 'agent', blocks: [{ type: 'text', text: 'saved text' }] }
    useAcpStore.setState({ messages: { next: [message] } } as never)
    renderHook(() => useNoteJump('next', items, virtualizer, viewport))
    act(() => useThreadNotesStore.getState().requestJump('next', noteId))
    expect(settleWaits).toHaveLength(1)
    useAcpStore.setState({ messages: {} })
  })

  it('waits for the copy when the new chat has another message with that id', () => {
    const noteId = addNote()
    const own = { id: 'm1', role: 'agent', blocks: [{ type: 'text', text: 'not that' }] }
    useAcpStore.setState({ messages: { next: [own] } } as never)
    renderHook(() => useNoteJump('next', items, virtualizer, viewport))
    act(() => useThreadNotesStore.getState().requestJump('next', noteId))
    expect(settleWaits).toHaveLength(0)
    // The page with the copy comes.
    const copy = `switch-splice:${CHAT}:m1`
    const bubble = viewport.querySelector('[data-chat-message-id]') as HTMLElement
    bubble.dataset.chatMessageId = copy
    const message = { id: copy, role: 'agent', blocks: [{ type: 'text', text: 'saved text' }] }
    act(() => useAcpStore.setState({ messages: { next: [message, own] } } as never))
    expect(settleWaits).toHaveLength(1)
    useAcpStore.setState({ messages: {} })
  })

  it('cancels the pending wait on each rapid click, so only the last jump pulses', () => {
    const noteId = addNote()
    const { result } = renderHook(() => useNoteJump(CHAT, items, virtualizer, viewport))
    jump(noteId)
    jump(noteId)
    jump(noteId)
    expect(settleWaits).toHaveLength(3)
    expect(settleWaits[0]?.cancel).toHaveBeenCalledTimes(1)
    expect(settleWaits[1]?.cancel).toHaveBeenCalledTimes(1)
    expect(settleWaits[2]?.cancel).not.toHaveBeenCalled()
    expect(result.current).toBeNull()
    act(() => settleWaits[2]?.settled())
    expect(result.current).not.toBeNull()
  })

  it('cancels the wait when the chat unmounts', () => {
    const noteId = addNote()
    const { unmount } = renderHook(() => useNoteJump(CHAT, items, virtualizer, viewport))
    jump(noteId)
    unmount()
    expect(settleWaits[0]?.cancel).toHaveBeenCalledTimes(1)
  })
})
