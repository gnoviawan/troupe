import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { NoteQuickAdd } from '@/components/notes/NotesPanel'
import {
  _clearPayloadCacheForTesting,
  type AgentSwitchRecord,
  type SessionPayload,
  setCachedSessionPayload
} from '@/lib/acp-history-persistence'
import {
  _resetAcpTransportForTests,
  _setAcpTransportForTests,
  type AcpTransport
} from '@/lib/acp-transport'
import { quickAddDrafts } from '@/lib/thread-notes/quick-add-drafts'
import {
  _resetHistorySeqWatermarksForTesting,
  _resetInFlightHistoryOpensForTesting,
  _resetLiveSwitchSourcesForTesting,
  useAcpStore
} from '@/stores/acp-store'
import { FRESH, seedSession } from '@/stores/acp-store/testkit'
import { quickChatPanelKey, useQuickChatStore } from '@/stores/quick-chat-store'
import { useWorkspaceStore } from '@/stores/workspace-store'
import { ProjectPaneContext } from '@/stores/workspace-store/pane-context'
import { useComposerDraft } from './use-composer-draft'
import { useFollowedSwitch } from './use-followed-switch'

const { persistence, reads, navigate } = vi.hoisted(() => ({
  navigate: vi.fn(),
  persistence: { read: vi.fn(), write: vi.fn(), writeDebounced: vi.fn(), delete: vi.fn() },
  reads: { gate: Promise.resolve(), count: 0 }
}))
vi.mock('@/lib/api', async (original) => ({
  ...(await original<typeof import('@/lib/api')>()),
  persistenceApi: persistence
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/router-navigate', async (original) => ({
  ...(await original<typeof import('@/lib/router-navigate')>()),
  navigateToChatSession: navigate
}))
vi.mock('sonner', () => ({ toast: { error: vi.fn(), warning: vi.fn() } }))
vi.mock('@/lib/acp-history-persistence', async (original) => {
  const actual = await original<typeof import('@/lib/acp-history-persistence')>()
  const load = async (id: string): Promise<SessionPayload | null> => {
    reads.count++
    await reads.gate
    return actual.getCachedSessionPayload(id) ?? null
  }
  return {
    ...actual,
    loadSessionIndex: vi.fn(async () => []),
    saveSessionIndex: vi.fn(async () => {}),
    saveSessionPayload: vi.fn(async () => {}),
    queueSessionPayloadSave: vi.fn(async () => {}),
    loadSessionPayload: load,
    reloadSessionPayloadFromHost: load,
    loadSessionPayloadTail: async () => null
  }
})

const sendPrompt = vi.fn()

/** What a chat panel does with its session: it follows the switch and keeps the composer's text. */
function Chat({ sessionId }: { sessionId: string }): React.JSX.Element {
  useFollowedSwitch(sessionId)
  const [value, setValue] = useComposerDraft({ projectId: 'p1', sessionId, seedNonce: undefined })
  return (
    <textarea
      aria-label={`Message ${sessionId}`}
      value={value}
      onChange={(e) => setValue(e.target.value)}
    />
  )
}

/** The panes' chat tabs and the quick chat view, keyed as the app keys them, and the note field. */
function Screen(): React.JSX.Element {
  const root = useWorkspaceStore((s) => s.root)
  const view = useQuickChatStore((s) => s.view)
  const leaves = root.type === 'leaf' ? [root] : root.children.filter((n) => n.type === 'leaf')
  const chats = leaves.flatMap((leaf) => leaf.tabs.filter((tab) => tab.type === 'agent-chat'))
  const noted = view.mode === 'chat' ? view.sessionId : chats[0]?.sessionId
  return (
    <>
      {chats.map((tab) => (
        <Chat key={tab.mountKey ?? tab.id} sessionId={tab.sessionId} />
      ))}
      {view.mode === 'chat' && <Chat key={quickChatPanelKey(view)} sessionId={view.sessionId} />}
      {noted && <NoteQuickAdd key={noted} chatId={noted} onAdd={() => {}} />}
    </>
  )
}

const marker: AgentSwitchRecord = {
  id: 'switch:seq-3',
  fromConfigId: 'cfg-old',
  toConfigId: 'cfg-new',
  newSessionId: 's-new',
  summaryText: '',
  timestamp: 3,
  seq: 3
}

function keep(id: string, config: string, text: string, switches: AgentSwitchRecord[] = []): void {
  setCachedSessionPayload(id, {
    metadata: {
      id,
      agentId: `agent-${config}`,
      agentConfigId: `cfg-${config}`,
      title: id,
      cwd: '/work',
      projectId: 'p1',
      createdAt: 1,
      lastActivityAt: 2,
      messageCount: 1,
      lastSeq: 3,
      status: 'closed'
    },
    messages: [
      {
        id: 'user:seq-1',
        role: 'user',
        blocks: [{ type: 'text', text }],
        streaming: false,
        timestamp: 1,
        seq: 1
      }
    ] as never,
    switches
  })
}

const settle = (): Promise<void> =>
  act(async () => {
    for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0))
  })

/** The other window switched the agent, and the host tells this one. */
async function switchedElsewhere(): Promise<void> {
  act(() =>
    useAcpStore.getState()._onAgentSwitch(
      {
        agentId: 'agent-old',
        sessionId: 's-old',
        fromConfigId: 'cfg-old',
        toConfigId: 'cfg-new',
        newSessionId: 's-new',
        summaryText: ''
      },
      3
    )
  )
  await settle()
}

const tab = { type: 'agent-chat' as const, id: 'chat-s-old', sessionId: 's-old' }
const file = { type: 'editor' as const, id: 'edit-a', filePath: 'a.md' }

async function shows(quick: boolean): Promise<void> {
  useWorkspaceStore.setState({
    root: {
      type: 'leaf',
      id: 'left',
      tabs: quick ? [file] : [file, tab],
      activeTabId: quick ? file.id : tab.id
    },
    activePaneId: 'left',
    fullscreenPaneId: null
  } as never)
  if (quick) useQuickChatStore.setState({ view: { mode: 'chat', sessionId: 's-old' } })
  render(<Screen />)
  await settle()
}

const message = (id: string): HTMLTextAreaElement => screen.getByLabelText(`Message ${id}`)
const tabIds = (): string[] => {
  const { root } = useWorkspaceStore.getState()
  const leaves = root.type === 'leaf' ? [root] : root.children
  return leaves.flatMap((leaf) => (leaf.type === 'leaf' ? leaf.tabs.map((t) => t.id) : []))
}
const sentTo = (): unknown[] => sendPrompt.mock.calls.map((call) => [call[0], call[1]])

beforeEach(() => {
  vi.clearAllMocks()
  persistence.read.mockResolvedValue({ success: true, data: null })
  for (const save of [persistence.write, persistence.writeDebounced, persistence.delete])
    save.mockResolvedValue({ success: true })
  reads.gate = Promise.resolve()
  reads.count = 0
  quickAddDrafts.clear()
  _resetInFlightHistoryOpensForTesting()
  _resetHistorySeqWatermarksForTesting()
  _resetLiveSwitchSourcesForTesting()
  _clearPayloadCacheForTesting()
  useAcpStore.setState(FRESH)
  useQuickChatStore.setState({ view: { mode: 'closed' } })
  sendPrompt.mockResolvedValue('end_turn')
  _setAcpTransportForTests({
    historyMode: () => 'server',
    loadSession: vi.fn(async () => ({})),
    sendPrompt,
    // A message that waited goes out as blocks.
    sendPromptBlocks: sendPrompt,
    dispose: vi.fn()
  } as unknown as AcpTransport)
  useAcpStore.setState({
    agentConfigs: ['old', 'new'].map((id) => ({
      id: `cfg-${id}`,
      name: id,
      command: id,
      args: [],
      env: {}
    })),
    agents: {
      'agent-old': { id: 'agent-old', capabilities: { loadSession: true } },
      'agent-new': { id: 'agent-new', capabilities: { loadSession: true } }
    },
    agentStatus: { 'agent-old': 'connected', 'agent-new': 'connected' }
  })
  seedSession('s-old', 'agent-old', false)
  keep('s-old', 'old', 'hello', [marker])
  keep('s-new', 'new', 'carry on')
})

afterEach(() => {
  cleanup()
  window.location.hash = ''
  _resetAcpTransportForTests(null)
})

describe('an open chat whose agent another window switches', () => {
  it.each([false, true])('goes on in its place (quick chat: %s)', async (quick) => {
    await shows(quick)
    await switchedElsewhere()
    expect(message('s-new')).toBeInTheDocument()
    expect(screen.queryByLabelText('Message s-old')).toBeNull()
    expect(tabIds()).toEqual(quick ? ['edit-a'] : ['edit-a', 'chat-s-new'])
    if (!quick) expect(navigate).toHaveBeenLastCalledWith('s-new', expect.anything())
    const texts = useAcpStore.getState().messages['s-new']?.map((m) => m.blocks[0]?.text)
    expect(texts).toEqual(['hello', 'carry on'])
    await act(async () => void useAcpStore.getState().sendPrompt('s-new', 'and then?'))
    await settle()
    expect(sentTo()).toEqual([['agent-new', 's-new']])
  })

  it.each([false, true])('takes along what the user is writing (quick chat: %s)', async (quick) => {
    await shows(quick)
    const field = message('s-old')
    fireEvent.change(field, { target: { value: 'half a message' } })
    fireEvent.change(screen.getByLabelText('Add a note'), { target: { value: 'half a note' } })
    field.focus()
    await switchedElsewhere()
    expect(message('s-new')).toHaveValue('half a message')
    expect(message('s-new')).toHaveFocus()
    expect(screen.getByLabelText('Add a note')).toHaveValue('half a note')
    // A reload finds the text under the new chat.
    expect(persistence.write).toHaveBeenLastCalledWith('chat-draft/p1/s-new', 'half a message')
    expect(sendPrompt).not.toHaveBeenCalled()
  })

  it('holds a message sent meanwhile for the new agent', async () => {
    await shows(false)
    let open = (): void => {}
    reads.gate = new Promise((r) => {
      open = r
    })
    await switchedElsewhere()
    await act(async () => void useAcpStore.getState().sendPrompt('s-old', 'and then?'))
    await settle()
    expect(sendPrompt).not.toHaveBeenCalled()
    open()
    await settle()
    expect(sentTo()).toEqual([['agent-new', 's-new']])
  })

  it('goes on although the log of the old chat does not show the switch yet', async () => {
    keep('s-old', 'old', 'hello')
    await shows(false)
    await switchedElsewhere()
    expect(message('s-new')).toBeInTheDocument()
  })

  it('lets a running turn end first', async () => {
    await shows(false)
    const old = useAcpStore.getState().sessions['s-old']
    if (!old) throw new Error('no chat')
    useAcpStore.setState({ sessions: { 's-old': { ...old, activeTurn: true, openTurnId: 't1' } } })
    await switchedElsewhere()
    expect(message('s-old')).toBeInTheDocument()
    act(() => useAcpStore.setState({ sessions: { 's-old': old } }))
    await settle()
    expect(message('s-new')).toBeInTheDocument()
  })

  it('leaves the pane and the address to the user who works beside it', async () => {
    await shows(false)
    const left = useWorkspaceStore.getState().root
    act(() =>
      useWorkspaceStore.setState({
        root: {
          type: 'split',
          id: 'split',
          direction: 'horizontal',
          sizes: [50, 50],
          children: [
            left,
            { type: 'leaf', id: 'right', tabs: [{ ...file, id: 'edit-b' }], activeTabId: 'edit-b' }
          ]
        },
        activePaneId: 'right'
      } as never)
    )
    navigate.mockClear()
    await switchedElsewhere()
    expect(tabIds()).toEqual(['edit-a', 'chat-s-new', 'edit-b'])
    expect(useWorkspaceStore.getState().activePaneId).toBe('right')
    expect(navigate).not.toHaveBeenCalled()
  })

  it('waits in a project that is not on screen, and goes on once it shows', async () => {
    await shows(false)
    cleanup()
    const project = (isActiveProject: boolean): React.JSX.Element => (
      <ProjectPaneContext.Provider value={{ projectId: 'p1', isActiveProject }}>
        <Screen />
      </ProjectPaneContext.Provider>
    )
    const { rerender } = render(project(false))
    // The app keeps the panels of a project mounted while another one shows.
    await switchedElsewhere()
    expect(reads.count).toBe(0)
    rerender(project(true))
    await settle()
    expect(tabIds()).toEqual(['edit-a', 'chat-s-new'])
  })

  it('stays, and does not try for ever, when the new chat cannot be opened', async () => {
    _clearPayloadCacheForTesting()
    keep('s-old', 'old', 'hello', [marker])
    await shows(false)
    fireEvent.change(message('s-old'), { target: { value: 'half a message' } })
    await switchedElsewhere()
    expect(message('s-old')).toHaveValue('half a message')
    expect(useAcpStore.getState().openingHistoryIds).toEqual({})
    const { count } = reads
    await settle()
    expect(reads.count).toBe(count)
  })

  it('stays in a window of its own, which is tied to its chat', async () => {
    window.location.hash = '#/popout/c/s-old'
    render(<Chat sessionId="s-old" />)
    await switchedElsewhere()
    expect(reads.count).toBe(0)
  })
})
